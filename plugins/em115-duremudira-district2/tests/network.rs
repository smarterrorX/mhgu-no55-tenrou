//! Compile with rustc --edition=2024 --test tests/network.rs.
//! These tests exercise the actual payload and timers, not GU's actor or HP paths.
#[allow(dead_code)]
#[path = "../src/brain/motion.rs"]
mod brain;
#[path = "../src/network/notices.rs"]
mod notices;
#[path = "../src/network/wire.rs"]
mod wire;

use notices::Notices;
use wire::{Frame, Pose, Receiver, Sender};

fn frame(slot: u8) -> Frame {
    Frame {
        slot,
        target: Some(2),
        opened: true,
        brain: 0x1000_0401,
        yaw: 0x7654,
        aim: 0xcdef,
    }
}

fn altitude(elapsed: f32) -> Pose {
    Pose {
        elapsed,
        position: [-114., 10000., -257.],
    }
}

fn entry(tx: &mut Sender, slot: u8) -> [u32; 4] {
    let (head, pose) = tx.send(frame(slot), true, None).unwrap();
    assert_eq!(pose, None);
    head
}

fn sample(tx: &mut Sender, slot: u8, elapsed: f32) -> ([u32; 4], [u32; 4]) {
    let (head, pose) = tx
        .send(frame(slot), false, Some(altitude(elapsed)))
        .unwrap();
    (head, pose.unwrap())
}

fn valid(f: Frame) -> bool {
    f == frame(f.slot)
}

#[test]
fn source_and_destination_word_order() {
    let mut tx = Sender::default();
    assert_eq!(
        entry(&mut tx, 129),
        [0xe50b_8103, 1, 0x1000_0401, 0xcdef_7654]
    );
    let (meta, pose) = sample(&mut tx, 129, 0.25);
    assert_eq!(meta, [0xe52b_8103, 0x0001_0001, 0x1000_0401, 0xcdef_7654]);
    assert_eq!(pose, [0xe54b_8103, 0x0001_0001, 0x4e20_0001, 0xfdfe_ff1c]);
}

#[test]
fn all_ai_slots_and_target_encodings_round_trip() {
    for slot in brain::IDLE..=brain::capture::MISS {
        for target in [None, Some(0), Some(1), Some(2), Some(3)] {
            let f = Frame {
                target,
                ..frame(slot)
            };
            let mut tx = Sender::default();
            let mut rx = Receiver::default();
            let (word, _) = tx.send(f, true, None).unwrap();
            assert_eq!(rx.accept(0, slot, true, word, |s| s == f), Some((f, None)));
            assert!(rx.accept(0, slot, true, word, |_| true).is_none());
            let elapsed = if brain::capture::timed(slot) {
                8204.5
            } else {
                302.5
            };
            let p = wire::paired(slot).then_some(altitude(elapsed));
            let (word, extra) = tx.send(f, false, p).unwrap();
            let mut result = rx.accept(0, slot, false, word, |s| s == f);
            if let Some(other) = extra {
                assert!(result.is_none());
                result = rx.accept(0, slot, false, other, |_| true);
            }
            assert_eq!(result, Some((f, p)));
        }
    }
}

#[test]
fn malformed_header_and_failed_brain_do_not_consume_the_action() {
    let mut tx = Sender::default();
    let mut rx = Receiver::default();
    assert!(tx.send(frame(127), true, None).is_none());
    assert!(tx.send(frame(255), true, None).is_none());
    let good = entry(&mut tx, 129);
    for delta in [
        1,
        1 << 8,
        4 << 16,
        1 << 20,
        1 << 21,
        1 << 22,
        1 << 23,
        1 << 24,
    ] {
        let mut bad = good;
        bad[0] ^= delta;
        assert!(rx.accept(2, 129, true, bad, |_| true).is_none());
    }
    assert!(rx.accept(4, 129, true, good, valid).is_none());
    assert!(rx.accept(2, 129, false, good, valid).is_none());
    assert!(rx.accept(2, 129, true, good, |_| false).is_none());
    assert!(rx.accept(2, 129, true, good, valid).is_some());
}

#[test]
fn snapshots_cannot_enter_or_restart_actions() {
    let mut tx = Sender::default();
    let mut rx = Receiver::default();
    let start = entry(&mut tx, 158);
    let snap = tx.send(frame(158), false, None).unwrap().0;
    assert!(rx.accept(1, 158, false, snap, valid).is_none());
    assert!(rx.accept(1, 158, true, start, valid).is_some());
    assert!(rx.accept(1, 158, true, snap, valid).is_none());
    assert!(rx.accept(1, 158, false, snap, valid).is_some());
    assert!(rx.accept(1, 158, false, snap, valid).is_none());
    let again = entry(&mut tx, 158);
    assert!(rx.accept(1, 158, true, again, valid).is_some());
    assert!(rx.accept(1, 158, false, snap, valid).is_none());
    assert!(rx.accept(1, 158, true, start, valid).is_none());
}

#[test]
fn adjacent_halves_reorder_and_older_complete_pair_is_rejected() {
    let mut tx = Sender::default();
    let mut rx = Receiver::default();
    assert!(
        rx.accept(2, 136, true, entry(&mut tx, 136), valid)
            .is_some()
    );
    let (first, first_pose) = sample(&mut tx, 136, 1.);
    let (second, second_pose) = sample(&mut tx, 136, 7.);
    assert!(rx.accept(2, 136, false, first, valid).is_none());
    assert!(rx.accept(2, 136, false, first, valid).is_none());
    assert!(rx.accept(2, 136, false, second_pose, valid).is_none());
    assert_eq!(
        rx.accept(2, 136, false, second, valid),
        Some((frame(136), Some(altitude(7.))))
    );
    assert!(rx.accept(2, 136, false, first_pose, valid).is_none());
    assert!(rx.accept(2, 136, false, first, valid).is_none());
}

#[test]
fn different_controller_or_generation_never_completes_a_pair() {
    let mut tx = Sender::default();
    let mut rx = Receiver::default();
    assert!(
        rx.accept(0, 134, true, entry(&mut tx, 134), valid)
            .is_some()
    );
    let (meta, pose) = sample(&mut tx, 134, 4.);
    assert!(rx.accept(0, 134, false, meta, valid).is_none());
    assert!(rx.accept(1, 134, false, pose, valid).is_none());
    assert!(
        rx.accept(0, 134, true, entry(&mut tx, 134), valid)
            .is_some()
    );
    assert!(rx.accept(0, 134, false, pose, valid).is_none());
    let (new_meta, new_pose) = sample(&mut tx, 134, 2.);
    assert!(rx.accept(0, 134, false, new_pose, valid).is_none());
    assert!(rx.accept(0, 134, false, new_meta, valid).is_some());
}

#[test]
fn invalid_or_orphaned_pose_cannot_poison_ordering() {
    let mut tx = Sender::default();
    let mut rx = Receiver::default();
    assert!(
        rx.accept(0, 135, true, entry(&mut tx, 135), valid)
            .is_some()
    );
    let (head, pose) = sample(&mut tx, 135, 17.);
    let mut invalid = pose;
    invalid[3] = 0x0000_7fff;
    assert!(rx.accept(0, 135, false, invalid, valid).is_none());
    let mut late = pose;
    late[1] |= 0x6000_0000;
    assert!(rx.accept(0, 135, false, late, valid).is_none());
    assert!(rx.accept(0, 135, false, head, valid).is_none());
    assert!(rx.accept(0, 135, false, pose, valid).is_some());
    for elapsed in [f32::NAN, f32::INFINITY, -1., 16_384.] {
        assert!(
            tx.send(frame(135), false, Some(altitude(elapsed)))
                .is_none()
        );
    }
    for position in [[0., f32::NAN, 0.], [0., 10_250., 0.], [2800., 0., 2700.]] {
        assert!(
            tx.send(
                frame(135),
                false,
                Some(Pose {
                    elapsed: 2.,
                    position
                })
            )
            .is_none()
        );
    }
}

#[test]
fn continuation_is_not_an_entry_and_does_not_reopen_after_return() {
    let mut first = Sender::default();
    let mut second = Sender::default();
    let mut rx = Receiver::default();
    let a = entry(&mut first, 158);
    assert!(rx.accept(1, 158, true, a, valid).is_some());
    let late = first.send(frame(158), false, None).unwrap().0;
    rx.select(Some(3));
    let inherited = second.send(frame(158), false, None).unwrap().0;
    assert!(rx.accept(3, 158, true, inherited, valid).is_none());
    assert!(rx.accept(3, 156, false, inherited, valid).is_none());
    assert!(rx.accept(3, 158, false, inherited, valid).is_some());
    rx.select(Some(1));
    assert!(rx.accept(1, 158, true, a, valid).is_none());
    assert!(rx.accept(1, 158, false, late, valid).is_none());
    first.release();
    let back = first.send(frame(158), false, None).unwrap().0;
    assert!(rx.accept(1, 158, false, back, valid).is_some());
    rx.release();
    assert!(rx.accept(1, 158, false, back, valid).is_none());
}

#[test]
fn wrap_around_and_half_space() {
    let mut tx = Sender::default();
    let mut rx = Receiver::default();
    let mut start = entry(&mut tx, 150);
    for (generation, accepted) in [
        (65534, true),
        (65535, true),
        (0, true),
        (32768, false),
        (65535, false),
        (1, true),
    ] {
        start[1] = generation;
        assert_eq!(rx.accept(1, 150, true, start, valid).is_some(), accepted);
    }
    let mut state = tx.send(frame(150), false, None).unwrap().0;
    for seq in [1u32, 32000, 63000, 65535, 1] {
        state[1] = 1 | (seq << 16);
        assert!(rx.accept(1, 150, false, state, valid).is_some());
    }
}

#[test]
fn only_native_initial_idle_or_first_wait_can_offer() {
    for group in 0..=u8::MAX {
        for slot in 0..=u8::MAX {
            assert_eq!(
                notices::intro_wait(group, slot, false),
                (group == 0 && slot == 0) || (group == 3 && slot == 128)
            );
            assert!(!notices::intro_wait(group, slot, true));
        }
    }
}

#[test]
fn stable_live_candidate_and_no_relay_loop() {
    let mut n = Notices::default();
    assert_eq!(n.offer(Some(4), f32::INFINITY), None);
    for _ in 0..11 {
        assert_eq!(n.offer(Some(2), 1.), None);
    }
    assert_eq!(n.offer(None, 1.), None);
    assert_eq!(n.offer(Some(1), 4.), None);
    for _ in 0..11 {
        assert_eq!(n.offer(Some(0), 1.), None);
    }
    assert_eq!(n.offer(Some(0), 1.), Some(0));
    n.transferred();
    for _ in 0..60 {
        assert_eq!(n.offer(Some(3), 4.), None);
    }
}

#[test]
fn immediate_health_publication_and_bounded_heartbeats() {
    let mut n = Notices::default();
    assert!(n.status(true, true, 0.));
    assert!(n.status(true, true, 1.));
    assert_eq!((0..120).filter(|_| n.status(true, false, 1.)).count(), 4);
    assert!(!n.status(false, true, 4.));
    assert!(n.sample(141, 1.));
    assert_eq!((0..120).filter(|_| n.sample(141, 1.)).count(), 20);
    n.new_action();
    assert!(n.sample(141, 0.));
    n.role_change(true);
    assert!(n.sample(141, 0.));
    for _ in 0..5 {
        assert!(n.offer(Some(0), 4.).is_none());
    }
}

#[test]
fn only_forward_visible_intervals_can_present_missing_cues() {
    for marker in [16., 460.] {
        let after = altitude(marker + 2.);
        let mut count = 0;
        // A stale pair, a genuine correction, its duplicate and a delayed
        // sample cover the marker once. The ordinary next tick starts after it.
        let mut elapsed = marker - 2.;
        for p in [altitude(marker - 3.), after, after, altitude(marker + 1.)] {
            if p.crosses_time(elapsed, true) {
                count += usize::from(elapsed <= marker && marker < p.elapsed);
                elapsed = p.elapsed;
            }
        }
        assert_eq!(count, 1);
        assert_eq!(elapsed, marker + 2.);
        assert!(!after.crosses_time(marker - 2., false));
        for invalid in [-1., f32::NAN, f32::INFINITY] {
            assert!(!after.crosses_time(invalid, true));
        }
    }
}

#[test]
fn rejected_attempt_clock_does_not_consume_the_pair() {
    let mut tx = Sender::default();
    let mut rx = Receiver::default();
    for slot in [244, 247, 249, 251, 254] {
        assert!(
            rx.accept(1, slot, true, entry(&mut tx, slot), valid)
                .is_some()
        );
        assert!(tx.send(frame(slot), false, Some(altitude(1024.))).is_none());
        let (head, pose) = sample(&mut tx, slot, 8212.25);
        let mut wrong = pose;
        wrong[2] = (wrong[2] & 0xffff0000) | (1024 * 4);
        assert!(rx.accept(1, slot, false, head, valid).is_none());
        assert!(rx.accept(1, slot, false, wrong, valid).is_none());
        let (_, accepted) = rx.accept(1, slot, false, pose, valid).unwrap();
        assert_eq!(accepted, Some(altitude(8212.25)));
        assert!(rx.accept(1, slot, false, pose, valid).is_none());
    }
}
