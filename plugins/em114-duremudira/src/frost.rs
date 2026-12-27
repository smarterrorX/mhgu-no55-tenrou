//! Timed em167 shell and ambient callbacks. Times are MOT samples.
use crate::{
    actor::effects,
    port::*,
    timing::{self, Branch},
    units,
};
use alloc::{collections::VecDeque, vec::Vec};
use core::mem;
use mhgu_sdk::monster::world::WorldAttack;
use mhgu_sdk::{
    geometry::{Angle, world_offset},
    monster::context::MonsterContext,
    particle::{self, Anchor},
};
type Point = [f32; 3];
type Attack = (u16, u32);

fn joint(ctx: &MonsterContext<'_>, id: u16, offset: Point) -> Option<Point> {
    Some(particle::transform_offset(
        &ctx.character().joint_transform(id)?,
        offset,
    ))
}
fn world(ctx: &MonsterContext<'_>, channel: u16, fx: usize, p: Point, yaw: u16) {
    units::emit(ctx, channel, fx, Anchor::World(p, yaw));
}

fn emit(ctx: &MonsterContext<'_>, fx: usize, p: Point) {
    world(ctx, 0, fx, p, ctx.yaw());
}

fn floor(ctx: &MonsterContext<'_>, [x, y, z]: Point) -> Option<Point> {
    Some([x, ctx.character().floor_at([x, y + 200., z])?, z])
}

fn contact(
    ctx: &mut MonsterContext<'_>,
    strike: Attack,
    position: Point,
    yaw: u16,
    scale: f32,
) -> Option<u32> {
    ctx.spawn_world_attack(&WorldAttack {
        row: strike.0,
        position,
        yaw,
        scale,
        delay: 0.,
        elapsed: 0.,
        damage_flags: 0,
    })
}

fn hit(ctx: &mut MonsterContext<'_>, strike: Attack, fx: usize, p: Point) {
    let p = if matches!(strike, ATTACK_SDT_15 | ATTACK_SDT_24) {
        p // HD 1021EB80 leaves the supplied height intact.
    } else {
        ground(ctx, p)
    };
    emit(ctx, fx, p);
    contact(ctx, strike, p, ctx.yaw(), 1.);
}

fn fracture(ctx: &MonsterContext<'_>, fx: usize, p: Point) {
    if let Some(q) = floor(ctx, p) {
        emit(ctx, fx, q);
    }
}
fn bind(ctx: &MonsterContext<'_>, fx: usize, id: u16, channel: u16, offset: Option<Point>) {
    if let Some(parent) = ctx.character().particle_parent() {
        let anchor = Anchor::Joint {
            parent,
            joint: id as i16,
            offset,
        };
        units::emit(ctx, channel, fx, anchor);
    }
}

fn impact(ctx: &mut MonsterContext<'_>, strike: Attack, fx: usize, id: u16, offset: Point) {
    if let Some(p) = joint(ctx, id, offset) {
        hit(ctx, strike, fx, p);
    }
}

#[derive(Default)]
pub struct Effects {
    pending: VecDeque<Pending>,
    branches: VecDeque<Lightning>,
    next_fx: u16,
    beam: Option<Beam>,
    tick: u8,
    pub roar: Option<u32>,
    rift: Option<(Point, u16)>,
}
struct Lightning {
    branch: Branch,
    channel: u16,
    pos: Point,
    yaw: Angle,
    age: u8,
    handle: Option<u32>,
}

#[derive(Clone, Copy)]
struct Beam {
    yaw: Angle,
    trail: (Point, Angle),
    fallback: Option<[Point; 2]>,
    handle: Option<u32>,
    kind: u8,
    row: Attack,
    end: u32,
    clock: timing::BeamClock,
}

impl Effects {
    pub fn has_bolts(&self) -> bool {
        !self.branches.is_empty()
    }

    pub fn beam_scan(&self) -> Option<(u32, f32, Option<[Point; 2]>)> {
        let b = self.beam?;
        b.handle?;
        // The four beam rows each own one HTS group, in HDE order.
        Some((u32::from(b.scan_row().0 - 1), b.clock.width(), b.fallback))
    }
}

const MOUTH: Point = [0., -150., 200.];
fn beam_yaw(ctx: &MonsterContext<'_>, fallback: Angle) -> Angle {
    crate::actor::sweep_axis(ctx).unwrap_or_else(|| jaw_yaw(ctx, fallback))
}

pub(crate) fn jaw_yaw(ctx: &MonsterContext<'_>, fallback: Angle) -> Angle {
    ctx.character()
        .joint_transform(38)
        .filter(|m| m[8].is_finite() && m[10].is_finite() && m[8] * m[8] + m[10] * m[10] > 1e-6)
        .map_or(fallback, |m| {
            mhgu_sdk::geometry::Bearing::between_xz((0., 0.), (m[8], m[10])).yaw
        })
}
fn beam(ctx: &mut MonsterContext<'_>, clip: u16, start: u32, kind: u8, end: u32) {
    reset(ctx, false);
    let Some(p) = joint(ctx, 37, MOUTH) else {
        return;
    };
    let row = match kind {
        34 => ATTACK_SDT_34,
        35 => ATTACK_SDT_35,
        _ => ATTACK_SDT_41,
    };

    let yaw = beam_yaw(ctx, Angle::from_units(ctx.yaw()));
    forge::log::prelude::debug!(
        "[em114-ray-start] mot={clip} sdt={kind} start={start} mot_end={end}"
    );
    // Borrow the same ready PEL for the beam and its origin waves. Hold
    // no manager registration across beam.update or any terrain query.
    let mut burst = units::Batch::default();
    burst.emit(ctx, 37, FX_1400_5, Anchor::World(p, yaw.units()));
    let tick = effects(ctx, |s| s.tick);
    let mut beam = Beam {
        yaw,
        trail: (p, yaw),
        fallback: None,
        handle: None,
        kind,
        row,
        end,
        clock: timing::BeamClock::new(clip, start, tick),
    };
    beam.update(ctx, p, true, start as f32);
    effects(ctx, |s| s.beam = Some(beam));
    if kind != 34 {
        waves::wave_in(&mut burst, ctx, p, yaw, if kind == 35 { 37 } else { 43 });
    }
    // 1021FE90 runs initialization and the first update in the same tick.
    // The wave from 1021F0E0 is independent of the periodic one.
    if timing::pulses(tick, kind).1 {
        waves::wave_in(&mut burst, ctx, p, yaw, 43);
    }
}

impl Beam {
    fn scan_row(&self) -> Attack {
        if self.fallback.is_some() {
            self.row
        } else {
            ATTACK_BEAM
        }
    }

    // HD 1021E850 uses joint 37 for the origin, 38 for the axis. MWH2
    // replaces a sphere by the capsule between its two submitted centers.
    // Clear the previous sweep first: no triangle between two different rays.
    fn update(&mut self, ctx: &mut MonsterContext<'_>, p: Point, refresh: bool, at: f32) {
        let yaw = beam_yaw(ctx, self.yaw);
        let cut = self.clock.contact_end(self.end, self.row.1);
        let expired = at >= cut;
        if expired && self.handle.is_some() {
            let kind = self.kind;
            let end = self.end;
            forge::log::prelude::info!(
                "[em114-ray-end] sdt={kind} mot_end={end} cut={cut} sample={at}"
            );
        }
        if (refresh || expired)
            && let Some(id) = self.handle.take()
        {
            ctx.cancel_world_attack(id);
        }
        if refresh && !expired {
            self.handle = contact(ctx, self.scan_row(), p, yaw.units(), 1.);
        }
        self.yaw = yaw;
        if let Some(id) = self.handle {
            // Shape 126 uses shell +56/+68, with no extra 200-unit offset.
            let tip = world_offset(p, yaw, [0., 0., self.clock.reach()]);
            ctx.sustain_world_attack(id, p);
            if self.fallback.is_some() {
                self.fallback = Some([p, tip]);
            } else if !ctx.sustain_world_attack_swept(id, tip) {
                // Older SDK: retain one directed row as the carrier. The scan
                // hook follows both live endpoints without reissuing a hit.
                ctx.cancel_world_attack(id);
                self.fallback = Some([p, tip]);
                self.handle = contact(ctx, self.row, p, yaw.units(), 1.);
            }
        }
        units::pose(
            ctx.actor_address(),
            37,
            p,
            Some((self.yaw.units(), self.clock.scale())),
        );
    }
}
pub fn end_motion(ctx: &MonsterContext<'_>, all: bool) {
    reset(ctx, all);
    units::stop(ctx.actor_address(), None);
    close_rift(ctx);
}

fn reset(ctx: &MonsterContext<'_>, all: bool) {
    let (branches, roar, beam) = effects(ctx, |s| {
        let branches = if all {
            s.pending.clear();
            mem::take(&mut s.branches)
        } else {
            VecDeque::new()
        };
        (branches, s.roar.take(), s.beam.take())
    });
    for id in branches.into_iter().filter_map(|b| b.handle) {
        ctx.cancel_world_attack(id);
    }
    if let Some(id) = roar {
        ctx.cancel_world_attack(id);
    }
    if let Some(b) = beam {
        forge::log::prelude::debug!("[em114-ray-stop] sdt={} mot_end={}", b.kind, b.end);
        units::stop(ctx.actor_address(), Some(37));
        if let Some(id) = b.handle {
            ctx.cancel_world_attack(id);
        }
    }
}

fn lightning(ctx: &mut MonsterContext<'_>, branch: Branch, pos: Point, yaw: Angle) -> Lightning {
    let channel = effects(ctx, |s| {
        s.next_fx = s.next_fx.wrapping_add(1) & 0x3fff;
        s.next_fx | 0x4000
    });
    world(ctx, channel, FX_1402_1, pos, yaw.units());
    let handle = contact(ctx, ATTACK_SDT_14, pos, yaw.units(), 1.);
    Lightning {
        branch,
        channel,
        pos,
        yaw,
        age: 0,
        handle,
    }
}

impl Lightning {
    // 1021F5E0 overrides SDT duration with 99 every update. The original
    // serial survives the split and one stationary tick before teardown.
    fn advance(&mut self, ctx: &mut MonsterContext<'_>, next: &mut VecDeque<Self>) -> bool {
        self.age += 1;
        let split = self.branch.delay();
        if self.age > split {
            return self.age == split + 1;
        }
        let p = world_offset(self.pos, self.yaw, [0., 0., timing::BRANCH_STEP]);
        let Some(pos) = floor(ctx, p).filter(|q| crate::actor::in_ring(*q)) else {
            return false;
        };
        self.pos = pos;
        units::translate(ctx.actor_address(), self.channel, pos);
        if let Some(id) = self.handle {
            ctx.sustain_world_attack(id, pos);
        }
        if self.age == split {
            if let Some(children) = self.branch.children() {
                for (child, offset) in children {
                    next.push_back(lightning(ctx, child, pos, self.yaw.offset(offset)));
                }
            }
            emit(ctx, FX_1401_24, pos);
        }
        true
    }
}

/// Follow the actual jaw every render. Only the crossed HD ticks may
/// renew an attack or snapshot the preceding pose for the ground trail.
pub fn follow_joints(ctx: &mut MonsterContext<'_>, clip: u16) {
    let Some(mut b) = effects(ctx, |s| s.beam) else {
        return;
    };
    let at = crate::pose::sample(clip, ctx.character().motion_sample());
    let Some(p) = joint(ctx, 37, MOUTH).filter(|_| at.is_finite()) else {
        return reset(ctx, false);
    };
    let mut refresh = false;
    let mut moved = false;
    let mut sound = false;
    while let Some(tick) = b.clock.advance(at, b.end) {
        let (hit, repeat) = timing::pulses(tick, b.kind);
        if repeat {
            wave(ctx, b.trail.0, b.trail.1, 43);
        }
        moved = true;
        refresh |= hit;
        sound |= b.clock.age == 7;
    }
    if at >= b.end as f32 {
        return reset(ctx, false);
    }
    b.update(ctx, p, refresh, at);
    if moved {
        b.trail = (p, b.yaw);
    }
    if sound {
        crate::actor::beam_sound(ctx, p, b.yaw);
    }
    effects(ctx, |s| s.beam = Some(b));
}

pub fn step(ctx: &mut MonsterContext<'_>, tick: u8) {
    // Keep SDK callbacks outside ACTORS. Reuse each queue's allocation.
    let mut branches = effects(ctx, |s| {
        s.tick = tick;
        mem::take(&mut s.branches)
    });
    // Visit only the original generation. Children precede their stationary
    // parent in the following tick, preserving serial and particle order.
    for _ in 0..branches.len() {
        let Some(mut bolt) = branches.pop_front() else {
            break;
        };
        if bolt.advance(ctx, &mut branches) {
            branches.push_back(bolt);
        } else {
            if let Some(id) = bolt.handle {
                ctx.cancel_world_attack(id);
            }
            units::stop(ctx.actor_address(), Some(bolt.channel));
        }
    }
    effects(ctx, |s| {
        branches.append(&mut s.branches);
        s.branches = branches;
    });
}

mod events;
mod terrain;
mod waves;
pub use events::{ambient, event, samples};
use terrain::{close_rift, ground};
pub(crate) use waves::advance_pending;
use waves::{Pending, eruption, wave};
