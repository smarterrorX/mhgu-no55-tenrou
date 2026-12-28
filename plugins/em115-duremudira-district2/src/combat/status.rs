//! An accepted contact proposes one local status ticket. The shared host
//! rechecks the guard and current serial at settlement. No HP/flags are
//! written here and a particle, motion marker or a bare power cannot qualify.
use super::*;
use mhgu_sdk::{
    monster::{context::AttackChannel, hit::HunterHit},
    scene::Scene,
    service::on_game_thread,
    sync::Shared,
};
use tenrou_sdk::tower::{DISTRICT_II, MAP};

#[derive(Clone, Copy)]
pub struct Exposure {
    pub actor: u32,
    pub serial: u16,
    pub corrosion: bool,
    pub fatigue: bool,
    pub freeze: bool,
}

static PENDING: Shared<Option<(u32, Exposure)>> = Shared::new(None);
pub fn reset() {
    PENDING.with(|p| *p = None);
}
pub fn destroyed(actor: u32) {
    PENDING.with(|p| {
        p.take_if(|(_, mark)| mark.actor == actor);
    });
}
pub fn guarded(hunter: u32) {
    PENDING.with(|p| {
        p.take_if(|(owner, _)| *owner == hunter);
    });
}
pub fn take_exposure(hunter: u32) -> Option<Exposure> {
    if hunter == 0 || !on_game_thread() {
        return None;
    }
    PENDING.with(|p| {
        p.take_if(|(owner, _)| *owner == hunter)
            .map(|(_, mark)| mark)
    })
}

const BAD: u8 = 1;
const FROST: u8 = 2;
const FREEZE: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Mark {
    key: (u32, u16, u8),
    ice: bool,
    flags: u8,
}

// See the two native 132 banks selected in 11225960. 1123FEB0 and the
// neighboring D2 initializers additionally filter +20 in phase 0/1.
fn flags(row: u16, stage: u8) -> u8 {
    const SOURCES: [u16; 22] = [
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 15, 16, 17, 18, 24, 25, 26, 27, 28,
    ];
    // 112A1BDA applies the +2726 form override at creation. The
    // animation keeps its ice damage even when corrosion replaces frost.
    if row == ATTACK_BEAM_62_328.0 {
        return if stage == 0 { FROST } else { BAD };
    }
    if row == ATTACK_RAY_145.0 {
        return BAD | FROST;
    }
    if let Some(&source) = SOURCES.get(usize::from(row)) {
        return match source {
            15 | 24 => BAD | FROST | FREEZE,
            6 | 9..=12 | 16 if stage != 2 => BAD,
            1..=6 | 9..=12 | 14..=16 | 18 | 25 | 26 => BAD | FROST,
            _ => 0,
        };
    }
    let pair = (usize::from(row) - SOURCES.len()) / 2;
    let Some(&(source, _, [normal, alternate])) = FAMILY_132.get(pair) else {
        return 0;
    };
    match source {
        1..=9 | 15 | 16 | 21 | 28..=30 | 39 if row == normal => FROST,
        1..=9 | 15 | 16 | 19..=21 | 24 | 26 | 28..=30 | 37 | 39 if row == alternate => BAD,
        24 | 26 | 37 if row == normal => BAD,
        _ => 0,
    }
}

// 70FFC is GU's own row lookup, also used in MonsterWorldV1. Only call
// it for the live, registered D2 actor and a row supplied by this module.
// Copy the key; neither the archive pointer nor GU contact is retained.
fn describe(ctx: &MonsterContext<'_>, row: u16) -> Option<(Mark, u16)> {
    if !on_game_thread() || ctx.kind() != SPECIES || row > ATTACK_BEAM_62_328.0 {
        return None;
    }
    let (key, element, delay) = unsafe {
        let lookup: unsafe extern "C" fn(u32, u32) -> u32 =
            core::mem::transmute(forge::mem::text_addr() + 0x70ffc);
        let record = lookup(ctx.actor_address(), u32::from(row));
        if record == 0 {
            return None;
        }
        let key = (
            u32::from(*((record + 25) as *const u8)),
            ((record + 4) as *const u16).read_unaligned(),
            *((record + 6) as *const u8),
        );
        let delay = (record as *const u16).read_unaligned();
        (key, ((record + 12) as *const u32).read_unaligned(), delay)
    };
    if !matches!(element, 0 | 0x80) {
        return None;
    }
    let mark = Mark {
        key,
        ice: element == 0x80,
        flags: flags(row, phase(ctx)),
    };
    Some((mark, delay))
}

pub(super) fn mark(ctx: &MonsterContext<'_>, row: u16) -> Option<Mark> {
    describe(ctx, row).map(|(mark, _)| mark)
}

pub(super) fn open(ctx: &mut MonsterContext<'_>, channel: AttackChannel, row: u16) {
    let Some((mark, delay)) = describe(ctx, row) else {
        return;
    };
    let previous = ctx.attack_channel(channel).map(|c| c.hit_serial());
    if delay != 0 {
        // MOT 140 opens SDT 10 and 17 at samples 88 and 96. GU 7DD44
        // would subtract the entire clip cursor from their six-frame
        // delays. Start each clock on its own marker, with a fresh serial.
        ctx.open_relative_attack_channel(channel, row, f32::from(delay));
    } else {
        ctx.open_attack_channel_scene_clock(channel, row, 0, 0.);
    }
    let serial = ctx.attack_channel(channel).map(|c| c.hit_serial());
    if serial != previous {
        with_state(ctx, |s| {
            s.volleys.channels[channel as usize] = serial.map(|id| (id, mark))
        });
    }
}

// GU 170758 records the accepted contact ID before the SDK callback.
// Do not amend a newer hit or an unopened ring slot.
unsafe fn current(hunter: u32, serial: u16) -> bool {
    unsafe {
        let end = *((hunter + 12776) as *const u8);
        end < 20 && *((hunter + 12778 + ((u32::from(end) + 19) % 20) * 2) as *const u16) == serial
    }
}

// Elemental damage was already calculated at 1792D8. Only reconcile
// the pending ice value for the same, proven contact. 2EE5AC resolves
// guards before GU 2F331C consumes this field and applies immunities.
// Never set a hunter's active status flags, skill bits or effect timer.
fn ice(hit: &mut HunterHit<'_>, source: Mark) {
    let (flags, element, kind) = hit.attack_flags();
    let frost = source.flags & FROST != 0;
    if (!frost && !source.ice)
        || kind != 2
        || flags & 0x0400_0080 == 0x0400_0080
        || element & 0x4000 != 0
        || element & 0xfc != if source.ice { 0x80 } else { 0 }
    {
        return;
    }
    let Some(resistance) = hit.ice_resist() else {
        return;
    };
    // Frontier's 0x4000 doubles stamina use. GU 2A5D5C / 2A60F8
    // charge ×2 for weak ice (1), ×3 for strong ice (41). Only replace
    // the pending tier GU 179484 would have produced for this hit.
    let expected = match (source.ice, resistance, element & 0x200 != 0) {
        (false, _, _) | (_, 25.., _) | (_, 15.., true) => 0,
        (_, 15.., false) | (_, _, true) => 1,
        _ => 41,
    };
    let requested = if frost && resistance < 15 { 1 } else { 0 };
    if expected != requested && hit.ice() == expected {
        hit.set_ice(requested);
    }
}

pub extern "C" fn hunter_hit(ctx: &MonsterContext<'_>, hit: &mut HunterHit<'_>) {
    let hunter = hit.hunter().actor_address();
    if !on_game_thread() || unsafe { mhgu_sdk::hunter::local() } != Some(hunter) {
        return;
    }
    guarded(hunter);
    let Some(Scene::Quest(quest)) = Scene::current() else {
        return;
    };
    let evade = hit.evade_invulnerability_remaining();
    if ctx.kind() != SPECIES
        || !active(ctx)
        || !DISTRICT_II.numbers().contains(&quest.number())
        || quest.map_id() != MAP
        || quest.area() != 1
        || hit.hunter().area() != 1
        || !unsafe { hit.hunter().is_alive() }
        || !evade.is_finite()
        || evade > 0.
        || unsafe {
            *((hunter + 10058) as *const u8) & 1 != 0 || *((hunter + 12768) as *const u8) == 0
        }
    {
        return;
    }
    let key = (hit.shape_group(), hit.hit_power(), hit.hit_reaction());
    let serial = hit.hit_serial();
    if !unsafe { current(hunter, serial) } {
        return;
    }
    let source = with_state(ctx, |s| {
        let v = &s.volleys;
        // Contacts on the body have a serial available directly in GU.
        // World handles are opaque. Never choose between two different
        // profiles for an indistinguishable live shape/power/reaction.
        for &(id, meta) in v.channels.iter().flatten() {
            if id == serial {
                return (meta.key == key).then_some(meta);
            }
        }
        let mut candidate = None;
        for stamp in v
            .hits
            .iter()
            .filter_map(shots::Live::contact)
            .filter(|m| m.key == key)
        {
            if candidate.is_some_and(|v| v != stamp) {
                return None;
            }
            candidate = Some(stamp);
        }
        candidate
    });
    let Some(source) = source else { return };
    ice(hit, source);
    let flags = source.flags;
    if flags != 0 {
        let mark = Exposure {
            actor: ctx.actor_address(),
            serial,
            corrosion: flags & BAD != 0,
            fatigue: flags & FROST != 0,
            freeze: flags & FREEZE != 0,
        };
        PENDING.with(|p| *p = Some((hunter, mark)));
    }
}
