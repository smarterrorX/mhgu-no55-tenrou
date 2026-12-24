//! E7 supplements GU's rage flag only at an immediate controller change.
//! Track age separately from the remaining animation timer. A quiet room
//! still sends a new status every 90 frames, even at full HP.
use super::{STATUS_INTERVAL, Words};

pub const TAG: u32 = 0xe755_0000;

#[derive(Default)]
pub struct Rage {
    newest: [Option<u16>; 4],
    pending: Option<Snapshot>,
}

struct Snapshot {
    from: u8,
    health: (u32, u32),
    progress: u16,
    left: f32,
    age: f32,
}

impl Rage {
    pub fn receive(&mut self, from: u8, words: Words, maximum: u32, threshold: u16, duration: f32) {
        let [header, hp, progress, timer] = words;
        let serial = header as u16;
        let left = f32::from_bits(timer);
        let Some(fence) = self.newest.get_mut(usize::from(from)) else {
            return;
        };
        if header & 0xffff_0000 != TAG
            || hp == 0
            || hp > maximum
            || progress > u32::from(threshold)
            || !(0.0..=duration).contains(&left)
            || (progress > 0 && left > 0.)
            || fence.is_some_and(|old| serial.wrapping_sub(old) as i16 <= 0)
        {
            return;
        }
        *fence = Some(serial);
        self.pending = Some(Snapshot {
            from,
            health: (hp, maximum),
            progress: progress as u16,
            left,
            age: 0.,
        });
    }

    pub fn advance(&mut self, owner: Option<u8>, maximum: u32, dt: f32) {
        if let Some(r) = &mut self.pending {
            r.age += dt;
            if Some(r.from) != owner
                || maximum != r.health.1
                || dt < 0.
                || !(0.0..=STATUS_INTERVAL + 24.).contains(&r.age)
            {
                self.pending = None;
            }
        }
    }

    pub fn take(&mut self, from: u8, health: (u32, u32)) -> Option<(u16, f32)> {
        let r = self.pending.take()?;
        (r.from == from && r.health == health).then_some((r.progress, (r.left - r.age).max(0.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEALTH: (u32, u32) = (23000, 30000);
    fn status(r: &mut Rage, serial: u16, progress: u32, left: f32) {
        r.receive(
            2,
            [TAG | u32::from(serial), HEALTH.0, progress, left.to_bits()],
            HEALTH.1,
            600,
            10800.,
        );
    }

    #[test]
    fn timer_survives_delayed_native_flag_and_serial_wrap_only_once() {
        let mut r = Rage::default();
        status(&mut r, u16::MAX, 590, 0.);
        status(&mut r, 0, 0, 741.);
        r.advance(Some(2), HEALTH.1, 45.);
        status(&mut r, 0, 0, 741.);
        status(&mut r, u16::MAX, 590, 0.);
        status(&mut r, 1, 2, 400.);
        status(&mut r, 2, 0, f32::NAN);
        assert_eq!(r.take(2, HEALTH), Some((0, 696.)));
        assert_eq!(r.take(2, HEALTH), None);
        status(&mut r, 1, 333, 0.);
        assert_eq!(r.take(2, HEALTH), Some((333, 0.)));
        status(&mut r, 2, 0, 6.);
        r.advance(Some(2), HEALTH.1, 6.);
        assert_eq!(r.take(2, HEALTH), Some((0, 0.)));
    }

    #[test]
    fn no_rage_from_a_different_epoch_or_an_expired_status() {
        for (peer, maximum, dt) in [
            (Some(2), 30000, 115.),
            (Some(2), 33000, 1.),
            (None, 30000, 1.),
            (Some(1), 30000, 1.),
            (Some(2), 30000, f32::NAN),
        ] {
            let mut r = Rage::default();
            status(&mut r, 1, 0, 10800.);
            r.advance(peer, maximum, dt);
            assert_eq!(r.take(2, HEALTH), None);
            status(&mut r, 2, 0, 10800.);
            assert_eq!(r.take(2, (22999, 30000)), None);
            status(&mut r, 3, 0, 10800.);
            assert_eq!(r.take(3, HEALTH), None);
        }
    }
}
