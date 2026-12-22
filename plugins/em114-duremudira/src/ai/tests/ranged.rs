use super::*;

#[test]
fn active_classes_and_hd_target_order() {
    assert!(!gunner(None));
    for k in 0..=255 {
        assert_eq!(gunner(Some(k)), [4, 6, 10].contains(&k));
    }
    let mut t = Threat::default();
    let d = [9., 16., 4., 16.];
    for mask in 0..16u8 {
        let valid: Vec<_> = (0..4).filter(|id| mask & (1 << id) != 0).collect();
        for seed in 0..12 {
            assert_eq!(
                t.select(mask, seed, d),
                valid.get(usize::from(seed) % valid.len().max(1)).copied()
            );
        }
    }
    t.points = [2, 4, 4, 3];
    assert_eq!(t.select(15, 5, d), Some(1));
    t.points = [31_000, 30_000, 45_000, 30_000];
    assert_eq!(t.select(15, 5, d), Some(1));
    t.points = [50_000, 30_000, 59_000, 30_000];
    assert_eq!(t.select(15, 5, d), Some(0));
    assert_eq!(t.select(6, 5, d), Some(2));
}

#[test]
fn first_arrival_and_combat_have_different_target_rules() {
    let mut t = Threat::default();
    let mut brain = super::super::Brain::new(false);
    brain.seed = 1;
    let d = [100., 300., 400., 500.];
    assert_eq!(brain.select_target(&t, 0, d), None);
    assert_eq!(brain.select_target(&t, 6, d), Some(1));
    brain.observe_seeded(super::super::OPENER, 1);
    t.land(6);
    assert_eq!(t.points, [0, 30_000, 30_000, 0]);
    t.advance(2., 15, Some(1), d);
    assert_eq!(t.points, [10, 29_930, 29_995, 10]);
    t.land(15);
    assert_eq!(brain.select_target(&t, 15, d), Some(2));
    assert_eq!(t.points, [10, 29_930, 29_995, 10]);
}

#[test]
fn gains_precede_the_locked_target_decay() {
    let mut t = Threat::default();
    t.credit(0);
    let d = [0., 0., 0., 0.];
    t.advance(2., 15, Some(0), d);
    assert_eq!(t.points, [2940, 10, 10, 10]);
    t.points = [29_990, 26_995, 0, 0];
    t.credit(1);
    t.advance(2., 15, Some(0), d);
    assert_eq!(t.points, [29_920, 27_005, 10, 10]);
}

#[test]
fn credit_and_distance_follow_the_source_tick() {
    for fps in [15, 30, 60, 90, 120, 144, 165, 180, 240] {
        let mut t = Threat::default();
        let d = [700. * 700., 701. * 701., 5001. * 5001., f32::INFINITY];
        t.points = [3000, 0, 29_998, 524];
        t.credit(255);
        t.credit(1);
        t.credit(1);
        for _ in 0..fps {
            t.advance(60. / fps as f32, 7, Some(0), d);
        }
        assert_eq!(t.points, [1200, 3150, 29_848, 0], "fps={fps}");
    }
    for (value, gain, expected) in [
        (29_990, 10, 29_990),
        (26_999, 3000, 29_999),
        (27_000, 3000, 27_000),
    ] {
        let mut point = value;
        Threat::add(&mut point, gain);
        assert_eq!(point, expected);
    }
}

#[test]
fn only_two_hd_turns_receive_the_small_bonus_before_lock() {
    for clip in 1..=147 {
        if !matches!(clip, 95 | 137) {
            assert!(tracking(clip).is_none());
            continue;
        }
        let w = tracking(clip).unwrap();
        for fps in [15, 30, 60, 90, 120, 144, 165, 180, 240] {
            for assist in [false, true] {
                let at = |i: u32| i as f32 * 60. / fps as f32;
                let amount: u32 = (0..2 * fps)
                    .map(|i| u32::from(w.correction(at(i), at(i + 1), assist)))
                    .sum();
                let native = if clip == 95 { 56 * 128 } else { 14 * 256 };
                assert_eq!(amount, if assist { native * 105 / 100 } else { native });
                assert_eq!(w.correction(w.end, w.end + 8., assist), 0);
                assert_eq!(w.correction(12., 11., assist), 0);
                assert_eq!(w.correction(0., w.start, assist), 0);
            }
        }
    }
}
