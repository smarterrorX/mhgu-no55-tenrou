use super::*;

const INITIAL: Record = Record {
    hp: 30000,
    parts: [1500, 2000, 1200, 1200, 1200, 1200, 2000],
    stagger: [0; 7],
    cut: 2400,
};
// Final state of the phase 7 four-bow run. The 5 and 2 point contacts
// hit part 5 and the 11 point contact hit part 0.
const VOLLEY: Record = Record {
    hp: 29982,
    parts: [1489, 2000, 1200, 1200, 1200, 1193, 2000],
    ..INITIAL
};

fn packets(tx: &mut PartStream, state: Record) -> [Words; 2] {
    let a = tx.encode(state.hp, state.stagger, state.parts).unwrap();
    [a, state.seal(a, tx.maximum()).unwrap()]
}

fn consume(previous: Record, current: Record, data: &[Words], frames: f32) -> Option<Record> {
    let mut r = PartStream::default();
    for &d in data {
        r.receive(2, d);
    }
    assert!(r.inherit((Some(2), false), previous, 1.).is_none());
    let result = r.inherit((Some(1), true), current, frames);
    assert!(r.inherit((Some(1), true), current, 1.).is_none());
    result
}

#[test]
fn direct_handoffs_cover_every_part_every_pair_and_lost_type2() {
    for owner in 0..4 {
        for new in (0..4).filter(|&i| i != owner) {
            for index in 0..7 {
                let mut next = INITIAL;
                next.hp -= 16;
                next.parts[index] -= 16;
                let [a, b] = packets(&mut PartStream::default(), next);
                for permutation in [[a, b], [b, a]] {
                    for before in [INITIAL, next] {
                        let mut r = PartStream::default();
                        assert_eq!(r.inherit((Some(owner), false), before, 1.), None);
                        for msg in permutation {
                            r.receive(owner, msg);
                        }
                        assert_eq!(r.diagnostic(), Some((owner, 1, next)));
                        assert_eq!(r.diagnostic(), None);
                        for msg in permutation {
                            r.receive(owner, msg);
                        }
                        assert_eq!(r.diagnostic(), None);
                        let restored = r.inherit((Some(new), true), INITIAL, 1.);
                        assert_eq!(restored, Some(next)); // missing native state or exact rollback
                        assert_eq!(r.inherit((Some(new), true), INITIAL, 1.), None);
                    }
                }
            }
        }
    }
}

#[test]
fn refuse_missing_legacy_expired_or_torn_records() {
    let mut tx = PartStream::default();
    let [a, b] = packets(&mut tx, VOLLEY);
    let [c, d] = packets(&mut tx, VOLLEY);
    for data in [
        vec![a],
        vec![b],
        vec![a, d],
        vec![c, b],
        vec![a, b, c],
        vec![a, b, d],
    ] {
        assert_eq!(consume(INITIAL, INITIAL, &data, 1.), None);
    }
    for bit in 0..256 {
        let mut data = [a, b];
        data[bit / 128][(bit / 32) % 4] ^= 1 << (bit % 32);
        assert_eq!(consume(INITIAL, INITIAL, &data, 1.), None, "bit {bit}");
    }
    assert_eq!(consume(INITIAL, INITIAL, &[a, b], 44.), Some(VOLLEY));
    assert_eq!(consume(INITIAL, INITIAL, &[a, b], 45.), None);
    assert_eq!(consume(INITIAL, INITIAL, &[a, b], f32::NAN), None);
    assert_eq!(consume(INITIAL, INITIAL, &[c, a, d, b], 1.), Some(VOLLEY));
}

#[test]
fn no_replay_after_settlement_cut_stagger_death_or_concurrent_hit() {
    let mut tx = PartStream::default();
    let pair = packets(&mut tx, VOLLEY);
    assert!(consume(INITIAL, VOLLEY, &pair, 1.).is_none());
    assert!(consume(VOLLEY, VOLLEY, &pair, 1.).is_none());
    let simultaneous = Record {
        hp: 29999,
        ..INITIAL
    };
    assert!(consume(INITIAL, simultaneous, &pair, 1.).is_none());
    for current in [
        Record {
            hp: 29983,
            ..INITIAL
        },
        Record { hp: 0, ..INITIAL },
        Record {
            hp: 30001,
            ..INITIAL
        },
        Record {
            cut: 2399,
            ..INITIAL
        },
        Record {
            stagger: [1; 7],
            ..INITIAL
        },
        Record {
            hp: 29981,
            ..VOLLEY
        },
    ] {
        assert!(consume(INITIAL, current, &pair, 1.).is_none());
        assert!(consume(current, current, &pair, 1.).is_none());
    }
    for conflict in [
        Record {
            cut: 2399,
            ..VOLLEY
        },
        Record {
            stagger: [1; 7],
            ..VOLLEY
        },
        Record {
            parts: INITIAL.parts,
            ..VOLLEY
        },
        Record { hp: 1, ..VOLLEY },
    ] {
        assert!(consume(INITIAL, INITIAL, &packets(&mut tx, conflict), 1.).is_none());
    }
}

#[test]
fn no_cross_controller_pairing_or_stale_handoff() {
    let [a, b] = packets(&mut PartStream::default(), VOLLEY);
    for (sender, seal_from, next) in [(2, 0, 1), (1, 2, 0), (3, 3, 1), (2, 2, 2), (2, 2, 4)] {
        let mut r = PartStream::default();
        r.receive(sender, a);
        r.receive(seal_from, b);
        assert_eq!(r.inherit((Some(2), false), INITIAL, 1.), None);
        assert_eq!(r.inherit((Some(next), true), INITIAL, 1.), None);
    }
    let mut r = PartStream::default();
    r.receive(2, a);
    r.receive(2, b);
    for role in [
        (Some(2), false),
        (None, false),
        (Some(2), false),
        (Some(1), true),
    ] {
        assert!(r.inherit(role, INITIAL, 1.).is_none());
    }
}

#[test]
fn encoding_rollover_per_peer_and_every_counter_boundary() {
    let mut rx = PartStream::default();
    let mut tx = PartStream {
        serial: 65533,
        ..PartStream::default()
    };
    for n in 0..70000u32 {
        let hp = 1 + n % 30000;
        let cut = (n % 2401) as u16;
        let parts = INITIAL.parts.map(|p| p - (n % u32::from(p)) as u16);
        let state = Record {
            hp,
            cut,
            parts,
            stagger: [(n % 15) as u8; 7],
        };
        let [a, b] = packets(&mut tx, state);
        rx.receive(1, b);
        rx.receive(1, a);
        assert_eq!(rx.diagnostic(), Some((1, tx.serial, state)));
        assert_eq!(rx.inherit((Some(1), false), state, 1.), None);
    }
}

#[test]
fn four_player_volley_loss_and_direct_recovery_without_copy_replay() {
    let mut peers: [PartStream; 4] = Default::default();
    let mut state = [INITIAL; 4];
    state[0] = VOLLEY;
    let [a, b] = packets(&mut peers[0], VOLLEY);
    for p in 1..=3 {
        peers[p].inherit((Some(0), false), INITIAL, 1.);
        peers[p].receive(0, a);
        if p != 2 {
            peers[p].receive(0, b);
        } // e8 lost only at 2
        if p == 3 {
            state[p] = VOLLEY;
        } // native update reaches only 3
    }
    state[1] = peers[1].inherit((Some(1), true), state[1], 1.).unwrap();
    let [a, b] = packets(&mut peers[1], state[1]);
    for p in 2..=3 {
        peers[p].receive(1, b);
        peers[p].receive(1, a);
        assert!(peers[p].inherit((Some(1), false), state[p], 1.).is_none());
        assert_eq!(peers[p].diagnostic(), Some((1, 1, VOLLEY)));
        state[p] = state[1]; // GU type-2 receive
        assert!(peers[p].inherit((Some(1), false), state[p], 1.).is_none());
        assert!(
            peers[p]
                .inherit((Some(p as u8), true), state[p], 1.)
                .is_none()
        );
    }
    assert_eq!(state, [VOLLEY; 4]);
}

fn scaled(maximum: u32) -> PartStream {
    let mut stream = PartStream::default();
    stream.set_maximum(maximum);
    stream
}

#[test]
fn scaled_volley_preserves_full_hp_in_either_order_for_all_peers() {
    for max in [
        15_000,
        30_000,
        33_000,
        60_000,
        65_535,
        65_536,
        90_000,
        1 << 23,
        1 << 27,
        i32::MAX as u32,
    ] {
        let before = Record { hp: max, ..INITIAL };
        assert!(!before.valid(max - 1));
        assert!(!before.valid(i32::MAX as u32 + 1));
        let next = Record {
            hp: max - 18,
            ..VOLLEY
        };
        let [a, b] = packets(&mut scaled(max), next);
        assert_eq!(a[1], next.hp);
        assert_eq!(
            b[0] & 0xff00_0000,
            if max == BASE_HP { RECEIPT } else { SCALED }
        );
        for owner in 0..4 {
            for peer in (0..4).filter(|&i| i != owner) {
                for order in [[a, b], [b, a]] {
                    let mut rx = scaled(max);
                    assert_eq!(rx.inherit((Some(owner), false), before, 1.), None);
                    for packet in order {
                        rx.receive(owner, packet);
                    }
                    assert_eq!(rx.diagnostic(), Some((owner, 1, next)));
                    assert_eq!(rx.inherit((Some(peer), true), before, 1.), Some(next));
                    assert_eq!(rx.inherit((Some(peer), true), before, 1.), None);
                }
            }
        }
    }
}

#[test]
fn changed_scale_or_torn_scaled_pair_never_applies() {
    // Identical HP, parts, sender and serial isolate the scaling guard.
    for max in [33_000, 60_000, 90_000] {
        let pair = packets(&mut scaled(max), VOLLEY);
        let reject = |mut rx: PartStream, data: [Words; 2]| {
            rx.inherit((Some(1), false), INITIAL, 1.);
            for msg in data {
                rx.receive(1, msg);
            }
            assert_eq!(
                rx.diagnostic(),
                None,
                "max={max} data={data:x?} pair={pair:x?}"
            );
            assert_eq!(rx.inherit((Some(2), true), INITIAL, 1.), None);
        };
        for other in [BASE_HP, max + 1, max + (1 << 23), max + (1 << 27)] {
            reject(scaled(other), pair);
            let alt = packets(&mut scaled(other), VOLLEY);
            reject(scaled(max), [pair[0], alt[1]]);
            if alt[0] != pair[0] {
                reject(scaled(max), [alt[0], pair[1]]);
            }
        }
        for bit in 0..256 {
            let mut torn = pair;
            torn[bit / 128][(bit / 32) % 4] ^= 1 << (bit % 32);
            reject(scaled(max), torn);
        }
        let mut rx = scaled(max);
        rx.inherit((Some(1), false), INITIAL, 1.);
        for message in pair {
            rx.receive(1, message);
        }
        rx.set_maximum(max + 1);
        rx.set_maximum(max);
        assert_eq!(rx.diagnostic(), None);
        assert_eq!(rx.inherit((Some(2), true), INITIAL, 1.), None);
    }
}

fn live() -> PartStream {
    let mut stream = PartStream::default();
    for p in packets(&mut PartStream::default(), INITIAL) {
        stream.receive(1, p);
    }
    assert_eq!(stream.inherit((Some(1), false), INITIAL, 1.), None);
    stream.local_hit(0, 15, 5, 2, PartEffect::NORMAL);
    stream
}

#[test]
fn only_the_hitter_can_recover_an_unacknowledged_volley_once() {
    let mut r = live();
    r.local_hit(0, 15, 0, 8, PartEffect::NORMAL);
    r.local_hit(0, 15, 5, 6, PartEffect::NORMAL);
    for (mask, dt) in [(15, 9.), (13, 3.)] {
        r.transfer((Some(1), false), mask, INITIAL, dt);
        assert!(r.take_hits().is_none());
        assert!(r.inherit((Some(1), false), INITIAL, dt).is_none());
    }
    r.transfer((Some(0), true), 13, INITIAL, 1.);
    assert!(r.inherit((Some(0), true), INITIAL, 1.).is_none());
    assert_eq!(
        r.take_hits(),
        Some((0, INITIAL, [8, 0, 0, 0, 0, 8, 0], PartEffect::NORMAL))
    );
    assert!(r.take_hits().is_none());
}

#[test]
fn never_reapply_paid_damage_or_speculate_on_a_break_or_another_owner() {
    let take = (Some(0), true);
    let mut parts = INITIAL.parts;
    parts[0] -= 1;
    for (role, live_mask, record, dt) in [
        (take, 15, INITIAL, 1.),
        (take, 13, VOLLEY, 1.),
        (take, 13, Record { parts, ..INITIAL }, 1.),
        (take, 13, INITIAL, 25.),
        (take, 13, INITIAL, f32::NAN),
        ((Some(3), true), 13, INITIAL, 1.),
        ((None, false), 13, INITIAL, 1.),
    ] {
        let mut r = live();
        r.transfer(role, live_mask, record, dt);
        assert!(r.take_hits().is_none());
    }
    let mut r = live();
    for p in packets(
        &mut PartStream {
            serial: 1,
            ..Default::default()
        },
        VOLLEY,
    ) {
        r.receive(1, p);
    }
    r.transfer(take, 13, INITIAL, 1.);
    assert!(r.take_hits().is_none());
    assert_eq!(r.inherit(take, INITIAL, 1.), Some(VOLLEY));
    let mut r = live();
    r.local_hit(0, 15, 5, 1198, PartEffect::NORMAL);
    r.transfer(take, 13, INITIAL, 1.);
    assert!(r.take_hits().is_none());
}

// 01:35:14, four clients at 45 ms. Slot 2 hit the wings for 1. Slot 1
// left after debiting 32999 but its last complete E6/E9 never arrived.
fn room() -> (PartStream, Record) {
    let base = Record {
        hp: 33000,
        ..INITIAL
    };
    let mut rx = scaled(33000);
    for msg in packets(&mut scaled(33000), base) {
        rx.receive(1, msg);
    }
    rx.inherit((Some(1), false), base, 1.);
    (rx, base)
}

#[test]
fn independent_shooter_survives_direct_controller_exit_once() {
    let (mut tx, _) = room();
    let (mut rx, base) = room();
    tx.local_hit(2, 15, 6, 1, PartEffect::NORMAL);
    let packet = tx.shot(2, 0x9f).unwrap();
    assert!(rx.observe_shot(0, 15, 2, 0x9f, packet));
    assert!(!rx.observe_shot(0, 15, 2, 0x9f, packet));
    for mask in [15, 13] {
        rx.transfer((Some(1), false), mask, base, 6.);
        rx.inherit((Some(1), false), base, 6.);
        assert!(rx.take_hits().is_none());
    }
    rx.transfer((Some(0), true), 13, base, 1.);
    assert!(rx.inherit((Some(0), true), base, 1.).is_none());
    assert_eq!(
        rx.take_hits(),
        Some((0, base, [0, 0, 0, 0, 0, 0, 1], PartEffect::NORMAL))
    );
    assert!(rx.take_hits().is_none());
}

#[test]
fn last_unpaid_rate_follows_acceptance_order_not_seat_number() {
    let special = PartEffect::new(1.25f32.to_bits(), 0).unwrap();
    for local_first in [true, false] {
        let (mut rx, mut paid) = room();
        let (mut wing, _) = room();
        let (mut head, _) = room();
        wing.local_hit(2, 15, 6, 8, special);
        head.local_hit(3, 15, 0, 10, PartEffect::NORMAL);
        let proof = wing.shot(2, 0x9f).unwrap();
        if local_first {
            rx.local_hit(0, 15, 3, 4, PartEffect::NORMAL);
        }
        assert!(rx.observe_shot(0, 15, 2, 0x9f, proof));
        if !local_first {
            rx.local_hit(0, 15, 3, 4, PartEffect::NORMAL);
        }
        assert!(rx.observe_shot(0, 15, 3, 0xdf, head.shot(3, 0xdf).unwrap()));
        assert!(!rx.observe_shot(0, 15, 2, 0x9f, proof));
        paid.hp -= 10;
        paid.parts[0] -= 10;
        rx.transfer((Some(0), true), 13, paid, 1.);
        let effect = if local_first {
            special
        } else {
            PartEffect::NORMAL
        };
        assert_eq!(
            rx.take_hits(),
            Some((0, paid, [0, 0, 0, 4, 0, 0, 8], effect))
        );
        assert!(rx.take_hits().is_none());
    }
}

#[test]
fn new_arrow_after_a_paid_volley_uses_the_fresh_receipt() {
    let (mut tx, mut paid) = room();
    let (mut rx, _) = room();
    let mut owner = PartStream {
        serial: 1,
        ..scaled(33000)
    };
    tx.local_hit(2, 15, 0, 6, PartEffect::NORMAL);
    let first = tx.shot(2, 0x9f).unwrap();
    assert!(rx.observe_shot(0, 15, 2, 0x9f, first));
    paid.hp -= 6;
    paid.parts[0] -= 6;
    for _ in 0..3 {
        let pair = packets(&mut owner, paid);
        for peer in [&mut tx, &mut rx] {
            for msg in pair {
                peer.receive(1, msg);
            }
            peer.diagnostic().unwrap();
            peer.transfer((Some(1), false), 15, paid, 2.);
            peer.inherit((Some(1), false), paid, 2.);
        }
    }
    tx.local_hit(2, 15, 5, 9, PartEffect::NORMAL);
    let last = tx.shot(2, 0x9f).unwrap();
    assert!(rx.observe_shot(0, 15, 2, 0x9f, last));
    assert!(!rx.observe_shot(0, 15, 2, 0x9f, first));
    rx.transfer((Some(0), true), 13, paid, 1.);
    assert_eq!(
        rx.take_hits(),
        Some((0, paid, [0, 0, 0, 0, 0, 9, 0], PartEffect::NORMAL))
    );
    assert!(rx.take_hits().is_none());
}

#[test]
fn paid_arrow_retains_its_own_rate_when_the_next_one_changes_it() {
    let (mut tx, mut paid) = room();
    let mut owner = PartStream {
        serial: 1,
        ..scaled(33000)
    };
    tx.local_hit(2, 15, 0, 6, PartEffect::new(1.5f32.to_bits(), 0).unwrap());
    for debit in [Some((0, 6, 9)), Some((5, 4, 4)), None, None] {
        if let Some((i, hp, wear)) = debit {
            paid.hp -= hp;
            paid.parts[i] -= wear;
        }
        for msg in packets(&mut owner, paid) {
            tx.receive(1, msg);
        }
        tx.diagnostic().unwrap();
        tx.transfer((Some(1), false), 15, paid, 2.);
        tx.inherit((Some(1), false), paid, 2.);
        if owner.serial == 2 {
            tx.local_hit(2, 15, 5, 4, PartEffect::NORMAL);
        }
    }
    tx.local_hit(2, 15, 3, 8, PartEffect::NORMAL);
    let shot = tx.shot(2, 0x9f).unwrap();
    assert_eq!(shot.hp, paid.hp);
    assert_eq!(shot.detail(), (owner.serial, [0, 0, 0, 8, 0, 0, 0]));
}

#[test]
fn scaled_recovery_must_not_cross_the_break_threshold() {
    for (durability, allowed) in [(8, false), (9, false), (10, true)] {
        let mut rx = PartStream::default();
        let mut current = INITIAL;
        current.parts[0] = durability;
        for msg in packets(&mut PartStream::default(), current) {
            rx.receive(1, msg);
        }
        rx.inherit((Some(1), false), current, 1.);
        let effect = PartEffect::new(1.5f32.to_bits(), 0).unwrap();
        rx.local_hit(0, 15, 0, 6, effect);
        rx.transfer((Some(0), true), 13, current, 1.);
        assert_eq!(rx.take_hits().is_some(), allowed);
        assert!(rx.take_hits().is_none());
    }
}

#[test]
fn reject_unauthenticated_wrong_room_torn_or_already_paid_shots() {
    let (mut tx, _) = room();
    tx.local_hit(2, 15, 6, 1, PartEffect::NORMAL);
    let packet = tx.shot(2, 0x9f).unwrap();
    let (mut rx, base) = room();
    for (peer, route) in [(0, 0x9f), (1, 0x9f), (3, 0xdf), (4, 0x9f), (2, 0xaf)] {
        assert!(!rx.observe_shot(0, 15, peer, route, packet));
    }
    for field in 0..7 {
        let mut bad = packet;
        bad.damage[field] ^= 1;
        assert!(!rx.observe_shot(0, 15, 2, 0x9f, bad));
    }
    assert!(rx.observe_shot(0, 15, 2, 0x9f, packet));
    let mut paid = base;
    paid.hp -= 1;
    paid.parts[6] -= 1;
    for msg in packets(
        &mut PartStream {
            serial: 1,
            ..scaled(33000)
        },
        paid,
    ) {
        rx.receive(1, msg);
    }
    rx.transfer((Some(0), true), 13, base, 1.);
    assert_eq!(rx.inherit((Some(0), true), base, 1.), Some(paid));
    assert!(rx.take_hits().is_none());
}

#[test]
fn cumulative_shots_replace_earlier_values_and_keep_separate_hunters() {
    let (mut tx, _) = room();
    let (mut rx, base) = room();
    tx.local_hit(2, 15, 6, 1, PartEffect::NORMAL);
    let first = tx.shot(2, 0x9f).unwrap();
    tx.local_hit(2, 15, 0, 19, PartEffect::NORMAL);
    rx.local_hit(0, 15, 3, 2, PartEffect::NORMAL);
    assert!(rx.observe_shot(0, 15, 2, 0x9f, first));
    assert!(rx.observe_shot(0, 15, 2, 0x9f, tx.shot(2, 0x9f).unwrap()));
    assert!(!rx.observe_shot(0, 15, 2, 0x9f, first));
    rx.transfer((Some(0), true), 13, base, 1.);
    assert_eq!(
        rx.take_hits(),
        Some((0, base, [19, 0, 0, 2, 0, 0, 1], PartEffect::NORMAL))
    );
}

// Captured 01:46:05. Slot 2 paid 1 on the wing. The old controller
// debited slot 3's hind leg 29ms later, but the last seal went missing.
#[test]
fn partial_settlement_keeps_only_the_unchanged_part_in_either_order() {
    for first in [false, true] {
        let (mut tx, _) = room();
        tx.local_hit(3, 15, 5, 1, PartEffect::NORMAL);
        let leg = tx.shot(3, 0xdf).unwrap();
        let (mut tx, _) = room();
        tx.local_hit(2, 15, 6, 1, PartEffect::NORMAL);
        let wing = tx.shot(2, 0x9f).unwrap();
        let (mut rx, mut state) = room();
        rx.diagnostic().unwrap();
        if first {
            assert!(rx.observe_shot(0, 15, 2, 0x9f, wing));
            assert!(rx.observe_shot(0, 15, 3, 0xdf, leg));
        }
        state.hp -= 1;
        state.parts[6] -= 1;
        for msg in packets(
            &mut PartStream {
                serial: 1,
                ..scaled(33000)
            },
            state,
        ) {
            rx.receive(1, msg);
        }
        rx.diagnostic().unwrap();
        if !first {
            assert!(rx.observe_shot(0, 15, 2, 0x9f, wing));
            assert!(rx.observe_shot(0, 15, 3, 0xdf, leg));
        }
        rx.transfer((Some(1), false), 15, state, 1.);
        rx.inherit((Some(1), false), state, 1.);
        rx.transfer((Some(0), true), 13, state, 2.);
        assert_eq!(
            rx.take_hits(),
            Some((0, state, [0, 0, 0, 0, 0, 1, 0], PartEffect::NORMAL))
        );
    }
}

// 01:57:17, both bow users hit the wing at 33000. Only the first
// one reached the incoming controller's 32999 checkpoint.
#[test]
fn same_part_residual_requires_a_matching_single_part_debit() {
    for paid in 0..=2 {
        for late in [false, true] {
            let (mut rx, mut next) = room();
            rx.diagnostic().unwrap();
            let send = |s: &mut PartStream| {
                for (peer, route) in [(2, 0x9f), (3, 0xdf)] {
                    let (mut tx, _) = room();
                    tx.local_hit(peer, 15, 6, 1, PartEffect::NORMAL);
                    let shot = tx.shot(peer, route).unwrap();
                    assert!(s.observe_shot(0, 15, peer, route, shot));
                    assert!(!s.observe_shot(0, 15, peer, route, shot));
                }
            };
            if !late {
                send(&mut rx);
            }
            next.hp -= paid;
            next.parts[6] -= paid as u16;
            for msg in packets(
                &mut PartStream {
                    serial: 1,
                    ..scaled(33000)
                },
                next,
            ) {
                rx.receive(1, msg);
            }
            rx.diagnostic().unwrap();
            if late {
                send(&mut rx);
            }
            rx.transfer((Some(1), false), 15, next, 4.);
            rx.inherit((Some(1), false), next, 4.);
            rx.transfer((Some(0), true), 13, next, 13.);
            assert_eq!(
                rx.take_hits(),
                (paid < 2).then_some((
                    0,
                    next,
                    [0, 0, 0, 0, 0, 0, 2 - paid as u16],
                    PartEffect::NORMAL
                ))
            );
            assert!(rx.take_hits().is_none());
        }
    }
    let mut partial = INITIAL;
    partial.hp -= 12;
    partial.parts[0] -= 13;
    assert_eq!(
        INITIAL.unpaid(partial, [19, 0, 0, 0, 0, 6, 0], PartEffect::NORMAL),
        Some([0, 0, 0, 0, 0, 6, 0])
    );
    partial.stagger[0] += 1;
    assert!(
        INITIAL
            .unpaid(partial, [19, 0, 0, 0, 0, 6, 0], PartEffect::NORMAL)
            .is_none()
    );
}

// Four Recomp clients, 45 ms receive queues. The last full status was
// already 82 frames old when 3 hit the head and 2 hit limb 5. Ignoring
// fresh reports just because nothing had been hit for 400 ms lost both.
#[test]
fn quiet_controller_before_two_shots_is_not_a_stale_shot() {
    for wait in [23., 82., 90., 97.] {
        let (mut rx, base) = room();
        let old = (Some(1), false);
        rx.inherit(old, base, wait);
        for (peer, part, amount) in [(3, 0, 4), (2, 5, 1)] {
            let (mut tx, _) = room();
            tx.inherit(old, base, wait);
            tx.local_hit(peer, 15, part, amount, PartEffect::NORMAL);
            let route = 31 | (peer as u32) << 6;
            let proof = tx.shot(peer, route).unwrap();
            assert!(rx.observe_shot(0, 15, peer, route, proof));
            rx.transfer(old, 15, base, 6.);
            rx.inherit(old, base, 6.);
        }
        rx.transfer((Some(0), true), 13, base, 2.);
        assert_eq!(
            rx.take_hits(),
            Some((0, base, [4, 0, 0, 0, 0, 1, 0], PartEffect::NORMAL))
        );
        assert!(rx.take_hits().is_none());
    }
}
#[test]
fn old_or_bad_checkpoint_cannot_arm_a_recovery() {
    for stale in [115., f32::NAN, f32::INFINITY, -9.] {
        let (mut tx, base) = room();
        let (mut rx, _) = room();
        tx.local_hit(2, 15, 0, 4, PartEffect::NORMAL);
        let proof = tx.shot(2, 159).unwrap();
        rx.inherit((Some(1), false), base, stale);
        assert!(!rx.observe_shot(0, 15, 2, 159, proof));
        rx.local_hit(0, 15, 0, 4, PartEffect::NORMAL);
        assert!(rx.shot(0, 31).is_none());
    }
}

#[test]
fn old_proof_while_departure_is_known_but_gu_has_not_switched_yet() {
    let (mut rx, base) = room();
    for live in 0..=15 {
        assert_eq!(rx.accepts_roster(Some(live), 15), matches!(live, 13 | 15));
    }
    assert!(!rx.accepts_roster(None, 15));
    assert!(!rx.accepts_roster(Some(13), 13));
    let old = (Some(1), false);
    for peer in [3, 2] {
        let live = if peer == 3 { 15 } else { 13 };
        let (mut tx, _) = room();
        let route = 31 | (peer as u32) << 6;
        tx.local_hit(peer, 15, 5, 1, PartEffect::NORMAL);
        assert!(rx.accepts_roster(Some(live), 15));
        assert!(rx.observe_shot(0, 15, peer, route, tx.shot(peer, route).unwrap()));
        rx.transfer(old, live, base, 6.);
        rx.inherit(old, base, 6.);
    }
    rx.transfer((Some(0), true), 13, base, 2.);
    rx.inherit((Some(0), true), base, 2.);
    assert!(!rx.accepts_roster(Some(13), 15));
    assert_eq!(
        rx.take_hits(),
        Some((0, base, [0, 0, 0, 0, 0, 2, 0], PartEffect::NORMAL))
    );
    assert!(rx.take_hits().is_none());
}

#[test]
fn shot_between_roster_change_and_owner_change_uses_observed_members() {
    let old = (Some(1), false);
    let new = (Some(0), true);
    let (mut rx, base) = room();
    let (mut tx, _) = room();
    assert!(tx.shot_roster(13).is_none());
    for live in [15, 13] {
        tx.transfer(old, live, base, 1.);
        tx.inherit(old, base, 1.);
        assert_eq!(tx.shot_roster(live), Some(15));
    }
    let mask = tx.shot_roster(13).unwrap();
    tx.local_hit(3, mask, 5, 1, PartEffect::NORMAL);
    let shot = tx.shot(3, 223).unwrap();
    assert!(rx.observe_shot(0, mask, 3, 223, shot));
    assert!(!rx.observe_shot(0, mask, 3, 223, shot));
    rx.transfer(new, 13, base, 1.);
    assert_eq!(
        rx.take_hits(),
        Some((0, base, [0, 0, 0, 0, 0, 1, 0], PartEffect::NORMAL))
    );
    assert!(rx.take_hits().is_none());
    tx.transfer(old, 13, base, 24.);
    assert!(tx.shot_roster(13).is_none());
}

#[test]
fn no_shot_roster_after_another_departure_role_or_scale_change() {
    let old = (Some(1), false);
    for (role, live) in [
        (old, 9),
        ((Some(2), false), 13),
        ((Some(0), true), 13),
        ((None, false), 13),
    ] {
        let (mut tx, base) = room();
        tx.transfer(old, 15, base, 1.);
        tx.transfer(old, 13, base, 1.);
        assert_eq!(tx.shot_roster(13), Some(15));
        tx.transfer(role, live, base, 1.);
        assert!(tx.shot_roster(13).is_none());
    }
    let (mut tx, base) = room();
    tx.transfer(old, 15, base, 1.);
    tx.set_maximum(30_000);
    assert!(tx.shot_roster(13).is_none());
}

#[test]
fn capture_preserves_the_damage_batch_without_extending_gu_packets() {
    assert_eq!(size_of::<Shot>(), 24);
    let raw = [1, 11, 22, 95, 812, 0, 8];
    assert_eq!(PartEffect::NORMAL.pack(raw), raw);
    for flags in [0, 1, 256, 257] {
        for rate in [0f32, 0.2, 0.85, 1., 1.1, 1.3, 2., 4.] {
            let effect = PartEffect::new(rate.to_bits(), flags).unwrap();
            for slot in 0..7 {
                let mut amounts = [0; 7];
                amounts[slot] = 2000;
                let packed = effect.pack(amounts);
                assert_eq!(PartEffect::unpack(packed), Some((amounts, effect)));
                if effect != PartEffect::NORMAL {
                    assert!(!valid_cost(packed, INITIAL));
                }
            }
        }
    }
    for value in [f32::NAN, f32::INFINITY, -0.01, 4.01] {
        assert!(PartEffect::new(value.to_bits(), 0).is_none());
    }
    for bit in [2, 128, 512, 32768] {
        assert!(PartEffect::new(1f32.to_bits(), bit).is_none());
    }
}

// Two 0.23.1 clients, 45 ms inbound. The owner had paid 6 HP but
// 7 head durability. It quit before its type-2 update reached the archer.
#[test]
fn six_hp_arrow_retains_the_original_part_rate_on_either_heir() {
    for flags in [0, 1, 256, 257] {
        let effect = PartEffect::new(1.1f32.to_bits(), flags).unwrap();
        let (mut tx, base) = room();
        tx.local_hit(2, 15, 0, 6, effect);
        let packet = tx.shot(2, 0x9f).unwrap();
        for i in 0..35 {
            let (mut rx, _) = room();
            let mut wrong = packet;
            wrong.damage[i / 5] ^= 1 << (11 + i % 5);
            assert!(!rx.observe_shot(0, 15, 2, 0x9f, wrong));
        }
        let (mut rx, _) = room();
        assert!(rx.observe_shot(0, 15, 2, 0x9f, packet));
        assert!(!rx.observe_shot(0, 15, 2, 0x9f, packet));
        for (slot, mut peer) in [(2, tx), (0, rx)] {
            peer.transfer((Some(slot), true), 13, base, 6.);
            let (owner, before, amounts, replay) = peer.take_hits().unwrap();
            assert_eq!((owner, before, replay), (slot, base, effect));
            assert_eq!(amounts, [6, 0, 0, 0, 0, 0, 0]);
            assert_eq!(
                (f32::from_bits(replay.rate) * f32::from(amounts[0]) + 0.5) as u16,
                7
            );
            assert!(peer.take_hits().is_none());
        }
    }
}

#[test]
fn only_an_exact_part_debit_can_leave_an_unpaid_second_arrow() {
    let effect = PartEffect::new(1.1f32.to_bits(), 0).unwrap();
    for late in [false, true] {
        for (hp, head, remaining) in [(6, 7, 12), (6, 8, 0), (18, 20, 0)] {
            let (mut tx, base) = room();
            let (mut rx, _) = room();
            rx.diagnostic().unwrap();
            tx.local_hit(2, 15, 0, 6, effect);
            tx.local_hit(2, 15, 0, 12, effect);
            let shot = tx.shot(2, 0x9f).unwrap();
            if !late {
                assert!(rx.observe_shot(0, 15, 2, 0x9f, shot));
            }
            let mut next = base;
            next.hp -= hp;
            next.parts[0] -= head;
            for packet in packets(
                &mut PartStream {
                    serial: 1,
                    ..scaled(33000)
                },
                next,
            ) {
                rx.receive(1, packet);
            }
            rx.diagnostic().unwrap();
            if late {
                assert!(rx.observe_shot(0, 15, 2, 0x9f, shot));
            }
            rx.transfer((Some(1), false), 15, next, 4.);
            rx.inherit((Some(1), false), next, 4.);
            rx.transfer((Some(0), true), 13, next, 4.);
            assert_eq!(
                rx.take_hits(),
                (remaining > 0).then_some((0, next, [remaining, 0, 0, 0, 0, 0, 0], effect))
            );
            assert!(rx.take_hits().is_none());
        }
    }
}

// Four seats, 36 ms receive delay. GU settled the second archer's head hit
// during the handoff, after the last receipt but before the first owner tick.
#[test]
fn takeover_between_two_archers_keeps_only_the_untouched_leg() {
    let mut base = INITIAL;
    base.hp -= 4;
    base.parts[3] -= 4;
    let ready = || {
        let mut rx = PartStream::default();
        for msg in packets(&mut PartStream::default(), base) {
            rx.receive(1, msg);
        }
        rx.inherit((Some(1), false), base, 40.);
        rx
    };
    let mut tx = ready();
    let head = PartEffect::new(1.1f32.to_bits(), 0).unwrap();
    tx.local_hit(2, 15, 0, 12, head);
    let proof = tx.shot(2, 0x9f).unwrap();
    for (paid, wear, recover) in [(12, 13, true), (12, 14, false), (11, 12, false)] {
        let mut rx = ready();
        rx.local_hit(0, 15, 5, 1, PartEffect::NORMAL);
        rx.transfer((Some(1), false), 13, base, 15.);
        rx.inherit((Some(1), false), base, 15.);
        assert!(rx.observe_shot(0, 15, 2, 0x9f, proof));
        assert!(!rx.observe_shot(0, 15, 2, 0x9f, proof));
        let mut next = base;
        next.hp -= paid;
        next.parts[0] -= wear;
        rx.transfer((Some(0), true), 13, next, 1.);
        assert_eq!(rx.inherit((Some(0), true), next, 1.), None);
        assert_eq!(
            rx.take_hits(),
            recover.then_some((0, next, [0, 0, 0, 0, 0, 1, 0], PartEffect::NORMAL))
        );
        assert_eq!(rx.take_hits(), None);
    }
}

#[test]
fn unsealed_debit_requires_one_complete_distinct_claim() {
    for (part, amount) in [(0, 6), (5, 1)] {
        let (mut tx, mut next) = room();
        tx.local_hit(2, 15, part, amount, PartEffect::NORMAL);
        let paid = tx.shot(2, 0x9f).unwrap();
        next.hp -= amount;
        next.parts[part as usize] -= amount as u16;
        for extra in [false, true] {
            let (mut rx, _) = room();
            rx.local_hit(0, 15, 5, 1, PartEffect::NORMAL);
            if extra {
                rx.local_hit(0, 15, 0, 1, PartEffect::NORMAL);
            }
            assert!(rx.observe_shot(0, 15, 2, 0x9f, paid));
            rx.transfer((Some(0), true), 13, next, 1.);
            assert_eq!(rx.take_hits().is_some(), part == 0 && !extra);
            assert_eq!(rx.take_hits(), None);
        }
    }
}

// A real four-lance handoff. The old owner and the successor each reflected
// twice on slot 6. One, three or four hits could arrive before the takeover.
#[test]
fn simultaneous_counters_debit_only_the_unpaid_remainder() {
    let record = |n: u16| Record {
        hp: 29964 - u32::from(n * 36),
        parts: [1500, 2000, 1200, 1164, 1200, 1200, 2000 - n * 36],
        ..INITIAL
    };
    let rate = PartEffect::NORMAL;
    for paid in [0, 1, 3, 4] {
        for late in [false, true] {
            let mut tx = PartStream::default();
            let mut rx = PartStream::default();
            for d in packets(&mut tx, record(0)) {
                rx.receive(1, d);
            }
            rx.diagnostic().unwrap();
            rx.inherit((Some(1), false), record(0), 1.);
            let first = tx.counter(0x5f, record(0), 6, 36, rate).unwrap();
            assert!(!rx.observe_shot(0, 15, 1, 0x5f, first));
            assert!(rx.observe_counter(0, 15, 1, 0x5f, first));
            rx.local_hit(0, 15, 6, 36, rate);
            let receipt = packets(&mut tx, record(1));
            let second = tx.counter(0x5f, record(1), 6, 36, rate).unwrap();
            if !late {
                assert!(rx.observe_counter(0, 15, 1, 0x5f, second));
            }
            rx.local_hit(0, 15, 6, 36, rate);
            if paid > 0 {
                for d in receipt {
                    rx.receive(1, d);
                }
                rx.diagnostic().unwrap();
            }
            if paid > 1 {
                for d in packets(&mut tx, record(paid)) {
                    rx.receive(1, d);
                }
                rx.diagnostic().unwrap();
            }
            if late {
                assert!(rx.observe_counter(0, 15, 1, 0x5f, second));
            }
            assert!(!rx.observe_counter(0, 15, 1, 0x5f, first));
            assert!(!rx.observe_counter(0, 15, 1, 0x5f, second));
            let base = record(paid);
            rx.transfer((Some(1), false), 15, base, 3.);
            rx.inherit((Some(1), false), base, 3.);
            rx.transfer((Some(1), false), 13, base, 13.);
            rx.inherit((Some(1), false), base, 13.);
            rx.transfer((Some(0), true), 13, base, 5.);
            assert!(rx.inherit((Some(0), true), base, 5.).is_none());
            let pending = ((4 - paid) * 36) as u16;
            assert_eq!(
                rx.take_hits(),
                (pending > 0).then_some((0, base, [0, 0, 0, 0, 0, 0, pending], rate)),
                "paid={paid}, late={late}"
            );
            assert_eq!(rx.take_hits(), None);
        }
    }
}

#[test]
fn counter_receipt_rejects_wrong_team_role_and_unlinked_state() {
    let (mut rx, base) = room();
    let mut tx = scaled(33000);
    let _ = packets(&mut tx, base);
    let proof = tx.counter(0x5f, base, 0, 72, PartEffect::NORMAL).unwrap();
    for (sender, route, roster) in [(2, 0x5f, 15), (1, 0x5e, 15), (1, 0x5f, 14), (1, 0x6f, 15)] {
        assert!(!rx.observe_counter(0, roster, sender, route, proof));
    }
    let invalid = Shot::new(INITIAL, 33000, 1, 0x5f, proof.damage);
    assert!(!rx.observe_counter(0, 15, 1, 0x5f, invalid));
    assert!(rx.observe_counter(0, 15, 1, 0x5f, proof));
    rx.transfer((Some(0), true), 13, base, 25.);
    assert!(rx.take_hits().is_none());
    tx.transfer((Some(1), true), 15, base, 25.);
    assert!(tx.credit.is_none());
}

// The native status and the paired durability report can cross the two
// hits in either order. Never let a paid hit mask the one after it.
#[test]
fn crossing_status_and_receipts_only_charge_each_debit_once() {
    for local_before in 0..=2 {
        for received in [1, 3, 4] {
            for settled in [1, 3, 4] {
                let rate = PartEffect::NORMAL;
                let mut tx = PartStream::default();
                let mut rx = PartStream::default();
                let record = |n: u16| {
                    let mut r = INITIAL;
                    r.hp -= u32::from(n) * 36;
                    r.parts[6] -= n * 36;
                    r
                };
                let hear = |rx: &mut PartStream, tx: &mut PartStream, n| {
                    for d in packets(tx, record(n)).into_iter().rev() {
                        rx.receive(1, d);
                    }
                    rx.diagnostic().unwrap();
                };
                let role = (Some(1), false);
                hear(&mut rx, &mut tx, 0);
                rx.inherit(role, record(0), 1.);
                tx.counter(0x5f, record(0), 6, 36, rate).unwrap();
                for _ in 0..local_before {
                    rx.local_hit(0, 15, 6, 36, rate);
                }
                hear(&mut rx, &mut tx, 1);
                rx.transfer(role, 15, record(1), 1.);
                rx.inherit(role, record(1), 1.);
                let proof = tx.counter(0x5f, record(1), 6, 36, rate).unwrap();
                for _ in local_before..2 {
                    rx.local_hit(0, 15, 6, 36, rate);
                }
                if received > 1 {
                    hear(&mut rx, &mut tx, received);
                }
                assert!(rx.observe_counter(0, 15, 1, 0x5f, proof));
                let old = record(settled);
                rx.transfer(role, 13, old, 14.);
                rx.inherit(role, old, 14.);
                rx.transfer((Some(0), true), 13, old, 4.);
                let now = rx.inherit((Some(0), true), old, 4.).unwrap_or(old);
                assert_eq!(now, record(settled.max(received)));
                let left = (4 - settled.max(received)) * 36;
                assert_eq!(
                    rx.take_hits(),
                    (left > 0).then_some((0, now, [0, 0, 0, 0, 0, 0, left], rate))
                );
                assert!(rx.take_hits().is_none());
            }
        }
    }
}

// Four lances, 36 ms receive queue. Two clients hit part 6 across a
// status boundary. Only the first owner debit survived the disconnect.
// Receipt of a cumulative report is independent of native status delivery.
#[test]
fn three_senders_keep_their_own_balances_across_the_same_receipt() {
    for owner_seen in 0..=4 {
        let mut tx = PartStream::default();
        let mut rx = PartStream::default();
        let mut other = PartStream::default();
        let mut base = INITIAL;
        base.hp = 29450;
        base.parts = [1500, 1953, 1141, 1128, 1044, 1200, 1784];
        let follow = (Some(1), false);
        let debit = |n: u16| {
            let mut r = base;
            r.hp -= u32::from(n) * 36;
            r.parts[6] -= n * 36;
            r
        };
        let status = |s: &mut PartStream, pair: [Words; 2], r: Record| {
            for d in pair {
                s.receive(1, d);
            }
            assert!(s.diagnostic().is_some());
            s.transfer(follow, 15, r, 1.);
            s.inherit(follow, r, 1.);
        };
        let start = packets(&mut tx, base);
        status(&mut rx, start, base);
        status(&mut other, start, base);
        let rate = PartEffect::NORMAL;
        let mut old = None;
        let mut ack = None;
        for n in 0..4 {
            let (part, cost) = if n == 3 { (5, 47) } else { (6, 36) };
            let p = tx.counter(0x5f, debit(n), part, cost, rate).unwrap();
            if n < owner_seen {
                old = Some(p);
            }
            if n < 2 {
                let pair = packets(&mut tx, debit(n + 1));
                if n == 0 {
                    ack = Some(pair);
                }
            }
        }
        for _ in 0..3 {
            rx.local_hit(0, 15, 6, 36, rate);
        }
        for _ in 0..2 {
            other.local_hit(3, 15, 6, 36, rate);
        }
        let first = other.shot(3, 0xdf).unwrap();
        status(&mut rx, ack.unwrap(), debit(1));
        status(&mut other, ack.unwrap(), debit(1));
        if let Some(report) = old {
            assert!(rx.observe_counter(0, 15, 1, 0x5f, report));
            assert!(!rx.observe_counter(0, 15, 1, 0x5f, report));
        }
        assert!(rx.observe_counter(0, 15, 3, 0xdf, first));
        rx.local_hit(0, 15, 5, 47, rate);
        other.local_hit(3, 15, 6, 36, rate);
        assert!(rx.observe_counter(0, 15, 3, 0xdf, other.shot(3, 0xdf).unwrap()));
        assert!(!rx.observe_counter(0, 15, 3, 0xdf, first));
        rx.transfer(follow, 13, debit(1), 13.);
        rx.inherit(follow, debit(1), 13.);
        rx.transfer((Some(0), true), 13, debit(1), 7.);
        assert!(rx.inherit((Some(0), true), debit(1), 7.).is_none());
        let wing = (6 + owner_seen.min(3) - 1) * 36;
        let leg = if owner_seen == 4 { 94 } else { 47 };
        assert_eq!(
            rx.take_hits(),
            Some((0, debit(1), [0, 0, 0, 0, 0, leg, wing], rate)),
            "received={owner_seen}",
        );
        assert!(rx.take_hits().is_none());
    }
}

// A peer's early HP can reach the controller before the first local
// reflection. Do not require the successor to have received that HP yet.
#[test]
fn reflect_after_a_teammate_and_settle_on_either_status_channel() {
    let rate = PartEffect::NORMAL;
    let run = |rc: bool, native: bool| {
        let mut tx = PartStream::default();
        let mut rx = PartStream::default();
        let initial = INITIAL;
        let mut one = initial;
        one.hp -= 47;
        one.parts[5] -= 47;
        let mut two = one;
        two.hp -= 36;
        two.parts[6] -= 36;
        let send = |rx: &mut PartStream, pair: [Words; 2]| {
            for d in pair {
                rx.receive(0, d);
            }
            rx.diagnostic().unwrap();
        };
        let follow = (Some(0), false);
        let own = (Some(0), true);
        let new = (Some(1), true);
        send(&mut rx, packets(&mut tx, initial));
        tx.transfer(own, 15, initial, 1.);
        rx.inherit(follow, initial, 1.);
        rx.local_hit(1, 15, 5, 47, rate);
        tx.transfer(own, 15, one, 1.);
        let first = packets(&mut tx, one);
        let old = tx.counter(15, one, 6, 36, rate).unwrap();
        assert_eq!(old.hp, initial.hp);
        tx.transfer(own, 15, two, 1.);
        let second = packets(&mut tx, two);
        if rc {
            send(&mut rx, first);
            send(&mut rx, second);
        }
        let present = if native { two } else { initial };
        rx.transfer(follow, 15, present, 1.);
        rx.inherit(follow, present, 1.);
        rx.local_hit(1, 15, 6, 36, rate);
        assert!(rx.observe_counter(1, 15, 0, 15, old));
        rx.transfer(new, 14, present, 12.);
        let accepted = rx.inherit(new, present, 12.).unwrap_or(present);
        let (slot, before, queue, fx) = rx.take_hits().unwrap();
        assert_eq!((slot, before, fx), (1, accepted, rate));
        assert_eq!(
            queue,
            if native || rc {
                [0, 0, 0, 0, 0, 0, 36]
            } else {
                [0, 0, 0, 0, 0, 47, 72]
            }
        );
        assert!(rx.take_hits().is_none());
    };
    for rc in [false, true] {
        for native in [false, true] {
            run(rc, native);
        }
    }
}

#[test]
fn an_incomplete_follow_up_never_supplies_hp_or_erases_a_proven_hit() {
    for half in 0..2 {
        for settled in [false, true] {
            let (mut rx, start) = room();
            assert!(rx.diagnostic().is_some());
            let mut paid = start;
            paid.hp -= 36;
            paid.parts[6] -= 36;
            let pair = packets(
                &mut PartStream {
                    serial: 1,
                    ..scaled(33000)
                },
                paid,
            );
            rx.receive(1, pair[half]);
            assert!(rx.diagnostic().is_none());
            assert!(rx.verified().is_none());
            assert_eq!(rx.last_complete(), Some((1, 1, start)));
            let (mut tx, _) = room();
            tx.local_hit(2, 15, 6, 36, PartEffect::NORMAL);
            let proof = tx.shot(2, 159).unwrap();
            assert!(rx.observe_shot(0, 15, 2, 159, proof));
            rx.local_hit(0, 15, 0, 11, PartEffect::NORMAL);
            let actual = if settled { paid } else { start };
            rx.transfer((Some(1), false), 15, actual, 1.);
            rx.inherit((Some(1), false), actual, 1.);
            rx.transfer((Some(0), true), 13, actual, 1.);
            assert!(rx.inherit((Some(0), true), actual, 1.).is_none());
            let (owner, observed, left, _) = rx.take_hits().unwrap();
            assert_eq!((owner, observed), (0, actual));
            assert_eq!(left, [11, 0, 0, 0, 0, 0, if settled { 0 } else { 36 }]);
            assert!(rx.take_hits().is_none());
        }
    }
}

#[test]
fn a_half_pair_cannot_cross_an_owner_gap_timeout_or_bad_pair() {
    for half in 0..2 {
        for kind in 0..4 {
            let (mut rx, base) = room();
            rx.diagnostic().unwrap();
            let mut pair = packets(
                &mut PartStream {
                    serial: if kind == 0 { 2 } else { 1 },
                    ..scaled(33000)
                },
                base,
            );
            rx.receive(if kind == 1 { 3 } else { 1 }, pair[half]);
            if kind == 2 {
                rx.inherit((Some(1), false), base, 120.);
            }
            if kind == 3 {
                pair[1 - half][1] ^= 0x100;
                rx.receive(1, pair[1 - half]);
            }
            assert!(rx.last_complete().is_none(), "{half} {kind}");
            rx.local_hit(0, 15, 0, 11, PartEffect::NORMAL);
            rx.transfer((Some(0), true), 13, base, 1.);
            assert!(rx.take_hits().is_none());
        }
    }
}

#[test]
fn the_last_verified_pair_survives_either_half_but_retains_its_original_age() {
    for half in 0..2 {
        for dt in [1., 44., 45.] {
            let mut tx = PartStream::default();
            let mut rx = PartStream::default();
            let pair = packets(&mut tx, VOLLEY);
            for p in pair {
                rx.receive(2, p);
            }
            assert_eq!(rx.diagnostic(), Some((2, 1, VOLLEY)));
            rx.inherit((Some(2), false), INITIAL, dt);
            let mut later = VOLLEY;
            later.hp -= 1;
            later.parts[0] -= 1;
            rx.receive(2, packets(&mut tx, later)[half]);
            assert!(rx.diagnostic().is_none());
            let expected = (dt <= 44.).then_some(VOLLEY);
            assert_eq!(rx.inherit((Some(1), true), INITIAL, 1.), expected);
            assert_eq!(rx.inherit((Some(1), true), INITIAL, 1.), None);
        }
    }
}

// Three 72-point contacts. Replaying a packet that arrived after the
// first two native debits is different from inventing a lost third hit.
#[test]
fn late_proof_keeps_only_its_unpaid_head_hits() {
    let record = |n: u16| Record {
        hp: 29928 - u32::from(n) * 72,
        parts: [1500 - n * 72, 2000, 1200, 1164, 1200, 1200, 1964],
        ..INITIAL
    };
    let following = (Some(1), false);
    let now = (Some(0), true);
    let effect = PartEffect::NORMAL;
    for (paid, sent, delay, pending) in [
        (2, 3, 12., 72),
        (3, 3, 12., 0),
        (2, 2, 12., 0),
        (2, 3, 20., 0),
    ] {
        let mut tx = PartStream::default();
        let mut rx = PartStream::default();
        for d in packets(&mut tx, record(0)) {
            rx.receive(1, d);
        }
        rx.diagnostic().unwrap();
        rx.inherit(following, record(0), 1.);
        let first = tx.counter(0x5f, record(0), 0, 72, effect).unwrap();
        assert!(rx.observe_counter(0, 15, 1, 0x5f, first));
        rx.transfer(following, 15, record(1), 6.);
        rx.inherit(following, record(1), 6.);
        let second = tx.counter(0x5f, record(1), 0, 72, effect).unwrap();
        assert!(rx.observe_counter(0, 15, 1, 0x5f, second));
        // Another seat's earlier claim must not be renewed by the owner.
        rx.local_hit(0, 15, 3, 36, effect);
        for d in packets(&mut tx, record(2)) {
            rx.receive(1, d);
        }
        rx.diagnostic().unwrap();
        rx.transfer(following, 15, record(2), 9.);
        rx.inherit(following, record(2), 9.);
        let third = tx.counter(0x5f, record(2), 0, 72, effect).unwrap();
        if sent == 3 {
            assert!(rx.observe_counter(0, 15, 1, 0x5f, third));
        }
        let base = record(paid);
        rx.transfer(following, 13, base, 6.);
        rx.inherit(following, base, 6.);
        if sent == 3 {
            assert!(!rx.observe_counter(0, 15, 1, 0x5f, third));
        }
        rx.transfer(now, 13, base, delay);
        let wanted = (pending > 0).then_some((0, base, [pending, 0, 0, 0, 0, 0, 0], effect));
        assert_eq!(
            rx.take_hits(),
            wanted,
            "paid={paid}, sent={sent}, delay={delay}"
        );
        assert!(rx.take_hits().is_none());
    }
}

fn follower_tick(s: &mut PartStream, live: u8, native: Record, dt: f32) -> Option<(u8, u32, Shot)> {
    let role = (Some(1), false);
    s.transfer(role, live, native, dt);
    s.inherit(role, native, dt);
    s.echo(live)
}

#[test]
fn last_arrow_survives_loss_without_duplicate_or_extra_debit() {
    for part in 0..7 {
        for first_arrives in [false, true] {
            for removed in [false, true] {
                let (mut sender, base) = room();
                let (mut heir, _) = room();
                assert!(sender.local_hit(2, 15, part, 17, PartEffect::NORMAL));
                let shot = sender.queue_shot(2, 0x9f).unwrap();
                if first_arrives {
                    assert!(heir.observe_shot(0, 15, 2, 0x9f, shot));
                }
                assert_eq!(follower_tick(&mut sender, 15, base, 3.), None);
                let mask = if removed { 13 } else { 15 };
                assert_eq!(
                    follower_tick(&mut sender, mask, base, 1.),
                    Some((2, 0x9f, shot))
                );
                assert_eq!(heir.observe_shot(0, 15, 2, 0x9f, shot), !first_arrives);
                assert!(follower_tick(&mut sender, mask, base, 4.).is_none());
                assert!(!heir.observe_shot(0, 15, 2, 0x9f, shot));
                heir.transfer((Some(0), true), 13, base, 1.);
                let mut expected = [0; 7];
                expected[part as usize] = 17;
                assert_eq!(
                    heir.take_hits(),
                    Some((0, base, expected, PartEffect::NORMAL))
                );
                assert!(heir.take_hits().is_none());
            }
        }
    }
}

#[test]
fn echo_is_bounded_by_the_original_shot_scale_and_team() {
    for i in 0..10 {
        let (mut sender, base) = room();
        assert!(sender.local_hit(2, 15, 0, 17, PartEffect::NORMAL));
        assert!(sender.queue_shot(2, 0x9e).is_none());
        let shot = sender.queue_shot(2, 0x9f).unwrap();
        let mut next = base;
        let mut mask = 15;
        let mut dt = 4.;
        match i {
            0 => {
                next.hp -= 17;
                next.parts[0] -= 17;
            }
            1 => next.stagger[0] += 1,
            2 => next.cut -= 1,
            3 => sender.set_maximum(30100),
            4 => mask = 7,
            5 => dt = 13.,
            6 => dt = f32::NAN,
            7 => {
                let mut tx = scaled(base.hp);
                for _ in 0..5 {
                    for msg in packets(&mut tx, base) {
                        sender.receive(1, msg);
                    }
                }
            }
            8 => {
                assert!(sender.local_hit(2, 15, 1, 12, PartEffect::NORMAL));
                let replacement = sender.queue_shot(2, 0x9f).unwrap();
                assert_ne!(replacement, shot);
                assert_eq!(
                    follower_tick(&mut sender, 15, base, 4.),
                    Some((2, 0x9f, replacement))
                );
            }
            _ => sender.transfer((Some(2), true), 13, base, 1.),
        }
        assert!(follower_tick(&mut sender, mask, next, dt).is_none(), "{i}");
        assert!(follower_tick(&mut sender, 15, base, 4.).is_none(), "{i}");
    }
}

// Four hunters, receipt 55. The old owner paid 117 on the head and 63
// on part 2, then disconnected with the next two reports in flight.
// Native role transfer trailed the roster change by fourteen frames.
#[test]
fn simultaneous_departure_keeps_paid_evidence_but_only_replays_fresh_hits() {
    let base = Record {
        hp: 29471,
        parts: [1296, 2000, 1200, 1200, 1091, 1107, 1877],
        ..INITIAL
    };
    let initial = Record {
        hp: 29354,
        parts: [1179, 2000, 1200, 1200, 1091, 1107, 1877],
        ..INITIAL
    };
    let paid = Record {
        hp: 29291,
        parts: [1179, 2000, 1137, 1200, 1091, 1107, 1877],
        ..INITIAL
    };
    let effect = PartEffect::NORMAL;
    let sent = |peer: u8, part: usize, n: u16| {
        let mut amounts = [0; 7];
        amounts[part] = n;
        Shot::new(base, 30000, 55, 0x1f | (u32::from(peer) << 6), amounts)
    };
    for (wait, gap, mask, head_paid, tail_paid, expected) in [
        (7, 14, 13, 0, 0, (124, 61)),
        (9, 14, 13, 0, 0, (124, 61)),
        (10, 14, 13, 124, 0, (0, 61)),
        (9, 14, 13, 0, 61, (124, 0)),
        (9, 14, 13, 124, 61, (0, 0)),
        (25, 14, 13, 0, 0, (0, 0)), // no reuse of an expired hit
        (9, 26, 13, 0, 0, (0, 0)),  // role change took too long
        (9, 14, 9, 0, 0, (0, 0)),   // another member has left
    ] {
        let mut tx = PartStream {
            serial: 54,
            ..PartStream::default()
        };
        let mut rx = PartStream::default();
        for msg in packets(&mut tx, base) {
            rx.receive(1, msg);
        }
        assert_eq!(rx.diagnostic(), Some((1, 55, base)));
        follower_tick(&mut rx, 15, base, 1.);
        assert!(rx.local_hit(0, 15, 2, 63, effect));
        follower_tick(&mut rx, 15, base, 4.);
        assert!(rx.observe_counter(0, 15, 1, 0x5f, sent(1, 0, 117)));
        follower_tick(&mut rx, 15, initial, 4.);
        follower_tick(&mut rx, 15, paid, 4.);
        follower_tick(&mut rx, 15, paid, 3.);
        assert!(rx.observe_counter(0, 15, 3, 0xdf, sent(3, 0, 124)));
        follower_tick(&mut rx, 15, paid, 2.);
        assert!(rx.observe_counter(0, 15, 2, 0x9f, sent(2, 6, 61)));
        let mut last = paid;
        last.hp -= u32::from(head_paid + tail_paid);
        last.parts[0] -= head_paid;
        last.parts[6] -= tail_paid;
        for _ in 0..wait {
            follower_tick(&mut rx, 15, last, 1.);
        }
        for _ in 0..gap {
            follower_tick(&mut rx, mask, last, 1.);
        }
        rx.transfer((Some(0), true), 13, last, 1.);
        let (head, tail) = expected;
        assert_eq!(
            rx.take_hits(),
            (head + tail > 0).then_some((0, last, [head, 0, 0, 0, 0, 0, tail], effect)),
            "wait={wait}, gap={gap}, mask={mask}, head_paid={head_paid}, tail_paid={tail_paid}"
        );
        assert!(rx.take_hits().is_none());
    }
}

#[test]
fn late_debit_does_not_resurrect_an_expired_equal_hit() {
    let (mut rx, base) = room();
    let mut paid = base;
    paid.hp -= 41;
    paid.parts[0] -= 41;
    let mut tx = room().0;
    let effect = PartEffect::NORMAL;
    assert!(rx.local_hit(0, 15, 0, 41, effect));
    follower_tick(&mut rx, 15, base, 18.);
    assert!(tx.local_hit(2, 15, 0, 41, effect));
    assert!(rx.observe_shot(0, 15, 2, 0x9f, tx.shot(2, 0x9f).unwrap()));
    follower_tick(&mut rx, 15, base, 7.);
    assert!(rx.shot(0, 0x1f).is_none());
    follower_tick(&mut rx, 15, paid, 1.);
    rx.transfer((Some(0), true), 13, paid, 1.);
    assert!(rx.take_hits().is_none());
}

// Report 8 arrived after GU switched owners. The old owner's last
// replicated record included 55 + 196. The first queue paid 116 + 549.
// Distinct native reports 9 and 10 hit exactly the same part for 95 each.
#[test]
fn crossed_controller_reports_only_recover_the_verified_difference() {
    let base = Record {
        hp: 29398,
        parts: [1500, 1848, 1125, 1200, 1147, 1096, 1782],
        ..INITIAL
    };
    let paid = Record {
        hp: 29147,
        parts: [1500, 1848, 1125, 1200, 1092, 1096, 1586],
        ..INITIAL
    };
    let report = |slot: u8, head: u16, part: usize, amount: u16| {
        let mut amounts = [0; 7];
        amounts[0] = head;
        amounts[part] = amount;
        let route = 0x1f | u32::from(slot) << 6;
        Shot::new(base, 30000, 61, route, amounts)
    };
    let owner = (Some(0), true);
    for native_count in 0..=3u16 {
        let mut tx = PartStream {
            serial: 60,
            ..PartStream::default()
        };
        let mut rx = PartStream::default();
        for p in packets(&mut tx, base) {
            rx.receive(1, p);
        }
        rx.diagnostic().unwrap();
        follower_tick(&mut rx, 15, base, 1.);
        assert!(rx.local_hit(0, 15, 4, 171, PartEffect::NORMAL));
        assert!(rx.observe_counter(0, 15, 1, 0x5f, report(1, 0, 6, 196)));
        assert!(rx.observe_counter(0, 15, 3, 0xdf, report(3, 0, 5, 276)));
        follower_tick(&mut rx, 15, paid, 4.);
        assert!(rx.observe_counter(0, 15, 2, 0x9f, report(2, 0, 5, 273)));
        follower_tick(&mut rx, 13, paid, 9.);
        rx.transfer(owner, 13, paid, 1.);
        rx.inherit(owner, paid, 1.);
        assert_eq!(
            rx.take_hits(),
            Some((0, paid, [0, 0, 0, 0, 116, 549, 0], PartEffect::NORMAL))
        );
        assert_eq!(rx.late_owner(0, 13, 15), Some(1));
        let mut next = Record {
            hp: 28341,
            parts: [1359, 1848, 1125, 1200, 976, 547, 1586],
            ..INITIAL
        };
        let offer = |rx: &mut PartStream, peer: u8, head, part| {
            rx.observe_late(
                peer,
                0x1f | u32::from(peer) << 6,
                report(peer, head, 5, part),
            )
        };
        assert!(offer(&mut rx, 3, 0, 371));
        assert!(!offer(&mut rx, 3, 0, 371));
        assert!(offer(&mut rx, 2, 141, 273));
        rx.transfer(owner, 13, next, 1.);
        assert!(rx.take_hits().is_none());
        for i in 1..=3 {
            if native_count >= i {
                next.parts[5] -= 95;
                next.hp -= 95;
            }
            if i < 3 {
                assert!(offer(&mut rx, 3, 0, 371 + 95 * i));
            }
            rx.transfer(owner, 13, next, 1.);
            assert!(rx.take_hits().is_none());
        }
        rx.transfer(owner, 13, next, 1.);
        let n = 95 * (3 - native_count);
        assert_eq!(
            rx.take_hits(),
            (n > 0).then_some((0, next, [0, 0, 0, 0, 0, n, 0], PartEffect::NORMAL))
        );
        assert!(!offer(&mut rx, 3, 0, 371));
        assert!(rx.take_hits().is_none());
    }
}

#[test]
fn late_volley_rejects_stale_or_unrelated_new_owner_credits() {
    for scenario in 0..12 {
        let (mut rx, base) = room();
        let shot = |v: u16| Shot::new(base, 33000, 1, 0x9f, [v, 0, 0, 0, 0, 0, 0]);
        let mut next = base;
        next.hp -= 8;
        next.parts[0] -= 8;
        let owner = (Some(0), true);
        assert!(rx.observe_shot(0, 15, 2, 0x9f, shot(8)));
        follower_tick(&mut rx, 15, next, 1.);
        rx.transfer(owner, 13, next, 1.);
        assert_eq!(rx.late_owner(0, 13, 15), Some(1));
        assert_eq!(rx.late_owner(2, 13, 15), None);
        assert_eq!(rx.late_owner(0, 9, 15), None);
        assert_eq!(rx.late_owner(0, 13, 13), None);
        assert!(!rx.observe_late(2, 0x9f, shot(8)));
        assert!(!rx.observe_late(3, 0xdf, shot(32)));
        assert!(!rx.observe_late(2, 0x9b, shot(32)));
        assert!(rx.observe_late(2, 0x9f, shot(32)));
        assert!(!rx.observe_late(2, 0x9f, shot(12)));
        match scenario {
            0 => next.cut -= 1,
            1 => next.stagger[0] += 1,
            2 => next.parts[1] -= 1,
            3 => next.hp -= 1,
            4 => rx.set_maximum(33001),
            5 => rx.transfer(owner, 15, next, 1.),
            6 => rx.transfer((Some(2), false), 13, next, 1.),
            7 => rx.transfer(owner, 9, next, 1.),
            8 => rx.transfer(owner, 13, next, 23.),
            9 => rx.transfer(owner, 13, next, f32::NAN),
            10 => {
                next.hp -= 24;
                next.parts[0] -= 24;
            }
            _ => {
                next.hp -= 42;
                next.parts[0] -= 42;
            }
        }
        for _ in 0..28 {
            rx.transfer(owner, 13, next, 1.);
            assert!(rx.take_hits().is_none(), "{scenario}");
        }
        assert!(rx.late_owner(0, 13, 15).is_none());
    }
}

#[test]
fn a_new_spawn_drops_unpaid_shots_and_old_checkpoint_even_when_body_matches() {
    for next in [(7, 3), (8, 3), (7, 4)] {
        let mut r = PartStream::default();
        assert!(!r.bind_spawn(7, 3));
        assert_eq!(r.scope(), Some((7, 3, 30000)));
        for msg in packets(&mut PartStream::default(), INITIAL) {
            r.receive(1, msg);
        }
        assert_eq!(r.inherit((Some(1), false), INITIAL, 1.), None);
        r.local_hit(0, 15, 5, 2, PartEffect::NORMAL);
        r.transfer((Some(0), true), 13, INITIAL, 1.);
        let replaced = next != (7, 3);
        assert_eq!(r.bind_spawn(next.0, next.1), replaced);
        assert_eq!(r.scope(), Some((next.0, next.1, 30000)));
        if replaced {
            assert!(r.diagnostic().is_none());
            assert!(r.bind_spawn(7, 3));
        } else {
            assert_eq!(
                r.take_hits(),
                Some((0, INITIAL, [0, 0, 0, 0, 0, 2, 0], PartEffect::NORMAL))
            );
        }
        assert!(r.take_hits().is_none());
    }
}

#[test]
fn a_pair_cannot_span_a_revision_change() {
    let mut r = PartStream::default();
    let mut tx = PartStream::default();
    r.bind_spawn(7, 3);
    let [header, seal] = packets(&mut tx, VOLLEY);
    r.receive(1, header);
    assert!(r.bind_spawn(7, 4));
    r.receive(1, seal);
    assert!(r.diagnostic().is_none());
    r.set_maximum(33000);
    assert_eq!(r.scope(), Some((7, 4, 33000)));
}
