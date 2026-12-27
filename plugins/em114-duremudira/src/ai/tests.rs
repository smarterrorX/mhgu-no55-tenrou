use super::*;

#[test]
fn replicas_inherit_the_owners_policy_even_before_the_opener() {
    for active in (0..=255).filter(|&slot| slot == 0 || valid(slot)) {
        assert!(!valid(!active) && active != 255);
        for enhanced in [false, true] {
            let owner = Brain {
                active,
                seed: 32591,
                phase: 1,
                ..Brain::new(enhanced)
            };
            let mut replica = Brain::new(!enhanced);
            replica.restore(owner.packed());
            assert_eq!(replica.enhanced(), enhanced);
            assert_eq!(replica.active, active);
            assert_eq!(replica.packed(), owner.packed());
        }
    }
}

fn ready() -> Brain {
    let mut brain = Brain::default();
    brain.observe(IDLE);
    brain.observe(OPENER);
    brain.observe(IDLE);
    brain
}

#[test]
fn no_premature_return_or_second_opening_on_arrival() {
    let mut b = Brain::default();
    assert_eq!(b.no_target(IDLE, 1900., 1., 0), IDLE);
    b.observe_seeded(OPENER, 4888);
    b.observe(137);
    b.observe(IDLE);
    let mut before = b.packed();
    for (delta, mot) in [(0, 7), (-16000, 104), (16000, 105)] {
        let slot = b.no_target(IDLE, 1900., 1., delta);
        assert_eq!(clips(slot), [mot]);
        b.observe(slot);
        let mut peer = Brain::default();
        peer.restore(b.packed());
        let jump = peer.choose(slot, 30000, 30000, 0., 0);
        assert_eq!(clips(jump), [121]);
        peer.observe(jump);
        peer.observe(IDLE);
        assert_eq!(peer.packed() >> 16, before >> 16);
        assert_eq!(peer.seed, (0..4).fold(before as u16, |s, _| script_seed(s)));
        before = peer.packed();
        assert_eq!(peer.gate_yaw(IDLE), None);
        assert_eq!(peer.no_target(IDLE, 0., 1., 0), IDLE);
        b = peer;
    }
}

#[test]
fn face_gate_until_opener_finishes_even_on_handoff() {
    let mut owner = Brain::default();
    assert_eq!(owner.gate_yaw(IDLE), Some(0xc000));
    for next in [IDLE, OPENER, IDLE, HEALTH, IDLE, HEALTH, IDLE, 137] {
        let waiting = !owner.opened;
        owner.observe_seeded(next, 17);
        let mut peer = Brain::default();
        peer.restore(owner.packed());
        let expected = if waiting || next == OPENER {
            Some(0xc000)
        } else {
            None
        };
        for b in [owner, peer] {
            assert_eq!(b.gate_yaw(next), expected);
            if !waiting && next == IDLE {
                assert_ne!(b.choose(IDLE, 30_000, 30_000, 3516., 0), OPENER);
            }
        }
    }
}

#[test]
fn opener_seed_is_authoritative_after_resync() {
    let mut owner = Brain::default();
    let mut peer = Brain::default();
    owner.observe_seeded(OPENER, 0xabcd);
    peer.observe_seeded(OPENER, 0x1234);
    assert_ne!(owner.packed(), peer.packed());
    peer.restore(owner.packed());
    peer.observe_seeded(OPENER, 0x1234);
    assert_eq!(owner.packed(), peer.packed());
    for b in [&mut owner, &mut peer] {
        b.observe_seeded(IDLE, 0);
        assert_eq!(b.seed, script_seed(0xabcd));
    }
    assert_eq!(
        owner.choose(IDLE, 10, 10, 811., 0),
        peer.choose(IDLE, 10, 10, 811., 0)
    );
}

#[test]
fn opening_and_health_casts_are_distinct_and_only_commit_on_entry() {
    let mut b = Brain::new(false);
    b.observe(IDLE);
    let next = |b: &Brain, hp| b.choose(IDLE, hp, 30_000, 1024., 0);
    assert_eq!(next(&b, 30000), OPENER);
    assert_eq!(next(&b, 4999), OPENER);
    assert_eq!(clips(OPENER), [11, 120, 147]);
    b.observe(OPENER);
    b.observe(IDLE);
    assert_eq!(b.phase, 0);
    assert_ne!(next(&b, 15000), HEALTH);
    for _ in 0..8 {
        assert_eq!(next(&b, 14999), HEALTH);
    }
    for _ in 0..8 {
        b.observe(HEALTH);
    }
    assert_eq!(b.phase, 1);
    assert_eq!(b.choose(HEALTH, 1, 30_000, 1024., 0), IDLE);
    b.observe(IDLE);
    assert_ne!(next(&b, 6000), HEALTH);
    assert_eq!(next(&b, 5999), HEALTH);
    b.observe(HEALTH);
    b.observe(IDLE);
    assert_ne!(next(&b, 1), HEALTH);
    assert_eq!(next(&b, 0), IDLE);
    let mut skipped = ready();
    skipped.script = true;
    for _ in 0..2 {
        assert_eq!(next(&skipped, 1), HEALTH);
        skipped.observe(HEALTH);
        skipped.observe(IDLE);
    }
    assert_ne!(next(&skipped, 1), HEALTH);
    assert_eq!(ready().choose(IDLE, 500, 1001, 100., 0), HEALTH);
    assert_ne!(ready().choose(IDLE, u32::MAX, u32::MAX, 100., 0), HEALTH);
}

#[test]
fn script_roll_survives_retries_turns_and_controller_handoff() {
    assert_eq!(script_seed(0), script_seed(1));
    assert_eq!(script_seed(u16::MAX), 30272);
    let mut b = Brain::new(false);
    b.observe_seeded(OPENER, 0);
    b.observe(IDLE);
    // Isolated HD request stream. Turns consume 1:1, 0:1, 3:x, 0:1.
    // The two consecutive 139s are legal. GU retries consume nothing.
    for (word, first, attack) in [
        (176, 166, 142),
        (13508, 139, 139),
        (35245, 164, 135),
        (8830, 172, 148),
        (56754, 168, 134),
        (9230, 164, 135),
        (22091, 140, 140),
        (5569, 139, 139),
        (12387, 139, 139),
        (18902, 147, 147),
    ] {
        assert_eq!(b.seed, word);
        let choose = |b: &Brain| b.choose(b.active, 30000, 30000, 400., 0);
        assert_eq!(choose(&b), first);
        assert_eq!(choose(&b), first);
        if pending(first) {
            b.observe(first);
            assert_eq!(b.seed, script_seed(word));
        }
        let mut peer = Brain::new(true);
        peer.restore(b.packed());
        assert!(!peer.enhanced());
        assert_eq!(choose(&peer), attack);
        b.observe(attack);
        b.observe(attack);
        peer.observe(attack);
        assert_eq!(b.packed(), peer.packed());
        b.observe(IDLE);
    }
}

#[test]
fn native_distance_angle_and_weight_boundaries() {
    for yaw in [i16::MIN, -21845, 21845, i16::MAX] {
        for (d, n) in [
            (600., 0),
            (601., 1),
            (1200., 1),
            (1201., 3),
            (2500., 3),
            (2501., 5),
            (4000., 5),
            (4001., 7),
        ] {
            assert_eq!(bucket(d, yaw), n);
            for front in [-21844, 0, 21844] {
                assert_eq!(bucket(d, front), if n == 0 { 0 } else { n + 1 });
            }
        }
    }
    let mut seen = [false; 21];
    for (mode, rows) in SELECTOR.iter().enumerate() {
        for (index, entries) in rows.iter().enumerate() {
            let distance = [100., 601., 601., 1201., 1201., 2501., 2501., 4001., 4001.][index];
            let yaw = if index % 2 == 0 { 0 } else { 21845 };
            for (roll, &id) in entries.iter().enumerate() {
                let mut b = Brain {
                    script: true,
                    ..ready()
                };
                b.set_enraged(mode != 0);
                b.seed = 0xffe0 | roll as u16;
                let req = b.choose(IDLE, 100, 100, distance, yaw);
                seen[id as usize] = true;
                assert!(valid(req));
                if has_turn(id) {
                    assert!(turning(req));
                    assert_eq!(req % 20, id);
                } else {
                    assert_eq!(req, resolve(id, yaw, false, 0));
                }
                if id == 20 {
                    b.set_wall(true);
                    assert_eq!(b.choose(IDLE, 100, 100, distance, yaw), 130);
                }
            }
        }
    }
    for (id, used) in seen.iter().enumerate() {
        assert_eq!(*used, !matches!(id, 0 | 18));
    }
}

#[test]
fn ordinary_and_enhanced_share_both_tables_before_a_repeat() {
    for seed in 0..=u16::MAX {
        let mut regular = Brain::new(false);
        let mut enhanced = Brain::new(true);
        let distance = [
            599., 600., 601., 1199., 1200., 1201., 2499., 2500., 2501., 3999., 4000., 4001.,
        ][usize::from(seed) % 12];
        let yaw = seed as i16;
        for b in [&mut regular, &mut enhanced] {
            b.observe_seeded(OPENER, seed);
            b.observe(IDLE);
            b.set_enraged(seed & 2 != 0);
            b.set_wall(seed & 4 != 0);
        }
        let mut slot = IDLE;
        for _ in 0..6 {
            let req = regular.choose(slot, 30000, 30000, distance, yaw);
            assert_eq!(req, enhanced.choose(slot, 30000, 30000, distance, yaw));
            assert!(!(156..=159).contains(&req));
            for b in [&mut regular, &mut enhanced] {
                b.observe(req);
                let word = b.packed();
                b.observe(req);
                assert_eq!(b.packed(), word);
            }
            assert_eq!(regular.seed, enhanced.seed);
            if !pending(req) {
                break;
            }
            slot = req;
        }
    }
}

#[test]
fn recheck_health_before_each_follow_up_including_the_retreat() {
    assert_eq!(clips(153), [25, 26]);
    assert_eq!(clips(138), [144]);
    let mut requests = 0;
    for slot in (0..=255).filter(|&s| pending(s)) {
        for (phase, hp) in [(0, 15_000), (1, 6_000)] {
            let mut owner = ready();
            owner.phase = phase;
            owner.seed = 0xd835;
            owner.observe(slot);
            let mut peer = Brain::default();
            peer.restore(owner.packed());
            assert_eq!(
                (peer.active, peer.seed, peer.phase),
                (slot, script_seed(0xd835), phase)
            );
            for mut b in [owner, peer] {
                let next = |hp| b.choose(slot, hp, 30_000, 1000., 0);
                assert_eq!(next(0), IDLE);
                let attack = next(hp);
                assert!(valid(attack) && !pending(attack));
                assert!(!matches!(attack, HEALTH | IDLE));
                if slot == 153 {
                    assert_eq!(attack, 138);
                    let mut normal = b;
                    normal.observe(attack);
                    normal.observe(attack);
                    assert_eq!(normal.seed, script_seed(script_seed(owner.seed)));
                }
                assert_eq!(next(hp - 1), HEALTH);
                assert_eq!(next(hp - 1), HEALTH);
                assert_eq!(b.packed(), owner.packed());
                b.observe(HEALTH);
                b.observe(HEALTH);
                assert_eq!(
                    (b.phase, b.seed),
                    (phase + 1, script_seed(script_seed(owner.seed)))
                );
                requests += 1;
            }
        }
    }
    assert_eq!(requests, 40 * 2 * 2);
}

#[test]
fn only_an_already_aligned_front_turn_can_chain_early() {
    for slot in 0..=u8::MAX {
        let front = turning(slot) && clips(slot) == [7];
        for sign in [-1, 1] {
            assert_eq!(aligned(slot, 0., sign * 910), front);
            assert!(!aligned(slot, 0., sign * 911));
            assert!(!aligned(slot, 2., 0));
            assert!(!aligned(slot, 38., 0));
            assert!(!aligned(slot, f32::NAN, 0));
        }
    }
}

#[test]
fn front_pivots_wrap_and_preserve_both_side_attacks() {
    for slot in 0..=u8::MAX {
        let front = turning(slot) && clips(slot) == [7];
        for start in [0_u16, 65535, 32767] {
            for sign in [-1_i16, 1] {
                for n in [
                    0, 910, 911, 1820, 2730, 2731, 5460, 5461, 10923, 10924, 32767,
                ] {
                    let aim = start.wrapping_add_signed(sign * n);
                    let pivot = Pivot::front(slot, start, aim);
                    assert_eq!(pivot.is_some(), front && (911..=10923).contains(&n));
                    let Some(p) = pivot else { continue };
                    if n >= 5461 {
                        assert_eq!(p.at(0.), None);
                        assert!((1.0..=2.0).contains(&p.speed()));
                        continue;
                    }
                    assert_eq!(p.speed(), 1.);
                    for dt in [0.5, 2. / 3., 1., 2., 4.] {
                        let mut frames = 0.;
                        let mut last = 0;
                        while frames < p.frames {
                            let (yaw, done, blend) = p.at(frames).unwrap();
                            let delta = yaw.wrapping_sub(start) as i16 * sign;
                            assert!(!done && (last..=n).contains(&delta) && blend >= 2.);
                            frames += dt;
                            last = delta;
                        }
                        let (yaw, done, _) = p.at(frames).unwrap();
                        assert!(done && yaw == aim);
                    }
                }
            }
        }
    }
}

#[test]
fn adjacent_headings_do_not_add_a_whole_step() {
    let mut last = 2.;
    for delta in 911..=10923 {
        let p = Pivot::front(167, 0, delta).unwrap();
        assert!((last..=last + 0.01).contains(&p.frames));
        last = p.frames;
    }
    assert_eq!(last, 62.);
}

#[test]
fn turn_continuations_preserve_macro_and_resample_terrain() {
    let mut b = ready();
    b.seed = 13; // calm row 0, macro 4
    for (delta, expected) in [(-10924, 104), (-10923, 7), (10923, 7), (10924, 105)] {
        let req = b.choose(IDLE, 100, 100, 400., delta);
        assert_eq!(clips(req), [expected]);
        assert_eq!(b.choose(req, 50, 100, 1000., 0), 135);
        assert_eq!(b.choose(req, 49, 100, 1000., 0), HEALTH);
    }
    for id in [13, 14] {
        let req = 180 + id;
        b.set_wall(false);
        assert_eq!(b.choose(req, 100, 100, 1600., 0), 132 + id);
        b.set_wall(true);
        assert_eq!(b.choose(req, 100, 100, 1600., 0), 131);
        assert_eq!(b.choose(req, 100, 100, 1601., 0), 132 + id);
    }
    for (yaw, expected) in [
        (i16::MIN, 139),
        (-32767, 132),
        (-1, 132),
        (0, 139),
        (1, 139),
    ] {
        assert_eq!(resolve(17, yaw, false, 0), expected);
    }
    let mut counts = [0; 3];
    for roll in 0..32 {
        assert_eq!(resolve(20, 0, false, roll), 153);
        let req = resolve(20, 0, true, roll);
        counts[match req {
            129 => 0,
            154 => 1,
            130 => 2,
            _ => panic!(),
        }] += 1;
    }
    assert_eq!(counts, [10, 10, 12]);
    // From an EMD selector the nested roll only reaches the last branch.
    let mut nested = 0;
    for (mode, rows) in SELECTOR.iter().enumerate() {
        b.set_enraged(mode != 0);
        b.set_wall(true);
        for (bucket, entries) in rows.iter().enumerate() {
            for (roll, &id) in entries.iter().enumerate() {
                if id == 20 {
                    let d = [500., 800., 800., 1400.][bucket];
                    let yaw = if bucket % 2 == 0 { 0 } else { 30000 };
                    b.seed = roll as u16;
                    assert_eq!(b.choose(IDLE, 10, 10, d, yaw), 130);
                    nested += 1;
                }
            }
        }
    }
    assert_eq!(nested, 44);
}

#[test]
fn bounded_valid_sequences_and_sane_fallbacks() {
    assert_eq!((0..=255).filter(|&s| valid(s)).count(), 72);
    for slot in 0..=255 {
        if !valid(slot) {
            assert_eq!(clips(slot), [31]);
            continue;
        }
        let seq = clips(slot);
        assert!((1..=6).contains(&seq.len()));
        if turning(slot) {
            for d in [0., 1000., 2000., 3000., 4000.] {
                let req = ready().choose(slot, 1, 100, d, 0);
                assert!(valid(req) && !turning(req) && req != IDLE);
            }
        }
    }
    for d in [f32::NAN, f32::INFINITY, -1.] {
        assert_eq!(ready().choose(IDLE, 100, 100, d, 0), IDLE);
    }
}

#[test]
fn hd_different_macros_can_choose_the_same_attack_seven_times() {
    // Captured from 1015ECD0 on the enraged rear boundary: two macro 3
    // requests followed by five macro 20 requests, all ending at 3:3.
    let mut b = Brain {
        active: 139,
        seed: 64799,
        script: true,
        ..ready()
    };
    b.set_enraged(true);
    b.set_wall(true);
    for seed in [46820, 22076, 63833, 60258, 45980, 16710, 64726, 7914] {
        b.observe(IDLE);
        let slot = b.choose(IDLE, 30000, 30000, 1200., 21845);
        assert_eq!(slot, if seed == 7914 { 136 } else { 130 });
        b.observe(slot);
        assert_eq!(b.seed, seed);
    }
}

#[test]
fn enhanced_only_replaces_immediate_repeats_within_the_current_row() {
    for (angry, rows) in SELECTOR.iter().enumerate() {
        for (i, row) in rows.iter().enumerate() {
            let distance = [500., 1200., 1200., 1450., 1450., 3000., 3000., 4100., 4100.][i];
            let yaw = if i % 2 == 0 { -135 } else { 21845 };
            for wall in [false, true] {
                let blocked = wall && distance <= 1600.;
                let attack = |col: usize| family(resolve(row[col], yaw, blocked, col));
                let mut b = ready();
                b.set_enraged(angry != 0);
                b.set_wall(wall);
                for col in 0..32 {
                    for high in [0, 1, 901, 1701, 2047] {
                        b.seed = high << 5 | col as u16;
                        b.last = attack(col);
                        assert_ne!(b.last, 0);
                        let word = b.packed();
                        let next = || b.choose(IDLE, 100, 100, distance, yaw);
                        let req = next();
                        let chosen = if turning(req) {
                            family(b.choose(req, 100, 100, distance, yaw))
                        } else {
                            family(req)
                        };
                        assert_ne!(chosen, b.last);
                        assert!((0..32).any(|c| attack(c) == chosen));
                        assert_eq!((next(), b.packed()), (req, word));
                        let mut peer = Brain::new(false);
                        peer.restore(word);
                        peer.set_enraged(angry != 0);
                        peer.set_wall(wall);
                        assert_eq!(peer.choose(IDLE, 100, 100, distance, yaw), req);
                    }
                }
            }
        }
    }
}

#[test]
fn no_family_can_start_a_volley_after_handoff() {
    for slot in IDLE..=155 {
        let mut owner = ready();
        owner.phase = 3;
        owner.observe(slot);
        if !pending(slot) && family(slot) != 0 {
            assert_eq!(owner.last, family(slot));
            assert!(!VOLLEY_BITS.contains(&(owner.last & 31)));
        }
        let mut peer = Brain::new(false);
        peer.restore(owner.packed());
        assert_eq!(peer.volley, 0);
        assert_eq!(peer.packed(), owner.packed());
    }
}

#[test]
fn deterministic_owner_takeover_and_legal_repeats() {
    let mut b = ready();
    let mut other = Brain::default();
    let mut seen = [false; 256];
    for index in 0..65536 {
        let d = [500., 750., 1500., 2501., 3100., 5000.][index % 6];
        let delta = [0, -18000, 25000, -30000, 21845][index % 5];
        let mut slot = IDLE;
        loop {
            let word = b.packed();
            other.restore(word);
            assert_eq!(word, other.packed());
            for actor in [&mut b, &mut other] {
                actor.set_wall(index % 11 < 5);
                actor.set_enraged(index % 7 < 3);
            }
            let req = b.choose(slot, 30000, 30000, d, delta);
            assert_eq!(req, other.choose(slot, 30000, 30000, d, delta));
            assert!(valid(req) && req != slot);
            for actor in [&mut b, &mut other] {
                actor.observe(req);
                actor.observe(req);
                actor.observe(0);
            }
            assert_eq!(b.packed(), other.packed());
            seen[req as usize] = true;
            if !pending(req) {
                b.observe(IDLE);
                break;
            }
            slot = req;
        }
    }
    for slot in IDLE + 1..=154 {
        // Continuations are only entered through charge_next.
        if !matches!(slot, HEALTH | OPENER | 150..=152 | 154) {
            assert!(seen[slot as usize], "unreachable slot {slot}");
        }
    }
    assert!(!seen[154]);
    for d in [601., 1500., 5000.] {
        assert_eq!(b.choose(179, 100, 100, d, 0), 129);
    }
}

#[test]
fn charge_handoff_preserves_target_decision_and_rng() {
    let mut b = ready();
    b.observe(129);
    let seed = b.seed;
    let mut slot = 129;
    for next in [150, 151, 152, 155] {
        let mut peer = Brain::default();
        peer.restore(b.packed());
        assert_eq!(peer.active, slot);
        for distance in [0., 999., 1000., f32::NAN, f32::INFINITY] {
            assert_eq!(charge_next(slot, distance, false), 155);
        }
        assert_eq!(charge_next(slot, 1001., true), 155);
        assert_eq!(charge_next(slot, 1001., false), next);
        peer.observe(next);
        b.observe(next);
        assert_eq!(peer.packed(), b.packed());
        assert_eq!((peer.seed, peer.phase), (seed, 0));
        slot = next;
    }
    assert_eq!(clips(slot), [110]);
    assert_eq!(charge_next(155, 4000., false), IDLE);
}

#[test]
fn enhanced_volley_survives_retries_and_control_changes() {
    for max in [30_000u32, 33_000, 60_000, 35_117, u32::MAX] {
        for wall in [false, true] {
            for yaw in [0, i16::MIN, i16::MAX] {
                let mut owner = ready();
                let hp = (max - 1) / 5; // just below the second threshold, well above 5%
                let next = |b: &Brain, h| b.choose(b.active, h, max, 1100., yaw);
                let handoff = |b: &mut Brain| {
                    let word = b.packed();
                    *b = Brain::new(false);
                    b.restore(word);
                    assert!(b.enhanced());
                    assert_eq!(b.packed(), word);
                    b.set_wall(wall);
                };
                for i in 0..2 {
                    if i == 1 {
                        assert_ne!(next(&owner, hp + 1), HEALTH);
                    }
                    assert_eq!(next(&owner, 0), IDLE);
                    assert_eq!(next(&owner, hp), HEALTH);
                    assert_eq!(next(&owner, hp), HEALTH);
                    owner.observe(HEALTH);
                    handoff(&mut owner);
                    owner.observe(HEALTH);
                    assert_eq!(owner.phase, i + 1);
                    assert_eq!(owner.volley, 0);
                    assert_eq!(next(&owner, hp), IDLE);
                    owner.finish_health(hp, max);
                    if i == 0 {
                        assert_eq!(owner.volley, 0);
                        owner.observe(IDLE);
                    }
                }
                assert_eq!((owner.active, owner.phase, owner.volley), (HEALTH, 3, 1));
                let sealed = owner.packed();
                owner.finish_health(hp, max);
                owner.observe(HEALTH);
                assert_eq!(owner.packed(), sealed);
                assert_eq!(next(&owner, hp), TURN + TURN_STRIDE * turn_index(yaw) + 7);
                let mut sequence = Vec::new();
                for expected in [143, 144, 139, 132, 145, 146, 138] {
                    handoff(&mut owner);
                    let mut request = next(&owner, hp);
                    if pending(request) {
                        if expected == 138 {
                            assert_eq!(request == 153, !wall);
                        }
                        owner.observe(request);
                        handoff(&mut owner);
                        request = next(&owner, hp);
                    }
                    assert_eq!(request, expected);
                    assert_eq!(next(&owner, 0), IDLE);
                    assert_eq!(next(&owner, hp), expected);
                    owner.observe(request);
                    handoff(&mut owner);
                    owner.observe(request);
                    sequence.push(*clips(request).last().unwrap());
                    owner.observe(IDLE);
                }
                assert_eq!(sequence, [101, 107, 145, 146, 132, 134, 144]);
                for _ in 0..100 {
                    handoff(&mut owner);
                    assert_eq!(owner.volley, 0);
                    let request = next(&owner, 1);
                    assert_ne!(request, HEALTH);
                    owner.observe(request);
                    if !pending(request) {
                        owner.observe(IDLE);
                    }
                }
            }
        }
    }
}

#[test]
fn no_policy_inserts_a_third_health_cast_at_five_percent() {
    for slot in (IDLE..=u8::MAX).filter(|&id| id == IDLE || pending(id)) {
        for mut b in [Brain::new(false), Brain::classic(), Brain::new(true)] {
            b.observe(OPENER);
            for _ in 0..2 {
                b.observe(IDLE);
                assert_eq!(b.choose(IDLE, 1, 30000, 1000., 0), HEALTH);
                b.observe(HEALTH);
                b.finish_health(1, 30000);
            }
            b.observe(slot);
            assert_eq!(b.volley, u8::from(b.enhanced()));
            for hp in [6000, 5999, 1501, 1500, 1499, 1] {
                assert!(!b.health_due(hp, 30000));
                assert_ne!(b.choose(slot, hp, 30000, 1000., 0), HEALTH);
            }
            assert_eq!(b.choose(slot, 0, 30000, 1000., 0), IDLE);
            assert!(!b.health_due(0, 30000));
            assert!(!b.health_due(1, 0));
        }
    }
}

#[test]
fn final_followup_needs_a_live_uninterrupted_end_not_an_entry_or_shared_clip() {
    let mut b = Brain::new(true);
    b.observe_seeded(OPENER, 0x2134);
    b.finish_health(1, 30000);
    assert_eq!((b.phase, b.volley), (0, 0));
    for hp in [14999, 5999] {
        b.observe(IDLE);
        assert!(!b.health_due(hp + 1, 30000));
        assert_eq!(b.choose(IDLE, hp, 30000, 1200., 0), HEALTH);
        b.observe(HEALTH);
        assert_eq!(b.volley, 0);
        let mut peer = Brain::classic();
        peer.restore(b.packed());
        peer.observe(HEALTH);
        assert_eq!(peer.packed(), b.packed());
        b = peer;
    }
    for (hp, max) in [(0, 30000), (1, 0), (30001, 30000)] {
        let mut invalid = b;
        invalid.finish_health(hp, max);
        assert_eq!(invalid.volley, 0);
    }
    for replacement in [IDLE, 142, 153, home::TURN, OPENER] {
        let mut interrupted = b;
        interrupted.observe(replacement);
        interrupted.finish_health(1, 30000);
        interrupted.observe(HEALTH);
        interrupted.finish_health(1, 30000);
        assert_eq!(interrupted.volley, 0);
        assert!(!interrupted.health_due(1, 30000));
    }
    b.finish_health(5999, 30000);
    assert_eq!(b.choose(HEALTH, 5999, 30000, f32::NAN, 0), IDLE);
    b.observe(IDLE); // no target at the end of the cast
    b.observe(home::TURN);
    assert_eq!(b.resume_home(home::TURN, 1, 30000, false), home::JUMP);
    b.observe(home::JUMP);
    b.observe(IDLE);
    let mut peer = Brain::new(false);
    peer.restore(b.packed());
    assert_eq!(peer.choose(IDLE, 1, 30000, 2000., 0), TURN + 7);
    peer.observe(TURN + 7);
    peer.observe(143);
    peer.observe(IDLE);
    peer.finish_health(1, 30000);
    assert_eq!(peer.choose(IDLE, 1, 30000, 2000., 0), 144);
}

#[test]
fn classic_owners_resume_at_every_slot_and_never_inherit_a_volley() {
    for slot in (0..=255).filter(|&v| v == 0 || valid(v)) {
        for phase in 0..=2 {
            for last in [
                0, 129, 130, 131, 132, 134, 135, 136, 137, 138, 139, 140, 141, 142, 143, 144, 145,
                146, 147, 148, 154, 156, 158,
            ] {
                let owner = Brain {
                    seed: 0x5aa5,
                    active: slot,
                    last,
                    phase,
                    opened: slot != 0,
                    ..Brain::classic()
                };
                for mut peer in [Brain::new(false), Brain::new(true), Brain::classic()] {
                    peer.restore(owner.packed());
                    assert!(peer.is_classic() && !peer.enhanced());
                    assert_eq!(peer.packed(), owner.packed());
                    assert_eq!(peer.last, last);
                    assert_eq!(peer.volley, 0);
                    assert_eq!(peer.health_due(1, 30000), phase < 2);
                    assert_eq!(
                        peer.choose(slot, 22921, 30000, 2600., -358),
                        owner.choose(slot, 22921, 30000, 2600., -358)
                    );
                    peer.restore(Brain::new(false).packed());
                    assert!(!peer.is_classic() && !peer.enhanced());
                }
            }
        }
    }
}

#[test]
fn aliases_and_casts_cannot_turn_the_hd_table_into_classic() {
    let mut b = Brain::classic();
    for history in [0, 5, 21, 22, 23, 24, 25, 27, 29] {
        let word = Brain::new(false).packed() | (history << 24);
        b.restore(word);
        assert!(!b.is_classic() && !b.enhanced());
        assert_eq!(b.last, 0);
    }
    for (first, last) in [(156, 156), (157, 156), (158, 158), (159, 158)] {
        let mut owner = Brain::classic();
        owner.observe_seeded(OPENER, 89);
        owner.observe(first);
        owner.observe(HEALTH);
        owner.observe(IDLE);
        b.restore(owner.packed());
        assert!(b.is_classic());
        assert_eq!(b.last, last);
        assert_eq!(b.phase, 1);
    }
}

#[test]
fn returning_hunter_does_not_reset_an_hd_jump_or_bypass_a_health_request() {
    for mut b in [Brain::new(false), Brain::new(true), Brain::classic()] {
        b.observe_seeded(OPENER, 4732);
        b.observe(IDLE);
        for slot in home::TURN..home::JUMP {
            let mut owner = b;
            owner.observe(slot);
            let mut heir = Brain::default();
            heir.restore(owner.packed());
            let custom = owner.enhanced() || owner.is_classic();
            for ready in [owner, heir] {
                for present in [false, true] {
                    let next = if custom && present { IDLE } else { home::JUMP };
                    assert_eq!(ready.resume_home(slot, 15000, 30000, present), next);
                    assert_eq!(ready.resume_home(slot, 14999, 30000, present), HEALTH);
                    assert_eq!(ready.resume_home(slot, 0, 30000, present), IDLE);
                    assert_eq!(ready.packed(), owner.packed());
                }
            }
        }
    }
}
