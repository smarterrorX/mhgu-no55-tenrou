//! The same GU request which starts clip 11 releases every client. Only
//! the controller tests the hunter distances for requesting the action.
use super::{control::Party, state};
use crate::ai::{self, home};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use mhgu_sdk::monster::context::MonsterContext;

fn pose(ctx: &mut MonsterContext<'_>, height: f32) {
    let [x, _, z] = home::POINT;
    ctx.set_flying(true);
    ctx.set_local_motion([0.; 3], [0.; 3]);
    ctx.set_motion_position([x, height, z]);
}

// A8138 combines the authoritative position and the local model offset.
// GU can clear the offset after an action tick. Change it only for the
// draw-pose calculation during the arena fade. Never move the active actor.
static PRIME: AtomicU32 = AtomicU32::new(0);

pub(super) fn reset(actor: u32) {
    if PRIME.load(Relaxed) == actor {
        PRIME.store(0, Relaxed);
    }
}

#[forge::hook(offset = 0xa8138)]
unsafe fn prepare_skin(actor: u32) -> u32 {
    if actor == 0 || actor != PRIME.load(Relaxed) {
        return original!(actor);
    }
    unsafe {
        let offset = (actor + 4996) as *mut f32;
        let status = *((actor + 5160) as *const u32);
        if *offset != 0. || status == 0 || *((status + 68) as *const f32) != home::height(0.) {
            return original!(actor);
        }
        *offset = -11725.;
        let result = original!(actor);
        *offset = 0.;
        result
    }
}

pub(super) fn register() {
    forge::install_hook!(forge::mem::text_addr(), prepare_skin);
}

pub(super) fn wait(ctx: &mut MonsterContext<'_>, party: &Party, dt: f32) {
    let (present, near) = party.approach(ctx);
    let ready = state(ctx, |s| {
        s.airborne = true;
        s.wait.advance(present, near, dt)
    });
    // The quest constructor, waiting actor and MOT 11 share a column.
    // Reassert the high origin after GU updates the active-area floor.
    pose(ctx, home::height(0.));
    if !ready && present && ctx.in_active_area() && ctx.character().has_model() {
        let first = state(ctx, |s| {
            if s.prime_frames >= 5. {
                return false;
            }
            s.prime_frames += dt;
            true
        });
        if first {
            PRIME.store(ctx.actor_address(), Relaxed);
        }
    }
    if ready && ctx.locally_owned() {
        forge::log::prelude::info!("[em114-arrival] near={near} present={present} y=10000");
        party.next(ctx, ai::IDLE);
    }
}

// A replica can join in the middle of 11. Use the actual GU cursor rather
// than a second stopwatch that would restart during controller migration.
pub(super) fn descend(ctx: &mut MonsterContext<'_>) {
    if state(ctx, |s| {
        s.airborne |= s.clip == 11;
        s.clip == 11
    }) {
        let sample = ctx.character().motion_sample();
        pose(ctx, home::height(sample));
    }
}

pub(super) fn land(ctx: &mut MonsterContext<'_>) {
    if state(ctx, |s| core::mem::take(&mut s.airborne)) {
        ctx.set_local_motion([0.; 3], [0.; 3]);
        ctx.set_motion_position(home::POINT);
        ctx.set_flying(false);
    }
}
