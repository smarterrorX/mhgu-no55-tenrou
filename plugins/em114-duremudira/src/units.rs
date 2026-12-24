//! Native unit IDs are recycled. Release callbacks detach them before reuse.
//! End a continuous effect on its source marker, death or zone unload.
use crate::port::{self, EFFECTS};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
mod tracked;
use mhfz_sdk::effects::ChildClock;
use mhgu_sdk::monster::context::MonsterContext;
use mhgu_sdk::{
    particle::{self, Anchor},
    sync::Shared,
};
use tracked::{Ticket, Track};
static LIVE: Shared<Track> = Shared::new(Track::new());
static OBSERVING: AtomicBool = AtomicBool::new(false);

extern "C" fn released(unit: u32) {
    LIVE.with(|track| track.release(unit));
}

fn layers(actor: u32, channel: u16, route: usize, anchor: Anchor) -> bool {
    if !OBSERVING.load(Relaxed) {
        if !particle::observe_release(released) {
            return false;
        }
        OBSERVING.store(true, Relaxed);
    }
    let mut accepted = false;
    unsafe {
        EFFECTS.emit_tracked(route, anchor, |unit| {
            accepted = true;
            LIVE.with(|track| track.record(actor, channel, unit));
        })
    };
    accepted
}

// Same bank-frame child clock as em057_11. One clock per parent route,
// independent of the number of render layers GU accepted for it.
struct Pulse {
    owner: u32,
    channel: u16,
    route: usize,
    origin: Origin,
    clock: ChildClock,
}
#[derive(Clone, Copy)]
enum Origin {
    Joint(i16, [f32; 3]),
    World([f32; 3], u16),
}
static PULSES: Shared<Vec<Pulse>> = Shared::new(Vec::new());

impl Pulse {
    fn advance(&mut self, dt: f32, mut accept: impl FnMut(usize, Origin)) -> bool {
        let end = if self.route == port::FX_1402_18 {
            50.
        } else {
            f32::INFINITY
        };
        self.clock
            .advance(dt, port::child_tracks(self.route), end, |c| {
                let anchor = match self.origin {
                    Origin::World(p, yaw) => Origin::World(c.world_position(p), yaw),
                    Origin::Joint(j, p) => Origin::Joint(j, c.world_position(p)),
                };
                accept(c.route, anchor);
            })
    }
}

pub fn emit(ctx: &MonsterContext<'_>, channel: u16, route: usize, anchor: Anchor) {
    let owner = ctx.actor_address();
    if !layers(owner, channel, route, anchor) || port::child_tracks(route).is_empty() {
        return;
    }
    let origin = match anchor {
        Anchor::World(p, yaw)
        | Anchor::ScaledWorld {
            position: p,
            angles: [0, yaw, 0],
            ..
        } => Origin::World(p, yaw),
        Anchor::Joint { joint, offset, .. } => Origin::Joint(joint, offset.unwrap_or([0.; 3])),
        _ => return,
    };
    let mut pulse = Pulse {
        owner,
        channel,
        route,
        origin,
        clock: ChildClock::default(),
    };
    if pulse.advance(0., |fx, at| child(ctx, fx, at)) {
        PULSES.with(|v| v.push(pulse));
    }
}

fn child(ctx: &MonsterContext<'_>, route: usize, at: Origin) {
    let anchor = match at {
        Origin::World(p, yaw) => Anchor::World(p, yaw),
        Origin::Joint(joint, offset) => {
            let Some(parent) = ctx.character().particle_parent() else {
                return;
            };
            Anchor::Joint {
                parent,
                joint,
                offset: Some(offset),
            }
        }
    };
    // Secondary debris/electricity finishes at its own emission point,
    // independently of any subsequent beam turn or cancellation.
    layers(ctx.actor_address(), 0, route, anchor);
}

pub fn advance(ctx: &MonsterContext<'_>, dt: f32) {
    let mut pending = Vec::new();
    PULSES.with(|v| {
        v.retain_mut(|p| {
            p.owner != ctx.actor_address() || p.advance(dt, |fx, at| pending.push((fx, at)))
        })
    });
    for (fx, at) in pending {
        child(ctx, fx, at);
    }
}
/// Sample only after the last actor leaves. Never release a bank owned by GU.
pub fn finish() -> (usize, usize, usize, usize) {
    let pulses = PULSES.with(|v| {
        let count = v.len();
        if count == 0 {
            *v = Vec::new();
        }
        count
    });
    LIVE.with(|track| {
        let (peak, skipped) = track.finish();
        (track.len(), pulses, peak, skipped)
    })
}

pub fn stop(actor: u32, channel: Option<u16>) -> usize {
    PULSES.with(|v| v.retain(|p| p.owner != actor || channel.is_some_and(|ch| p.channel != ch)));
    let tickets: Vec<_> = LIVE.with(|track| track.tickets(actor, channel).collect());
    let mut count = 0;
    for ticket in tickets {
        if LIVE.with(|track| track.take(ticket)) {
            unsafe { particle::stop_unit(ticket.unit) };
            count += 1;
        }
    }
    count
}

pub fn translate(actor: u32, channel: u16, p: [f32; 3]) {
    pose(actor, channel, p, None);
}
pub fn pose(actor: u32, channel: u16, p: [f32; 3], ray: Option<(u16, [f32; 3])>) {
    PULSES.with(|v| {
        for t in v {
            if t.owner == actor
                && t.channel == channel
                && let Origin::World(pos, heading) = &mut t.origin
            {
                *pos = p;
                if let Some((y, _)) = ray {
                    *heading = y;
                }
            }
        }
    });
    // The ray has eight layers, lightning three. Snapshot before native
    // callbacks can re-enter LIVE, preserving any extra layers in order.
    let (units, used, extra) = LIVE.with(|track| {
        let ids = track.tickets(actor, Some(channel));
        let mut units = [Ticket::default(); 8];
        let mut used = 0;
        let mut extra = Vec::new();
        for id in ids {
            if used < units.len() {
                units[used] = id;
                used += 1;
            } else {
                extra.push(id);
            }
        }
        (units, used, extra)
    });
    for ticket in units.into_iter().take(used).chain(extra) {
        if !LIVE.with(|track| track.valid(ticket)) {
            continue;
        }
        let unit = ticket.unit;
        if let Some((yaw, xyz)) = ray {
            unsafe {
                particle::pose_world_unit(unit, p, [0, yaw, 0]);
                if LIVE.with(|track| track.valid(ticket)) {
                    ray_scale(unit, xyz);
                }
            }
        } else {
            unsafe { particle::move_world_unit(unit, p) };
        }
    }
}

// HD 1021F010 supplies 11A87BA8. Its scale callback 10220570 reads
// X/Y/Z from shell work +168/+172/+176. Each of 1400/5's eight PEL
// entries has unit authored scale. Keep its curves and UVs independent.
// The caller owns a release-tracked world unit on the game thread.
unsafe fn ray_scale(unit: u32, xyz: [f32; 3]) {
    unsafe {
        // Bank::emit_tracked resolves deferred units on the following
        // pass. Property 30 multiplies, rather than replaces, PEL scale.
        let proof = unit + 128;
        *((proof + 4) as *mut u32) |= 1 << 30;
        ((proof + 48) as *mut [f32; 3]).write(xyz);
        // Each of these private rows has a single world generator.
        // 327608 reads its initial scale again when updating the parent.
        // Maintain both the current value and that reference transform.
        let generator = *((unit + 336) as *const u32);
        if generator != 0 {
            ((generator + 96) as *mut [f32; 3]).write(xyz);
            ((generator + 800) as *mut [f32; 3]).write(xyz);
        }
    }
}
