//! Reproduce the ordered application of a 4-seat lance and bow run without GU.
//! Then simulate a controller exit at each arrow. Use production wire code,
//! not a second implementation of the receipt or settlement protocol.
#![allow(dead_code, unused_imports)]
#[path = "../plugins/em114-duremudira/src/units/tracked.rs"]
mod tracked;
#[path = "../plugins/em114-duremudira/src/wire.rs"]
mod wire;

use wire::{PartEffect, PartStream, Record};

// (seat, part, HP) in control-side application order, no player identifiers.
// Local seat 0 attacked seven times. The 21 arrows came from the other seats.
const CONTACTS: &[(u8, u8, u16)] = &[
    (0, 0, 60),
    (0, 0, 91),
    (0, 0, 102),
    (2, 0, 16),
    (2, 0, 8),
    (2, 0, 17),
    (2, 0, 5),
    (2, 0, 2),
    (3, 5, 1),
    (0, 0, 117),
    (0, 0, 122),
    (0, 0, 122),
    (2, 0, 7),
    (2, 0, 6),
    (2, 0, 6),
    (3, 0, 16),
    (3, 0, 3),
    (3, 0, 2),
    (3, 0, 3),
    (1, 4, 2),
    (3, 5, 1),
    (1, 4, 3),
    (1, 4, 1),
    (2, 5, 1),
    (2, 5, 1),
    (1, 5, 3),
    (1, 5, 2),
    (0, 3, 76),
];

fn peer(initial: Record, capacity: u32, owner: u8, reverse: bool) -> PartStream {
    let mut tx = PartStream::default();
    let mut rx = PartStream::default();
    tx.set_maximum(capacity);
    rx.set_maximum(capacity);
    let head = tx
        .encode(initial.hp, initial.stagger, initial.parts)
        .unwrap();
    let mut pair = [head, initial.seal(head, capacity).unwrap()];
    if reverse {
        pair.reverse();
    }
    for message in pair {
        rx.receive(owner, message);
    }
    assert_eq!(rx.inherit((Some(owner), false), initial, 1.), None);
    rx
}

fn interrupt(
    base: Record,
    paid: Record,
    cap: u32,
    owner: u8,
    shooter: u8,
    reverse: bool,
    already: bool,
) {
    let effect = PartEffect::new(1f32.to_bits(), 0).unwrap();
    let mut debit = [0u16; 7];
    for (i, v) in debit.iter_mut().enumerate() {
        *v = base.parts[i] - paid.parts[i];
    }
    let part = debit.iter().position(|&n| n > 0).unwrap() as u8;
    let mut tx = peer(base, cap, owner, reverse);
    assert!(tx.local_hit(shooter, 15, part, base.hp - paid.hp, effect));
    let route = 0x9f;
    let shot = tx.shot(shooter, route).unwrap();
    for heir in (0..4).filter(|&i| i != owner) {
        let mut rx = peer(base, cap, owner, !reverse);
        if shooter == heir {
            assert!(rx.local_hit(shooter, 15, part, base.hp - paid.hp, effect));
        } else {
            assert!(rx.observe_shot(heir, 15, shooter, route, shot));
            assert!(!rx.observe_shot(heir, 15, shooter, route, shot));
        }
        let native = if already { paid } else { base };
        rx.transfer((Some(owner), false), 15, native, 4.);
        rx.inherit((Some(owner), false), native, 4.);
        assert!(rx.take_hits().is_none());
        rx.transfer((Some(heir), true), 15 ^ (1 << owner), native, 1.);
        assert_eq!(rx.inherit((Some(heir), true), native, 1.), None);
        assert_eq!(
            rx.take_hits(),
            (!already).then_some((heir, base, debit, effect))
        );
        assert!(rx.take_hits().is_none());
    }
}
#[test]
fn recorded_volley() {
    let mut cases = 0;
    for capacity in [30000, 45000] {
        let mut state = Record {
            hp: capacity,
            parts: [1500, 2000, 1200, 1200, 1200, 1200, 2000],
            stagger: [0; 7],
            cut: 2400,
        };
        let mut counts = [0u8; 4];
        for &(seat, part, hp) in CONTACTS {
            let before = state;
            counts[seat as usize] += 1;
            state.hp -= u32::from(hp);
            state.parts[part as usize] -= hp;
            if seat == 0 {
                continue;
            }
            for owner in 0..4 {
                let shooter = (owner + seat) % 4;
                for reverse in [false, true] {
                    for already in [false, true] {
                        interrupt(before, state, capacity, owner, shooter, reverse, already);
                        cases += 3;
                    }
                }
            }
        }
        assert_eq!(counts, [7, 5, 10, 6]);
        assert_eq!(capacity - state.hp, 796);
        assert_eq!(state.parts, [795, 2000, 1200, 1124, 1194, 1191, 2000]);
    }
    assert_eq!(cases, 2016);
    println!("PASS: 28 contacts, 21 remote, hp 29204/44204, 7 parts, {cases} simulated handoffs");
}

// Real controller 1 left after report 13. Seat 0 inherited this exact
// checkpoint. Exercise both witness orders and every paid prefix as well.
#[test]
fn controller_exit_with_two_double_hits() {
    let base = Record {
        hp: 28918,
        parts: [956, 2000, 771, 1091, 1200, 1200, 2000],
        stagger: [0; 7],
        cut: 2400,
    };
    let effect = PartEffect::new(1f32.to_bits(), 0).unwrap();
    let mut cases = 0;
    for order in [[2u8, 3], [3u8, 2]] {
        for arm in [0, 53, 109u16] {
            for leg in [0, 71, 145u16] {
                let mut heir = peer(base, 30000, 1, false);
                for sender in order {
                    let mut shooter = peer(base, 30000, 1, true);
                    let (part, pair) = if sender == 2 {
                        (3, [53, 56])
                    } else {
                        (5, [71, 74])
                    };
                    for n in pair {
                        assert!(shooter.local_hit(sender, 15, part, n, effect));
                        let report = shooter.shot(sender, 0x9f).unwrap();
                        assert!(heir.observe_shot(0, 15, sender, 0x9f, report));
                        assert!(!heir.observe_shot(0, 15, sender, 0x9f, report));
                    }
                }
                let mut native = base;
                native.hp -= u32::from(arm + leg);
                native.parts[3] -= arm;
                native.parts[5] -= leg;
                heir.transfer((Some(1), false), 15, native, 4.);
                heir.inherit((Some(1), false), native, 4.);
                heir.transfer((Some(0), true), 13, native, 1.);
                assert_eq!(heir.inherit((Some(0), true), native, 1.), None);
                let unpaid = [0, 0, 0, 109 - arm, 0, 145 - leg, 0];
                let due = (arm + leg < 254).then_some((0, native, unpaid, effect));
                assert_eq!(heir.take_hits(), due, "paid {arm}/{leg}");
                assert!(heir.take_hits().is_none());
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 18);
    println!("PASS: 4 in-flight hits, 254 HP, {cases} witness-order and partial-payment cases");
}
