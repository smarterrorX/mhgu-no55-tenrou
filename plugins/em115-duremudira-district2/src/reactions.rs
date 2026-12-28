//! Native GU status and flinch handling for em145. Do not infer a death from
//! MOT 68: the scripted collapse reuses that animation on a living actor.
mod flinch;

use crate::{brain, playback, port, with_state};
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
    flinch: flinch::Queue,
    action: Option<ActionId>,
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
    // Same G4 NAN selection as No.55. C0528 already owns the attack
    // multiplier, rage adjustment and any external additive effects.
    ctx.retune_defense(126, 0.40, 0.40);
    0.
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
    let mask = flinch::mask(&port::BREAKS, |part| ctx.part_break_state(part));
    if mask != 0 {
        ctx.mark_broken_parts(mask);
    }
}

fn origin(ctx: &MonsterContext<'_>) -> Option<flinch::Origin> {
    let id = ctx.current_action();
    if id.group != 3 || !ctx.locally_owned() || ctx.entering_action() {
        return None;
    }
    let phase = with_state(ctx, |s| s.opened.then_some(s.brain.phase()))?;
    flinch::origin(id.slot, ctx.action_seed(), phase, ctx.health())
}

// The eight native counters are still owned by GU. Correct its per-quest
// stagger multiplier only at initialization or a real reset (EMD ID 53 = 1).
fn base_stagger(ctx: &MonsterContext<'_>, part: u8, initial: bool) {
    if part >= flinch::PARTS {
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
            for part in 0..flinch::PARTS {
                base_stagger(ctx, part, true);
            }
        }
        BehaviorEvent::PartThresholdCrossed { part } if ctx.locally_owned() => {
            base_stagger(ctx, part, false);
            // HD 10842A20 tests the threshold crossing independently of
            // 1084E560, which records the second-count break on parts 0..2.
            let current = origin(ctx);
            with_state(ctx, |s| s.reaction.flinch.crossed(part, current));
        }
        _ => {}
    }
}

pub unsafe extern "C" fn think(ctx: &mut MonsterContext<'_>) -> ActionDecision {
    let current = origin(ctx);
    if with_state(ctx, |s| s.reaction.flinch.offer(current)) {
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
    let current = origin(ctx);
    if id == FLINCH && with_state(ctx, |s| s.reaction.flinch.take(current)) {
        ActionDecision::Native
    } else {
        ActionDecision::Block
    }
}

pub extern "C" fn enter(ctx: &mut MonsterContext<'_>, id: ActionId) {
    let prior = with_state(ctx, |s| {
        let r = &mut s.reaction;
        r.flinch = flinch::Queue::default();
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

pub fn tick(ctx: &mut MonsterContext<'_>, id: ActionId) -> bool {
    if id != STUN && id != FLINCH {
        let owner = ctx.locally_owned();
        with_state(ctx, |s| {
            s.reaction.action = None;
            if !owner {
                s.reaction.flinch = flinch::Queue::default();
            }
        });
        return false;
    }
    let Some(life) = crate::Instance::of(ctx) else {
        return true;
    };
    let left = ctx.ailment_frames();
    let first = with_state(ctx, |s| {
        let r = &mut s.reaction;
        let first = r.action.replace(id) != Some(id) || (id == STUN && left > 0. && r.recovering);
        if first {
            r.recovering = false;
            r.recovered = false;
        }
        r.previous_ko = left;
        first
    });
    if first {
        crate::movement::ground(ctx);
        if !life.current() {
            return true;
        }
        ctx.restart_motion_sequence();
    }
    if id == STUN && left > 0. {
        playback::reaction(ctx, 102, true);
        return true;
    }
    if id == STUN
        && with_state(ctx, |s| {
            !core::mem::replace(&mut s.reaction.recovering, true)
        })
    {
        ctx.finish_timed_ailment();
        if !life.current() {
            return true;
        }
        ctx.restart_motion_sequence();
    }
    // 10E57510 case 12 defaults to 4:2. Its ground branch (10DD4A90)
    // terminates at motion end. A late owner may resume, never replay.
    let clip = if id == STUN { 103 } else { flinch::GROUND };
    let done = with_state(ctx, |s| s.reaction.recovered) || playback::reaction(ctx, clip, false);
    if done && life.current() && ctx.current_action() == id && ctx.health().0 > 0 {
        with_state(ctx, |s| s.reaction.recovered = true);
        ctx.resume_emc_at_state(0);
    }
    true
}
