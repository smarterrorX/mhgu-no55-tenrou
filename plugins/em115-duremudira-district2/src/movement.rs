//! st398 uses the battle-room origin (10958,15993) for GU coordinates.
//! 10DD26E0 replaces the spawn with (10844,10000,15736) before admission.
use crate::{brain, request, with_state};
use mhgu_sdk::{
    geometry::{Angle, Bearing, world_offset},
    monster::context::MonsterContext,
};

const CENTRE: [f32; 3] = [-114., 0., -257.];
const GATE_YAW: u16 = 0xc000;

#[derive(Default)]
pub struct Flight {
    sky_frames: f32,
    in_air: bool,
    origin: [f32; 3],
    lift: f32,
    spun: f32,
    retreat: f32,
    heading: u16,
}

fn bearing(from: [f32; 3], to: [f32; 3]) -> Bearing {
    Bearing::between_xz((from[0], from[2]), (to[0], to[2]))
}

fn candidates(ctx: &MonsterContext<'_>) -> [Option<[f32; 3]>; 4] {
    ctx.hunter_actors_in_area().map(|hunter| {
        let hunter = hunter?;
        if !hunter.is_quest() || !unsafe { hunter.is_alive() } {
            return None;
        }
        let p = hunter.character().position();
        p.iter().all(|a| a.is_finite()).then_some(p)
    })
}

fn target(ctx: &MonsterContext<'_>) -> Option<(u8, [f32; 3])> {
    let roster = candidates(ctx);
    if let Some(slot) = ctx.primary_hunter()
        && let Some(p) = roster.get(usize::from(slot)).copied().flatten()
    {
        return Some((slot, p));
    }
    let p = ctx.simulation_position();
    roster
        .into_iter()
        .enumerate()
        .filter_map(|(i, v)| v.map(|v| (i as u8, v)))
        .min_by(|a, b| {
            bearing(p, a.1)
                .distance
                .total_cmp(&bearing(p, b.1).distance)
        })
}

fn column(ctx: &mut MonsterContext<'_>, height: f32) {
    ctx.set_local_motion([0.; 3], [0.; 3]);
    ctx.set_flying(true);
    ctx.set_motion_position([CENTRE[0], height, CENTRE[2]]);
    with_state(ctx, |s| s.flight.in_air = true);
}

pub fn ground(ctx: &mut MonsterContext<'_>) {
    if !with_state(ctx, |s| core::mem::take(&mut s.flight.in_air)) {
        return;
    }
    ctx.set_local_motion([0.; 3], [0.; 3]);
    ctx.set_motion_position(CENTRE);
    if ctx.in_active_area() {
        ctx.check_landing(0.);
    }
    ctx.set_flying(false);
    ctx.set_motion_position(CENTRE);
}

pub fn wait(ctx: &mut MonsterContext<'_>, dt: f32) {
    column(ctx, 10000.);
    ctx.set_yaw(Angle::from_units(GATE_YAW));
    let ended = crate::playback::sky(ctx);
    if !dt.is_finite() || dt <= 0. {
        return;
    }
    // Time in the sky includes the pre-admission period without a target.
    // Some off-area owners lack a sampled motion. Never wait beyond its
    // authored end there, or restart it when the eligible hunter changes.
    let played = with_state(ctx, |s| {
        let before = s.flight.sky_frames;
        s.flight.sky_frames = (before + dt).min(brain::SKY_END);
        before
    });
    if !ctx.locally_owned() {
        return;
    }
    let roster = candidates(ctx);
    let Some((slot, point)) = roster
        .into_iter()
        .enumerate()
        .filter_map(|(n, p)| p.map(|p| (n as u8, p)))
        .min_by(|a, b| {
            bearing(CENTRE, a.1)
                .distance
                .total_cmp(&bearing(CENTRE, b.1).distance)
        })
    else {
        return;
    };
    let ready = with_state(ctx, |s| {
        s.elapsed += dt;
        s.target = Some(slot);
        s.aim = GATE_YAW;
        brain::admitted(played, ended, s.elapsed, bearing(CENTRE, point).distance)
    });
    if ready {
        ctx.track_hunter(slot);
        ctx.engage_hunter(slot);
        request(ctx, brain::OPENER);
    }
}

pub fn enter(ctx: &mut MonsterContext<'_>, slot: u8) {
    let yaw = ctx.yaw();
    with_state(ctx, |s| {
        s.flight.retreat = 0.;
        s.flight.heading = yaw;
    });
    if brain::arrival(slot) {
        column(ctx, 10000.);
        ctx.set_yaw(Angle::from_units(GATE_YAW));
    } else if slot == brain::ASCENT {
        column(ctx, 6000.);
    } else if !brain::airborne(slot) {
        ground(ctx);
    }
}

pub fn start(ctx: &mut MonsterContext<'_>, clip: u16) {
    let p = ctx.simulation_position();
    with_state(ctx, |s| {
        s.flight.spun = 0.;
        if clip == 116 || clip == 121 {
            s.flight.origin = p;
            s.flight.lift = s.elapsed;
        }
    });
    if clip == 93 || clip == 141 || clip == 119 {
        ground(ctx);
    }
}

fn inside([x, y, z]: [f32; 3]) -> bool {
    x.abs() <= 2800.
        && z.abs() <= 2770.
        && x.abs() + z.abs() <= 5100.
        && y.is_finite()
        && y >= -500.
}

fn clamp_room(ctx: &mut MonsterContext<'_>) {
    let [x, y, z] = ctx.simulation_position();
    if inside([x, y, z]) {
        return;
    }
    if ![x, y, z].iter().all(|v| v.is_finite()) {
        ctx.set_motion_position(CENTRE);
        return;
    }
    let ratio = (x.abs() / 2800.)
        .max(z.abs() / 2770.)
        .max((x.abs() + z.abs()) / 5100.)
        .max(1.);
    ctx.set_motion_position([x / ratio, y.max(0.), z / ratio]);
}

pub fn aim(ctx: &mut MonsterContext<'_>, slot: u8, dt: f32) {
    if brain::arrival(slot) {
        ctx.set_yaw(Angle::from_units(GATE_YAW));
        return;
    }
    let (clip, sample, aim, speed) =
        with_state(ctx, |s| (s.clip, s.sample, s.aim, s.brain.speed(slot)));
    if ctx.entering_action() {
        return;
    }
    let here = Angle::from_units(ctx.yaw());
    let target = Angle::from_units(aim);
    let limit = brain::turn_step(slot, clip, sample, here.delta_to(target), dt * speed);
    if limit > 0 {
        ctx.set_yaw(here.step_toward(target, limit));
    }
}

// 10E58140 / 10E582C0 set 26 native ticks of travel at -60 per
// source step. The following MOT continues the same slide after 131/133.
fn side_slide(ctx: &mut MonsterContext<'_>, slot: u8, dt: f32) {
    if !matches!(slot, 183 | 184) {
        return;
    }
    let (distance, heading) = with_state(ctx, |s| {
        let current = s.sample;
        let mut step = dt;
        if matches!(s.clip, 131 | 133) && s.flight.spun < 124. && current >= 124. {
            s.flight.retreat = 52.;
            step = ((current - 124.) / s.brain.speed(slot)).clamp(0., dt);
        }
        let frames = step.min(s.flight.retreat);
        s.flight.retreat -= frames;
        (30. * frames, s.flight.heading)
    });
    if distance <= 0. {
        return;
    }
    let origin = ctx.simulation_position();
    let to = world_offset(origin, Angle::from_units(heading), [0., 0., -distance]);
    if inside(to) && !(ctx.in_active_area() && ctx.terrain_blocks_path(origin, to).unwrap_or(false))
    {
        ctx.set_motion_position(to);
    } else {
        with_state(ctx, |s| s.flight.retreat = 0.);
    }
}

pub fn advance(ctx: &mut MonsterContext<'_>, slot: u8, dt: f32) -> bool {
    side_slide(ctx, slot, dt);
    let (clip, sample, spin, elapsed, origin, lift) = with_state(ctx, |s| {
        let delta = brain::spin_delta(s.clip, s.flight.spun, s.sample);
        s.flight.spun = s.sample;
        (
            s.clip,
            s.sample,
            delta,
            s.elapsed,
            s.flight.origin,
            s.flight.lift,
        )
    });
    if spin != 0 {
        ctx.set_yaw(Angle::from_units(ctx.yaw()).offset(spin));
    }
    if brain::arrival(slot) {
        match clip {
            11 => column(ctx, 10000.),
            120 if sample < 40. => column(ctx, 10000. - sample.max(0.) * 250.),
            _ => ground(ctx),
        }
    } else if slot == brain::DESCENT || slot == brain::ICE_DIVE {
        let y = brain::descent_height(elapsed);
        column(ctx, y);
        if y <= 100. {
            ground(ctx);
            return true;
        }
        return false;
    } else if slot == brain::ASCENT {
        column(ctx, 6000.);
    } else if slot == brain::ICE_RISE && matches!(clip, 116 | 117) {
        let t = brain::rise_fraction(elapsed - lift);
        ctx.set_flying(true);
        ctx.set_local_motion([0.; 3], [0.; 3]);
        let goal = [CENTRE[0], 6000., CENTRE[2]];
        ctx.set_motion_position(core::array::from_fn(|i| {
            origin[i] + t * (goal[i] - origin[i])
        }));
        with_state(ctx, |s| s.flight.in_air = true);
    } else if clip == 121 {
        let t = ((sample - 48.) / 52.).clamp(0., 1.);
        let y = ctx.simulation_position()[1];
        ctx.set_motion_position([
            origin[0] + t * (CENTRE[0] - origin[0]),
            y,
            origin[2] + t * (CENTRE[2] - origin[2]),
        ]);
    } else if !brain::airborne(slot) {
        clamp_room(ctx);
    }
    !with_state(ctx, |s| s.flight.in_air)
}

fn obstructed(ctx: &MonsterContext<'_>, from: [f32; 3], offset: f32) -> bool {
    let to = world_offset(from, Angle::from_units(ctx.yaw()), [0., 0., offset]);
    let lift = |[x, y, z]: [f32; 3]| [x, y + 50., z];
    !inside(to)
        || (ctx.in_active_area()
            && ctx
                .terrain_blocks_path(lift(from), lift(to))
                .unwrap_or(false))
}

pub fn decide(ctx: &mut MonsterContext<'_>, slot: u8) -> u8 {
    let (hp, max) = ctx.health();
    let from = ctx.simulation_position();
    let centre = bearing(from, CENTRE);
    let hunt = target(ctx);
    let towards = hunt.map(|(_, p)| bearing(from, p)).unwrap_or(centre);
    let here = Angle::from_units(ctx.yaw());
    let input = brain::Input {
        slot,
        hp: hp as i32,
        max_hp: max as i32,
        distance: towards.distance,
        yaw: here.delta_to(towards.yaw),
        target: hunt.is_some(),
        rear_blocked: obstructed(ctx, from, -crate::port::WALL_PROBE),
    };
    let next = with_state(ctx, |s| {
        s.brain.set_home_distance(centre.distance);
        let next = brain::face_home(s.brain.choose(input), here.delta_to(centre.yaw));
        s.aim = if brain::home(next) {
            centre.yaw.units()
        } else {
            towards.yaw.units()
        };
        s.target = hunt.map(|(i, _)| i);
        next
    });
    if let Some((n, _)) = hunt {
        if ctx.primary_hunter() != Some(n) {
            ctx.track_hunter(n);
            ctx.engage_hunter(n);
        }
        ctx.restore_hunter_detection(n);
    } else {
        ctx.clear_primary_target();
    }
    next
}
