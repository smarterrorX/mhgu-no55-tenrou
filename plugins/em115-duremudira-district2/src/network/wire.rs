//! District II payload. Native routing supplies the enemy set, revision,
//! sender and area. An extension never represents HP or a damage order.
use crate::brain;

type Words = [u32; 4];
const TAG: u32 = 0xe500_0003; // Signature E5, reserved bit 23 clear, GU group 3.
const ENTRY: u32 = 0;
const STATE: u32 = 1;
const POSE: u32 = 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Frame {
    pub slot: u8,
    pub target: Option<u8>,
    pub opened: bool,
    pub brain: u32,
    pub yaw: u16,
    pub aim: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Header {
    slot: u8,
    target: Option<u8>,
    opened: bool,
    inherited: bool,
    generation: u16,
    sample: u16,
}

impl Header {
    fn encode(self, kind: u32, body: [u32; 2]) -> Words {
        let [a, b] = body;
        [
            TAG | (u32::from(self.slot) << 8)
                | (self.target.map_or(0, |t| u32::from(t) + 1) << 16)
                | (u32::from(self.opened) << 19)
                | (u32::from(self.inherited) << 20)
                | (kind << 21),
            u32::from(self.generation) | (u32::from(self.sample) << 16),
            a,
            b,
        ]
    }

    fn decode(words: Words, slot: u8) -> Option<(Self, u32)> {
        let [bits, order, ..] = words;
        let kind = (bits >> 21) & 3;
        let target = ((bits >> 16) & 7) as u8;
        let inherited = bits & (1 << 20) != 0;
        let sample = (order >> 16) as u16;
        if !brain::valid(slot)
            || bits & 0xff80_00ff != TAG
            || (bits >> 8) as u8 != slot
            || target > 4
            || kind > POSE
            || (sample == 0) != (kind == ENTRY)
            || (kind == ENTRY && inherited)
        {
            return None;
        }
        Some((
            Self {
                slot,
                target: target.checked_sub(1),
                opened: bits & (1 << 19) != 0,
                inherited,
                generation: order as u16,
                sample,
            },
            kind,
        ))
    }

    fn frame(self, words: Words) -> Frame {
        Frame {
            slot: self.slot,
            target: self.target,
            opened: self.opened,
            brain: words[2],
            yaw: words[3] as u16,
            aim: (words[3] >> 16) as u16,
        }
    }
}

/// Compact poses apply only to the opening, phase sequence and flight.
/// Quantize by halves in world space and quarters in GU simulation frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    pub elapsed: f32,
    pub position: [f32; 3],
}

pub(super) fn paired(slot: u8) -> bool {
    (brain::IDLE..=brain::AWAKEN).contains(&slot)
        || (brain::capture::FIRST..=brain::capture::MISS).contains(&slot)
        || brain::airborne(slot)
        || matches!(slot, brain::AIR_WAIT | brain::AIR_FINISH | brain::ICE_LAND)
}

impl Pose {
    pub fn crosses_time(self, before: f32, visible: bool) -> bool {
        visible && before.is_finite() && before >= 0. && self.elapsed > before
    }

    fn valid(self) -> bool {
        let [x, y, z] = self.position;
        (0.0..=16_383.75).contains(&self.elapsed)
            && (-500.0..=10_240.0).contains(&y)
            && x.abs() <= 2800.
            && z.abs() <= 2770.
            && x.abs() + z.abs() <= 5100.
    }

    fn encode(self) -> Option<[u32; 2]> {
        let [x, y, z] = self.position;
        let half = |v: f32| u32::from((v * 2.) as i16 as u16);
        self.valid().then(|| {
            [
                (self.elapsed * 4.) as u32 | (half(y) << 16),
                half(x) | (half(z) << 16),
            ]
        })
    }

    fn decode(words: Words) -> Option<Self> {
        let half = |v: u32| f32::from(v as i16) * 0.5;
        let value = Self {
            elapsed: f32::from(words[2] as u16) * 0.25,
            position: [half(words[3]), half(words[2] >> 16), half(words[3] >> 16)],
        };
        value.valid().then_some(value)
    }
}

#[derive(Default)]
pub(super) struct Sender {
    generation: u16,
    sample: u16,
    current: Option<(u8, bool)>,
}

impl Sender {
    pub fn release(&mut self) {
        self.current = None;
    }

    fn begin(&mut self, slot: u8, inherited: bool) {
        self.generation = self.generation.wrapping_add(1);
        self.sample = 0;
        self.current = Some((slot, inherited));
    }

    /// GU packs the action *before* the first local observe(slot, seed).
    /// The first later snapshot carries the post-entry brain, never a new entry.
    pub fn send(
        &mut self,
        frame: Frame,
        entry: bool,
        pose: Option<Pose>,
    ) -> Option<(Words, Option<Words>)> {
        if !brain::valid(frame.slot)
            || frame.target.is_some_and(|t| t >= 4)
            || pose.is_some() != (!entry && paired(frame.slot))
        {
            return None;
        }
        let position = match pose {
            Some(p) if brain::capture::valid_time(frame.slot, p.elapsed) => Some(p.encode()?),
            Some(_) => return None,
            None => None,
        };
        if entry {
            self.begin(frame.slot, false);
        } else {
            // GU does not send a new action for a controller-only handoff.
            if !self.current.is_some_and(|(id, _)| id == frame.slot) {
                self.begin(frame.slot, true);
            }
            self.sample = self.sample.wrapping_add(1).max(1);
        }
        let header = Header {
            slot: frame.slot,
            target: frame.target,
            opened: frame.opened,
            generation: self.generation,
            sample: self.sample,
            inherited: self.current?.1,
        };
        let state = [
            frame.brain,
            u32::from(frame.yaw) | (u32::from(frame.aim) << 16),
        ];
        Some((
            header.encode(if entry { ENTRY } else { STATE }, state),
            position.map(|p| header.encode(POSE, p)),
        ))
    }
}

#[derive(Clone, Copy)]
enum Half {
    State(Frame),
    Pose(Pose),
}

#[derive(Default)]
pub(super) struct Receiver {
    // Keep per-controller ordering even when control moves A -> B -> A.
    high: [Option<u16>; 4],
    active: Option<(u8, Header)>,
    waiting: [Option<(u8, Header, Half)>; 2],
}

fn newer(a: u16, b: u16) -> bool {
    (a.wrapping_sub(b) as i16) > 0
}

impl Receiver {
    /// Entering an unrelated native state fences both halves, not the
    /// per-controller watermarks. Only a new spawn resets those.
    pub fn release(&mut self) {
        self.active = None;
        self.waiting = [None; 2];
    }

    pub fn select(&mut self, peer: Option<u8>) {
        if self.active.is_some_and(|(owner, _)| Some(owner) != peer) {
            self.active = None;
        }
        for item in &mut self.waiting {
            if item.is_some_and(|(owner, _, _)| Some(owner) != peer) {
                *item = None;
            }
        }
    }

    /// Semantic checks run before a serial is consumed. Non-continuation
    /// snapshots cannot overtake or replace the actual type-1 action.
    pub fn accept(
        &mut self,
        peer: u8,
        slot: u8,
        entry: bool,
        words: Words,
        valid: impl Fn(Frame) -> bool,
    ) -> Option<(Frame, Option<Pose>)> {
        let (h, kind) = Header::decode(words, slot)?;
        if entry != (kind == ENTRY) || (kind == POSE && !paired(slot)) {
            return None;
        }
        let watermark = self.high.get_mut(usize::from(peer))?;
        if let Some((owner, current)) = self.active
            && owner == peer
            && h.generation == current.generation
        {
            if entry
                || h.slot != current.slot
                || h.inherited != current.inherited
                || !newer(h.sample, current.sample)
            {
                return None;
            }
        } else if (!entry && !h.inherited)
            || watermark.is_some_and(|last| !newer(h.generation, last))
        {
            return None;
        }
        let half = if kind == POSE {
            let p = Pose::decode(words)?;
            if !brain::capture::valid_time(slot, p.elapsed) {
                return None;
            }
            Half::Pose(p)
        } else {
            let state = h.frame(words);
            if !valid(state) {
                return None;
            }
            Half::State(state)
        };
        let complete = if !entry && paired(slot) {
            // Allow one adjacent incomplete sample. An orphan with a high
            // serial must not consume the watermark or stall a valid pair.
            let previous = self
                .waiting
                .iter()
                .flatten()
                .find(|&&(owner, key, _)| owner == peer && key == h);
            if let Some(&(_, _, value)) = previous {
                match (value, half) {
                    (Half::State(s), Half::Pose(p)) | (Half::Pose(p), Half::State(s)) => {
                        (s, Some(p))
                    }
                    _ => return None,
                }
            } else {
                self.waiting.rotate_right(1);
                self.waiting[0] = Some((peer, h, half));
                return None;
            }
        } else {
            let Half::State(s) = half else { return None };
            (s, None)
        };
        *watermark = Some(h.generation);
        self.active = Some((peer, h));
        for item in &mut self.waiting {
            if !item.is_some_and(|(owner, key, _)| {
                owner == peer
                    && key.generation == h.generation
                    && key.slot == h.slot
                    && newer(key.sample, h.sample)
            }) {
                *item = None;
            }
        }
        Some(complete)
    }
}
