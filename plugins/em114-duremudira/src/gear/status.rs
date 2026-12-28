//! Let the installed status rules see a supplemental poison during stat
//! calculation. The inventory, action snapshot and network format stay native.
use super::{venom, weapon_kind, word};
use core::mem::transmute;
use mhgu_sdk::{
    equipment::{EquipmentManager, EquipmentView},
    service,
    sync::Shared,
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    hunter: u32,
    equipment: u32,
    id: u16,
    rank: u16,
    generation: Option<u32>,
}

#[derive(Clone, Copy)]
pub(super) struct Buildup {
    pub amount: u16,
    pub guaranteed: bool,
}

// Only one local actor. Never dereference saved pointers or project a
// local player's menu switches into a guest's hit.
static LAST: Shared<Option<(Key, Buildup)>> = Shared::new(None);

pub(super) fn reset() {
    LAST.with(|row| *row = None);
    profile::clear();
}

pub(super) fn current(hunter: u32, id: u16, rank: u16) -> Option<Buildup> {
    if hunter == 0 {
        return None;
    }
    let (owner, result) = LAST.with(|stored| *stored)?;
    if (owner.hunter, owner.id, owner.rank) != (hunter, id, rank) {
        return None;
    }
    let member = mhgu_sdk::hunter::party::member(hunter)?;
    if member.role != mhgu_sdk::hunter::party::Role::Player
        || owner
            .generation
            .is_some_and(|saved| saved != member.generation)
    {
        return None;
    }
    (owner.equipment == unsafe { word(member.actor + 5060) }).then_some(result)
}

unsafe fn identify(calc: u32, hunter: u32) -> Option<(Key, bool)> {
    if calc == 0 || hunter == 0 || !profile::available() {
        return None;
    }
    unsafe {
        let equipment = word(hunter + 5060);
        if equipment == 0 || *(hunter.wrapping_add(5068) as *const u8) & 13 != 1 {
            return None;
        }
        let live = equipment.checked_add(4) == Some(calc);
        if !live && word(calc + 1288) != hunter {
            return None;
        }
        let EquipmentView::Weapon {
            id, class, level, ..
        } = EquipmentManager::current()?.record(calc + 20)?
        else {
            return None;
        };
        if !(1..=3).contains(&level)
            || weapon_kind(id) != Some(class)
            || !matches!(id, 16700..=16718 | 16740..=16758)
            || matches!(class, 4 | 6)
        {
            return None;
        }
        Some((
            Key {
                hunter,
                equipment,
                id,
                rank: level - 1,
                generation: mhgu_sdk::hunter::party::member(hunter).map(|m| m.generation),
            },
            live,
        ))
    }
}

// E1FE4 invokes GU E2DB4, then the provider at E3FF8. E6890 copies
// action fields later. One original invocation, no second skill dispatch.
#[forge::hook(offset = 0xe1fe4)]
unsafe fn calculate(calc: u32, hunter: u32, a: u32, b: u32, style: u32) -> u32 {
    // Do this before the first possible early return. A changed table,
    // slot, ownership or service must never reuse the previous hit's dose.
    // Copy calculations for preview panels are deliberately excluded.
    LAST.with(|slot| {
        if slot.is_some_and(|(owner, _)| owner.equipment.checked_add(4) == Some(calc)) {
            *slot = None;
        }
    });
    let Some((key, live)) = (unsafe { identify(calc, hunter) }) else {
        return original!(calc, hunter, a, b, style);
    };
    let kind = key.id % 20;
    let base = venom::base(kind, key.rank);
    let short = |off: u32| (calc + off) as *mut u16;
    let flag = |off: u32| (calc + off) as *mut u32;
    let project = !matches!(kind, 11 | 16..=18);
    // A real secondary, a changed table or a phial/insect field always wins.
    if unsafe {
        *short(338) != (if key.id < 16720 { 5 } else { 3 })
            || (project && (*short(340) != 0 || *short(344) != 0))
            || (!project && (*short(340) != 6 || *short(344) != base))
    } {
        return original!(calc, hunter, a, b, style);
    }
    if project {
        unsafe {
            *short(340) = 6;
            *short(344) = base;
        }
    }
    let result = original!(calc, hunter, a, b, style);
    let (status, amount) = unsafe { (*short(832), *short(836)) };
    if project {
        unsafe {
            *short(340) = 0;
            *short(344) = 0;
            // E1FE4 clears these outputs on every recalculation. Restoring
            // the previous weapon's computed secondary would leak stale data.
            (*short(832), *short(836), *flag(956), *flag(964)) = (0, 0, 0, 0);
        }
    }
    // A pause screen can recalculate a temporary copy. Only the live
    // calculation can supply the dose for a later real contact.
    if live && unsafe { identify(calc, hunter) } == Some((key, true)) {
        let valid = status == 6 && (1..=400).contains(&amount);
        let guaranteed = if valid && amount < base {
            profile::kaiki(key, amount)
        } else {
            // A restored dose can follow an in-quest skill toggle.
            profile::clear();
            false
        };
        LAST.with(|stored| *stored = valid.then_some((key, Buildup { amount, guaranteed })));
    }
    result
}

pub(super) fn install() {
    forge::install_hook!(forge::mem::text_addr(), calculate);
}

// FSR1 is a registration marker, not the active skill set. Read the
// selected slot's own FSK1 choices only for a confirmed reduced dose.
// No filesystem operations on hits or display callbacks. No writes.
mod profile {
    use super::*;
    use alloc::{ffi::CString, format};
    use forge::fs::savedata;

    #[repr(C)]
    struct Adam {
        prefix: [u32; 4],
        slot: extern "C" fn() -> u32,
    }

    // A slot may keep the same hunter while Adam refreshes E522 in a quest.
    // Native Status Atk Down can also produce a smaller dose without E522.
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Sample {
        slot: u32,
        owner: Key,
        dose: u16,
    }

    static CHECKED: Shared<Option<(Sample, bool)>> = Shared::new(None);

    pub(super) fn clear() {
        CHECKED.with(|value| *value = None);
    }

    pub(super) fn available() -> bool {
        unsafe {
            service::find_on_game_thread::<u32>(
                c"adam::FrontierSkillsV1",
                u32::from_le_bytes(*b"FSR1"),
            ) == Some(&1)
                && service::find_on_game_thread::<u32>(
                    c"adam::CombatV1",
                    u32::from_le_bytes(*b"ACB1"),
                )
                .is_some()
        }
    }

    pub(super) fn kaiki(owner: Key, dose: u16) -> bool {
        let Some(api) = (unsafe {
            service::find_on_game_thread::<Adam>(c"adam::RuntimeV1", u32::from_le_bytes(*b"ADR1"))
        }) else {
            return false;
        };
        let slot = (api.slot)();
        if slot >= 3 {
            return false;
        }
        let sample = Sample { slot, owner, dose };
        if let Some((_, value)) = CHECKED.with(|v| v.filter(|x| x.0 == sample)) {
            return value;
        }
        if !savedata::mount() {
            return false;
        }
        let enabled = read_only(slot);
        savedata::unmount();
        if let Some(active) = enabled {
            CHECKED.with(|v| *v = Some((sample, active)));
        }
        enabled.unwrap_or(false)
    }

    fn read_only(slot: u32) -> Option<bool> {
        let Ok(path) = CString::new(format!(
            "{}:/05-forntier-skills-{slot}.bin",
            savedata::mount_point()
        )) else {
            return None;
        };
        let mut data = [0u32; 35];
        let (mut file, mut len, mut size) = (0u32, 0i64, 0usize);
        let origin = forge::mem::text_addr();
        unsafe {
            let open: extern "C" fn(&mut u32, *const core::ffi::c_char, i32) -> u32 =
                transmute(origin + 0x13f04b4);
            let length: extern "C" fn(&mut i64, u32) -> u32 = transmute(origin + 0x13f043c);
            let read: extern "C" fn(&mut usize, u32, i64, *mut u32, usize) -> u32 =
                transmute(origin + 0x13f0448);
            let close: extern "C" fn(u32) = transmute(origin + 0x13f046c);
            if open(&mut file, path.as_ptr(), 1) != 0 {
                return None;
            }
            let complete = length(&mut len, file) == 0
                && len == 140
                && read(&mut size, file, 0, data.as_mut_ptr(), 140) == 0
                && size == 140;
            close(file);
            if !complete {
                return None;
            }
        }
        let checksum = data[2..34]
            .iter()
            .fold(data[0] ^ slot, |s, word| s.rotate_left(5) ^ word);
        (data[0] == u32::from_le_bytes(*b"FSK1") && data[1] == slot && checksum == data[34])
            .then_some(data[2] & (1 << 7) != 0)
    }
}
