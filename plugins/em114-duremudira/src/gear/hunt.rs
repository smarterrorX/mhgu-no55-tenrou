//! The field GU reads in 9D6F8 belongs to the current status record.
//! Keep only the spawn identity and the last rate we published between frames.
use super::{PAIRS, erosion::Erosion, hands, starter_row, word};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use mhgu_sdk::{
    combat::{collision::scene_frames, melee::BLADE_CONTACT_OFFSETS},
    entity::MonsterSpawn,
    equipment::EquipmentManager,
    hunter::party::{self, Member, PLAYER_COUNT},
    monster::context::MonsterContext,
    scene::MONSTER_CAPACITY,
    sync::Shared,
    weapon::EquipmentId,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Owner {
    pub generation: u32,
    pub item: u16,
    pub rank: u16,
}

#[derive(Clone, Copy, Default)]
struct Target {
    spawn: MonsterSpawn,
    effect: Erosion,
    users: [Option<Owner>; PLAYER_COUNT],
}
static TRACKED: Shared<[Option<Target>; MONSTER_CAPACITY]> = Shared::new([None; MONSTER_CAPACITY]);
static ACTIVE: AtomicBool = AtomicBool::new(false);

// A named guest may have to keep GU's iron weapon row. The equipment
// manager then sees that row instead of the wide ID. Resolve it only
// against the live, validated profile already used to draw this actor.
fn weapon(member: Member) -> Option<Owner> {
    let load = member.loadout()?;
    if load.upgrade > 2 {
        return None;
    }
    let item = super::named::confirmed(member).unwrap_or(load.equipment);
    let kind = starter_row(item).map(|(k, _)| u16::from(k)).or_else(|| {
        PAIRS
            .iter()
            .find(|p| p.0 == item)
            .and_then(|&(_, trial)| match trial {
                4097 => Some(16),
                4353 => Some(17),
                4609 => Some(18),
                _ => None,
            })
    })?;
    if kind != load.weapon {
        return None;
    }
    let id = EquipmentId::new(item)?;
    let weapons = EquipmentManager::current()?.weapons();
    let path = weapons.model(id)?.model.to_bytes();
    let digits = path.strip_prefix(br"weapon\frontier\no55\t")?;
    if digits.len() != 5
        || core::str::from_utf8(digits).ok()?.parse::<u16>().ok()? != super::appearance(item)
    {
        return None;
    }
    Some(Owner {
        generation: member.generation,
        rank: load.upgrade,
        item,
    })
}

unsafe fn direct(hit: u32) -> Option<Member> {
    // GU 176AD0: +12 is a hunter for melee but a projectile for a shot.
    // Reject other owners before accessing any hunter fields. A cat, poison
    // tick or SDK-reported extra hit never constitutes a hunter contact.
    unsafe {
        if hit == 0 || *((hit + 109) as *const u8) != 1 {
            return None;
        }
        let owner = if *((hit + 16) as *const u8) == 0 {
            word(hit + 12)
        } else if *((hit + 110) as *const u8) == 0 {
            word(hit + 112)
        } else {
            return None;
        };
        let member = party::member(owner)?;
        // GU 27C6F8 selects the playable Palico resolver.
        if member.slot >= PLAYER_COUNT as u8
            || word(owner + 5068) & 4 != 0
            || *((owner + 4177) as *const u8) != member.slot
        {
            return None;
        }
        // 11BA074 marks the new serial on the two blade contacts with bit
        // 27. Do not block the primary hit or add a hook to the dual blades.
        if word(hit + 48) & 0x0800_0000 != 0
            && BLADE_CONTACT_OFFSETS.contains(&hit.wrapping_sub(owner))
        {
            return None;
        }
        Some(member)
    }
}

// Reacquire from GU's sparse roster on every access. No cached actor is
// dereferenced on the next frame or during a transition to a different hunt.
unsafe fn roster() -> u32 {
    unsafe { word(forge::mem::text_addr() + 0x1851fe0) }
}
unsafe fn at(table: u32, index: usize) -> u32 {
    if table == 0 {
        0
    } else {
        unsafe { word(table + 28 + index as u32 * 4) }
    }
}

struct Live {
    spawn: MonsterSpawn,
    rate: *mut f32,
    alive: bool,
}
impl Live {
    unsafe fn new(actor: u32) -> Option<Self> {
        unsafe {
            if actor == 0
                || *((actor + 46585) as *const u8) == 0
                || *((actor + 30290) as *const u8) != 1
            {
                return None;
            }
            let ctx = MonsterContext::from_raw(actor)?;
            let status = word(actor + 5160);
            Some(Self {
                spawn: ctx.spawn(),
                rate: (status + 904) as *mut f32,
                alive: *((status + 416) as *const u8) != 0 && ctx.health().0 > 0,
            })
        }
    }

    fn sync(&self, effect: &mut Erosion, fresh: bool) {
        unsafe {
            if let Some(value) = effect.rate(self.rate.read_unaligned(), fresh) {
                self.rate.write_unaligned(value);
            }
        }
    }
}

pub(super) unsafe fn living(index: usize, spawn: MonsterSpawn) -> Option<u32> {
    if index >= MONSTER_CAPACITY {
        return None;
    }
    let actor = unsafe { at(roster(), index) };
    let live = unsafe { Live::new(actor)? };
    (live.alive && live.spawn == spawn).then_some(actor)
}

unsafe fn locate(actor: u32) -> Option<(usize, Live)> {
    let table = unsafe { roster() };
    let index = (0..MONSTER_CAPACITY).find(|&i| unsafe { at(table, i) } == actor)?;
    Some((index, unsafe { Live::new(actor) }?))
}

pub(super) unsafe fn eligible(
    actor: u32,
    hit: u32,
) -> Option<(Owner, Member, usize, MonsterSpawn)> {
    let quest = unsafe { word(forge::mem::text_addr() + 0x188ad90) };
    if quest == 0 || unsafe { *((quest + 80) as *const u8) } != 2 {
        return None;
    }
    let member = unsafe { direct(hit) }?;
    let owner = weapon(member)?;
    let (index, live) = unsafe { locate(actor) }?;
    (live.alive && live.spawn.kind != crate::port::SPECIES.0)
        .then_some((owner, member, index, live.spawn))
}

// Called after the native queue accepted the hit. Its damage is final. Only
// the next calculation sees the new rate. Never queue a second damage event.
pub(super) unsafe extern "C" fn contact(actor: u32, hit: u32, slot: u8, local: bool) {
    let quest = unsafe { word(forge::mem::text_addr() + 0x188ad90) };
    if quest == 0 || unsafe { *((quest + 80) as *const u8) } != 2 {
        return;
    }
    let Some(member) = (unsafe { direct(hit) }) else {
        return;
    };
    if slot != member.slot || (member.role == party::Role::Player) != local {
        return;
    }
    let owner = weapon(member);
    if owner.is_none() && !ACTIVE.load(Relaxed) {
        return;
    }
    let Some((index, live)) = (unsafe { locate(actor) }) else {
        return;
    };
    if !live.alive {
        return;
    }
    let change = TRACKED.with(|targets| {
        let row = &mut targets[index];
        if !row.is_some_and(|r| r.spawn == live.spawn) {
            owner?;
            *row = Some(Target {
                spawn: live.spawn,
                ..Target::default()
            });
        }
        let entry = row.as_mut()?;
        let before = entry.effect.level;
        entry.effect.struck(owner.is_some());
        if owner.is_some() {
            entry.users[member.index()] = owner;
        }
        live.sync(&mut entry.effect, false);
        ACTIVE.store(true, Relaxed);
        (entry.effect.level != before).then_some(entry.effect.level)
    });
    if let Some(level) = change {
        forge::log::prelude::info!(
            "[em114-erosion] kind={} spawn={} hunter={slot} level={level} rate={:.3}",
            live.spawn.kind,
            live.spawn.set_id,
            unsafe { live.rate.read_unaligned() }
        );
    }
}

// GU rewrites the field on rage, phase and species rate changes.
pub(super) unsafe extern "C" fn rates(actor: u32) {
    if ACTIVE.load(Relaxed)
        && let Some((index, live)) = unsafe { locate(actor) }
    {
        TRACKED.with(|targets| {
            if let Some(t) = &mut targets[index]
                && t.spawn == live.spawn
                && live.alive
            {
                live.sync(&mut t.effect, true);
            }
        });
    }
}

pub(crate) fn reset() {
    if ACTIVE.swap(false, Relaxed) {
        TRACKED.with(|targets| targets.fill(None));
    }
    hands::clear();
}

pub(crate) fn update(playing: bool) {
    if playing {
        super::fins::update();
    }
    if !ACTIVE.load(Relaxed) {
        return;
    }
    let dt = scene_frames();
    let table = unsafe { roster() };
    let mut display = [None; PLAYER_COUNT];
    let mut active = false;
    TRACKED.with(|targets| {
        for (i, row) in targets.iter_mut().enumerate() {
            let Some(t) = row else { continue };
            let Some(live) = (unsafe { Live::new(at(table, i)) }).filter(|a| a.spawn == t.spawn)
            else {
                *row = None;
                continue;
            };
            if !playing || !live.alive {
                t.effect.level = 0;
            } else {
                t.effect.tick(dt);
            }
            live.sync(&mut t.effect, false);
            let level = t.effect.level;
            if level == 0 {
                *row = None;
                continue;
            }
            active = true;
            for (dest, who) in display.iter_mut().zip(t.users) {
                if let Some(owner) = who
                    && dest.is_none_or(|(_, prior)| level > prior)
                {
                    *dest = Some((owner, level));
                }
            }
        }
    });
    ACTIVE.store(active, Relaxed);
    hands::update(display, dt);
}
