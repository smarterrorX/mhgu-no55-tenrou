//! GU spacing policy. Keep the PC table immutable, including duplicate
//! columns and the nested macro 20's column number.
// A hit and a sustained approach must belong to the same hunter. Count
// separated damage credits, not every pellet delivered in the same tick.
#[derive(Clone, Copy, Default)]
struct Pressure {
    held: f32,
    since: f32,
    hits: u8,
}

#[derive(Default)]
pub struct Front {
    players: [Pressure; 4],
    contacts: u8,
}

impl Front {
    pub fn hit(&mut self, slot: u8) {
        if slot < 4 {
            self.contacts |= 1 << slot;
        }
    }

    pub fn advance(&mut self, frames: f32, inside: u8) {
        if frames <= 0. {
            return;
        }
        let credits = core::mem::take(&mut self.contacts);
        for (i, p) in self.players.iter_mut().enumerate() {
            let mask = 1 << i;
            if inside & mask == 0 {
                *p = Pressure::default();
                continue;
            }
            p.held = (p.held + frames).min(120.);
            p.since += frames;
            if p.since > 180. {
                p.hits = 0;
            }
            if credits & mask != 0 && (p.hits == 0 || p.since >= 15.) {
                p.hits = p.hits.saturating_add(1);
                p.since = 0.;
            }
        }
    }

    pub fn ready(&self, eligible: u8) -> Option<u8> {
        (0..4)
            .filter(|&i| {
                let p = self.players[i];
                eligible & (1 << i) != 0 && p.held >= 120. && p.hits >= 2 && p.since <= 120.
            })
            .max_by_key(|&i| self.players[i].hits)
            .map(|i| i as u8)
    }

    pub fn contains(distance: f32, yaw: i16) -> bool {
        (0.0..=950.).contains(&distance) && yaw.unsigned_abs() <= 9102 // 50 degrees
    }
}

pub(super) fn rear(distance: f32, yaw: i16) -> bool {
    distance <= 1550. && yaw.unsigned_abs() >= 0x5555
}

pub(super) fn family(slot: u8) -> u8 {
    match slot {
        150..=152 | 155 => 129,
        153 => 138,
        156 | 157 => 156,
        158 | 159 => 158,
        _ => slot,
    }
}

const SWEEPS: [(f32, u16, u16); 4] = [
    (2000., 0, 6), // jump only
    (2500., 5, 6),
    (4000., 4, 8),
    (4800., 8, 0), // side only
];

pub(super) fn combo(seed: u16, distance: f32, yaw: i16, rage: bool, wall: bool) -> Option<u8> {
    if distance < 1000. {
        return None;
    }
    let &(_, side, jump) = SWEEPS.iter().find(|&&(limit, ..)| distance <= limit)?;
    let weight = |n| n + 2 * u16::from(rage && n != 0);
    let side = if wall { 0 } else { weight(side) };
    // Independent five-bit column below the original EMD selector.
    let roll = (seed >> 6) & 31;
    let first = if roll < side {
        156
    } else if roll < side + weight(jump) {
        158
    } else {
        return None;
    };
    Some(first + u8::from(yaw < 0))
}

// Distances are in the horizontal arena plane. These limits govern selection,
// never collision. A moving hunter can still evade after the commitment.
fn reaches(id: u8, d: f32) -> bool {
    if d <= 2500. {
        return true;
    }
    match id {
        8 => d <= 3000.,       // 108, radius of SDT 40
        13 | 14 => d <= 4000., // the two moving sweeps
        1 => d <= 4500.,       // 107 from joint 37
        16 => d <= 4800.,      // 144 first pulse
        19 => true,
        _ => false,
    }
}

// Query 10 has priority at a wall. A new range sample is allowed only
// before the second EMD request, never in the middle of an active attack.
pub(super) fn after_turn(id: u8, d: f32, wall: bool) -> u8 {
    match id {
        13 | 14 if wall => id,
        13 | 14 | 16 | 19 if d <= 600. => 11,
        _ if !reaches(id, d) => 19,
        _ => id,
    }
}

pub(super) fn select(
    row: &[u8; 32],
    seed: u16,
    distance: f32,
    last: u8,
    yaw: i16,
    action: impl Fn(u8, usize) -> u8,
) -> (u8, usize) {
    let mut col = usize::from(seed >> 11);
    let allowed = |i: usize| {
        let id = row[i];
        if !reaches(id, distance) {
            return false;
        }
        let request = action(id, i);
        (request != 130 || rear(distance, yaw)) && family(request) != last
    };
    if !allowed(col) {
        // Resolve each other column once. Preserve order and repeated IDs.
        let mut choices = [0u8; 32];
        let mut n = 0;
        for i in 0..row.len() {
            if i != col && allowed(i) {
                choices[n] = i as u8;
                n += 1;
            }
        }
        if n == 0 {
            // Rear rows have no 144. In reach, turn and fire rather than
            // chaining rushes. Beyond it, pursuing is the only viable action.
            let shoot = last == 129 && reaches(16, distance);
            return (if shoot { 16 } else { 19 }, col);
        }
        let rank = (usize::from(seed & 2047) * n) >> 11;
        col = usize::from(choices[rank]);
    }
    let counter = seed & 0x20 != 0;
    let id = match row[col] {
        17 if counter && distance <= 600. && last != 147 => 11,
        1 if counter && distance > 4000. && last != 129 => 19,
        id => id,
    };
    (id, col)
}

#[cfg(test)]
#[path = "ai/tests/spacing.rs"]
mod tests;
