//! Live hunter selection, turn windows and controller-only action transitions.
use super::{ai, in_ring, state};
use core::cell::OnceCell;
use mhgu_sdk::{
    geometry::{Angle, world_offset},
    monster::{ActionId, TransitionMode, context::MonsterContext},
};

use super::geometry::{bearing, track};

type Target = ([f32; 3], bool);

fn candidate(hunter: mhgu_sdk::hunter::Hunter<'_>) -> Option<([f32; 3], Option<u8>)> {
    // The HP field belongs to uPlayerQuest; exclude lobby actors first.
    if !hunter.is_quest() || !unsafe { hunter.is_alive() } {
        return None;
    }
    let p = hunter.character().position();
    p.iter()
        .all(|v| v.is_finite())
        .then(|| (p, hunter.equipped_weapon()))
}
// GU 1.4 refreshes sEnemy+9644 in 692AC before updating the monsters.
// As in 6946C, a set bit means absent. A departed hunter may still have
// a living character in the area. Read only from the game-thread callback.
pub(crate) fn members() -> u8 {
    unsafe {
        let p = ((forge::mem::text_addr() + 0x1851fe0) as *const u32).read_unaligned();
        if p == 0 {
            return 0;
        }
        !((p + 9644) as *const u8).read() & 15
    }
}

// Only positions and weapon classes survive a query, never native pointers.
// One view per tick. Replicas track credits in case the controller leaves.
pub(super) struct Party {
    pub live: u8,
    roster: OnceCell<Roster>,
}

#[derive(Default)]
struct Roster {
    slots: [Option<Target>; 4],
    eligible: u8,
    weapons: ai::WeaponMasks,
    squared: [f32; 4],
}

impl Party {
    pub fn new() -> Self {
        Self {
            live: members(),
            roster: OnceCell::new(),
        }
    }

    fn roster(&self, ctx: &MonsterContext<'_>) -> &Roster {
        self.roster.get_or_init(|| {
            let mut roster = Roster {
                squared: [f32::INFINITY; 4],
                ..Roster::default()
            };
            let [x, y, z] = ctx.simulation_position();
            for (i, actor) in ctx.hunter_actors_in_area().into_iter().enumerate() {
                let bit = 1 << i;
                if self.live & bit != 0
                    && let Some(hunter) = actor.and_then(candidate)
                {
                    let (position @ [a, b, c], weapon) = hunter;
                    let ranged = ai::ranged::gunner(weapon);
                    roster.squared[i] = (x - a) * (x - a) + (y - b) * (y - b) + (z - c) * (z - c);
                    roster.slots[i] = Some((position, ranged));
                    roster.eligible |= bit;
                    if ranged {
                        roster.weapons.ranged |= bit;
                    } else if matches!(weapon, Some(0..=3 | 7..=9 | 11..=14)) {
                        roster.weapons.melee |= bit;
                    }
                }
            }
            roster
        })
    }

    pub fn approach(&self, ctx: &MonsterContext<'_>) -> (bool, bool) {
        let roster = self.roster(ctx);
        (
            roster.eligible != 0,
            roster
                .slots
                .iter()
                .flatten()
                .any(|(p, _)| ai::home::nearby(*p)),
        )
    }

    // Don't treat a missing class, Prowler or unused w05 as melee.
    pub fn weapons(&self, ctx: &MonsterContext<'_>) -> (u8, u8) {
        let r = self.roster(ctx);
        (r.eligible, r.weapons.melee)
    }

    pub fn present(&self, ctx: &MonsterContext<'_>) -> u8 {
        self.roster(ctx).eligible
    }

    fn hunter(&self, ctx: &MonsterContext<'_>, target: Option<u8>) -> Option<Target> {
        let slot = target.filter(|&i| i < 4 && self.live & (1 << i) != 0)?;
        self.roster(ctx).slots[usize::from(slot)]
    }

    pub fn update_threat(&self, ctx: &MonsterContext<'_>, frames: f32) {
        let roster = self.roster(ctx);
        let from = ctx.simulation_position();
        let yaw = Angle::from_units(ctx.yaw());
        state(ctx, |s| {
            s.threat
                .advance(frames, self.live, s.target, roster.squared);
            if s.brain.is_classic() {
                let mut inside = 0;
                for (i, slot) in roster.slots.iter().enumerate() {
                    if let Some((point, _)) = slot {
                        let b = bearing(from, *point);
                        if ai::Front::contains(b.distance, yaw.delta_to(b.yaw)) {
                            inside |= 1 << i;
                        }
                    }
                }
                s.front.advance(frames, inside);
            }
        });
    }

    // The frame tick only needs a live target. Compute the HD bearing at
    // the actual decision point, after any motion or arena correction.
    pub fn acquire(&self, ctx: &mut MonsterContext<'_>, choose: bool) -> Option<[f32; 3]> {
        self.focus(ctx, choose, None)
    }

    fn focus(
        &self,
        ctx: &mut MonsterContext<'_>,
        choose: bool,
        counter_target: Option<u8>,
    ) -> Option<[f32; 3]> {
        let roster = self.roster(ctx);
        let (eligible, ranged) = (roster.eligible, roster.weapons.ranged);
        let (previous, target) = state(ctx, |s| {
            let keep = s
                .target
                .filter(|&i| !choose && i < 4 && eligible & (1 << i) != 0);
            let next = counter_target.or(keep).or_else(|| {
                s.brain.select_target(
                    &s.threat,
                    eligible,
                    roster.squared,
                    roster.weapons,
                    s.target,
                )
            });
            s.brain
                .set_gunner(next.is_some_and(|i| ranged & (1 << i) != 0));
            (s.target, next)
        });
        let Some(target) = target else {
            if previous.is_some() {
                state(ctx, |s| s.target = None);
                ctx.clear_primary_target();
            }
            return None;
        };
        let (p, _) = roster.slots[target as usize]?;
        if choose || previous != Some(target) {
            forge::log::prelude::info!(
                "[em114-focus] eligible={eligible} ranged={ranged} target={target}"
            );
        }
        if previous != Some(target) || ctx.primary_hunter() != Some(target) {
            ctx.track_hunter(target);
        }
        if ctx.detected_hunters() == 0 {
            ctx.engage_hunter(target);
        }
        if previous != Some(target) {
            state(ctx, |s| s.target = Some(target));
        }
        Some(p)
    }
    pub fn steer(&self, ctx: &mut MonsterContext<'_>) {
        let frame = ctx.character().motion_sample();
        if !frame.is_finite() {
            return;
        }
        let (clip, last, now, aim, target, remote, hunt) = state(ctx, |s| {
            let now = crate::pose::sample(s.clip, frame);
            let prev = s.last;
            s.last = now;
            (
                s.clip,
                prev,
                now,
                s.aim,
                s.target,
                s.remote_yaw.take(),
                s.brain.enhanced(),
            )
        });
        if !ctx.locally_owned()
            && crate::pose::recovery(clip, now)
            && let Some((goal, stamp)) = state(ctx, |s| s.sync.goal)
            && (0.0..=15.).contains(&(now - stamp))
        {
            let p = ctx.simulation_position();
            if let Some(q) = crate::pose::settle(p, goal, now - last)
                && super::in_ring(q)
            {
                forge::log::prelude::debug!(
                    "[em114-settle] mot={clip} sample={now} p={p:?} goal={goal:?} q={q:?}"
                );
                ctx.set_motion_position(q);
            }
        }
        if let Some(yaw) = remote
            && !ctx.locally_owned()
        {
            ctx.set_yaw(Angle::from_units(yaw));
        }
        let yaw = Angle::from_units(ctx.yaw());
        if clip == 121 && ctx.current_action() == ActionId::new(3, ai::home::JUMP) {
            let p = ctx.simulation_position();
            let moved = ai::home::advance(p, last, now);
            if moved != p {
                ctx.set_motion_position(moved);
            }
            return;
        }
        if matches!(clip, 7 | 89 | 104 | 105) {
            let (start, end) = match clip {
                7 => (0., 40.),
                89 => (128., 172.),
                _ => (2., 46.),
            };
            // HD 10DD4390 locks the target point on entry to the turn.
            let goal = Angle::from_units(aim);
            if last >= end || now <= last {
                return;
            }
            let start = last.max(start);
            if now >= end {
                ctx.set_yaw(goal);
            } else if now > start {
                ctx.set_yaw(yaw.offset(
                    (f32::from(yaw.delta_to(goal)) * (now - start) / (end - start)) as i32,
                ));
            }
            return;
        }
        if let Some(offset) = crate::timing::sweep(clip, now) {
            // Keep the impact at 70 intact. Aim with the same hunter after
            // the shoulder travels past them. Freeze the centre before 104.
            const LOCK: f32 = crate::timing::SHOULDER_LOCK;
            if now <= 82. || last >= 132. || now <= last {
                return;
            }
            let mut centre = Angle::from_units(aim);
            // The first part uses the shared entry bearing. A hunter passing
            // the shoulder can be on opposite sides on two local screens.
            // Only the owner re-locks, at 96, before the live 160° sweep.
            if last < LOCK && now >= LOCK && ctx.locally_owned() {
                if let Some((p, _)) = self.hunter(ctx, target) {
                    let goal = bearing(ctx.simulation_position(), p);
                    if goal.distance > 1. {
                        // Approximately 620 units from lock to mid-sweep.
                        let sine = 620. / goal.distance.max(1240.);
                        let trim = (libm::asinf(sine) * (65536. / core::f32::consts::TAU)) as i32;
                        centre = goal.yaw.offset(if clip == 145 { trim } else { -trim });
                        state(ctx, |s| s.aim = centre.units());
                    }
                }
                super::network::publish_aim(ctx, ctx.current_action());
            }
            let head = crate::frost::jaw_yaw(ctx, yaw);
            let entry = Angle::from_units(state(ctx, |s| s.entry_aim));
            let delta = crate::timing::shoulder_step(
                clip,
                last,
                now,
                head.delta_to(entry.offset(offset)),
                head.delta_to(centre.offset(offset)),
            );
            ctx.set_yaw(yaw.offset(delta));
            return;
        }
        if let Some(delta) = crate::timing::spin(clip, last, now) {
            ctx.set_yaw(yaw.offset(delta));
            return;
        }
        let Some(window) = ai::ranged::tracking(clip) else {
            return;
        };
        let Some((p, gunner)) = self.hunter(ctx, target) else {
            return;
        };
        let step = window.correction(last, now, gunner && hunt);
        if step != 0 {
            let goal = bearing(ctx.simulation_position(), p).yaw;
            ctx.set_yaw(track(yaw, goal, step));
        }
    }

    pub fn next(&self, ctx: &mut MonsterContext<'_>, slot: u8) {
        if !ctx.locally_owned() {
            return;
        }
        let (hp, max) = ctx.health();
        // The owner may be at camp while another hunter is still in the arena.
        // Never sample the camp's terrain for the monster.
        let visible = ctx.in_active_area();
        let simulate = visible || ctx.network_controller().is_some_and(|slot| slot < 4);
        let mut sight = None;
        let mut draw = None;
        let counter = if simulate && ctx.current_action() == ActionId::new(3, ai::IDLE) {
            let eligible = self.present(ctx);
            state(ctx, |s| {
                s.brain
                    .counter(slot, (hp, max), &s.front, eligible, |hunter| {
                        let (p, _) = self.hunter(ctx, Some(hunter))?;
                        let b = bearing(ctx.simulation_position(), p);
                        Some((b.distance, Angle::from_units(ctx.yaw()).delta_to(b.yaw)))
                    })
            })
        } else {
            None
        };
        let next = if ai::home::turning(slot) {
            let present = simulate && self.present(ctx) != 0;
            state(ctx, |s| s.brain.resume_home(slot, hp, max, present))
        } else if simulate && ai::running(slot) {
            // 1015E6C0 traces 1000 forward, 50 above the origin. Do not rotate
            // to another hunter or consume another selection roll mid-charge.
            let blocked = blocked(ctx, visible, 1000.);
            let distance = self
                .acquire(ctx, false)
                .map_or(0., |p| bearing(ctx.simulation_position(), p).distance);
            ai::charge_next(slot, distance, blocked)
        } else if simulate
            && let Some(p) = self.focus(
                ctx,
                slot != ai::IDLE && !ai::pending(slot),
                counter.map(|(hunter, _)| hunter),
            )
        {
            let b = bearing(ctx.simulation_position(), p);
            let yaw = Angle::from_units(ctx.yaw());
            let wall = blocked(ctx, visible, -1000.);
            // 816F0 tests active rage. 81744 tests fatigue, not this timer.
            let rage = ctx.is_enraged();
            state(ctx, |s| {
                sight = s
                    .target
                    .map(|id| (id, b.distance as i32, yaw.delta_to(b.yaw)));
                s.aim = b.yaw.units();
                s.brain.set_wall(wall);
                // Re-enter the selector at the 0:1 bridge only. A turn or
                // retreat has an already selected continuation.
                if slot == ai::IDLE {
                    s.brain.set_enraged(rage);
                }
                // Replay the exact row and nested draw, even at range boundaries.
                draw = Some((s.brain.packed(), b.distance, wall, rage));
                let angle = yaw.delta_to(b.yaw);
                if let Some((hunter, counter)) = counter {
                    forge::log::prelude::info!("[em114-front] hunter={hunter} counter={counter}");
                    return counter;
                }
                s.brain.choose(slot, hp, max, b.distance, angle)
            })
        } else if slot == ai::IDLE && hp != 0 && ctx.character().area() == 1 {
            let b = bearing(ctx.simulation_position(), ai::home::POINT);
            let scale = ctx.character().scale()[0];
            let delta = Angle::from_units(ctx.yaw()).delta_to(b.yaw);
            state(ctx, |s| {
                let turn = s.brain.no_target(slot, b.distance, scale, delta);
                if s.brain.gate_yaw(slot).is_none() && s.brain.health_due(hp, max) {
                    return ai::HEALTH;
                }
                if ai::home::turning(turn) {
                    s.aim = b.yaw.units();
                    s.target = None;
                }
                turn
            })
        } else {
            ai::IDLE
        };
        if next != ai::IDLE {
            forge::log::prelude::info!(
                "[em114-choice] from={slot} to={next} hp={hp} yaw={} sight={sight:?} draw={draw:?}",
                ctx.yaw()
            );
        }
        let mode = if ctx.network_controller().is_some() {
            TransitionMode::Normal
        } else {
            TransitionMode::Force
        };
        let sample = crate::pose::sample(state(ctx, |s| s.clip), ctx.character().motion_sample());
        let same = ctx.current_action() == ActionId::new(3, next);
        let accepted = same || ctx.request_action(ActionId::new(3, next), mode);
        forge::log::prelude::debug!(
            "[em114-request] from={slot} to={next} sample={sample} accepted={accepted} restart={same}"
        );
        if same {
            ctx.restart_motion_sequence();
        } else if !accepted {
            ctx.resume_emc();
        }
    }
}

fn blocked(ctx: &MonsterContext<'_>, visible: bool, distance: f32) -> bool {
    let from = ctx.simulation_position();
    let to = world_offset(from, Angle::from_units(ctx.yaw()), [0., 0., distance]);
    let raised = |[x, y, z]: [f32; 3]| [x, y + 50., z];
    !in_ring(to)
        || visible
            && ctx
                .terrain_blocks_path(raised(from), raised(to))
                .unwrap_or(false)
}
