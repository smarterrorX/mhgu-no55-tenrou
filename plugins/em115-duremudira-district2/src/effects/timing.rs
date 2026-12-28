//! PAC markers retain their source units. The phase and ambient clocks use
//! elapsed GU frames (60/second), including fractional frames at high FPS.
pub fn at<T>(rows: &[T], stamp: u32, frame: impl Fn(&T) -> u16) -> &[T] {
    let i = rows.partition_point(|r| u32::from(frame(r)) < stamp);
    let n = rows[i..].partition_point(|r| u32::from(frame(r)) == stamp);
    &rows[i..i + n]
}

/// Emission is evaluated before decrementing the original timer.
pub fn crossed(before: f32, after: f32, frame: f32) -> bool {
    before <= frame && frame < after
}

#[derive(Default)]
pub struct Ambient(f32);

impl Ambient {
    /// 10E5F930 uses a global counter. Use a local clock for visibility, but
    /// keep advancing it across area changes. Never replay missed pulses.
    pub fn tick(&mut self, enabled: bool, dt: f32) -> (bool, bool) {
        if !dt.is_finite() || dt <= 0. {
            return (false, false);
        }
        const DUST: u32 = 30 * 2;
        const VOICE: u32 = 56 * 2;
        const PERIOD: f32 = 1680.; // lcm(60,112)
        let old = self.0 as u32;
        self.0 += dt.min(4.);
        let now = self.0 as u32;
        if self.0 >= PERIOD {
            self.0 -= PERIOD;
        }
        (
            enabled && old / DUST != now / DUST,
            enabled && old / VOICE != now / VOICE,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_markers_preserve_file_order_and_never_alias() {
        let rows = [(0, 5), (108, 9), (108, 3), (65535, 4)];
        let batch = |stamp| at(&rows, stamp, |r| r.0);
        assert_eq!(batch(0), &rows[0..1]);
        assert_eq!(batch(108), &rows[1..3]);
        assert_eq!(batch(65535), &rows[3..]);
        for stamp in [1, 107, 109, 65536, u32::MAX] {
            assert!(batch(stamp).is_empty());
        }
    }

    #[test]
    fn phase_timers_fire_once_even_if_a_tick_skips_the_exact_frame() {
        for point in [0., 16., 460.] {
            assert!(crossed(point, point + 0.5, point));
            assert!(!crossed(point, point, point));
            assert!(!crossed(point - 2., point, point));
            for step in [0.25, 0.5, 1., 2., 3., 4.] {
                let mut hits = 0;
                let mut f = 0.;
                while f < 522. {
                    hits += usize::from(crossed(f, f + step, point));
                    f += step;
                }
                assert_eq!(hits, 1);
            }
        }
    }

    #[test]
    fn ambient_does_not_drift_at_wrap_or_during_hitches() {
        for fps in [15, 30, 60, 120, 240] {
            let mut a = Ambient::default();
            let mut counts = (0, 0);
            for _ in 0..(fps * 56) {
                let (d, v) = a.tick(true, 60. / fps as f32);
                counts.0 += u32::from(d);
                counts.1 += u32::from(v);
            }
            assert_eq!(counts, (56, 30));
            assert_eq!(a.0, 0.);
        }
    }

    #[test]
    fn no_catchup_after_false_death_and_no_progress_during_pause() {
        let mut a = Ambient::default();
        for _ in 0..112 {
            assert_eq!(a.tick(false, 1.), (false, false));
        }
        for bad in [f32::NAN, f32::INFINITY, -1., 0.] {
            assert_eq!(a.tick(true, bad), (false, false));
        }
        for _ in 0..7 {
            assert_eq!(a.tick(true, 1.), (false, false));
        }
        assert_eq!(a.tick(true, 1.), (true, false));
    }
}
