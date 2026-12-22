use super::*;

#[test]
fn recovery_tracks_one_snapshot_of_one_shoulder_only() {
    let id = u16::from_le_bytes([3, 132]);
    let f = Frame {
        id,
        target: Some(3),
        yaw: 1234,
        aim: 1432,
        brain: 0x2ff3,
    };
    let mut a = Stream::default();
    let mut b = Stream::default();
    let entry = a.encode(f, false).unwrap();
    assert_eq!(shoulder(entry, [0.; 3]), None);
    assert_eq!(b.accept(2, Some(id), entry), Some(f));
    let snapshot = a.encode(f, true).unwrap();
    let goal = shoulder(snapshot, [920., 50., -1228.]).unwrap();
    assert!(is_shoulder(goal) && !is_action(goal));
    assert_eq!(b.shoulder_target(2, id, goal), None);
    assert_eq!(b.accept(2, None, snapshot), Some(f));
    assert_eq!(b.shoulder_target(2, id, goal), Some([920., -1228.]));
    assert_eq!(b.shoulder_target(3, id, goal), None);
    assert_eq!(b.shoulder_target(2, id + 256, goal), None);
    assert_eq!(b.accept(2, None, goal), None);
    let idle = Frame {
        id: u16::from_le_bytes([3, 128]),
        ..f
    };
    assert_eq!(
        b.accept(2, Some(idle.id), a.encode(idle, false).unwrap()),
        Some(idle)
    );
    assert_eq!(shoulder(a.encode(idle, true).unwrap(), [0.; 3]), None);
    assert_eq!(b.accept(2, Some(id), a.encode(f, false).unwrap()), Some(f));
    assert_eq!(b.shoulder_target(2, id, goal), None);
    assert_eq!(b.accept(2, None, snapshot), None);
    assert_eq!(b.shoulder_target(2, id, goal), None);
    b.take_over(id, 11);
    assert_eq!(b.shoulder_target(2, id, goal), None);
}

#[test]
fn native_part_replica_requires_matching_status() {
    let max = [6600, 8800, 5280, 5280, 5280, 5280, 8800];
    let mut source = PartStream::default();
    let mut peer = PartStream::default();
    source.set_maximum(33_000);
    peer.set_maximum(33_000);
    assert_eq!(peer.complete(Some(0), 33000, [0; 7], max), None);
    for i in 0..7 {
        let mut state = max;
        state[i] -= 17;
        let low = state.map(|n| n & 4095);
        let data = source.encode(32983, [0; 7], state).unwrap();
        peer.receive(0, data);
        assert_eq!(peer.complete(Some(0), 33000, [0; 7], low), None);
        assert_eq!(peer.complete(Some(0), 32983, [1; 7], low), None);
        assert_eq!(peer.complete(Some(0), 32983, [0; 7], max), None);
        assert_eq!(peer.complete(Some(0), 32983, [0; 7], low), Some(state));
        assert_eq!(peer.complete(Some(0), 32983, [0; 7], state), None);
        assert_eq!(peer.complete(Some(1), 32983, [0; 7], low), None);
        peer.receive(0, data);
        assert_eq!(peer.complete(Some(0), 32983, [0; 7], low), None);
        peer.receive(
            0,
            source
                .encode(32983, [0; 7], state.map(|n| n + 4096))
                .unwrap(),
        );
        assert_eq!(peer.complete(Some(0), 32983, [0; 7], low), None);
    }
}

#[test]
fn opening_only_uses_live_stable_members_and_is_one_shot() {
    for ctrl in 0..4 {
        for mask in 0u8..=16 {
            let mut m = Opening::default();
            for _ in 0..41 {
                assert_eq!(m.advance(Some(ctrl), mask, 1., false), None);
            }
            let first = mask.trailing_zeros() as u8;
            let expected = (first < ctrl && mask & (1 << ctrl) != 0).then_some(first);
            assert_eq!(m.advance(Some(ctrl), mask, 1., false), expected);
            for _ in 0..90 {
                assert_eq!(m.advance(Some(ctrl), mask, 1., false), None);
            }
        }
    }
    let mut m = Opening::default();
    for mask in [15, 14, 15, 0, 15, 14, 10] {
        for _ in 0..41 {
            assert_eq!(m.advance(Some(3), mask, 1., false), None);
        }
    }
    assert_eq!(m.advance(Some(3), 10, 1., false), Some(1));
    let mut m = Opening::default();
    for frame in 0..160 {
        assert_eq!(m.advance(Some(1), 15, 1., frame == 41), None);
    }
}

#[test]
fn no_return_to_departed_controller_while_its_actor_is_left_alive() {
    let mut owners = Controllers::default();
    let mut relay = Relay::default();
    for slot in [Some(1), None, Some(255), Some(0)] {
        owners.observe(slot);
    }
    for _ in 0..600 {
        let offer = relay.advance(Some(0), 0b0010, false, 1.);
        assert_eq!(offer.filter(|&to| owners.can_offer(to)), None);
    }
    assert!(!owners.can_offer(1));
    assert!(!owners.can_offer(255));
    assert!(owners.can_offer(2));
    assert!(owners.can_offer(3));
    for _ in 0..89 {
        assert_eq!(relay.advance(Some(0), 4, false, 1.), None);
    }
    assert_eq!(
        relay
            .advance(Some(0), 4, false, 1.)
            .filter(|&to| owners.can_offer(to)),
        Some(2)
    );
    owners.observe(Some(2));
    assert!(!owners.can_offer(2));
    assert!(Controllers::default().can_offer(1));
}

#[test]
fn relay_after_quiet_single_target() {
    for dt in [0.5, 1., 2.] {
        let mut r = Relay::default();
        for mask in [0, 1, 3, 6, 7, 16] {
            for _ in 0..150 {
                assert_eq!(r.advance(Some(0), mask, false, dt), None);
            }
        }
        for _ in 0..(58. / dt) as usize {
            assert_eq!(r.advance(Some(0), 4, false, dt), None);
        }
        assert_eq!(r.advance(Some(0), 4, true, dt), None);
        for _ in 1..(60. / dt) as usize {
            assert_eq!(r.advance(Some(0), 4, false, dt), None);
        }
        assert_eq!(r.advance(Some(0), 4, false, dt), Some(2));
        for _ in 0..(58. / dt) as usize {
            assert_eq!(r.advance(Some(0), 4, false, dt), None);
        }
        assert_eq!(r.advance(None, 4, false, dt), None);
        assert_eq!(r.advance(Some(0), 4, false, dt), None);
        assert_eq!(r.advance(Some(1), 2, false, dt), None);
    }
}
#[test]
fn closing_between_consecutive_volley_frames_does_not_strand_the_last_hit() {
    // A real handoff: two 4 HP contacts 22 ms apart. The old two-frame
    // timer dropped the final 29992 status when the sender quit.
    for dt in [0., 0.5, 1., 1.32, 1.99, 2., 4.] {
        let mut status = StatusNotices::default();
        let mut committed = vec![];
        for hp in [29996, 29992] {
            status.damage_committed();
            if status.advance(Some(1), true, dt) {
                committed.push(hp);
            }
            assert!(!status.advance(Some(1), false, 0.));
        }
        assert_eq!(committed, [29996, 29992]);
        assert!(!status.advance(None, false, dt));
    }
}

#[test]
fn status_bursts_have_two_echoes_and_cancel_on_handoff() {
    for step in [0.5, 1., 2.] {
        let mut s = StatusNotices::default();
        let mut calls = Vec::new();
        for n in 0..(50. / step) as usize {
            let t = n as f32 * step;
            if s.advance(Some(0), (2. ..=8.).contains(&t), step) {
                calls.push(t);
            }
        }
        assert_eq!(calls, [2., 4., 6., 8., 14., 26.]);
    }
    let mut s = StatusNotices::default();
    assert!(!s.advance(None, true, 1.));
    assert!(s.advance(Some(1), true, 1.));
    assert!(!s.advance(Some(1), true, 1.));
    assert!(!s.advance(Some(0), false, 32.));
    assert!(s.advance(Some(0), true, 1.));
    assert!(!s.advance(None, true, 32.));
    assert!(!s.advance(Some(0), false, 32.));
}

const A: Frame = Frame {
    id: 0x9103,
    target: Some(3),
    yaw: 65535,
    aim: 32768,
    brain: 0x38a9ff00,
};
#[test]
fn inherited_motion_is_only_a_snapshot() {
    let (mut first, mut next, mut guest) =
        (Stream::default(), Stream::default(), Stream::default());
    let start = first.encode_phase(A, false, Some(2)).unwrap();
    for rx in [&mut next, &mut guest] {
        assert_eq!(rx.accept(0, Some(A.id), start), Some(A));
    }
    next.take_over(A.id, 7);
    let update = Frame { brain: 222, ..A };
    let lost = next.encode(update, true).unwrap();
    let retry = next.encode(update, true).unwrap();
    assert!(is_continuation(retry));
    assert_eq!(guest.accept(1, Some(A.id), retry), None);
    assert_eq!(guest.accept(1, None, retry), Some(update));
    assert_eq!(guest.accept(1, None, lost), None);
    let next_action = next.encode_phase(A, false, Some(9)).unwrap();
    assert!(!is_continuation(next_action));
    assert_eq!(guest.accept(1, Some(A.id), next_action), Some(A));
    assert_eq!(guest.accept(1, None, retry), None);
    next.relinquish();
    assert!(next.encode(A, true).is_none());
    // GU has already selected the original owner again.
    assert_eq!(guest.accept(0, Some(A.id), start), None);
    first.relinquish();
    first.take_over(A.id, 10);
    assert_eq!(
        guest.accept(0, None, first.encode(A, true).unwrap()),
        Some(A)
    );
}

#[test]
fn double_loss_and_ownership_change() {
    let mut s = StatusNotices::default();
    let frames: Vec<_> = (0..200)
        .filter(|&n| s.advance(Some(1), n == 0, 1.))
        .collect();
    assert_eq!(frames, [0, 6, 18, 90, 180]);
    assert!(!s.advance(None, true, 1.));
    assert!(!(0..300).any(|_| s.advance(None, false, 1.)));
    assert!(s.advance(Some(2), true, 1.));
    assert!(!s.advance(None, false, 1.));
    assert!(!(0..100).any(|_| s.advance(Some(1), false, 1.)));
}

#[test]
fn overtaken_action() {
    let mut tx = Stream::default();
    let mut rx = Stream::default();
    let a = tx.encode(A, false).unwrap();
    let b = Frame {
        yaw: 1,
        brain: 2,
        ..A
    };
    let s = tx.encode(b, true).unwrap();
    assert_eq!(rx.accept(0, None, s), None);
    assert_eq!(rx.accept(0, Some(A.id), a), Some(b));
    assert_eq!(rx.accept(0, Some(A.id), a), None);
    assert_eq!(rx.accept(0, None, s), None);
    assert_eq!(rx.accept(0, None, tx.encode(b, true).unwrap()), Some(b));
    let next = tx.encode(A, false).unwrap();
    assert_eq!(rx.accept(0, Some(A.id), next), Some(A));
    assert_eq!(rx.accept(0, Some(A.id), a), None);
    assert_eq!(rx.accept(2, Some(A.id), a), Some(A));
}
#[test]
fn packet_loss_reorder_and_returning_owner() {
    let mut streams: [Stream; 4] = Default::default();
    let mut tx = Stream::default();
    let mut delayed = None;
    let mut phase = 0;
    for n in 0..24000 {
        let owner = ((n / 30) % 4) as u8;
        let f = Frame { yaw: n, ..A };
        let msg = tx.encode_phase(f, false, Some(phase)).unwrap();
        let s = tx.encode(f, true).unwrap();
        for (j, rx) in streams.iter_mut().enumerate() {
            if j == 2 && n % 7 == 0 {
                continue;
            }
            if j == 1 && n % 3 == 0 {
                assert_eq!(rx.accept(owner, None, s), None);
            }
            if let Some(old) = delayed
                && j != 2
                && n % 30 == 0
                && n >= 120
                && owner == 0
            {
                assert_eq!(rx.accept(owner, Some(f.id), old), None);
            }
            assert_eq!(rx.accept(owner, Some(f.id), msg), Some(f));
            assert_eq!(rx.phase(), Some(phase));
            assert_eq!(rx.accept(owner, Some(f.id), msg), None);
            if j != 1 {
                assert_eq!(rx.accept(owner, None, s), Some(f));
            }
        }
        if n % 120 == 0 {
            delayed = Some(msg);
        }
        phase = (phase + 1) % 60;
    }
}

#[test]
fn every_scene_frame_survives_serial_rollover() {
    for start in [0, 1, 0x7fff, 0xffc1, 0xffff] {
        for phase in 0..60 {
            let mut tx = Stream {
                serial: start,
                ..Stream::default()
            };
            let mut rx = Stream::default();
            let entry = tx.encode_phase(A, false, Some(phase)).unwrap();
            let distance = (entry[1] as u16).wrapping_sub(start);
            assert!((1..=64).contains(&distance));
            assert_eq!((entry[1] & 15) as u8, phase / 2 % 15);
            assert_eq!(rx.accept(0, Some(A.id), entry), Some(A));
            assert_eq!(rx.phase(), Some(phase));
        }
    }
}

#[test]
fn full_quest_notice_schedule() {
    // Simulate a hit every three GU frames, then a quiet tail. Drop two
    // successive publishes on every ownership change and on the last hit.
    let mut senders: [StatusNotices; 4] = Default::default();
    let mut hp = 33000;
    let mut copies = [hp; 4];
    let mut updates = 0;
    let mut drop_count = 0;
    for frame in 0..36000 {
        let owner = frame / 9000;
        let hit = frame < 35800 && frame % 3 == 0;
        let change = frame % 9000 == 0;
        if hit {
            hp -= 1;
        }
        if change || frame == 35799 {
            drop_count = 2;
        }
        for (slot, state) in senders.iter_mut().enumerate() {
            let local = (slot == owner).then_some(slot as u8);
            if state.advance(local, hit || change, 1.) {
                assert_eq!(slot, owner);
                updates += 1;
                if drop_count > 0 {
                    drop_count -= 1;
                } else {
                    copies.fill(hp);
                }
            }
        }
        if frame % 9000 == 20 || frame == 35900 {
            assert!(copies.iter().all(|&n| (hp..=hp + 1).contains(&n)));
        }
    }
    // At most one publish per hit, plus initial handoffs and idle refreshes.
    assert!(updates <= 11940);
    assert_eq!(copies, [hp; 4]);
}

#[test]
fn rollover_and_malformed() {
    let mut tx = Stream::default();
    let mut rx = Stream::default();
    tx.serial = 65534;
    assert!(tx.encode(A, true).is_none());
    let a = tx.encode(A, false).unwrap();
    for bits in [1, 1 << 19, 1 << 24, 1 << 16, 1 << 22] {
        let mut bad = a;
        bad[0] ^= bits;
        assert_eq!(rx.accept(1, Some(A.id), bad), None);
    }
    assert_eq!(rx.accept(1, Some(A.id), a), Some(A));
    for _ in 0..70000 {
        let packet = tx.encode(A, true).unwrap();
        assert_eq!(rx.accept(1, None, packet), Some(A));
        if tx.serial % 1000 == 0 {
            assert_eq!(
                rx.accept(1, Some(A.id), tx.encode(A, false).unwrap()),
                Some(A)
            );
        }
    }
}

#[test]
fn dense_melee_keeps_native_damage_and_both_settled_echoes() {
    for owner in 0..4 {
        for (frames, expected) in [(0.5, 21), (1., 21), (2., 11), (3., 8)] {
            let mut s = StatusNotices::default();
            let mut complete = Vec::new();
            for n in 0..(120. / frames) as u16 {
                s.damage_committed();
                assert!(s.advance(Some(owner), true, frames));
                if s.full_report(true) {
                    complete.push(n);
                }
            }
            assert_eq!(&complete[..2], &[0, 1]);
            assert_eq!(complete.len(), expected);
            let mut echoed = Vec::new();
            for n in 1..=(24. / frames) as u16 {
                if s.advance(Some(owner), false, frames) {
                    assert!(s.full_report(false));
                    echoed.push((f32::from(n) * frames) as u8);
                }
            }
            assert_eq!(echoed, [6, 18]);
        }
    }
}

#[test]
fn stalls_do_not_accumulate_detail_credit_or_delay_native_reports() {
    let mut sync = StatusNotices::default();
    for (i, frames) in [1., 1., 5., 15., 40., 2., 1.].into_iter().enumerate() {
        sync.damage_committed();
        assert!(sync.advance(Some(2), true, frames));
        assert_eq!(sync.full_report(true), matches!(i, 0 | 1 | 6));
    }
    assert!(sync.advance(Some(2), false, 6.));
    assert!(sync.full_report(false));
    assert!(sync.advance(Some(2), false, 12.));
    assert!(sync.full_report(false));
}

#[test]
fn handoff_or_urgent_report_clears_melee_budget() {
    for (before, after) in [(0, 1), (3, 0)] {
        let mut s = StatusNotices::default();
        for full in [true, true, false] {
            s.damage_committed();
            assert!(s.advance(Some(before), true, 1.));
            assert_eq!(s.full_report(true), full);
        }
        s.damage_committed();
        assert!(s.advance(Some(after), true, 1.));
        assert!(s.full_report(true));
        for _ in 0..120 {
            s.damage_committed();
            assert!(s.advance(Some(after), true, 1.));
            assert!(s.full_report(false));
        }
        assert!(!s.advance(None, false, 1.));
        assert!(!s.advance(Some(before), false, 1.));
    }
}

#[test]
fn short_cart_preserves_only_known_melee_parties() {
    for missing in [1, 2, 4, 8] {
        let here = 15 ^ missing;
        let mut s = StatusNotices::default();
        s.advance(Some(0), false, 1.);
        for _ in 0..2 {
            assert!(!s.melee_window(15, (here, here), 1.));
        }
        assert!(!s.melee_window(15, (15, 15), 1.));
        assert!(s.melee_window(15, (15, 15), 1.));
        assert!(!s.melee_window(15, (here, here), 1.));
        // Faint to camp, then the return trip. The previous 20 s limit
        // expired while three hunters were still taking beam counters.
        for elapsed in [719., 480., 600., 599.] {
            assert!(s.melee_window(15, (here, here), elapsed));
        }
        assert!(!s.melee_window(15, (here, here), 1.));
        assert!(!s.melee_window(15, (15, 15), 1.));
        assert!(s.melee_window(15, (15, 15), 1.));
        // Losing the shooter or an unknown class cannot arm this exception.
        assert!(!s.melee_window(15, (15, here), 1.));
        for _ in 0..2 {
            assert!(!s.melee_window(15, (here, here), 1.));
        }
        // Three known hunters are sufficient in a three-player room, but
        // they cannot vouch for a fourth who has never been seen.
        assert!(s.melee_window(here, (here, here), 1.));
        assert!(!s.melee_window(15, (here, here), 1.));
    }
}

#[test]
fn swaps_and_controller_changes_force_full_details() {
    let mut s = StatusNotices::default();
    s.advance(Some(0), false, 1.);
    s.melee_window(15, (15, 15), 1.);
    s.melee_window(15, (7, 7), 1.);
    assert!(s.melee_window(15, (7, 7), 1.));
    assert!(!s.melee_window(15, (11, 11), 1.));
    assert!(!s.melee_window(15, (11, 11), 1.));
    s.melee_window(15, (15, 15), 1.);
    s.melee_window(15, (7, 7), 1.);
    assert!(s.melee_window(15, (7, 7), 1.));
    s.advance(Some(1), false, 1.);
    assert!(!s.melee_window(15, (7, 7), 1.));
    assert!(!s.melee_window(15, (3, 3), 1.));
    assert!(!s.melee_window(15, (7, 3), 1.));
}

#[test]
fn reserve_opening_details_only_for_confirmed_owner_counters() {
    let mut s = StatusNotices::default();
    assert!(s.advance(Some(1), true, 1.));
    s.counter_sent(2);
    assert!(s.full_report(true));
    assert!(s.full_report(false));
    for step in 0..19 {
        s.counter_sent(1);
        s.damage_committed();
        assert!(s.advance(Some(1), true, 1.));
        assert_eq!(s.full_report(true), matches!(step, 6 | 12 | 18));
    }
    for _ in 0..5 {
        assert!(!s.advance(Some(1), false, 1.));
    }
    assert!(s.advance(Some(1), false, 1.));
    assert!(s.full_report(false));
    s.counter_sent(1);
    assert!(s.full_report(false));
    assert!(s.full_report(true));
    assert!(s.full_report(false));
    s.counter_sent(1);
    assert!(s.advance(Some(0), true, 1.));
    assert!(s.full_report(true));
}
