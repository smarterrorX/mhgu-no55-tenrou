//! No.55 only. Native GU damage, KO buildup, control timers and transitions.
use super::{ai, port, state};
use crate::wire::rage::{Rage, TAG as RAGE_TAG};
use mhgu_sdk::monster::{
    ActionDecision, ActionId, BehaviorEvent, TransitionMode, ailments::HitAilment,
    context::MonsterContext, network::Words,
};

const STUN: ActionId = ActionId::new(10, 32);
const FLINCH: ActionId = ActionId::new(10, 7);
const FLINCH_FRAMES: f32 = 8.;

#[derive(Default)]
pub(super) struct State {
    pending: Option<ActionId>,
    permit: bool,
    cut_seen: bool,
    reaction: Option<ActionId>,
    elapsed: f32,
    recovering: bool,
    recovered: bool,
    ko_remaining: f32,
    ko_sample: f32,
    buildup: u16,
    serial: u16,
    remote: Rage,
}

impl State {
    // GU replicates the rage state but BD184 starts its default timer on
    // replicas. Carry the source timer and partial buildup for handoff only.
    pub(super) fn encode(&mut self, hp: u32, remaining: f32) -> Words {
        self.serial = self.serial.wrapping_add(1);
        [
            RAGE_TAG | u32::from(self.serial),
            hp,
            u32::from(self.buildup),
            remaining.clamp(0., port::RAGE_FRAMES).to_bits(),
        ]
    }

    pub(super) fn receive(&mut self, peer: u8, words: Words, maximum: u32) {
        self.remote.receive(
            peer,
            words,
            maximum,
            port::RAGE_THRESHOLD,
            port::RAGE_FRAMES,
        );
    }
}

// KO uses a separate native hit channel. Channels 11..15 are exclusively
// sleep, poison, paralysis, tranq and blast. Preserve all regular hit power.
pub(super) extern "C" fn immune(_: HitAilment, _: i16) -> i16 {
    0
}

pub(super) extern "C" fn damaged(ctx: &MonsterContext<'_>, _: u8, amount: i32) {
    let (hp, maximum) = ctx.health();
    if hp == 0 || maximum == 0 || amount <= 0 || ctx.is_enraged() {
        return;
    }
    // 81699694 and 81699828 truncate gain per accepted hit, before coalescing.
    let band = 10 - (10 * u64::from(hp.min(maximum)) / u64::from(maximum)) as usize;
    let add = (amount as f32 * port::RAGE_GAINS[band]) as u16;
    state(ctx, |s| {
        let n = &mut s.reactions.buildup;
        *n = n.saturating_add(add).min(port::RAGE_THRESHOLD);
    });
}

pub(super) fn rage(
    ctx: &mut MonsterContext<'_>,
    dt: f32,
    previous: Option<(Option<u8>, bool)>,
) -> bool {
    let health = ctx.health();
    let owner = ctx.network_controller();
    if !ctx.locally_owned() {
        state(ctx, |s| {
            s.reactions.buildup = 0;
            s.reactions.pending = None;
            s.reactions.permit = false;
            s.reactions.remote.advance(owner, health.1, dt);
        });
        return false;
    }
    if let Some((Some(from), false)) = previous {
        let incoming = state(ctx, |s| {
            let r = &mut s.reactions.remote;
            r.advance(Some(from), health.1, dt);
            r.take(from, health)
        });
        if let Some((progress, left)) = incoming
            && owner.is_some_and(|seat| seat < 4 && seat != from)
        {
            // E7 can precede the native flag. Restore only a live timer
            // from the outgoing owner, never a full-duration second rage.
            if left > 0. && ctx.start_enrage(left) {
                state(ctx, |s| s.reactions.buildup = 0);
                forge::log::prelude::info!("[em114-rage] inherited={from} frames={left}");
                return true;
            }
            if !ctx.is_enraged() && left == 0. {
                state(ctx, |s| {
                    s.reactions.buildup = s.reactions.buildup.max(progress)
                });
            }
        }
    }
    if ctx.is_enraged() {
        if ctx.enrage_frames() <= 0. {
            ctx.end_enrage();
            return true;
        }
        return false;
    }
    if state(ctx, |s| s.reactions.buildup >= port::RAGE_THRESHOLD)
        && ctx.start_enrage(port::RAGE_FRAMES)
    {
        state(ctx, |s| s.reactions.buildup = 0);
        return true;
    }
    false
}

// GU 1.4 callback only. Keep native pointers scoped to this actor update.
fn status(ctx: &MonsterContext<'_>) -> Option<u32> {
    let addr = unsafe { ((ctx.actor_address() + 5160) as *const u32).read_unaligned() };
    (addr != 0).then_some(addr)
}

fn part_row(ctx: &MonsterContext<'_>, part: u8) -> Option<u32> {
    if part >= 7 {
        return None;
    }
    unsafe {
        let tune = ((ctx.actor_address() + 30188) as *const u32).read_unaligned();
        if tune == 0 {
            return None;
        }
        let table = ((tune + 104) as *const u32).read_unaligned();
        (table != 0).then(|| table + 10 * u32::from(part))
    }
}

// 9D184 adds a signed halfword to one part without replaying the hit.
pub(super) fn adjust(ctx: &MonsterContext<'_>, part: u8, current: u16, next: u16) {
    let adjust: unsafe extern "C" fn(u32, u32, i16) -> u32 =
        unsafe { core::mem::transmute(forge::mem::text_addr() + 0x9d184) };
    unsafe {
        adjust(
            ctx.actor_address(),
            u32::from(part),
            next.wrapping_sub(current) as i16,
        )
    };
}

// Undo 99DB8's NAN scaling at birth and native resets only.
fn normalize(ctx: &MonsterContext<'_>, part: u8, initial: bool) {
    let Some(row) = part_row(ctx, part) else {
        return;
    };
    let base = unsafe { (row as *const u16).read_unaligned() };
    let current = ctx.part_durability(part);
    if base != 0 && current != base && (!initial || current > base) {
        adjust(ctx, part, current, base);
    }
}

// GU keeps the cut channel separate from ordinary part durability.
// Both the handoff guard and the single-stage reset use this same counter.
fn cut_address(ctx: &MonsterContext<'_>) -> Option<*mut u16> {
    Some((status(ctx)? + 960 + 12 * u32::from(port::TAIL_PART)) as *mut u16)
}

pub(super) fn remaining_cut(ctx: &MonsterContext<'_>) -> u16 {
    cut_address(ctx).map_or(u16::MAX, |ptr| unsafe { ptr.read_unaligned() })
}

fn cut_counter(ctx: &MonsterContext<'_>, complete: bool) {
    let Some(remaining) = cut_address(ctx) else {
        return;
    };
    let Some(row) = part_row(ctx, port::TAIL_PART) else {
        return;
    };
    unsafe {
        if ((row + 2) as *const u16).read_unaligned() != 1 {
            return;
        }
        let limit = if complete {
            0
        } else {
            ((row + 6) as *const u16).read_unaligned()
        };
        if remaining.read_unaligned() > limit {
            remaining.write_unaligned(limit);
        }
    }
}

// Derive species-local progress bits from the same native counters on each
// peer. The display uses bits 1..3, without rewards or a detached-tail actor.
// 810FE624 and 8168AC10 use flag indices, not part numbers. Reserve bit 8
// for the independent GU cut stage.
pub(super) fn progress(ctx: &mut MonsterContext<'_>, counts: [u8; 7]) {
    let mut mask = 0;
    for (part, needed, bit) in port::BREAKS {
        if counts[usize::from(part)] >= needed {
            mask |= 1 << bit;
        }
    }
    if ctx.part_break_stage(port::TAIL_PART).is_some_and(|n| n > 0) {
        mask |= 1 << 8;
        state(ctx, |s| s.reactions.cut_seen = true);
    }
    ctx.mark_broken_parts(mask);
}

fn vulnerable(ctx: &MonsterContext<'_>) -> bool {
    let action = ctx.current_action();
    action.group == 3 && !ctx.entering_action() && ctx.health().0 != 0 && {
        let clip = state(ctx, |s| s.clip);
        let sample = crate::pose::sample(clip, ctx.character().motion_sample());
        ai::flinch_window(action.slot, clip, sample)
    }
}

pub(super) unsafe extern "C" fn event(ctx: &mut MonsterContext<'_>, event: BehaviorEvent) {
    match event {
        BehaviorEvent::Spawned => {
            for part in 0..7 {
                normalize(ctx, part, true);
            }
            cut_counter(ctx, false);
            // GU 1.4 C0A14/C0AD0/C0B8C/C0C48 all check the same native
            // immunity bit before setting any channel-17 time or movement flag.
            // Only touch this spawned species. No change to packet fields.
            if let Some(status) = status(ctx) {
                unsafe {
                    *((status + 427) as *mut u8) |= 0x40;
                }
            }
        }
        BehaviorEvent::PartThresholdCrossed { part } if part < 7 && ctx.locally_owned() => {
            normalize(ctx, part, false);
            let broken = port::BREAKS.iter().any(|&(id, needed, bit)| {
                part == id
                    && ctx.part_break_state(id) == needed
                    && ctx.broken_parts_mask() & (1 << bit) == 0
            });
            if broken && vulnerable(ctx) {
                let action = ctx.current_action();
                state(ctx, |s| s.reactions.pending = Some(action));
            }
        }
        _ => {}
    }
}

pub(super) unsafe extern "C" fn think(ctx: &mut MonsterContext<'_>) -> ActionDecision {
    let cut = ctx.part_break_stage(port::TAIL_PART).is_some_and(|n| n > 0);
    let first_cut = cut
        && state(ctx, |s| {
            let first = !core::mem::replace(&mut s.reactions.cut_seen, true);
            first && s.sync.authority.is_some_and(|(_, local)| local)
        });
    if first_cut {
        cut_counter(ctx, true);
    }
    let pending = state(ctx, |s| {
        s.reactions.permit = false;
        s.reactions.pending.take()
    });
    if (first_cut || pending == Some(ctx.current_action())) && vulnerable(ctx) {
        state(ctx, |s| s.reactions.permit = true);
        ActionDecision::Replace {
            action: FLINCH,
            mode: TransitionMode::Interrupt,
        }
    } else {
        ActionDecision::Native
    }
}

// Permit death, EMC and normal AI unconditionally. Block all GU group-10
// substitutes except actual KO and the single opt-in part threshold request.
pub(super) unsafe extern "C" fn request(
    ctx: &mut MonsterContext<'_>,
    action: ActionId,
    _: TransitionMode,
) -> ActionDecision {
    // HD 1015E400, case 17: another hit during 4:1 does not start a
    // second fall or reset the native timer. Leave an actual later KO free.
    if action == STUN
        && ctx.current_action() == STUN
        && ctx.health().0 != 0
        && ctx.ailment_frames() > 0.
        && stun_bit(ctx)
        && state(ctx, |s| {
            s.reactions.reaction == Some(STUN) && !s.reactions.recovering
        })
    {
        return ActionDecision::Block;
    }
    if action.group != 10
        || action == STUN
        || action == FLINCH && state(ctx, |s| core::mem::take(&mut s.reactions.permit))
    {
        return ActionDecision::Native;
    }
    ActionDecision::Block
}

fn stun_bit(ctx: &MonsterContext<'_>) -> bool {
    status(ctx).is_some_and(|s| unsafe { *((s + 24072) as *const u8) } & 16 != 0)
}

pub(super) extern "C" fn enter(ctx: &mut MonsterContext<'_>, action: ActionId) {
    let repeated =
        action == STUN && ctx.health().0 != 0 && stun_bit(ctx) && ctx.ailment_frames() > 0.;
    let remaining = state(ctx, |s| {
        let r = &mut s.reactions;
        r.pending = None;
        if repeated && r.reaction == Some(STUN) && !r.recovering && r.ko_remaining > 0. {
            return Some(r.ko_remaining);
        }
        r.reaction = None;
        None
    });
    // A replicated action can directly enter 755B4 after the request check.
    // It is the same timed KO. Keep the live LMT cursor and consumed cues.
    if let Some(left) = remaining {
        ctx.set_ailment_frames(ctx.ailment_frames().min(left));
        ctx.take_action_entry();
    }
}

fn knockdown(ctx: &mut MonsterContext<'_>, first: bool) {
    // GU can set its end bit even while wrapping a looping LMT. That bit
    // must never be translated into a fresh start at sample zero.
    ctx.take_action_entry();
    if first {
        ctx.play_clip_blended(102, 0, 2.);
    }
    let sample = if first {
        0.
    } else {
        ctx.character().motion_sample()
    };
    let left = ctx.ailment_frames();
    let mut last = state(ctx, |s| {
        s.reactions.ko_remaining = left;
        if first { -1. } else { s.reactions.ko_sample }
    });
    let segment = super::seg(102);
    crate::pose::ko_markers(
        &mut last,
        sample,
        |n| super::event(ctx, 102, n, sample),
        segment.markers,
    );
    state(ctx, |s| s.reactions.ko_sample = last);
}

pub(super) fn play(ctx: &mut MonsterContext<'_>, action: ActionId, dt: f32) -> bool {
    if action != FLINCH && action != STUN {
        state(ctx, |s| s.reactions.reaction = None);
        return false;
    }
    let stunned = action == STUN;
    let held = stunned && ctx.ailment_frames() > 0.;
    let (first, elapsed) = state(ctx, |s| {
        let r = &mut s.reactions;
        // The next network KO can arrive before we tick the idle action.
        let first = r.reaction.replace(action) != Some(action) || held && r.recovering;
        if first {
            r.recovering = false;
            r.recovered = false;
        }
        r.elapsed = if first { 0. } else { r.elapsed + dt };
        (first, r.elapsed)
    });
    if first {
        ctx.close_attacks();
        super::frost::end_motion(ctx, true);
        ctx.restart_motion_sequence();
    }
    // HD 10DD49B0 holds MOT 102 until the native timer expires, then
    // requests 0:2 (10DD3D50, MOT 103). Release KO before the recovery.
    if stunned && !held {
        let start = state(ctx, |s| {
            !core::mem::replace(&mut s.reactions.recovering, true)
        });
        if start {
            ctx.finish_timed_ailment();
            ctx.restart_motion_sequence();
        }
        // Peers keep the terminal pose until the owner resumes EMC. A
        // handoff must not replay the recovery or increment the KO tier.
        let ended = state(ctx, |s| s.reactions.recovered)
            || ctx.tick_motion_sequence_local(0, &[super::seg(103)], |_, _| 2., super::event);
        if ended {
            state(ctx, |s| s.reactions.recovered = true);
            ctx.resume_emc_at_state(0);
        }
        return true;
    }
    if stunned {
        knockdown(ctx, first);
        return true;
    }
    if elapsed >= FLINCH_FRAMES {
        ctx.resume_emc_at_state(0);
        return true;
    }
    // em167 810FE870 chooses 4:3 (HD 10DD4B80, MOT 62) after a break.
    // The non-breaking 4:2 (MOT 61) never interrupts here.
    ctx.tick_motion_sequence_local(0, &[super::seg(62)], |_, _| 2., super::event);
    true
}
