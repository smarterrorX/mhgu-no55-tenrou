//! Frost guardian of the Second District. Source identity em145, not em132 or em167.
#![no_std]
extern crate alloc;

mod appearance;
mod brain;
mod combat;
mod effects;
mod exposure;
mod movement;
mod network;
mod playback;
mod reactions;

#[rustfmt::skip]
#[path = "../target/assets/bindings.rs"]
#[allow(dead_code)]
mod port;

use alloc::collections::BTreeMap;
use mhgu_sdk::{
    combat::collision::scene_frames,
    monster::{
        ActionId, MonsterDefinition, MonsterEntity, Replication, TransitionMode,
        ailments::AilmentRules,
        behavior::BehaviorHooks,
        context::MonsterContext,
        species::{SpeciesDefinition, SpeciesIcon, SpeciesName},
    },
    sync::Shared,
};
use tenrou_sdk::tower::DISTRICT_II;

static SPECIES: SpeciesDefinition = SpeciesDefinition {
    alerts_hunters: Some(true),
    on_create: Some(created),
    ..SpeciesDefinition::custom(
        port::SPECIES,
        port::RESOURCES,
        SpeciesName::Localized([
            Some(c"ドゥレムディラ"),
            Some(c"Duremudira"),
            Some(c"Duremudira"),
            Some(c"Duremudira"),
            Some(c"Duremudira"),
            Some(c"Duremudira"),
            Some(c"Duremudira"),
            Some(c"冰皇龍（第二區）"),
            Some(c"冰皇龙（第二区）"),
        ]),
        SpeciesIcon::Texture {
            code: 10145,
            path: c"GUI\\frontier\\species\\em115_00",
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
    buildup: Some(reactions::ailment),
    on_reaction_enter: Some(reactions::enter),
    ..mhfz_sdk::monster::EMD_AILMENTS
};

static DEFINITION: MonsterDefinition = MonsterDefinition {
    entities: &[MonsterEntity {
        replication: Some(Replication::Checked(&network::CODEC)),
        hooks: Some(&HOOKS),
        on_hunter_hit: Some(combat::hunter_hit),
        attack_rate_bonus: Some(reactions::rates),
        directions: Some(&port::ATTACK_DIRECTIONS),
        ailments: Some(&RULES),
        ..MonsterEntity::new(&SPECIES)
    }],
    on_destroy: Some(destroyed),
};

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[forge::entry]
fn start() {
    mhgu_sdk::monster::when_ready(exposure::install);
}

extern "C" fn register() {
    use tenrou_sdk::tower::MAP;
    let id = DISTRICT_II.numbers()[0];
    if unsafe { tenrou_sdk::runtime::lookup(id, id, MAP.get()) } != Some(DISTRICT_II.target()) {
        return;
    }
    // A second ready notification cannot register or install the actor twice.
    use core::sync::atomic::{AtomicBool, Ordering};
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    if let Err(error) = tenrou_sdk::runtime::register(&DISTRICT_II, &DEFINITION) {
        forge::log::prelude::error!("[em115] registration failed {error:?}");
        return;
    }
    forge::log::prelude::info!("District II Duremudira em115_00 registered");
}

#[derive(Default)]
struct State {
    generation: u32,
    brain: brain::Brain,
    link: network::Link,
    effects: effects::Effects,
    volleys: combat::Volleys,
    // Leaving the scene retires physical contacts, not this action clock.
    air_clock: combat::AirClock,
    pursuit: brain::capture::Clock,
    reaction: reactions::Reaction,
    flight: movement::Flight,
    aim: u16,
    target: Option<u8>,
    elapsed: f32,
    opened: bool,
    visible: bool,
    dead: bool,
    clip: u16,
    sample: f32,
}

static ACTORS: Shared<BTreeMap<u32, State>> = Shared::new(BTreeMap::new());

// Only created() may insert. An actor address can be reused before an
// outer GU callback returns. A stale callback must not create or update
// its successor's motion, collision or effects.
fn with_state<R: Default>(ctx: &MonsterContext<'_>, f: impl FnOnce(&mut State) -> R) -> R {
    ACTORS.with(|map| map.get_mut(&ctx.actor_address()).map(f).unwrap_or_default())
}

#[derive(Clone, Copy)]
struct Instance {
    address: u32,
    generation: u32,
}

impl Instance {
    fn of(ctx: &MonsterContext<'_>) -> Option<Self> {
        let address = ctx.actor_address();
        ACTORS.with(|map| {
            map.get(&address).map(|s| Self {
                address,
                generation: s.generation,
            })
        })
    }

    fn current(self) -> bool {
        ACTORS.with(|map| {
            map.get(&self.address)
                .is_some_and(|s| s.generation == self.generation)
        })
    }
}

fn phase(ctx: &MonsterContext<'_>) -> u8 {
    with_state(ctx, |state| state.brain.phase())
}

fn charge(ctx: &MonsterContext<'_>) -> u8 {
    with_state(ctx, |s| s.brain.charge())
}

extern "C" fn destroyed(actor: u32) {
    combat::destroyed(actor);
    // GU releases contacts with the actor. No stale pointer is borrowed here.
    let (state, last) = ACTORS.with(|map| (map.remove(&actor), map.is_empty()));
    if let Some(state) = state {
        effects::release(actor, state.effects, last);
        if last {
            playback::release();
            forge::log::prelude::info!("[em115-return] last actor released");
        }
    }
}

extern "C" fn created(ctx: &mut MonsterContext<'_>) {
    destroyed(ctx.actor_address());
    let yaw = ctx.yaw();
    use core::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let generation = NEXT.fetch_add(1, Ordering::Relaxed);
    ACTORS.with(|map| {
        map.insert(
            ctx.actor_address(),
            State {
                generation,
                aim: yaw,
                ..State::default()
            },
        );
    });
    appearance::apply(ctx, 0);
    effects::preload();
    let _ = playback::segment(brain::SKY_WAIT);
    for &clip in brain::clips(brain::OPENER) {
        let _ = playback::segment(clip);
    }
    forge::log::prelude::info!("[em115-ai] mode=district2 build=12.1.0");
}

fn clear_contacts(ctx: &mut MonsterContext<'_>) {
    combat::enter(ctx);
    let volleys = with_state(ctx, |s| core::mem::take(&mut s.volleys));
    combat::clear(ctx, volleys);
}

// Only the current controller selects a new action. GU's request may invoke
// the codec immediately, so state borrows must end before calling it.
fn request(ctx: &mut MonsterContext<'_>, slot: u8) {
    let action = ActionId::new(3, slot);
    if action == ctx.current_action() {
        if slot == brain::IDLE || ctx.network_controller().is_none() {
            ctx.restart_motion_sequence();
        } else {
            // A local rewind of an attack cannot notify the other seats.
            // Pass through the real idle transition to renew the action.
            ctx.request_action(ActionId::new(3, brain::IDLE), TransitionMode::Normal);
        }
        return;
    }
    let mode = if ctx.network_controller().is_some() {
        TransitionMode::Normal
    } else {
        TransitionMode::Force
    };
    if !ctx.request_action(action, mode) {
        ctx.resume_emc();
    }
}

unsafe extern "C" fn tick(ctx: &mut MonsterContext<'_>, action: ActionId) {
    let Some(life) = Instance::of(ctx) else {
        return;
    };
    let dt = scene_frames().clamp(0., 4.);
    if !network::update(ctx, action, dt) || !life.current() {
        return;
    }
    let local = ctx.in_active_area();
    let dead = action.group == 11 || ctx.health().0 == 0;
    let visible = local && !dead;
    let exited = with_state(ctx, |s| {
        core::mem::replace(&mut s.visible, visible) && !visible
    });
    if exited || dead {
        clear_contacts(ctx);
    } else if action.group == 10 && ctx.entering_action() {
        // A flinch or KO can cut the actor's current swing short. Shells
        // already in the world keep their own bindings and timeouts.
        combat::enter(ctx);
    }
    reactions::parts(ctx);
    if dead {
        effects::update(ctx, phase(ctx), false, dt);
        if action.group == 11 && life.current() {
            if with_state(ctx, |s| !core::mem::replace(&mut s.dead, true)) {
                movement::ground(ctx);
                ctx.restart_motion_sequence();
            }
            playback::reaction(ctx, 68, false);
            if life.current() {
                ctx.finish_slain_motion();
            }
        }
        return;
    }
    if reactions::tick(ctx, action) {
        if life.current() && local {
            combat::update(ctx);
        }
        if life.current() {
            effects::update(ctx, phase(ctx), local, dt);
        }
        return;
    }
    let slot = if action.group == 3 && brain::valid(action.slot) {
        action.slot
    } else {
        brain::IDLE
    };
    if !with_state(ctx, |s| s.opened) && slot == brain::IDLE {
        movement::wait(ctx, dt);
        return;
    }
    let entering = ctx.entering_action();
    if entering {
        combat::enter(ctx);
        let seed = ctx.action_seed();
        with_state(ctx, |s| {
            s.opened = true;
            s.elapsed = 0.;
            s.sample = 0.;
            s.air_clock = Default::default();
            s.pursuit = brain::capture::Clock::default();
            s.brain.observe(slot, seed);
        });
        movement::enter(ctx, slot);
        forge::log::prelude::info!(
            "[em115-action] slot={slot} phase={} hp={} owner={}",
            phase(ctx),
            ctx.health().0,
            ctx.locally_owned()
        );
    }
    let before = with_state(ctx, |s| {
        let before = s.elapsed;
        s.elapsed += dt;
        before
    });
    let elapsed = before + dt;
    let form = phase(ctx);
    reactions::rage(ctx, form);
    appearance::apply(ctx, form);
    movement::aim(ctx, slot, dt);
    if local {
        combat::update(ctx);
        if !life.current() {
            return;
        }
        if entering && slot == brain::FIRST_WAIT {
            combat::first_field(ctx);
        }
    }
    effects::update(ctx, form, local, dt);
    if !life.current() {
        return;
    }
    if local && dt > 0. {
        effects::scripted(ctx, slot, before, elapsed);
    }
    if !life.current() {
        return;
    }
    let done = playback::play(ctx, slot);
    if !life.current() || ctx.current_action() != action {
        return;
    }
    if slot == brain::AIR_WAIT {
        combat::air_volley(ctx, elapsed, dt);
        if !life.current() || ctx.current_action() != action {
            return;
        }
    }
    let landed = movement::advance(ctx, slot, dt);
    let (poll, expired) = if brain::capture::timed(slot) {
        with_state(ctx, |s| {
            (
                s.pursuit.poll(slot, s.clip, s.sample, s.elapsed),
                s.pursuit.expired(slot, s.elapsed),
            )
        })
    } else {
        (false, true)
    };
    // A settled launch, never target proximity or a bare contact. The
    // combat callback may itself access ACTORS, so poll outside its lock.
    let launched = poll && dt > 0. && combat::caught(ctx, slot);
    if !life.current() || ctx.current_action() != action || ctx.health().0 == 0 {
        return;
    }
    let controller = ctx.network_controller();
    let spawn = ctx.spawn();
    network::publish(ctx, action, dt);
    // GU can synchronously leave the action or reuse this actor during
    // either snapshot send. Never submit a stale launch or a second AI.
    if !life.current()
        || !ctx.locally_owned()
        || ctx.spawn() != spawn
        || ctx.network_controller() != controller
        || ctx.current_action() != action
        || ctx.health().0 == 0
    {
        return;
    }
    if launched {
        request(ctx, brain::capture::HIT);
        return;
    }
    if !expired || !brain::ready(slot, done, elapsed, landed) {
        return;
    }
    let next = movement::decide(ctx, slot);
    if next != brain::IDLE || slot != brain::IDLE || done {
        request(ctx, next);
    }
}
