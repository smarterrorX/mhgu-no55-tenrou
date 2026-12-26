//! MOT sample schedule and shell dispatch. Simulation lives in the parent module.
use super::*;

// Irregular ground contacts include 140/74 between two four-sample
// intervals. Generate regular series from one source, including all
// 36 eruption offsets supplied by em167, in the same order.
fn repeated(clip: u16) -> &'static [u32] {
    const fn series<const N: usize>(first: u32, stride: u32) -> [u32; N] {
        let mut times = [0; N];
        let mut i = 0;
        while i < N {
            times[i] = first + stride * i as u32;
            i += 1;
        }
        times
    }
    match clip {
        96 => &[136, 138, 140, 142, 144, 146, 150, 154],
        100 => const { &series::<14>(74, 6) },
        140 => &[60, 64, 68, 72, 74, 76, 80, 84, 88, 92, 96, 100, 104],
        145 | 146 => const { &series::<6>(166, 6) },
        147 => const { &series::<{ ERUPTIONS.len() }>(430, 4) },
        _ => &[],
    }
}

// Both wing joints emit SDT 15 together once for these motions.
fn wing_strike(clip: u16) -> Option<u32> {
    Some(match clip {
        90 => 330,
        101 => 336,
        107 => 140,
        108 => 236,
        132 | 134 => 210,
        136 => 390,
        137 => 196,
        145 | 146 => 260,
        147 => 610,
        _ => return None,
    })
}

fn single(clip: u16) -> &'static [u32] {
    match clip {
        26 => &[30],
        90 => &[66, 72, 244, 246],
        91 => &[94, 96],
        93 => &[268, 362, 366],
        96 => &[86],
        100 => &[56, 58, 158],
        101 => &[106, 166],
        107 => &[6],
        108 => &[74, 184],
        132 | 134 => &[6],
        136 => &[240],
        137 => &[54, 126],
        138 => &[92, 196, 200],
        140 => &[32, 56],
        143 => &[30, 34, 40],
        145 | 146 => &[70, 180],
        147 => &[176, 198, 410],
        _ => &[],
    }
}

pub fn samples(clip: u16) -> Vec<u32> {
    let mut times = Vec::from(single(clip));
    times.extend(wing_strike(clip));
    if let Some((start, last)) = timing::roar_span(clip) {
        for age in 0..=last {
            if timing::roar_layers(age).contains(&true) {
                times.push(start + 2 * age);
            }
        }
    }
    times.extend_from_slice(repeated(clip));
    times.extend(timing::claws(clip).iter().map(|&(_, end)| end));
    for &(start, end, _) in timing::beams(clip) {
        times.extend([start, end]);
    }
    times
}

pub fn ambient(ctx: &MonsterContext<'_>, step: u8, clip: u16) {
    if step % 10 == 0
        && let Some(p) = joint(ctx, 37, [0., -100., 150.])
    {
        emit(ctx, FX_1401_23, p);
    }
    let id = match step {
        0 => 8,
        7 => 13,
        15 => 26,
        22 => 31,
        _ => return,
    };
    let sample = crate::pose::sample(clip, ctx.character().motion_sample());
    if sample >= 6.
        && timing::claws(clip)
            .iter()
            .any(|&(joint, end)| joint == id && sample < end as f32)
    {
        return;
    }
    if let Some(p) = ctx.character().joint_position(id)
        && let Some(q) = floor(ctx, p)
        && (p[1] - q[1]).abs() < 50.
    {
        emit(ctx, FX_1401_21, q);
    }
}

// 111A90A0 uses common 154:7. The joint-18 helper 111A9120
// projects to the floor before the shell is created.
fn tremor(ctx: &mut MonsterContext<'_>, p: Point, scale: f32) {
    let row = if crate::settings::current() {
        ATTACK_ZENITH_TREMOR
    } else {
        ATTACK_TREMOR
    };
    contact(ctx, row, p, ctx.yaw(), scale);

    // HD 101EE910: only the main shock follows the supplied contact.
    // Place the eight satellites around the actor, in world directions.
    let mut batch = units::Batch::default();
    let mut burst = |fx, position, yaw| {
        batch.emit(
            ctx,
            0,
            fx,
            Anchor::ScaledWorld {
                position,
                angles: [0, yaw, 0],
                scale,
            },
        );
    };
    burst(FX_3504_10, p, ctx.yaw());
    let root = ctx.character().position();
    for i in 0..8 {
        let yaw = i << 13;
        let pos = world_offset(root, Angle::from_units(yaw), [0., 0., 800. * scale]);
        burst(FX_3504_11, pos, yaw);
    }
}

// HD 101F0790 takes a fresh head sample at each emission. The last group
// is projected onto the floor. None of these pulses renew the hit serial.
fn roar_fx(ctx: &mut MonsterContext<'_>, clip: u16, t: u32) {
    let groups = [
        FX_3504_0, FX_3504_1, FX_3504_2, FX_3504_3, FX_3504_4, FX_3504_6,
    ];
    let Some((start, last)) = timing::roar_span(clip) else {
        return;
    };
    if t < start || t > start + last * 2 || (t - start) % 2 != 0 {
        return;
    }
    let layers = timing::roar_layers((t - start) / 2);
    let Some(head) = ctx
        .character()
        .joint_position(38)
        .filter(|_| layers.contains(&true))
    else {
        return;
    };
    if t == start {
        // 111A8E90: two ticks of preparation, five ticks of contact.
        let row = if crate::settings::current() {
            ATTACK_ZENITH_ROAR
        } else {
            ATTACK_ROAR
        };
        if let Some(id) = contact(ctx, row, head, ctx.yaw(), 1.) {
            effects(ctx, |s| s.roar = Some(id));
        }
    }
    let mut batch = units::Batch::default();
    for (group, active) in groups.into_iter().zip(layers) {
        if !active {
            continue;
        }
        if group != FX_3504_6 {
            batch.emit(ctx, 0, group, Anchor::World(head, ctx.yaw()));
        } else if let Some(p) = floor(ctx, head) {
            batch.emit(ctx, 0, group, Anchor::World(p, ctx.yaw()));
        }
    }
}

pub fn event(ctx: &mut MonsterContext<'_>, clip: u16, t: u32) {
    for &(start, end, kind) in timing::beams(clip) {
        if t == start {
            beam(ctx, clip, start, kind, end);
        }
        if t == end {
            reset(ctx, false);
        }
    }
    for &(j, end) in timing::claws(clip) {
        if end == t
            && let Some(p) = ctx.character().joint_position(j)
        {
            units::stop(ctx.actor_address(), Some(j));
            fracture(ctx, FX_1400_25, p);
        }
    }
    if wing_strike(clip) == Some(t) {
        for (id, x) in [(44, 200.), (48, -200.)] {
            impact(ctx, ATTACK_SDT_15, FX_1401_2, id, [x, 0., 0.]);
        }
        return;
    }
    roar_fx(ctx, clip, t);
    let pulse = repeated(clip).binary_search(&t).ok();
    if pulse.is_none() && !single(clip).contains(&t) {
        return;
    }
    let root = ctx.character().position();
    let yaw = Angle::from_units(ctx.yaw());
    let angle = |degrees: i32| yaw.offset(timing::radial_units(degrees));
    match (clip, t) {
        (107 | 132 | 134, 6) | (90, 246) => tremor(ctx, root, 1.),
        (138, 92) => tremor(ctx, root, 1.2),
        (91, 94) | (100, 58) => {
            if let Some(p) = ctx
                .character()
                .joint_position(18)
                .and_then(|p| floor(ctx, p))
            {
                tremor(ctx, p, if clip == 100 { 0.8 } else { 1. });
            }
        }
        _ => {}
    }
    match (clip, t) {
        (26, 30) => {
            // 10DD9000: row 32 is a fixed sphere at the drop point.
            // The 5x scale is specific to this call, not a monster size.
            contact(ctx, ATTACK_BACKSTEP, root, ctx.yaw(), 5.);
        }
        (90, 66) => {
            for (x, fx) in [(300., FX_1402_16), (-300., FX_1402_17)] {
                if let Some(p) = joint(ctx, 0, [x, 800., 0.]) {
                    emit(ctx, fx, p);
                }
            }
        }
        (90, 72) => {
            for deg in (30..360).step_by(60) {
                let dir = angle(deg);
                wave(ctx, world_offset(root, dir, [0., 0., 900.]), dir, 22);
            }
        }
        (91, 96) | (137, 54) => {
            if let Some(p) = joint(ctx, 18, [0., 0., if clip == 91 { 0. } else { 800. }]) {
                if clip == 91 {
                    fracture(ctx, FX_1400_20, p);
                }
                hit(ctx, ATTACK_SDT_17, FX_1400_22, p);
                for deg in if clip == 91 {
                    [135, 180, -135]
                } else {
                    [30, 0, -30]
                } {
                    wave(ctx, p, angle(deg), 23);
                }
            }
        }
        (93, 268 | 362) => {
            hit(ctx, ATTACK_SDT_24, FX_1401_6, root);
            if t == 268 {
                impact(ctx, ATTACK_SDT_25, FX_1400_20, 31, [0.; 3]);
            }
        }
        (93, 366) => impact(ctx, ATTACK_SDT_26, FX_1400_20, 26, [0.; 3]),
        (96, 86) => {
            if let Some(p) = joint(ctx, 0, [0., 0., -200.])
                && let Some(m) = ctx.character().joint_transform(3)
            {
                world(
                    ctx,
                    0,
                    FX_1402_9,
                    ground(ctx, p),
                    crate::actor::angle(m[8], m[10]).units(),
                );
            }
        }
        (96 | 140, _) if pulse.is_some() => terrain::tail(ctx, clip),
        (100, 56) => impact(ctx, ATTACK_SDT_29, FX_1400_20, 18, [300., 0., 800.]),
        (100, _) if pulse.is_some() => impact(ctx, ATTACK_SDT_30, FX_1400_25, 18, [0.; 3]),
        (100, 158) => impact(ctx, ATTACK_SDT_31, FX_1400_13, 18, [0.; 3]),
        (101, 106) => impact(ctx, ATTACK_SDT_32, FX_1400_20, 31, [0., 0., -900.]),
        (101, 166) => impact(ctx, ATTACK_SDT_33, FX_1400_20, 26, [-700., 0., 0.]),
        (107 | 132 | 134, 6) => {
            for j in [31, 26, 13, 8] {
                impact(ctx, ATTACK_SDT_16, FX_1400_20, j, [0.; 3]);
            }
            for j in [31, 26] {
                bind(ctx, FX_1400_27, j, j, None);
            }
        }
        (108, 74) => hit(ctx, ATTACK_SDT_40, FX_1401_10, root),
        (90, 244) | (108, 184) => {
            for j in if clip == 90 { [26, 31] } else { [31, 26] } {
                impact(ctx, ATTACK_SDT_16, FX_1400_20, j, [0.; 3]);
            }
            if clip == 108 {
                tremor(ctx, root, 1.);
            }
        }
        (136, 240) => {
            // HD 1021F1E0 emits this pair during SDT 44 initialization.
            let p = ground(ctx, root);
            emit(ctx, FX_1401_13, p);
            emit(ctx, FX_1401_15, p);
            contact(ctx, ATTACK_SDT_44, p, ctx.yaw(), 1.);
        }
        (137, 126) => {
            if let Some(p) = joint(ctx, 0, [0., 0., 800.]) {
                hit(ctx, ATTACK_SDT_45, FX_1400_15, p);
                tremor(ctx, p, 1.);
            }
        }
        (138, 92) => {
            let p = ground(ctx, root);
            let dir = ctx.yaw();
            effects(ctx, |s| s.rift = Some((p, dir)));
            world(ctx, 46, FX_1400_17, p, dir);
            contact(ctx, ATTACK_SDT_46, p, dir, 1.);
        }
        (138, 196) => hit(ctx, ATTACK_SDT_48, FX_1401_18, root),
        (138, 200) => close_rift(ctx),
        (140, 32) => impact(ctx, ATTACK_SDT_49, FX_1400_20, 31, [0.; 3]),
        (140, 56) => {
            bind(ctx, FX_1401_2, 49, 0, Some([0.; 3]));
            if let Some(p) = ctx.character().joint_position(49) {
                contact(ctx, ATTACK_SDT_50, p, ctx.yaw(), 1.);
            }
        }
        (143, 30) | (145 | 146, 180) => {
            for j in [
                24, 25, 29, 30, 38, 4, 7, 9, 12, 43, 44, 45, 47, 48, 49, 14, 15, 16, 17, 18,
            ] {
                bind(ctx, FX_1402_12, j, 0, Some([0.; 3]));
            }
        }
        (143, 34) => {
            for j in [45, 49] {
                bind(ctx, FX_1401_2, j, 0, Some([0.; 3]));
            }
        }
        (143, 40) => {
            if let Some(p) = joint(ctx, 0, [0., 0., -400.]) {
                contact(ctx, ATTACK_SDT_4, ground(ctx, p), ctx.yaw(), 1.);
            }
        }
        (145 | 146, 70) => {
            if let Some(p) = joint(ctx, 0, [0., 0., -200.]) {
                let dir = angle(if clip == 145 { 45 } else { -45 }).units();
                // 10160A20 turns SDT 4 before requesting the extra flash.
                contact(ctx, ATTACK_SDT_4, ground(ctx, p), dir, 1.);
                world(ctx, 0, FX_1402_10, p, dir);
            }
        }
        (145 | 146, _) if pulse.is_some() => {
            if pulse == Some(0) {
                // 10161360 completes SDT 8 and 4 before 10160840 attaches
                // the wing pair. 10160B50 emits the ground wave last.
                if let Some(p) = joint(ctx, 0, [0., 0., -200.]) {
                    contact(ctx, ATTACK_SDT_4, ground(ctx, p), ctx.yaw(), 1.);
                }
                for j in [45, 49] {
                    bind(ctx, FX_1401_2, j, 0, Some([0.; 3]));
                }
            }
            let p = ctx.world_offset([0., 0., 600.]);
            let dir = angle(if clip == 145 { -45 } else { 45 }).units();
            world(ctx, 0, FX_1400_7, p, dir);
        }
        (147, 176 | 198) => {
            let (id, angles) = if t == 176 {
                (44, [50, 90, 130])
            } else {
                (48, [230, 270, 310])
            };
            if let Some(p @ [x, _, z]) = ctx.character().joint_position(id) {
                if let Some(q) = floor(ctx, p) {
                    for (pattern, deg) in angles.into_iter().enumerate() {
                        let child = Branch {
                            pattern: pattern as u8,
                            node: 1,
                        };
                        let bolt = lightning(ctx, child, q, angle(deg));
                        effects(ctx, |s| s.branches.push_back(bolt));
                    }
                }
                // 101616D0 projects the flash separately after all three
                // SDT 14 roots. Callback 667 (1015FF90) probes from Y=1000.
                let probe = [x, 1000., z];
                let y = ctx
                    .character()
                    .floor_at(probe)
                    .filter(|y| y.is_finite())
                    .unwrap_or(probe[1]);
                emit(ctx, FX_1401_24, [x, y, z]);
            }
        }
        (147, 410) => hit(ctx, ATTACK_SDT_13, FX_1400_10, root),
        (147, _) if let Some(index) = pulse => {
            // HD 1021EC20 / 108CBE30 keep the raised probe on a miss.
            // SDT 20 still creates 21 at that point. Do not clamp it to
            // the arena or apply this rule to floor-limited shell chains.
            let p = ctx.world_offset(ERUPTIONS[index]);
            if p.iter().all(|n| n.is_finite()) {
                eruption(ctx, ground(ctx, p), ctx.yaw());
            }
        }
        _ => {}
    }
}
