//! The first collision pass follows initialization, not the first effect.
//! Time is counted from emission, in GU scene frames. One HD tick takes two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Beam {
    Frontal, // 132:4
    Side,    // 132:9
    Sweep,   // 132:39
    Plunge,  // 145:1
    Breath,  // 62:328
}

impl Beam {
    pub(super) fn source(self) -> (u16, u16) {
        match self {
            Self::Frontal => (132, 4),
            Self::Side => (132, 9),
            Self::Sweep => (132, 39),
            Self::Plunge => (145, 1),
            Self::Breath => (62, 328),
        }
    }

    /// HD 108C7110 checks the counter *before* decrement. 111D4F70
    /// initializes new shots later in that frame, so even zero waits a tick.
    /// Return a half-open interval; MOT135 also stops at sample 226.
    pub(super) fn window(self, speed: f32) -> (f32, f32) {
        let speed = if speed.is_finite() && speed > 0. {
            speed
        } else {
            1.
        };
        match self {
            Self::Frontal => (10., 62.),
            Self::Sweep => (10., 98.),
            Self::Side => (2., 38.),
            Self::Plunge => (
                2. * (1. + (4. * (1. / speed)) as u16 as f32),
                2. * ((4. * (1. / speed)) as u16 as f32 + (100. * (1. / speed)) as u16 as f32),
            ),
            Self::Breath => (2., 2. * (82. / speed) as u16 as f32),
        }
    }

    pub(super) fn renews(self) -> bool {
        matches!(self, Self::Frontal | Self::Sweep)
    }

    pub(super) fn radius(self, tick: u32) -> f32 {
        match self {
            Self::Breath => 120.,
            Self::Plunge => 300.,
            Self::Side => 87.5 * (tick + 1).min(4).saturating_sub(tick.saturating_sub(15)) as f32,
            Self::Frontal | Self::Sweep => {
                // Preserve the source's successive f32 subtractions. At
                // T30 / T48 a thin positive centerline is still eligible.
                let fade = if self == Self::Frontal { 25 } else { 43 };
                let mut width = (8. / 3.) * tick.saturating_sub(3).min(3) as f32;
                for _ in fade..tick {
                    width -= 1.6;
                }
                100. * width
            }
        }
    }
}

// 11220D20 measures the PREVIOUS horizontal projection before reframing
// the endpoints on J35. A tilted ray cannot be treated as a 7000-unit rod.
#[derive(Clone, Copy)]
pub(super) struct Sweep {
    horizontal: f32,
    far: f32,
    moving: bool,
}

impl Sweep {
    pub(super) fn new() -> Self {
        Self {
            horizontal: 1000.,
            far: 1000.,
            moving: true,
        }
    }

    pub(super) fn advance(&mut self, projection: f32, steps: u32) -> f32 {
        for _ in 0..steps {
            self.moving &= self.horizontal <= 7000.;
            self.far = self.horizontal + if self.moving { 1000. } else { 0. };
            self.horizontal = self.far * projection;
        }
        self.far
    }
}

/// Process the last visible contact for each scene step. A crossed-and-
/// expired pulse still consumes its serial, but never earns deferred HP.
pub(super) fn due(before: f32, age: f32, delay: f32, end: f32) -> u32 {
    let count = |time: f32| {
        if time < delay {
            0
        } else {
            1 + ((time - delay) * 0.5) as u32
        }
    };
    let total = ((end - delay) * 0.5) as u32;
    count(age)
        .min(total)
        .saturating_sub(count(before).min(total))
}

#[cfg(test)]
mod tests {
    use super::{Beam::*, Sweep as Axis, due};

    #[test]
    fn admission_and_fade_follow_the_source_counter() {
        for (beam, last) in [(Frontal, 30), (Sweep, 48)] {
            for rate in [0.9, 1., 1.05, 1.15] {
                assert_eq!(beam.window(rate), (10., 2. * (last + 1) as f32));
            }
            assert_eq!(beam.radius(5), 100. * (16. / 3.));
            assert_eq!(beam.radius(6), 800.);
            assert!((beam.radius(last - 1) - 160.).abs() < 0.001);
            assert!(beam.radius(last) > 0. && beam.radius(last) < 0.001);
            assert!(beam.radius(last + 1) < 0.);
            assert!(beam.renews());
        }
        assert_eq!(Side.radius(1), 175.);
        assert_eq!(Side.radius(15), 350.);
        assert_eq!(Side.radius(18), 87.5);
        for beam in [Breath, Plunge, Side] {
            assert!(!beam.renews());
        }
    }

    #[test]
    fn only_the_expected_clocks_use_owner_speed() {
        assert_eq!(Plunge.window(1.).0, 10.);
        assert_eq!(Plunge.window(1.05), (8., 196.));
        assert_eq!(Plunge.window(0.8).0, 12.);
        for (rate, last) in [(1., 82), (1.05, 78), (1.1, 74), (1.15, 71)] {
            assert_eq!(Breath.window(rate), (2., 2. * last as f32));
        }
        assert_eq!(Side.window(1.05), (2., 38.));
    }

    #[test]
    fn sweep_uses_the_last_horizontal_reach() {
        let mut s = Axis::new();
        assert_eq!(s.advance(1., 6), 7000.);
        assert_eq!(s.advance(1., 1), 8000.);
        assert_eq!(s.advance(1., 5), 8000.);
        let mut tilted = Axis::new();
        assert_eq!(tilted.advance(0.5, 2), 2000.);
        assert_eq!(tilted.advance(1., 0), 2000.);
    }

    #[test]
    fn irregular_cadence_never_loses_or_replays_a_pulse() {
        for delay in [8., 10.] {
            for dt in [0.5, 1., 1.75, 2., 3.5, 4.] {
                let (mut t, mut n) = (0., 0);
                while t < delay + 24. {
                    let next = t + dt;
                    n += due(t, next, delay, delay + 22.);
                    assert_eq!(due(t, t, delay, delay + 22.), 0);
                    t = next;
                }
                assert_eq!(n, 11);
            }
        }
    }
}
