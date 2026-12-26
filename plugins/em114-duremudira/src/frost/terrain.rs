//! Native shell origins and terrain-dependent releases.
use super::*;

// HD 1021EBE0 / 1021EC20 write the probed Y back to the shell.
// 108C5910 reads that same origin for shape 127. A missing st398 cell
// retains the raised probe, unlike a propagating wave (which stops).
pub(super) fn ground(ctx: &MonsterContext<'_>, [x, y, z]: Point) -> Point {
    let probe = [x, y + 1000., z];
    let inside = |n| (8.0..20032.).contains(&n);
    let height = (inside(x + 10958.) && inside(z + 15993.))
        .then(|| ctx.character().floor_at(probe))
        .flatten()
        .filter(|v| v.is_finite())
        .unwrap_or(probe[1]);
    [x, height, z]
}

// 1021E760 and 1015FE30 gate individual ground hits on the segment
// from the current owner to the projected point.
pub(super) fn reachable(ctx: &MonsterContext<'_>, [x, y, z]: Point) -> Option<Point> {
    let root = ctx.character().position();
    let h = ctx.character().floor_at([x, y + 1000., z])?;
    let q = [x, h, z];
    (h > -1000. && h <= root[1] && !ctx.terrain_blocks_path(root, q).unwrap_or(false)).then_some(q)
}

// HD 1021FBE0 creates the visual SDT 47 at SDT 46's saved position,
// both at the release marker and on a motion change. No new attack.
pub(super) fn close_rift(ctx: &MonsterContext<'_>) {
    if let Some((p, yaw)) = effects(ctx, |s| s.rift.take()) {
        units::stop(ctx.actor_address(), Some(46));
        if ctx.in_active_area() && ctx.health().0 > 0 {
            world(ctx, 0, FX_1400_18, p, yaw);
        }
    }
}

const TAIL_DEBRIS_SCALE: f32 = 0.94;

pub(super) fn tail(ctx: &mut MonsterContext<'_>, clip: u16) {
    let offset = if clip == 96 { -1000. } else { -500. };
    if let Some(m) = ctx.character().joint_transform(18) {
        let p = particle::transform_offset(&m, [0., 0., offset]);
        let q = ground(ctx, p);
        // Only 10162A40 (MOT 96) tests 1015FE30 before spawning.
        if clip == 96 && reachable(ctx, [p[0], 0., p[2]]).is_none() {
            return;
        }
        // 1015FEE0 / 1021EF90: 1.2 applies to the effect alone.
        let dir = crate::actor::angle(m[8], m[10]).offset(0x8000).units();
        units::emit(
            ctx,
            0,
            FX_1400_22,
            Anchor::ScaledWorld {
                position: q,
                angles: [0, dir, 0],
                scale: 1.2,
            },
        );
        // Limit the correction to these two tail-origin debris shells.
        // Do not shrink SDT 17 sharing HTS 27 or the attached tail.
        contact(ctx, ATTACK_SDT_28, q, dir, TAIL_DEBRIS_SCALE);
    }
}
