//! The tail of macro 14 calls 81 00. Each slot identifies a specific
//! attempt, including a frozen direction, without a new random draw.
use super::{DISCHARGE, FINAL_RESTORE, RESTORE};

pub const FIRST: u8 = 244;
pub const HIT: u8 = 253;
pub const MISS: u8 = 254;

pub fn attempt(slot: u8) -> bool {
    (FIRST..HIT).contains(&slot)
}

pub fn timed(slot: u8) -> bool {
    attempt(slot) || slot == MISS
}

pub fn clips(slot: u8) -> &'static [u16] {
    match slot {
        244 => &[7, 95, 109],
        245 => &[104, 95, 109],
        246 => &[105, 95, 109],
        247 | 249 | 251 => &[111, 127, 109],
        248 | 250 | 252 => &[112, 127, 109],
        HIT => &[113],
        MISS => &[110, 129, 130, 70],
        _ => &[],
    }
}

pub fn follows(previous: u8, next: u8, phase: u8) -> bool {
    match next {
        244..=246 => matches!(previous, RESTORE | DISCHARGE | FINAL_RESTORE),
        247..=248 => matches!(previous, 244..=246),
        249..=250 => phase != 0 && matches!(previous, 247..=248),
        251..=252 if phase == 0 => matches!(previous, 247..=248),
        251..=252 => matches!(previous, 249..=250),
        HIT => attempt(previous),
        MISS => matches!(previous, 251..=252),
        _ => false,
    }
}

// PC 117D15C0 + 28 has zero forward tolerance. The unsigned difference
// selects 111 at or above half a turn, 112 below it (including zero).
pub fn retry(previous: u8, phase: u8, yaw: i16) -> Option<u8> {
    let first = match previous {
        244..=246 => 247,
        247..=248 if phase != 0 => 249,
        247..=250 => 251,
        251..=252 => return Some(MISS),
        _ => return None,
    };
    Some(first + u8::from(yaw >= 0))
}

pub fn forward(clip: u16, before: f32, now: f32, rate: f32) -> f32 {
    let (start, end, per_frame) = match clip {
        111 | 112 => (16., 60., 32.),
        113 => (90., 128., 50.),
        _ => return 0.,
    };
    if !before.is_finite() || !now.is_finite() || !rate.is_finite() || rate <= 0. {
        return 0.;
    }
    (now.min(end) - before.max(start)).max(0.) * per_frame / rate
}

// Only the new timed slots use bit 15 of the existing quarter-frame pose
// clock. A value below it is time in the lead-in. A set bit means time
// since MOT 109 or 129 began. GU's own action and motion cursors never change.
const EPOCH: f32 = 8192.;
const LEAD_LIMIT: f32 = 256.;

fn limit(slot: u8) -> f32 {
    if slot == MISS { 512. } else { 64. }
}

pub fn valid_time(slot: u8, wire: f32) -> bool {
    !timed(slot)
        || (0.0..=LEAD_LIMIT).contains(&wire)
        || (EPOCH..=EPOCH + limit(slot)).contains(&wire)
}

#[derive(Default)]
pub struct Clock {
    origin: Option<f32>,
    pending: Option<f32>,
}

impl Clock {
    pub fn start(&mut self, slot: u8, clip: u16, now: f32) {
        if self.origin.is_none()
            && ((attempt(slot) && clip == 109) || (slot == MISS && clip == 129))
        {
            self.origin = Some(now - self.pending.unwrap_or(0.));
        }
    }

    pub fn report(&self, slot: u8, now: f32) -> f32 {
        if !timed(slot) {
            return now;
        }
        self.origin.map_or(now.min(LEAD_LIMIT), |start| {
            EPOCH + (now - start).clamp(0., limit(slot))
        })
    }

    pub fn correct(&mut self, slot: u8, wire: f32, now: f32) -> Option<f32> {
        if !valid_time(slot, wire) {
            return None;
        }
        if !timed(slot) || wire < EPOCH {
            return (self.origin.is_none() && self.pending.is_none() && wire >= now)
                .then_some(wire);
        }
        let age = wire - EPOCH;
        if let Some(origin) = self.origin {
            return (origin + age >= now).then_some(origin + age);
        }
        // Do not move through a still-unplayed local turn or its markers.
        self.pending = Some(self.pending.unwrap_or(0.).max(age));
        None
    }

    pub fn poll(&self, slot: u8, clip: u16, sample: f32, now: f32) -> bool {
        attempt(slot)
            && clip == 109
            && sample >= 2.
            && self
                .origin
                .is_some_and(|start| (0.0..=60.).contains(&(now - start)))
    }

    pub fn expired(&self, slot: u8, now: f32) -> bool {
        if !timed(slot) {
            return true;
        }
        let hold = if slot == MISS { 240. } else { 60. };
        self.origin.is_some_and(|start| now - start >= hold)
    }
}
