//! No.55 motion markers. Preserve PAC order, then HD 101637F0 / 10161360
//! body attacks, then shells. All offsets are in MOT samples.
use super::state;
use crate::{frost, port::*, timing, units};
use alloc::collections::BTreeMap;
use mhfz_sdk::sound::play_monster_event;
use mhgu_sdk::{
    combat::collision::Contact,
    monster::context::{
        AttackChannel::{self, Primary, Secondary},
        MonsterContext, MotionSegment,
    },
    particle::{self, Anchor},
    sound::Bank,
    sync::Shared,
};

static BASE: Bank = Bank::new(SOUND_BASE);
static PLUS: Bank = Bank::new(SOUND_PLUS);

// A first-use request can still be pending when the marker is consumed.
// Prepare both SRQRs with the actor, including on offscreen replicas.
pub(super) fn preload_sounds() {
    // The created callback runs on GU's game thread after resource startup.
    unsafe {
        BASE.preload();
        PLUS.preload();
    }
}

// Called by the final actor's game-thread destructor, outside ACTORS.
// Enhanced hunts also preload the hunter plume bank.
pub(super) fn release_sounds() -> usize {
    [&BASE, &PLUS, &crate::toxin::SOUND]
        .into_iter()
        .filter(|bank| unsafe { bank.release_cached() })
        .count()
}

// Both marker generation and dispatch use these rows. Primary precedes
// secondary when the two contacts open at the same MOT sample.
type Swing = (u16, u32, AttackChannel, u16);
fn strikes(clip: u16) -> &'static [Swing] {
    const SWINGS: &[Swing] = &[
        (77, 46, Primary, ATTACK_LEAP.0),
        (91, 82, Primary, ATTACK_SDT_51.0),
        (91, 90, Primary, ATTACK_SDT_52.0),
        (91, 90, Secondary, ATTACK_SDT_53.0),
        (95, 70, Primary, ATTACK_SDT_66.0),
        (96, 96, Primary, ATTACK_SDT_54.0),
        (96, 132, Primary, ATTACK_SDT_55.0),
        (96, 132, Secondary, ATTACK_SDT_56.0),
        (100, 50, Primary, ATTACK_SDT_57.0),
        (100, 50, Secondary, ATTACK_SDT_58.0),
        (100, 62, Primary, ATTACK_SDT_59.0),
        (100, 130, Secondary, ATTACK_TAIL.0),
        (100, 142, Primary, ATTACK_SDT_60.0),
        (101, 102, Primary, ATTACK_SDT_61.0),
        (101, 156, Primary, ATTACK_SDT_62.0),
        (104, 4, Primary, ATTACK_TURN_LEFT.0),
        (105, 4, Primary, ATTACK_TURN_RIGHT.0),
        (108, 184, Primary, ATTACK_SDT_63.0),
        (109, 2, Primary, ATTACK_SDT_67.0),
        (110, 0, Primary, ATTACK_SDT_68.0),
        (120, 2, Primary, ATTACK_LAND.0),
        (121, 44, Primary, ATTACK_LAND.0),
        (137, 50, Primary, ATTACK_SDT_64.0),
        (137, 114, Primary, ATTACK_SDT_65.0),
        (143, 44, Primary, ATTACK_SDT_2.0),
        (145, 70, Primary, ATTACK_SDT_7.0),
        (145, 166, Primary, ATTACK_SDT_8.0),
    ];
    // 146 mirrors 145 with identical HDE rows and contact times.
    let source = if clip == 146 { 145 } else { clip };
    at(SWINGS, u32::from(source), |r| r.0)
}

// mhfz-monster-port stably sorts PAC events by sample.
fn at<T>(rows: &[T], key: u32, field: impl Fn(&T) -> u16) -> &[T] {
    let first = rows.partition_point(|r| u32::from(field(r)) < key);
    let pending = &rows[first..];
    &pending[..pending.partition_point(|r| u32::from(field(r)) == key)]
}

// GU 16B15C settles a hunter on that hunter's machine. During the
// tail/body overlap keep both serials and omit the most distant cluster
// from the body only. The primary HTS remains intact in the archive.
pub(super) fn tail_overlap(ctx: &MonsterContext<'_>) {
    use mhgu_sdk::hunter::Hunter;
    let Some(body) = ctx.attack_channel(Primary) else {
        return;
    };
    let Some(groups) = body.shape_groups() else {
        return;
    };
    let mut selected = SDT_60_SHAPES;
    if ctx.attack_channel(Secondary).is_some() {
        let mut best = -1.;
        let mut hunter = unsafe { Hunter::local() }
            .filter(|h| h.is_quest())
            .map_or_else(|| ctx.character().position(), |h| h.character().position());
        hunter[1] += 80.;
        for &(index, omitted) in SDT_60_SUBSETS {
            let mut score = f32::INFINITY;
            for &(joint, center, radius) in omitted {
                let Some(matrix) = ctx.character().joint_transform(joint) else {
                    score = 0.;
                    break;
                };
                let p = particle::transform_offset(&matrix, center);
                let d2: f32 = (0..3)
                    .map(|i| {
                        let x = p[i] - hunter[i];
                        x * x
                    })
                    .sum();
                // Compare clearance from a padded hunter, in squared units.
                let r = radius + 200.;
                score = score.min(d2 / (r * r));
                if score <= best {
                    break;
                }
            }
            if score > best {
                best = score;
                selected = index;
            }
        }
    }
    if let Some(view) = groups.get(selected) {
        body.set_shape_group(view);
    }
}

fn anchor(ctx: &MonsterContext<'_>, r: &MotionEffect) -> Option<Anchor> {
    let actor = ctx.character();
    if r.flags & 2 != 0 {
        return Some(Anchor::Joint {
            parent: actor.particle_parent()?,
            joint: r.joint as i16,
            offset: Some(r.offset),
        });
    }
    let mut pos = particle::transform_offset(&actor.joint_transform(r.joint)?, r.offset);
    if r.flags & 8 != 0 {
        pos[1] = actor
            .floor_at([pos[0], pos[1] + 200., pos[2]])
            .unwrap_or_else(|| ctx.ground_height());
    }
    // HD 113CD130 rotates the offset, not the emitter. Other than
    // joint followers, em167's main track uses zero world angles.
    Some(Anchor::World(pos, 0))
}

pub(super) fn event(ctx: &mut MonsterContext<'_>, clip: u16, stamp: u32, _sample: f32) {
    let steps = crate::pose::substeps(clip);
    let stamp = stamp / steps;
    if stamp == 0 {
        super::launch::reset(ctx.actor_address());
        let speed = state(ctx, |a| {
            a.clip = clip;
            a.entry_aim = a.aim;
            a.last = 0.;
            if clip == 7 {
                a.pivot.map_or(1., crate::ai::Pivot::speed)
            } else {
                timing::speed(clip)
            }
        });
        ctx.set_motion_speed(speed * timing::TEMPO * steps as f32);
    }
    if !ctx.in_active_area() {
        return;
    }
    let sounds = at(motion_sounds(clip), stamp, |r| r.0);
    for &sound @ (_, plus, cue, joint) in sounds {
        forge::log::prelude::debug!(
            "[em114-sound] mot={clip} stamp={stamp} plus={plus} cue={cue} joint={joint}"
        );
        // GU's spawn is above the arena ceiling. Keep the first two
        // fly-in cues overhead, preserving their native joint XZ and gain.
        if clip == 11 && matches!(stamp, 2 | 14) && !plus {
            let actor = ctx.character();
            let mut position = actor
                .joint_position(joint)
                .unwrap_or_else(|| actor.position());
            position[1] = position[1].min(crate::ai::home::POINT[1] + 1800.);
            BASE.play_monster_at(ctx, cue, position);
        } else {
            play_monster_event(ctx, sound, &BASE, &PLUS);
        }
    }
    if ctx.health().0 == 0 {
        return;
    }
    let mut batch = units::Batch::default();
    for r in at(motion_effects(clip), stamp, |r| r.frame) {
        if let Some(anchor) = anchor(ctx, r) {
            batch.emit(ctx, 0, r.route, anchor);
        }
    }
    // The return to the tower centre reuses the battle pivots and landing.
    // A hunter may enter the arena mid-return. Keep the original motion,
    // sound and dust, but never arm a claw or landing on that hunter.
    let action = ctx.current_action();
    if action.group == 3 && crate::ai::home::returning(action.slot) {
        return;
    }
    for &(_, frame, channel, id) in strikes(clip) {
        if frame == stamp {
            // Family 132 selects its direction once when the hit opens.
            let row = if (ATTACK_LEAP.0..=ATTACK_LAND.0).contains(&id) && ctx.is_enraged() {
                ATTACK_LEAP_RAGE.0 + (id - ATTACK_LEAP.0)
            } else {
                id
            };
            ctx.open_attack_channel_scene_clock(channel, row, 0, 0.);
            if clip == 100 {
                forge::log::prelude::info!("[em114-combo] sample={stamp} row={row}");
            }
        }
    }
    frost::event(ctx, clip, stamp);
}

// One immutable marker list per supported clip for the lifetime of this plugin.
// Sound and effect times come from the PAC. The remaining samples are code events.
pub(super) fn seg(clip: u16) -> MotionSegment<'static> {
    static CACHE: Shared<BTreeMap<u16, &'static [u32]>> = Shared::new(BTreeMap::new());
    let markers = CACHE.with(|map| {
        *map.entry(clip).or_insert_with(|| {
            let mut samples = frost::samples(clip);
            samples.push(0);
            samples.extend(strikes(clip).iter().map(|r| r.1));
            samples.extend(motion_sounds(clip).iter().map(|r| u32::from(r.0)));
            samples.extend(motion_effects(clip).iter().map(|r| u32::from(r.frame)));
            samples.sort_unstable();
            samples.dedup();
            for stamp in &mut samples {
                *stamp *= crate::pose::substeps(clip);
            }
            alloc::boxed::Box::leak(samples.into_boxed_slice())
        })
    });
    MotionSegment {
        clip,
        markers,
        transition: MotionSegment::ON_END,
    }
}

// PAC entries are independent. The HD shell also plays base 36 on
// +160 == 14 (1021FA90 -> 11324590 -> 1015EB80), once per live ray.
pub(crate) fn beam_sound(
    ctx: &MonsterContext<'_>,
    mouth: [f32; 3],
    yaw: mhgu_sdk::geometry::Angle,
) {
    let Some(hunter) = (unsafe { mhgu_sdk::hunter::Hunter::local() })
        .filter(|h| h.is_quest() && h.area() == ctx.character().area())
    else {
        return;
    };
    let pos = timing::beam_source(mouth, hunter.character().position(), yaw.sin_cos());
    forge::log::prelude::debug!(
        "[em114-ray] mot={} sample={:.3} cue=36 pos={pos:.1?}",
        ctx.character().packed_motion(),
        crate::pose::sample(
            ctx.character().packed_motion(),
            ctx.character().motion_sample()
        )
    );
    BASE.play_monster_at(ctx, 36, pos);
}

pub(super) fn install() {
    let base = forge::mem::text_addr();
    forge::install_hook!(base, attack_clock);
    forge::install_hook!(base, align_volumes);
}

// HTS groups from HDE+25. Several rows deliberately share geometry.
// verify_timing.py checks these bindings in the finished archive.
const BOLT_GROUP: u32 = 24;
const WING_GROUP: u32 = 45;
const ROAR_GROUP: u32 = 46;
const BEAM_GROUP: u32 = 48;

// GU keeps the hit enabled on the scan that exhausts its duration
// (169328). A positive float residue at 90/144/165/180 Hz must not buy
// a second final scan. Keep real sub-frame remainders and foreign actors.
fn residual(time: f32) -> bool {
    time > 0. && time < 0.00025
}

#[forge::hook(offset = 0x16919c)]
unsafe fn attack_clock(raw: u32) -> u32 {
    let result = original!(raw);
    if let Some(hit) = unsafe { Contact::from_raw(raw) }
        && hit.enabled()
        && unsafe { ((raw + 16) as *const u8).read() } == 1
    {
        let delay = hit.delay();
        let time = hit.duration();
        let group = unsafe { ((raw + 136) as *const u32).read() };
        let moving = delay > 0. && matches!(group, BEAM_GROUP | BOLT_GROUP | 37 | 38 | 40);
        if moving || residual(delay) || residual(time) {
            crate::actor::ACTORS.with(|all| {
                if let Some(s) = all.get(&hit.owner_address()) {
                    // A moving SDT 14 and successive MWH2 pulses are already
                    // live. The launcher's delay on a renewed contact would
                    // otherwise leave gaps between consecutive positions.
                    let open = residual(delay)
                        || (moving
                            && match group {
                                BOLT_GROUP => s.effects.has_bolts(),
                                _ => s.effects.beam_scan().is_some_and(|b| b.0 == group),
                            });
                    hit.set_window(
                        if open { 0. } else { delay },
                        if residual(time) { 0. } else { time },
                    );
                }
            });
        }
    }
    result
}

// GU 172674 clears the scan buffer after expanding the list, before
// 16B1B4 tests any hunter. Keep 17260C free for combat event providers.
// Edit only this scan's shape so the native hit serial survives.
#[forge::hook(offset = 0x175fe0)]
unsafe fn align_volumes(manager: u32, buffer: u32) -> u32 {
    let active = crate::actor::ACTORS.with(|all| {
        all.iter().find_map(|(&actor, state)| {
            if state.clip == 140 {
                return Some((actor, WING_GROUP, 1., None));
            }
            if state.effects.roar.is_some() {
                return Some((actor, ROAR_GROUP, 1., None));
            }
            let (group, width, ends) = state.effects.beam_scan()?;
            (width < 1. || ends.is_some()).then_some((actor, group, width, ends))
        })
    });
    if let Some((actor, group, width, ends)) = active
        && manager != 0
        && manager == unsafe { ((forge::mem::text_addr() + 0x1857830) as *const u32).read() }
    {
        unsafe {
            let used = ((manager + 10288) as *const u32).read().min(64);
            let mut hit = ((manager + 8224) as *const u32).read();
            while hit != 0 {
                let first = ((hit + 28) as *const u32).read();
                if first < used
                    && ((hit + 12) as *const u32).read() == actor
                    && ((hit + 136) as *const u32).read() == group
                    && ((hit + 5) as *const u8).read() != 0
                    && ((hit + 92) as *const f32).read() <= 0.
                {
                    let shape = manager + 8240 + first * 32;
                    let radius = (shape + 4) as *mut f32;
                    let tag = (shape as *const u8).read();
                    match (group, tag, radius.read()) {
                        // For 145/146's final tick MWH2 collapses equal
                        // endpoints into a sphere. It must taper too.
                        (BEAM_GROUP, 1 | 2, 400.) => radius.write(400. * width),
                        (37 | 38 | 40, 2, 400.) => {
                            if let Some(points) = ends {
                                ((shape + 8) as *mut [[f32; 3]; 2]).write(points);
                                radius.write(400. * width);
                            }
                        }
                        (WING_GROUP, 2, 300.) => {
                            if let Some(points) = mhgu_sdk::character::Character::from_raw(actor)
                                .and_then(|c| c.joint_transform(49))
                                .and_then(crate::actor::geometry::wing_capsule)
                            {
                                ((shape + 8) as *mut [f32; 6]).write(points);
                            }
                        }
                        // Follow joint 38 without renewing the original 4+10
                        // HDE window or resetting its native hit serial.
                        (ROAR_GROUP, 1, 1000.) => {
                            if let Some(p) = mhgu_sdk::character::Character::from_raw(actor)
                                .and_then(|c| c.joint_position(38))
                            {
                                ((shape + 8) as *mut [[f32; 3]; 2]).write([p, p]);
                            }
                        }
                        _ => {}
                    }
                }
                hit = ((hit + 44) as *const u32).read();
            }
        }
    }
    original!(manager, buffer)
}
