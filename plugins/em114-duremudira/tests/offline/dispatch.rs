//! Run the real MOT event dispatcher on a flat synthetic stage. No GU or audio device.
//! The fixture records requests to the engine, not drawn particles or damage.
#![allow(dead_code)]
use std::{cell::RefCell, mem};
#[path = "../../src/frost/waves.rs"]
mod waves;
use std::collections::VecDeque;

#[path = "../../src/frost/events.rs"]
mod events;
#[path = "../../src/pose.rs"]
mod pose;
#[path = "../../src/frost/terrain.rs"]
mod terrain;
use terrain::{close_rift, ground};
#[path = "../../src/timing.rs"]
mod timing;
use timing::Branch;

type Point = [f32; 3];
type Id = &'static str;
type Call = (Id, u16);
const ERUPTIONS: [Point; 36] = [[0.; 3]; 36];
macro_rules! names {
    ($($id:ident),*) => {$(const $id: Id = stringify!($id);)*}
}
#[rustfmt::skip]
names!(
    ATTACK_BACKSTEP, ATTACK_ROAR, ATTACK_TREMOR, ATTACK_ZENITH_ROAR, ATTACK_ZENITH_TREMOR,
    ATTACK_SDT_4, ATTACK_SDT_13, ATTACK_SDT_15, ATTACK_SDT_16, ATTACK_SDT_17,
    ATTACK_SDT_21, ATTACK_SDT_24, ATTACK_SDT_25, ATTACK_SDT_26, ATTACK_SDT_28, ATTACK_SDT_29,
    ATTACK_SDT_30, ATTACK_SDT_31, ATTACK_SDT_32, ATTACK_SDT_33, ATTACK_SDT_40,
    ATTACK_SDT_44, ATTACK_SDT_45, ATTACK_SDT_46, ATTACK_SDT_48, ATTACK_SDT_49, ATTACK_SDT_50,
    FX_1400_4, FX_1400_7, FX_1400_10, FX_1400_13, FX_1400_15, FX_1400_17, FX_1400_18, FX_1400_20,
    FX_1400_22, FX_1400_25, FX_1400_27, FX_1401_2, FX_1401_6, FX_1401_10, FX_1401_13,
    FX_1401_15, FX_1401_18, FX_1401_21, FX_1401_23, FX_1401_24, FX_1402_9,
    FX_1402_10, FX_1402_12, FX_1402_14, FX_1402_16, FX_1402_17, FX_1402_18,
    FX_3504_0, FX_3504_1, FX_3504_2, FX_3504_3, FX_3504_4, FX_3504_6, FX_3504_10, FX_3504_11
);

#[derive(Clone, Copy)]
struct Angle(u16);
impl Angle {
    fn from_units(yaw: u16) -> Self {
        Self(yaw)
    }
    fn units(self) -> u16 {
        self.0
    }
    fn offset(self, delta: i32) -> Self {
        Self(self.0.wrapping_add(delta as u16))
    }
    fn sin_cos(self) -> (f32, f32) {
        (f32::from(self.0) * (std::f32::consts::TAU / 65536.)).sin_cos()
    }
}
struct MonsterContext<'a>(&'a RefCell<Vec<Call>>, &'a RefCell<State>);
impl MonsterContext<'_> {
    fn record(&self, id: Id, value: u16) {
        self.0.borrow_mut().push((id, value));
    }
    fn actor_address(&self) -> u32 {
        1
    }
    fn yaw(&self) -> u16 {
        0
    }
    fn character(&self) -> &Self {
        self
    }
    fn position(&self) -> Point {
        [0., 30., 0.]
    }
    fn joint_transform(&self, id: u16) -> Option<[f32; 16]> {
        let mut m = [0.; 16];
        m[10] = 1.;
        m[12..15].copy_from_slice(&self.joint_position(id)?);
        Some(m)
    }
    fn terrain_blocks_path(&self, _: Point, _: Point) -> Option<bool> {
        Some(self.1.borrow().blocked)
    }
    fn in_active_area(&self) -> bool {
        true
    }
    fn health(&self) -> (u32, u32) {
        (1, 1)
    }
    fn motion_sample(&self) -> f32 {
        0.
    }
    fn joint_position(&self, id: u16) -> Option<Point> {
        Some([id as f32, 250., 0.])
    }
    fn world_offset(&self, p: Point) -> Point {
        p
    }
    fn floor_at(&self, p: Point) -> Option<f32> {
        assert!(matches!(p[1], 1000. | 1030. | 1250.));
        self.1.borrow().height.or(Some(30.))
    }
}
mod settings {
    pub fn current() -> bool {
        false
    }
}
mod actor {
    pub fn angle(y: f32, x: f32) -> super::Angle {
        assert_eq!((y, x), (0., 1.));
        super::Angle(0)
    }
}
mod particle {
    pub fn transform_offset(m: &[f32; 16], p: super::Point) -> super::Point {
        [m[12], m[13], p[2]]
    }
}
enum Anchor {
    World(Point, u16),
    ScaledWorld {
        position: Point,
        angles: [u16; 3],
        scale: f32,
    },
}
mod units {
    use super::*;
    pub fn stop(_: u32, _: Option<u16>) {}
    #[derive(Default)]
    pub struct Batch;
    impl Batch {
        pub fn emit(&mut self, ctx: &MonsterContext, channel: u16, fx: Id, anchor: Anchor) {
            emit(ctx, channel, fx, anchor);
        }
    }
    pub fn emit(ctx: &MonsterContext, channel: u16, fx: Id, anchor: Anchor) {
        assert_eq!(channel, 0);
        let (position, angles, scale) = match anchor {
            Anchor::World(point, yaw) => {
                assert_eq!(yaw, ctx.yaw());
                return super::emit(ctx, fx, point);
            }
            Anchor::ScaledWorld {
                position,
                angles,
                scale,
            } => (position, angles, scale),
        };
        match fx {
            FX_1400_22 => {
                assert_eq!(position[1], 30.);
                assert_eq!(angles, [0, 32768, 0]);
                assert_eq!(scale, 1.2);
            }
            FX_3504_10 => {
                assert_eq!(angles, [0; 3]);
                assert!(matches!(scale, 0.8 | 1. | 1.2));
            }
            FX_3504_11 => {
                assert_eq!(position[1], 30.);
                assert!((position[0].hypot(position[2]) - scale * 800.).abs() < 0.01);
            }
            _ => panic!("unexpected emitter {fx}"),
        }
        ctx.record(fx, angles[1]);
    }
}
#[derive(Default)]
struct State {
    branches: VecDeque<()>,
    roar: Option<u32>,
    rift: Option<(Point, u16)>,
    blocked: bool,
    pending: VecDeque<waves::Pending>,
    height: Option<f32>,
}
fn effects<R>(ctx: &MonsterContext, body: impl FnOnce(&mut State) -> R) -> R {
    body(&mut ctx.1.borrow_mut())
}
fn joint(ctx: &MonsterContext, id: u16, _: Point) -> Option<Point> {
    ctx.joint_position(id)
}
fn floor(_: &MonsterContext, p: Point) -> Option<Point> {
    Some([p[0], 30., p[2]])
}
fn world_offset(p: Point, yaw: Angle, [x, y, z]: Point) -> Point {
    let (s, c) = yaw.sin_cos();
    [p[0] + x * c + z * s, p[1] + y, p[2] + z * c - x * s]
}
fn beam(ctx: &MonsterContext, _: u16, _: u32, kind: u8, _: u32) {
    ctx.record("beam", kind.into());
}
fn reset(ctx: &MonsterContext, _: bool) {
    ctx.record("end", 0);
}
fn contact(ctx: &MonsterContext, row: Id, p: Point, yaw: u16, scale: f32) -> Option<u32> {
    if row == ATTACK_SDT_28 {
        // Only debris contacts shrink. The matching effect remains 1.2.
        assert_eq!((p[1], scale * 400.), (30., 376.));
    } else if [ATTACK_SDT_4, ATTACK_SDT_44, ATTACK_SDT_46].contains(&row) {
        assert_eq!((p[1], scale), (30., 1.));
    }
    ctx.record(row, yaw);
    Some(1)
}
fn hit(ctx: &MonsterContext, row: Id, _: Id, _: Point) {
    ctx.record(row, 0);
}
fn impact(ctx: &MonsterContext, row: Id, _: Id, id: u16, _: Point) {
    ctx.record(row, id);
}
fn bind(ctx: &MonsterContext, fx: Id, id: u16, _: u16, _: Option<Point>) {
    ctx.record(fx, id);
}
fn fracture(ctx: &MonsterContext, fx: Id, _: Point) {
    ctx.record(fx, 0);
}
fn world(ctx: &MonsterContext, _: u16, fx: Id, _: Point, yaw: u16) {
    ctx.record(fx, yaw);
}
fn emit(ctx: &MonsterContext, fx: Id, p: Point) {
    if fx == FX_1401_24 {
        assert_eq!(p[1], 30.);
    }
    if fx.starts_with("FX_3504_") {
        assert_eq!(p, [38., if fx == FX_3504_6 { 30. } else { 250. }, 0.]);
    }
    ctx.record(fx, p[0] as u16);
}
fn wave(ctx: &MonsterContext, _: Point, yaw: Angle, _: u8) {
    ctx.record("wave", yaw.units());
}
fn lightning(ctx: &MonsterContext, branch: Branch, p: Point, yaw: Angle) {
    assert_eq!(branch.node, 1);
    assert_eq!(p[1], 30.);
    ctx.record("bolt", yaw.units());
}
fn eruption(ctx: &MonsterContext, _: Point, _: u16) {
    ctx.record("warning", 0);
}

fn replay(clip: u16) -> Vec<(u32, Call)> {
    let mut samples = events::samples(clip);
    samples.sort_unstable();
    samples.dedup();
    let trace = RefCell::new(Vec::new());
    let state = RefCell::new(State::default());
    let mut log = vec![];
    for t in samples {
        events::event(&mut MonsterContext(&trace, &state), clip, t);
        let calls = trace.take();
        assert!(!calls.is_empty(), "MOT {clip} sample {t} has no dispatch");
        log.extend(calls.into_iter().map(|call| (t, call)));
    }
    log
}

fn main() {
    for clip in 0..=180 {
        for (t, (tag, value)) in replay(clip) {
            println!("{clip} {t} {tag} {value}");
        }
    }
}

#[test]
fn body_followups_precede_mirrored_flashes_and_ground_pulses() {
    for (clip, forward, back) in [(145, 8192, 57344), (146, 57344, 8192)] {
        let log = replay(clip);
        let at = |t| {
            log.iter()
                .filter(|v| v.0 == t)
                .map(|v| v.1)
                .collect::<Vec<_>>()
        };
        assert_eq!(at(70), [(ATTACK_SDT_4, forward), (FX_1402_10, forward)]);
        assert_eq!(
            at(166),
            [
                (ATTACK_SDT_4, 0),
                (FX_1401_2, 45),
                (FX_1401_2, 49),
                (FX_1400_7, back)
            ]
        );
        for t in [172, 178, 184, 190, 196] {
            assert_eq!(at(t), [(FX_1400_7, back)]);
        }
        assert_eq!(at(180).len(), 20);
        assert_eq!(at(260), [(ATTACK_SDT_15, 44), (ATTACK_SDT_15, 48)]);
    }
}

// PC-HD 101F0790. These tick lists are independent of the production scheduler.
fn roar(start: u32, last: u32) -> Vec<(u32, Call)> {
    let mut calls = vec![(start, (ATTACK_ROAR, 0))];
    for (id, ticks) in [
        (FX_3504_0, &[0][..]),
        (FX_3504_1, &[0, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50]),
        (FX_3504_2, &[2, 8, 14, 20, 26, 32, 38, 44, 50]),
        (FX_3504_3, &[0, 8, 16, 24, 32, 40, 48]),
        (FX_3504_4, &[0, 10, 20, 30, 40]),
        (FX_3504_6, &[0, 8, 16, 24, 32, 40, 48]),
    ] {
        for &tick in ticks {
            if tick <= last {
                calls.push((start + 2 * tick, (id, 38)));
            }
        }
    }
    calls.sort_by_key(|r| r.0);
    calls
}

#[test]
fn quake_and_roar_share_no_hit_renewals() {
    for (clip, stamp) in [
        (90, 246),
        (91, 94),
        (100, 58),
        (107, 6),
        (108, 184),
        (132, 6),
        (134, 6),
        (137, 126),
        (138, 92),
    ] {
        let mut expected = vec![(stamp, (ATTACK_TREMOR, 0)), (stamp, (FX_3504_10, 0))];
        expected.extend((0..8).map(|i| (stamp, (FX_3504_11, i << 13))));
        if clip == 138 {
            expected.extend(roar(200, 53));
        }
        assert_eq!(common(clip), expected, "{clip}");
    }
    assert!(common(93).is_empty());
    assert_eq!(common(143), roar(148, 26));
}

fn common(clip: u16) -> Vec<(u32, Call)> {
    replay(clip)
        .into_iter()
        .filter(|&(_, (id, _))| {
            id.starts_with("FX_3504_") || matches!(id, ATTACK_ROAR | ATTACK_TREMOR)
        })
        .collect()
}

#[test]
fn wing_bolts_then_floor_flash_and_all_eruptions() {
    let mut expected = roar(48, 44);
    for (t, joint, heads) in [
        (176, 44, [9102, 16384, 23666]),
        (198, 48, [41870, 49152, 56434]),
    ] {
        expected.extend(heads.map(|h| (t, ("bolt", h))));
        expected.push((t, (FX_1401_24, joint)));
    }
    expected.push((410, (ATTACK_SDT_13, 0)));
    expected.extend((430..=570).step_by(4).map(|t| (t, ("warning", 0))));
    expected.extend([44, 48].map(|j| (610, (ATTACK_SDT_15, j))));
    assert_eq!(replay(147), expected);
}

#[test]
fn four_distinct_jets_and_no_empty_motion_markers() {
    let mut expected = vec![];
    for (start, end, row) in [(60, 86, 35), (118, 146, 35), (178, 212, 35), (250, 328, 41)] {
        expected.extend([(start, ("beam", row)), (end, ("end", 0))]);
    }
    assert_eq!(replay(144), expected);
    for clip in 0..=180 {
        replay(clip);
    }
}

#[test]
fn terrain_gate_and_rift_release_are_one_shot() {
    let trace = RefCell::new(Vec::new());
    let state = RefCell::new(State {
        blocked: true,
        ..Default::default()
    });
    let mut ctx = MonsterContext(&trace, &state);
    events::event(&mut ctx, 96, 136);
    assert!(trace.take().is_empty());
    events::event(&mut ctx, 140, 60);
    assert_eq!(trace.take(), [(FX_1400_22, 32768), (ATTACK_SDT_28, 32768)]);
    events::event(&mut ctx, 138, 92);
    assert_eq!(state.borrow().rift, Some(([0., 30., 0.], 0)));
    trace.take();
    close_rift(&ctx);
    close_rift(&ctx);
    assert_eq!(trace.take(), [(FX_1400_18, 0)]);
}

#[test]
fn propagation_checks_each_step_and_retains_valid_warnings() {
    let trace = RefCell::new(Vec::new());
    let state = RefCell::new(State::default());
    let mut ctx = MonsterContext(&trace, &state);
    for (kind, count, fx) in [
        (22, 5, FX_1402_18),
        (23, 4, FX_1400_22),
        (37, 3, FX_1400_7),
        (43, 3, FX_1400_4),
    ] {
        waves::wave(&ctx, [0., 30., 0.], Angle(0), kind);
        assert_eq!(trace.take().len(), usize::from(kind != 23));
        waves::advance_pending(&mut ctx, 0.);
        waves::advance_pending(&mut ctx, 1.99);
        assert!(trace.take().is_empty());
        waves::advance_pending(&mut ctx, 0.01);
        assert_eq!(trace.take().first(), Some(&(fx, 0)));
        state.borrow_mut().blocked = true;
        waves::advance_pending(&mut ctx, 2.);
        assert!(trace.take().is_empty());
        state.borrow_mut().blocked = false;
        waves::advance_pending(&mut ctx, (count - 2) as f32 * 2.);
        assert_eq!(trace.take().iter().filter(|x| x.0 == fx).count(), count - 2);
        state.borrow_mut().blocked = true;
        waves::advance_pending(&mut ctx, 36.);
        assert_eq!(
            trace.take().iter().filter(|x| x.0 == ATTACK_SDT_21).count(),
            if kind == 22 { count } else { 0 }
        );
        assert!(state.borrow().pending.is_empty());
        state.borrow_mut().blocked = false;
    }
}

#[test]
fn terrain_height_and_fuse_crossings() {
    let trace = RefCell::new(Vec::new());
    let state = RefCell::new(State::default());
    let mut ctx = MonsterContext(&trace, &state);
    for (height, ok) in [
        (-1000., false),
        (-999.75, true),
        (30., true),
        (30.125, false),
    ] {
        state.borrow_mut().height = Some(height);
        assert_eq!(terrain::reachable(&ctx, [0.; 3]).is_some(), ok);
    }
    state.borrow_mut().height = None;
    waves::wave(&ctx, [0., 30., 0.], Angle(0), 22);
    waves::advance_pending(&mut ctx, 37.5);
    let log = trace.take();
    assert_eq!(&log[..6], &[(FX_1402_18, 0); 6]);
    assert_eq!(log.iter().filter(|x| x.0 == FX_1402_18).count(), 6);
    assert_eq!(log.iter().filter(|x| x.0 == ATTACK_SDT_21).count(), 1);
    waves::advance_pending(&mut ctx, 0.5);
    assert_eq!(trace.take(), [(FX_1402_14, 0), (ATTACK_SDT_21, 0)]);
    waves::advance_pending(&mut ctx, 9.);
    assert_eq!(trace.take().len(), 8);
    assert!(state.borrow().pending.is_empty());
}
