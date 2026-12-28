//! rustc --edition=2024 --test tests/flinch.rs
//! Use the runtime eligibility, one-shot interrupt and part-mask functions.
//! No GU scene, HP mutation or contact simulation.
#![allow(dead_code)]
#[path = "../src/brain/motion.rs"]
mod brain;
#[path = "../src/reactions/flinch.rs"]
mod flinch;
use flinch::{Queue, mask, origin};

// PC HD 11890424 and Vita 82583DB0, three consecutive 28-byte records.
const ROWS: [(u8, u8, u8); 3] = [(0, 2, 1), (1, 2, 2), (2, 2, 3)];

#[test]
fn reset_count_is_not_a_break_gate() {
    assert_eq!(flinch::GROUND, 61);
    let mut queue = Queue::default();
    let action = origin(155, 43, 0, (30000, 30000));
    assert!(action.is_some());
    for part in 0..8 {
        for count in 1..=3 {
            queue.crossed(part, action);
            assert_eq!(queue.offer(action), part < 7);
            assert_eq!(queue.take(action), part < 7);
            assert!(!queue.take(action));
            let bits = mask(&ROWS, |p| if p == part { count } else { 0 });
            assert_eq!(bits, if part < 3 && count >= 2 { 2 << part } else { 0 });
        }
    }
    assert_eq!(mask(&ROWS, |_| 2), 14);
}

#[test]
fn repeated_resets_coalesce_and_changes_cancel_the_offer() {
    let hit = origin(159, 1, 0, (21000, 30000));
    let mut queue = Queue::default();
    for part in [0, 0, 1, 5] {
        queue.crossed(part, hit);
    }
    assert!(queue.offer(hit) && queue.take(hit));
    assert!(!queue.offer(hit));
    for changed in [
        origin(159, 2, 0, (21000, 30000)),
        origin(161, 1, 0, (21000, 30000)),
        origin(159, 1, 0, (20000, 30000)),
        None,
    ] {
        queue.crossed(1, hit);
        assert!(!queue.offer(changed));
        assert!(!queue.offer(hit));
        queue.crossed(2, hit);
        assert!(queue.offer(hit));
        assert!(!queue.take(changed));
        assert!(!queue.take(hit));
    }
}

#[test]
fn opening_flight_and_thresholds_take_priority() {
    for slot in 0..=255 {
        let allowed = brain::valid(slot) && !brain::protected(slot) && slot != brain::HOME_JUMP;
        let ground = origin(slot, 7, 0, (30000, 30000));
        assert_eq!(ground.is_some(), allowed);
        if brain::airborne(slot) || (129..=142).contains(&slot) || slot == 146 {
            assert!(ground.is_none());
        }
    }
    for (phase, hp, maximum, allowed) in [
        (0, 20001, 30000, true),
        (0, 20000, 30000, false),
        (1, 10001, 30000, true),
        (1, 10000, 30000, false),
        (1, 20000, 60000, false),
        (2, 1, 30000, true),
        (2, 0, 30000, false),
        (1, 1, 0, false),
        (3, 1, 30000, false),
    ] {
        assert_eq!(origin(155, 7, phase, (hp, maximum)).is_some(), allowed);
    }
}
