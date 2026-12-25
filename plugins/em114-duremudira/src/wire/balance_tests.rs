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
