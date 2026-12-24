//! HD 1021FE90 advances +160 by two per 30 Hz update. GU supplies elapsed
//! 60 Hz frames. MOT stamps and exported HDE windows already use GU units.

/// All three encounter policies share this simulation tempo. Use the
/// original scene clock for networking, quest time and hunter ailments.
pub const TEMPO: f32 = 1.02;

pub fn action_frames(scene: f32) -> f32 {
    scene.clamp(0., 4.) * TEMPO
}

/// Return every crossed source tick, including ticks on both sides of wrap.
/// Keep the fractional part for the next render update. The caller supplies
/// the bounded scene delta, independently of the current motion's speed.
pub fn steps(phase: &mut f32, scene_frames: f32) -> core::ops::Range<u8> {
    if !scene_frames.is_finite() || scene_frames <= 0. {
        return 0..0;
    }
    let old = *phase;
    let mut next = old + scene_frames.min(4. * TEMPO) * 0.5;
    // At 90 Hz nine additions of 1/3 give 2.9999998, delaying the first
    // beam refresh. Snap only within roundoff (< 1 µs over this cycle).
    let nearest = f32::from((next + 0.5) as u8);
    if (next - nearest).abs() <= 8. * f32::EPSILON * nearest {
        next = nearest;
    }
    *phase = if next >= 30. { next - 30. } else { next };
    old as u8..next as u8
}

/// Scene frames remaining until an already scheduled shell. Ignore only
/// accumulation noise smaller than a hundredth of a millisecond.
pub fn elapsed(remaining: f32, dt: f32) -> bool {
    dt > 0. && remaining - dt <= 0.0001
}

pub fn speed(clip: u16) -> f32 {
    match clip {
        109 => 1.3,
        145 | 146 => 0.85,
        101 => 1.2,
        _ => 1.,
    }
}

/// Common 154:5. Start in MOT samples and final age in 30 Hz ticks,
/// inclusive. All three clips have a unit playback rate.
pub fn roar_span(clip: u16) -> Option<(u32, u32)> {
    Some(match clip {
        147 => (48, 44),
        143 => (148, 26),
        138 => (200, 53),
        _ => return None,
    })
}

/// 3504 groups 0, 1, 2, 3, 4 and 6 during the first 54 ticks.
pub fn roar_layers(age: u32) -> [bool; 6] {
    [
        age == 0,
        age % 5 == 0,
        age % 6 == 2,
        age % 8 == 0,
        age <= 40 && age % 10 == 0,
        age % 8 == 0,
    ]
}

/// Beam windows (inclusive start, exclusive end, source SDT row).
/// Opening, cancellation and the MOT cursor all use these boundaries.
pub fn beams(clip: u16) -> &'static [(u32, u32, u8)] {
    match clip {
        101 => &[(222, 254, 34)],
        107 => &[(32, 104, 35)],
        132 | 134 => &[(62, 168, 41)],
        144 => &[(60, 86, 35), (118, 146, 35), (178, 212, 35), (250, 328, 41)],
        145 | 146 => &[(104, 134, 34)],
        _ => &[],
    }
}

/// (joint, stop sample) for the continuous claw effects. Ambient dust
/// resumes on the stop sample, even when the other foot is still active.
pub fn claws(clip: u16) -> &'static [(u16, u32)] {
    match clip {
        107 => &[(31, 174), (26, 240)],
        132 => &[(31, 242), (26, 312)],
        134 => &[(26, 242), (31, 312)],
        _ => &[],
    }
}

/// Each ray owns its 30 Hz cursor. Sampling the next global tick after
/// a fractional marker can otherwise add one extra hit frame at the end.
/// The global phase at birth still selects the serial and SDT 43 pulses.
#[derive(Clone, Copy)]
pub struct BeamClock {
    start: f32,
    stride: f32,
    phase: u8,
    width: f32,
    pub age: u32,
}

impl BeamClock {
    pub fn new(clip: u16, start: u32, phase: u8) -> Self {
        Self {
            start: start as f32,
            stride: 2. * speed(clip),
            phase,
            width: 1.,
            age: 0,
        }
    }

    // Consume each crossed PC sample once, even when the render frame skips
    // over two of them. HD 1021FB40 can still spawn SDT 43 on the closing tick.
    pub fn advance(&mut self, sample: f32, end: u32) -> Option<u8> {
        let at = self.start + (self.age + 1) as f32 * self.stride;
        if !sample.is_finite() || at > end as f32 || sample < at {
            return None;
        }
        self.age += 1;
        self.close(at, end, self.stride * 0.5);
        Some((self.phase + self.age as u8) % 30)
    }

    // Keep the warning and visual tail. End the damaging carrier three GU
    // frames earlier. For 132/134 the SDT lifetime wins over the MOT end.
    pub fn contact_end(self, end: u32, lifetime: u32) -> f32 {
        let exit = (end as f32).min(self.start + self.stride * lifetime as f32);
        (exit - 1.5 * self.stride * TEMPO).max(self.start)
    }

    // 1021F010 initializes +176 to zero. 1021FA90 adds 0.2 before the
    // first collision pass. A serial refresh does not restart growth.
    pub fn reach(self) -> f32 {
        // 1021F450 clears +176 only on negative overshoot. Five
        // ordinary decrements leave a tiny positive float. Six at
        // 0.85x (MOT 145/146) collapse the axis to the mouth as well.
        if self.width < 0. {
            0.
        } else {
            760. * (self.age.min(4) + 1) as f32
        }
    }

    // HD 1021F450 advances once per source update, never per render.
    fn close(&mut self, sample: f32, end: u32, speed: f32) {
        if ((end - 10) as f32..end as f32).contains(&sample) {
            self.width -= (speed * 2.) / 10.;
        }
    }

    pub fn width(self) -> f32 {
        self.width.max(0.)
    }

    pub fn scale(self) -> [f32; 3] {
        [self.width(), self.width(), self.reach() / 3800.]
    }
}

// 11324590 projects the local listener onto the beam in XZ. The
// listener behind the emitter or beyond the tip hears it at the mouth.
pub fn beam_source(p: [f32; 3], hunter: [f32; 3], (x, z): (f32, f32)) -> [f32; 3] {
    let along = (hunter[0] - p[0]) * x + (hunter[2] - p[2]) * z;
    if (0. ..=3800.).contains(&along) {
        [p[0] + x * along, p[1], p[2] + z * along]
    } else {
        p
    }
}

// A tiny sampling difference at a half-turn must not reverse the lunge.
// Tie-break only in the last ~6 degrees. Preserve the exact final angle.
fn turn_delta(clip: u16, delta: i16) -> i32 {
    let d = i32::from(delta);
    match clip {
        145 if d >= 31676 => d - 65536,
        146 if d <= -31676 => d + 65536,
        _ => d,
    }
}

pub const SHOULDER_LOCK: f32 = 96.;

// A snapshot may lead the local MOT cursor. Keep the entry aim up to
// the lock, even on a tick that straddles it. Never smear the new angle
// backwards across the fast sideways root displacement.
pub fn shoulder_step(clip: u16, last: f32, now: f32, entry: i16, locked: i16) -> i32 {
    if now >= 104. {
        return i32::from(locked);
    }
    let mut start = last.max(82.);
    let mut step = 0;
    if start < SHOULDER_LOCK {
        let end = now.min(SHOULDER_LOCK);
        step = (turn_delta(clip, entry) as f32 * (end - start) / (104. - start)) as i32;
        if now <= SHOULDER_LOCK {
            return step;
        }
        start = SHOULDER_LOCK;
    }
    let remaining = turn_delta(clip, locked.wrapping_sub(step as i16));
    step + (remaining as f32 * (now - start) / (104. - start)) as i32
}

/// GU adaptation for the mirrored shoulder checks. One lock, then a
/// 160 degree arc in the live part of the existing 104..134 window.
/// Hold both edges through the first source step and the closing taper.
pub fn sweep(clip: u16, sample: f32) -> Option<i32> {
    let side = match clip {
        145 => 1,
        146 => -1,
        _ => return None,
    };
    let t = ((sample - 105.7) / 24.8).clamp(0., 1.);
    Some(side * ((2. * t - 1.) * 14564.) as i32)
}

/// A late 10 Hz pose can arrive after a replica has already finished its
/// sweep. After impact, avoid applying an earlier or later body yaw to the
/// local root motion. Keep receiving the shared aim. Allow
/// the body correction again once two accepted tail poses agree.
pub fn replica_yaw(clip: u16, at: f32, yaw: u16, previous: &mut Option<u16>) -> Option<u16> {
    // A 10 Hz snapshot can describe a different local sample of a fast
    // turn. Use the integral below until the two trailing reports agree.
    let (start, end) = match clip {
        145 | 146 => (70., 132.),
        96 => (98., 250.),
        100 => (116., 156.),
        101 => (86., 194.),
        140 => (48., 120.),
        _ => (f32::INFINITY, f32::INFINITY),
    };
    if at < start {
        *previous = None;
        return Some(yaw);
    }
    (at >= end && previous.replace(yaw) == Some(yaw)).then_some(yaw)
}

/// Difference of absolute angles. Rounding each rendered increment would
/// accumulate an FPS-dependent error, particularly on negative turns.
pub fn spin(clip: u16, last: f32, now: f32) -> Option<i32> {
    let windows: &[(f32, f32, f32)] = match clip {
        96 => &[(110., 158., 270.), (210., 250., 90.)],
        100 => &[(128., 156., 180.)],
        101 => &[(98., 134., 246.), (158., 194., -156.)],
        140 => &[(60., 120., 390.)],
        _ => return None,
    };
    let mut delta = None;
    for &(start, end, degrees) in windows {
        if now > last && now > start && last < end {
            let angle = |sample: f32| {
                let fraction = ((sample - start) / (end - start)).clamp(0., 1.);
                (fraction * degrees * (65536. / 360.)) as i32
            };
            *delta.get_or_insert(0) += angle(now) - angle(last);
        }
    }
    delta
}

pub const ERUPT_AFTER: u8 = 36 / 2;
pub const BRANCH_STEP: f32 = 200.;
pub const TURN: i32 = 5461; // 30 degrees

// HD 10162040 and 101616D0 round the positive radial headings. Signed
// offsets in 10164210 and 10162490 mirror the already rounded constants.
pub fn radial_units(degrees: i32) -> i32 {
    (degrees * 65536 + degrees.signum() * 180) / 360
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Branch {
    pub pattern: u8,
    pub node: u8,
}

impl Branch {
    // 101616D0 initializes the three lanes at node 1. 1021F5E0 splits at
    // 2*n (+30 degrees), then 2*n+1 (-30 degrees). Shell 21 caps depth at 2.
    pub fn delay(self) -> u8 {
        const COUNTERS: [[u8; 7]; 3] = [
            [8, 20, 8, 32, 6, 20, 30],
            [4, 14, 10, 28, 32, 10, 14],
            [12, 18, 12, 26, 20, 26, 24],
        ];
        COUNTERS[self.pattern as usize][usize::from(self.node) - 1] / 2
    }
    pub fn children(self) -> Option<[(Self, i32); 2]> {
        // HD adds 0.5 then truncates toward zero, including for -30°.
        let child = |offset| Self {
            node: self.node * 2 + offset,
            ..self
        };
        (self.node < 4).then(|| [(child(0), TURN), (child(1), 1 - TURN)])
    }
}

// 1021FA90/1021FB40 use the same counter for all active emitters.
// A pulse renews hit eligibility, never forces damage past GU immunity.
pub fn pulses(tick: u8, kind: u8) -> (bool, bool) {
    (
        matches!(kind, 34 | 35 | 41) && tick % 3 == 0,
        kind == 41 && tick % 5 == 0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_ten_beams_gain_one_gu_frame_without_moving_the_warning() {
        let mut n = 0;
        for clip in 0..=220 {
            for &(a, end, _) in beams(clip) {
                n += 1;
                let clock = BeamClock::new(clip, a, 0);
                let stop = clock.contact_end(end, 49);
                let old = (end as f32).min(a as f32 + 98. * speed(clip));
                let stride = speed(clip) * TEMPO;
                assert!((old - stop - 3. * stride).abs() < 0.0001);
                assert!(stop > a as f32);
                if matches!(clip, 132 | 134) {
                    assert_eq!(old, 160.);
                }
                // The end is exclusive. Exercise fractional entry phases.
                for offset in 0..64 {
                    let start = a as f32 + (offset as f32 + 0.5) * stride / 64.;
                    let count = |limit| {
                        (0..110)
                            .filter(|&i| start + i as f32 * stride < limit)
                            .count()
                    };
                    assert_eq!(count(stop), count(old - 4. * stride) + 1);
                    assert_eq!(count(old), count(stop) + 3, "clip={clip} start={a}");
                }
            }
        }
        assert_eq!(n, 10);
    }

    #[test]
    fn the_action_clock_is_faster_without_borrowing_time_from_the_network() {
        for hz in [15, 30, 60, 90, 120, 144, 165, 180, 240] {
            let step = action_frames(60. / hz as f32);
            let mut phase = 0.;
            let mut n = 0;
            for _ in 0..hz * 5 {
                n += steps(&mut phase, step).len() as u32;
            }
            assert!(
                (n as f32 + (phase - (phase as u8) as f32) - 153.).abs() < 0.003,
                "{hz}: {n} {phase}"
            );
        }
        assert_eq!(action_frames(0.), 0.);
        assert_eq!(action_frames(8.), 4.08);
    }

    #[test]
    fn late_snapshots_do_not_double_apply_fast_turns() {
        for (clip, start, end) in [
            (96, 110., 250.),
            (100, 128., 156.),
            (101, 98., 194.),
            (140, 60., 120.),
        ] {
            let mut tail = None;
            assert_eq!(replica_yaw(clip, 0., 100, &mut tail), Some(100));
            for f in start as u32 - 12..end as u32 {
                assert_eq!(replica_yaw(clip, f as f32, 4200, &mut tail), None);
            }
            assert_eq!(replica_yaw(clip, end, 5000, &mut tail), None);
            assert_eq!(replica_yaw(clip, end + 6., 5000, &mut tail), Some(5000));
        }
    }

    #[test]
    fn radial_launches_match_hd_and_leave_child_split_rounding_distinct() {
        assert_eq!(
            [50, 90, 130, 230, 270, 310].map(radial_units),
            [9102, 16384, 23666, 41870, 49152, 56434]
        );
        assert_eq!(
            [30, 90, 150, 210, 270, 330].map(radial_units),
            [5461, 16384, 27307, 38229, 49152, 60075]
        );
        assert_eq!([-30, -45, -135].map(radial_units), [-5461, -8192, -24576]);
    }

    #[test]
    fn all_lanes_match_raw_count_and_depth() {
        for (pattern, expected) in [
            [4, 14, 8, 30, 17, 18, 23],
            [2, 9, 7, 23, 25, 12, 14],
            [6, 15, 12, 28, 25, 25, 24],
        ]
        .iter()
        .enumerate()
        {
            let mut ends = [0; 7];
            let mut stack = vec![(
                Branch {
                    pattern: pattern as u8,
                    node: 1,
                },
                0,
            )];
            while let Some((b, start)) = stack.pop() {
                let t = start + b.delay();
                ends[usize::from(b.node) - 1] = t;
                if let Some([(left, a), (right, c)]) = b.children() {
                    assert_eq!((a, c), (5461, -5460));
                    stack.extend([(left, t), (right, t)]);
                }
            }
            assert_eq!(&ends, expected);
        }
        assert_eq!(ERUPT_AFTER, 18);
        assert_eq!(BRANCH_STEP, 200.);
    }

    #[test]
    fn update_rate_independent_refresh_and_secondary_spawn() {
        for frame_step in [0.25f32, 0.5, 1., 2., 4.] {
            let mut ticks = 0.;
            let mut log = Vec::new();
            for _ in 0..(60. / frame_step) as usize {
                for n in steps(&mut ticks, frame_step) {
                    let tick = (n + 1) % 30;
                    let (hit, fx) = pulses(tick, 41);
                    if hit {
                        log.push(n + 1);
                    }
                    assert_eq!(fx, (n + 1) % 5 == 0);
                    assert_eq!(pulses(tick, 34), (hit, false));
                    assert_eq!(pulses(tick, 35), (hit, false));
                    assert_eq!(pulses(tick, 46), (false, false));
                }
            }
            assert_eq!(log, (3..=30).step_by(3).collect::<Vec<_>>());
            assert_eq!(ticks, 0.);
        }
    }

    #[test]
    fn fractional_render_rates_keep_source_tick_and_beam_boundaries() {
        for fps in [30u32, 60, 90, 120, 144, 165, 180, 240] {
            let mut phase = 0.;
            let mut count = 0;
            for frame in 1..=fps * 12 {
                for n in steps(&mut phase, 60. / fps as f32) {
                    count += 1;
                    let tick = (n + 1) % 30;
                    assert_eq!(pulses(tick, 41), (count % 3 == 0, count % 5 == 0));
                }
                assert_eq!(count, frame * 30 / fps, "fps={fps} frame={frame}");
            }
        }
        // A genuinely short interval must still wait for the missing time.
        let mut phase = 29.5;
        assert!(steps(&mut phase, 0.999).is_empty());
        assert!(steps(&mut phase, 0.).is_empty());
        assert_eq!(steps(&mut phase, 0.001), 29..30);
    }

    #[test]
    fn delayed_eruption_is_relative_to_its_own_warning() {
        for fps in [30, 60, 90, 120, 144, 165, 180, 240] {
            let dt = 60. / fps as f32;
            for ticks in [1, 2, 3, 4, 5, 18, 23] {
                let mut remaining = 2. * ticks as f32;
                let frames = (ticks * fps + 29) / 30;
                for frame in 1..=frames {
                    assert!(!elapsed(remaining, 0.));
                    assert_eq!(
                        elapsed(remaining, dt),
                        frame == frames,
                        "{fps} Hz at {ticks}"
                    );
                    remaining -= dt;
                }
            }
        }
        assert!(!elapsed(4., 1.));
        assert!(elapsed(3., 4.));
    }

    #[test]
    fn fractional_tick_pause_and_catchup_keep_the_phase() {
        let mut phase = 29.5;
        assert!(steps(&mut phase, 0.).is_empty());
        assert_eq!(steps(&mut phase, 4.), 29..31);
        assert_eq!(phase, 1.5);
        assert_eq!(steps(&mut phase, 1.), 1..2);
        assert_eq!(steps(&mut phase, 0.5), 2..2);
        assert_eq!(steps(&mut phase, 1.5), 2..3);
        assert_eq!(phase, 3.);
    }

    #[test]
    fn beam_sound_is_projected_in_xz_and_falls_back_to_the_mouth() {
        let p = [100., 230., 70.];
        assert_eq!(
            beam_source(p, [410., 0., 1500.], (0., 1.)),
            [100., 230., 1500.]
        );
        assert_eq!(
            beam_source(p, [-3700., -400., 0.], (-1., 0.)),
            [-3700., 230., 70.]
        );
        for x in [99., 3901.] {
            assert_eq!(beam_source(p, [x, 0., 0.], (1., 0.)), p);
        }
        let mut beam = BeamClock::new(144, 60, 0);
        assert_eq!(beam.scale(), [1., 1., 0.2]);
        for n in 1..=4 {
            assert_eq!(beam.advance(60. + 2. * n as f32, 86), Some(n));
        }
        assert_eq!(beam.scale(), [1.; 3]);
        beam.close(76., 86, 1.);
        assert_eq!(beam.scale(), [0.8, 0.8, 1.]);
    }

    #[test]
    fn ray_growth_is_independent_of_serial_refresh() {
        let mut b = BeamClock::new(132, 62, 0);
        for n in 0..49 {
            assert_eq!(b.reach(), 760. * (n + 1).min(5) as f32);
            assert!(b.advance(64. + 2. * n as f32, 168).is_some());
        }
    }

    #[test]
    fn local_beam_ticks_follow_mot_not_render_phase() {
        let mut windows = 0;
        for clip in 0..200 {
            let mut previous = 0;
            for &(start, end, kind) in beams(clip) {
                assert!(previous < start && start < end);
                previous = end;
                windows += 1;
                for phase in 0..15 {
                    for fps in [15, 30, 60, 90, 120, 144, 165, 180, 240] {
                        let mut beam = BeamClock::new(clip, start, phase);
                        let mut n = 0;
                        let delta = 60. / fps as f32 * speed(clip);
                        assert!(beam.advance(f32::NAN, end).is_none());
                        for frame in 0..=512 {
                            let sample = start as f32 + (frame as f32 + 0.37) * delta;
                            while let Some(tick) = beam.advance(sample, end) {
                                n += 1;
                                let (hit, fx) = pulses(tick, kind);
                                assert_eq!(hit, (phase + n) % 3 == 0);
                                assert_eq!(fx, kind == 41 && (phase + n) % 5 == 0);
                            }
                            assert!(beam.advance(sample, end).is_none());
                            if sample >= end as f32 {
                                break;
                            }
                            let expected = ((sample - start as f32) / (2. * speed(clip))) as u32;
                            assert_eq!(beam.age, expected, "{clip} {fps} {sample}");
                            if matches!(clip, 132 | 134) {
                                assert_eq!(beam.age < 49, sample < 160.);
                            }
                        }
                        assert_eq!(n, ((end - start) as f32 / (2. * speed(clip))) as u8);
                    }
                }
            }
        }
        assert_eq!(windows, 10);
    }

    #[test]
    fn mirrored_claws_end_on_opposite_feet() {
        assert_eq!(claws(107), [(31, 174), (26, 240)]);
        assert_eq!(claws(132), [(31, 242), (26, 312)]);
        assert_eq!(claws(134), [(26, 242), (31, 312)]);
    }

    #[test]
    fn sweep_snapshots_cannot_rewind_the_follow_through() {
        for clip in [145, 146] {
            let mut previous = None;
            for sample in [0., 58., 69.9] {
                assert_eq!(replica_yaw(clip, sample, 301, &mut previous), Some(301));
            }
            // A real delayed sequence from a four-lance hunt. Accept the
            // locked axis separately and keep the locally animated body.
            for (sample, yaw) in [
                (70., 12130),
                (82., 62000),
                (95.9, 12603),
                (96., 12133),
                (105., 12133),
                (131.9, 59000),
                (132., 46747),
                (139., 50240),
                (147., 57629),
                (152., 60568),
            ] {
                assert_eq!(replica_yaw(clip, sample, yaw, &mut previous), None);
            }
            assert_eq!(replica_yaw(clip, 157., 60568, &mut previous), Some(60568));
            assert_eq!(replica_yaw(clip, 0., 1, &mut previous), Some(1));
            assert_eq!(replica_yaw(clip, 140., 60568, &mut previous), None);
            assert_eq!(replica_yaw(144, 150., 3, &mut previous), Some(3));
        }
    }

    #[test]
    fn early_aim_packets_cannot_steer_the_previous_sample() {
        for clip in [145, 146] {
            for target in [i16::MIN, -7000, 0, 26341, i16::MAX] {
                let old = 7200;
                assert_eq!(shoulder_step(clip, 95., 96., old, target), 800);
                let half = shoulder_step(clip, 95., 96.5, old, target);
                let tail = shoulder_step(clip, 96., 96.5, 0, target.wrapping_sub(800));
                assert_eq!(half, 800 + tail);
                assert_eq!(
                    shoulder_step(clip, 103., 104., old, target),
                    i32::from(target)
                );
            }
        }
    }

    #[test]
    fn mirrored_half_turns_reach_the_original_endpoint() {
        for a in i16::MIN..=i16::MAX {
            for clip in [145, 146] {
                let step = turn_delta(clip, a);
                assert_eq!(step as i16, a);
                if a.unsigned_abs() >= 31676 {
                    assert_eq!(step < 0, clip == 145);
                } else {
                    assert_eq!(step, i32::from(a));
                }
            }
        }
    }

    #[test]
    fn shoulder_sweep_is_mirrored_and_holds_both_edges() {
        for rate in [30, 60, 90, 120, 144, 165, 180] {
            let dt = 60. * speed(145) / rate as f32;
            for phase in 0..32 {
                let mut sample = 104. + phase as f32 / 32. * dt;
                let mut last = -14564;
                assert_eq!(sweep(145, sample), Some(last));
                while sample < 132.9 {
                    let yaw = sweep(145, sample).unwrap();
                    assert!(yaw >= last && yaw <= 14564);
                    assert_eq!(sweep(146, sample), Some(-yaw));
                    last = yaw;
                    sample += dt;
                }
                assert_eq!(last, 14564);
            }
        }
        assert_eq!(sweep(144, 120.), None);
    }

    #[test]
    fn all_scripted_turns_reach_the_same_final_heading() {
        for (clip, expected) in [(96, 65536), (100, 32768), (101, 16384), (140, 70997)] {
            for dt in [0.25, 0.5, 1., 2., 4.] {
                let mut total = 0;
                let mut prev = 0.;
                while prev < 260. {
                    let next = prev + dt * speed(clip);
                    total += spin(clip, prev, next).unwrap_or(0);
                    prev = next;
                }
                assert_eq!(total, expected, "clip={clip} dt={dt}");
            }
            assert_eq!(spin(clip, 0., 260.), Some(expected));
        }
        assert_eq!(spin(146, 97., 96.), None);
        assert_eq!(spin(140, 98., 98.), None);
    }
    #[test]
    fn hd_taper_preserves_the_axis_until_overshoot() {
        for (mot, start, end, at, widths) in [
            (101, 222, 254, 10, &[304., 208., 112., 16.][..]),
            (107, 32, 104, 31, &[320., 240., 160., 80., 0.][..]),
            (132, 62, 168, 48, &[320., 240., 160., 80., 0.][..]),
            (146, 104, 134, 12, &[332., 264., 196., 128., 60., 0.][..]),
            (145, 104, 134, 12, &[332., 264., 196., 128., 60., 0.][..]),
        ] {
            let mut clock = BeamClock::new(mot, start, 0);
            for i in 0..at + widths.len() {
                let s = start as f32 + 2. * i as f32 * speed(mot);
                assert_eq!(clock.advance(s, end).is_some(), i != 0);
                let expected = if i < at { 400. } else { widths[i - at] };
                assert!((400. * clock.width() - expected).abs() < 0.001);
                if i >= 4 {
                    let collapsed = matches!(mot, 145 | 146) && i == 17;
                    assert_eq!(clock.reach(), if collapsed { 0. } else { 3800. });
                }
            }
        }
    }
}
