use super::*;

fn player(slot: u8) -> Group {
    Group {
        owner: 1,
        slot,
        spawn: 0x0012_0300,
        live: 15,
        maximum: 30_000,
    }
}
fn end(slot: u8) -> Group {
    Group {
        owner: 0,
        live: 13,
        ..player(slot)
    }
}
fn packet(g: Group, serial: u16, body: Record, amounts: Parts) -> Shot {
    Shot::new(body, g.maximum, serial, g.route(g.slot), amounts)
}
const HEAD: Parts = [1, 0, 0, 0, 0, 0, 0];
const PAST: [Parts; 4] = [
    [0; 7],
    [1068, 0, 0, 0, 0, 0, 0],
    [193, 0, 0, 0, 0, 0, 0],
    [209, 0, 0, 0, 0, 0, 0],
];
const FINAL: [Parts; 4] = [
    [0; 7],
    [1516, 0, 0, 0, 0, 0, 157],
    [1636, 0, 0, 0, 0, 0, 184],
    [209, 0, 0, 0, 0, 1226, 0],
];
// The head had just 30 left. GU debited a whole 112, reset to 1500,
// and charged an 87-point foreleg hit in the first frame of ownership.
fn crossing() -> (Balance, Record) {
    let mut b = Balance::default();
    let g = player(0);
    let origin = g.key();
    assert!(b.tick(g, origin, 1.).is_some());
    for slot in 1..=3 {
        assert!(b.receive(
            slot,
            15,
            false,
            packet(player(slot), 1, origin, PAST[slot as usize])
        ));
    }
    let mut previous = origin;
    previous.parts[0] = 30;
    previous.hp = 28530;
    b.tick(g, previous, 1.);
    assert_eq!(b.last.unwrap().body, previous);
    assert!(b.receive(1, 15, false, packet(player(1), 2, origin, FINAL[1])));
    let mut body = Record {
        hp: 27829,
        stagger: [1, 0, 0, 0, 0, 0, 0],
        parts: [1500, 2000, 1200, 1200, 1200, 952, 1659],
        cut: 2400,
    };
    for _ in 0..9 {
        b.tick(Group { live: 13, ..g }, body, 1.);
    }
    body.parts[5] -= 87;
    body.hp -= 87;
    b.tick(end(0), body, 1.);
    body.hp = 26680;
    body.parts[0] = 807;
    body.parts[5] = 496;
    b.tick(end(0), body, 1.);
    (b, body)
}
fn agree(b: &mut Balance, body: Record) {
    for i in 2..=3 {
        let s = packet(end(i), 3, body, FINAL[i as usize]);
        assert!(
            b.receive(i, 13, true, s),
            "{i} {:?} {:?} {:?} {:?} {}",
            b.group,
            b.close.as_ref().map(|c| c.body),
            b.serial,
            b.seats,
            b.disabled
        );
        assert!(!b.receive(i, 13, true, s));
    }
}
fn advance(b: &mut Balance, body: Record, n: usize) {
    for _ in 0..n {
        b.tick(end(0), body, 1.);
    }
}
#[test]
fn four_guard_lances_cross_one_reset_then_charge_only_missing_damage() {
    let (mut b, body) = crossing();
    agree(&mut b, body);
    advance(&mut b, body, 31);
    assert!(b.take().is_none());
    advance(&mut b, body, 1);
    assert_eq!(
        b.take(),
        Some((0, body, [1086, 0, 0, 0, 0, 522, 0], PartEffect::NORMAL))
    );
    advance(&mut b, body, 120);
    assert!(b.take().is_none());
}
#[test]
fn native_debit_after_the_switch_reopens_all_confirmations() {
    let (mut b, mut body) = crossing();
    agree(&mut b, body);
    advance(&mut b, body, 31);
    body.hp -= 212;
    body.parts[0] -= 125;
    body.parts[5] -= 87;
    advance(&mut b, body, 40);
    assert!(b.take().is_none());
    for i in 2..=3 {
        assert!(b.receive(i, 13, true, packet(end(i), 4, body, FINAL[i as usize])));
    }
    advance(&mut b, body, 1);
    assert_eq!(b.take().unwrap().2, [961, 0, 0, 0, 0, 435, 0]);
}
#[test]
fn missing_confirmation_foreign_route_rejoin_and_second_dropout_never_charge() {
    for case in 0..6 {
        let (mut b, body) = crossing();
        let s = packet(end(2), 3, body, FINAL[2]);
        assert!(!b.receive(3, 13, true, s));
        assert!(!b.receive(2, 15, true, s));
        assert!(!b.receive(2, 13, false, s));
        assert!(!b.receive(2, 13, true, packet(player(2), 3, body, FINAL[2])));
        if case != 0 {
            agree(&mut b, body);
        }
        match case {
            0 => assert!(b.receive(2, 13, true, s)),
            1 => {
                b.tick(Group { live: 5, ..end(0) }, body, 1.);
            }
            2 => {
                b.tick(player(0), body, 1.);
            }
            3 => b.note(0, 0, 53, None),
            4 => {
                b.tick(end(0), body, f32::NAN);
            }
            _ => b.note(0, 8, 59, Some(PartEffect::NORMAL)),
        }
        advance(&mut b, body, 210);
        assert!(b.take().is_none());
    }
}
#[test]
fn every_same_part_prefix_is_deducted_once_no_credit_at_zero_or_unknown_scale() {
    let origin = player(0).key();
    let anchor = Anchor {
        body: origin,
        totals: [0; 7],
    };
    for i in 0..7 {
        for paid in 0..=360 {
            let mut body = origin;
            body.hp -= paid;
            body.parts[i] -= paid as u16;
            let mut totals = [0; 7];
            totals[i] = 360;
            let answer = anchor.residual(Anchor { body, totals });
            if paid == 360 {
                assert_eq!(answer, None);
            } else {
                totals[i] -= paid as u16;
                assert_eq!(answer, Some(totals));
            }
            body.parts[i] -= 1;
            assert!(anchor.residual(Anchor { body, totals }).is_none());
        }
    }
    let mut body = origin;
    body.stagger = [1, 1, 0, 0, 0, 0, 0];
    assert!(anchor.residual(Anchor { body, totals: HEAD }).is_none());
    body = origin;
    body.cut = 3;
    assert!(anchor.residual(Anchor { body, totals: HEAD }).is_none());
}

#[test]
fn scaled_spawn_cannot_disable_or_anchor_a_hunt() {
    let g = player(2);
    let full = Record {
        hp: 30000,
        parts: [1500, 2000, 1200, 1200, 1200, 1200, 2000],
        stagger: [0; 7],
        cut: 2400,
    };
    assert_eq!(g.key(), full);
    let transient = Record {
        parts: [3450, 504, 2760, 2760, 2760, 2760, 504],
        ..full
    };
    let mut b = Balance::default();
    assert!(b.tick(g, transient, 1.).is_none());
    assert!(b.group.is_none() && !b.disabled);
    assert!(b.tick(g, full, 1.).is_some());
    for _ in 0..11 {
        assert!(b.tick(g, transient, 1.).is_none());
    }
    b.tick(g, full, 1.);
    assert_eq!(b.last.unwrap().body, full);
    assert!(!b.disabled);
    b.note(2, 0, 60, Some(PartEffect::NORMAL));
    b.tick(g, transient, 1.);
    assert!(b.disabled);
}

// Two bows, 72 ms per hop. The old owner had booked 60 + 6. The
// other bow hit for 3 + 1 + 1 before the new controller was known.
// More native hits followed until frame 172, then both survivors
// could finally send the same (HP, seven parts) checkpoint.
fn bows_at_transfer() -> (Balance, Record) {
    let mut b = Balance::default();
    let g = player(0);
    let origin = g.key();
    b.tick(g, origin, 1.);
    let mut body = origin;
    for (i, totals) in [[60, 0, 0, 0, 0, 0, 0], [0, 0, 0, 0, 0, 6, 0], [0; 7]]
        .into_iter()
        .enumerate()
    {
        let slot = i as u8 + 1;
        assert!(b.receive(slot, 15, false, packet(player(slot), 1, origin, totals)));
        for (p, n) in totals.into_iter().enumerate() {
            body.parts[p] -= n;
            body.hp -= u32::from(n);
        }
    }
    b.tick(g, body, 1.);
    assert_eq!(b.last.unwrap().body, body);
    for _ in 0..11 {
        b.tick(Group { live: 13, ..g }, body, 1.);
    }
    let mut elapsed = 0;
    for (tick, part, amount) in [
        (40, 4, 3),
        (45, 4, 1),
        (60, 6, 2),
        (68, 4, 1),
        (87, 0, 7),
        (97, 5, 1),
        (112, 0, 4),
        (150, 5, 1),
        (153, 5, 1),
        (172, 6, 1),
    ] {
        advance(&mut b, body, tick - elapsed - 1);
        body.parts[part] -= amount;
        body.hp -= u32::from(amount);
        advance(&mut b, body, 1);
        elapsed = tick;
    }
    assert_eq!(
        (body.hp, body.parts),
        (29912, [1429, 2000, 1200, 1200, 1195, 1191, 1997])
    );
    (b, body)
}

#[test]
fn two_bows_finish_the_seal_after_the_final_native_arrow() {
    let (mut b, body) = bows_at_transfer();
    advance(&mut b, body, 16);
    let second = packet(end(2), 18, body, [7, 0, 0, 0, 4, 9, 0]);
    let third = packet(end(3), 17, body, [4, 0, 0, 0, 1, 2, 6]);
    assert!(b.receive(2, 13, true, second));
    assert!(!b.receive(2, 13, true, second));
    assert!(b.receive(3, 13, true, third));
    // Unmarked DHF4 reports have already waited on the shooter.
    // Sixteen native quiet frames elapsed before their delivery.
    advance(&mut b, body, 15);
    assert!(b.take().is_none());
    advance(&mut b, body, 1);
    assert_eq!(
        b.take(),
        Some((0, body, [0, 0, 0, 0, 0, 2, 3], PartEffect::NORMAL))
    );
    advance(&mut b, body, 200);
    assert!(b.take().is_none());
}

#[test]
fn draining_cannot_charge_an_unconfirmed_or_already_applied_arrow() {
    for (n, damage) in [(1, 0), (2, 2), (2, 5)] {
        let (mut b, mut body) = bows_at_transfer();
        if damage > 0 {
            body.hp -= damage;
            body.parts[5] -= 2;
            body.parts[6] -= (damage - 2) as u16;
        }
        advance(&mut b, body, 18);
        assert!(b.receive(2, 13, true, packet(end(2), 18, body, [7, 0, 0, 0, 4, 9, 0])));
        if n == 2 {
            assert!(b.receive(3, 13, true, packet(end(3), 17, body, [4, 0, 0, 0, 1, 2, 6])));
        }
        advance(&mut b, body, 34);
        assert_eq!(
            b.take().map(|v| v.2),
            (damage == 2).then_some([0, 0, 0, 0, 0, 0, 3])
        );
        advance(&mut b, body, 100);
        assert!(b.take().is_none() && b.disabled);
    }
}

#[test]
fn no_extension_without_a_debit_and_no_unbounded_renewal() {
    let (mut b, mut body) = crossing();
    advance(&mut b, body, TIMEOUT as usize);
    assert!(b.disabled && b.take().is_none());

    (b, body) = bows_at_transfer();
    for _ in 172..(TIMEOUT + DRAIN) as usize {
        body.hp -= 1;
        body.parts[4] -= 1;
        advance(&mut b, body, 1);
        assert!(!b.disabled);
    }
    advance(&mut b, body, 1);
    assert!(b.disabled && b.take().is_none());
}

// [em] clock steps from the first roster=13 sample through the first
// controller=0 sample. Each client observed the same departure at a
// different frame boundary. Values are scene frames, not wall time.
const Q1: [&[f32]; 3] = [
    &[1.006, 1.226, 1.025, 2.119, 1.742, 1.18, 1.0, 1.165],
    &[
        2.158, 1.112, 1.094, 1.194, 1.0, 1.099, 1.09, 1.123, 1.249, 1.056, 1.106, 1.307, 1.071,
        1.425, 1.053, 1.0,
    ],
    &[
        2.01, 1.373, 1.474, 1.512, 1.318, 1.117, 1.18, 1.291, 1.207, 1.105, 1.817, 1.427, 1.267,
        1.005,
    ],
];
const Q2: [&[f32]; 3] = [
    &[
        1.065, 1.075, 1.093, 1.0, 1.063, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    ],
    &[
        2.515, 2.28, 1.628, 1.62, 1.66, 1.393, 1.395, 1.121, 1.285, 1.469, 1.269, 1.528, 2.528,
        1.612, 1.365,
    ],
    &[
        2.318, 1.567, 1.723, 1.527, 2.544, 1.38, 1.247, 1.123, 1.233, 1.312, 1.242, 1.272, 1.585,
        1.218, 1.164, 1.353,
    ],
];
const CAMP: Parts = [140, 0, 327, 0, 0, 0, 62];
const PENDING: Parts = [0, 0, 0, 0, 6, 11, 6];

fn debit(mut body: Record, amounts: Parts) -> Record {
    body.hp -= sum(amounts);
    for (v, n) in body.parts.iter_mut().zip(amounts) {
        *v -= n;
    }
    body
}

fn begin(slot: u8, paid: Parts, from: u8) -> (Balance, Record) {
    let mut b = Balance::default();
    let g = player(slot);
    let full = g.key();
    b.tick(g, full, 1.).unwrap();
    for peer in 0..4 {
        let hits = if from == peer { paid } else { [0; 7] };
        if slot != peer {
            assert!(b.receive(peer, 15, false, packet(player(peer), 1, full, hits)));
        } else {
            b.seats[peer as usize] = hits;
        }
    }
    let body = debit(full, paid);
    b.tick(g, body, 1.);
    assert_eq!(b.last.unwrap().body, body);
    (b, body)
}

fn switch(b: &mut Balance, slot: u8, body: Record, ticks: &[f32]) -> Option<Shot> {
    let (last, wait) = ticks.split_last().unwrap();
    for &dt in wait {
        b.tick(
            Group {
                live: 13,
                ..player(slot)
            },
            body,
            dt,
        );
    }
    let mut result = b.tick(end(slot), body, *last);
    let (event, _, gap, _, _, _) = b.report().unwrap();
    assert_eq!(event, "seal");
    assert!((gap - ticks[1..].iter().sum::<f32>()).abs() < 0.001);
    if slot != 0 {
        for _ in 0..32 {
            if result.is_some() {
                break;
            }
            result = b.tick(end(slot), body, 1.);
        }
    }
    result.map(|(sealed, shot)| {
        assert!(sealed);
        shot
    })
}

#[test]
fn q1_fast_debit_is_not_repeated_by_the_final_tally() {
    let paid = [0, 0, 0, 0, 0, 8, 0];
    let (mut owner, start) = begin(0, paid, 3);
    switch(&mut owner, 0, start, Q1[0]);
    let after_fast = debit(start, [0, 0, 0, 0, 0, 6, 0]);
    advance(&mut owner, after_fast, 1);
    for (slot, steps) in [(2, Q1[1]), (3, Q1[2])] {
        let (mut b, _) = begin(slot, paid, 3);
        if slot == 3 {
            for amount in [4, 1, 1] {
                b.note(slot, 5, amount, Some(PartEffect::NORMAL));
            }
        }
        let stale = switch(&mut b, slot, start, steps).unwrap();
        assert!(!owner.receive(slot, 13, true, stale));
        let (_, proof) = b.tick(end(slot), after_fast, 12.).unwrap();
        assert!(owner.receive(slot, 13, true, proof));
    }
    advance(&mut owner, after_fast, 180);
    assert!(owner.take().is_none());
    assert_eq!(owner.report().unwrap().0, "no-hp-gap");
}

#[test]
fn q2_camp_without_fast_reports_preserves_both_bows_and_all_parts() {
    let (mut owner, start) = begin(0, CAMP, 1);
    let (mut two, _) = begin(2, CAMP, 1);
    let (mut three, _) = begin(3, CAMP, 1);
    assert_eq!(start.hp, 29471);
    for (slot, b, hits) in [
        (2, &mut two, [(5, 7), (5, 2), (5, 2), (4, 3)]),
        (3, &mut three, [(6, 5), (6, 1), (4, 1), (4, 2)]),
    ] {
        for (part, amount) in hits {
            b.note(slot, part, amount, Some(PartEffect::NORMAL));
        }
    }
    // The old inclusive sum rejected seat 2 at 24.668. The observed
    // absence lasted 22.153. Seat 3's inclusive sum was just 23.808.
    assert!(Q2[1].iter().sum::<f32>() > OWNER_WAIT);
    assert!(Q2[2].iter().sum::<f32>() < OWNER_WAIT);
    switch(&mut owner, 0, start, Q2[0]);
    let second = switch(&mut two, 2, start, Q2[1]).unwrap();
    let third = switch(&mut three, 3, start, Q2[2]).unwrap();
    assert!(owner.receive(3, 13, true, third));
    assert!(!owner.receive(3, 13, true, third));
    advance(&mut owner, start, 40);
    assert!(owner.take().is_none());
    assert!(owner.receive(2, 13, true, second));
    advance(&mut owner, start, 32);
    let (_, before, due, _) = owner.take().unwrap();
    assert_eq!((before, due), (start, PENDING));
    let native = [0, 0, 0, 0, 1, 17, 0];
    let expected = debit(debit(before, due), native);
    assert_eq!(expected.hp, 29430);
    assert_eq!(expected.parts, [1360, 2000, 873, 1200, 1193, 1172, 1932]);
    assert!(owner.take().is_none());
}

#[test]
fn full_age_includes_first_absent_step_and_gap_uses_only_intervals() {
    for (gap, age) in [(23, 89), (24, 90), (25, 90), (24, 91)] {
        let (mut b, body) = begin(0, CAMP, 1);
        let old = player(0);
        b.note(0, 6, 12, Some(PartEffect::NORMAL));
        for _ in 0..(age - 4 - gap) {
            b.tick(old, body, 1.);
        }
        let waiting = Group { live: 13, ..old };
        b.tick(waiting, body, 4.);
        assert_eq!(b.report().unwrap().0, "wait");
        for _ in 1..gap {
            b.tick(waiting, body, 1.);
        }
        b.tick(end(0), body, 1.);
        let (event, actual_age, actual_gap, _, _, _) = b.report().unwrap();
        assert_eq!((actual_age, actual_gap), (age as f32, gap as f32));
        assert_eq!(
            event,
            match (gap, age) {
                (25, _) => "owner-timeout",
                (_, 91) => "stale-anchor",
                _ => "seal",
            }
        );
    }
}

#[test]
fn absent_even_at_zero_step_cannot_rejoin_or_resume_a_different_group() {
    for interrupted in [false, true] {
        let (mut b, body) = begin(0, CAMP, 1);
        b.tick(
            Group {
                live: 13,
                ..player(0)
            },
            body,
            0.,
        );
        if interrupted {
            b.interrupt();
        }
        b.tick(player(0), body, 1.);
        assert!(b.disabled);
        assert_eq!(
            b.report().unwrap().0,
            if interrupted { "inactive" } else { "rejoin" }
        );
        assert!(b.report().is_none());
    }
}

#[test]
fn post_owner_arrow_needs_its_own_native_debit_before_old_damage_is_eligible() {
    let stale = [0, 0, 0, 0, 0, 7, 0];
    let fresh = [0, 0, 0, 0, 3, 0, 0];
    for paid in [fresh, [0; 7], [0, 0, 0, 0, 0, 3, 0]] {
        let (mut owner, start) = begin(0, CAMP, 1);
        let (mut shooter, _) = begin(2, CAMP, 1);
        shooter.note(2, 5, 7, Some(PartEffect::NORMAL));
        switch(&mut owner, 0, start, Q2[0]);
        let proof = switch(&mut shooter, 2, start, Q2[1]).unwrap();
        assert!(owner.receive(2, 13, true, proof));
        shooter.note(2, 4, 3, Some(PartEffect::NORMAL));
        let (_, newer) = shooter.tick(end(2), start, 12.).unwrap();
        assert_eq!(newer.hp, start.hp | POST);
        assert!(!owner.receive(
            2,
            13,
            true,
            Shot {
                hp: start.hp,
                ..newer
            }
        ));
        assert!(owner.receive(2, 13, true, newer));
        assert!(!owner.receive(2, 13, true, proof));
        assert!(owner.receive(3, 13, true, packet(end(3), 2, start, [0; 7])));
        advance(&mut owner, start, 33);
        assert!(owner.take().is_none());
        let body = debit(start, paid);
        advance(&mut owner, body, 1);
        let (_, confirmed) = shooter.tick(end(2), body, 12.).unwrap();
        assert!(owner.receive(2, 13, true, confirmed));
        assert!(owner.receive(3, 13, true, packet(end(3), 3, body, [0; 7])));
        advance(&mut owner, body, 34);
        assert_eq!(owner.take().map(|r| r.2), (paid == fresh).then_some(stale));
        advance(&mut owner, body, 200);
        assert!(owner.take().is_none());
    }
}

// DHF4 proves two clocks in parallel. The shooter's unsealed
// accumulation is frozen before transfer and cannot grow again.
#[test]
fn first_observation_and_early_post_do_not_advance_the_old_hit_clock() {
    for early_post in [false, true] {
        let (mut s, b) = begin(2, CAMP, 1);
        s.note(2, 5, 7, Some(PartEffect::NORMAL));
        assert!(s.tick(end(2), b, 4.).is_none());
        for frame in 1..32 {
            if early_post && frame == 11 {
                s.note(2, 5, 7, Some(PartEffect::NORMAL));
            }
            assert!(s.tick(end(2), b, 1.).is_none(), "{frame}");
        }
        let (sealed, proof) = s.tick(end(2), b, 1.).unwrap();
        assert!(sealed);
        assert_eq!(proof.hp & POST != 0, early_post);
    }
}

#[test]
fn complete_seal_and_quiet_body_are_both_required_even_when_they_overlap() {
    for first in [2u8, 3] {
        for changed in [false, true] {
            let (mut b, start) = begin(0, CAMP, 1);
            let amounts = [0, 0, 0, 0, 0, 7, 0];
            b.tick(end(0), start, 4.);
            assert!(b.receive(first, 13, true, packet(end(first), 2, start, amounts)));
            advance(&mut b, start, 31);
            let second = 5 - first;
            let mut body = start;
            if changed {
                body = debit(start, amounts);
                advance(&mut b, body, 1);
                assert!(!b.receive(second, 13, true, packet(end(second), 2, start, amounts)));
                assert!(b.receive(second, 13, true, packet(end(second), 3, body, amounts)));
                advance(&mut b, body, 31);
                assert!(b.take().is_none());
                assert!(b.receive(first, 13, true, packet(end(first), 4, body, amounts)));
            } else {
                assert!(b.receive(second, 13, true, packet(end(second), 2, body, amounts)));
            }
            assert!(b.take().is_none());
            advance(&mut b, body, 1);
            assert_eq!(b.take().unwrap().2[5], if changed { 7 } else { 14 });
            advance(&mut b, body, 1);
            assert!(b.take().is_none());
        }
    }
}

#[test]
fn equal_same_part_old_and_new_cannot_share_one_debit() {
    for fast in [false, true] {
        for paid in [0, 3, 7, 10, 14] {
            for later in [2u8, 3] {
                let (mut b, start) = begin(0, CAMP, 1);
                let old = [0, 0, 0, 0, 0, 7, 0];
                let body = debit(start, [0, 0, 0, 0, 0, paid, 0]);
                b.tick(end(0), start, 1.);
                if fast {
                    b.fast(start, old, Some(PartEffect::NORMAL));
                }
                advance(&mut b, body, 1);
                assert!(b.receive(2, 13, true, packet(end(2), 2, body, old)));
                assert!(b.receive(3, 13, true, packet(end(3), 2, body, [0; 7])));
                let updated = [0, 0, 0, 0, 0, if later == 2 { 14 } else { 7 }, 0];
                let stamped = Record {
                    hp: body.hp | POST,
                    ..body
                };
                assert!(b.receive(later, 13, true, packet(end(later), 3, stamped, updated)));
                advance(&mut b, body, 33);
                assert!(b.take().is_none());
                let final_state = debit(start, [0, 0, 0, 0, 0, 14, 0]);
                advance(&mut b, final_state, 1);
                for peer in [2, 3] {
                    let (next, totals) = if peer == later {
                        (
                            Record {
                                hp: final_state.hp | POST,
                                ..final_state
                            },
                            updated,
                        )
                    } else {
                        (final_state, if peer == 2 { old } else { [0; 7] })
                    };
                    assert!(b.receive(peer, 13, true, packet(end(peer), 4, next, totals)));
                }
                advance(&mut b, final_state, 200);
                assert!(b.take().is_none());
                let (event, _, _, _, _, held) = b.report().unwrap();
                assert_eq!((event, held), ("no-hp-gap", [0; 7]));
            }
        }
    }
}

#[test]
fn fast_and_late_are_independent_and_rejection_is_terminal() {
    for failure in [true, false] {
        let (mut b, start) = begin(0, CAMP, 1);
        b.tick(end(0), start, 1.);
        b.fast(
            start,
            [0, 0, 0, 0, 0, 5, 0],
            (!failure).then_some(PartEffect::NORMAL),
        );
        if failure {
            assert!(b.disabled && b.take().is_none());
            assert_eq!(b.report().unwrap().0, "fast-unverified");
            continue;
        }
        let body = debit(start, [0, 0, 0, 0, 0, 5, 0]);
        advance(&mut b, body, 1);
        b.fast(body, [0, 0, 0, 0, 0, 2, 0], Some(PartEffect::NORMAL));
        assert!(b.receive(2, 13, true, packet(end(2), 2, body, [0, 0, 0, 0, 0, 7, 4])));
        assert!(b.receive(3, 13, true, packet(end(3), 2, body, [0; 7])));
        advance(&mut b, body, 33);
        assert!(b.take().is_none());
        let last = debit(body, [0, 0, 0, 0, 0, 2, 0]);
        advance(&mut b, last, 1);
        assert!(b.receive(2, 13, true, packet(end(2), 3, last, [0, 0, 0, 0, 0, 7, 4])));
        assert!(b.receive(3, 13, true, packet(end(3), 3, last, [0; 7])));
        advance(&mut b, last, 32);
        assert_eq!(b.take().unwrap().2, [0, 0, 0, 0, 0, 0, 4]);
    }
}

#[test]
fn equal_native_debit_freezes_the_overlap_but_not_a_disjoint_old_part() {
    let (mut b, start) = begin(0, CAMP, 1);
    b.tick(end(0), start, 1.);
    let body = debit(start, [0, 0, 0, 0, 0, 7, 0]);
    advance(&mut b, body, 1);
    assert!(b.receive(2, 13, true, packet(end(2), 2, body, [0, 0, 0, 0, 0, 7, 4])));
    assert!(b.receive(3, 13, true, packet(end(3), 2, body, [0; 7])));
    let stamped = Record {
        hp: body.hp | POST,
        ..body
    };
    assert!(b.receive(
        3,
        13,
        true,
        packet(end(3), 3, stamped, [0, 0, 0, 0, 0, 7, 0])
    ));
    advance(&mut b, body, 32);
    assert_eq!(b.take().unwrap().2, [0, 0, 0, 0, 0, 0, 4]);
    let (event, _, _, _, _, held) = b.report().unwrap();
    assert_eq!((event, held), ("ready", [0, 0, 0, 0, 0, 7, 0]));
}

#[test]
fn only_current_native_sources_can_make_nonzero_claims() {
    for class in (0..=14).filter(|k| *k != 5) {
        let actor = Some(class as u8);
        assert!(Balance::native_kind(class, 1, actor, None));
        for id in [16700 + class, 16720 + class, 16740 + class] {
            assert!(Balance::native_kind(class, id, actor, Some(class)));
            assert!(!Balance::native_kind(class, id, actor, None));
            assert!(!Balance::native_kind(class, id, actor, Some(class + 1)));
            assert!(!Balance::native_kind(class, id, None, Some(class)));
        }
    }
    for (class, id) in [
        (0, 0),
        (5, 1),
        (15, 1),
        (16, 4097),
        (17, 4353),
        (18, 4609),
        (16, 16716),
        (17, 16757),
        (18, 16738),
    ] {
        assert!(!Balance::native_kind(
            class,
            id,
            Some(class as u8),
            Some(class)
        ));
    }
    let (mut b, body) = begin(2, CAMP, 1);
    b.unsupported();
    b.note(2, 5, 7, Some(PartEffect::NORMAL));
    assert!(b.tick(end(2), body, 1.).is_none());
    assert_eq!(b.report().unwrap().0, "weapon");
}

fn untouched(g: Group) -> Balance {
    let mut b = Balance::default();
    let key = g.key();
    b.tick(g, key, 1.).unwrap();
    for slot in 0..4 {
        if slot != g.slot && g.live & (1 << slot) != 0 {
            assert!(b.receive(
                slot,
                g.live,
                false,
                packet(Group { slot, ..g }, 1, key, [0; 7])
            ));
        }
    }
    b.tick(g, key, 1.);
    b
}

#[test]
fn full_health_is_not_a_roster_if_the_controller_disappears() {
    let g = player(3);
    let body = g.key();
    let mut b = untouched(g);
    // A normal pre-hunt promotion keeps all four players.
    let promoted = Group { owner: 2, ..g };
    assert!(b.tick(promoted, body, 1.).is_some());
    assert_eq!(b.group, Some(promoted));
    assert!(!b.disabled && b.close.is_none());
    for peer in 0..3 {
        assert!(b.receive(
            peer,
            15,
            false,
            packet(
                Group {
                    slot: peer,
                    ..promoted
                },
                1,
                body,
                [0; 7]
            )
        ));
    }
    b.tick(promoted, body, 1.);
    // First damage was invisible to this observer at roster loss.
    let waiting = Group {
        live: 11,
        ..promoted
    };
    assert!(b.tick(waiting, body, 2.072).is_none());
    assert_eq!(b.report().unwrap().0, "wait");
    assert_eq!(b.checkpoint().0, 15);
    let (sealed, _) = b
        .tick(
            Group {
                owner: 0,
                ..waiting
            },
            body,
            2.,
        )
        .unwrap();
    assert!(sealed);
    assert_eq!(b.checkpoint().0, 15);
    assert_eq!(b.report().unwrap().0, "seal");
    assert!(b.tick(promoted, body, 1.).is_none());
    assert!(b.disabled);
}

fn at(slot: usize, amount: u16) -> Parts {
    let mut v = [0; 7];
    v[slot] = amount;
    v
}

// Replay just the first two contacts, for each assignment of the three
// roles. The original controller never delivered its final HP update.
fn two_arrows(
    g: Group,
    heir: u8,
    shooter: u8,
    part: usize,
    old: u16,
    fresh: u16,
    case: u8,
) -> Option<Parts> {
    let body = g.key();
    let mut receiver = untouched(Group { slot: heir, ..g });
    let mut source = untouched(Group { slot: shooter, ..g });
    if case == 1 {
        source.credit(shooter, part as u8, 1, Some(PartEffect::NORMAL), true);
        source.credit(
            shooter,
            part as u8,
            u32::from(old) - 1,
            Some(PartEffect::NORMAL),
            true,
        );
    } else {
        source.credit(
            shooter,
            part as u8,
            old.into(),
            Some(PartEffect::NORMAL),
            case != 2,
        );
    }
    let live = g.live & !(1 << g.owner);
    let group = Group {
        slot: heir,
        owner: heir,
        live,
        ..g
    };
    let remote = Group {
        slot: shooter,
        ..group
    };
    let witness = (0..4)
        .find(|&i| i != heir && i != shooter && i != g.owner)
        .unwrap();
    let other = Group {
        slot: witness,
        ..group
    };
    receiver.tick(group, body, 1.);
    source.tick(remote, body, 1.);
    for _ in 0..31 {
        assert!(source.tick(remote, body, 1.).is_none());
    }
    let (pre, proof) = source.tick(remote, body, 1.).unwrap();
    assert!(pre && proof.hp == body.hp);
    if case != 3 {
        assert!(receiver.receive(shooter, live, true, proof));
    }
    if case != 4 {
        assert!(receiver.receive(witness, live, true, packet(other, 2, body, [0; 7])));
    }
    if case == 5 {
        receiver.fast(body, at(part, old), Some(PartEffect::NORMAL));
    }
    let paid = match case {
        6 => fresh - 1,
        7 => fresh + old,
        8 => old,
        _ => fresh,
    };
    let mut after = debit(body, at(part, paid));
    if case == 9 {
        after.stagger[part] = 1;
    }
    if case == 10 {
        after.cut -= 1;
    }
    if case == 11 {
        // The native change was already visible before the new contact.
        source.tick(remote, after, 1.);
    }
    if case == 12 {
        source.credit(shooter, part as u8, 1, Some(PartEffect::NORMAL), true);
        source.credit(
            shooter,
            part as u8,
            u32::from(fresh) - 1,
            Some(PartEffect::NORMAL),
            true,
        );
    } else {
        source.credit(
            shooter,
            part as u8,
            fresh.into(),
            Some(PartEffect::NORMAL),
            case != 13,
        );
    }
    receiver.tick(group, after, 1.);
    let (_, post) = source.tick(remote, after, 12.).unwrap();
    assert!(post.hp & POST != 0);
    assert!(!receiver.receive(witness, live, true, post));
    receiver.receive(shooter, live, true, post);
    assert!(!receiver.receive(shooter, live, true, post));
    assert!(!receiver.receive(shooter, live, true, proof));
    if case != 14 {
        let (signed, extra) = if case == 15 {
            (
                Record {
                    hp: after.hp | POST,
                    ..after
                },
                at(part, 1),
            )
        } else {
            (after, [0; 7])
        };
        assert!(receiver.receive(witness, live, true, packet(other, 3, signed, extra)));
    }
    for _ in 0..31 {
        receiver.tick(group, after, 1.);
    }
    assert!(receiver.take().is_none());
    receiver.tick(group, after, 1.);
    let result = receiver.take().map(|x| x.2);
    for _ in 0..190 {
        receiver.tick(group, after, 1.);
    }
    assert!(receiver.take().is_none());
    result
}

#[test]
fn isolated_first_shot_and_larger_new_shot_bind_each_role_and_part() {
    for old in 0..4 {
        for heir in 0..4 {
            for shooter in 0..4 {
                if old == heir || old == shooter || heir == shooter {
                    continue;
                }
                let g = Group {
                    owner: old,
                    ..player(heir)
                };
                for part in 0..7 {
                    for (a, b) in [(1, 3), (2, 5), (19, 122), (300, 650)] {
                        assert_eq!(
                            two_arrows(g, heir, shooter, part, a, b, 0),
                            Some(at(part, a))
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn no_isolation_across_part_reset_split_hit_missing_seal_or_reversed_debit() {
    for part in 0..7 {
        for case in 1..=15 {
            assert_eq!(
                two_arrows(player(0), 0, 2, part, 2, 5, case),
                None,
                "case {case} part {part}"
            );
        }
        for (a, b) in [(7, 7), (8, 7), (400, 900)] {
            // The last pair straddles the 1,200 durability floor only.
            if a + b < FULL[part] && b > a {
                continue;
            }
            assert_eq!(two_arrows(player(0), 0, 2, part, a, b, 0), None);
        }
    }
}

#[test]
fn late_first_full_seal_repeats_once_without_new_credit_or_clock_reset() {
    for lost in [false, true] {
        let g = end(2);
        let full = g.key();
        let mut source = untouched(player(2));
        let mut recipient = untouched(player(0));
        source.credit(2, 3, 1, Some(PartEffect::NORMAL), true);
        recipient.tick(end(0), full, 1.);
        for _ in 0..32 {
            assert!(source.tick(g, full, 1.).is_none());
        }
        let (true, first) = source.tick(g, full, 1.).unwrap() else {
            panic!()
        };
        if !lost {
            assert!(recipient.receive(2, 13, true, first));
        }
        assert!(source.tick(g, full, 0.).is_none());
        let again = source.tick(g, full, 1.);
        assert_eq!(again, Some((true, first)));
        assert_eq!(recipient.receive(2, 13, true, again.unwrap().1), lost);
        assert!(!recipient.receive(2, 13, true, first));
        assert_eq!(recipient.total(), Some(at(3, 1)));
        for _ in 2..12 {
            assert!(source.tick(g, full, 1.).is_none());
        }
        let (_, next) = source.tick(g, full, 1.).unwrap();
        assert_eq!(next.serial, first.serial + 1);
        assert!(source.tick(g, full, 1.).is_none());
        advance(&mut recipient, full, 40);
        assert!(recipient.take().is_none());
        assert!(recipient.receive(3, 13, true, packet(end(3), 2, full, [0; 7])));
        advance(&mut recipient, full, 1);
        assert_eq!(recipient.take().unwrap().2, at(3, 1));
        advance(&mut recipient, full, 200);
        assert!(recipient.take().is_none());
    }
}

#[test]
fn initial_seal_retry_cancels_on_contact_change_timeout_or_interruption() {
    let full = player(2).key();
    for case in 0..10 {
        let mut s = untouched(player(2));
        let mut g = end(2);
        let mut body = full;
        let (_, first) = s.tick(g, body, 1.).unwrap();
        let mut dt = 1.;
        match case {
            0 => body = debit(body, at(3, 1)),
            1 => s.note(2, 3, 1, Some(PartEffect::NORMAL)),
            2 => g.live = 5,
            3 => g.owner = 3,
            4 => g.spawn += 256,
            5 => s.interrupt(),
            6 => s.unsupported(),
            7 => dt = 5.,
            8 => assert!(s.receive(0, 13, true, packet(end(0), 2, body, [0; 7]))),
            _ => {
                let post = Record {
                    hp: body.hp | POST,
                    ..body
                };
                assert!(s.receive(3, 13, true, packet(end(3), 2, post, at(3, 1))));
            }
        }
        assert!(s.tick(g, body, dt).is_none());
        for _ in 0..25 {
            assert_ne!(s.tick(g, body, 1.), Some((true, first)));
        }
    }
    let (mut wounded, body) = begin(2, CAMP, 1);
    wounded.tick(end(2), body, 1.).unwrap();
    assert!(wounded.tick(end(2), body, 1.).is_none());
}

#[test]
fn initial_full_extra_copies_keep_the_original_identity_and_nominal_deadline() {
    let full = player(2).key();
    for step in [1., 2., 3., 4.] {
        let g = end(2);
        let mut source = untouched(player(2));
        let mut sink = untouched(player(0));
        source.credit(2, 3, 1, Some(PartEffect::NORMAL), true);
        for _ in 0..40 {
            source.tick(player(2), full, 1.);
        }
        sink.tick(end(0), full, 1.);
        let (true, first) = source.tick(g, full, step).unwrap() else {
            panic!()
        };
        let mut copies = 0;
        for t in 1..=12 {
            let time = step * t as f32;
            let r = source.tick(g, full, step);
            if time >= 12. {
                let (true, next) = r.unwrap() else { panic!() };
                assert_eq!(next.serial, first.serial + 1);
                break;
            }
            if let Some((true, p)) = r {
                assert_eq!(p, first);
                assert!(time <= 9.6);
                assert_eq!(sink.receive(2, 13, true, p), copies == 0);
                copies += 1;
            }
        }
        assert_eq!(copies, 2);
        assert_eq!(sink.total(), Some(at(3, 1)));
        assert!(sink.take().is_none());
        for _ in 0..60 {
            assert_ne!(source.tick(g, full, step), Some((true, first)));
        }
    }
}

#[test]
fn no_deferred_copy_after_invalidation_or_missed_interval() {
    for case in 0..12 {
        let mut g = end(2);
        let full = g.key();
        let mut source = untouched(player(2));
        let (_, first) = source.tick(g, full, 1.).unwrap();
        assert_eq!(source.tick(g, full, 1.), Some((true, first)));
        let mut next = full;
        let mut dt = 1.;
        match case {
            0 => source.interrupt(),
            1 => source.unsupported(),
            2 => source.note(2, 1, 15, Some(PartEffect::NORMAL)),
            3 => g.owner = 3,
            4 => g.live = 5,
            5 => g.spawn += 256,
            6 => g.maximum += 200,
            7 => next = debit(next, at(1, 1)),
            8 => {
                let post = Record {
                    hp: next.hp | POST,
                    ..next
                };
                assert!(source.receive(3, 13, true, packet(end(3), 2, post, at(2, 1))));
            }
            9 => assert!(source.receive(0, 13, true, packet(end(0), 2, next, [0; 7]))),
            10 => dt = 10.,
            _ => dt = f32::NAN,
        }
        assert_ne!(source.tick(g, next, dt), Some((true, first)));
        for _ in 0..24 {
            assert_ne!(source.tick(g, next, 1.), Some((true, first)));
        }
    }
}

#[test]
fn delayed_first_seal_preserves_shooter_clock_and_never_renews_early_window() {
    let full = player(2).key();
    let g = end(2);
    for before in [0, 1, 5, 6, 7, 8, 9, 10, 11, 12, 24] {
        let mut s = untouched(player(2));
        s.credit(2, 3, 1, Some(PartEffect::NORMAL), true);
        for _ in 0..before {
            s.tick(player(2), full, 1.);
        }
        let release = 33 - before;
        for _ in 1..release {
            assert!(s.tick(g, full, 1.).is_none());
        }
        let (true, original) = s.tick(g, full, 1.).unwrap() else {
            panic!()
        };
        assert_eq!(s.close.as_ref().unwrap().time, release as f32);
        for elapsed in 1..12 {
            let due = elapsed == 1 || (release + elapsed <= 32 && elapsed == 6);
            let observed = s.tick(g, full, 1.);
            assert_eq!(
                observed,
                due.then_some((true, original)),
                "before={before} wait={elapsed}"
            );
        }
        let (true, normal) = s.tick(g, full, 1.).unwrap() else {
            panic!()
        };
        assert_eq!(normal.serial, original.serial + 1);
    }
    for dt in [1., 2., 3., 4.] {
        let mut s = untouched(player(2));
        s.credit(2, 3, 1, Some(PartEffect::NORMAL), true);
        let mut seen = 0.;
        let original = loop {
            if let Some((true, first)) = s.tick(g, full, dt) {
                assert!(seen >= 32. && seen - dt < 32.);
                break first;
            }
            seen += dt;
            assert!(seen < 40.);
        };
        assert!(s.close.as_ref().unwrap().time > 32.);
        assert_eq!(s.tick(g, full, dt), Some((true, original)));
        for _ in 0..18 {
            assert_ne!(s.tick(g, full, dt), Some((true, original)));
        }
    }
}
