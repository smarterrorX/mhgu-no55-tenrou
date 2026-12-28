//! Four CommonLarge extension words, little-endian. Only the quest controller
//! chooses an action. A snapshot can overtake its action but cannot enter it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub id: u16,
    pub target: Option<u8>,
    pub yaw: u16,
    pub aim: u16,
    pub brain: u32,
}

#[derive(Default)]
pub struct Stream {
    serial: u16,
    sent: Option<(u16, u16)>,
    inherited: bool,
    peer: Option<u8>,
    newest: Option<(u16, u16, Frame)>,
    entered: Option<(u16, u16)>,
    // GU verifies the sender. Also retain per-hunter replay fences when a
    // controller loses ownership and later regains it during the same hunt.
    high: [Option<u16>; 4],
}
const TAG: u32 = 0xd2_00_0000;
// An inherited motion has no action entry from this sender. A continuation
// can only update an already running matching motion. Never call unpack with it.
const CONTINUATION: u32 = 1 << 20;
pub fn is_action(words: Words) -> bool {
    words[0] & 0xffe00000 == TAG
}

pub fn is_continuation(words: Words) -> bool {
    words[0] & CONTINUATION != 0
}
// Entry serials may skip. Retain the legacy 30 Hz remainder (modulo 15)
// in bits 0..3, encode the half-step in bit 4 and the other half-second
// in bit 5. Every 60 Hz phase is distinct even across u16 rollover.
fn align(next: u16, phase: u8) -> u16 {
    let frame = u16::from(phase % 60);
    let low = (frame / 2) % 15 | (frame & 1) << 4 | (frame / 30) << 5;
    next.wrapping_add(low.wrapping_sub(next) & 63)
}

impl Stream {
    pub fn take_over(&mut self, id: u16, phase: u8) {
        self.peer = None;
        self.entered = None;
        self.newest = None;
        // If GU has already packed the first new action, retain its entry.
        if self.sent.is_some_and(|(current, _)| current == id) {
            return;
        }
        let next = self.serial.wrapping_add(1);
        self.serial = align(next, phase);
        self.sent = Some((id, self.serial));
        self.inherited = true;
    }

    pub fn relinquish(&mut self) {
        self.sent = None;
        self.inherited = false;
    }

    #[cfg(test)]
    pub fn encode(&mut self, frame: Frame, snapshot: bool) -> Option<Words> {
        self.encode_phase(frame, snapshot, None)
    }

    pub fn phase(&self) -> Option<u8> {
        self.entered.map(|(_, start)| {
            (2 * ((start & 15) % 15) + ((start >> 4) & 1) + 30 * ((start >> 5) & 1)) as u8
        })
    }

    // Only an action entry can adjust the receiver clock.
    pub fn encode_phase(
        &mut self,
        frame: Frame,
        snapshot: bool,
        phase: Option<u8>,
    ) -> Option<Words> {
        let mut serial = self.serial.wrapping_add(1);
        if !snapshot && let Some(tick) = phase {
            serial = align(serial, tick);
        }
        let entry = if snapshot {
            let (id, start) = self.sent?;
            if id != frame.id {
                return None;
            }
            start
        } else {
            self.inherited = false;
            self.sent = Some((frame.id, serial));
            serial
        };
        self.serial = serial;
        self.peer = None;
        Some([
            TAG | u32::from(frame.id)
                | (frame.target.map_or(0, |i| u32::from(i) + 1) << 16)
                | (u32::from(snapshot) << 19)
                | if self.inherited { CONTINUATION } else { 0 },
            u32::from(serial) | (u32::from(entry) << 16),
            frame.brain,
            u32::from(frame.yaw) | (u32::from(frame.aim) << 16),
        ])
    }

    pub fn accept(&mut self, peer: u8, action: Option<u16>, words: Words) -> Option<Frame> {
        let [head, timing, brain, pose] = words;
        let id = head as u16;
        let target = ((head >> 16) & 7) as u8;
        let serial = timing as u16;
        let entry = (timing >> 16) as u16;
        let snapshot = head & (1 << 19) != 0;
        let continuation = is_continuation(words);
        if !is_action(words)
            || (continuation && !snapshot)
            || target > 4
            || snapshot != action.is_none()
            || action.is_some_and(|a| a != id)
            || (!snapshot && entry != serial)
            || (snapshot && serial.wrapping_sub(entry) as i16 <= 0)
        {
            return None;
        }
        let fence = self.high.get_mut(usize::from(peer))?;
        if self.peer != Some(peer) {
            if fence.is_some_and(|old| serial.wrapping_sub(old) as i16 <= 0) {
                return None;
            }
            self.peer = Some(peer);
            self.entered = None;
            self.newest = None;
        }
        let key = (id, entry);
        if let Some((last, start, latest)) = self.newest {
            if serial.wrapping_sub(last) as i16 <= 0 {
                if !snapshot && key == (latest.id, start) && self.entered != Some(key) {
                    self.entered = Some(key);
                    return Some(latest);
                }
                return None;
            }
            if snapshot && key != (latest.id, start) && entry.wrapping_sub(last) as i16 <= 0 {
                return None;
            }
        }
        let frame = Frame {
            id,
            target: target.checked_sub(1),
            yaw: pose as u16,
            aim: (pose >> 16) as u16,
            brain,
        };
        *fence = Some(serial);
        self.newest = Some((serial, entry, frame));
        self.serial = serial;
        self.relinquish();
        if !snapshot || continuation {
            self.entered = Some(key);
        }
        (self.entered == Some(key)).then_some(frame)
    }
}
// Optional second half of a shoulder snapshot. It is advisory, never an
// action entry. A late packet from the *same* repeated slot must not move
// the new actor. Bind it to the exact accepted snapshot and controller.
const SHOULDER: u32 = 0xd255_0000;
pub fn is_shoulder(words: Words) -> bool {
    words[0] & 0xffff_0000 == SHOULDER
}

pub fn shoulder(words: Words, [x, _, z]: [f32; 3]) -> Option<Words> {
    let id = words[0] as u16;
    let [group, slot] = id.to_le_bytes();
    (is_action(words)
        && words[0] & (1 << 19) != 0
        && group == 3
        && matches!(slot, 132 | 139 | 156 | 157))
    .then_some([SHOULDER | u32::from(id), words[1], x.to_bits(), z.to_bits()])
}

impl Stream {
    pub fn shoulder_target(&self, peer: u8, current: u16, words: Words) -> Option<[f32; 2]> {
        let (serial, entry, frame) = self.newest?;
        (self.peer == Some(peer)
            && self.entered == Some((current, entry))
            && frame.id == current
            && words[0] == SHOULDER | u32::from(current)
            && words[1] == (u32::from(entry) << 16 | u32::from(serial)))
        .then_some([f32::from_bits(words[2]), f32::from_bits(words[3])])
    }
}

// Coalesce simultaneous hits. Publish the first change immediately, bound
// subsequent type-2 traffic and repeat settled state at 6, 18 and 90 frames.
// Never carry queued work across controllers, death, or a new spawn.
#[derive(Default)]
pub struct StatusNotices {
    owner: Option<u8>,
    wait: f32,
    detail_debt: f32,
    present: u8,
    four_melee: f32,
    pending: bool,
    echoes: [Option<f32>; 2],
    refresh: Option<f32>,
}
const STATUS_INTERVAL: f32 = 90.;
impl StatusNotices {
    // Keep GU's native type 2 for every damage tick. After two consecutive
    // full reports, send the extra part header and receipt at up to 10 Hz
    // during a sustained melee burst. The usual 6/18-frame echoes carry the
    // settled state even if the last hit only needed a native report.
    pub fn full_report(&mut self, melee_burst: bool) -> bool {
        if !melee_burst {
            self.detail_debt = 0.;
            return true;
        }
        if self.detail_debt > 6. {
            return false;
        }
        self.detail_debt += 6.;
        true
    }

    // A rapid owner counter already requested a cumulative report. In a
    // confirmed melee burst let it use the first two detail slots.
    // GU HP and rage keep their usual cadence. Full reports for all other
    // contexts cancel this reservation unconditionally.
    pub fn counter_sent(&mut self, sender: u8) {
        if self.owner == Some(sender) && self.detail_debt == 0. {
            // Two six-frame slots, plus the advance on this same tick.
            self.detail_debt = 2. * 6. + 1.;
        }
    }

    // Only three or four confirmed melee hunters can share detail credit.
    // A brief cart can leave three attacking. Remember an all-melee roster
    // from faint through the cart ride and walk back (29-37 s observed).
    // A swap, an unknown class or a handoff cancels it immediately.
    pub fn melee_window(&mut self, live: u8, (here, melee): (u8, u8), dt: f32) -> bool {
        let prev = core::mem::replace(&mut self.present, here);
        if here != melee || here & !live != 0 || here.count_ones() < 3 {
            self.four_melee = 0.;
            return false;
        }
        if here == live {
            self.four_melee = if live == 15 { 40. * 60. } else { 0. };
            return here == prev;
        }
        if prev != here && prev != live {
            self.four_melee = 0.;
        }
        self.four_melee = (self.four_melee - dt).max(0.);
        here == prev && self.four_melee > 0.
    }

    // The controller can leave before its next tick. Never postpone an
    // already settled HP loss behind the cooldown of a previous update.
    // All contacts settled by GU in this same tick still share one send.
    pub fn damage_committed(&mut self) {
        self.wait = 0.;
    }

    pub fn advance(&mut self, owner: Option<u8>, changed: bool, frames: f32) -> bool {
        if owner != self.owner {
            *self = Self {
                owner,
                ..Self::default()
            };
        }
        if owner.is_none() {
            return false;
        }
        // At low FPS each update must drain more game frames. Keep the
        // extra packets proportional to send opportunities, even after a stall.
        self.detail_debt = (self.detail_debt - frames.min(1.)).max(0.);
        self.wait = (self.wait - frames).max(0.);
        self.pending |= changed;
        if self.pending && self.wait == 0. {
            self.pending = false;
            self.wait = 2.;
            self.echoes = [Some(18.), Some(6.)];
            self.refresh = Some(STATUS_INTERVAL);
            return true;
        }
        if let Some(left) = self.refresh.as_mut() {
            *left -= frames;
            if *left <= 0. && !self.pending && self.wait == 0. {
                *left = STATUS_INTERVAL;
                self.wait = 2.;
                return true;
            }
        }
        // Keep the long retry first even after a large frame step.
        for echo in &mut self.echoes {
            if let Some(left) = echo {
                *left -= frames;
                if *left <= 0. && !self.pending {
                    *echo = None;
                    self.wait = 2.;
                    return true;
                }
            }
        }
        false
    }
}

// A departing controller can leave a live uPlayerQuest in the arena.
// A valid actor and 90 stable frames do not establish a live connection.
// Only filter *voluntary* transfers. Native migration must remain possible.
#[derive(Default)]
pub struct Controllers(u8);
impl Controllers {
    pub fn observe(&mut self, owner: Option<u8>) {
        if let Some(slot @ 0..=3) = owner {
            self.0 |= 1 << slot;
        }
    }
    pub fn can_offer(&self, slot: u8) -> bool {
        slot < 4 && self.0 & (1 << slot) == 0
    }
}

// One handoff opportunity in the non-attacking opening. Use quest roster
// order among live hunters physically in the arena, never a fixed member.
// Do not follow later membership changes after any handoff or first hit.
#[derive(Default)]
pub struct Opening {
    observed: Option<(u8, u8)>,
    frames: f32,
    done: bool,
}
impl Opening {
    pub fn advance(
        &mut self,
        owner: Option<u8>,
        present: u8,
        frames: f32,
        stop: bool,
    ) -> Option<u8> {
        self.done |= stop;
        if self.done {
            return None;
        }
        let Some(from) = owner.filter(|&i| {
            i < 4 && present & (1 << i) != 0 && present < 16 && present.count_ones() >= 2
        }) else {
            self.observed = None;
            self.frames = 0.;
            return None;
        };
        let group = Some((from, present));
        if self.observed != group {
            self.frames = 0.;
            self.observed = group;
        }
        self.frames += frames;
        let to = present.trailing_zeros() as u8;
        if self.frames < 42. || to == from {
            return None;
        }
        self.done = true;
        Some(to)
    }
}

// A remote hunter must stay in the arena for a second and a half. Never switch
// during a burst of damage, with a transient party, or on a stale role.
#[derive(Default)]
pub struct Relay {
    pair: Option<(u8, u8)>,
    age: f32,
    quiet: f32,
}
impl Relay {
    pub fn advance(
        &mut self,
        owner: Option<u8>,
        present: u8,
        changed: bool,
        dt: f32,
    ) -> Option<u8> {
        let Some(from) = owner.filter(|&i| i < 4 && present & (1 << i) == 0) else {
            *self = Self::default();
            return None;
        };
        if present.count_ones() != 1 || present > 8 {
            *self = Self::default();
            return None;
        }
        let to = present.trailing_zeros() as u8;
        if self.pair != Some((from, to)) {
            *self = Self {
                pair: Some((from, to)),
                ..Self::default()
            };
        }
        self.age += dt;
        self.quiet = if changed { 0. } else { self.quiet + dt };
        if self.age >= 90. && self.quiet >= 60. {
            *self = Self::default();
            Some(to)
        } else {
            None
        }
    }
}

// CBA54 interleaves each stagger count with only twelve durability bits.
// Bind the missing high bits to the exact native state, never to a guessed hit.
const PARTS: u32 = 0xe6000000;
type Parts = [u16; 7];
type Words = [u32; 4];

#[path = "wire/rage.rs"]
pub mod rage;

// The header and receipt can arrive in either order. Advance replay
// fences independently for each sender, including after a handoff.
#[derive(Default)]
struct Channel {
    high: [Option<u16>; 4],
    pending: Option<(u8, Words)>,
    age: f32,
}

impl Channel {
    fn receive(&mut self, peer: u8, data: Words) {
        let serial = data[0] as u16;
        if let Some(last) = self.high.get_mut(usize::from(peer))
            && last.is_none_or(|old| serial.wrapping_sub(old) as i16 > 0)
        {
            *last = Some(serial);
            self.pending = Some((peer, data));
            self.age = 0.;
        }
    }
}

#[derive(Default)]
pub struct PartStream {
    spawn: Option<(u16, u8)>,
    maximum: Option<u32>,
    serial: u16,
    header: Channel,
    receipt: Channel,
    limit: Option<Parts>,
    reported: Option<(u8, u16)>,
    previous: Option<(u8, Record)>,
    local: Option<handoff::LocalHits>,
    credit: Option<handoff::Counter>,
    late: Option<handoff::Late>,
    previous_roster: Option<(u8, u8, f32)>,
    recent: [Option<(u8, u16, Record)>; handoff::HISTORY],
}

#[path = "handoff.rs"]
mod handoff;
pub use handoff::{Balance, Group, PartEffect, Record, Shot};

fn low_key(values: Parts) -> u16 {
    let mut key = 0x5105u16;
    for n in values {
        key = (key ^ (n & 4095)).wrapping_mul(40503).rotate_left(5);
    }
    key
}

fn counts(stagger: [u8; 7]) -> u32 {
    stagger
        .iter()
        .enumerate()
        .fold(0, |v, (i, &n)| v | (u32::from(n) << (4 * i)))
}

impl PartStream {
    // Native set/revision qualify every private receipt. Keeping the same
    // address, controller, HP and parts cannot carry debt to another spawn.
    pub fn bind_spawn(&mut self, set: u16, revision: u8) -> bool {
        let key = (set, revision);
        if self.spawn == Some(key) {
            return false;
        }
        let replaced = self.spawn.replace(key).is_some();
        self.discard_pending();
        replaced
    }

    pub fn scope(&self) -> Option<(u16, u8, u32)> {
        self.spawn
            .map(|(set, revision)| (set, revision, self.maximum()))
    }

    // The host's actual HP scale is reflected in the GU actor. Invalidate
    // any in-flight pair if that actor changes scale, retaining replay fences.
    pub fn set_maximum(&mut self, maximum: u32) {
        if self.maximum() != maximum {
            self.discard_pending();
            self.maximum = Some(maximum);
        }
    }

    // Do not reset per-peer replay watermarks or manufacture a new serial.
    fn discard_pending(&mut self) {
        self.previous = None;
        self.local = None;
        self.previous_roster = None;
        self.credit = None;
        self.late = None;
        self.recent = Default::default();
        self.header.pending = None;
        self.receipt.pending = None;
    }

    fn maximum(&self) -> u32 {
        self.maximum.unwrap_or(handoff::BASE_HP)
    }

    pub fn encode(&mut self, hp: u32, stagger: [u8; 7], parts: Parts) -> Option<Words> {
        if hp == 0 || stagger.iter().any(|&n| n > 14) || parts.iter().any(|&n| n > 32767) {
            return None;
        }
        self.serial = self.serial.wrapping_add(1);
        let key = u32::from(low_key(parts));
        let mut high = (key >> 8) << 24;
        for (i, n) in parts.into_iter().enumerate() {
            high |= u32::from(n >> 12) << (3 * i);
        }
        let mut header = [
            PARTS | (key & 255) << 16 | u32::from(self.serial),
            hp,
            counts(stagger),
            high,
        ];
        // A scaled receipt may borrow only unused durability bits. Retain
        // the legacy repair path for any table actually using those bits.
        if high & 0x00ff_ffff == 0 {
            handoff::bind_maximum(&mut header, self.maximum());
        }
        Some(header)
    }

    pub fn receive(&mut self, peer: u8, data: Words) {
        match data[0] & 0xff00_0000 {
            handoff::RECEIPT | handoff::SCALED => self.receipt.receive(peer, data),
            PARTS if data[1] != 0 && data[3] & handoff::EXTENDED != 0 => {
                self.header.receive(peer, data)
            }
            PARTS if data[1] != 0 && data[2] >> 28 == 0 && data[3] & 0xe00000 == 0 => {
                self.header.receive(peer, data)
            }
            _ => {}
        }
    }

    // First tick precedes status replication. Discard an update if local
    // capacity is unknown, the native low bits lag it, or a count differs.
    pub fn complete(
        &mut self,
        peer: Option<u8>,
        hp: u32,
        stagger: [u8; 7],
        parts: Parts,
    ) -> Option<Parts> {
        if self.limit.is_none() && parts.iter().all(|&v| v > 0 && v < 32768) {
            self.limit = Some(parts);
        }
        let (sender, words) = self.header.pending?;
        if peer != Some(sender) {
            self.header.pending = None;
            return None;
        }
        if words[3] & handoff::EXTENDED != 0 {
            // Scaled No.55 counters fit the native low 12 bits.
            return None;
        }
        let key = (words[0] >> 16 & 255) | (words[3] >> 24) << 8;
        if hp != words[1] || counts(stagger) != words[2] || u32::from(low_key(parts)) != key {
            return None;
        }
        let mut next = parts;
        let limit = self.limit?;
        for (i, n) in next.iter_mut().enumerate() {
            let full = (*n & 4095) | (((words[3] >> (3 * i)) as u16 & 7) << 12);
            if full > limit[i] || (*n > 4095 && *n != full) {
                return None;
            }
            *n = full;
        }
        (next != parts).then_some(next)
    }
}

#[cfg(test)]
#[path = "wire/tests.rs"]
mod tests;
