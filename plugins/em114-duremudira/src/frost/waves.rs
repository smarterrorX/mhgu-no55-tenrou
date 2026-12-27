//! Propagating shells. A single wave keeps its initial bearing. The
//! monster's position for the wall check is sampled again at each step.
use super::*;

pub(super) struct Pending {
    remaining: f32,
    row: u8,
    p: Point,
    yaw: u16,
}

const FUSE: f32 = 2. * timing::ERUPT_AFTER as f32;

// HD 1021F960: a warning leaves an independent SDT 21 at the same point.
pub(super) fn eruption(ctx: &MonsterContext<'_>, p: Point, yaw: u16) {
    world(ctx, 0, FX_1402_18, p, yaw);
    effects(ctx, |s| {
        Pending {
            remaining: FUSE,
            row: 21,
            p,
            yaw,
        }
        .queue(&mut s.pending)
    });
}

pub(super) fn wave(ctx: &MonsterContext<'_>, p: Point, yaw: Angle, kind: u8) {
    wave_in(&mut units::Batch::default(), ctx, p, yaw, kind);
}

pub(super) fn wave_in(
    batch: &mut units::Batch,
    ctx: &MonsterContext<'_>,
    p: Point,
    yaw: Angle,
    kind: u8,
) {
    // 1021EF50 / 1021F120 / 1021F180 create the origin immediately.
    // 23 starts at the supplied joint. Its first 17 is owned by the motion.
    let (row, distance, depth) = match kind {
        22 => (20, 900., 5),
        23 => (17, 800., 4),
        37 => (36, 1000., 3),
        43 => (42, 1000., 3),
        _ => return,
    };
    let p = if kind == 23 {
        p
    } else {
        let q = ground(ctx, p);
        if kind == 22 {
            eruption(ctx, q, ctx.yaw());
        } else {
            trail(batch, ctx, row, q, yaw.units());
        }
        q
    };
    // 1021F2E0: the step counter advances even if this particular ray
    // misses the floor or hits a wall. 1199CB64 adds one world unit.
    // The three visual points use the same basis. Keep the authored
    // order, including each delayed point's independent terrain query.
    let forward = matches!(row, 36 | 42).then(|| yaw.sin_cos());
    effects(ctx, |s| {
        for i in 1..=depth {
            let z = i as f32 * distance + 1.;
            let at = match forward {
                Some((sin, cos)) => [p[0] + sin * z, p[1], p[2] + cos * z],
                None => world_offset(p, yaw, [0., 0., z]),
            };
            Pending {
                remaining: 2. * i as f32,
                row,
                p: at,
                yaw: yaw.units(),
            }
            .queue(&mut s.pending);
        }
    });
}

fn trail(batch: &mut units::Batch, ctx: &MonsterContext<'_>, row: u8, p: Point, yaw: u16) {
    // No separate HTS for SDT 36. Neither trail creates another beam.
    let fx = if row == 36 { FX_1400_7 } else { FX_1400_4 };
    batch.emit(ctx, 0, fx, Anchor::World(p, yaw));
}

impl Pending {
    fn queue(self, items: &mut VecDeque<Self>) {
        // Preserve the dispatch order for simultaneous calls, including
        // independent waves that reach their warning frame together.
        let i = items.partition_point(|e| e.remaining <= self.remaining);
        items.insert(i, self);
    }

    fn fire(
        self,
        ctx: &mut MonsterContext<'_>,
        items: &mut VecDeque<Self>,
        batch: &mut units::Batch,
    ) {
        if self.row == 21 {
            let yaw = ctx.yaw();
            world(ctx, 0, FX_1402_14, self.p, yaw);
            contact(ctx, ATTACK_SDT_21, self.p, yaw, 1.);
            return;
        }
        let Some(p) = terrain::reachable(ctx, self.p) else {
            return;
        };
        match self.row {
            20 => {
                world(ctx, 0, FX_1402_18, p, self.yaw);
                Self {
                    row: 21,
                    p,
                    remaining: self.remaining + FUSE,
                    ..self
                }
                .queue(items);
            }
            17 => {
                world(ctx, 0, FX_1400_22, p, self.yaw);
                contact(ctx, ATTACK_SDT_17, p, self.yaw, 1.);
            }
            _ => trail(batch, ctx, self.row, p, self.yaw),
        }
    }
}

pub(crate) fn advance_pending(ctx: &mut MonsterContext<'_>, dt: f32) {
    if dt <= 0. {
        return;
    }
    let Some(mut work) = effects(ctx, |s| {
        (!s.pending.is_empty()).then(|| mem::take(&mut s.pending))
    }) else {
        return;
    };
    // Use one time origin until every deadline crossed by this update
    // has fired. A dropped frame can cover both a warning and a strike.
    let mut batch = units::Batch::default();
    while let Some(event) = work.pop_front_if(|e| timing::elapsed(e.remaining, dt)) {
        event.fire(ctx, &mut work, &mut batch);
    }
    effects(ctx, |s| {
        for e in &mut work {
            e.remaining -= dt;
        }
        s.pending = work;
    });
}
