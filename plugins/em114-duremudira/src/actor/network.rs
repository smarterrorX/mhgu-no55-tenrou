//! GU CheckedCodec adapter. The pure packet rules live in crate::wire.
mod peer;
use super::{ACTORS, ai, control::Party, reactions, state};
use crate::wire::{self, Frame, Record};
use mhgu_sdk::monster::{
    ActionId,
    context::MonsterContext,
    network::{self, CheckedCodec, Words},
};
pub(super) use peer::{local_hit, receipt};

pub(super) const INTRO: ActionId = ActionId::new(3, ai::OPENER);
type Health = (u32, u16, [u16; 7]);

#[derive(Default)]
pub(super) struct Sync {
    health: Option<Health>,
    notices: wire::StatusNotices,
    opening: wire::Opening,
    relay: wire::Relay,
    controllers: wire::Controllers,
    tail_yaw: Option<u16>,
    pub(super) goal: Option<([f32; 2], f32)>,
    pub(super) membership: Option<u8>,
    pub(super) parts: wire::PartStream,
    balance: wire::Balance,
    projectile_log: u8,
    stream: wire::Stream,
    pub authority: Option<(Option<u8>, bool)>,
    pub elapsed: f32,
}

impl Sync {
    fn bind_receipts(&mut self, ctx: &MonsterContext<'_>, maximum: u32) {
        let spawn = ctx.spawn();
        if self.parts.bind_spawn(spawn.set_id, spawn.revision) {
            // No retirement, echoes or old seals may pass a native rebind.
            self.balance.interrupt();
        }
        self.parts.set_maximum(maximum);
    }
}

// The host selects a target before requesting a turn. Send the locked heading
// separately from the current one so joining a turn cannot change its endpoint.
pub(super) static CODEC: CheckedCodec = CheckedCodec {
    pack,
    unpack,
    snapshot: Some(receive),
};
fn id(action: ActionId) -> u16 {
    u16::from_le_bytes([action.group, action.slot])
}
fn packet(ctx: &MonsterContext<'_>, action: ActionId, snapshot: bool) -> Option<Words> {
    let yaw = ctx.yaw();
    state(ctx, |s| {
        let frame = Frame {
            id: id(action),
            target: s.target,
            yaw,
            aim: s.aim,
            brain: s.brain.packed(),
        };
        let phase = (!snapshot).then_some((s.ambient * 2.) as u8);
        s.sync.stream.encode_phase(frame, snapshot, phase)
    })
}
extern "C" fn pack(ctx: &MonsterContext<'_>, action: ActionId, out: &mut Words) {
    *out = packet(ctx, action, false).unwrap_or_default();
}
extern "C" fn unpack(ctx: &MonsterContext<'_>, action: ActionId, data: &Words) -> bool {
    accept(ctx, Some(action), data)
}
extern "C" fn receive(ctx: &MonsterContext<'_>, data: &Words) {
    if wire::is_action(*data) {
        accept(ctx, None, data);
        return;
    }
    if !ctx.locally_owned()
        && let Some(peer) = ctx.network_controller()
    {
        if wire::is_shoulder(*data) {
            let current = id(ctx.current_action());
            state(ctx, |s| {
                if crate::pose::recovery(s.clip, s.last)
                    && let Some(goal) = s.sync.stream.shoulder_target(peer, current, *data)
                    && super::in_ring([goal[0], 0., goal[1]])
                {
                    s.sync.goal = Some((goal, s.last));
                }
            });
            return;
        }
        let maximum = ctx.health().1;
        let received = state(ctx, |s| {
            s.sync.bind_receipts(ctx, maximum);
            s.sync.parts.receive(peer, *data);
            s.reactions.receive(peer, *data, maximum);
            s.sync.parts.diagnostic()
        });
        if let Some((from, serial, record)) = received {
            forge::log::prelude::info!(
                "[em114-rx] ctrl={from} seq={serial} hp={} cut={} parts={:?}",
                record.hp,
                record.cut,
                record.parts
            );
        }
    }
}
fn accept(ctx: &MonsterContext<'_>, action: Option<ActionId>, data: &Words) -> bool {
    let Some(peer) = ctx.network_controller() else {
        return false;
    };
    let [group, slot] = (data[0] as u16).to_le_bytes();
    if group == 3 && !ai::valid(slot) {
        return false;
    }
    let current = id(ctx.current_action());
    if wire::is_continuation(*data) && current != data[0] as u16 {
        return false;
    }
    state(ctx, |s| {
        let Some(frame) = s.sync.stream.accept(peer, action.map(id), *data) else {
            return false;
        };
        if action.is_none() && current != frame.id {
            return false;
        }
        if action.is_some()
            && let Some(tick) = s.sync.stream.phase()
        {
            // Realign on entry only. Late snapshots must never replay a tick.
            s.ambient = f32::from(tick) * 0.5;
        }
        s.brain.restore(frame.brain);
        crate::settings::accept_owner(s.brain.enhanced(), s.brain.is_classic());
        s.target = frame.target;
        s.aim = frame.aim;
        let at = if action.is_none() { s.last } else { 0. };
        s.remote_yaw = crate::timing::replica_yaw(s.clip, at, frame.yaw, &mut s.sync.tail_yaw);
        true
    })
}

pub(super) fn publish_aim(ctx: &MonsterContext<'_>, action: ActionId) {
    if ctx.locally_owned()
        && ctx.network_controller().is_some()
        && let Some(words) = packet(ctx, action, true)
    {
        if network::send(ctx, &words)
            && state(ctx, |s| crate::pose::recovery(s.clip, s.last))
            && let Some(position) = wire::shoulder(words, ctx.simulation_position())
        {
            network::send(ctx, &position);
        }
    }
}

fn inherit(ctx: &mut MonsterContext<'_>, before: Record, next: Record) {
    for (i, (&new, &old)) in next.parts.iter().zip(&before.parts).enumerate() {
        if new < old {
            reactions::adjust(ctx, i as u8, old, new);
        }
    }
    ctx.set_health(next.hp);
    forge::log::prelude::info!(
        "[em114-inherit] hp={} -> {} parts={:?} -> {:?}",
        before.hp,
        next.hp,
        before.parts,
        next.parts
    );
}

// Always publish the same Record that passed the controller's checks.
// The E8 or E9 receipt is valid only after the native state has been published.
fn publish(
    ctx: &mut MonsterContext<'_>,
    record: Record,
    owner: Option<u8>,
    maximum: u32,
    include_parts: bool,
) -> bool {
    let Record {
        hp,
        stagger,
        parts,
        cut,
    } = record;
    let header = if include_parts {
        state(ctx, |s| s.sync.parts.encode(hp, stagger, parts))
            .filter(|words| network::send(ctx, words))
    } else {
        None
    };
    // Rage gain is truncated per hit. A new owner cannot reconstruct it
    // from an HP delta, so keep one timer/buildup for every native status.
    let remaining = ctx.enrage_frames();
    let words = state(ctx, |s| s.reactions.encode(hp, remaining));
    network::send(ctx, &words);
    if !ctx.publish_native_status() {
        return false;
    }
    if let Some(seal) = header.and_then(|h| record.seal(h, maximum))
        && network::send(ctx, &seal)
    {
        forge::log::prelude::info!(
            "[em114-tx] ctrl={} seq={} hp={hp} cut={cut} parts={parts:?}",
            owner.unwrap_or(255),
            seal[0] as u16
        );
    }
    true
}

fn record(ctx: &MonsterContext<'_>, hp: u32, online: bool) -> Record {
    Record {
        hp,
        parts: core::array::from_fn(|i| ctx.part_durability(i as u8)),
        stagger: core::array::from_fn(|i| ctx.part_break_state(i as u8)),
        cut: if online {
            reactions::remaining_cut(ctx)
        } else {
            u16::MAX
        },
    }
}

// GU 17260C clears the previous collision pass here. Restore only the
// accepted part totals once, before fresh collisions. GU 97DDC applies them
// with the native part modifiers. Never invoke it or the hit reporter twice.
pub(super) unsafe extern "C" fn clear_damage(actor: u32, status: u32) {
    let hit = ACTORS.with(|m| {
        let sync = &mut m.get_mut(&actor)?.sync;
        let closing = sync.balance.take();
        let fast = sync.parts.take_hits();
        Some((
            fast.or(closing)?,
            sync.membership,
            sync.parts.scope(),
            fast.is_none(),
        ))
    });
    let Some(((slot, before, damage, effect), expected, scope, sealed)) = hit else {
        return;
    };
    // Both candidates have already been consumed. A rejection must not
    // silently retry on a different native record or after a rejoin.
    let apply = || -> Result<(), &'static str> {
        if status == 0 || status != unsafe { ((actor + 5160) as *const u32).read() } {
            return Err("status");
        }
        let ctx = unsafe { MonsterContext::from_raw(actor) }.ok_or("actor")?;
        if ctx.kind() != crate::port::SPECIES
            || !ctx.locally_owned()
            || ctx.network_controller() != Some(slot)
        {
            return Err("owner");
        }
        let spawn = ctx.spawn();
        if scope != Some((spawn.set_id, spawn.revision, ctx.health().1)) {
            return Err("spawn");
        }
        // The heir can legitimately be in camp after a cart. Validate the
        // quest and monster, not a local hunter still standing in area 1.
        if !matches!(mhgu_sdk::scene::Scene::current(), Some(mhgu_sdk::scene::Scene::Quest(q))
            if q.map_id().0 == crate::encounter::TENROU
                && crate::encounter::THUNDER.numbers().contains(&q.number()))
        {
            return Err("quest");
        }
        if expected != Some(super::members()) {
            return Err("roster");
        }
        if record(&ctx, ctx.health().0, true) != before {
            return Err("record");
        }
        let queue = (status + 1160) as *mut [u16; 7];
        if unsafe { queue.read() } != [0; 7] {
            return Err("busy");
        }
        unsafe {
            queue.write(damage);
            ((actor + 5164) as *mut u32).write(effect.rate);
            ((actor + 5168) as *mut u16).write(effect.flags);
        }
        Ok(())
    };
    let result = apply();
    if !sealed {
        ACTORS.with(|all| {
            if let Some(state) = all.get_mut(&actor) {
                state
                    .sync
                    .balance
                    .fast(before, damage, result.is_ok().then_some(effect));
            }
        });
    }
    if let Err(reason) = result {
        forge::log::prelude::info!(
            "[em114-reject] slot={slot} hp={} sealed={sealed} reason={reason}",
            before.hp
        );
    } else {
        forge::log::prelude::info!(
            "[em114-resume] slot={slot} hp={} queued={damage:?} rate={} flags={} sealed={sealed}",
            before.hp,
            f32::from_bits(effect.rate),
            effect.flags
        );
    }
}

// Yielding to GU ends this callback. Do not step a motion as the old owner.
pub(super) struct Tick {
    pub dead: bool,
    pub owner: bool,
}
pub(super) fn update(
    ctx: &mut MonsterContext<'_>,
    action: ActionId,
    active: bool,
    dt: f32,
    party: &Party,
) -> Option<Tick> {
    let (hp, maximum) = ctx.health();
    let dead = action.group == 11 || hp == 0;
    let role = (ctx.network_controller(), ctx.locally_owned());
    let owner = role.0.filter(|&slot| slot < 4 && role.1 && !dead);
    let mut record = record(ctx, hp, role.0.is_some() && !dead);
    let (previous_role, next, echo) = state(ctx, |s| {
        s.sync.controllers.observe(role.0);
        s.sync.bind_receipts(ctx, maximum);
        s.sync.parts.transfer(role, party.live, record, dt);
        (
            s.sync.authority.replace(role),
            s.sync.parts.inherit(role, record, dt),
            s.sync.parts.echo(party.live),
        )
    });
    if !dead
        && !role.1
        && let Some(proof) = echo
    {
        peer::echo(ctx, proof);
    }
    let handoff = previous_role.is_some_and(|old| old != role);
    if let Some(next) = next
        && handoff
        && owner.is_some()
    {
        inherit(ctx, record, next);
        record.hp = ctx.health().0;
        record.parts = core::array::from_fn(|i| ctx.part_durability(i as u8));
    }
    // GU installs CB22C's truncated record and the new controller together.
    // Only the transfer tick may consult the outgoing controller's packet.
    let peer = if handoff && owner.is_some() {
        previous_role.and_then(|(old, local)| old.filter(|_| !local))
    } else {
        role.0.filter(|_| !role.1 && !dead)
    };
    let hp = record.hp;
    let repaired = state(ctx, |s| {
        s.sync
            .parts
            .complete(peer, hp, record.stagger, record.parts)
    });
    if let Some(parts) = repaired {
        for (i, value) in parts.into_iter().enumerate() {
            if value != record.parts[i] && ctx.restore_network_durability(i as u8, value) {
                record.parts[i] = value;
            }
        }
    }
    if !dead && role.0.is_some() && ctx.character().area() == 1 && party.live.count_ones() >= 2 {
        peer::balance(ctx, record, party.live, dt);
    } else {
        state(ctx, |s| s.sync.balance.interrupt());
    }
    reactions::progress(ctx, record.stagger);
    let mask = ctx.broken_parts_mask();
    let status = (hp, mask, record.parts);
    let live = party.live;
    let (previous, membership, clip) = state(ctx, |s| {
        if handoff || ctx.entering_action() || dead {
            s.sync.goal = None;
        }
        if handoff {
            s.remote_yaw = None;
            s.sync.tail_yaw = None;
            if owner.is_some() {
                // Keep the live motion cursor and continue its aim snapshots.
                s.sync.stream.take_over(id(action), (s.ambient * 2.) as u8);
                s.sync.elapsed = 6.;
            } else {
                s.sync.stream.relinquish();
            }
        }
        (
            s.sync.health.replace(status),
            s.sync.membership.replace(live),
            s.clip,
        )
    });
    let changed = previous != Some(status);
    if let Some(parts) = repaired
        && previous.is_none_or(|prev| prev.2 != parts)
    {
        forge::log::prelude::info!("[em114-parts] hp={hp} parts={:?}", record.parts);
    }
    if owner.is_some() && !crate::settings::confirmed() {
        let (enhanced, classic) = state(ctx, |s| (s.brain.enhanced(), s.brain.is_classic()));
        crate::settings::accept_owner(enhanced, classic);
    }
    if previous_role != Some(role) {
        if handoff {
            let (mask, paused, anchor, age, seq) = state(ctx, |s| s.sync.balance.checkpoint());
            forge::log::prelude::info!(
                "[em114-balance] mask={mask} stopped={paused} anchor={anchor} age={age} seq={seq:?}"
            );
        }
        forge::log::prelude::info!(
            "[em114-owner] ctrl={:?} owned={} hp={hp} action={}:{}",
            role.0,
            role.1,
            action.group,
            action.slot
        );
    }
    if membership != Some(live) {
        crate::encounter::stairs::observe(live);
        forge::log::prelude::info!("[em114-members] mask={live}");
    }
    // A sole shooter should resolve their own projectiles in the arena,
    // not against an off-screen collision pose on the controller in camp.
    // Only MOT 11 is exclusively airborne. MOT 120 opens SDT 57 at F2.
    // Never select a controller by area alone once damage has started.
    let high_hold = action == INTRO
        && clip == 11
        && !ctx.entering_action()
        && hp == maximum
        && maximum > 0
        && mask == 0;
    let opening = active && high_hold;
    let present =
        if (!active || opening) && owner.is_some() && !handoff && ctx.character().area() == 1 {
            party.present(ctx)
        } else {
            0
        };
    let early = state(ctx, |s| {
        let sync = &mut s.sync;
        sync.opening
            .advance(
                owner,
                if opening { present } else { 0 },
                dt,
                handoff || hp < maximum,
            )
            .filter(|&to| sync.controllers.can_offer(to))
    });
    if let Some(to) = early {
        // A successful handoff skips the rest of this tick. Preserve
        // the same high column and leave forced migration to GU.
        super::arrival::hold(ctx);
        if ctx.yield_during_intro(to, INTRO) {
            forge::log::prelude::info!(
                "[em114-intro] from={owner:?} to={to} present={present} hp={hp}"
            );
            return None;
        }
    }
    let relay = state(ctx, |s| {
        let sync = &mut s.sync;
        sync.relay
            .advance(owner, if active { 0 } else { present }, changed, dt)
            .filter(|&to| sync.controllers.can_offer(to))
    });
    // The camp relay has its own timer. Keep time already spent
    // approaching the gate, but never give up a live 120/147 tick.
    if let Some(to) = relay
        && (action != INTRO || high_hold)
        && ctx.yield_to_hunter(to)
    {
        forge::log::prelude::info!("[em114-relay] from={owner:?} to={to} hp={hp}");
        return None;
    }
    let rage_change = !dead && reactions::rage(ctx, dt, previous_role);
    let damage = owner.is_some() && previous.is_some_and(|(before, _, _)| hp < before);
    let weapons = if owner.is_some() && live.count_ones() >= 3 {
        party.weapons(ctx)
    } else {
        (0, 0)
    };
    let (notify, melee) = state(ctx, |s| {
        let notices = &mut s.sync.notices;
        if damage {
            notices.damage_committed();
        }
        let notify = notices.advance(owner, changed || handoff || rage_change, dt);
        (notify, notices.melee_window(live, weapons, dt))
    });
    if notify {
        // No thinning on transfer, roster changes, rage, breaks, part resets,
        // gunner reports, or counters that do not fit native 12-bit fields.
        let melee_burst = damage
            && melee
            && !handoff
            && !rage_change
            && membership == Some(live)
            && previous.is_some_and(|(_, mask_before, parts)| {
                mask_before == mask
                    && parts
                        .into_iter()
                        .zip(record.parts)
                        .all(|(old, next)| old <= 4095 && next <= old)
            });
        let parts = state(ctx, |s| s.sync.notices.full_report(melee_burst));
        // Keep the native and custom sends even for a lone hunter. The HP
        // line already reports solo changes, so omit only redundant traces.
        if publish(ctx, record, owner, maximum, parts)
            && (live.count_ones() > 1 || handoff || rage_change)
        {
            forge::log::prelude::info!("[em114-status] hp={hp} mask={mask}");
        }
    }
    if changed {
        forge::log::prelude::info!(
            "[em114-hp] ctrl={:?} owned={} hp={hp} mask={mask} stagger={:?} parts={:?}",
            ctx.network_controller(),
            ctx.locally_owned(),
            record.stagger,
            record.parts
        );
    }

    Some(Tick {
        dead,
        owner: owner.is_some(),
    })
}
