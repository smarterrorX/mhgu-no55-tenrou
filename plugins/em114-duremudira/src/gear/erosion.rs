//! Per-spawn arithmetic. GU measures scene deltas in 60 Hz frames.
//! Use elapsed game time, independent of monster animation speed, hit stop
//! on one actor, and the number of hits reported in the same frame.
const COOLDOWN: f32 = 3. * 60.;
const DECAY: f32 = 10. * 60.;
const MAX: u8 = 5;

#[derive(Clone, Copy, Default)]
pub(super) struct Erosion {
    pub level: u8,
    cooldown: f64,
    idle: f64,
    base: f32,
    written: Option<f32>,
}

impl Erosion {
    /// Call only on a confirmed, direct hunter strike. A normal weapon can
    /// maintain an existing stack but cannot create one or bypass the CD.
    pub fn struck(&mut self, equipped: bool) {
        self.idle = 0.;
        if equipped && self.level < MAX && self.cooldown <= 0.0001 {
            self.level += 1;
            self.cooldown = COOLDOWN.into();
        }
    }

    pub fn tick(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        self.cooldown = (self.cooldown - f64::from(dt)).max(0.);
        self.idle += f64::from(dt);
        while self.level > 0 && self.idle + 0.0001 >= f64::from(DECAY) {
            self.idle -= f64::from(DECAY);
            self.level -= 1;
        }
    }

    /// C0528 has just replaced +904 when 'fresh' is true. Between refreshes
    /// adopt any independent replacement, never compound our own last write.
    /// GU invulnerability (non-positive multiplier) must stay invulnerable.
    pub fn rate(&mut self, current: f32, fresh: bool) -> Option<f32> {
        if fresh || self.written != Some(current) {
            self.base = current;
            self.written = None;
        }
        if !self.base.is_finite() || self.base <= 0. {
            return None;
        }
        let next = self.base + f32::from(self.level) * 0.05;
        self.written = (self.level > 0).then_some(next);
        (next != current).then_some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_is_shared_and_not_extended_by_multihits() {
        for step in [0.5, 1., 2., 3., 4.] {
            let mut e = Erosion::default();
            e.struck(false);
            assert_eq!(e.level, 0);
            e.struck(true);
            for frame in 1..=8 * (COOLDOWN / step) as usize {
                e.tick(step);
                for _ in 0..4 {
                    e.struck(true);
                }
                assert_eq!(
                    e.level,
                    ((frame as f32 * step / COOLDOWN) as u8 + 1).min(MAX)
                );
            }
        }
    }

    #[test]
    fn direct_strikes_refresh_but_the_clock_still_decays_one_at_a_time() {
        let mut e = Erosion::default();
        for _ in 0..5 {
            e.struck(true);
            e.tick(180.);
        }
        e.tick(410.);
        e.struck(false);
        e.tick(599.);
        e.tick(f32::NAN);
        e.tick(-1.);
        assert_eq!(e.level, 5);
        e.tick(1.);
        assert_eq!(e.level, 4);
        e.tick(1201.);
        assert_eq!(e.level, 2);
        e.tick(1199.);
        assert_eq!(e.level, 0);
    }

    #[test]
    fn preserve_the_native_rate_even_when_it_equals_the_previous_buff() {
        let mut e = Erosion::default();
        e.struck(true);
        let plus = e.rate(0.30, false).unwrap();
        assert_eq!(plus, 0.30 + 0.05);
        assert_eq!(e.rate(plus, false), None);
        assert_eq!(e.rate(plus, true), Some(plus + 0.05));
        assert_eq!(e.rate(0., true), None);
        assert_eq!(e.rate(f32::NAN, true), None);
        let current = e.rate(0.77, false).unwrap();
        for _ in 0..5000 {
            assert_eq!(e.rate(current, false), None);
        }
        e.tick(DECAY);
        assert_eq!(e.rate(current, false), Some(0.77));
        assert_eq!(e.rate(0.88, false), None);
    }

    #[test]
    fn independent_monsters_and_fractional_scene_deltas() {
        let mut a = Erosion::default();
        let mut b = a;
        a.struck(true);
        for _ in 0..270 {
            a.tick(2. / 3.);
        }
        a.struck(true);
        b.struck(false);
        assert_eq!((a.level, b.level), (2, 0));
        assert_eq!(a.rate(0.4, false), Some(0.5));
        assert_eq!(b.rate(0.4, false), None);
    }
}
