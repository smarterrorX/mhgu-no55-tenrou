//! HD 11953F24. No eligible hunter: use the map point, not the last hunter.
//! st398 (10844, 15736), translated by the same offset as the quest spawn.
pub const POINT: [f32; 3] = [-114., 0., -257.];
// HD 1015E310 -> 10E574B0 -> 10DD26E0. The 900-tick timer is
// decremented only after 10846130 finds an eligible same-area hunter.
#[derive(Default)]
pub struct Wait {
    ticks: u16,
    phase: f32,
}
impl Wait {
    pub fn advance(&mut self, present: bool, near: bool, dt: f32) -> bool {
        if !present || !dt.is_finite() || dt <= 0. {
            return false;
        }
        let ticks = super::timing::steps(&mut self.phase, dt);
        self.ticks = self.ticks.saturating_add(ticks.len() as u16);
        near || self.ticks >= 900
    }
}

// HD 10DD4150 takes a horizontal distance from the st398 home point.
pub fn nearby([x, _, z]: [f32; 3]) -> bool {
    let dx = x - POINT[0];
    let dz = z - POINT[2];
    dx * dx + dz * dz <= 3000. * 3000.
}

/// MOT 11 is the high hold. MOT 120 covers twenty 30 Hz fall steps.
/// Project the original 60 Hz sample, not render time or the resampled LMT.
/// Contact is checked on the next source tick after touching the floor.
pub const TOP: f32 = 10_000.;
pub const TOUCH: f32 = 40.;
pub const CONTACT: f32 = TOUCH + 2.;

pub fn height(sample: f32) -> f32 {
    TOP - (TOP / TOUCH) * sample.clamp(0., TOUCH)
}

/// Keep the last valid cursor on pauses or a stale body update. Do not
/// advance an independent local clock while the animation is stationary.
pub fn progressed(previous: f32, cursor: f32, dt: f32) -> bool {
    dt > 0. && dt.is_finite() && cursor.is_finite() && cursor >= previous
}

pub(super) const TURN: u8 = 220;
pub const JUMP: u8 = 223;

pub fn turning(slot: u8) -> bool {
    (TURN..JUMP).contains(&slot)
}

pub fn returning(slot: u8) -> bool {
    turning(slot) || slot == JUMP
}

pub fn turn(distance: f32, scale: f32, yaw: i16) -> u8 {
    let radius = (600. * scale + 60.).max(500.);
    if !distance.is_finite() || !scale.is_finite() || distance <= radius {
        super::IDLE
    } else {
        TURN + super::turn_index(yaw)
    }
}

// HD 10DD47E0 adds the original XZ displacement / 26 every two samples.
// Integrate the remaining fraction at 60 Hz, including skipped samples.
// A newly authoritative peer can continue using its transferred position.
pub fn advance(mut p: [f32; 3], last: f32, now: f32) -> [f32; 3] {
    let before = (last + 1.).clamp(48., 100.);
    let after = (now + 1.).clamp(48., 100.);
    if after > before {
        let step = (after - before) / (100. - before);
        for i in [0, 2] {
            p[i] += (POINT[i] - p[i]) * step;
        }
    }
    p
}

#[cfg(test)]
#[path = "ai/tests/home.rs"]
mod tests;
