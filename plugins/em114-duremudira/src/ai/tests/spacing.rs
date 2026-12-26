use super::super::{SELECTOR, bucket, resolve};
use super::*;

#[test]
fn all_columns_retain_native_identity_in_normal_range() {
    let action = |id, i| resolve(id, 0, false, i);
    for rows in SELECTOR {
        for (i, d) in [500., 900., 900., 1500., 1500.].into_iter().enumerate() {
            for col in 0..32 {
                assert_eq!(
                    select(&rows[i], (col as u16) << 11, d, 0, 21845, action),
                    (rows[i][col], col)
                );
            }
        }
    }
}

#[test]
fn reroll_preserves_each_column_and_evaluates_it_once() {
    // The first seven choices on row 0 are all macro 17, slot 139.
    // A repeat must pick among 25 columns, including all six macro 20s.
    let row = &SELECTOR[0][0];
    for low in 0..2048u16 {
        let visited = core::cell::Cell::new(0u32);
        let action = |id, i| {
            let bit = 1u32 << i;
            assert_eq!(visited.get() & bit, 0);
            visited.set(visited.get() | bit);
            resolve(id, 0, true, i)
        };
        let col = 7 + usize::from(low) * 25 / 2048;
        assert_eq!(select(row, low, 500., 139, 21845, action), (row[col], col));
        assert_eq!(visited.get(), u32::MAX);
    }
}

#[test]
fn far_draws_do_not_collapse_to_short_range_after_history_or_handoff() {
    for d in [
        2501., 3000., 3001., 4000., 4001., 4500., 4501., 4800., 4801., 6200.,
    ] {
        for yaw in [0, 21845, -32000] {
            let action = |id, i| resolve(id, yaw, false, i);
            for rows in SELECTOR {
                let row = &rows[bucket(d, yaw)];
                for prev in [0, 129, 134, 138, 144, 145, 146, 156, 158] {
                    for k in 0..32 {
                        for low in [0, 32, 511, 1024, 2047] {
                            let (id, i) = select(row, (k << 11) | low, d, prev, yaw, action);
                            assert!(reaches(id, d));
                            if d <= 4800. {
                                assert_ne!(family(action(id, i)), prev);
                            } else {
                                assert_eq!(id, 19)
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn resample_before_commit_without_bypassing_native_wall_branch() {
    assert_eq!(after_turn(8, 3000., false), 8);
    assert_eq!(after_turn(8, 3001., false), 19);
    assert_eq!(after_turn(14, 4500., false), 19);
    assert_eq!(after_turn(14, 200., true), 14);
    assert_eq!(after_turn(14, 200., false), 11);
    assert_eq!(after_turn(19, 600., false), 11);
    assert_eq!(after_turn(19, 601., false), 19);
}

#[test]
fn classic_tail_needs_a_reachable_hunter_behind_even_when_blocked() {
    use super::super::{Brain, IDLE, OPENER, clips};
    for rage in [true, false] {
        for wall in [true, false] {
            for (d, yaw, can_tail) in [
                (500., 0, false),
                (500., 21844, false),
                (500., -21844, false),
                (500., 21845, true),
                (500., -21845, true),
                (1550., i16::MIN, true),
                (1550.5, i16::MIN, false),
                (2900., 0, false),
            ] {
                let mut classic = Brain::classic();
                classic.observe(OPENER);
                classic.observe(IDLE);
                classic.set_enraged(rage);
                classic.set_wall(wall);
                let mut tails = 0;
                for seed in 0..=u16::MAX {
                    classic.seed = seed;
                    let slot = classic.choose(IDLE, 1, 1, d, yaw);
                    if clips(slot).contains(&91) {
                        tails += 1;
                    }
                }
                assert_eq!(tails != 0, can_tail, "{rage} {wall} {d} {yaw}");
            }
        }
    }
    for slot in 156..=159 {
        assert!(!clips(slot).contains(&91));
    }
    for wall in [true, false] {
        let mut hd = Brain::new(false);
        hd.observe(OPENER);
        hd.observe(IDLE);
        hd.set_wall(wall);
        hd.seed = 7;
        assert_eq!(hd.choose(IDLE, 100, 100, 500., 0), 130);
    }
}

#[test]
fn keep_each_hunters_hits_separate_and_forget_a_departed_attacker() {
    let mut front = Front::default();
    for frame in 0..120 {
        if frame <= 1 {
            front.hit(0);
        }
        if frame == 62 {
            front.hit(1);
        }
        front.advance(1., 3);
        assert_eq!(front.ready(3), None);
    }
    front.hit(1);
    front.advance(1., 3);
    assert_eq!(front.ready(1), None);
    assert_eq!(front.ready(3), Some(1));
    front.advance(1., 1);
    assert_eq!(front.ready(3), None);
    assert!(Front::contains(950., -9102) && !Front::contains(950., 9103));
    assert!(!Front::contains(951., 0));
}

#[test]
fn front_counter_uses_the_existing_turn_and_cannot_override_hp_casts() {
    use super::super::{Brain, HEALTH, IDLE, OPENER, clips};
    let mut b = Brain::classic();
    let mut front = Front::default();
    front.hit(1);
    front.advance(105., 2);
    front.hit(1);
    front.advance(15., 2);
    let request = |b: &Brain, slot, hp, distance, yaw| {
        b.counter(slot, (hp, 100), &front, 3, |id| {
            assert_eq!(id, 1);
            Some((distance, yaw))
        })
    };
    assert_eq!(request(&b, IDLE, 100, 400., 0), None);
    b.observe(OPENER);
    b.observe(IDLE);
    assert_eq!(request(&b, IDLE, 49, 700., 0), None);
    assert_eq!(b.choose(IDLE, 49, 100, 700., 0), HEALTH);
    assert_eq!(request(&b, IDLE, 100, 700., 0), Some((1, 142)));
    assert_eq!(request(&b, 153, 100, 700., 0), None);
    assert_eq!(request(&b, IDLE, 100, 700., 10000), None);
    let (hunter, turn) = request(&b, IDLE, 100, 700., 6000).unwrap();
    assert_eq!((hunter, turn), (1, 166));
    b.observe(turn);
    let mut replica = Brain::default();
    replica.restore(b.packed());
    assert_eq!(replica.choose(turn, 100, 100, 700., 0), 142);
    assert_eq!(replica.choose(turn, 49, 100, 700., 0), HEALTH);
    assert_eq!(clips(142), [100]);
    replica.observe(142);
    replica.observe(IDLE);
    assert_eq!(request(&replica, IDLE, 100, 700., 0), None);
}

#[test]
fn front_target_only_changes_on_a_valid_decision_and_never_replays_on_handoff() {
    use super::super::{Brain, HEALTH, IDLE, OPENER};
    // Seat 0 is behind the tail. Only seat 1 has been pressing the front legs.
    let mut front = Front::default();
    for frame in 0..119 {
        if matches!(frame, 0 | 15) {
            front.hit(1);
        }
        front.advance(1., 2);
    }
    let mut b = Brain::classic();
    b.observe_seeded(OPENER, 123);
    b.observe(IDLE);
    let sight = |i| Some((950., if i == 1 { 910 } else { i16::MIN }));
    assert_eq!(b.counter(IDLE, (100, 100), &front, 3, sight), None);
    front.advance(1., 2);
    let original = b.packed();
    for _ in 0..2 {
        assert_eq!(b.counter(IDLE, (50, 100), &front, 3, sight), Some((1, 142)));
        assert_eq!(b.counter(IDLE, (49, 100), &front, 3, sight), None);
        assert_eq!(b.counter(IDLE, (100, 100), &front, 1, sight), None);
        assert_eq!(b.counter(IDLE, (100, 100), &front, 3, |_| None), None);
        assert_eq!(
            b.counter(IDLE, (100, 100), &front, 3, |_| Some((951., 0))),
            None
        );
        assert_eq!(b.packed(), original);
    }
    b.observe(HEALTH);
    b.observe(IDLE);
    assert_eq!(b.counter(IDLE, (19, 100), &front, 3, sight), None);
    b.observe(142);
    b.observe(IDLE);
    let mut peer = Brain::default();
    peer.restore(b.packed());
    assert_eq!(peer.counter(IDLE, (100, 100), &front, 3, sight), None);
    for enhanced in [false, true] {
        let mut other = Brain::new(enhanced);
        other.observe(OPENER);
        other.observe(IDLE);
        assert_eq!(other.counter(IDLE, (100, 100), &front, 3, sight), None);
    }
}
