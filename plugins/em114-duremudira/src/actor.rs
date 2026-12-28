//! No.55 actions. Slot numbers below are local to this plugin.
use crate::{ai, frost, port};
mod arrival;
mod combat;
pub(crate) mod compat;
mod control;
pub(crate) use control::members;
mod geometry;
pub(crate) mod guard;
mod launch;
mod network;
pub(crate) use combat::beam_sound;
use combat::{event, seg};
pub(crate) use geometry::angle;
#[path = "reactions.rs"]
mod reactions;
use AttackChannel::{Primary, Secondary};
use alloc::collections::BTreeMap;
use mhgu_sdk::combat::collision::scene_frames;
use mhgu_sdk::sync::Shared;
use mhgu_sdk::{
    geometry::Angle,
    monster::{
        ActionId, MonsterDefinition, MonsterEntity, Replication,
        ailments::AilmentRules,
        behavior::BehaviorHooks,
        context::{AttackChannel, MonsterContext, MotionSegment},
        species::{SpeciesDefinition, SpeciesIcon, SpeciesName},
    },
};
static SPECIES: SpeciesDefinition = SpeciesDefinition {
    alerts_hunters: Some(true),
    on_create: Some(created),
    ..SpeciesDefinition::custom(
        port::SPECIES,
        port::RESOURCES,
        SpeciesName::Localized([
            Some(c"極み傲るドゥレムディラ"),
            Some(c"Arrogant Duremudira"),
            Some(c"Duremudira"),
            Some(c"Duremudira"),
            Some(c"Duremudira"),
            Some(c"Duremudira"),
            Some(c"Duremudira"),
            Some(c"極傲皇冰龍"),
            Some(c"极傲皇冰龙"),
        ]),
        SpeciesIcon::Texture {
            code: 10167,
            path: c"GUI\\frontier\\species\\em114_00",
        },
    )
};
static HOOKS: BehaviorHooks = BehaviorHooks {
    on_action_tick: Some(tick),
    on_action_request: Some(reactions::request),
    on_event: Some(reactions::event),
    on_think: Some(reactions::think),
    ..BehaviorHooks::EMPTY
};
static RULES: AilmentRules = AilmentRules {
    allow_capture: false,
    allow_ground_hold: false,
    buildup: Some(reactions::immune),
    on_reaction_enter: Some(reactions::enter),
    ..mhfz_sdk::monster::EMD_AILMENTS
};
static DEF: MonsterDefinition = MonsterDefinition {
    entities: &[MonsterEntity {
        replication: Some(Replication::Checked(&network::CODEC)),
        hooks: Some(&HOOKS),
        on_hunter_hit: Some(hunter_hit),
        attack_rate_bonus: Some(refresh_rates),
        on_damage_queued: Some(reactions::damaged),
        on_damage_credit: Some(credit),
        directions: Some(&port::ATTACK_DIRECTIONS),
        ailments: Some(&RULES),
        ..MonsterEntity::new(&SPECIES)
    }],
    on_destroy: Some(destroyed),
};
// Preserve the selected GU rows, including their attack and rage scaling.
// Return zero attack bonus and retune only the expected spawn on both peers.
extern "C" fn refresh_rates(ctx: &MonsterContext<'_>) -> f32 {
    use mhgu_sdk::scene::{QuestRank, Scene};
    if ctx.kind() == port::SPECIES
        && let Some(Scene::Quest(quest)) = Scene::current()
        && quest.map_id().0 == crate::encounter::TENROU
    {
        match (quest.number(), quest.rank()) {
            (crate::encounter::LOW_QUEST, Some(QuestRank::Low)) => {
                ctx.retune_defense(89, 0.80, 0.68)
            }
            (crate::encounter::HIGH_QUEST, Some(QuestRank::High)) => {
                ctx.retune_defense(116, 0.70, 0.52)
            }
            (crate::encounter::G_QUEST, Some(QuestRank::G)) => ctx.retune_defense(126, 0.40, 0.40),
            _ => {}
        }
    }
    0.
}

// A full 150 HP hunter can survive one ordinary strike even in low-rank
// gear. 34, 35 and 41 are the only 300-power rows. Each pulse stays native.
extern "C" fn hunter_hit(
    ctx: &MonsterContext<'_>,
    hit: &mut mhgu_sdk::monster::hit::HunterHit<'_>,
) {
    // GU's control skills suppress the action but can leave nonzero damage.
    // Apply the same protection to the enhanced shell's own SDT power only.
    let immune = match hit.hit_reaction() {
        46 => Some(10),
        19 => Some(14),
        _ => None,
    };
    let protected = hit.hit_power() == 10
        && immune.is_some_and(|skill| unsafe { hit.hunter().has_skill(skill) });
    if protected {
        hit.limit_pending_damage(0);
    } else if (1..=120).contains(&hit.hit_power()) {
        hit.limit_pending_damage(149);
    }
    guard::beam(hit);
    launch::contact(ctx.actor_address(), hit);
    crate::toxin::contact(hit, state(ctx, |s| s.brain.enhanced()));
}

extern "C" fn battle_music(_: u16) -> u32 {
    1
}
static EVENTS: mhgu_sdk::session::SessionCallbacks = {
    let events = mhgu_sdk::session::SessionCallbacks {
        damage_reset: Some(network::clear_damage),
        guarded: Some(crate::toxin::gu::guarded),
        received: Some(network::receipt),
        pouch: Some(crate::encounter::supply::save),
        profile: None,
        leave: None,
        reset: None,
        model: None,
        rates: None,
        contact: None,
        reserved: None,
    };
    #[cfg(tenrou_gear)]
    let events = crate::gear::callbacks(events);
    events
};
pub extern "C" fn register() {
    let events = unsafe { mhgu_sdk::session::subscribe(&EVENTS) };
    if events == Some(false) {
        forge::log::prelude::error!("No.55 rejected by SessionEventsV1");
        return;
    }
    if let Err(e) = tenrou_sdk::runtime::register(&crate::encounter::THUNDER, &DEF) {
        forge::log::prelude::error!("No.55 species error {e:?}");
        return;
    }
    // The SDK is linked here. Do not register a second provider or publish
    // an encounter when the upstream species registration failed.
    let published = unsafe { tenrou_sdk::runtime::publish(&crate::encounter::CATALOGUE) };
    if published {
        forge::log::prelude::info!("[tenrou-sdk] TWR1 ready");
    } else {
        forge::log::prelude::warn!("[tenrou-sdk] TWR1 unavailable, local routes only");
    }
    crate::units::model::register();
    arrival::register();
    crate::encounter::install();
    crate::toxin::install();
    crate::zenith::install();
    combat::install();
    launch::install();
    guard::install();
    #[cfg(tenrou_gear)]
    crate::gear::install();
    if !mhgu_sdk::combat::damage::observe_hunter_damage(damage) {
        forge::log::prelude::warn!("No.55 hunter damage observer unavailable");
    }
    if events.is_none() {
        compat::install();
    }
    #[cfg(tenrou_gear)]
    match mhgu_sdk::session::observe_queued_contact(crate::gear::venom::queued) {
        Some(true) => (),
        Some(false) => forge::log::prelude::warn!("No.55 rejected by QueuedContactV1"),
        None => compat::install_queue(events.is_some()),
    }
    if !mhgu_sdk::sound::bgm::register(port::SPECIES, c"sound\\bgm\\em\\bgm_em114_00", battle_music)
    {
        forge::log::prelude::warn!("No.55 battle BGM service unavailable");
    }
    forge::log::prelude::info!("No.55 Duremudira em114_00 registered");
    if published {
        // Only the matching host can authorize its companion. A legacy
        // host recognizes No.55 alone and must not unlock District II.
        unsafe { tenrou_sdk::exposure::connect() };
    }
}

// The three quests spawn a single em114. Avoid attribution on mixed spawns.
extern "C" fn damage(hit: &mhgu_sdk::combat::damage::HunterDamage) {
    let direct = compat::observed(hit);
    if hit.kind == port::SPECIES {
        if hit.local
            && (hit.source.is_none() || matches!(hit.source.get(), Some((0x314b5346, 518 | 525))))
            && unsafe { mhgu_sdk::hunter::local() }.is_some_and(crate::encounter::fighting)
        {
            network::local_hit(hit, direct);
        }
        forge::log::prelude::info!(
            "[em114-hit] hunter={} local={} part={} amount={} hz={} src={:08x}.{}",
            hit.hunter_slot,
            hit.local,
            hit.part,
            hit.amount,
            hit.hitzone,
            hit.source.namespace,
            hit.source.kind
        );
    }
}

#[derive(Default)]
struct State {
    sync: network::Sync,
    brain: ai::Brain,
    intro: arrival::Intro,
    death: bool,
    reactions: reactions::State,
    ambient: f32,
    decision_frames: f32,
    pivot: Option<ai::Pivot>,
    clip: u16,
    last: f32,
    aim: u16,
    entry_aim: u16,
    target: Option<u8>,
    threat: ai::ranged::Threat,
    front: ai::Front,
    remote_yaw: Option<u16>,
    effects: frost::Effects,
}
static ACTORS: Shared<BTreeMap<u32, State>> = Shared::new(BTreeMap::new());

// The quest update may outlive the last local monster. In particular,
// no late hunter effect should reload a bank after the final destructor.
pub(crate) fn has_actor() -> bool {
    ACTORS.with(|actors| !actors.is_empty())
}

fn state<R>(ctx: &MonsterContext<'_>, f: impl FnOnce(&mut State) -> R) -> R {
    let addr = ctx.actor_address();
    ACTORS.with(|all| {
        f(all.entry(addr).or_insert_with(|| State {
            brain: if crate::settings::classic() {
                ai::Brain::classic()
            } else {
                ai::Brain::new(crate::settings::current())
            },
            ..State::default()
        }))
    })
}
extern "C" fn credit(ctx: &MonsterContext<'_>, slot: u8) {
    state(ctx, |s| {
        s.threat.credit(slot);
        if s.brain.is_classic() {
            s.front.hit(slot);
        }
    });
}
extern "C" fn destroyed(actor: u32) {
    arrival::reset(actor);
    launch::reset(actor);
    crate::shadow::remove(actor);
    let stopped = crate::units::stop(actor, None);
    // BankSource borrows only through handle acquisition. Never release a
    // native PEL owned by GU here, even when leaving before the first tick.
    if ACTORS.with(|all| all.remove(&actor).is_some() && all.is_empty()) {
        let banks = combat::release_sounds();
        let motion = u8::from(crate::zenith::release());
        let (live, pulses, peak, stale) = crate::units::finish();
        forge::log::prelude::info!(
            "[em114-return] bank=source stopped={stopped} tracked={live} pulses={pulses} srqr={banks} lmt={motion} peak={peak} stale={stale}"
        );
    }
}
extern "C" fn created(ctx: &mut MonsterContext<'_>) {
    destroyed(ctx.actor_address());
    // Include actors that leave before the first combat tick.
    state(ctx, |_| ());
    let mode = if crate::settings::classic() {
        "classic"
    } else if crate::settings::current() {
        "hunt"
    } else {
        "script"
    };
    forge::log::prelude::info!("[em114-ai] mode={mode} build=12.0.0 tempo=1.02 pose100=8");
    // Allocate and sort the marker lists outside the visible descent.
    // Each list is cached once, even between consecutive hunts.
    for &clip in ai::clips(ai::OPENER).iter().chain(&[7, 31]) {
        let _ = seg(clip);
    }
    combat::preload_sounds();
    if crate::settings::current() {
        crate::zenith::preload();
        // The first HD puff may arrive within 30 GU frames of a hit.
        unsafe { crate::toxin::SOUND.preload() };
    }
}
pub(crate) fn sweep_axis(ctx: &MonsterContext<'_>) -> Option<Angle> {
    let at = ctx.character().motion_sample();
    state(ctx, |s| {
        let offset = crate::timing::sweep(s.clip, crate::pose::sample(s.clip, at))?;
        Some(Angle::from_units(s.aim).offset(offset))
    })
}
pub(super) fn effects<R>(ctx: &MonsterContext<'_>, f: impl FnOnce(&mut frost::Effects) -> R) -> R {
    state(ctx, |a| f(&mut a.effects))
}
pub(super) fn in_ring([x, y, z]: [f32; 3]) -> bool {
    x.abs() <= 2800. && z.abs() <= 2770. && x.abs() + z.abs() <= 5100. && y.is_finite() && y > -500.
}
fn contain(ctx: &mut MonsterContext<'_>) {
    let p = ctx.simulation_position();
    if in_ring(p) {
        return;
    }
    let [mut x, y, mut z] = p;
    if !p.iter().all(|n| n.is_finite()) {
        ctx.set_motion_position([0.; 3]);
        return;
    }
    let k = (x.abs() / 2800.)
        .max(z.abs() / 2770.)
        .max((x.abs() + z.abs()) / 5100.)
        .max(1.);
    x /= k;
    z /= k;
    let floor = if ctx.in_active_area() {
        ctx.character().floor_at([x, 500., z]).unwrap_or(0.)
    } else {
        0. // m74 arena, never the local hunter's camp
    };
    ctx.set_motion_position([x, y.max(floor), z]);
}
unsafe extern "C" fn tick(ctx: &mut MonsterContext<'_>, action: ActionId) {
    let active = ctx.in_active_area();
    arrival::reset(ctx.actor_address());
    let scene = scene_frames().clamp(0., 4.);
    let dt = crate::timing::action_frames(scene);
    let party = control::Party::new();
    let Some(network::Tick { dead, owner }) = network::update(ctx, action, active, scene, &party)
    else {
        return;
    };
    if !active || dead || ctx.entering_action() {
        if dead || !active {
            ctx.close_attack_channel(Primary);
            ctx.close_attack_channel(Secondary);
        }
        frost::end_motion(ctx, dead || !active);
    }
    let waiting = !dead
        && (action.group != 3 || action.slot == ai::IDLE)
        && state(ctx, |s| s.brain.gate_yaw(ai::IDLE).is_some());
    crate::shadow::update(ctx, active && !dead && !waiting);
    if dead || (!waiting && action != network::INTRO) {
        arrival::land(ctx);
    }
    // The quest creates the model at its actual aerial spawn. Keep the
    // same groups across admission so the first visible clip needs no
    // group rebuild. GU still owns area culling and the corpse fade.
    let broken = ctx.broken_parts_mask();
    for &(group, phases, required, forbidden) in port::BODY_GROUPS {
        if required | forbidden == 0 {
            continue;
        }
        let visible = phases != 0 && broken & required == required && broken & forbidden == 0;
        if (!visible || (active && !dead)) && ctx.character().draw_group_visible(group) != visible {
            ctx.set_draw_group_visible(group, visible);
        }
    }
    if action.group == 11 {
        if state(ctx, |a| !core::mem::replace(&mut a.death, true)) {
            ctx.restart_motion_sequence();
        }
        ctx.tick_motion_sequence_local(0, &[seg(68)], |_, _| 4., event);
        ctx.finish_slain_motion();
        return;
    }
    if !dead && !waiting && (active || owner) {
        party.update_threat(ctx, dt);
    }
    if dead || reactions::play(ctx, action, dt) {
        return;
    }
    let slot = if action.group == 3 && ai::valid(action.slot) {
        action.slot
    } else {
        ai::IDLE
    };
    let entering = ctx.entering_action();
    let seed = entering.then(|| ctx.action_seed());
    let (gate, resume, pivot) = state(ctx, |s| {
        if let Some(seed) = seed {
            s.decision_frames = 0.;
            let before = s.brain.packed();
            s.brain.observe_seeded(slot, seed);
            if matches!(slot, 142 | ai::HEALTH | ai::OPENER) {
                s.front = ai::Front::default();
            }
            s.pivot = if s.target.is_some() {
                ai::Pivot::front(slot, s.remote_yaw.unwrap_or(ctx.yaw()), s.aim)
            } else {
                None
            };
            if before != s.brain.packed() {
                forge::log::prelude::debug!(
                    "[em114-enter] slot={slot} owner={owner} seed={seed} before={before:08x} after={:08x}",
                    s.brain.packed()
                );
            }
        }
        let gate = s.brain.gate_yaw(slot);
        if gate.is_some() {
            s.remote_yaw = None;
        }
        // Wall clock of the simulation. A blended MOT 31 can take several
        // extra frames before the LMT cursor starts to move.
        if (slot == ai::IDLE && gate.is_none()) || (s.pivot.is_some() && !entering) {
            s.decision_frames += dt;
        }
        let resume = slot == ai::IDLE && !entering && s.decision_frames >= 2.;
        (gate, resume, s.pivot.and_then(|p| p.at(s.decision_frames)))
    });
    // Apply before playing the first sample, including offscreen replicas.
    // Do not turn toward an individual hunter when control changes.
    if let Some(yaw) = gate {
        ctx.set_yaw(Angle::from_units(yaw));
    }
    if waiting && gate.is_some() {
        arrival::wait(ctx, &party, dt);
        return;
    }
    // GU can keep a carted hunter as controller. Continue targeting and
    // transmitting for live peers, but keep all collision and FX in the arena.
    let returning = ai::home::returning(slot);
    let tracking = !returning
        && ctx.locally_owned()
        && (active || owner)
        && party.acquire(ctx, false).is_some();
    // GU advances the root motion even on a replica in camp. If that
    // replica omits the spin, the next accepted action snaps it back to
    // the owner's position. Advance only the simulation, never camp hits.
    let remote_arena = !ctx.locally_owned()
        && ctx.network_controller().is_some_and(|i| i < 4)
        && ctx.character().area() == 1;
    if active || tracking || returning || remote_arena {
        contain(ctx);
        if !entering && gate.is_none() {
            party.steer(ctx);
        }
        if let Some((angle, _, _)) = pivot {
            ctx.set_yaw(Angle::from_units(angle));
        }
        let (steps, clip, publish) = state(ctx, |s| {
            let steps = crate::timing::steps(&mut s.ambient, dt);
            s.sync.elapsed += scene;
            // Refresh aim at 10 Hz even when the action stays unchanged.
            let publish = s.sync.elapsed >= 6.;
            if publish {
                s.sync.elapsed -= 6.;
            }
            (steps, s.clip, publish)
        });
        if active {
            crate::units::advance(ctx, dt);
            frost::advance_pending(ctx, dt);
            for tick in steps {
                frost::step(ctx, (tick + 1) % 30);
                frost::ambient(ctx, tick % 30, clip);
            }
            if dt > 0. {
                frost::follow_joints(ctx, clip);
            }
        }
        if publish {
            network::publish_aim(ctx, action);
        }
    }
    // The end of both shoulder clips is already a settled, grounded pose.
    // Keep GU's real idle request, target check and RNG tick, but don't
    // blend to a third clip for just two frames and then blend back again.
    // A remote seat missing the next request must still fall back to MOT 31.
    if slot == ai::IDLE && gate.is_none() {
        let (shoulder, short) = state(ctx, |s| {
            (
                crate::pose::shoulder_end(s.clip, s.last),
                s.decision_frames <= 8.,
            )
        });
        if shoulder {
            if short && (tracking || !ctx.locally_owned()) && ctx.character().motion_ended() {
                if ctx.take_action_entry() {
                    launch::reset(ctx.actor_address());
                }
                if resume && tracking {
                    party.next(ctx, slot);
                }
                return;
            }
            if !entering {
                ctx.restart_motion_sequence();
            }
        }
    }
    let ids = ai::clips(slot);
    // GU reads only this prefix. Never lock the marker cache for padding.
    let mut segments = core::array::from_fn::<_, 6, _>(|i| match ids.get(i) {
        Some(&clip) => seg(clip),
        None => MotionSegment {
            clip: 31,
            markers: &[],
            transition: MotionSegment::ON_END,
        },
    });
    let range = if action == network::INTRO {
        let Some(range) = arrival::prepare(ctx, &mut segments[..ids.len()], dt) else {
            return;
        };
        range
    } else {
        0..ids.len()
    };
    let complete = range.end == ids.len();
    let marker = |ctx: &mut MonsterContext<'_>, clip, stamp, sample| {
        if action == network::INTRO
            && (stamp == 0 || clip == 147 && matches!(stamp, 48 | 176 | 198 | 410 | 610))
        {
            forge::log::prelude::info!(
                "[em114-opening] mot={clip} stamp={stamp} yaw={} visible={}",
                ctx.yaw(),
                ctx.in_active_area()
            );
        }
        if action == network::INTRO && stamp == 0 {
            arrival::start(ctx, clip);
            if clip == 120 {
                // HD 10DD41F0 admits the current roster on MOT start, before contact.
                let present = party.present(ctx);
                state(ctx, |s| s.threat.land(present));
            }
        }
        event(ctx, clip, stamp, sample);
    };
    let done = ctx.tick_motion_sequence_local(
        0,
        &segments[range],
        |_, clip| match clip {
            11 => crate::pose::blend(clip, 1),
            // The captured end of 11 already matches the first pose of 120.
            120 => crate::pose::blend(clip, 0),
            7 => pivot.map_or(2., |(_, _, blend)| blend),
            // IDLE lasts one HD decision tick. A six-frame blend outlived
            // the clip and held the recovery pose during the next request.
            31 => 1.,
            _ => crate::pose::blend(clip, 2),
        },
        marker,
    );
    if !complete {
        return;
    }
    // MOT 147 also runs during entry. Only a live, uninterrupted health
    // action can arm the enhanced follow-up, never an opener or a KO.
    if done
        && action == ActionId::new(3, ai::HEALTH)
        && ctx.current_action() == action
        && ctx.character().packed_motion() == 147
    {
        let (hp, max_hp) = ctx.health();
        state(ctx, |s| s.brain.finish_health(hp, max_hp));
    }
    if slot == 142 && crate::pose::sample(100, ctx.character().motion_sample()) >= 142. {
        combat::tail_overlap(ctx);
    }
    // HD 1015EEB0 arms 1085C5E0 while MOT 31 is still playing.
    // Resume at the next 30 Hz tick, only for a live combat target.
    // Preserve the turn request, its seed and the second HP/terrain check.
    // No need to play a full second of footsteps when already facing the target.
    let mut advance = done || (resume && tracking);
    if tracking && !entering && ai::turning(slot) {
        let (aim, clip, sample) = state(ctx, |s| (s.aim, s.clip, s.last));
        if let Some((_, ready, _)) = pivot {
            advance |= ready;
        } else if clip == 7 && ai::aligned(slot, sample, aim.wrapping_sub(ctx.yaw()) as i16) {
            ctx.set_yaw(Angle::from_units(aim));
            advance = true;
        }
    }
    if advance {
        party.next(ctx, slot);
    }
}
