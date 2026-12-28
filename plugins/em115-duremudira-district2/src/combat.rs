//! The AI selects the action once. GU resolves each hunter's collision
//! locally, including on replicas. All markers are original MOT samples.
mod beams;
mod capture;
mod common;
mod schedule;
mod shell_time;
mod shots;
mod status;
pub(crate) use capture::caught;
pub(crate) use common::{Clock as AirClock, air_volley};
pub(crate) use shots::first_field;
pub use status::{destroyed, guarded, hunter_hit, reset, take_exposure};

use crate::{effects, phase, port::*, with_state};
use alloc::vec::Vec;
use core::mem;
use mhgu_sdk::{
    geometry::{Angle, world_offset},
    hunter::Hunter,
    monster::{
        context::{
            AttackChannel::{Primary, Secondary},
            MonsterContext,
        },
        world::WorldAttack,
    },
    particle,
};

type Point = [f32; 3];

#[derive(Default)]
pub struct Volleys {
    hits: Vec<shots::Live>,
    body: Option<u16>,
    lift: Option<capture::Window>,
    direct: status::BodyClock,
    channels: [Option<(u16, status::Mark)>; 2],
}

pub fn markers(clip: u16, out: &mut Vec<u32>) {
    for &(motion, stamp, ..) in schedule::BODY {
        if clip == motion {
            out.push(stamp);
        }
    }
    for &(motion, stamp, ..) in schedule::WINGS {
        if clip == motion {
            out.push(stamp);
        }
    }
    shots::markers(clip, out);
}

fn legacy(ctx: &MonsterContext<'_>, source: u16, ticks: u16) -> u16 {
    // The converter emits this table from the same body schedule. The
    // alternate direction is frozen at contact creation, not every frame.
    let index = FAMILY_132
        .binary_search_by_key(&(source, ticks), |&(row, life, _)| (row, life))
        .expect("missing family 132 attack");
    FAMILY_132[index].2[usize::from(phase(ctx) != 0)]
}

pub fn enter(ctx: &mut MonsterContext<'_>) {
    status::enter(ctx);
    capture::destroyed(ctx.actor_address());
    ctx.close_attacks();
    with_state(ctx, |s| {
        s.volleys.body = None;
        s.volleys.channels = [None; 2];
        s.volleys.lift = None;
    });
}

pub fn clear(ctx: &MonsterContext<'_>, mut volleys: Volleys) {
    status::clear(ctx, &mut volleys.direct);
    destroyed(ctx.actor_address());
    for mut shot in volleys.hits.drain(..) {
        shot.retire(ctx);
    }
}

fn active(ctx: &MonsterContext<'_>) -> bool {
    ctx.in_active_area() && ctx.character().area() == 1 && ctx.health().0 > 0
}

fn joint(ctx: &MonsterContext<'_>, bone: u16) -> Option<Point> {
    ctx.character()
        .joint_position(bone)
        .filter(|p| p.iter().all(|v| v.is_finite()))
}

fn ground(ctx: &MonsterContext<'_>, [x, y, z]: Point) -> Option<Point> {
    let floor = ctx.character().floor_at([x, y + 500., z])?;
    floor.is_finite().then_some([x, floor, z])
}

pub fn event(ctx: &mut MonsterContext<'_>, clip: u16, stamp: u32) {
    if !active(ctx) {
        return;
    }
    let Some(owner) = crate::Instance::of(ctx) else {
        return;
    };
    for &(motion, frame, source, ticks, second) in schedule::BODY {
        if clip == motion && stamp == frame {
            let channel = if second { Secondary } else { Primary };
            let row = legacy(ctx, source, ticks);
            if matches!((clip, source), (109, 19) | (113, 20)) {
                capture::queue(ctx, clip, row);
                continue;
            }
            status::open(ctx, channel, row);
            if !owner.current() {
                return;
            }
            if !second {
                let body = if source == 10 {
                    ctx.attack_channel(Primary).map(|h| h.hit_serial())
                } else {
                    None
                };
                with_state(ctx, |s| s.volleys.body = body);
            }
        }
    }
    let yaw = Angle::from_units(ctx.yaw());
    for &(motion, frame, y, z) in schedule::WINGS {
        if (clip, stamp) != (motion, frame) {
            continue;
        }
        // 11225EB0 dispatches two independently positioned row 3 contacts.
        for (bone, x) in [(44, 200.), (48, -200.)] {
            let base = joint(ctx, bone);
            if !owner.current() {
                return;
            }
            if let Some(base) = base {
                let p = world_offset(base, yaw, [x, y, z]);
                let row = legacy(ctx, 3, 10);
                let scale = 2.5 * common::multiplier(ctx);
                shots::fixed(ctx, 132, 3, row, p, scale);
                if !owner.current() {
                    return;
                }
            }
        }
    }
    shots::event(ctx, clip, stamp);
    if owner.current() {
        trim(ctx);
    }
}

// GU 1706A8 processes 64 shapes. Row 10 compacts 65 to 60 equivalent
// primitives, but a distinct nine-shape row 12 can be live simultaneously.
// Follow the existing No.55 convention: keep the tail's separate serial,
// and select the body subset whose omitted bounds are farthest from the
// local hunter. Never alter a shared model or HDE table.
fn trim(ctx: &MonsterContext<'_>) {
    let Some(body) = ctx.attack_channel(Primary) else {
        return;
    };
    if with_state(ctx, |s| s.volleys.body) != Some(body.hit_serial()) {
        return;
    }
    let Some(groups) = body.shape_groups() else {
        return;
    };
    let mut selected = COMMON_10_13_0_SHAPES;
    if ctx.attack_channel(Secondary).is_some() {
        let mut target = unsafe { Hunter::local() }
            .filter(|h| h.is_quest() && h.area() == 1)
            .map_or_else(|| ctx.character().position(), |h| h.character().position());
        target[1] += 80.;
        let mut best = -1.;
        for &(group, omit) in COMMON_10_13_0_SUBSETS {
            let mut clearance = f32::INFINITY;
            for &(bone, center, radius) in omit {
                let Some(matrix) = ctx.character().joint_transform(bone) else {
                    clearance = 0.;
                    break;
                };
                let p = particle::transform_offset(&matrix, center);
                let d2 = (0..3)
                    .map(|i| (p[i] - target[i]) * (p[i] - target[i]))
                    .sum::<f32>();
                let pad = radius + 200.;
                clearance = clearance.min(d2 / (pad * pad));
                if clearance <= best {
                    break;
                }
            }
            if clearance > best {
                best = clearance;
                selected = group;
            }
        }
    }
    if let Some(group) = groups.get(selected) {
        body.set_shape_group(group);
    }
}

pub fn update(ctx: &mut MonsterContext<'_>) {
    let Some(life) = crate::Instance::of(ctx) else {
        return;
    };
    let mut pending = with_state(ctx, |s| mem::take(&mut s.volleys.hits));
    if !active(ctx) {
        for mut shot in pending {
            shot.retire(ctx);
        }
        ctx.close_attacks();
        return;
    }
    // All calls into GU and the particle bank run outside the actor lock.
    let dt = mhgu_sdk::combat::collision::scene_frames().clamp(0., 4.);
    status::advance(ctx, life, dt);
    if !life.current() {
        return;
    }
    capture::advance(ctx, life, dt);
    if !life.current() {
        return;
    }
    pending.retain_mut(|shot| {
        if !life.current() {
            return false;
        }
        if shot.advance(ctx, dt) {
            return true;
        }
        if life.current() {
            shot.retire(ctx);
        }
        false
    });
    // The destructor already retired the old world's handles. Do not
    // pass those handles to an actor at the same address.
    if !life.current() {
        return;
    }
    with_state(ctx, |s| {
        pending.append(&mut s.volleys.hits);
        s.volleys.hits = pending;
    });
    trim(ctx);
}
