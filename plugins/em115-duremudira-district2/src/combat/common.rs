//! Family 132 is explicitly selected by 11225CD0 even on an em145 owner.
//! Resolve its direction bank once, preserving the original callback order.
use super::{
    shots::{self, fixed, ray, shard},
    *,
};

pub(super) fn markers(clip: u16, out: &mut Vec<u32>) {
    let events: &[u32] = match clip {
        26 => &[30],
        46 => &[76],
        78 => {
            out.extend((174..=254).step_by(4));
            &[168, 172]
        }
        82 => &[152],
        90 => &[122, 126, 130, 134, 138, 142],
        91 => &[274],
        92 => &[80],
        93 => &[274, 278, 374, 378],
        96 => &[134, 138, 142, 146, 150, 154, 158],
        97 => &[120, 240],
        98 => {
            out.extend((160..240).step_by(2));
            &[]
        }
        99 => &[110],
        101 => &[222],
        107 => &[30],
        108 => &[86, 90],
        123 => &[60],
        124 => &[72],
        125 => {
            out.extend((130..=190).step_by(4));
            &[120]
        }
        132 | 134 => &[60],
        137 => &[108],
        _ => &[],
    };
    out.extend_from_slice(events);
}

// HD 112259B0 multiplies only selected shell radii by the charge scale.
// 10DD25A0 returns a truncated byte for effects which use a discrete tier.
pub(super) fn multiplier(ctx: &MonsterContext<'_>) -> f32 {
    match crate::charge(ctx) {
        level @ 4..=6 => EMD[0].floats[usize::from(level - 4)],
        _ => 1.,
    }
}

fn blast(ctx: &mut MonsterContext<'_>, source: u16, p: Point, scale: f32) {
    let row = legacy(ctx, source, 4);
    fixed(ctx, 132, source, row, p, scale, 0., 6.);
}

// Reuse the authoritative action seed. Do not advance GU's shared random
// stream independently on each machine to place the same ice shards.
fn sample(ctx: &MonsterContext<'_>, frame: u32) -> u32 {
    let mut seed = u32::from(ctx.action_seed()).max(1);
    for _ in 0..=(frame % 37) {
        seed = 176 * seed % 65363;
    }
    seed
}

pub(super) fn event(ctx: &mut MonsterContext<'_>, clip: u16, stamp: u32) {
    let yaw = Angle::from_units(ctx.yaw());
    let origin = ctx.character().position();
    let factor = multiplier(ctx);
    match (clip, stamp) {
        (26, 30) => {
            let row = legacy(ctx, 32, 8);
            fixed(ctx, 132, 32, row, origin, 1., 0., 14.);
        }
        (46, 76) | (82, 152) => {
            if let Some(base) = joint(ctx, 38) {
                let p = world_offset(base, yaw, [0., 0., 400.]);
                let row = legacy(ctx, 28, 300);
                shard(ctx, 28, row, p, yaw, [0., -30., 200.], 2., 598.);
            }
        }
        (78, n @ 168..=254) if n == 168 || n == 172 || n % 4 == 2 && n >= 174 => {
            let i = if n < 174 {
                (n - 168) / 4
            } else {
                2 + (n - 174) / 4
            };
            let dist = [1000., 2000., 3500.][i as usize % 3];
            let mut p = world_offset(origin, yaw.offset((i * 65536 / 20) as i32), [0., 0., dist]);
            p[1] = [1500., 1000., 2500.][sample(ctx, n) as usize % 3];
            shots::cloud(ctx, p, 2. * factor);
        }
        (90, n @ 122..=142) if (n - 122) % 4 == 0 => {
            let row = legacy(ctx, 5, 30);
            // HD 119A25E8. Only the six common, positive MOT samples are
            // real markers. No extra opening contact from adjacent pointers.
            let radius = 1000. + 900. * ((n - 122) / 4) as f32;
            for offset in [16384, -16384, 8192, -8192, 24576, -24576] {
                let p = world_offset(origin, yaw.offset(offset), [0., 0., radius]);
                fixed(ctx, 132, 5, row, p, 2. * factor, 60., 58.);
            }
        }
        (91, 274) => {
            if let Some(base) = joint(ctx, 18) {
                blast(ctx, 16, base, 6.);
                if let Some(p) = ground(ctx, base) {
                    let row = legacy(ctx, 6, 30);
                    for angle in [21845, 27307, 32768, 38229, 43691] {
                        shard(
                            ctx,
                            6,
                            row,
                            p,
                            yaw.offset(angle),
                            [0., 0., 500.],
                            1.5 * factor,
                            58.,
                        );
                    }
                }
            }
        }
        (92, 80) => shots::dive(ctx),
        (93, 274 | 374) if crate::charge(ctx) == 6 => blast(ctx, 27, origin, 30.),
        (93, 278 | 378) | (108, 90) => blast(ctx, 33, origin, 80.),
        (96, n @ 134..=158) if (n - 134) % 4 == 0 => {
            if let Some(p) =
                joint(ctx, 18).and_then(|v| ground(ctx, world_offset(v, yaw, [0., 0., -800.])))
            {
                let row = legacy(ctx, 7, 8);
                fixed(ctx, 132, 7, row, p, 1., 0., 14.);
            }
        }
        (97, 120) => blast(ctx, 16, origin, 10.),
        (97, 240) => {
            for i in 0..10 {
                let p = world_offset(origin, yaw.offset(i * 65536 / 10), [0., 0., 1800.]);
                blast(ctx, 16, p, 6.);
            }
        }
        (98, n @ 160..240) if n % 2 == 0 => {
            if let Some(p) = joint(ctx, 38) {
                let seed = sample(ctx, n);
                let v = [
                    (seed % 100) as f32 - 50.,
                    ((176 * seed % 65363) % 220) as f32 - 150.,
                    450.,
                ];
                let row = legacy(ctx, 15, 300);
                shard(ctx, 15, row, p, yaw, v, 1., 598.);
            }
        }
        (99, 110) | (124, 72) => {
            for &bone in if clip == 99 {
                &[30u16][..]
            } else {
                &[30u16, 25][..]
            } {
                if let Some(p) = joint(ctx, bone).and_then(|v| ground(ctx, v)) {
                    blast(ctx, 16, p, 5.4);
                }
            }
        }
        (101, 222) => {
            let row = legacy(ctx, 9, 20);
            ray(ctx, clip, beams::Beam::Side, row);
        }
        (107, 30) => {
            let row = legacy(ctx, 4, 36);
            ray(ctx, clip, beams::Beam::Frontal, row);
        }
        (108, 86) => {
            let awakening = ctx.current_action().slot == crate::brain::AWAKEN;
            blast(ctx, 27, origin, if awakening { 16. } else { 30. });
        }
        (123, 60) => {
            if let Some(p) = joint(ctx, 26) {
                blast(ctx, 16, world_offset(p, yaw, [0., 0., 200.]), 5.4);
            }
        }
        (125, 120) => {
            let row = legacy(ctx, 38, 50);
            fixed(ctx, 132, 38, row, origin, 6.5, 0., 98.);
        }
        (125, n @ 130..=190) if (n - 130) % 4 == 0 => {
            let i = (n - 130) / 4;
            let dist = [650., 1050., 1200., 850.][i as usize % 4];
            let side = if i % 2 == 0 { -18204 } else { 18204 };
            let p = world_offset(origin, yaw.offset(side), [0., 0., dist]);
            let row = legacy(ctx, 5, 30);
            fixed(ctx, 132, 5, row, p, 2. * factor, 60., 58.);
        }
        (132 | 134, 60) => {
            let row = legacy(ctx, 39, 54);
            ray(ctx, clip, beams::Beam::Sweep, row);
        }
        (137, 108) => {
            if let Some(p) = joint(ctx, 18).and_then(|v| ground(ctx, v)) {
                blast(ctx, 16, p, 6.);
            }
        }
        _ => {}
    }
}
