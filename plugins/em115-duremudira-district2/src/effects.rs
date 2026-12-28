//! District II. Keep PAC marker time independent of GU's 60 Hz scene clock.
//! This module submits audiovisual requests only, never hit tests or damage.
mod calls;
mod ledger;
mod plume;
mod timing;
mod units;
pub use ledger::Follow;
pub use plume::{puff, stop_puffs};
use timing::at;
pub use units::end;

use crate::{brain, port, with_state};
use alloc::vec::Vec;
use mhfz_sdk::sound::{MonsterAudio, MonsterCall};
use mhgu_sdk::{
    monster::context::MonsterContext,
    particle::{self, Anchor},
    sound::Bank,
};

static BASE: Bank = Bank::new(port::SOUND_BASE);
static PLUS: Bank = Bank::new(port::SOUND_PLUS);

#[derive(Default)]
pub(crate) struct Effects {
    audio: MonsterAudio,
    shadow: Option<ledger::Ticket>,
    visible: bool,
    entered: bool,
    clock: timing::Ambient,
}

pub fn preload() {
    units::ready();
    // The last actor releases these references; PEL handles live for one batch.
    unsafe {
        BASE.preload();
        PLUS.preload();
        plume::COMMON.preload();
    }
}

fn play(ctx: &MonsterContext<'_>, call: MonsterCall, cue: u8, position: [f32; 3]) {
    if !position.into_iter().all(f32::is_finite) {
        return;
    }
    // 114DCED0 tags a base or explicit program call. An inherited extra-bank
    // event reuses the most recent tags for this cue on this spawn only.
    let key = with_state(ctx, |s| s.effects.audio.request(call, cue));
    let bank = if call == MonsterCall::Base {
        &BASE
    } else {
        &PLUS
    };
    bank.play_monster_cue_at(ctx, key, position);
}

pub fn marks(clip: u16, into: &mut Vec<u32>) {
    // The native MOT47 callback requests the cue pair even if a shell
    // slot is unavailable. Playback merges this with the attack marker.
    if clip == 47 {
        into.push(110);
    }
    into.extend_from_slice(calls::frames(clip));
    into.extend(port::motion_sounds(clip).iter().map(|r| u32::from(r.0)));
    into.extend(
        port::motion_effects(clip)
            .iter()
            .map(|r| u32::from(r.frame)),
    );
}

// 113D4C50 reads the live MOT only. 113CD130 rotates local offsets by the
// authored joint. 113CECF0 requests a following basis for 0x13, but not 0x21.
fn anchor(ctx: &MonsterContext<'_>, r: &port::MotionEffect) -> Option<Anchor> {
    let body = ctx.character();
    match r.flags {
        0x13 => Some(Anchor::JointPose {
            parent: body.particle_parent()?,
            joint: r.joint as i16,
            offset: Some(r.offset),
        }),
        1 | 9 | 0x21 => {
            let mut pos = particle::transform_offset(&body.joint_transform(r.joint)?, r.offset);
            if !pos.into_iter().all(f32::is_finite) {
                return None;
            }
            if r.flags & 8 != 0 {
                pos[1] = body.floor_at([pos[0], pos[1] + 200., pos[2]])?;
            }
            pos[1].is_finite().then_some(Anchor::World(pos, 0))
        }
        _ => None,
    }
}

pub fn event(ctx: &mut MonsterContext<'_>, clip: u16, stamp: u32, _sample: f32) {
    if clip == 120 && stamp == 0 {
        with_state(ctx, |s| s.effects.entered = true);
    }
    if !ctx.in_active_area() {
        return;
    }
    let sounds = at(port::motion_sounds(clip), stamp, |r| r.0);
    for &(_, plus, cue, joint) in sounds {
        let body = ctx.character();
        let mut pos = body
            .joint_position(joint)
            .unwrap_or_else(|| body.position());
        // The m87 camera is below the monster's true 10,000-unit spawn.
        if clip == 11 && matches!(stamp, 2 | 14) && !plus {
            pos[1] = pos[1].min(1800.);
        }
        let call = if plus {
            MonsterCall::InheritedExtra
        } else {
            MonsterCall::Base
        };
        play(ctx, call, cue, pos);
    }
    if ctx.health().0 != 0 {
        // 10DDA150 uses J39 for audio, separately from the J37 shot.
        // 10B43AD0 selects the base monster program, including phase two.
        if (clip, stamp) == (47, 110)
            && let Some(point) = ctx.character().joint_position(39)
        {
            let pair = if crate::phase(ctx) == 0 {
                [23, 24]
            } else {
                [25, 26]
            };
            for cue in pair {
                if !sounds.iter().any(|&(_, extra, id, _)| !extra && id == cue) {
                    play(ctx, MonsterCall::Base, cue, point);
                }
            }
        }
        scripted_burst(ctx, clip, stamp);
    }
    let due = at(port::motion_effects(clip), stamp, |r| r.frame);
    if !due.is_empty() && ctx.health().0 != 0 {
        units::batch(|batch| {
            for row in due {
                if let Some(pos) = anchor(ctx, row) {
                    units::emit(batch, ctx.actor_address(), row.route, pos);
                }
            }
        });
    }
}

fn flash(ctx: &MonsterContext<'_>, route: usize, position: [f32; 3], yaw: u16) {
    if position.into_iter().all(f32::is_finite) {
        units::batch(|batch| {
            units::emit(
                batch,
                ctx.actor_address(),
                route,
                Anchor::World(position, yaw),
            );
        });
    }
}

// Inputs are elapsed GU frames in the same script slot. The crossing rule
// includes its first instant, and excludes the next tick's first instant.
pub fn scripted(ctx: &MonsterContext<'_>, slot: u8, before: f32, after: f32) {
    if !ctx.in_active_area() || ctx.health().0 == 0 {
        return;
    }
    let crosses = |frame| timing::crossed(before, after, frame);
    let mut pos = ctx.character().position();
    let (route, pair) = match slot {
        brain::FIRST_WAIT if crosses(0.) => {
            // 10E584F0 instantiates shell 132:25 with 1165:31, then voice 66.
            flash(ctx, port::FX_1165_31, pos, 0);
            play(ctx, MonsterCall::Base, 66, pos);
            return;
        }
        brain::FIRST_ROAR if crosses(0.) => {
            pos[1] = 0.;
            (port::FX_1165_34, None)
        }
        // 10E58780. Source timers 150 -> 142 and 260 -> 30 at 30 Hz.
        brain::SUSPEND if crosses(16.) => (port::FX_1166_41, Some([5, 6])),
        brain::STORM if crosses(460.) => (port::FX_1166_43, None),
        brain::ASCENT if crosses(0.) => {
            pos[1] = ctx
                .character()
                .floor_at([pos[0], 500., pos[2]])
                .unwrap_or(0.);
            (port::FX_1166_20, Some([7, 8]))
        }
        _ => return,
    };
    flash(ctx, route, pos, 0);
    if let Some(cues) = pair {
        // 10B44560 receives program 145 and the local hunter's position.
        let listener = unsafe { mhgu_sdk::hunter::Hunter::local() }
            .filter(|h| h.is_quest() && h.area() == 1)
            .map_or(pos, |h| h.character().position());
        for cue in cues {
            play(ctx, MonsterCall::TaggedExtra, cue, listener);
        }
    }
}

/// Angles are GU pitch, yaw, roll. A scalar yaw is enough for floor shells.
#[derive(Clone, Copy)]
pub struct Orientation([u16; 3]);

impl From<u16> for Orientation {
    fn from(yaw: u16) -> Self {
        Self([0, yaw, 0])
    }
}

impl From<[u16; 3]> for Orientation {
    fn from(angles: [u16; 3]) -> Self {
        Self(angles)
    }
}

// 11220C30 / 11220D20 / 1123E710. The attack and its startup geometry
// must sample the same live basis, never a missing-joint actor fallback.
// 11223C21 and 11223C4F issue both sounds at the saved ground point,
// even if the subsequent shell allocation is rejected.
pub fn ground_echo(ctx: &MonsterContext<'_>, point: [f32; 3]) {
    if !ctx.in_active_area() || ctx.health().0 == 0 {
        return;
    }
    for cue in [27, 68] {
        play(ctx, MonsterCall::Base, cue, point);
    }
}

pub fn beam(ctx: &MonsterContext<'_>, family: u16, shell: u16) -> Option<([f32; 3], [u16; 3])> {
    let body = ctx.character();
    let joint = match (family, shell) {
        (132, 4 | 39) => 35,
        (145, 1) => 38,
        _ => return None,
    };
    let matrix = body.joint_transform(joint)?;
    let position = if family == 145 {
        let [_, y, z] = body.scale();
        particle::transform_offset(&matrix, [0., y * 70., z * 260.])
    } else {
        [matrix[12], matrix[13], matrix[14]]
    };
    if !position.into_iter().all(f32::is_finite) {
        return None;
    }
    if shell == 4 {
        return Some((position, [0, ctx.yaw(), 0]));
    }
    let [x, y, z] = [matrix[8], matrix[9], matrix[10]];
    let planar = x * x + z * z;
    if !(planar + y * y).is_finite() || planar + y * y < f32::EPSILON {
        return None;
    }
    // PC converts to GU angle units with a +0.5 bias and truncation.
    let units = |n: f32| ((n * (65536. / core::f32::consts::TAU) + 0.5) as i32) as u16;
    let pitch = units(libm::atan2f(-y, libm::sqrtf(planar)));
    let yaw = units(libm::atan2f(x, z));
    let bias = if family == 145 { 3640 } else { 0 };
    Some((position, [pitch.wrapping_sub(bias), yaw, 0]))
}

// Motion callbacks are separate from the PAC table. Cache the last pivot
// in this batch so the five same-frame rays share one floor and joint probe.
fn point(ctx: &MonsterContext<'_>, pivot: calls::Pivot) -> Option<[f32; 3]> {
    use calls::Pivot::*;
    let body = ctx.character();
    let floor = |[x, y, z]: [f32; 3]| body.floor_at([x, y + 500., z]).filter(|v| v.is_finite());
    let p = match pivot {
        Actor => body.position(),
        Joint(j) => body.joint_position(j)?,
        Ground(j) => {
            let p = body.joint_position(j)?;
            [p[0], floor(p)?, p[2]]
        }
        // 117D1534 and 117D153C are 10844 and 15736 in st398.
        DiveTarget => [-114., floor(body.position())?, -257.],
        JawFloor => {
            let [x, _, z] = body.joint_position(35)?;
            [x, floor(body.position())?, z]
        }
        HornTip => particle::transform_offset(&body.joint_transform(39)?, [0., 0., 100.]),
    };
    p.iter().all(|v| v.is_finite()).then_some(p)
}
fn scripted_burst(ctx: &MonsterContext<'_>, clip: u16, stamp: u32) {
    if !calls::frames(clip).contains(&stamp) {
        return;
    }
    let stage = crate::phase(ctx);
    let actor = ctx.actor_address();
    let facing = ctx.yaw();
    let mut cached = None;
    units::batch(|batch| {
        calls::dispatch(clip, stamp, stage, |cue| {
            let world = match cached {
                Some((pivot, p)) if pivot == cue.pivot => p,
                _ => {
                    let p = point(ctx, cue.pivot);
                    cached = Some((cue.pivot, p));
                    p
                }
            };
            let Some(position) = world else {
                return;
            };
            let yaw = cue
                .yaw
                .map_or(0, |offset| facing.wrapping_add(offset as u16));
            let anchor = if cue.scale == 1. {
                Anchor::World(position, yaw)
            } else {
                Anchor::ScaledWorld {
                    position,
                    angles: [0, yaw, 0],
                    scale: cue.scale,
                }
            };
            units::emit(batch, actor, cue.route, anchor);
        });
    });
}

fn draw(ctx: &MonsterContext<'_>, p: [f32; 3], variants: &[u8]) -> u8 {
    // A cosmetic variation never mutates the action or scene RNG. Index
    // deterministic draws by the source position for simultaneous shards.
    let key = p[0].to_bits().rotate_left(11) ^ p[2].to_bits().rotate_right(7);
    variants[(ctx.action_roll(key) as usize) % variants.len()]
}

// 11223C60 releases the MOT 78 shard once at ground contact. The held
// body (selector 8) and its separate burst (selector 9) have different ages.
pub fn cloud_landing(ctx: &MonsterContext<'_>, p: [f32; 3]) {
    if !ctx.in_active_area() || ctx.health().0 == 0 || !p.into_iter().all(f32::is_finite) {
        return;
    }
    let stage = usize::from(crate::phase(ctx).min(2));
    flash(
        ctx,
        [port::FX_1162_9, port::FX_1165_9, port::FX_1168_9][stage],
        p,
        0,
    );
    play(ctx, MonsterCall::Base, draw(ctx, p, &[28, 32, 33]), p);
}

// A shell's visual startup is separate from MOT and from GU's accepted hit.
// The caller supplies an already transformed origin for each individual spawn.
pub fn impact(
    ctx: &MonsterContext<'_>,
    family: u16,
    shell: u16,
    world: [f32; 3],
    angles: impl Into<Orientation>,
) -> Follow {
    if !ctx.in_active_area() || ctx.health().0 == 0 || !world.into_iter().all(f32::is_finite) {
        return Follow::default();
    }
    // 11225C40 and 116A5F10 select family 132 banks at birth. The actor's
    // +2726 switch is set by 10E57C70 when the first transition finishes.
    use port::*;
    let stage = usize::from(crate::phase(ctx).min(2));
    let route = match (family, shell) {
        (132, 2) => {
            play(ctx, MonsterCall::Base, 68, world);
            [FX_1160_14, FX_1163_14, FX_1166_14][stage]
        }
        (132, 3) => [FX_1162_10, FX_1165_10, FX_1168_10][stage],
        (132, 4) => [FX_1161_8, FX_1164_8, FX_1167_8][stage],
        (132, 5) => {
            if stage == 0 {
                FX_1160_29
            } else {
                FX_1163_29
            }
        }
        (132, 6) => [FX_1161_15, FX_1164_15, FX_1167_15][stage],
        (132, 7) => [FX_1160_0, FX_1163_0, FX_1166_0][stage],
        (132, 8) => [FX_1162_8, FX_1165_8, FX_1168_8][stage],
        // 1129EFCE: 62:328 shares the stage-selected parent with 132:9,
        // but owns its own lifetime, J37 pose and world-space tail.
        (62, 328) | (132, 9) => [FX_1161_12, FX_1164_12, FX_1167_12][stage],
        (132, 15) => [FX_1161_0, FX_1164_0, FX_1167_0][stage],
        (132, 28) => [FX_1161_3, FX_1164_3, FX_1167_3][stage],
        (132, 39) => FX_1167_38,
        (145, 1) => FX_1167_27,
        (145, 2) => FX_1167_20,
        (145, 5) => {
            // 1123F170. Program 132 plays the impact plus two variants.
            play(ctx, MonsterCall::Base, 65, world);
            play(ctx, MonsterCall::Base, draw(ctx, world, &[28, 33]), world);
            play(
                ctx,
                MonsterCall::Base,
                draw(ctx, [world[2], world[1], world[0]], &[27, 29]),
                world,
            );
            FX_1166_33
        }
        (145, 14) => FX_1166_45,
        (145, 15) => FX_1167_24,
        _ => match calls::shell(family, shell, stage as u8) {
            Some(route) => route,
            None => return Follow::default(),
        },
    };
    let angles = if matches!((family, shell), (132, 2 | 5) | (145, 15)) {
        [0; 3]
    } else {
        angles.into().0
    };
    if matches!(
        (family, shell),
        (62, 328) | (132, 4 | 8 | 9 | 15 | 28 | 39) | (145, 1)
    ) {
        return units::attach(
            ctx.actor_address(),
            route,
            Anchor::RotatedWorld(world, angles),
            shell == 39,
        );
    }
    flash(ctx, route, world, angles[1]);
    Follow::default()
}

/// 112B3292..112B32EF. Only the shell clock calls this on even source
/// ticks. Each four-layer burst stays at its birth point using yaw alone.
pub fn beam_tail(ctx: &MonsterContext<'_>, origin: [f32; 3], yaw: u16) {
    if !ctx.in_active_area() || ctx.health().0 == 0 {
        return;
    }
    let route = match crate::phase(ctx) {
        0 => port::FX_1161_25,
        1 => port::FX_1164_19,
        2 => port::FX_1167_19,
        _ => return,
    };
    flash(ctx, route, origin, yaw);
}

pub fn follow(
    ctx: &MonsterContext<'_>,
    id: Follow,
    world: [f32; 3],
    angles: impl Into<Orientation>,
) {
    if id == Follow::default() {
        return;
    }
    if !ctx.in_active_area() || ctx.health().0 == 0 || !world.into_iter().all(f32::is_finite) {
        end(ctx.actor_address(), id);
        return;
    }
    let angles = angles.into().0;
    if units::advance(
        ctx.actor_address(),
        id,
        world,
        angles,
        ctx.character().scene_frames(),
    ) {
        let [x, _, z] = world;
        if let Some(y) = ctx.character().floor_at([x, 500., z]) {
            flash(ctx, port::FX_1167_39, [x, y, z], angles[1]);
        }
    }
}

// The source uses one global counter. Keep this cosmetic clock per actor
// so one guardian entering or leaving the zone cannot affect another's phase.
fn ambient(ctx: &MonsterContext<'_>, phase: u8, active: bool, dt: f32) {
    if !dt.is_finite() || dt <= 0. {
        return;
    }
    let action = ctx.current_action();
    let (dust, voice) = with_state(ctx, |s| {
        let fx = &mut s.effects;
        if action.group == 3 && action.slot != brain::OPENER {
            // 108693E0 clears +2680 during the false death. The ascent
            // restores it before the new body is shown.
            fx.entered = !matches!(action.slot, brain::COLLAPSE | brain::SUSPEND | brain::STORM);
        }
        fx.clock.tick(active && fx.entered, dt)
    });
    if !dust && !voice {
        return;
    }
    let pos = ctx.character().position();
    if dust {
        let group =
            [port::FX_1160_24, port::FX_1163_24, port::FX_1166_24][usize::from(phase.min(2))];
        flash(ctx, group, pos, 0);
    }
    if voice {
        play(ctx, MonsterCall::Base, 37, pos);
    }
}

pub fn update(ctx: &mut MonsterContext<'_>, phase: u8, active: bool, dt: f32) {
    let Some(life) = crate::Instance::of(ctx) else {
        return;
    };
    let actor = ctx.actor_address();
    let body = ctx.character();
    let show = active
        && ctx.in_active_area()
        && body.area() == 1
        && body.has_model()
        && ctx.health().0 != 0;
    ambient(ctx, phase, show, dt);
    if !life.current() {
        return;
    }
    let (was, shadow) = with_state(ctx, |s| {
        let fx = &mut s.effects;
        (core::mem::replace(&mut fx.visible, show), fx.shadow.take())
    });
    if !show {
        if was || shadow.is_some() {
            units::clear(actor);
        }
        return;
    }
    units::tick(actor, dt);
    let [x, _, z] = body.position();
    if x.abs() < 3800. && z.abs() < 3800. {
        if let Some(y) = body.floor_at([x, 500., z]).filter(|y| y.is_finite()) {
            if !life.current() {
                return;
            }
            let at = [x, y + 3., z];
            let yaw = ctx.yaw();
            let mut next = shadow.filter(|&t| units::pose(actor, t, at, [0, yaw, 0]));
            if next.is_none() {
                units::batch(|batch| {
                    next = units::emit(batch, actor, port::GROUND_SHADOW, Anchor::World(at, yaw));
                });
            }
            if life.current() {
                with_state(ctx, |s| s.effects.shadow = next);
            }
            return;
        }
    }
    if let Some(ticket) = shadow {
        units::stop(actor, ticket);
    }
}

pub fn release(actor: u32, _effects: Effects, last: bool) {
    let stopped = units::clear(actor);
    if last {
        let stopped = stopped + plume::finish();
        let banks = [&BASE, &PLUS, &plume::COMMON]
            .into_iter()
            .filter(|b| unsafe { b.release_cached() })
            .count();
        let (live, beams, pulses, missed) = units::finish();
        forge::log::prelude::info!(
            "[em115-return] stopped={stopped} srqr={banks} tracked={live} beams={beams} missed={missed} pulses={pulses}"
        );
    }
}
