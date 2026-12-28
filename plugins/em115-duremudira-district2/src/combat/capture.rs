//! CEnemy145 3:8/15/27 waits for a hunter thrown by family 132:19.
//! A local hit, a paid settlement and entry into a native launch are
//! three different things. No shield/evade override or outgoing packet.
use super::{Primary, active, status, with_state};
use crate::Instance;
use mhgu_sdk::{
    entity::MonsterSpawn,
    hunter::{
        Hunter,
        party::{self, Member, Role},
    },
    monster::{context::MonsterContext, hit::HunterHit},
    scene::Scene,
    service::on_game_thread,
    sync::Shared,
};
use tenrou_sdk::tower::{DISTRICT_II, MAP};

#[derive(Clone, Copy)]
pub(super) struct Window {
    spawn: MonsterSpawn,
    slot: u8,
    clip: u16,
    row: u16,
    age: f32,
    serial: Option<u16>,
    controller: Option<u8>,
    can_report: bool,
}

#[derive(Clone, Copy)]
struct Receipt {
    life: Instance,
    hunter: u32,
    member: Option<Member>,
    slot: u8,
    serial: u16,
    hp: i16,
    paid: bool,
}

static LOCAL: Shared<Option<Receipt>> = Shared::new(None);

pub(super) fn reset() {
    LOCAL.with(|p| *p = None);
}

pub(super) fn destroyed(actor: u32) {
    LOCAL.with(|p| {
        p.take_if(|r| r.life.address == actor);
    });
}

pub(super) fn blocked(hunter: u32) {
    LOCAL.with(|p| {
        p.take_if(|r| r.hunter == hunter);
    });
}

pub(super) fn queue(ctx: &MonsterContext<'_>, clip: u16, row: u16) {
    let action = ctx.current_action();
    if action.group != 3 || !matches!(clip, 109 | 113) {
        return;
    }
    destroyed(ctx.actor_address());
    let window = Window {
        spawn: ctx.spawn(),
        slot: action.slot,
        clip,
        row,
        age: 0.,
        serial: None,
        controller: ctx.network_controller(),
        can_report: clip == 109 && (244..=252).contains(&action.slot) && ctx.locally_owned(),
    };
    with_state(ctx, |s| s.volleys.lift = Some(window));
}

// The shell callback is after GU's equivalent source cooldown pass.
// T0 initializes. T1..17 is live. T18 expires before the next admission.
// Same-action MOT changes also retire it (HD 11322980, shell flag 4).
pub(super) fn advance(ctx: &mut MonsterContext<'_>, life: Instance, dt: f32) {
    let Some(mut w) = with_state(ctx, |s| s.volleys.lift) else {
        return;
    };
    let action = ctx.current_action();
    let valid =
        action.group == 3 && action.slot == w.slot && ctx.character().packed_motion() == w.clip;
    if dt.is_finite() && dt > 0. {
        w.age += dt;
    }
    // A repeated slot, controller and address do not identify the same
    // GU spawn. The authorization is lost even if this set later returns.
    w.can_report &= valid
        && ctx.locally_owned()
        && ctx.spawn() == w.spawn
        && ctx.network_controller() == w.controller;
    if !w.can_report || w.age >= 60. {
        destroyed(life.address);
    }
    let current = ctx.attack_channel(Primary).map(|hit| hit.hit_serial());
    if !valid || w.age >= 36. {
        if w.serial.is_some() && w.serial == current {
            ctx.close_attack_channel(Primary);
            if !life.current() {
                return;
            }
        }
        if w.serial.is_some() {
            with_state(ctx, |s| {
                let hit = &mut s.volleys.channels[Primary as usize];
                if hit.is_some_and(|(id, _)| Some(id) == w.serial) {
                    *hit = None;
                }
            });
        }
        // A real contact at the end of the hit interval can enter the
        // launch on a later update. Never reopen the expired shape.
        if !valid || !w.can_report || w.age >= 60. {
            with_state(ctx, |s| s.volleys.lift = None);
            return;
        }
    } else if w.age >= 2. && w.serial.is_none() {
        status::open(ctx, Primary, w.row);
        if !life.current() {
            return;
        }
        let Some(hit) = ctx
            .attack_channel(Primary)
            .filter(|hit| Some(hit.hit_serial()) != current)
        else {
            with_state(ctx, |s| s.volleys.lift = None);
            return;
        };
        hit.set_window(0., 36. - w.age);
        w.serial = Some(hit.hit_serial());
    }
    with_state(ctx, |s| s.volleys.lift = Some(w));
}

fn arena() -> bool {
    matches!(Scene::current(), Some(Scene::Quest(q)) if q.map_id() == MAP
        && q.area() == 1 && DISTRICT_II.numbers().contains(&q.number()))
}

fn hp(h: Hunter<'_>) -> i16 {
    // GU uPlayerQuest HP is a signed halfword; only called for a fresh,
    // local quest hunter on the game thread, never on a retained pointer.
    unsafe { ((h.actor_address() + 5078) as *const i16).read_unaligned() }
}

fn launch(h: Hunter<'_>) -> bool {
    matches!(h.current_action(), (64, 6 | 7))
}

// Called after status.rs accepted GU 178B00, the local area, a non-evading
// hunter, the exact current hit ring ID and the live HDE identity.
pub(super) fn offered(ctx: &MonsterContext<'_>, hit: &HunterHit<'_>) {
    if (hit.hit_power(), hit.hit_reaction(), hit.reaction()) != (120, 3, 3) {
        return;
    }
    let Some(life) = Instance::of(ctx) else {
        return;
    };
    let Some(w) = with_state(ctx, |s| s.volleys.lift) else {
        return;
    };
    let h = hit.hunter();
    let actor = h.actor_address();
    let slot = ctx.current_action().slot;
    let serial = hit.hit_serial();
    if !w.can_report
        || w.clip != 109
        || w.slot != slot
        || !(2.0..36.0).contains(&w.age)
        || ctx.character().packed_motion() != 109
        || w.serial != Some(serial)
        || !ctx.locally_owned()
        || ctx.spawn() != w.spawn
        || ctx.network_controller() != w.controller
        || !ctx.attack_channel(Primary).is_some_and(|ch| {
            ch.hit_serial() == serial
                && ch.owner_address() == life.address
                && ch.delay() <= 0.
                && ch.duration() >= 0.
        })
        || !h.is_quest()
        || launch(h)
        || hp(h) <= 0
    {
        return;
    }
    let member = party::member(actor);
    if member.is_some_and(|m| m.role != Role::Player)
        || (member.is_none() && w.controller.is_some())
    {
        return;
    }
    let next = Receipt {
        life,
        hunter: actor,
        member,
        slot,
        serial,
        hp: hp(h),
        paid: false,
    };
    LOCAL.with(|pending| *pending = Some(next));
}

fn matches_hunter(r: Receipt, h: Hunter<'_>) -> bool {
    r.life.current()
        && r.hunter == h.actor_address()
        && h.is_quest()
        && h.area() == 1
        && hp(h) > 0
        && party::member(r.hunter) == r.member
        && unsafe { status::current(h.actor_address(), r.serial) }
}

// TEX3.take is called from the host after native 2F38F8. Base-form row
// 19 has no toxin. Its receipt never adds a bit to TEX3 or a fake dose.
pub(super) fn settled(actor: u32) {
    let Some(r) = LOCAL.with(|p| p.take_if(|r| r.hunter == actor && !r.paid)) else {
        return;
    };
    let Some(h) = (unsafe { Hunter::local() }) else {
        return;
    };
    if !matches_hunter(r, h) || !arena() || hp(h) >= r.hp {
        return;
    }
    let timer = unsafe { h.evade_invulnerability_remaining() };
    if !timer.is_finite() || timer > 0. || unsafe { *((actor + 10058) as *const u8) & 1 != 0 } {
        return;
    }
    LOCAL.with(|p| *p = Some(Receipt { paid: true, ..r }));
}

pub(crate) fn caught(ctx: &MonsterContext<'_>, slot: u8) -> bool {
    if !on_game_thread() || !(244..=252).contains(&slot) {
        return false;
    }
    let Some(r) = LOCAL.with(|p| *p) else {
        return false;
    };
    if !r.paid || r.life.address != ctx.actor_address() {
        return false;
    }
    let w = with_state(ctx, |s| s.volleys.lift);
    let action = ctx.current_action();
    let h = unsafe { Hunter::local() };
    if !active(ctx)
        || !arena()
        || !ctx.locally_owned()
        || action.group != 3
        || action.slot != slot
        || slot != r.slot
        || ctx.character().packed_motion() != 109
        || !w.is_some_and(|w| {
            w.can_report
                && w.spawn == ctx.spawn()
                && w.slot == slot
                && w.clip == 109
                && w.serial == Some(r.serial)
                && ctx.network_controller() == w.controller
                && w.age < 60.
        })
        || !h.is_some_and(|h| matches_hunter(r, h))
    {
        destroyed(r.life.address);
        return false;
    }
    // GU 2BB164 may have already set its own airborne protection. Do not
    // confuse that with a successful evasive action before the contact.
    if !h.is_some_and(launch) || unsafe { *((r.hunter + 5) as *const u8) } != 1 {
        return false;
    }
    let consumed = LOCAL.with(|p| {
        p.take_if(|q| {
            q.life.generation == r.life.generation
                && q.life.address == r.life.address
                && q.hunter == r.hunter
                && q.serial == r.serial
                && q.paid
        })
        .is_some()
    });
    if consumed {
        // A request can be deferred by GU. Close only the branch token,
        // never the attack shape or anyone else's genuine contact.
        with_state(ctx, |s| {
            if let Some(window) = &mut s.volleys.lift {
                window.can_report = false;
            }
        });
    }
    consumed
}
