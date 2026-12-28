//! Checked CommonLarge replication for em115. GU retains its native health,
//! break, ailment and controller state. This codec only follows accepted AI.
mod notices;
mod wire;

use crate::{brain, port, with_state};
use mhgu_sdk::{
    entity::MonsterSpawn,
    geometry::Angle,
    hunter::party::Roster,
    monster::{
        ActionId,
        context::MonsterContext,
        network::{self, CheckedCodec, Words},
    },
};
use notices::Notices;
use wire::{Frame, Pose, Receiver, Sender};

pub static CODEC: CheckedCodec = CheckedCodec {
    pack,
    unpack,
    snapshot: Some(receive),
};

#[derive(Clone, Copy, PartialEq)]
struct Body {
    hp: u32,
    mask: u16,
    stagger: [u8; 8],
    parts: [u16; 8],
}

#[derive(Default)]
pub struct Link {
    spawn: Option<MonsterSpawn>,
    controller: Option<(Option<u8>, bool)>,
    health: Option<Body>,
    notices: Notices,
    tx: Sender,
    rx: Receiver,
    queued: Option<(u8, Frame, Option<Pose>)>,
    heading: Option<(u8, u8, u16)>,
}

impl Link {
    fn bind(&mut self, spawn: MonsterSpawn) {
        if self.spawn != Some(spawn) {
            *self = Self {
                spawn: Some(spawn),
                ..Self::default()
            };
        }
    }
}

fn frame(state: &crate::State, slot: u8, yaw: u16) -> Frame {
    Frame {
        slot,
        target: state.target,
        opened: state.opened,
        brain: state.brain.packed(),
        yaw,
        aim: state.aim,
    }
}

fn valid(ctx: &MonsterContext<'_>) -> bool {
    ctx.actor_address() != 0 && ctx.kind() == port::SPECIES
}

fn restore(packet: Frame, entry: bool) -> Option<brain::Brain> {
    let brain = brain::Brain::restore(packet.brain)?;
    brain
        .accepts(packet.slot, packet.opened, entry, packet.target.is_some())
        .then_some(brain)
}

extern "C" fn pack(ctx: &MonsterContext<'_>, action: ActionId, out: &mut Words) {
    *out = [0; 4];
    if !valid(ctx) || !ctx.locally_owned() || action.group != 3 || !brain::valid(action.slot) {
        return;
    }
    let spawn = ctx.spawn();
    let yaw = ctx.yaw();
    with_state(ctx, |s| {
        s.link.bind(spawn);
        let packet = frame(s, action.slot, yaw);
        if let Some((words, _)) = s.link.tx.send(packet, true, None) {
            s.link.notices.new_action();
            *out = words;
        }
    });
}

extern "C" fn unpack(ctx: &MonsterContext<'_>, action: ActionId, words: &Words) -> bool {
    if !valid(ctx) || ctx.locally_owned() {
        return false;
    }
    // Flinch, stun and death are fully native actions. No phase update
    // may force a native action or masquerade as the death transition.
    if action.group != 3 {
        return *words == [0; 4];
    }
    let Some(peer) = ctx.network_controller().filter(|&n| n < 4) else {
        return false;
    };
    let previous = ctx.current_action();
    let spawn = ctx.spawn();
    with_state(ctx, |s| {
        s.link.bind(spawn);
        let (was_open, phase) = (s.opened, s.brain.phase());
        let Some((packet, _)) = s.link.rx.accept(peer, action.slot, true, *words, |v| {
            let Some(decoded) = restore(v, true) else {
                return false;
            };
            if v.slot >= brain::capture::FIRST {
                return was_open
                    && decoded.phase() == phase
                    && previous.group == 3
                    && brain::capture::follows(previous.slot, v.slot, phase);
            }
            (!was_open || v.opened) && decoded.phase() >= phase
        }) else {
            return false;
        };
        let Some(brain) = restore(packet, true) else {
            return false;
        };
        // GU will install the new pose and action after this callback.
        // Only the real entry advances the brain and resets local effects.
        s.brain = brain;
        s.aim = packet.aim;
        s.target = packet.target;
        s.opened = packet.opened;
        s.link.queued = None;
        s.link.heading = Some((peer, action.slot, packet.yaw));
        true
    })
}

extern "C" fn receive(ctx: &MonsterContext<'_>, words: &Words) {
    if !valid(ctx) || ctx.locally_owned() || ctx.health().0 == 0 {
        return;
    }
    let Some(peer) = ctx.network_controller().filter(|&n| n < 4) else {
        return;
    };
    let current = ctx.current_action();
    if current.group != 3 || !brain::valid(current.slot) {
        return;
    }
    let spawn = ctx.spawn();
    with_state(ctx, |s| {
        s.link.bind(spawn);
        // Waiting actors may retain GU's entry bit until the first real MOT.
        if ctx.entering_action() && (s.opened || current.slot != brain::IDLE) {
            return;
        }
        let (opened, phase) = (s.opened, s.brain.phase());
        if let Some((packet, pose)) = s.link.rx.accept(peer, current.slot, false, *words, |v| {
            v.opened == opened && restore(v, false).is_some_and(|b| b.phase() == phase)
        }) {
            s.link.queued = Some((peer, packet, pose));
        }
    });
}

fn follow(ctx: &mut MonsterContext<'_>, action: ActionId, peer: u8) {
    let entering = ctx.entering_action();
    let correction = with_state(ctx, |s| {
        let heading = s.link.heading.take();
        if entering && (s.opened || action.slot != brain::IDLE) {
            s.link.queued = None;
            return heading
                .filter(|(owner, slot, _)| *owner == peer && *slot == action.slot)
                .map(|(_, _, yaw)| (yaw, None));
        }
        let (owner, packet, pose) = s.link.queued.take()?;
        if owner != peer || packet.slot != action.slot || s.opened != packet.opened {
            return None;
        }
        let brain = restore(packet, false)?;
        if !s.brain.sync_sample(brain) {
            return None;
        }
        // Target and aim were fixed by the accepted type-1 command.
        // Never redirect an outstanding local turn with a later sample.
        // The model cursor and attack windows belong to the accepted action.
        // Never rewind a clock or replay a prior marker on a delayed sample.
        let ahead = pose.and_then(|mut p| {
            p.elapsed = s.pursuit.correct(action.slot, p.elapsed, s.elapsed)?;
            let before = core::mem::replace(&mut s.elapsed, p.elapsed);
            Some((before, p))
        });
        if brain::capture::timed(action.slot) && ahead.is_none() {
            return None;
        }
        Some((packet.yaw, ahead))
    });
    if let Some((yaw, pose)) = correction {
        ctx.set_yaw(Angle::from_units(yaw));
        if let Some((before, p)) = pose {
            ctx.set_motion_position(p.position);
            // The ordinary tick starts at p.elapsed. Only present the
            // previously unseen half-open range; never dispatch combat here.
            if p.crosses_time(before, ctx.character().area() == 1 && ctx.in_active_area())
                && ctx.current_action() == action
                && !ctx.locally_owned()
                && ctx.network_controller() == Some(peer)
                && ctx.health().0 > 0
            {
                crate::effects::scripted(ctx, action.slot, before, p.elapsed);
            }
        }
    }
}

/// Select only a live remote player whom GU can see in this monster's area.
/// Never relay to a local simulated hunter, spectator or departed member.
fn candidate(ctx: &MonsterContext<'_>, owner: u8) -> Option<u8> {
    let roster = unsafe { Roster::current() }?;
    ctx.hunter_actors_in_area()
        .into_iter()
        .enumerate()
        .find_map(|(slot, h)| {
            let h = h?;
            (slot as u8 != owner
                && roster.peer(slot) == Some(h.actor_address())
                && h.is_quest()
                && unsafe { h.is_alive() })
            .then_some(slot as u8)
        })
}

/// Run before consuming the GU entry phase, including group 11 and HP zero.
pub fn update(ctx: &mut MonsterContext<'_>, action: ActionId, dt: f32) -> bool {
    if !valid(ctx) {
        return false;
    }
    let (hp, maximum) = ctx.health();
    let dead = hp == 0 || action.group == 11;
    let ctrl = ctx.network_controller();
    let owned = ctx.locally_owned();
    let role = (ctrl, owned);
    let sender = ctrl.filter(|&n| n < 4 && owned && !dead);
    let spawn = ctx.spawn();
    let body = Body {
        hp,
        mask: ctx.broken_parts_mask(),
        stagger: core::array::from_fn(|i| ctx.part_break_state(i as u8)),
        parts: core::array::from_fn(|i| ctx.part_durability(i as u8)),
    };
    let (new_role, changed, notify, open) = with_state(ctx, |s| {
        let state = &mut s.link;
        state.bind(spawn);
        let previous = state.controller.replace(role);
        let new_role = previous != Some(role);
        let changed = state.health.replace(body) != Some(body);
        if new_role {
            state.rx.select(ctrl);
            // A decoded pair can wait until a later tick. 1 -> None -> 1
            // must not revive the first controller's queued pose or heading.
            state.queued = state.queued.filter(|(peer, ..)| Some(*peer) == ctrl);
            state.heading = state.heading.filter(|(peer, ..)| Some(*peer) == ctrl);
            state
                .notices
                .role_change(previous.is_some_and(|v| v.0.is_some() && ctrl.is_some()));
        }
        if !owned || dead || action.group != 3 {
            state.tx.release();
        }
        if owned || dead || action.group != 3 {
            state.rx.release();
            state.queued = None;
            state.heading = None;
        }
        let notify = state
            .notices
            .status(sender.is_some(), new_role || changed, dt);
        (new_role, changed, notify, s.opened)
    });
    if new_role {
        forge::log::prelude::info!(
            "[em115-owner] ctrl={ctrl:?} owned={owned} hp={hp} set={} rev={} action={}:{}",
            spawn.set_id,
            spawn.revision,
            action.group,
            action.slot
        );
    }
    if new_role || changed {
        forge::log::prelude::info!(
            "[em115-hp] ctrl={ctrl:?} owned={owned} hp={hp} mask={} stagger={:?} parts={:?}",
            body.mask,
            body.stagger,
            body.parts
        );
    }
    if notify {
        // This asks GU to send its own type-2 status. It never writes HP.
        let sent = ctx.publish_native_status();
        if new_role {
            forge::log::prelude::info!("[em115-state] ctrl={ctrl:?} native={sent} hp={hp}");
        }
    }
    let waiting = notices::intro_wait(action.group, action.slot, open);
    if dead || (action.group != 3 && !waiting) {
        let _ = with_state(ctx, |s| s.link.notices.offer(None, 0.));
        return true;
    }
    if action.group == 3
        && !owned
        && let Some(peer) = ctrl.filter(|&n| n < 4)
    {
        follow(ctx, action, peer);
    }
    let may_relay = waiting
        && hp == maximum
        && body.mask == 0
        && !ctx.in_active_area()
        && ctx.character().area() == 1
        && ctx.current_action() == action;
    let member = sender.filter(|_| may_relay).and_then(|n| candidate(ctx, n));
    let offer = with_state(ctx, |s| s.link.notices.offer(member, dt));
    if let Some(seat) = offer
        && ctx.yield_to_hunter(seat)
    {
        with_state(ctx, |s| s.link.notices.transferred());
        forge::log::prelude::info!("[em115-relay] from={ctrl:?} to={seat} hp={hp}");
        return false;
    }
    if waiting && action.group == 3 {
        // The host returns immediately after movement::wait in this phase.
        publish(ctx, action, dt);
    }
    true
}

/// Called after local progression. No type-9 payload contains an entry command.
pub fn publish(ctx: &MonsterContext<'_>, action: ActionId, dt: f32) {
    if !valid(ctx)
        || !ctx.locally_owned()
        || ctx.network_controller().is_none_or(|n| n >= 4)
        || action.group != 3
        || !brain::valid(action.slot)
        || action != ctx.current_action()
        || ctx.health().0 == 0
    {
        return;
    }
    let yaw = ctx.yaw();
    let position = ctx.simulation_position();
    let packets = with_state(ctx, |s| {
        if !s.link.notices.sample(action.slot, dt) {
            return None;
        }
        let pose = wire::paired(action.slot).then_some(Pose {
            elapsed: s.pursuit.report(action.slot, s.elapsed),
            position,
        });
        let state = frame(s, action.slot, yaw);
        s.link.tx.send(state, false, pose)
    });
    let Some((header, pose)) = packets else {
        return;
    };
    let Some(life) = crate::Instance::of(ctx) else {
        return;
    };
    let spawn = ctx.spawn();
    let controller = ctx.network_controller();
    if network::send(ctx, &header)
        && let Some(position) = pose
        && life.current()
        && ctx.spawn() == spawn
        && ctx.locally_owned()
        && ctx.network_controller() == controller
        && ctx.current_action() == action
        && ctx.health().0 != 0
    {
        network::send(ctx, &position);
    }
}
