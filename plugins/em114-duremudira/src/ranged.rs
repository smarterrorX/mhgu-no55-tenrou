//! Only the confirmed HD windups allow target tracking.

/// Active cPlayer classes. GU's unused w05, Prowlers and unknown records
/// are not ranged. In particular an expanded melee actor can have a bow
/// in the owner's box and still fight with the w00 action class.
pub fn gunner(class: Option<u8>) -> bool {
    matches!(class, Some(4 | 6 | 10))
}

/// 10852570 samples a change in each hunter's hit counter once per
/// source tick. GU's credit callback can arrive several times in that tick.
#[derive(Default)]
pub struct Threat {
    points: [u16; 4],
    hits: u8,
    engaged: bool,
    phase: f32,
}

impl Threat {
    pub fn credit(&mut self, slot: u8) {
        if slot < 4 {
            self.hits |= 1 << slot;
        }
    }

    /// 10DD41F0 -> 10854BF0. Hidden at Y=10000 until the drop, outside
    /// the pre-alert sight band. MOT 120 admits the hunters in this area
    /// once, including on replicas. Replaying the marker must not refill it.
    pub fn land(&mut self, present: u8) {
        if !core::mem::replace(&mut self.engaged, true) {
            for (i, score) in self.points.iter_mut().enumerate() {
                if present & (1 << i) != 0 {
                    *score = 30_000;
                }
            }
        }
    }

    // Half of one credited hit. A zero, a dead slot and the special
    // 50,000 tier never earn an extra chance by weapon class.
    pub(super) fn near_tie(&self, first: u8, candidate: u8) -> bool {
        let high = self.points[first as usize];
        let other = self.points[candidate as usize];
        high <= 30_000 && other != 0 && high.saturating_sub(other) <= 1_500
    }

    // 10852A80 discards the gain that would reach or exceed its ceiling.
    fn add(score: &mut u16, value: u16) {
        let sum = score.saturating_add(value);
        if sum < 30_000 {
            *score = sum;
        }
    }

    // HD 10872A33 -> 108739DB -> 108739E3. Distance and hit gains
    // precede decay, which matters at both zero and the strict cap.
    pub fn advance(&mut self, frames: f32, live: u8, focus: Option<u8>, squared: [f32; 4]) {
        for _ in super::timing::steps(&mut self.phase, frames) {
            let hits = core::mem::take(&mut self.hits);
            for (i, (score, distance)) in self.points.iter_mut().zip(squared).enumerate() {
                if live & (1 << i) == 0 {
                    *score = 0;
                    continue;
                }
                // em167 profile 0, 118B9508+28. Independent of the
                // sight cone used to detect a hunter before combat.
                let in_range = distance <= 5000. * 5000.;
                if in_range {
                    Self::add(score, if distance <= 700. * 700. { 10 } else { 5 });
                }
                if hits & (1 << i) != 0 && distance.is_finite() {
                    Self::add(score, 3000);
                }
                let locked = focus == Some(i as u8);
                if locked {
                    *score = score.saturating_sub(70);
                }
                if !in_range || (!locked && *score >= 30_000) {
                    *score = score.saturating_sub(5);
                }
            }
        }
    }

    /// HD 10864D90. Neither the weapon nor the previous target contributes
    /// a vote. Zero scores read the current seed without consuming a roll.
    pub fn select(&self, eligible: u8, seed: u16, squared: [f32; 4]) -> Option<u8> {
        let slots = (0..4u8).filter(|&id| eligible & (1 << id) != 0);
        let score = |id: u8| self.points[id as usize];
        let high = slots.clone().map(score).max()?;
        if high == 0 {
            return slots.clone().nth(usize::from(seed) % slots.count());
        }
        // max_by_key keeps the last equal value. HD prefers the lowest slot.
        if high < 30_000 {
            return slots.rev().max_by_key(|&id| score(id));
        }
        let tier = if high >= 50_000 { 50_000 } else { 30_000 };
        slots
            .rev()
            .filter(|&id| score(id) >= tier)
            .max_by_key(|&id| squared[id as usize].to_bits())
    }
}

/// PC HD 1015F390 and 1015F630 call 1015EF80 by 256 and 512 units
/// per 30 Hz update. MOT 95 and 137 run at unit speed. The script's
/// separate turn is applied before this motion and must not be repeated.
pub struct Tracking {
    start: f32,
    end: f32,
    rate: u16,
}

pub fn tracking(clip: u16) -> Option<Tracking> {
    let (start, end, rate) = match clip {
        95 => (0., 56., 128),
        137 => (4., 18., 256),
        _ => return None,
    };
    Some(Tracking { start, end, rate })
}

impl Tracking {
    pub fn correction(&self, last: f32, now: f32, assisted: bool) -> u16 {
        let rate = f32::from(self.rate) * if assisted { 1.05 } else { 1. };
        // Quantize the accumulated turn, not every fractional GU frame.
        let stop = now.clamp(self.start, self.end);
        let from = last.clamp(self.start, self.end).max(stop - 5.);
        let budget = |sample: f32| ((sample - self.start) * rate) as u32;
        budget(stop).saturating_sub(budget(from)) as u16
    }
}

#[cfg(test)]
#[path = "ai/tests/ranged.rs"]
mod tests;
