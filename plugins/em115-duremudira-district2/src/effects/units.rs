//! Release notifications and generation checks guard against GU recycling a
//! stopped unit synchronously. Never call GU with the registry locked.
mod pulses;
use super::ledger::{Follow, Registry, Ticket};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use mhgu_sdk::{
    particle::{self, Anchor, RouteBatch},
    sync::Shared,
};

static LIVE: Shared<Registry> = Shared::new(Registry::new());
static LISTENING: AtomicBool = AtomicBool::new(false);
static MISSED: AtomicU32 = AtomicU32::new(0);

extern "C" fn released(address: u32) {
    LIVE.with(|live| {
        live.release(address);
    });
}

fn missed(route: usize, accepted: u16) {
    if MISSED.fetch_add(1, Relaxed) == 0 {
        forge::log::prelude::warn!("[em115-fx] incomplete route={route} accepted={accepted}");
    }
}

pub(super) fn finish() -> (usize, usize, usize, u32) {
    let (units, beams) = LIVE.with(|live| live.counts());
    (units, beams, pulses::finish(), MISSED.swap(0, Relaxed))
}

pub(super) fn ready() -> bool {
    if LISTENING.load(Relaxed) {
        return true;
    }
    let ok = particle::observe_release(released);
    LISTENING.store(ok, Relaxed);
    ok
}

/// A stack-local PEL reference and a single registration for the full burst.
pub(super) fn batch(run: impl FnOnce(&mut RouteBatch<'_>)) {
    if ready()
        && let Some(bank) = unsafe { crate::port::EFFECTS.open() }
    {
        unsafe { bank.with_routes(run) }
    } else {
        missed(usize::MAX, 0);
    }
}

fn layers(
    routes: &mut RouteBatch<'_>,
    owner: u32,
    route: usize,
    at: Anchor,
    mut keep: impl FnMut(Ticket),
) {
    let mut count = 0;
    let expected = unsafe {
        routes.emit_tracked(route, at, |address| {
            count += 1;
            keep(LIVE.with(|live| live.register(owner, address)));
        })
    };
    if count == 0 || expected != Some(count) {
        missed(route, count);
    }
}

pub(super) fn emit(
    routes: &mut RouteBatch<'_>,
    owner: u32,
    route: usize,
    at: Anchor,
) -> Option<Ticket> {
    let mut first = None;
    layers(routes, owner, route, at, |id| {
        first.get_or_insert(id);
    });
    if first.is_some() {
        pulses::start(routes, owner, Follow::default(), route, at);
    }
    first
}

pub(super) fn attach(owner: u32, route: usize, at: Anchor, trail: bool) -> Follow {
    let mut id = Follow::default();
    batch(|b| {
        let mut tickets = Vec::new();
        layers(b, owner, route, at, |t| tickets.push(t));
        if !tickets.is_empty() {
            id = LIVE.with(|live| live.follow(owner, tickets, trail));
            pulses::start(b, owner, id, route, at);
        }
    });
    if id == Follow::default() && trail {
        id = LIVE.with(|live| live.follow(owner, Vec::new(), true));
    }
    id
}

/// Unlinked clocks keep their own source lifetime after an animation ends.
pub(super) fn tick(owner: u32, dt: f32) {
    pulses::advance(owner, Follow::default(), None, dt)
}

pub(super) fn pose(owner: u32, ticket: Ticket, pos: [f32; 3], angles: [u16; 3]) -> bool {
    if !LIVE.with(|live| live.valid(owner, ticket)) {
        return false;
    }
    unsafe { particle::pose_world_unit(ticket.address, pos, angles) }
    true
}

/// Each layer maintains its own age. No clones or allocations on the frame path.
pub(super) fn advance(owner: u32, id: Follow, pos: [f32; 3], angles: [u16; 3], step: f32) -> bool {
    if id == Follow::default() {
        return false;
    }
    let mut i = 0;
    while let Some(t) = LIVE.with(|live| live.layer(owner, id, i)) {
        pose(owner, t, pos, angles);
        i += 1;
    }
    pulses::advance(owner, id, Some(pulses::Pose(pos, angles)), step);
    LIVE.with(|live| live.trail(owner, id, step))
}

pub fn end(owner: u32, id: Follow) {
    if id == Follow::default() {
        return;
    }
    pulses::retire(owner, Some(id));
    if let Some(group) = LIVE.with(|live| live.detach(owner, id)) {
        for ticket in group {
            stop(owner, ticket);
        }
    }
}

pub(super) fn stop(owner: u32, ticket: Ticket) -> bool {
    if !LIVE.with(|live| live.take(owner, ticket)) {
        return false;
    }
    unsafe { particle::stop_unit(ticket.address) }
    true
}

pub(super) fn clear(owner: u32) -> usize {
    pulses::retire(owner, None);
    let tickets = LIVE.with(|live| live.retire(owner));
    // One stop can synchronously release another unit. Check each ticket again.
    tickets
        .into_iter()
        .filter(|&ticket| stop(owner, ticket))
        .count()
}
