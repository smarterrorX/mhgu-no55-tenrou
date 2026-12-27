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
fn no_preroll_or_gate_delay_on_activation() {
    for hz in [15, 30, 60, 90, 120, 144, 165, 240] {
        let mut wait = Wait::default();
        let dt = 60. / hz as f32;
        for _ in 0..hz {
            assert!(!wait.advance(false, true, dt));
        }
        assert!(wait.advance(true, true, dt));
        assert_eq!(height(0.), 10000.);
    }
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
    for dt in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(!Wait::default().advance(true, true, dt));
    }
}

#[test]
fn descent_tracks_clip_120_and_checks_contact_after_arrival() {
    assert_eq!(height(0.), 10000.);
    for tick in 0..=20 {
        assert_eq!(height(2. * tick as f32), 10000. - 500. * tick as f32);
    }
    assert_eq!(TOUCH, 40.);
    assert_eq!(CONTACT, 42.);
    assert_eq!(height(78.), POINT[1]);
    for rate in [15., 30., 60., 90., 120., 144., 165., 180., 240.] {
        let dt = super::super::timing::action_frames(60. / rate);
        let mut sample = 0.;
        let mut y = TOP;
        while sample < CONTACT {
            let next = sample + dt;
            assert!(progressed(sample, next, dt));
            let next_y = height(next);
            assert!(next_y <= y && y - next_y <= dt * 250. + 0.002, "{rate}");
            assert_eq!(next_y > 0., next < TOUCH);
            sample = next;
            y = next_y;
        }
        assert_eq!(y, 0.);
    }
}

#[test]
fn paused_invalid_and_repeated_samples_do_not_replay_the_fall() {
    let cursor = 28.;
    assert_eq!(height(cursor), 3000.);
    for bad in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(!progressed(cursor, cursor + 1., bad));
        assert!(!progressed(cursor, bad, 1.));
    }
    assert!(!progressed(cursor, 27.5, 1.));
    assert!(progressed(cursor, cursor, 1.));
    assert!(progressed(cursor, 42., 1.));
    assert_eq!(height(41.), 0.);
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
