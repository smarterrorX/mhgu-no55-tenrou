//! One Frontier short-definition controller per parent, independent of the
//! number of PEL layers accepted. Movement comes from the live projectile.
use super::{Follow, batch, layers};
use crate::port;
use alloc::vec::Vec;
use mhfz_sdk::effects::{ChildClock, ChildEmitter};
use mhgu_sdk::{
    geometry::{Angle, world_offset},
    particle::{Anchor, RouteBatch},
    sync::Shared,
};

#[derive(Clone, Copy)]
pub(super) struct Pose(pub [f32; 3], pub [u16; 3]);

struct Pulse {
    owner: u32,
    link: Follow,
    channels: &'static [ChildEmitter],
    clock: ChildClock,
    origin: Pose,
}

#[derive(Clone, Copy)]
struct Birth(usize, [f32; 3]);

impl Birth {
    fn submit(self, b: &mut RouteBatch<'_>, owner: u32) {
        let Self(route, p) = self;
        // The child catalogue for these selectors has no grandchildren.
        layers(b, owner, route, Anchor::World(p, 0), |_| {});
    }
}

impl Pulse {
    fn advance(&mut self, dt: f32, mut send: impl FnMut(Birth)) -> bool {
        let Pose(p, angles) = self.origin;
        self.clock
            .advance(dt, self.channels, f32::INFINITY, |child| {
                // 113D37E0 rotates a world parent's local XYZ by its yaw.
                // 113D19D0 starts a child at this point with identity angles
                // and unit scale. The 107 floor points advance along the beam.
                let origin = if child.offset[0] == 0. && child.offset[2] == 0. {
                    child.world_position(p)
                } else {
                    world_offset(p, Angle::from_units(angles[1]), child.offset)
                };
                send(Birth(child.route, origin))
            })
    }
}

struct Clocks {
    active: Vec<Pulse>,
    scratch: Vec<Birth>,
}

static CLOCKS: Shared<Clocks> = Shared::new(Clocks {
    active: Vec::new(),
    scratch: Vec::new(),
});

pub(super) fn start(b: &mut RouteBatch<'_>, owner: u32, link: Follow, route: usize, at: Anchor) {
    let channels = port::child_tracks(route);
    if channels.is_empty() {
        return;
    }
    let origin = match at {
        Anchor::World(p, yaw) => Pose(p, [0, yaw, 0]),
        Anchor::RotatedWorld(p, angles)
        | Anchor::ScaledWorld {
            position: p,
            angles,
            ..
        } => Pose(p, angles),
        _ => return,
    };
    let mut pulse = Pulse {
        owner,
        link,
        channels,
        clock: ChildClock::default(),
        origin,
    };
    // Both emitters on 1165:34 target 35. Never deduplicate equal keys.
    if pulse.advance(0., |child| child.submit(b, owner)) {
        CLOCKS.with(|c| c.active.push(pulse));
    }
}

pub(super) fn advance(owner: u32, link: Follow, now: Option<Pose>, dt: f32) {
    if !dt.is_finite() || dt <= 0. {
        return;
    }
    let mut due = CLOCKS.with(|c| {
        let Clocks { active, scratch } = c;
        active.retain_mut(|pulse| {
            if pulse.owner != owner || pulse.link != link {
                return true;
            }
            if let Some(pose) = now {
                pulse.origin = pose;
            }
            pulse.advance(dt.min(4.), |child| scratch.push(child))
        });
        if scratch.is_empty() {
            Vec::new()
        } else {
            core::mem::take(scratch)
        }
    });
    if due.is_empty() {
        return;
    }
    // GU may call the release listener synchronously. Submit after unlock.
    batch(|b| {
        for &child in &due {
            child.submit(b, owner)
        }
    });
    due.clear();
    CLOCKS.with(|c| c.scratch = due);
}

pub(super) fn retire(owner: u32, link: Option<Follow>) {
    CLOCKS.with(|c| {
        c.active
            .retain(|p| p.owner != owner || link.is_some_and(|id| id != p.link))
    });
}

pub(super) fn finish() -> usize {
    CLOCKS.with(|c| {
        c.scratch = Vec::new();
        if c.active.is_empty() {
            c.active = Vec::new();
        }
        c.active.len()
    })
}
