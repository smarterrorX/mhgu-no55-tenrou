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
    assert_eq!(brain.select_target(&t, 0, d, 0, None), None);
    assert_eq!(brain.select_target(&t, 6, d, 0, None), Some(1));
    brain.observe_seeded(super::super::OPENER, 1);
    t.land(6);
    assert_eq!(t.points, [0, 30_000, 30_000, 0]);
    t.advance(2., 15, Some(1), d);
    assert_eq!(t.points, [10, 29_930, 29_995, 10]);
    t.land(15);
    assert_eq!(brain.select_target(&t, 15, d, 0, None), Some(2));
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

#[test]
fn enhanced_prefers_only_a_live_comparable_gunner_before_commit() {
    use super::super::{Brain, OPENER};
    let mut t = Threat::default();
    t.points = [25000, 23500, 23499, 0];
    let d = [360000., 5000. * 5000., 1000000., 0.];
    for mut b in [Brain::new(false), Brain::classic(), Brain::new(true)] {
        assert_eq!(b.select_target(&t, 15, d, 2, None), Some(0));
        b.observe(OPENER);
        let mut redirected = 0;
        for seed in 0..=u16::MAX {
            b.seed = seed;
            let first = b.select_target(&t, 15, d, 2, None);
            let mut peer = Brain::new(b.enhanced());
            peer.restore(b.packed());
            assert_eq!(first, peer.select_target(&t, 15, d, 2, None));
            if first == Some(1) {
                redirected += 1;
            } else {
                assert_eq!(first, Some(0));
            }
            assert_eq!(b.seed, seed);
            assert_eq!(b.select_target(&t, 15, d, 2, Some(1)), Some(0));
            assert_eq!(b.select_target(&t, 13, d, 2, None), Some(0));
            assert_eq!(b.select_target(&t, 15, d, 4, None), Some(0));
            assert_eq!(b.select_target(&t, 15, d, 15, None), Some(0));
            for distance in [5001. * 5001., f32::INFINITY, f32::NAN] {
                let mut far = d;
                far[1] = distance;
                assert_eq!(b.select_target(&t, 15, far, 2, None), Some(0));
            }
        }
        assert_eq!(redirected, if b.enhanced() { 16384 } else { 0 });
    }
    t.points = [800, 0, 0, 0];
    assert!(!t.near_tie(0, 1));
    t.points = [50000, 49999, 0, 0];
    assert!(!t.near_tie(0, 1));
}

#[test]
fn enhanced_only_redirects_a_known_melee_primary() {
    use super::super::{Brain, OPENER, WeaponMasks};
    let mut b = Brain::new(true);
    b.observe_seeded(OPENER, 0);
    let mut t = Threat::default();
    t.points = [25000, 23500, 20000, 0];
    let d = [700. * 700., 5000. * 5000., 0., 0.];
    let pick = |melee| b.select_target(&t, 7, d, WeaponMasks { melee, ranged: 2 }, None);
    // An unknown seat or a Prowler is still an eligible primary, but the
    // enhanced bias may not replace it. A third seat never vetoes seat 0.
    assert_eq!(pick(0), Some(0));
    assert_eq!(pick(4), Some(0));
    assert_eq!(pick(1), Some(1));
    assert_eq!(pick(5), Some(1));
    let mut peer = Brain::default();
    peer.restore(b.packed());
    for seed in [0, 31, 32, 64, 96] {
        peer.seed = seed;
        for melee in [0, 1] {
            let before = peer.packed();
            let target = peer.select_target(&t, 7, d, WeaponMasks { melee, ranged: 2 }, None);
            assert_eq!(target, Some(u8::from(melee != 0 && seed < 32)));
            assert_eq!(peer.packed(), before);
        }
    }
}
