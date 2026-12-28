//! The opening is one accepted GU action. Keep the high column through
//! MOT 11, descend on MOT 120 and admit 147 only after landing.
use super::{control::Party, state};
use crate::ai::{self, home};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use mhgu_sdk::monster::context::{MonsterContext, MotionSegment};

#[derive(Default)]
pub(super) struct Intro {
    wait: home::Wait,
    primed: f32,
    airborne: bool,
    clip: u16,
    cursor: f32,
    // If GU reasserts an entry on transfer, its phase restarts at one.
    // Rebase that phase on the suffix that has not yet played.
    first: usize,
    skip: usize,
}

fn pose(ctx: &mut MonsterContext<'_>, height: f32) {
    let [x, _, z] = home::POINT;
    ctx.set_flying(true);
    ctx.set_local_motion([0.; 3], [0.; 3]);
    ctx.set_motion_position([x, height, z]);
}

pub(super) fn hold(ctx: &mut MonsterContext<'_>) {
    state(ctx, |s| s.intro.airborne = true);
    pose(ctx, home::TOP);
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
        if *offset != 0. || status == 0 || *((status + 68) as *const f32) != home::TOP {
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

fn prime(ctx: &MonsterContext<'_>, dt: f32) {
    if dt.is_finite() && dt > 0. && ctx.in_active_area() && ctx.character().has_model() {
        let draw = state(ctx, |s| {
            if s.intro.primed >= 5. {
                return false;
            }
            s.intro.primed += dt;
            true
        });
        if draw {
            PRIME.store(ctx.actor_address(), Relaxed);
        }
    }
}

pub(super) fn wait(ctx: &mut MonsterContext<'_>, party: &Party, dt: f32) {
    let (present, near) = party.approach(ctx);
    let ready = state(ctx, |s| s.intro.wait.advance(present, near, dt));
    hold(ctx);
    if present {
        prime(ctx, dt);
    }
    if ready && ctx.locally_owned() {
        forge::log::prelude::info!("[em114-arrival] near={near} present={present} y=10000");
        party.next(ctx, ai::IDLE);
    }
}

pub(super) fn start(ctx: &MonsterContext<'_>, clip: u16) {
    state(ctx, |s| {
        s.intro.clip = clip;
        s.intro.cursor = 0.;
    });
}

// Flight interruptions (including death) do not wait for the normal gate.
pub(super) fn land(ctx: &mut MonsterContext<'_>) {
    if state(ctx, |s| core::mem::take(&mut s.intro.airborne)) {
        ctx.set_local_motion([0.; 3], [0.; 3]);
        ctx.set_flying(false);
        ctx.set_motion_position(home::POINT);
    }
}

fn ground(ctx: &mut MonsterContext<'_>, sample: f32) -> bool {
    let visible = ctx.in_active_area();
    if visible {
        // BF178 refreshes GU's floor cache. A cached value by itself can
        // refer to the previous room. Never probe the local camp for m87.
        let valid = |y: f32| y.is_finite() && (y - home::POINT[1]).abs() <= 0.25;
        if !ctx.check_landing(0.) || !valid(ctx.ground_height()) {
            return false;
        }
    }
    if !ctx.set_flying(false) {
        return false;
    }
    ctx.set_local_motion([0.; 3], [0.; 3]);
    ctx.set_motion_position(home::POINT);
    state(ctx, |s| s.intro.airborne = false);
    forge::log::prelude::info!(
        "[em114-landing] mot=120 sample={sample} visible={visible} owner={}",
        ctx.locally_owned()
    );
    true
}

/// Advance from the real LMT cursor only. GU writes it at four times
/// the authored sample rate for 120. No secondary timer or time debt.
pub(super) fn prepare(
    ctx: &mut MonsterContext<'_>,
    segments: &mut [MotionSegment<'static>],
    dt: f32,
) -> Option<core::ops::Range<usize>> {
    if !dt.is_finite() || dt <= 0. {
        return None;
    }
    let (clip, last, flying) = state(ctx, |s| (s.intro.clip, s.intro.cursor, s.intro.airborne));
    if clip == 0 {
        hold(ctx);
        prime(ctx, dt);
        return Some(0..2);
    }
    let mut cursor = ctx.character().motion_sample();
    if ctx.take_action_entry() {
        // A repeated entry must not issue the same F2 body contact, sound or
        // roar a second time. Preserve a valid live track, rebind a lost track
        // at its last accepted cursor rather than starting at clip 11.
        let first = segments.iter().position(|m| m.clip == clip)?;
        let skip = segments[first]
            .markers
            .partition_point(|&stamp| stamp as f32 <= last);
        state(ctx, |s| {
            s.intro.first = first;
            s.intro.skip = skip;
        });
        if ctx.character().packed_motion() != clip || !home::progressed(last, cursor, dt) {
            ctx.play_clip_blended(clip, last as u32, 0.);
            ctx.set_motion_speed(crate::timing::TEMPO * crate::pose::substeps(clip) as f32);
            cursor = last;
        }
    }
    if !home::progressed(last, cursor, dt) {
        return None;
    }
    let (first, skip) = state(ctx, |s| {
        s.intro.cursor = cursor;
        (s.intro.first, s.intro.skip)
    });
    let markers = segments[first].markers;
    segments[first].markers = &markers[skip..];
    let mut end = segments.len();
    if clip == 11 {
        hold(ctx);
        prime(ctx, dt);
        end = 2;
    } else if clip == 120 && flying {
        let sample = crate::pose::sample(clip, cursor);
        pose(ctx, home::height(sample));
        if sample < home::CONTACT || !ground(ctx, sample) {
            end = 2;
        }
    }
    Some(first..end)
}
