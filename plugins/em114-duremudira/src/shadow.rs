//! One world-anchored, depth-tested quad per visible monster. It outlives
//! individual attacks and is not part of network or hit detection state.
use alloc::collections::BTreeMap;
use mhgu_sdk::{
    monster::context::MonsterContext,
    particle::{self, Anchor},
    sync::Shared,
};

use crate::port;

struct Shadow {
    unit: u32,
    ground: [f32; 3],
    remaining: u8,
}

static UNITS: Shared<BTreeMap<u32, Shadow>> = Shared::new(BTreeMap::new());

extern "C" fn released(unit: u32) {
    UNITS.with(|units| units.retain(|_, current| current.unit != unit));
}

pub fn remove(actor: u32) {
    if let Some(shadow) = UNITS.with(|units| units.remove(&actor)) {
        // Detach before the synchronous release callback.
        unsafe { particle::stop_unit(shadow.unit) };
    }
}

pub fn update(ctx: &MonsterContext<'_>, visible: bool) {
    let actor = ctx.actor_address();
    let body = ctx.character();
    if !visible || body.area() != 1 || !body.has_model() {
        remove(actor);
        return;
    }
    let [x, _, z] = body.position();
    if !(x.abs() < 3800. && z.abs() < 3800.) {
        remove(actor);
        return;
    }
    // The m71 arena is level. Probe from above its collision floor, never
    // from a flying joint or the hunter's current elevation. Bias away from
    // the terrain to keep the translucent plane out of z fighting.
    // Reuse a confirmed static floor for at most three stationary ticks.
    // Moving in X/Z, a changed GU floor or a special surface forces a probe.
    // Keep positioning the quad on every frame, including turns in place.
    let ground = [x, ctx.ground_height(), z];
    let yaw = ctx.yaw();
    let pose = |unit, floor: f32| unsafe {
        particle::pose_world_unit(unit, [x, floor + 3., z], [0, yaw, 0]);
    };
    if let Some(unit) = UNITS.with(|units| {
        let shadow = units.get_mut(&actor)?;
        if shadow.remaining == 0 || ground != shadow.ground {
            return None;
        }
        shadow.remaining -= 1;
        Some(shadow.unit)
    }) {
        pose(unit, ground[1]);
        return;
    }
    let hit = body.ground_heights([x, 500., z]);
    let floor = hit.map_or(0., |(height, _)| height);
    let sample = |unit| Shadow {
        unit,
        ground,
        remaining: if hit == Some((ground[1], None)) { 3 } else { 0 },
    };
    if !floor.is_finite() {
        remove(actor);
    } else if let Some(unit) = UNITS.with(|units| {
        let shadow = units.get_mut(&actor)?;
        *shadow = sample(shadow.unit);
        Some(shadow.unit)
    }) {
        pose(unit, floor);
    } else if particle::observe_release(released) {
        let position = [x, floor + 3., z];
        // Resource not ready or no free unit: retry on a later monster tick.
        unsafe {
            port::EFFECTS.emit_tracked(port::GROUND_SHADOW, Anchor::World(position, yaw), |unit| {
                UNITS.with(|units| units.insert(actor, sample(unit)));
            })
        }
    }
}
