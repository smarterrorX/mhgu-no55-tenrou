//! Frontier HD, mhfdat 0x72c row 105. Simulation time is GU 60 Hz.
const END: u16 = 1800 * 2;
const FIRST: u16 = 150 * 2;
const PERIOD: u16 = 8 * 2;

// HDE +25 selects HTS. SDT 17 and 28 share group 27.
// Group 48 is the same SDT 34 mask as group 37, for dynamic beam endpoints.
// Never infer the ailment from power, reaction or visual effect alone.
fn carries(group: u32) -> bool {
    matches!(group, 21 | 23..=38 | 40..=45 | 48)
}

#[derive(Default)]
struct Clock(f32);

impl Clock {
    fn advance(&mut self, frames: f32) -> u16 {
        if !frames.is_finite() || frames <= 0. {
            return 0;
        }
        let due = |t: f32| (t as u16).saturating_sub(FIRST - PERIOD) / PERIOD;
        let before = due(self.0);
        self.0 = (self.0 + frames).min(END as f32);
        due(self.0) - before
    }

    fn seconds(&self) -> u32 {
        u32::from(END - self.0 as u16).div_ceil(60)
    }
}

// HD 11222790 / 11224633. Keep the particle timer independent of damage
// and of the monster's synchronized selection sequence.
#[derive(Default)]
struct Plume {
    seed: u16,
    next: u16,
}

impl Plume {
    fn due(&mut self, frame: u16) -> bool {
        let mut emit = false;
        while self.next <= frame {
            emit |= self.next != 0;
            self.seed = (176 * u32::from(self.seed.max(1)) % 65363) as u16;
            self.next += ((self.seed % 30 + 31) / 2) * 2;
        }
        emit
    }
}

#[cfg(not(test))]
pub(crate) static SOUND: mhgu_sdk::sound::Bank =
    mhgu_sdk::sound::Bank::new(crate::port::SOUND_HUNTER);
#[cfg(not(test))]
pub(crate) mod gu;
#[cfg(not(test))]
pub mod medicine;
#[cfg(not(test))]
mod restraint;
#[cfg(not(test))]
mod venom;
#[cfg(not(test))]
pub use gu::{contact, install, reset, update};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_ticks_and_recovery() {
        let mut c = Clock::default();
        assert_eq!(c.seconds(), 60);
        for frame in 1..=3600 {
            assert_eq!(
                c.advance(1.),
                u16::from(frame >= 300 && (frame - 300) % 16 == 0)
            );
            assert_eq!(c.seconds() == 0, frame == 3600);
        }
        assert_eq!(c.advance(5.), 0);
    }

    #[test]
    fn partial_and_skipped_frames() {
        let mut c = Clock::default();
        for dt in [0., -1., f32::NAN, f32::INFINITY, 299.5] {
            assert_eq!(c.advance(dt), 0);
        }
        assert_eq!(c.advance(0.5), 1);
        assert_eq!(c.advance(32.), 2);
        assert_eq!(c.advance(4000.), 204);
        assert_eq!(c.seconds(), 0);
    }

    #[test]
    fn hd_plume_cadence() {
        for (seed, first, second, count) in
            [(0, 56, 102, 82), (511, 34, 64, 84), (65535, 32, 82, 82)]
        {
            let mut plume = Plume {
                seed,
                ..Default::default()
            };
            let frames: Vec<_> = (0..END).filter(|&t| plume.due(t)).collect();
            assert_eq!(frames.len(), count);
            assert_eq!(frames[..2], [first, second]);
            assert!(
                frames
                    .windows(2)
                    .all(|w| (30..=60).contains(&(w[1] - w[0])))
            );
        }
    }

    #[test]
    fn no_common_or_thunder_only_group() {
        assert_eq!((0..48).filter(|&g| carries(g)).count(), 23);
        for group in [0, 20, 22, 39, 46, 47, u32::MAX] {
            assert!(!carries(group));
        }
    }
}
