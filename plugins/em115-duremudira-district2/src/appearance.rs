//! Apply the stage selected by the motion controller, not the next HP threshold.
use mhgu_sdk::monster::context::MonsterContext;

pub fn apply(ctx: &mut MonsterContext<'_>, phase: u8) {
    if !ctx.character().has_model() {
        return;
    }
    // 10E5FD90 delays each transformation until its corresponding substep.
    // Combine local phase with real break credit only while evaluating draws.
    let mask = (ctx.broken_parts_mask() & 0x0e) | [0, 0x100, 0x200][usize::from(phase.min(2))];
    let may_show = ctx.in_active_area() && ctx.health().0 != 0;
    for &(group, phases, required, forbidden) in crate::port::BODY_GROUPS {
        if required | forbidden == 0 {
            continue;
        }
        let show = phases != 0 && mask & required == required && mask & forbidden == 0;
        // Do not undo GU's corpse fade or expose an actor in the next zone.
        if (!show || may_show) && ctx.character().draw_group_visible(group) != show {
            ctx.set_draw_group_visible(group, show);
        }
    }
}
