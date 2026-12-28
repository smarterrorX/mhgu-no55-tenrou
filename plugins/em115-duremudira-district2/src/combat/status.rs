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
    capture::reset();
    PENDING.with(|p| *p = None);
}
pub fn destroyed(actor: u32) {
    capture::destroyed(actor);
    PENDING.with(|p| {
        p.take_if(|(_, mark)| mark.actor == actor);
    });
}
pub fn guarded(hunter: u32) {
    capture::blocked(hunter);
    PENDING.with(|p| {
        p.take_if(|(owner, _)| *owner == hunter);
    });
}
pub fn take_exposure(hunter: u32) -> Option<Exposure> {
    if hunter == 0 || !on_game_thread() {
        return None;
    }
    capture::settled(hunter);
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
    if row == ATTACK_THAW_FIELD_0.0 || row == ATTACK_THAW_FIELD_1.0 {
        return BAD;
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
    if !on_game_thread() || ctx.kind() != SPECIES || row > ATTACK_THAW_FIELD_1.0 {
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

pub(super) fn hde_delay(ctx: &MonsterContext<'_>, row: u16) -> Option<u16> {
    describe(ctx, row).map(|(_, delay)| delay)
}

pub(super) fn mark(ctx: &MonsterContext<'_>, row: u16) -> Option<Mark> {
    describe(ctx, row).map(|(mark, _)| mark)
}

/// SDT 10 is an attached volume that survives an action change. SDT
/// 17, 27 and 28 belong to the action. Keep their clocks independent
/// of the player's camera rate and the current MOT cursor.
#[derive(Default)]
pub(super) struct BodyClock {
    strikes: Vec<Body>,
}

struct Body {
    row: u16,
    channel: AttackChannel,
    mark: Mark,
    age: f32,
    start: f32,
    stop: f32,
    delay: u16,
    serial: Option<u16>,
    handle: Option<u32>,
}

impl Body {
    fn independent(&self) -> bool {
        self.row == ATTACK_SDT_10.0
    }

    fn finish(&mut self, ctx: &mut MonsterContext<'_>) {
        if let Some(id) = self.handle.take() {
            ctx.cancel_world_attack(id);
        } else if !self.independent()
            && let Some(id) = self.serial
        {
            if ctx
                .attack_channel(self.channel)
                .is_some_and(|hit| hit.hit_serial() == id)
            {
                ctx.close_attack_channel(self.channel);
            }
            with_state(ctx, |s| {
                s.volleys.channels[self.channel as usize].take_if(|(old, _)| *old == id);
            });
        }
    }

    fn begin(&mut self, ctx: &mut MonsterContext<'_>, life: crate::Instance) -> bool {
        if self.independent() {
            // GU 76618 clears both inline channels on a change of action.
            // MWD1 attached follows the original live bones independently.
            // Do not modify GU's counter or guess an ID on re-entry.
            let before = serial_cursor();
            self.handle = ctx.spawn_attached_attack_with_handle(self.row, f32::from(self.delay));
            if self.handle.is_none() || !life.current() {
                return false;
            }
            if let (Some((ptr, n)), Some((now, next))) = (before, serial_cursor())
                && ptr == now
                && next == if n >= 59999 { 0 } else { n + 1 }
            {
                self.serial = Some(next);
            }
            return true;
        }
        let previous = ctx.attack_channel(self.channel).map(|h| h.hit_serial());
        if self.delay != 0 {
            ctx.open_relative_attack_channel(self.channel, self.row, 0.);
        } else {
            ctx.open_attack_channel_scene_clock(self.channel, self.row, 0, 0.);
        }
        if !life.current() {
            return false;
        }
        let Some(contact) = ctx
            .attack_channel(self.channel)
            .filter(|h| Some(h.hit_serial()) != previous)
        else {
            return false;
        };
        contact.set_window(0., self.stop - self.age);
        let serial = contact.hit_serial();
        self.serial = Some(serial);
        with_state(ctx, |s| {
            s.volleys.channels[self.channel as usize] = Some((serial, self.mark));
        });
        true
    }
}

// 168C0C..168C3C allocates the serial at GU 16B920 via the collision
// manager. The SDK's attached handle intentionally does not expose an
// object address. Read the counter only across one synchronous allocation.
fn serial_cursor() -> Option<(u32, u16)> {
    let p = unsafe { ((forge::mem::text_addr() + 0x1857830) as *const u32).read_volatile() };
    (p != 0).then(|| (p, unsafe { ((p + 0x202c) as *const u16).read_volatile() }))
}

fn queue(ctx: &MonsterContext<'_>, row: u16, channel: AttackChannel, mark: Mark, delay: u16) {
    // B0890 stores the actual playback speed at status +920. The
    // precomputed interval is never changed by a subsequent phase.
    let source = if row == ATTACK_SDT_10.0 {
        10
    } else if row == ATTACK_SDT_17.0 {
        17
    } else if row == ATTACK_SDT_27.0 {
        27
    } else {
        28
    };
    let p = unsafe { ((ctx.actor_address() + 5160) as *const u32).read_unaligned() };
    if p == 0 {
        return;
    }
    let speed = unsafe { ((p + 920) as *const f32).read_unaligned() };
    let Some(span) = super::shell_time::district(source, speed) else {
        return;
    };
    let entry = Body {
        row,
        channel,
        mark,
        delay,
        age: 0.,
        start: span.start,
        stop: span.end,
        serial: None,
        handle: None,
    };
    with_state(ctx, |s| s.volleys.direct.strikes.push(entry));
}

pub(super) fn enter(ctx: &MonsterContext<'_>) {
    // combat::enter closes GU's inline contacts. A retained MWD1 field
    // may outlast this transition and must not be re-created or retagged.
    with_state(ctx, |s| s.volleys.direct.strikes.retain(Body::independent));
}

pub(super) fn clear(ctx: &MonsterContext<'_>, clock: &mut BodyClock) {
    for timed in clock.strikes.drain(..) {
        if let Some(id) = timed.handle {
            ctx.cancel_world_attack(id);
        }
    }
}

pub(super) fn advance(ctx: &mut MonsterContext<'_>, life: crate::Instance, dt: f32) {
    if !dt.is_finite() || dt <= 0. {
        return;
    }
    let mut work = with_state(ctx, |s| mem::take(&mut s.volleys.direct.strikes));
    if work.is_empty() {
        return;
    }
    work.retain_mut(|timed| {
        if !life.current() {
            return false;
        }
        timed.age += dt;
        if timed.age >= timed.stop {
            timed.finish(ctx);
            return false;
        }
        timed.age < timed.start
            || timed.handle.is_some()
            || timed.serial.is_some()
            || timed.begin(ctx, life)
    });
    if life.current() {
        with_state(ctx, |s| {
            work.append(&mut s.volleys.direct.strikes);
            s.volleys.direct.strikes = work;
        });
    }
}

pub(super) fn open(ctx: &mut MonsterContext<'_>, channel: AttackChannel, row: u16) {
    let Some(life) = crate::Instance::of(ctx) else {
        return;
    };
    let Some((mark, delay)) = describe(ctx, row) else {
        return;
    };
    if !life.current() {
        return;
    }
    if [
        ATTACK_SDT_10.0,
        ATTACK_SDT_17.0,
        ATTACK_SDT_27.0,
        ATTACK_SDT_28.0,
    ]
    .contains(&row)
    {
        queue(ctx, row, channel, mark, delay);
        return;
    }
    let previous = ctx.attack_channel(channel).map(|c| c.hit_serial());
    if delay != 0 {
        // Preserve relative HDE timing for other bound, nonzero delays.
        ctx.open_relative_attack_channel(channel, row, f32::from(delay));
    } else {
        ctx.open_attack_channel_scene_clock(channel, row, 0, 0.);
    }
    if !life.current() {
        return;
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
pub(super) unsafe fn current(hunter: u32, serial: u16) -> bool {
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
    // Same one-contact ceiling as No.55. GU still owns payment,
    // invulnerability, guards and the independent corrosion clock.
    if ctx.kind() == SPECIES && (1..=120).contains(&hit.hit_power()) {
        hit.limit_pending_damage(149);
    }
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
        for strike in &v.direct.strikes {
            if strike.independent() && strike.serial == Some(serial) && strike.handle.is_some() {
                return (strike.mark.key == key).then_some(strike.mark);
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
    capture::offered(ctx, hit);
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
