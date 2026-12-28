//! One optional netEmUniqueData type 9 alongside the SDK's MRS1. Never
//! replace the SDK handler. Unknown tags pass through GU and the SDK intact.
use super::{ACTORS, MonsterContext, ai, wire};
use crate::{encounter, port};
use mhgu_sdk::{
    combat::damage::HunterDamage,
    equipment::EquipmentManager,
    hunter::party::{self, Role, Roster},
    service::on_game_thread,
    weapon::EquipmentId,
};

const MAGIC: u32 = u32::from_le_bytes(*b"DHR1");
const COUNTER: u32 = u32::from_le_bytes(*b"DHC1");
const TOTAL: u32 = u32::from_le_bytes(*b"DHT2");
// The older seals have no binding for an isolated native projectile.
const CLOSE: u32 = u32::from_le_bytes(*b"DHF5");
const VTABLE: u32 = 0x1741604;

#[repr(C)]
struct Packet {
    priority: u8,
    sender: u8,
    uid: u8,
    kind: u8,
    set: u16,
    revision: u8,
    enemy: u8,
    magic: u32,
    species: mhgu_sdk::monster::MonsterKind,
    area: u8,
    roster: u8,
    shot: wire::Shot,
}
const _: () = assert!(size_of::<Packet>() == 40);

fn member() -> u8 {
    let get: unsafe extern "C" fn() -> u32 =
        unsafe { core::mem::transmute(forge::mem::text_addr() + 0x49694) };
    unsafe { get() as u8 }
}

// Resolve the actual combatant only for a credit, never once per tick.
// The hub's profile and an independent style's GU display stub are not
// authority for HitSync. Missing services leave native damage untouched.
fn native_source(slot: u8, role: Role) -> Option<u16> {
    let actor = if role == Role::Player {
        unsafe { mhgu_sdk::hunter::local() }?
    } else {
        unsafe { Roster::current() }?.peer(slot as usize)?
    };
    let m = party::member(actor)?;
    if m.slot != slot || m.role != role {
        return None;
    }
    let load = m.loadout()?;
    let kind = unsafe { mhgu_sdk::hunter::equipped_weapon(actor) };
    let registered = EquipmentId::new(load.equipment).and_then(|id| {
        Some(
            EquipmentManager::current()?
                .weapons()
                .definition(id)?
                .weapon
                .get(),
        )
    });
    wire::Balance::native_kind(load.weapon, load.equipment, kind, registered).then_some(load.weapon)
}

fn route(ctx: &MonsterContext<'_>, peer: u8, roster: u8, counter: bool) -> Option<u32> {
    let controller = ctx.network_controller()?;
    if ctx.locally_owned() && (!counter || peer != controller) {
        return None;
    }
    addressed(ctx, peer, roster, counter, controller)
}

fn addressed(
    ctx: &MonsterContext<'_>,
    peer: u8,
    roster: u8,
    counter: bool,
    controller: u8,
) -> Option<u32> {
    if peer >= 4
        || controller >= 4
        || (!counter && controller == peer)
        || ctx.kind() != port::SPECIES
        || ctx.health().0 == 0
        || ctx.character().area() != 1
        || !unsafe { mhgu_sdk::hunter::local() }.is_some_and(encounter::fighting)
        || !ctx.hunter_actors_in_area()[peer as usize]
            .is_some_and(|h| h.is_quest() && (counter || ai::ranged::gunner(h.equipped_weapon())))
    {
        return None;
    }
    let spawn = ctx.spawn();
    Some(
        (u32::from(spawn.set_id) << 16)
            | (u32::from(spawn.revision) << 8)
            | u32::from((peer << 6) | (controller << 4) | (roster & 15)),
    )
}

// Run on the local damage callback only. Release ACTORS before calling GU.
pub(in crate::actor) fn local_hit(hit: &HunterDamage, direct: Option<(u32, u32, bool)>) {
    let weapon = native_source(hit.hunter_slot, Role::Player);
    let packet = ACTORS.with(|all| {
        if all.len() != 1 {
            return None;
        }
        let (&actor, s) = all.iter_mut().next()?;
        let slot = hit.hunter_slot;
        let ctx = unsafe { MonsterContext::from_raw(actor) }?;
        let spawn = ctx.spawn();
        if s.sync.parts.scope() != Some((spawn.set_id, spawn.revision, ctx.health().1)) {
            return None;
        }
        let counter = !hit.source.is_none();
        let live = s.sync.membership?;
        let mut verified = false;
        if !counter
            && slot < 4
            && live.count_ones() > 1
            && matches!(weapon, None | Some(4 | 6 | 10))
        {
            let reason = match direct {
                _ if weapon.is_none() => "identity",
                _ if ctx.locally_owned() => "owner",
                None => "no-frame",
                Some((target, _, _)) if target != actor => "target",
                Some((_, 0, _)) => "no-queue",
                Some((_, u32::MAX, _)) => "split",
                Some((_, n, _)) if n != hit.amount => "amount",
                Some((_, _, false)) => "projectile",
                Some((_, _, true)) => {
                    verified = true;
                    "native"
                }
            };
            // At most one successful and one declined sample per local seat.
            let bit = 1 << (2 * slot + u8::from(verified));
            if s.sync.projectile_log & bit == 0 {
                s.sync.projectile_log |= bit;
                forge::log::prelude::info!(
                    "[em114-projectile] slot={slot} reason={reason} part={} amount={} queued={:?}",
                    hit.part,
                    hit.amount,
                    direct.map(|v| v.1)
                );
            }
        }
        if weapon.is_none() {
            s.sync.balance.unsupported();
            return None;
        }
        let parts = &mut s.sync.parts;
        let modifier = unsafe {
            wire::PartEffect::new(
                ((actor + 5164) as *const u32).read(),
                ((actor + 5168) as *const u16).read(),
            )
        };
        if verified {
            s.sync
                .balance
                .credit(slot, hit.part, hit.amount, modifier, true);
        } else {
            s.sync.balance.note(slot, hit.part, hit.amount, modifier);
        }
        let roster = if ctx.locally_owned() {
            if !counter || s.sync.authority != Some((Some(slot), true)) {
                return None;
            }
            live
        } else {
            parts.shot_roster(live)?
        };
        // The SDK reports after GU accepted the hit. At this point the
        // shooter still has the same 0x142C fields sent by hitsync.
        let effect = modifier?;
        if !ctx.locally_owned() && !parts.local_hit(slot, roster, hit.part, hit.amount, effect) {
            return None;
        }
        let route = route(&ctx, slot, roster, counter)?;
        let shot = if ctx.locally_owned() {
            let base = super::record(&ctx, ctx.health().0, true);
            parts.counter(route, base, hit.part, hit.amount, effect)?
        } else if counter {
            parts.shot(slot, route)?
        } else {
            parts.queue_shot(slot, route)?
        };
        Some((actor, build(&ctx, slot, roster, shot, counter)?))
    });
    if let Some((actor, packet)) = packet
        && packet.sender == member()
        && unsafe { send(&packet) }
    {
        if packet.magic == COUNTER {
            ACTORS.with(|all| {
                if let Some(state) = all.get_mut(&actor) {
                    state.sync.notices.counter_sent(packet.sender);
                }
            });
        }
        forge::log::prelude::info!(
            "[em114-witness] sent={} hp={} tag={:x} source={} part={} amount={} ledger={:?}",
            packet.sender,
            packet.shot.hp,
            packet.magic,
            hit.source.kind,
            hit.part,
            hit.amount,
            packet.shot.detail()
        );
    }
}

fn build(
    ctx: &MonsterContext<'_>,
    sender: u8,
    roster: u8,
    shot: wire::Shot,
    counter: bool,
) -> Option<Packet> {
    let spawn = ctx.spawn();
    Some(Packet {
        priority: 0,
        sender,
        uid: 0,
        kind: 9,
        set: spawn.set_id,
        revision: spawn.revision,
        enemy: ctx.roster_slot()? as u8,
        magic: if counter { COUNTER } else { MAGIC },
        species: ctx.kind(),
        area: 1,
        roster,
        shot,
    })
}

pub(super) fn echo(ctx: &MonsterContext<'_>, (slot, original, shot): (u8, u32, wire::Shot)) {
    let roster = original as u8 & 15;
    if slot == member()
        && route(ctx, slot, roster, false) == Some(original)
        && let Some(packet) = build(ctx, slot, roster, shot, false)
        && unsafe { send(&packet) }
    {
        forge::log::prelude::debug!(
            "[em114-echo] sent={slot} hp={} ledger={:?}",
            shot.hp,
            shot.detail()
        );
    }
}

// Reuse the registered 40-byte quest codec. A balance is only an
// observation, never a request to run damage or a new HitSync report.
pub(super) fn balance(ctx: &MonsterContext<'_>, body: wire::Record, live: u8, dt: f32) {
    let owner = ctx.network_controller().unwrap_or(255);
    let slot = member();
    let spawn = ctx.spawn();
    let group = wire::Group {
        slot,
        owner,
        live,
        maximum: ctx.health().1,
        spawn: u32::from(spawn.set_id) << 16 | u32::from(spawn.revision) << 8,
    };
    let valid = slot < 4 && owner < 4 && ctx.locally_owned() == (owner == slot);
    let (message, report) = super::state(ctx, |s| {
        let b = &mut s.sync.balance;
        let message = if valid {
            b.tick(group, body, dt)
        } else {
            b.interrupt();
            None
        };
        (message, b.report())
    });
    if let Some((event, age, gap, seen, time, held)) = report {
        forge::log::prelude::info!(
            "[em114-reconcile] event={event} slot={slot} owner={owner} live={live} hp={} age={age:.3} gap={gap:.3} seen={seen} time={time:.3} held={held:?}",
            body.hp
        );
    }
    if let Some((closed, shot)) = message
        && let Some(mut packet) = build(ctx, slot, live, shot, false)
    {
        packet.magic = if closed { CLOSE } else { TOTAL };
        unsafe {
            send(&packet);
        }
    }
}

unsafe fn send(data: &Packet) -> bool {
    unsafe {
        let base = forge::mem::text_addr();
        let network = ((base + 0x18843f0) as *const u32).read();
        if network == 0 {
            return false;
        }
        let procedure: unsafe extern "C" fn(u32, u32) -> u32 =
            core::mem::transmute(base + 0x227b3c);
        let process = procedure(network, 68);
        if process == 0
            || ((process + 16) as *const u8).read() == 0
            || ((process + 36) as *const u32).read() == 0
        {
            return false;
        }
        // The native wrapper finishes by freeing its temporary stream.
        // Only the receiving peer can confirm delivery.
        let transmit: unsafe extern "C" fn(u32, &Packet) = core::mem::transmute(base + 0x1f00f8);
        transmit(process, data);
        true
    }
}

fn observe(data: &Packet, source: u8) -> bool {
    if data.sender != source || data.area != 1 || data.species != port::SPECIES || data.roster > 15
    {
        return false;
    }
    let slot = member();
    if slot >= 4 || slot == source {
        return false;
    }
    // Empty cumulative heartbeats carry no entitlement. They may arrive
    // before GU has finished creating the player's quest equipment.
    if (matches!(data.magic, MAGIC | COUNTER) || wire::Balance::has_credit(data.shot))
        && native_source(source, Role::Remote).is_none()
    {
        return false;
    }
    ACTORS.with(|all| {
        if all.len() != 1 {
            return false;
        }
        let Some((&actor, s)) = all.iter_mut().next() else {
            return false;
        };
        let Some(ctx) = (unsafe { MonsterContext::from_raw(actor) }) else {
            return false;
        };
        let spawn = ctx.spawn();
        let counter = data.magic == COUNTER;
        if spawn.set_id != data.set
            || spawn.revision != data.revision
            || s.sync.parts.scope() != Some((data.set, data.revision, ctx.health().1))
            || ctx.roster_slot() != Some(data.enemy.into())
        {
            return false;
        }
        if matches!(data.magic, TOTAL | CLOSE) {
            return ctx.kind() == port::SPECIES
                && ctx.health().0 > 0
                && s.sync
                    .balance
                    .receive(source, data.roster, data.magic == CLOSE, data.shot);
        }
        if ctx.locally_owned() {
            if ctx.network_controller() == Some(slot)
                && let Some(live) = s.sync.membership
                && let Some(old) = s.sync.parts.late_owner(slot, live, data.roster)
                && let Some(route) = addressed(&ctx, source, data.roster, counter, old)
            {
                return s.sync.parts.observe_late(source, route, data.shot);
            }
            return false;
        }
        s.sync.parts.accepts_roster(s.sync.membership, data.roster)
            && route(&ctx, source, data.roster, counter).is_some_and(|route| {
                if counter {
                    s.sync
                        .parts
                        .observe_counter(slot, data.roster, source, route, data.shot)
                } else {
                    s.sync
                        .parts
                        .observe_shot(slot, data.roster, source, route, data.shot)
                }
            })
    })
}

pub(in crate::actor) unsafe extern "C" fn receipt(packet: u32, source: u32) {
    if source < 4
        && on_game_thread()
        && packet != 0
        && unsafe { (packet as *const u32).read() } == forge::mem::text_addr() + VTABLE
    {
        let data = unsafe { &*((packet + 8) as *const Packet) };
        if data.kind != 9
            || !matches!(data.magic, MAGIC | COUNTER | TOTAL | CLOSE)
            || !observe(data, source as u8)
        {
            return;
        }
        if matches!(data.magic, MAGIC | COUNTER) {
            forge::log::prelude::info!(
                "[em114-witness] received={source} hp={} ledger={:?}",
                data.shot.hp,
                data.shot.detail()
            );
        }
    }
}
