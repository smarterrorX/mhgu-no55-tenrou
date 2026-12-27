//! Native unit IDs are recycled. Release callbacks detach them before reuse.
//! End a continuous effect on its source marker, death or zone unload.
use crate::port::{self, EFFECTS};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
pub(crate) mod model;
mod tracked;
use mhfz_sdk::effects::ChildClock;
use mhgu_sdk::monster::context::MonsterContext;
use mhgu_sdk::{
    particle::{self, Anchor, RouteBatch},
    sync::Shared,
};
use tracked::{Snapshot, Track};
static LIVE: Shared<Track> = Shared::new(Track::new());
static OBSERVING: AtomicBool = AtomicBool::new(false);
static MISSED: AtomicU32 = AtomicU32::new(0);

// No live monster has a null actor address. A local hunter's world-space
// plume outlives monster motion changes, but never its own status or hunt.
const PLUME: u32 = 0;
static PLUME_ACTIVE: AtomicBool = AtomicBool::new(false);

extern "C" fn released(unit: u32) {
    LIVE.with(|track| track.release(unit));
}

// Count incomplete requests, not individual frames or missing models.
// The native selector API only reports accepted layers; it does not
// distinguish a missing manager from an allocation or spawn failure.
#[cold]
fn missed(reason: &str, route: usize, expected: u16, accepted: u16) {
    if MISSED.fetch_add(1, Relaxed) == 0 {
        forge::log::prelude::warn!(
            "[em114-fx-miss] reason={reason} route={route} expected={expected} accepted={accepted}"
        );
    }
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

// A marker, shock ring or child tick can fire many routes. One stack-local
// reference covers the burst. A parent and its immediate children may share
// a native registration, never a unit, seed or release notification.
#[derive(Default)]
pub(crate) struct Batch {
    bank: Option<particle::BankRef>,
}

impl Batch {
    fn bank(&mut self, route: usize) -> Option<&particle::BankRef> {
        if !OBSERVING.load(Relaxed) {
            if !particle::observe_release(released) {
                missed("observer", route, 0, 0);
                return None;
            }
            OBSERVING.store(true, Relaxed);
        }
        if self.bank.is_none() {
            self.bank = unsafe { EFFECTS.open() };
        }
        if self.bank.is_none() {
            missed("bank", route, 0, 0);
        }
        self.bank.as_ref()
    }

    fn layers(
        batch: &mut RouteBatch<'_>,
        actor: u32,
        channel: u16,
        route: usize,
        anchor: Anchor,
    ) -> u16 {
        let mut accepted = 0;
        let expected = unsafe {
            batch.emit_tracked(route, anchor, |unit| {
                accepted += 1;
                LIVE.with(|track| track.record(actor, channel, unit));
            })
        };
        match expected {
            None => missed("route", route, 0, 0),
            Some(n) if n != accepted => missed("layers", route, n, accepted),
            _ => {}
        }
        accepted
    }

    pub fn emit(&mut self, ctx: &MonsterContext<'_>, channel: u16, route: usize, anchor: Anchor) {
        if let Some(bank) = self.bank(route) {
            unsafe { bank.with_routes(|b| Self::parent(b, ctx, channel, route, anchor)) };
        }
    }

    fn parent(
        batch: &mut RouteBatch<'_>,
        ctx: &MonsterContext<'_>,
        channel: u16,
        route: usize,
        anchor: Anchor,
    ) {
        let owner = ctx.actor_address();
        if Self::layers(batch, owner, channel, route, anchor) == 0
            || port::child_tracks(route).is_empty()
        {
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
        if pulse.advance(0., |fx, at| Self::child(batch, ctx, fx, at)) {
            PULSES.with(|v| v.push(pulse));
        }
    }

    fn child(batch: &mut RouteBatch<'_>, ctx: &MonsterContext<'_>, route: usize, at: Origin) {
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
        Self::layers(batch, ctx.actor_address(), 0, route, anchor);
    }
}

pub fn emit(ctx: &MonsterContext<'_>, channel: u16, route: usize, anchor: Anchor) {
    Batch::default().emit(ctx, channel, route, anchor);
}

pub(crate) fn plume(anchor: Anchor) -> u16 {
    let mut batch = Batch::default();
    let Some(bank) = batch.bank(port::FX_1402_2) else {
        return 0;
    };
    let count =
        unsafe { bank.with_routes(|b| Batch::layers(b, PLUME, 0, port::FX_1402_2, anchor)) };
    if count != 0 {
        PLUME_ACTIVE.store(true, Relaxed);
    }
    count
}

pub(crate) fn stop_plume() -> usize {
    // A healthy hunter must not scan the monster's sparks every tick.
    if !PLUME_ACTIVE.load(Relaxed) {
        return 0;
    }
    PLUME_ACTIVE.store(false, Relaxed);
    stop(PLUME, None)
}

pub fn advance(ctx: &MonsterContext<'_>, dt: f32) {
    let mut pending = Snapshot::new();
    PULSES.with(|v| {
        v.retain_mut(|p| {
            p.owner != ctx.actor_address() || p.advance(dt, |fx, at| pending.push((fx, at)))
        })
    });
    // Only the just-due children are borrowed. If the PEL is still loading,
    // retry on the next route exactly as on the individual submission path.
    let mut batch = Batch::default();
    let mut due = pending.drain();
    while let Some((fx, at)) = due.next() {
        if let Some(bank) = batch.bank(fx) {
            unsafe {
                bank.with_routes(|b| {
                    Batch::child(b, ctx, fx, at);
                    for (fx, at) in due.by_ref() {
                        Batch::child(b, ctx, fx, at);
                    }
                })
            };
            break;
        }
    }
}
/// Sample only after the last actor leaves. Never release a bank owned by GU.
pub fn finish() -> (usize, usize, usize, usize) {
    let plume_stopped = stop_plume();
    let missed = MISSED.swap(0, Relaxed);
    forge::log::prelude::info!("[em114-fx-end] missed={missed} plume_stopped={plume_stopped}");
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
    let tickets = LIVE.with(|track| track.snapshot(actor, channel));
    let mut count = 0;
    for ticket in tickets.drain() {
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
    let (units, stamp) = LIVE.with(|track| (track.snapshot(actor, Some(channel)), track.stamp()));
    for ticket in units.drain() {
        if !LIVE.with(|track| track.current(ticket, stamp)) {
            continue;
        }
        let unit = ticket.unit;
        if let Some((yaw, xyz)) = ray {
            unsafe {
                particle::pose_world_unit(unit, p, [0, yaw, 0]);
                if LIVE.with(|track| track.current(ticket, stamp)) {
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
