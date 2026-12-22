//! The same GU request which starts clip 11 releases every client. Only
//! the controller tests the hunter distances for requesting the action.
use super::{control::Party, state};
use crate::ai::{self, home};
use mhgu_sdk::monster::context::MonsterContext;

fn pose(ctx: &mut MonsterContext<'_>, height: f32) {
    let [x, _, z] = home::POINT;
    ctx.set_flying(true);
    ctx.set_local_motion([0.; 3], [0.; 3]);
    ctx.set_motion_position([x, height, z]);
}

pub(super) fn preparing(ctx: &MonsterContext<'_>, party: &Party, dt: f32) -> bool {
    let (present, near) = party.approach(ctx);
    state(ctx, |s| s.wait.preparing(present, near, dt))
}

pub(super) fn wait(ctx: &mut MonsterContext<'_>, party: &Party, dt: f32, preparing: bool) {
    let (present, near) = party.approach(ctx);
    let ready = state(ctx, |s| {
        s.airborne = true;
        s.wait.advance(present, near, dt)
    });
    // Submit the skin during the area fade below the opaque arena floor.
    // No shadow or attacks run here. The live descent still starts at 10000.
    pose(ctx, if preparing { -1725. } else { home::height(0.) });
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
