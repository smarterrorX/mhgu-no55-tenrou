//! Differentiate an attack's serial from a visual emitter. The native
//! contact's lifetime runs in scene time even when its owner plays faster.
use super::beams::Beam;
use super::*;
use mhgu_sdk::hunter::party::{Member, Roster};

#[derive(Clone, Copy)]
enum Track {
    Static,
    Cloud {
        released: Option<f32>,
    },
    Dive,
    /// A single swept GU sphere represents the current capsule.
    Ray(Path),
    /// The same contact follows a linear path without renewing its serial.
    Shard(Point),
    /// 145:4 descends to the floor and creates a separate 145:5.
    Rain {
        ground: f32,
        acceleration: f32,
    },
    /// Two independently progressing endpoints of 145:18.
    Fan,
    /// 11241190 and 11241E40 renew a serial on each 30 Hz step.
    Pulse(Option<Member>),
}

pub(super) struct Live {
    id: Option<u32>,
    fx: effects::Follow,
    mark: Option<status::Mark>,
    row: u16,
    origin: Point,
    yaw: u16,
    scale: f32,
    age: f32,
    delay: f32,
    end: f32,
    track: Track,
}

impl Live {
    fn new(
        row: u16,
        origin: Point,
        yaw: u16,
        scale: f32,
        delay: f32,
        end: f32,
        track: Track,
    ) -> Self {
        Self {
            id: None,
            fx: Default::default(),
            mark: None,
            row,
            origin,
            yaw,
            scale,
            age: 0.,
            delay,
            end,
            track,
        }
    }

    pub(super) fn contact(&self) -> Option<status::Mark> {
        self.id.and(self.mark)
    }

    fn enqueue(mut self, ctx: &MonsterContext<'_>) {
        self.mark = status::mark(ctx, self.row);
        with_state(ctx, |s| s.volleys.hits.push(self));
    }

    fn cancel(&mut self, ctx: &MonsterContext<'_>) {
        if let Some(id) = self.id.take() {
            ctx.cancel_world_attack(id);
        }
    }

    pub(super) fn retire(&mut self, ctx: &MonsterContext<'_>) {
        self.cancel(ctx);
        effects::end(ctx.actor_address(), self.fx);
    }

    fn create(&mut self, ctx: &mut MonsterContext<'_>, p: Point, elapsed: f32) -> bool {
        self.id = ctx.spawn_world_attack(&WorldAttack {
            row: self.row,
            position: p,
            yaw: self.yaw,
            scale: self.scale,
            delay: 0.,
            elapsed,
            damage_flags: 0,
        });
        self.id.is_some()
    }

    // Cancel the previous segment before submitting this instant's two ends.
    // MWD1 preserves owner attribution and serial across both calls.
    fn capsule(&self, ctx: &MonsterContext<'_>, a: Point, b: Point, radius: Option<f32>) -> bool {
        let Some(id) = self.id else { return false };
        ctx.sustain_world_attack(id, a);
        if let Some(r) = radius {
            // This extension is optional on older providers. Do not widen
            // the contact by resetting the serial if it is unavailable.
            ctx.set_world_sphere_radius(id, r);
        }
        ctx.sustain_world_attack_swept(id, b)
    }

    pub(super) fn advance(&mut self, ctx: &mut MonsterContext<'_>, dt: f32) -> bool {
        let before = self.age;
        if dt.is_finite() && dt > 0. {
            self.age += dt;
        }
        if let Track::Pulse(target) = self.track {
            // Account for every elapsed source step. Retire each opportunity
            // before opening its successor; never bill two contacts for a
            // single GU collision pass after a slow frame.
            let n = beams::due(before, self.age, self.delay, self.end);
            if n > 0 {
                let point = if let Some(who) = target {
                    let Some(p) = hunter_joint(who) else {
                        return false;
                    };
                    p
                } else {
                    self.origin
                };
                for _ in 0..n {
                    self.cancel(ctx);
                    if !self.create(ctx, point, self.delay) {
                        return false;
                    }
                }
            }
            return self.age < self.end;
        }
        if self.age >= self.end {
            return false;
        }
        let elapsed = self.age - self.delay;
        if let Track::Ray(path) = self.track {
            return self.ray_tick(ctx, path, before);
        }
        if elapsed < 0. {
            return true;
        }
        let tick = (elapsed * 0.5) as u32;
        let yaw = Angle::from_units(self.yaw);
        match self.track {
            Track::Static => true,
            Track::Cloud { released } => {
                let release = if let Some(at) = released {
                    at
                } else {
                    // HD 11223C60. Do not liberate the held shards merely
                    // because a different attack also crosses frame 84.
                    if ctx.character().packed_motion() != 80
                        || ctx.character().motion_sample() < 84.
                    {
                        return self.age < 600.;
                    }
                    self.track = Track::Cloud {
                        released: Some(self.age),
                    };
                    self.age
                };
                let n = ((self.age - release) * 0.5) as u32 as f32;
                let mut p = self.origin;
                p[1] -= 7.5 * n * (n + 1.);
                let Some(at) = ground(ctx, p) else {
                    return false;
                };
                effects::follow(ctx, self.fx, p, self.yaw);
                if p[1] <= at[1] {
                    // Landing is a separate effect, not a second source hit
                    // or a new copy of the initial cloud particle.
                    effects::cloud_landing(ctx, at);
                    if let Some(id) = self.id {
                        ctx.sustain_world_attack(id, at);
                        ctx.set_world_sphere_radius(id, 250.);
                        self.end = self.age + 6.;
                        self.track = Track::Static;
                        effects::end(ctx.actor_address(), self.fx);
                        self.fx = Default::default();
                        return true;
                    }
                    return false;
                }
                if self.id.is_none() && !self.create(ctx, p, 0.) {
                    return false;
                }
                let Some(id) = self.id else {
                    return false;
                };
                ctx.sustain_world_attack_swept(id, p)
            }
            Track::Dive => {
                // 11220BD0/11223540 advance with the live descending
                // owner (action 1118). Impact must cross terrain first.
                if ctx.character().packed_motion() != 118 {
                    return self.id.is_none();
                }
                let mut p = self.origin;
                p[1] = ctx.character().position()[1] - 1000.;
                let Some(at) = ground(ctx, self.origin) else {
                    return false;
                };
                if p[1] <= at[1] {
                    let row = legacy(ctx, 2, 10);
                    fixed(ctx, 132, 2, row, at, 80., 8., 18.);
                    return false;
                }
                if self.id.is_none() && !self.create(ctx, p, 0.) {
                    return false;
                }
                let Some(id) = self.id else {
                    return false;
                };
                ctx.sustain_world_attack_swept(id, p)
            }
            Track::Ray(..) => false,
            Track::Pulse(_) => false,
            Track::Fan => {
                let ends = fan(tick);
                let at = |z| world_offset(self.origin, yaw, [0., 0., z]);
                self.capsule(ctx, at(ends.0), at(ends.1), None)
            }
            Track::Rain {
                ground,
                acceleration,
            } => {
                let n = tick as f32;
                let mut p = self.origin;
                // 1121D620 updates speed first, then position. 11240E40
                // checks the previous height and launches the ground child.
                p[1] += acceleration * n * (n + 1.) * 0.5;
                if p[1] <= ground {
                    p[1] = ground;
                    fixed(ctx, 145, 5, ATTACK_SDT_5.0, p, 1., 0., 16.);
                    return false;
                }
                // 1123EFA0 replaces the fixed eight-sample HDE delay with
                // the instance's EMD delay, which was already consumed above.
                if self.id.is_none() && !self.create(ctx, p, 8.) {
                    return false;
                }
                let Some(id) = self.id else { return false };
                ctx.sustain_world_attack(id, p);
                true
            }
            Track::Shard(velocity) => {
                let Some(id) = self.id else { return false };
                let p = core::array::from_fn(|i| self.origin[i] + velocity[i] * elapsed * 0.5);
                effects::follow(ctx, self.fx, p, self.yaw);
                if velocity[1] < 0. && ground(ctx, p).is_some_and(|floor| p[1] <= floor[1]) {
                    return false;
                }
                ctx.sustain_world_attack_swept(id, p)
            }
        }
    }

    fn ray_tick(&mut self, ctx: &mut MonsterContext<'_>, mut path: Path, before: f32) -> bool {
        let body = ctx.character();
        if body.packed_motion() != path.clip
            || (path.beam == Beam::Plunge && body.motion_sample() >= 226.)
        {
            return false;
        }
        let Some(life) = crate::Instance::of(ctx) else {
            return false;
        };
        let tick = (self.age * 0.5) as u32;
        let previous = (before * 0.5) as u32;
        let steps = tick.saturating_sub(previous);
        let Some(pose) = path.pose(ctx, steps) else {
            return false;
        };
        self.track = Track::Ray(path);
        if !life.current() {
            return false;
        }
        if self.age > before {
            effects::follow(ctx, self.fx, pose.origin, pose.angles);
            // HD uses a global even tick. Start our two-tick cadence at
            // emission, independent of the number of GU draw updates.
            if path.beam == Beam::Breath && tick / 2 != previous / 2 && life.current() {
                effects::beam_tail(ctx, pose.origin, pose.angles[1]);
            }
        }
        if !life.current() {
            return false;
        }
        if self.age < self.delay {
            return true;
        }

        let Some((from, to)) = pose.ends(path.beam, tick) else {
            return false;
        };
        let radius = path.beam.radius(tick);
        if !radius.is_finite() || radius <= 0. {
            return false;
        }
        // Only 112237E6 and 11225046 renew the shell's serial. Direction,
        // active shape and status still go through GU on every client.
        if path.beam.renews() && steps > 0 {
            self.cancel(ctx);
        }
        if self.id.is_none() {
            self.yaw = pose.angles[1];
            // Delay already elapsed. Only the dedicated SDT 1 row has
            // a nonzero on-disk delay which GU must not charge again.
            let paid = if path.beam == Beam::Plunge { 8. } else { 0. };
            if !self.create(ctx, from, paid) || !life.current() {
                return false;
            }
        }
        self.capsule(ctx, from, to, Some(radius))
    }
}

// HD 11241260. +212 is a sample counter, incremented by two per source tick.
// Keep both endpoints in order. Do not fill the whole path from the origin.
fn fan(tick: u32) -> (f32, f32) {
    let head = match tick {
        0 => 0.,
        1 => 600.,
        _ => 1400. + (tick.min(7) - 2) as f32 * 900.,
    };
    let tail = tick.min(9).saturating_sub(3) as f32 * 900.;
    (tail, head)
}

fn hunter_joint(who: Member) -> Option<Point> {
    let hunter = unsafe { who.hunter() }?;
    if !(hunter.is_quest() && hunter.area() == 1 && unsafe { hunter.is_alive() }) {
        return None;
    }
    hunter
        .character()
        .joint_position(2)
        .filter(|p| p.iter().all(|v| v.is_finite()))
}

#[derive(Clone, Copy)]
struct Path {
    clip: u16,
    beam: Beam,
    launch: Point,
    heading: u16,
    roll: u16,
    sweep: beams::Sweep,
}

struct Pose {
    origin: Point,
    angles: [u16; 3],
    endpoints: Option<(Point, Point)>,
}

fn axis(origin: Point, [pitch, yaw, _]: [u16; 3], distance: f32) -> Point {
    let (sin, cos) = Angle::from_units(pitch).sin_cos();
    world_offset(
        origin,
        Angle::from_units(yaw),
        [0., -sin * distance, cos * distance],
    )
}

impl Pose {
    fn ends(&self, beam: Beam, tick: u32) -> Option<(Point, Point)> {
        if let Some(ends) = self.endpoints {
            return Some(ends);
        }
        let (near, far) = match beam {
            // 11220C30 checks the previous XZ distance after advancing.
            Beam::Frontal => (1000., 1000. * (tick + 2).min(9) as f32),
            Beam::Side => (0., 7000.),
            Beam::Breath => (0., 1600. * (tick + 1).min(5) as f32),
            Beam::Plunge => (0., 5000.),
            Beam::Sweep => return None,
        };
        Some((
            axis(self.origin, self.angles, near),
            axis(self.origin, self.angles, far),
        ))
    }
}

fn direction(x: f32, z: f32) -> Option<u16> {
    let len = x * x + z * z;
    if !len.is_finite() || len < f32::EPSILON {
        return None;
    }
    Some(((libm::atan2f(x, z) * (65536. / core::f32::consts::TAU) + 0.5) as i32) as u16)
}

impl Path {
    fn pose(&mut self, ctx: &MonsterContext<'_>, steps: u32) -> Option<Pose> {
        let body = ctx.character();
        let mut endpoints = None;
        let (origin, angles) = match self.beam {
            Beam::Frontal => {
                // Keep the launched axis fixed, but retire its collision
                // if GU has released the skeleton while changing areas.
                joint(ctx, 35)?;
                (self.launch, [0, self.heading, 0])
            }
            Beam::Plunge => effects::beam(ctx, 145, 1)?,
            Beam::Sweep => {
                let m = body.joint_transform(35)?;
                let projection = libm::sqrtf(m[8] * m[8] + m[10] * m[10]);
                let reach = self.sweep.advance(projection, steps);
                let point = |z| particle::transform_offset(&m, [0., 0., z]);
                let (a, b) = (point(1000.), point(reach));
                if !a.iter().chain(&b).all(|x| x.is_finite()) {
                    return None;
                }
                endpoints = Some((a, b));
                effects::beam(ctx, 132, 39)?
            }
            // 11221020 applies the previous yaw to the last offset before
            // 11221200 selects the new direction from J36. 1101 != 1047.
            Beam::Side => {
                self.roll = self
                    .roll
                    .wrapping_add(self.heading.wrapping_mul(steps as u16));
                let base = joint(ctx, 38)?;
                let start = axis(base, [0, self.roll, 0], 200.);
                let m = body.joint_transform(36)?;
                self.heading = direction(-m[10], m[8])?.wrapping_add(0x2aab);
                (start, [0, self.heading, 0])
            }
            // 1129CDF0. The F110 audio is on J39, not this contact's J37.
            Beam::Breath => {
                let m = body.joint_transform(37)?;
                let p = particle::transform_offset(&m, [0., -100., 125.]);
                let yaw = direction(m[8], m[10])?;
                (p, [182, yaw, 0])
            }
        };
        origin.into_iter().all(f32::is_finite).then_some(Pose {
            origin,
            angles,
            endpoints,
        })
    }
}

pub(super) fn ray(ctx: &mut MonsterContext<'_>, clip: u16, beam: Beam, row: u16) {
    let Some(life) = crate::Instance::of(ctx) else {
        return;
    };
    let launch = if beam == Beam::Frontal {
        let Some(p) = joint(ctx, 35) else { return };
        p
    } else {
        [0.; 3]
    };
    let heading = ctx.yaw();
    let mut path = Path {
        clip,
        beam,
        launch,
        heading,
        roll: heading,
        sweep: beams::Sweep::new(),
    };
    let Some(pose) = path.pose(ctx, u32::from(beam == Beam::Sweep)) else {
        return;
    };
    // The tracking beam advances once on emission, before its first active
    // collision. This state is kept independently of FX allocation.
    let slot = ctx.current_action().slot;
    let speed = with_state(ctx, |s| s.brain.speed(slot));
    let (delay, end) = beam.window(speed);
    let mut shot = Live::new(
        row,
        pose.origin,
        pose.angles[1],
        1.,
        delay,
        end,
        Track::Ray(path),
    );
    let (family, source) = beam.source();
    shot.fx = effects::impact(ctx, family, source, pose.origin, pose.angles);
    if !life.current() {
        return;
    }
    if beam == Beam::Breath {
        effects::beam_tail(ctx, pose.origin, pose.angles[1]);
    }
    if life.current() {
        shot.enqueue(ctx);
    }
}

pub(super) fn fixed(
    ctx: &mut MonsterContext<'_>,
    family: u16,
    source: u16,
    row: u16,
    p: Point,
    scale: f32,
    delay: f32,
    lifetime: f32,
) {
    let yaw = ctx.yaw();
    if let Some(id) = fire(ctx, row, p, yaw, scale, delay) {
        let mut shot = Live::new(
            row,
            p,
            yaw,
            scale,
            delay,
            lifetime + delay + 4.,
            Track::Static,
        );
        shot.id = Some(id);
        shot.fx = effects::impact(ctx, family, source, p, yaw);
        shot.enqueue(ctx);
    }
}

pub(super) fn shard(
    ctx: &mut MonsterContext<'_>,
    source: u16,
    row: u16,
    p: Point,
    direction: Angle,
    speed: Point,
    scale: f32,
    life: f32,
) {
    let velocity = world_offset([0.; 3], direction, speed);
    let mut shot = Live::new(
        row,
        p,
        direction.units(),
        scale,
        0.,
        life,
        Track::Shard(velocity),
    );
    if shot.create(ctx, p, 0.) {
        shot.fx = effects::impact(ctx, 132, source, p, direction.units());
        shot.enqueue(ctx);
    }
}

pub(super) fn cloud(ctx: &MonsterContext<'_>, p: Point, scale: f32) {
    let mut cloud = Live::new(
        legacy(ctx, 8, 4),
        p,
        ctx.yaw(),
        scale,
        0.,
        650.,
        Track::Cloud { released: None },
    );
    cloud.fx = effects::impact(ctx, 132, 8, p, ctx.yaw());
    cloud.enqueue(ctx);
}

pub(super) fn dive(ctx: &MonsterContext<'_>) {
    // st398 (10844,15736) in m74's translated frame.
    Live::new(
        legacy(ctx, 1, 300),
        [-114., 6000., -257.],
        ctx.yaw(),
        15. * super::common::multiplier(ctx),
        180.,
        600.,
        Track::Dive,
    )
    .enqueue(ctx);
}

pub(super) fn markers(clip: u16, out: &mut Vec<u32>) {
    super::common::markers(clip, out);
    out.extend_from_slice(match clip {
        47 => &[110],
        135 => &[134, 156, 158, 160, 162, 164, 166, 168, 170, 172, 174, 184],
        136 => &[246],
        137 => &[100, 108, 164, 178],
        138 => &[96, 202],
        140 => &[
            60, 88, 96, 100, 104, 108, 112, 116, 120, 124, 128, 132, 136, 140, 144,
        ],
        142 => &[204, 360],
        _ => &[],
    });
}

pub(super) fn event(ctx: &mut MonsterContext<'_>, clip: u16, stamp: u32) {
    let yaw = Angle::from_units(ctx.yaw());
    let origin = ctx.character().position();
    match (clip, stamp) {
        (47, 110) => ray(ctx, clip, Beam::Breath, ATTACK_BEAM_62_328.0),
        (135, 134) => ray(ctx, clip, Beam::Plunge, ATTACK_RAY_145.0),
        (135, n @ 156..=174) if n % 2 == 0 => {
            let step = 1 + (n - 156) / 2;
            if let Some(base) = joint(ctx, 35)
                && let Some(p) = ground(ctx, world_offset(base, yaw, [0., 0., 800. * step as f32]))
            {
                fixed(ctx, 145, 2, ATTACK_SDT_2.0, p, 6.5, 0., 28.);
            }
        }
        (135, 184) => {
            for offset in &EMD[21..=30] {
                let [x, z, y, _] = offset.floats;
                let p = world_offset(origin, yaw, [x, y, z]);
                let Some(at) = ground(ctx, p) else { continue };
                let [delay, time, _, _] = offset.shorts;
                let ticks = time.max(1) as f32;
                let acceleration = -4. * (p[1] - at[1]) / (ticks * ticks);
                let delay = (delay.max(0) / 2 * 2) as f32;
                Live::new(
                    ATTACK_SDT_4.0,
                    p,
                    yaw.units(),
                    1.,
                    delay,
                    delay + 200.,
                    Track::Rain {
                        ground: at[1],
                        acceleration,
                    },
                )
                .enqueue(ctx);
            }
        }
        (136, 246) => {
            if let Some(roster) = unsafe { Roster::current() } {
                for who in roster.iter() {
                    if let Some(p) = hunter_joint(who) {
                        effects::impact(ctx, 145, 15, p, yaw.units());
                        Live::new(
                            ATTACK_SDT_15.0,
                            p,
                            yaw.units(),
                            8.,
                            8.,
                            30.,
                            Track::Pulse(Some(who)),
                        )
                        .enqueue(ctx);
                    }
                }
            }
        }
        (137, 100) => status::open(ctx, Primary, ATTACK_SDT_27.0),
        (137, 108) => {
            super::common::event(ctx, clip, stamp);
            if let Some(p) = joint(ctx, 18).and_then(|v| ground(ctx, v)) {
                for offset in [0, 5461, -5460, 10923, -10922] {
                    let angle = yaw.offset(offset).units();
                    let mut shot = Live::new(ATTACK_SDT_18.0, p, angle, 4., 4., 24., Track::Fan);
                    if shot.create(ctx, p, 0.) {
                        shot.fx = effects::impact(ctx, 145, 18, p, angle);
                        shot.enqueue(ctx);
                    }
                }
            }
        }
        (137, 164) => status::open(ctx, Primary, ATTACK_SDT_28.0),
        (137, 178) => {
            if let Some(base) = joint(ctx, 0)
                && let Some(p) = ground(ctx, world_offset(base, yaw, [0., 0., 400.]))
            {
                fixed(ctx, 145, 14, ATTACK_SDT_14.0, p, 15., 0., 22.);
            }
        }
        (138, 96) => fixed(ctx, 145, 6, ATTACK_SDT_6.0, origin, 1., 0., 20.),
        (138, 202) => fixed(ctx, 145, 7, ATTACK_SDT_7.0, origin, 1., 0., 18.),
        (140, 60) => {
            if let Some(p) = joint(ctx, 30).and_then(|v| ground(ctx, v)) {
                fixed(ctx, 145, 9, ATTACK_SDT_9.0, p, 5., 0., 20.);
            }
        }
        (140, 88) => status::open(ctx, Secondary, ATTACK_SDT_10.0),
        (140, n @ 96..=144) if n % 4 == 0 => {
            if let Some(matrix) = ctx.character().joint_transform(1) {
                let (reach, mul) = match crate::charge(ctx) {
                    4 => (27.5, 1.1),
                    5 => (55., 1.2),
                    6 => (110., 1.4),
                    _ => (0., 1.),
                };
                let offset = -1000. * ctx.character().scale()[2] - reach;
                let delta = [matrix[8] * offset, matrix[9] * offset, matrix[10] * offset];
                let point = world_offset(
                    [matrix[12], matrix[13], matrix[14]],
                    Angle::from_radians(1.2217305),
                    delta,
                );
                if let Some(p) = ground(ctx, point) {
                    let a = Angle::from_radians(libm::atan2f(matrix[8], matrix[10])).offset(-20025);
                    let row = ATTACK_SDT_16.0;
                    if let Some(id) = fire(ctx, row, p, a.units(), 5.5 * mul, 0.) {
                        let mut shot =
                            Live::new(row, p, a.units(), 5.5 * mul, 0., 24., Track::Static);
                        shot.id = Some(id);
                        shot.fx = effects::impact(ctx, 145, 16, p, a.units());
                        shot.enqueue(ctx);
                    }
                }
            }
            if n == 96 {
                status::open(ctx, Primary, ATTACK_SDT_17.0);
            }
        }
        (142, 204) => {
            if let Some(p) = joint(ctx, 0) {
                effects::impact(ctx, 145, 24, p, yaw.units());
                Live::new(
                    ATTACK_SDT_24.0,
                    p,
                    yaw.units(),
                    18.,
                    10.,
                    32.,
                    Track::Pulse(None),
                )
                .enqueue(ctx);
            }
        }
        (142, 360) => {
            if let Some(p) = joint(ctx, 0) {
                fixed(ctx, 145, 25, ATTACK_SDT_25.0, p, 18., 0., 22.);
            }
        }
        _ => super::common::event(ctx, clip, stamp),
    }
}
