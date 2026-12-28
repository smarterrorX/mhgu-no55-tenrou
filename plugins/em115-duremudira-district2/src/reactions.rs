//! Native GU status and flinch handling for em145. Do not infer a death from
//! MOT 68: the scripted collapse reuses that animation on a living actor.
use crate::{brain, phase, playback, port, with_state};
use mhgu_sdk::{
    monster::{
        ActionDecision, ActionId, BehaviorEvent, TransitionMode, ailments::HitAilment,
        context::MonsterContext,
    },
    scene::{QuestRank, Scene},
};
use tenrou_sdk::tower::DISTRICT_II;

const STUN: ActionId = ActionId::new(10, 32);
const FLINCH: ActionId = ActionId::new(10, 7);

#[derive(Default)]
pub struct Reaction {
    pending: Option<ActionId>,
    permit: bool,
    action: Option<ActionId>,
    elapsed: f32,
    recovering: bool,
    recovered: bool,
    previous_ko: f32,
    last_form: u8,
}

pub extern "C" fn ailment(_: HitAilment, _: i16) -> i16 {
    // HitAilment covers only sleep, poison, paralysis, tranq and blast.
    // Native head stun uses a separate channel with the em145 EMD thresholds.
    0
}

pub extern "C" fn rates(ctx: &MonsterContext<'_>) -> f32 {
    let Some(Scene::Quest(quest)) = Scene::current() else {
        return 0.;
    };
    if ctx.kind() != port::SPECIES
        || quest.rank() != Some(QuestRank::G)
        || DISTRICT_II.resolve(quest.number(), quest.number(), quest.map_id().0)
            != Some(port::SPECIES)
    {
        return 0.;
    }
    // 10E57C70. Keep GU's unrelated rate modifiers and the live weapon bonus.
    // C0528 recomputes both base values before the registered callback.
    let (attack, defense) = match phase(ctx) {
        0 => (12., 0.20),
        1 => (12. * port::RAGE_ATTACK, 0.12),
        _ => (port::FINAL_ATTACK, port::FINAL_DEFENSE),
    };
    ctx.retune_defense(127, 0.35, defense);
    ctx.attack_rate() * (attack / 12. - 1.)
}

pub fn rage(ctx: &mut MonsterContext<'_>, form: u8) {
    let change = with_state(ctx, |s| {
        core::mem::replace(&mut s.reaction.last_form, form) != form
    });
    if ctx.locally_owned() {
        if form == 0 && ctx.is_enraged() {
            ctx.end_enrage();
        }
        if form > 0 {
            if !ctx.is_enraged() {
                ctx.start_enrage(port::RAGE_FRAMES);
            } else if ctx.enrage_frames() < 60. {
                ctx.extend_enrage(port::RAGE_FRAMES);
            }
        }
    }
    if change {
        // The second phase change does not toggle the native enrage bit.
        // Refresh the two rates now through GU, not by compounding their values.
        let refresh: unsafe extern "C" fn(u32) =
            unsafe { core::mem::transmute(forge::mem::text_addr() + 0xc0528) };
        unsafe { refresh(ctx.actor_address()) };
        forge::log::prelude::info!(
            "[em115-phase] form={form} hp={} attack={}",
            ctx.health().0,
            ctx.attack_rate()
        );
    }
}

pub fn parts(ctx: &mut MonsterContext<'_>) {
    let mut mask = 0u16;
    for (part, count, bit) in port::BREAKS {
        if ctx.part_break_state(part) >= count {
            mask |= 1 << bit;
        }
    }
    if mask != 0 {
        ctx.mark_broken_parts(mask);
    }
}

fn available(ctx: &MonsterContext<'_>) -> bool {
    let id = ctx.current_action();
    id.group == 3
        && !ctx.entering_action()
        && !brain::protected(id.slot)
        && ctx.health().0 != 0
        && with_state(ctx, |s| s.opened)
}

// The eight native counters are still owned by GU. Correct its per-quest
// stagger multiplier only at initialization or a real reset (EMD ID 53 = 1).
fn base_stagger(ctx: &MonsterContext<'_>, part: u8, initial: bool) {
    if part >= 7 {
        return;
    }
    unsafe {
        let tune = ((ctx.actor_address() + 30188) as *const u32).read_unaligned();
        if tune == 0 {
            return;
        }
        let table = ((tune + 104) as *const u32).read_unaligned();
        if table == 0 {
            return;
        }
        let base = ((table + 10 * u32::from(part)) as *const u16).read_unaligned();
        let now = ctx.part_durability(part);
        if base == 0 || base == u16::MAX || base == now || (initial && now < base) {
            return;
        }
        let adjust: unsafe extern "C" fn(u32, u32, i16) =
            core::mem::transmute(forge::mem::text_addr() + 0x9d184);
        adjust(
            ctx.actor_address(),
            u32::from(part),
            base.wrapping_sub(now) as i16,
        );
    }
}

pub unsafe extern "C" fn event(ctx: &mut MonsterContext<'_>, event: BehaviorEvent) {
    match event {
        BehaviorEvent::Spawned => {
            for part in 0..7 {
                base_stagger(ctx, part, true);
            }
        }
        BehaviorEvent::PartThresholdCrossed { part } if part < 7 && ctx.locally_owned() => {
            base_stagger(ctx, part, false);
            let broken = port::BREAKS.iter().any(|&(p, required, bit)| {
                p == part
                    && ctx.part_break_state(p) == required
                    && ctx.broken_parts_mask() & (1 << bit) == 0
            });
            if broken && available(ctx) {
                let current = ctx.current_action();
                with_state(ctx, |s| s.reaction.pending = Some(current));
            }
        }
        _ => {}
    }
}

pub unsafe extern "C" fn think(ctx: &mut MonsterContext<'_>) -> ActionDecision {
    let previous = with_state(ctx, |s| {
        s.reaction.permit = false;
        s.reaction.pending.take()
    });
    if previous == Some(ctx.current_action()) && available(ctx) {
        with_state(ctx, |s| s.reaction.permit = true);
        return ActionDecision::Replace {
            action: FLINCH,
            mode: TransitionMode::Interrupt,
        };
    }
    ActionDecision::Native
}

pub unsafe extern "C" fn request(
    ctx: &mut MonsterContext<'_>,
    id: ActionId,
    _: TransitionMode,
) -> ActionDecision {
    if id.group != 10 {
        return ActionDecision::Native;
    }
    if id == STUN {
        let previous = ctx.current_action();
        if previous.group == 3 && brain::protected(previous.slot) {
            return ActionDecision::Block;
        }
        if previous == STUN
            && ctx.ailment_frames() > 0.
            && with_state(ctx, |s| {
                s.reaction.action == Some(STUN) && !s.reaction.recovering
            })
        {
            return ActionDecision::Block;
        }
        return ActionDecision::Native;
    }
    if id == FLINCH && with_state(ctx, |s| core::mem::take(&mut s.reaction.permit)) {
        ActionDecision::Native
    } else {
        ActionDecision::Block
    }
}

pub extern "C" fn enter(ctx: &mut MonsterContext<'_>, id: ActionId) {
    let prior = with_state(ctx, |s| {
        let r = &mut s.reaction;
        r.pending = None;
        if id == STUN && r.action == Some(id) && !r.recovering && r.previous_ko > 0. {
            Some(r.previous_ko)
        } else {
            r.action = None;
            None
        }
    });
    if let Some(left) = prior {
        ctx.set_ailment_frames(ctx.ailment_frames().min(left));
        ctx.take_action_entry();
    }
}

pub fn tick(ctx: &mut MonsterContext<'_>, id: ActionId, dt: f32) -> bool {
    if id != STUN && id != FLINCH {
        with_state(ctx, |s| s.reaction.action = None);
        return false;
    }
    let left = ctx.ailment_frames();
    let (first, elapsed) = with_state(ctx, |s| {
        let r = &mut s.reaction;
        let first = r.action.replace(id) != Some(id) || (id == STUN && left > 0. && r.recovering);
        if first {
            r.recovering = false;
            r.recovered = false;
            r.elapsed = 0.;
        }
        r.previous_ko = left;
        r.elapsed += dt;
        (first, r.elapsed)
    });
    if first {
        crate::movement::ground(ctx);
        ctx.restart_motion_sequence();
    }
    if id == STUN && left > 0. {
        playback::reaction(ctx, 102, true);
    } else if id == STUN {
        if with_state(ctx, |s| {
            !core::mem::replace(&mut s.reaction.recovering, true)
        }) {
            ctx.finish_timed_ailment();
            ctx.restart_motion_sequence();
        }
        if with_state(ctx, |s| s.reaction.recovered) || playback::reaction(ctx, 103, false) {
            with_state(ctx, |s| s.reaction.recovered = true);
            ctx.resume_emc_at_state(0);
        }
    } else if elapsed >= 8. {
        ctx.resume_emc_at_state(0);
    } else {
        playback::reaction(ctx, 62, false);
    }
    true
}
