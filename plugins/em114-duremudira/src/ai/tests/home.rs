use super::*;

#[test]
fn map_distance_and_heading_edges() {
    for (scale, d) in [(0.5, 500.), (1., 660.), (1.25, 810.)] {
        for (yaw, slot) in [
            (-10924, 221),
            (-10923, 220),
            (0, 220),
            (10923, 220),
            (10924, 222),
        ] {
            assert_eq!(turn(d, scale, yaw), super::super::IDLE);
            assert_eq!(turn(d + 1., scale, yaw), slot);
        }
    }
}

#[test]
fn sixty_hz_matches_all_twenty_six_hd_steps_and_resumes_after_transfer() {
    let start = [POINT[0] - 260., 40., POINT[2] + 520.];
    let mut p = start;
    for n in 1..132 {
        let t = n as f32;
        p = advance(p, t - 1., t);
        if n % 2 == 1 {
            let frames = ((n - 47) / 2).clamp(0, 26) as f32;
            assert_eq!(p, [start[0] + 10. * frames, 40., start[2] - 20. * frames]);
        }
    }
    let midway = advance(start, 28., 73.);
    assert_eq!(advance(midway, 73., 73.), midway);
    assert_eq!(advance(midway, 73., 103.), p);
    assert_eq!(p, [POINT[0], 40., POINT[2]]);
}

#[test]
fn warming_ends_before_the_intro_and_never_spends_the_timer_offscreen() {
    for hz in [15, 30, 60, 90, 120, 144, 165, 240] {
        let mut w = Wait::default();
        assert!(!w.preparing(false, false, 4.));
        assert!(!w.preparing(true, true, 4.));
        assert!(!w.advance(false, false, 4.));
        let mut frames = 0;
        while w.preparing(true, false, 60. / hz as f32) {
            assert!(!w.advance(true, false, 60. / hz as f32));
            frames += 1;
            assert!(frames <= hz);
        }
        assert_eq!(frames, (hz + 9) / 10);
        assert!(w.advance(true, true, 0.));
    }
}

#[test]
fn previous_hunters_cannot_use_up_local_preparation() {
    let mut wait = Wait::default();
    for _ in 0..892 {
        assert!(!wait.advance(true, false, 2.));
    }
    // Only this client now has the model in its active arena.
    assert!(wait.preparing(true, false, 1.));
    assert!(!wait.preparing(true, true, 1.));
    for _ in 0..7 {
        assert!(!wait.advance(true, false, 2.));
    }
    assert!(wait.advance(true, false, 2.));
    assert!(!wait.preparing(true, false, 1.));
}

#[test]
fn arrival_uses_the_hd_radius_timer_and_same_area_clock() {
    let [x, _, z] = POINT;
    assert!(nearby([x - 3000., 10000., z]));
    assert!(!nearby([x - 3001., 0., z]));
    assert!(nearby([x + 2400., -5000., z - 1800.]));
    assert!(!nearby([x + 2400., 0., z - 1801.]));
    assert!(!nearby([-3516., 0., 13.]));
    assert!(!nearby([f32::NAN, 0., z]));
    let mut wait = Wait::default();
    assert!(!wait.advance(false, true, 3600.));
    for _ in 0..899 {
        assert!(!wait.advance(true, false, 2.));
    }
    assert!(!wait.advance(false, false, 600.));
    assert!(!wait.advance(true, false, 1.));
    assert!(wait.advance(true, false, 1.));
    assert!(Wait::default().advance(true, true, 0.));
    assert_eq!(height(0.), 10000.);
    assert_eq!(height(64.), 0.);
    assert_eq!(height(68.), 0.);
    assert!((0..64).all(|n| height(n as f32) > height(n as f32 + 1.)));
}

#[test]
fn descent_cannot_skip_a_double_step_into_the_floor() {
    assert_eq!(height(32.), 7500.);
    let speed_in = height(31.99) - height(32.);
    let speed_out = height(32.) - height(32.01);
    assert!((speed_in - speed_out).abs() < 0.01);
    for rate in [30., 60., 90., 120., 144., 165., 180., 240.] {
        let dt = 60. / rate;
        // The final visible pose can be up to two steps above ground.
        let last = height(64. - 2. * dt);
        let prior = height(64. - 3. * dt);
        assert!(last > 0. && last < prior - last, "{rate}");
        assert!(last < 200. * dt, "{rate}");
    }
}

#[test]
fn timeout_counts_900_ticks_even_after_a_pause() {
    for fps in [15, 30, 60, 90, 120, 144, 165, 180, 240] {
        let mut wait = Wait::default();
        for _ in 1..30 * fps {
            assert!(!wait.advance(true, false, 60. / fps as f32));
        }
        assert!(!wait.advance(false, true, 4.));
        assert!(!wait.advance(true, false, 0.));
        assert!(wait.advance(true, false, 60. / fps as f32), "fps={fps}");
    }
}
