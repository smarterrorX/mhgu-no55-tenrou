//! Scene-time windows measured from the shell's initialization (T0).
//! GU consumes one frame at 60 Hz. HD evaluates +15 before initializing
//! new shots, so D=0 still has one harmless source tick.
//! All intervals include their start and exclude their end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Window {
    pub start: f32,
    pub end: f32,
}

const fn ticks(start: u32, end: u32) -> Window {
    Window {
        start: 2. * start as f32,
        end: 2. * end as f32,
    }
}

/// Explicit calls from 11225CD0. This bank does not run 113225B0.
/// Positions and motion bindings do not change the admission clock.
pub(super) fn family(source: u16, clip: u16) -> Option<Window> {
    Some(match source {
        2 => ticks(5, 13),
        3 => ticks(1, if clip == 124 { 9 } else { 10 }),
        5 => ticks(31, 60),
        6 => ticks(1, 30),
        7 => ticks(5, 12),
        15 | 28 => ticks(1, 299),
        16 | 27 | 33 => ticks(1, 3),
        32 => ticks(1, 7),
        37 => ticks(1, 159),
        38 => ticks(1, 49),
        _ => return None,
    })
}

/// Per-source clock overrides from the em145 initializers. Use the speed
/// at creation; later changes in charge or phase do not retime old shots.
pub(super) fn district(source: u16, speed: f32) -> Option<Window> {
    if !speed.is_finite() || speed <= 0.0 {
        return None;
    }
    let inv = 1. / speed;
    let scaled = |t: f32| (t * inv) as u32;
    let ordinary = |delay: f32, total: f32| {
        ticks(
            scaled(delay).saturating_add(1),
            scaled(total).saturating_sub(1),
        )
    };
    let span = match source {
        2 => ticks(6, 13),
        5 => ticks(4, 7),
        6 => ticks(5, 9),
        7 => ticks(4, 8),
        9 | 16 => ticks(6, 9),
        10 => ticks(4, 15),
        17 => ordinary(3., 23.),
        27 => ordinary(0., 10.),
        28 => ordinary(0., 6.),
        14 => ticks(6, 10),
        15 => ticks(5, 14),
        18 => {
            let d = scaled(2.);
            ticks(d.saturating_add(1), d.saturating_add(scaled(14.).min(11)))
        }
        24 => ordinary(5., 16.),
        25 => ordinary(5., 11.),
        _ => return None,
    };
    (span.start < span.end).then_some(span)
}

pub(super) const BURST_REQUEST: f32 = 42.;
pub(super) const BURST_CREATE: f32 = 44.;
pub(super) const SECONDARY: Window = ticks(23, 25);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lifetime_overrides_retain_separate_clocks() {
        for (rate, pulse, final_hit) in [
            (1., (12., 30.), (12., 20.)),
            (1.05, (10., 28.), (10., 18.)),
            (1.1, (10., 26.), (10., 18.)),
            (1.15, (10., 24.), (10., 16.)),
        ] {
            let pair = |k| district(k, rate).map(|w| (w.start, w.end)).unwrap();
            assert_eq!(pair(15), (10., 28.));
            assert_eq!(pair(24), pulse);
            assert_eq!(pair(25), final_hit);
            assert_eq!(pair(9), (12., 18.));
            assert_eq!(pair(2), (12., 26.));
            assert_eq!(pair(18), if rate == 1. { (6., 26.) } else { (4., 24.) });
        }
        assert_eq!(district(10, 1.15), Some(ticks(4, 15)));
        assert_eq!(district(17, 1.05), Some(ticks(3, 20)));
        assert_eq!(district(27, 1.15), Some(ticks(1, 7)));
        assert_eq!(district(28, 1.15), Some(ticks(1, 4)));
        assert!(district(25, f32::NAN).is_none());
        assert!(district(31, 1.).is_none());
    }
    #[test]
    fn one_cloud_produces_two_non_overlapping_windows() {
        let first = family(7, 96).unwrap();
        assert_eq!(
            first,
            Window {
                start: 10.,
                end: 24.
            }
        );
        assert!(first.end < BURST_REQUEST);
        assert_eq!(
            [BURST_REQUEST, BURST_CREATE, SECONDARY.start, SECONDARY.end],
            [42., 44., 46., 50.]
        );
        assert_eq!(family(16, 96), Some(ticks(1, 3)));
    }
    #[test]
    fn motion_bound_and_detached_wings_have_different_lifetimes() {
        assert_eq!(family(3, 124), Some(ticks(1, 9)));
        assert_eq!(family(3, 135), Some(ticks(1, 10)));
        assert_eq!(family(37, 31), Some(ticks(1, 159)));
        assert_eq!(family(38, 125), Some(ticks(1, 49)));
        assert_eq!(family(5, 90), Some(ticks(31, 60)));
        assert_eq!(family(6, 91), Some(ticks(1, 30)));
        assert!(family(8, 78).is_none());
    }
}
