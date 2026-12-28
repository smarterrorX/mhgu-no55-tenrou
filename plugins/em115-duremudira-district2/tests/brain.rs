//! Compile with rustc --edition=2024 --test tests/brain.rs.
//! Use the emitted selector, with an optional independent EMD byte check.
#![allow(dead_code)]
#[path = "../src/brain.rs"]
mod brain;
use brain::*;
use std::{fs, path::Path, sync::LazyLock};

mod port {
    use super::*;
    pub const RAGE_SPEED: f32 = 1.05;
    pub const BONUS_SPEED: f32 = 0.1;
    pub const BONUS_COUNT: u8 = 4;
    pub const BONUS_EVERY: u8 = 10;
    pub const ICE_HP: i32 = 15_000;
    pub const REAR_CHECK: f32 = 1600.;
    pub const WALL_CHANCES: [u8; 2] = [35, 15];
    pub const DISTANCES: [f32; 4] = [300., 700., 2500., 5000.];

    pub static SELECTOR: LazyLock<[[[u8; 32]; 5]; 8]> = LazyLock::new(|| {
        let provided = std::env::var_os("D2_BINDINGS");
        let local = Path::new(file!())
            .parent()
            .unwrap()
            .join("../target/assets/bindings.rs");
        let generated = fs::read_to_string(provided.as_deref().map(Path::new).unwrap_or(&local))
            .expect("build em145 assets first or set D2_BINDINGS");
        let table = generated
            .split_once("pub const SELECTOR:")
            .unwrap()
            .1
            .split_once('=')
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        let numbers: Vec<u8> = table
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().unwrap())
            .collect();
        assert_eq!(numbers.len(), 8 * 5 * 32);
        let mut rows = [[[0; 32]; 5]; 8];
        for (band, src) in rows.iter_mut().flatten().zip(numbers.chunks_exact(32)) {
            band.copy_from_slice(src);
        }
        rows
    });
}

fn input(slot: u8, hp: i32) -> Input {
    Input {
        slot,
        hp,
        max_hp: 30_000,
        distance: 500.,
        yaw: 0,
        rear_blocked: false,
        ranged: false,
        target: true,
    }
}

fn sample(seed: u16, stage: u8, tier: u8, boosted: bool) -> Brain {
    Brain::restore(
        0x1000_0000
            | u32::from(seed)
            | (u32::from(stage) << 16)
            | (u32::from(tier) << 18)
            | (u32::from(boosted) << 24),
    )
    .unwrap()
}

#[test]
fn exact_selector_and_macro_dispatch() {
    // Exercise all 1,280 cells with a heading that admits their first macro.
    let mut seen = [false; 34];
    for (family, rows) in port::SELECTOR.iter().enumerate() {
        let stage = (family as u8 / 2).min(2);
        let hp = [30_000, 20_000, 10_000][usize::from(stage)];
        for (band, cols) in rows.iter().enumerate() {
            for (index, &id) in cols.iter().enumerate() {
                let tier = if family >= 6 { 3 } else { 1 };
                let mut b = sample(index as u16 + 32, stage, tier, family % 2 == 1);
                b.set_home_distance(1001.);
                let mut obs = input(IDLE, hp);
                obs.distance = [300., 700., 2500., 5000., 5001.][band];
                obs.yaw = if matches!(id, 3 | 17) { 16384 } else { 0 };
                let slot = b.choose(obs);
                assert!(valid(slot));
                let pending = turning(slot);
                assert_eq!(
                    pending,
                    matches!(id,4|6|7|9..=13|16|19|21..=23|25|27|30..=32)
                );
                let result = if pending {
                    b.observe(slot, 1);
                    b.choose(Input { slot, ..obs })
                } else {
                    slot
                };
                let expected = match id {
                    4 => ICE_OPTIONAL,
                    25 if stage == 2 && tier != 3 => 158,
                    _ => 152 + id,
                };
                assert_eq!(result, expected, "family={family} band={band} draw={index}");
                assert!(!clips(result).is_empty());
                seen[usize::from(id)] = true;
            }
        }
    }
    for (id, active) in seen.into_iter().enumerate() {
        assert_eq!(active, !matches!(id, 0 | 5 | 8 | 14 | 18 | 20 | 26 | 29));
    }
}

#[test]
fn identities_and_seed_extremes() {
    let mut brain = Brain::default();
    assert_eq!(brain.packed(), 0);
    let mut obs = input(IDLE, 30_000);
    assert_eq!(brain.choose(obs), OPENER);
    obs.target = false;
    assert_eq!(brain.choose(obs), IDLE);
    for seed in [0, 1, 65362, 65363, 65535] {
        brain = Brain::default();
        brain.observe(OPENER, seed);
        assert!(brain.opened() && brain.charged());
        assert_eq!(
            Brain::restore(brain.packed()).unwrap().packed(),
            brain.packed()
        );
        brain.progress(93, 373.99);
        assert!(brain.charged());
        brain.progress(93, 374.);
        brain.progress(93, 374.);
        assert_eq!(brain.charge(), 0);
    }
    for word in [
        1,
        0x1000_0000,
        0x1003_0001,
        0x10b0_0001,
        0x1500_0001,
        0x3000_0001,
        0x1000_ffff,
    ] {
        assert!(Brain::restore(word).is_none());
    }
}

#[test]
fn health_crossings_do_not_skip_the_centre_or_delayed_forms() {
    let mut b = sample(72, 0, 0, false);
    let t = b.choose(input(IDLE, 20_000));
    assert!(!matches!(b.choose(input(IDLE, 20_001)), 139..=141));
    assert_eq!(clips(t), &[7]);
    for (slot, next, phase) in [
        (t, FIRST_JUMP, 0),
        (FIRST_JUMP, FIRST_WAIT, 0),
        (FIRST_WAIT, FIRST_ROAR, 0),
        (FIRST_ROAR, COLLAPSE, 1),
        (COLLAPSE, SUSPEND, 1),
        (SUSPEND, STORM, 1),
        (STORM, ASCENT, 1),
        (ASCENT, DESCENT, 1),
        (DESCENT, LAND, 2),
        (LAND, AWAKEN, 2),
        (AWAKEN, IDLE, 2),
    ] {
        b.observe(slot, 0);
        assert_eq!(b.phase(), phase);
        if slot == STORM {
            b.progress(0, 459.9);
            assert!(!b.charged());
            b.progress(0, 460.);
            assert!(b.charged());
        }
        let request = Input {
            target: false,
            ..input(slot, 10_000)
        };
        let word = b.packed();
        assert_eq!(b.choose(request), next);
        assert_eq!(b.packed(), word);
        b = Brain::restore(word).unwrap();
        assert_eq!(b.choose(request), next);
    }
    assert_eq!(clips(COLLAPSE), &[68]);
    assert!(protected(COLLAPSE));
    assert_eq!(b.choose(input(IDLE, 0)), IDLE);
    assert_eq!(
        b.choose(Input {
            max_hp: 0,
            ..input(IDLE, 200)
        }),
        IDLE
    );
    assert_ne!(
        sample(72, 1, 0, false).choose(input(IDLE, 10_001)),
        COLLAPSE
    );
    let scaled = Input {
        max_hp: 60_000,
        ..input(IDLE, 40_000)
    };
    assert_eq!(sample(72, 0, 0, false).choose(scaled), t);
}

#[test]
fn charge_cycle_is_separate_from_the_hp_route() {
    let mut b = sample(91, 1, 0, false);
    b.observe(ICE_OPTIONAL, 0);
    assert_eq!(b.choose(input(IDLE, 15_000)), ICE_PREP);
    b.observe(ICE_PREP, 0);
    assert_ne!(b.choose(input(IDLE, 15_000)), ICE_PREP);
    for _ in 0..8 {
        b.observe(161, 0);
    }
    let turn = b.choose(input(IDLE, 15_000));
    assert_eq!(turn, 150);
    b.observe(turn, 0);
    let restore = b.choose(input(turn, 15_000));
    assert_eq!(clips(restore), &[106, 108]);
    b.observe(restore, 0);
    assert_eq!(b.charge(), 4);
    for count in 0..=4 {
        assert_eq!(b.speed(IDLE), if count == 4 { 1.05 } else { 1.05 + 0.1 });
        if count < 4 {
            b.observe(161, 0);
        }
    }
    for expected in [5, 6] {
        for _ in 0..6 {
            b.observe(161, 0);
        }
        b.observe(restore, 0);
        assert_eq!(b.charge(), expected);
    }
    assert_eq!(clips(b.choose(input(turn, 15_000))), &[93]);
    let mut final_stage = sample(19, 2, 0, false);
    let replacement = final_stage.choose(input(turn, 8000));
    assert_eq!(clips(replacement), &[136]);
    final_stage.observe(replacement, 1);
    final_stage.progress(136, 257.);
    assert!(!final_stage.charged());
    final_stage.progress(136, 258.);
    assert!(final_stage.charged());
}

#[test]
fn selector_rejections_cannot_spin_or_move_rng() {
    let mut b = sample(32, 0, 0, false);
    for (yaw, distance) in [
        (0, 0.),
        (5460, 301.),
        (10923, 701.),
        (16384, 2501.),
        (-16384, 5001.),
    ] {
        let obs = Input {
            yaw,
            distance,
            ..input(IDLE, 30_000)
        };
        let before = b.packed();
        let slot = b.choose(obs);
        assert_eq!(slot, b.choose(obs));
        assert_eq!(before, b.packed());
        assert!(valid(slot));
    }
    for d in [f32::NAN, f32::INFINITY, -0.01] {
        assert_eq!(
            b.choose(Input {
                distance: d,
                ..input(IDLE, 30000)
            }),
            IDLE
        );
    }
    b.set_home_distance(1000.);
    assert_eq!(
        b.choose(Input {
            target: false,
            ..input(IDLE, 30000)
        }),
        IDLE
    );
    b.set_home_distance(1001.);
    for (yaw, clip) in [(10923, 7), (10924, 105), (-10924, 104)] {
        let slot = b.choose(Input {
            target: false,
            yaw,
            ..input(IDLE, 30000)
        });
        assert!(home(slot) && turning(slot));
        assert_eq!(clips(slot), &[clip]);
        assert_eq!(
            b.choose(Input {
                target: false,
                ..input(slot, 30000)
            }),
            HOME_JUMP
        );
    }
}

#[test]
fn wall_callback_has_two_narrow_overrides() {
    // 225 is the 1:1 turn for macro 25. The alternatives depend on both
    // distance and terrain; on a fresh controller they use the same seed.
    let mut branches = [0; 3];
    for seed in 1..=512 {
        let b = sample(seed, 2, 3, false);
        let at = Input {
            distance: 1600.,
            rear_blocked: true,
            ..input(225, 9000)
        };
        let slot = b.choose(at);
        assert_eq!(Brain::restore(b.packed()).unwrap().choose(at), slot);
        branches[match clips(slot) {
            [82] => 0,
            [137] => 1,
            [135] => 2,
            _ => panic!(),
        }] += 1;
        for off in [
            Input {
                distance: 1600.1,
                ..at
            },
            Input {
                rear_blocked: false,
                ..at
            },
        ] {
            assert_eq!(clips(b.choose(off)), &[135]);
        }
    }
    assert!(branches.into_iter().all(|n| n > 0));
    assert_eq!(
        clips(sample(7, 2, 0, false).choose(input(225, 9000))),
        &[96]
    );
}

#[test]
fn timed_waits_have_exact_exit_edges() {
    for slot in [SUSPEND, STORM, ASCENT] {
        let hold = f32::from(hold_frames(slot));
        assert!(clips(slot).is_empty());
        assert!(!ready(slot, true, hold - 0.25, false));
        assert!(ready(slot, false, hold, false));
    }
    for slot in [AIR_WAIT, FIRST_WAIT, ICE_PREP, ICE_OPTIONAL] {
        let hold = f32::from(hold_frames(slot));
        assert!(!ready(slot, true, hold - 1., false));
        assert!(!ready(slot, false, hold, false));
        assert!(ready(slot, true, hold, false));
    }
    for slot in [DESCENT, ICE_DIVE] {
        assert!(!ready(slot, true, 301., false));
        assert!(ready(slot, true, 302., false));
        assert!(ready(slot, false, 68., true));
        assert!(!ready(slot, true, f32::NAN, true));
    }
    for slot in 0..=255 {
        assert_eq!(valid(slot), (128..=254).contains(&slot));
        if valid(slot) {
            assert!(clips(slot).len() <= if slot == capture::MISS { 4 } else { 3 });
            assert_eq!(
                clips(slot).is_empty(),
                matches!(slot, SUSPEND | STORM | ASCENT)
            );
        }
    }
}

#[test]
fn ground_contact_uses_the_source_recurrence() {
    assert_eq!(descent_height(0.), 6000.);
    assert_eq!(descent_height(f32::NAN), 6000.);
    assert!(descent_height(66.) > 100.);
    assert!((descent_height(68.) - 80.48).abs() < 0.02);
    assert_eq!(descent_height(300.), 0.);
    assert_eq!(rise_fraction(0.), 0.);
    assert_eq!(rise_fraction(56.), 1.);
    for k in 0..150 {
        let at = (k * 2) as f32;
        let y = descent_height(at);
        let next = descent_height(at + 2.);
        assert!(next <= y);
        assert!((descent_height(at + 1.) - (y + next) * 0.5).abs() < 0.001);
    }
}

#[test]
fn authored_yaw_is_partition_independent() {
    for (clip, total) in [
        (82, 38229),
        (87, -16384),
        (94, 32768),
        (96, 65536),
        (100, 32768),
        (101, 16384),
        (113, 32768),
        (125, -32768),
        (140, 70997),
    ] {
        assert_eq!(spin_delta(clip, 0., 500.), total);
        let actual: i32 = (0..1000)
            .map(|i| spin_delta(clip, i as f32 / 2., (i + 1) as f32 / 2.))
            .sum();
        assert_eq!(actual, total);
        assert_eq!(spin_delta(clip, 100., 99.), 0);
    }
    assert_eq!(turn_window(7), Some((0., 40.)));
    assert_eq!(turn_window(104), Some((2., 46.)));
    assert_eq!(turn_window(105), Some((2., 46.)));
    assert_eq!(turn_window(140), None);
    assert_eq!(turn_limit(164), 0);
}

// Macro rejection uses the next physical column; it cannot redraw an
// unrelated random word or spend a second charge on a failed request.
#[test]
fn rejected_headings_and_distance_ties() {
    let health = 30_000;
    // 200/base band A starts with five copies of 3, then 9.
    let b = sample(32, 0, 0, false);
    let obs = Input {
        distance: 300.,
        yaw: 16384,
        ..input(IDLE, health)
    };
    assert_eq!(clips(b.choose(obs)), &[91]);
    let rejected = b.choose(Input { yaw: 16383, ..obs });
    assert!(turning(rejected));
    assert_eq!(
        clips(b.choose(Input {
            slot: rejected,
            ..obs
        })),
        &[97]
    );
    assert_eq!(b.choose(Input { yaw: -16384, ..obs }), b.choose(obs));
    let b = sample(35, 0, 0, false);
    // 200/base band C begins with four entries of 2 and three of 3.
    // When both fail (60..90 degrees), macro 6 must be used.
    let exact = Input {
        distance: 2500.,
        yaw: 10922,
        ..obs
    };
    assert_eq!(clips(b.choose(exact)), &[90]);
    let a = b.choose(Input {
        yaw: 10923,
        ..exact
    });
    assert!(turning(a));
    assert_eq!(clips(b.choose(Input { slot: a, ..exact })), &[96]);
    // A position on the upper boundary remains in its lower band.
    for (k, &end) in port::DISTANCES.iter().enumerate() {
        let mut distinct = false;
        for col in 0..32 {
            let b = sample(32 + col, 0, 0, false);
            let at = |distance| {
                b.choose(Input {
                    distance,
                    yaw: 0,
                    ..obs
                })
            };
            assert_eq!(at(end - 0.25), at(end));
            distinct |= at(end) != at(end + 0.25);
        }
        assert!(distinct, "distinct samples across band {k}");
    }
}

#[test]
fn no_effect_on_out_of_range_input_or_unchanged_time() {
    let b = sample(24, 2, 3, false);
    for bad in [0, 126, 127, 255] {
        assert!(!valid(bad));
        assert_eq!(clips(bad), &[]);
        assert!(!ready(bad, true, 99., true));
        assert_eq!(b.choose(input(bad, 8000)), IDLE);
    }
    assert_eq!(spin_delta(96, 120., 120.), 0);
    assert_eq!(spin_delta(96, f32::NAN, 120.), 0);
    assert_eq!(spin_delta(96, 120., f32::INFINITY), 0);
    assert!(!ready(IDLE, true, 0., false));
    assert!(ready(IDLE, false, 2., false));
    assert_eq!(b.speed(COLLAPSE), 1.05);
}

#[test]
fn map_point_replaces_the_hunter_direction_only_for_home_turns() {
    for start in [139, 143, 147, 150] {
        for offset in 0..3 {
            let slot = start + offset;
            for (yaw, expected) in [(0, 7), (10923, 7), (-10924, 104), (10924, 105)] {
                let facing = face_home(slot, yaw);
                assert!(home(facing) && turning(facing));
                assert_eq!(clips(facing), &[expected]);
                assert_eq!(face_home(facing, yaw), facing);
            }
        }
    }
    for unchanged in [FIRST_JUMP, HOME_JUMP, OPENER, 189, 209, 240, ICE_OPTIONAL] {
        assert_eq!(face_home(unchanged, -24000), unchanged);
    }
}

#[test]
fn turn_debt_and_segment_caps_are_not_interchangeable() {
    for (slot, clip, start, end, full) in [
        (189, 7, 0., 40., 7200),
        (190, 104, 2., 46., -22000),
        (191, 105, 2., 46., 20000),
        (153, 89, 128., 172., i16::MIN),
        (163, 99, 76., 106., i16::MIN),
        (163, 123, 30., 52., i16::MIN),
        (163, 124, 30., 64., i16::MIN),
    ] {
        for dt in [0.25, 1., 1.05, 1.15, 2., 3.5] {
            let mut at = 0.;
            let mut debt = full;
            while at < end {
                let step = turn_step(slot, clip, at, debt, dt);
                if at + dt <= start {
                    assert_eq!(step, 0);
                }
                assert!(step <= debt.unsigned_abs());
                let rest = i32::from(debt.unsigned_abs() - step);
                debt = (rest * i32::from(full.signum())) as i16;
                at += dt;
            }
            assert_eq!(debt, 0, "slot={slot} clip={clip} dt={dt}");
            assert_eq!(turn_step(slot, clip, end, full, dt), 0);
        }
    }
    assert_eq!(turn_step(189, 7, 0., 2000, 2.), 100);
    assert_eq!(turn_step(189, 7, 39., 100, 2.), 100);
    assert_eq!(turn_step(190, 104, 1.5, -22000, 1.), 250);
    assert_eq!(turn_step(163, 99, 76., -32000, 2.), 2185);
    assert_eq!(turn_step(163, 123, 30., -32000, 2.), 2979);
    assert_eq!(turn_step(163, 124, 30., -32000, 2.), 1928);
    for dt in [0., -1., f32::NAN, f32::INFINITY] {
        assert_eq!(turn_step(189, 7, 1., 7000, dt), 0)
    }
    // A charging prelude also uses MOT 7 but has no 1:1 target turn.
    assert_eq!(turn_step(185, 7, 1., 7000, 1.), 0);
    assert_eq!(turn_step(163, 89, 129., 7000, 1.), 0);
    assert_eq!(turn_step(153, 107, 129., 7000, 1.), 0);
}

#[path = "../src/network/wire.rs"]
mod action_wire;

#[test]
fn admission_does_not_restart_the_waiting_motion() {
    assert_eq!(SKY_WAIT, 11);
    assert_eq!(clips(OPENER), &[120, 93]);
    assert!(!admitted(63., false, 10., 3000.));
    assert!(admitted(64., false, 10., 3000.));
    assert!(!admitted(64., true, 1799., 3001.));
    assert!(admitted(64., true, 1800., 3001.));
    assert!(admitted(64., false, 1., 1200.));
}

#[test]
fn transition_packets_distinguish_entry_from_continuation() {
    for (slot, phase) in [(FIRST_ROAR, 0), (DESCENT, 1)] {
        let mut b = sample(345, phase, 0, false);
        let old = b;
        assert!(b.accepts(slot, true, true, false));
        assert!(!b.accepts(slot, true, false, false));
        b.observe(slot, 0);
        assert_eq!(b.phase(), phase + 1);
        assert!(!b.accepts(slot, true, true, false));
        assert!(b.accepts(slot, true, false, false));
        assert!(!b.sync_sample(old));
        assert_eq!(b.phase(), phase + 1);
    }
    assert!(!Brain::default().accepts(OPENER, false, true, false));
    assert!(!sample(1, 0, 3, false).accepts(OPENER, true, true, true));
    assert!(!sample(1, 0, 3, false).accepts(187, true, true, true));
}

#[test]
fn discharge_uses_local_charge_through_both_contacts() {
    use action_wire::{Frame, Pose, Receiver, Sender};

    let mut cases = vec![(OPENER, Brain::default())];
    for (phase, hp) in [(0, 30_000), (1, 19_000), (2, 9000)] {
        let mut b = sample(234, phase, 3, false);
        for _ in 0..10 {
            b.observe(155, 0);
        }
        let turn = b.choose(input(IDLE, hp));
        assert_eq!(turn, 150);
        b.observe(turn, 0);
        let slot = b.choose(input(turn, hp));
        assert_eq!(slot, 187);
        assert!(!b.accepts(slot, true, true, false));
        cases.push((slot, b));
    }
    for (slot, mut owner) in cases {
        let packet = |b: Brain| Frame {
            slot,
            target: Some(2),
            opened: b.opened(),
            brain: b.packed(),
            yaw: 5,
            aim: 33,
        };
        let valid = |f: Frame, entry| {
            Brain::restore(f.brain)
                .is_some_and(|b| b.accepts(f.slot, f.opened, entry, f.target.is_some()))
        };
        let mut tx = Sender::default();
        let mut rx = Receiver::default();
        let (words, _) = tx.send(packet(owner), true, None).unwrap();
        let (pre, _) = rx.accept(0, slot, true, words, |f| valid(f, true)).unwrap();
        let mut peer = Brain::restore(pre.brain).unwrap();
        owner.observe(slot, 12);
        peer.observe(slot, 12);
        let early = owner;
        owner.progress(93, 374.);
        assert!(!owner.charged());
        let pose = action_wire::paired(slot).then_some(Pose {
            elapsed: 500.,
            position: [-114., 0., -257.],
        });
        let (header, body) = tx.send(packet(owner), false, pose).unwrap();
        let mut pair = rx.accept(0, slot, false, header, |f| valid(f, false));
        if let Some(p) = body {
            assert!(pair.is_none());
            pair = rx.accept(0, slot, false, p, |f| valid(f, false));
        }
        let (frame, _) = pair.unwrap();
        assert!(peer.sync_sample(Brain::restore(frame.brain).unwrap()));
        for stamp in [274., 374.] {
            assert!(peer.charged());
            peer.progress(93, stamp);
        }
        assert!(!peer.charged());
        assert!(peer.sync_sample(early));
        assert!(!peer.charged());
        assert_eq!(peer.packed(), owner.packed());
    }
}

#[test]
fn macro_fourteen_tail_uses_real_turns_and_no_extra_draw() {
    for (phase, hp, tier, trigger) in [(0, 30_000, 0, 166), (1, 19_000, 3, 187), (2, 9000, 0, 178)]
    {
        let mut b = sample(19, phase, tier, false);
        for _ in 0..10 {
            b.observe(155, 0);
        }
        let turn = b.choose(input(IDLE, hp));
        assert_eq!(turn, 150);
        b.observe(turn, 0);
        assert_eq!(b.choose(input(turn, hp)), trigger);
        b.observe(trigger, 0);
        match trigger {
            187 => b.progress(93, 374.),
            178 => b.progress(136, 258.),
            _ => {}
        }
        for (yaw, expected) in [(0, 244), (-12000, 245), (12000, 246)] {
            let before = b.packed();
            assert_eq!(
                b.choose(Input {
                    yaw,
                    ..input(trigger, hp)
                }),
                expected
            );
            assert_eq!(before, b.packed());
            assert!(b.accepts(expected, true, true, true));
        }
        assert_eq!(
            b.choose(Input {
                target: false,
                ..input(trigger, hp)
            }),
            IDLE
        );
        let path: &[u8] = if phase == 0 {
            &[244, 248, 252, 254]
        } else {
            &[244, 248, 250, 252, 254]
        };
        let mut slot = trigger;
        for &next in path {
            let obs = input(slot, hp);
            assert_eq!(b.choose(obs), next);
            assert!(capture::follows(slot, next, phase));
            assert!(b.accepts(next, true, true, true));
            if next != capture::MISS {
                assert!(!b.accepts(next, true, true, false));
            }
            b.observe(next, 0);
            assert!(b.accepts(next, true, false, true));
            assert_eq!((b.packed() >> 20) & 15, 1);
            assert_eq!((b.packed() >> 24) & 7, 3);
            slot = next;
        }
        assert_eq!(b.choose(input(slot, hp)), IDLE);
    }
    assert_eq!(capture::retry(244, 0, i16::MIN), Some(247));
    assert_eq!(capture::retry(245, 0, 0), Some(248));
    assert_eq!(capture::retry(247, 1, -1), Some(249));
    assert_eq!(capture::retry(247, 0, -1), Some(251));
    assert_eq!(capture::retry(249, 2, 1), Some(252));
    assert!(!capture::follows(247, 249, 0));
    assert!(!capture::follows(247, 251, 1));
    assert!(!capture::follows(244, 254, 1));
    assert!(!capture::follows(129, 244, 0));
    assert!(!capture::follows(254, 253, 0));
    assert_eq!(sample(1, 0, 0, false).choose(input(OPENER, 30000)), IDLE);
    for slot in 244..=252 {
        assert!(capture::follows(slot, 253, 1));
        assert!(protected(slot));
        assert_eq!(clips(slot).last(), Some(&109));
    }
    assert_eq!(clips(253), &[113]);
    assert_eq!(clips(254), &[110, 129, 130, 70]);
}

#[test]
fn marker_clock_is_not_action_time_or_motion_speed() {
    for (slot, clip, limit) in [(244, 109, 60.), (251, 109, 60.), (254, 129, 240.)] {
        let mut owner = capture::Clock::default();
        let mut peer = capture::Clock::default();
        owner.start(slot, 95, 10.);
        assert!(!owner.expired(slot, 240.));
        owner.start(slot, clip, 140.);
        let encoded = owner.report(slot, 160.);
        assert!(encoded >= 8192.);
        assert!(peer.correct(slot, encoded, 100.).is_none());
        assert!(!peer.expired(slot, 100.));
        peer.start(slot, clip, 110.);
        assert!(!peer.expired(slot, 90. + limit - 0.25));
        assert!(peer.expired(slot, 90. + limit));
        assert!(peer.correct(slot, 130., 110.).is_none());
        let now = peer.correct(slot, owner.report(slot, 175.), 120.).unwrap();
        assert_eq!(now, 125.);
        assert!(peer.correct(slot, encoded, now).is_none());
        assert_eq!(peer.poll(slot, clip, 2., now), clip == 109);
        assert!(!peer.poll(slot, clip, 1.99, now));
        assert!(!peer.poll(slot, clip, 30., 151.));
        assert!(!peer.poll(slot, 95, 60., now));
        assert!(!capture::valid_time(slot, 1024.));
    }
    assert_eq!(capture::forward(111, 0., 60., 1.), 1408.);
    assert_eq!(capture::forward(112, 0., 16., 1.), 0.);
    assert_eq!(capture::forward(113, 0., 128., 1.), 1900.);
    assert_eq!(capture::forward(113, 130., 110., 1.), 0.);
    assert_eq!(turn_step(247, 111, 16., i16::MIN, 44.), 32768);
    assert_eq!(turn_step(248, 112, 60., 1234, 2.), 0);
}

#[test]
fn gunner_pressure_only_changes_a_subset_of_open_far_decisions() {
    let mut changes = 0;
    for seed in 256..512 {
        let b = sample(seed, 0, 1, false);
        for distance in [300., 2500., 2501., 5100.] {
            let obs = Input {
                distance,
                ..input(IDLE, 30_000)
            };
            let ranged = Input {
                ranged: true,
                ..obs
            };
            let normal = b.choose(obs);
            let split = b.choose(ranged);
            if normal != split {
                assert!(distance > 2500. && (seed >> 5) & 7 == 1);
                assert!(valid(split));
                changes += 1;
            }
            let interrupt = Input { hp: 19_000, ..obs };
            assert_eq!(
                b.choose(interrupt),
                b.choose(Input {
                    ranged: true,
                    ..interrupt
                })
            );
        }
    }
    assert!((1..=64).contains(&changes));
}

#[test]
fn ice_volley_uses_only_the_late_window_and_frozen_heading() {
    assert_eq!(AIR_WAIT, 162);
    assert_eq!(clips(AIR_WAIT), &[98]);
    assert_eq!(turn_window(98), Some((188., 240.)));
    assert_eq!(turn_limit(AIR_WAIT), 91);
    let cap = |start, end| turn_interval(AIR_WAIT, 98, start, end, 12000, 1.);
    assert_eq!(cap(187.5, 188.), 0);
    assert_eq!(cap(187.5, 188.5), 23);
    assert_eq!(cap(188., 189.), 46);
    assert_eq!(cap(189., 190.), 45);
    assert_eq!(cap(239.5, 240.5), 23);
    assert_eq!(cap(240., 242.), 0);
    assert_eq!(cap(199., 199.), 0);
    assert_eq!(cap(199., 198.), 0);
    assert_eq!(cap(188., f32::NAN), 0);
    assert_eq!(turn_step(AIR_FINISH, 98, 188., 200, 2.), 0);
    assert_eq!(turn_step(AIR_WAIT, 114, 188., 200, 2.), 0);
    for invalid in [0., -1., f32::INFINITY, f32::NAN] {
        assert_eq!(turn_interval(AIR_WAIT, 98, 188., 190., -100, invalid), 0);
    }
    for (speed, expected) in [(1., 2366), (1.05, 2253), (1.1, 2151), (1.15, 2057)] {
        let step = |a, b| turn_interval(AIR_WAIT, 98, a, b, i16::MIN, speed);
        assert_eq!(step(0., 420.), expected);
        let mut total = 0;
        for i in 0..108 {
            let at = 187. + i as f32 * 0.5;
            total += step(at, at + 0.5);
        }
        assert_eq!(total, expected);
    }
    // Same signed shortest-arc arithmetic as Angle::delta_to/step_toward.
    // On either side of zero the original lock wins, including after a
    // correction that leaves less than one simulation frame of yaw debt.
    for (start, lock, first) in [(65510u16, 40u16, 20u16), (20, 65500, 65510)] {
        let advance = |here: u16, at| {
            let delta = lock.wrapping_sub(here) as i16;
            let limit = i32::from(turn_interval(AIR_WAIT, 98, at, at + 1., delta, 1.));
            here.wrapping_add(i32::from(delta).clamp(-limit, limit) as u16)
        };
        assert_eq!(advance(start, 188.), first);
        assert_eq!(advance(first, 189.), lock);
        assert_eq!(advance(lock, 190.), lock);
    }
}

#[test]
fn fixed_air_finish_needs_no_wall_query() {
    assert!(!needs_rear_probe(AIR_WAIT, 0.));
    assert!(!needs_rear_probe(IDLE, 1500.));
    let eligible: Vec<_> = (128..=254)
        .filter(|&slot| needs_rear_probe(slot, 1600.))
        .collect();
    assert_eq!(eligible.len(), 9);
    for slot in eligible {
        assert!(needs_rear_probe(slot, 0.));
        assert!(!needs_rear_probe(slot, 1600.1));
        assert!(!needs_rear_probe(slot, f32::NAN));
    }
}
