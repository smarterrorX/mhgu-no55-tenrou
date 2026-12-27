//! Only the LMT pose grid is denser. Script samples, HDE lifetimes,
//! sound and effect scheduling stay on the original MOT clock.
pub const fn substeps(clip: u16) -> u32 {
    match clip {
        // The fast 180-degree tail strike sweeps the farthest endpoints.
        100 => 8,
        77 | 91 | 95..=96 | 101 | 104..=105 | 108..=110 | 120..=121 | 137 | 143 | 145..=146 => 4,
        _ => 1,
    }
}

pub fn sample(clip: u16, cursor: f32) -> f32 {
    cursor / substeps(clip) as f32
}

// The engine adds two transition samples to the configured entry blend.
pub fn blend(clip: u16, duration: u32) -> f32 {
    ((duration + 2) * substeps(clip) - 2) as f32
}

/// Last stable samples of HD MOT 145/146. The final contact begins at
/// 166, and the root has finished both lunges well before this interval.
pub fn shoulder_end(clip: u16, sample: f32) -> bool {
    matches!(clip, 145 | 146) && (300.0..=332.5).contains(&sample)
}

// The last body hit starts at 166 and lasts 26 GU frames. The lunge
// and its active hitbox have both ended before the slow return at 212.
pub fn recovery(clip: u16, sample: f32) -> bool {
    matches!(clip, 145 | 146) && (212.0..=332.5).contains(&sample)
}

/// Ease out a mirror's wall slide only in recovery. Keep local Y and GU
/// terrain integration. Reject a bad target, stale sample or impossible leap.
pub fn settle(p: [f32; 3], goal: [f32; 2], delta: f32) -> Option<[f32; 3]> {
    let [x, y, z] = p;
    let dx = goal[0] - x;
    let dz = goal[1] - z;
    let d = dx.abs().max(dz.abs());
    if !dx.is_finite()
        || !dz.is_finite()
        || !(12.0..=1728.0).contains(&d)
        || !delta.is_finite()
        || delta <= 0.
    {
        return None;
    }
    let k = (12. * delta.min(1.5) / d).min(0.25);
    Some([x + dx * k, y, z + dz * k])
}

/// Native KO 102 runs its collapse once, then the LMT repeats [58,218).
/// On a wrap, first finish events at the end of the previous pass. Small
/// backwards samples (pause, interpolation, ownership changes) are not a loop.
pub const KO_LOOP: u32 = 58;
pub const KO_END: u32 = 218;

pub fn ko_markers(previous: &mut f32, sample: f32, mut emit: impl FnMut(u32), markers: &[u32]) {
    if !sample.is_finite() || !(0.0..=KO_END as f32).contains(&sample) {
        return;
    }
    let wrap = *previous >= 200. && (KO_LOOP as f32..=76.).contains(&sample);
    let mut run = |lo: f32, hi: f32| {
        let start = markers.partition_point(|&n| n as f32 <= lo);
        for &stamp in markers[start..].iter().take_while(|&&n| n as f32 <= hi) {
            emit(stamp);
        }
    };
    if wrap {
        run(*previous, KO_END as f32);
        run(KO_LOOP as f32 - 1., sample);
    } else if sample > *previous {
        run(*previous, sample);
    } else {
        return;
    }
    *previous = sample;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_and_blends_remain_on_the_source_clock() {
        for clip in 0..300 {
            let scale = substeps(clip);
            for t in [0, 2, 4, 44, 50, 70, 96, 130, 132, 142, 166, 610] {
                assert_eq!(sample(clip, (t * scale) as f32), t as f32);
                assert_eq!(
                    sample(clip, (t as f32 + 0.25) * scale as f32),
                    t as f32 + 0.25
                );
            }
            for n in [1, 2, 6] {
                assert_eq!(sample(clip, blend(clip, n) + 2.), (n + 2) as f32);
            }
        }
    }

    #[test]
    fn shoulder_recovery_is_limited_to_the_stationary_tail() {
        for clip in 0..=255 {
            assert_eq!(shoulder_end(clip, 331.2), matches!(clip, 145 | 146));
            for sample in [0., 70., 104., 166., 206., 299.99, 333., f32::NAN] {
                assert!(!shoulder_end(clip, sample));
            }
        }
    }

    #[test]
    fn ease_never_warps_or_uses_a_broken_endpoint() {
        let mut p = [1176., 17., 585.4];
        let goal = [1176., 487.2];
        for dst in [
            [1175., 590.],
            [-600., 585.4],
            [f32::NAN, 540.],
            [1044., f32::INFINITY],
        ] {
            assert_eq!(settle(p, dst, 1.), None);
        }
        for dt in [0., -1., f32::NAN] {
            assert_eq!(settle(p, goal, dt), None);
        }
        for _ in 0..27 {
            let q = settle(p, goal, 0.867).unwrap_or(p);
            assert_eq!([q[0], q[1]], [p[0], 17.]);
            assert!(p[2] - q[2] <= 10.41 && q[2] >= goal[1]);
            p = q;
        }
        assert!((p[2] - goal[1]).abs() < 12.);
    }

    #[test]
    fn observed_two_client_drift_converges_before_the_next_action() {
        for clip in 0..=255 {
            for sample in [70., 104., 166., 188., 210., 211.99, 333., f32::NAN] {
                assert!(!recovery(clip, sample));
            }
            assert_eq!(recovery(clip, 212.), matches!(clip, 145 | 146));
        }
        for mut p in [[2483.9, 0., -99.4], [2480., 1., -102.]] {
            let goal = [1679.2, -911.];
            for _ in 0..114 {
                let q = settle(p, goal, 0.867).unwrap_or(p);
                assert!(q[1] == p[1] && (q[0] - p[0]).abs().max((q[2] - p[2]).abs()) < 10.41);
                p = q;
            }
            assert!((p[0] - goal[0]).abs().max((p[2] - goal[1]).abs()) < 12.);
        }
    }

    #[test]
    fn unrelated_actions_keep_native_speed() {
        assert_eq!((0..=255).filter(|&clip| substeps(clip) != 1).count(), 17);
        for clip in [7, 11, 31, 68, 89, 102, 107, 132, 134, 140, 147] {
            assert_eq!(sample(clip, 1.25), 1.25);
        }
    }
}

#[cfg(test)]
mod stun_clock {
    use super::*;

    #[test]
    fn collapse_cues_are_not_replayed_when_native_ko_wraps() {
        let keys = [0, 2, 26, 58, 70, 118, 124, 216];
        for step in [0.25f32, 0.5, 1., 1.02, 2., 4., 8.] {
            let mut last = -1.;
            let mut found = Vec::new();
            let mut pos = 0.;
            while pos < 308. {
                let sample = if pos >= 218. { pos - 160. } else { pos };
                ko_markers(&mut last, sample, |n| found.push(n), &keys);
                ko_markers(&mut last, sample, |n| found.push(n), &keys);
                pos += step;
            }
            assert_eq!(found, [0, 2, 26, 58, 70, 118, 124, 216, 58, 70, 118, 124]);
        }
    }

    #[test]
    fn malformed_or_late_ko_samples_do_not_duplicate_a_marker() {
        let mut last = 126.;
        for sample in [f32::NAN, -1., 8., 123., 126., f32::INFINITY, 219.] {
            ko_markers(&mut last, sample, |_| panic!(), &[0, 2, 26, 58, 124, 216]);
        }
        assert_eq!(last, 126.);
    }
}
