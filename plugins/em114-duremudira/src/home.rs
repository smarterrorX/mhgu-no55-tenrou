//! HD 11953F24. No eligible hunter: use the map point, not the last hunter.
//! st398 (10844, 15736), translated by the same offset as the quest spawn.
pub const POINT: [f32; 3] = [-114., 0., -257.];
// HD 1015E310 -> 10E574B0 -> 10DD26E0. The 900-tick timer is
// decremented only after 10846130 finds an eligible same-area hunter.
#[derive(Default)]
pub struct Wait {
    ticks: u16,
    phase: f32,
    local_frames: f32,
}
impl Wait {
    // A remote hunter can start the shared wait before our model loads.
    // Spend these six scene frames only on a drawable local instance.
    pub fn preparing(&mut self, present: bool, near: bool, dt: f32) -> bool {
        if !present || near || self.ticks >= 900 || self.local_frames >= 6. - 0.0001 {
            return false;
        }
        self.local_frames += dt;
        true
    }

    pub fn advance(&mut self, present: bool, near: bool, dt: f32) -> bool {
        if !present {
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

// MOT 11 has no vertical root track. GU can enter 120 before it
// renders the final sample of 11. Start braking halfway down the
// timeline, matching height and speed at 32. End with zero slope
// to avoid a larger final correction when GU changes clips early.
pub fn height(sample: f32) -> f32 {
    let t = sample.clamp(0., 64.) / 64.;
    if t <= 0.5 {
        return 10000. * (1. - t * t);
    }
    let left = 2. * (1. - t);
    let y = 2500. * left * left * (7. - 4. * left);
    // A GU transition may start up to two samples early. Brake through
    // the last twelve, keeping value and slope continuous at sample 52.
    let w = ((sample - 52.) / 12.).clamp(0., 1.);
    y * (1. - 0.6 * w * w * (3. - 2. * w))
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
