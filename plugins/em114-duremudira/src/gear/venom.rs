//! Add native poison buildup to a positive contact before Recomp snapshots
//! it. GU still handles direct damage, resistance, tick damage and recovery.
//! No synthetic contact, post-dispatch mutation, packet or pending hit cache.
use super::{hunt, word};
use mhgu_sdk::{
    hunter::party::{Member, Role},
    monster::{ailments::HitAilment, context::MonsterContext},
};

pub(super) fn base(kind: u16, rank: u16) -> u16 {
    // Fast multi-hit moves and each individual projectile use smaller doses.
    let tiers = match kind {
        0 | 2 | 12 => [16, 22, 28],
        4 | 6 | 10 => [5, 7, 9],
        1 | 11 | 17 => [7, 10, 13],
        _ => [10, 14, 18],
    };
    tiers.get(rank as usize).copied().unwrap_or(0)
}

unsafe fn proc_roll(hunter: u32, hit: u32, ranged: bool) -> bool {
    unsafe {
        let (seed, step) = if ranged {
            // 44C1DC / 47C6C0: use the launcher's copy, never the player's
            // next action. Only a native arrow or shell owns this contact.
            let shell = word(hit + 12);
            if shell == 0 || shell.checked_add(5032) != Some(hit) {
                return false;
            }
            (
                *((shell + 5534) as *const u16),
                *((shell + 5536) as *const u8),
            )
        } else {
            // 2B76CC advances the hand index immediately after 2ACFB8.
            // This is a native byte increment, including the 255 -> 0 wrap.
            let step = *((hunter + 9508) as *const u8);
            (*((hunter + 9506) as *const u16), step.wrapping_sub(1))
        };
        let native: unsafe extern "C" fn(u32, u32) -> u32 =
            core::mem::transmute(forge::mem::text_addr() + 0x302208);
        native(seed.into(), step.into()) != 0
    }
}

// GU 11A9200: native status skills, food, horn and the shared ceiling.
// Do not infer status potency from an elemental hit's damage or sharpness.
unsafe fn potency(member: Member, base: u16) -> Option<(u16, bool)> {
    unsafe {
        let hunter = member.hunter()?;
        let mut flat = 1.;
        let mut factor: f32 =
            if hunter.has_skill(78) || hunter.has_skill(270) || hunter.has_skill(288) {
                1.2
            } else if hunter.has_skill(79) {
                1.1
            } else {
                flat = 0.;
                if hunter.has_skill(80) { 0.9 } else { 1. }
            };
        if hunter.has_food_skill(6) {
            flat = 1.;
            factor *= 1.125;
        }
        let table = word(member.actor);
        if table != 0 && word(table + 520) != 0 {
            let song: unsafe extern "C" fn(u32, u32) -> u32 =
                core::mem::transmute(word(table + 520));
            if song(member.actor, 0x20_0000) == 1 {
                flat = 1.;
                factor *= if song(member.actor, 0x800_0000) != 0 {
                    1.15
                } else {
                    1.1
                };
            }
        }
        let cap: unsafe extern "C" fn(u32, &mut f32) -> u32 =
            core::mem::transmute(forge::mem::text_addr() + 0xe6d78);
        cap(1, &mut factor);
        Some(((base as f32 * factor + flat) as u16, hunter.has_skill(148)))
    }
}

// GU 17885C writes the critical flag even on the older SDK where the queue
// observer cannot supply the actual roll. Read it only for a critical contact.
unsafe fn critical(member: Member, hit: u32, affinity: f32) -> f32 {
    unsafe {
        if *((hit + 16) as *const u8) == 2 {
            let shell = word(hit + 12);
            let class: unsafe extern "C" fn(u32) -> u32 =
                core::mem::transmute(forge::mem::text_addr() + 0x4a1b38);
            let kind: unsafe extern "C" fn(u32) -> u32 =
                core::mem::transmute(forge::mem::text_addr() + 0x4a1b50);
            if shell != 0 && class(shell) == 42 && matches!(kind(shell), 38 | 44) {
                return 1.;
            }
        }
        if affinity.is_finite() && affinity > 0. {
            return affinity.max(1.);
        }
        if word(hit + 48) & 0x20000 == 0 || *((hit + 84) as *const u8) != 2 {
            return 1.;
        }
        let Some(hunter) = member.hunter() else {
            return 1.;
        };
        let bonus: unsafe extern "C" fn(u32, u32) -> u32 =
            core::mem::transmute(forge::mem::text_addr() + 0x2864e0);
        if hunter.has_skill(150)
            || hunter.has_skill(281)
            || hunter.has_skill(299)
            || bonus(member.actor, 77) != 0
        {
            1.4
        } else {
            1.25
        }
    }
}

pub(crate) unsafe extern "C" fn queued(actor: u32, hit: u32, part: u8, mode: i32, affinity: f32) {
    if actor == 0 || hit == 0 || part >= 8 {
        return;
    }
    let Some((owner, member, index, spawn)) = (unsafe { hunt::eligible(actor, hit) }) else {
        return;
    };
    let element = match owner.item {
        16700..=16718 => 0x200, // Ice
        16740..=16758 => 0x040, // Thunder
        _ => return,            // Legacy weapons retain their original status
    };
    let kind = owner.item % 20;
    let ranged = matches!(kind, 4 | 6 | 10);
    let power = base(kind, owner.rank);
    unsafe {
        let flags = word(hit + 72);
        let multiplier = f32::from_bits(word(hit + 148));
        // GU 176AD0: reject existing status/coatings, a disabled payload,
        // untyped physical attacks, bombardment and auxiliary projectiles.
        if flags & 0x2f0 != element
            || flags & 0x2003_000f != 0
            || word(hit + 76) & 8 != 0
            || *((hit + 80) as *const u16) == 0
            || (*((hit + 16) as *const u8) != 0) != ranged
            || !multiplier.is_finite()
            || multiplier < 0.
            || power == 0
            || !proc_roll(member.actor, hit, ranged)
        {
            return;
        }
        let Some((mut amount, crit)) = potency(member, power) else {
            return;
        };
        if crit {
            amount = (amount as f32 * critical(member, hit, affinity)) as u16;
        }
        if hunt::living(index, spawn) != Some(actor) {
            return;
        }
        let Some(ctx) = MonsterContext::from_raw(actor) else {
            return;
        };
        // The sender's queue travels in the existing HitSync report. The
        // controller also simulates remote hits: Recomp undoes that copy when
        // it accepts the sender's report. Never edit queues on bystanders.
        if !ctx.locally_owned() && member.role != Role::Player {
            return;
        }
        let dose = ((amount as f32 * multiplier) as u16).clamp(1, i16::MAX as u16);
        let table = word(actor);
        if table == 0 || word(table + 1036) == 0 {
            return;
        }
        let queue: unsafe extern "C" fn(u32, u32, u32, u32, u32, i32) =
            core::mem::transmute(word(table + 1036));
        queue(
            actor,
            part.into(),
            HitAilment::Poison as u32,
            0,
            dose.into(),
            mode,
        );
    }
}
