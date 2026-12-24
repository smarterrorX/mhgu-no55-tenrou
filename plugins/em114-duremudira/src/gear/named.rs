//! Appearance-only path for named human records, which cannot carry WID1.
//! Leave GU's active equipment, cosmetics, skill and damage lookups untouched.
//! Hold the two meshes only for the lifetime of the peer's current selection.
use super::{ATTR, LOOK, OWNER, TAG, VTABLE, named_tail, starter_row, word};
use alloc::ffi::CString;
use core::{ffi::CStr, mem::transmute};
use mhgu_sdk::{equipment::EquipmentManager, sync::Shared, weapon::EquipmentId};

const MANAGER: u32 = 0x1885b58;
static ROOM: Shared<[Option<Look>; 4]> = Shared::new([const { None }; 4]);

// GU resource loader and owned references, as in mhgu-sdk resource.rs.
// Do not call a filesystem loader in the model binding worker.
struct Resource(u32);
impl Resource {
    fn acquire(kind: u32, path: &CStr) -> Option<Self> {
        let base = forge::mem::text_addr();
        unsafe {
            let manager = word(base + 0x2126a64);
            if manager == 0 {
                return None;
            }
            let load: unsafe extern "C" fn(u32, u32, *const core::ffi::c_char, u32) -> u32 =
                transmute(word(word(manager) + 48));
            let p = load(manager, base + kind, path.as_ptr(), 1);
            if p == 0 {
                return None;
            }
            let owned = Self(p);
            (word(p + 80) & 0x51 == 1).then_some(owned)
        }
    }

    fn retain(&self) -> Self {
        unsafe {
            let retain: unsafe extern "C" fn(u32) = transmute(forge::mem::text_addr() + 0x887648);
            retain(self.0);
        }
        Self(self.0)
    }
}
impl Drop for Resource {
    fn drop(&mut self) {
        unsafe {
            let release: unsafe extern "C" fn(u32) = transmute(forge::mem::text_addr() + 0x887660);
            release(self.0);
        }
    }
}

struct Look {
    manager: u32,
    item: u16,
    parts: [Option<Resource>; 2],
    _archive: Resource,
}

impl Look {
    fn open(manager: u32, item: u16) -> Option<Self> {
        let (kind, _) = starter_row(item)?;
        let id = EquipmentId::new(item)?;
        let weapons = EquipmentManager::current()?.weapons();
        if weapons.definition(id)?.weapon.get() != u16::from(kind) {
            return None;
        }
        let model = weapons.model(id)?;
        // The packet can select only a stock-mapped No.55 entry. Reject a
        // conflicting third-party definition even if its numeric ID matches.
        let name = alloc::format!(r"weapon\frontier\no55\t{item}");
        if model.model.to_bytes() != name.as_bytes() {
            return None;
        }
        let arc = Resource::acquire(0x2124df0, model.archive)?;
        let primary = Resource::acquire(0x21251c8, model.model)?;
        let off = if matches!(kind, 1 | 3 | 7 | 9 | 10 | 11 | 14) {
            let path = CString::new(name + "_off").ok()?;
            Some(Resource::acquire(0x21251c8, &path)?)
        } else {
            None
        };
        Some(Self {
            manager,
            item,
            parts: [Some(primary), off],
            _archive: arc,
        })
    }
}

unsafe fn matches_row(eq: u32, id: u16, header: u32) -> bool {
    let Some((kind, row)) = starter_row(id) else {
        return false;
    };
    unsafe {
        *((eq + 1236) as *const u8) == kind
            && word(eq + 28) & !0x8000 == (u32::from(kind) + 7 | u32::from(row) << 16)
            && header == u32::from(row)
    }
}

fn swap(slot: usize, next: Option<Look>) {
    // Drop the previous references outside the lock.
    drop(ROOM.with(|room| core::mem::replace(&mut room[slot], next)));
}

// The SDK has its own room membership and WID1 checks. Only observe the
// extra visual marker after the NUL in an otherwise plain GU record.
#[forge::hook(offset = 0x202894)]
unsafe fn receive(process: u32, p: u32, sender: u32) {
    let base = forge::mem::text_addr();
    if sender < 4 && p != 0 && unsafe { word(p) == base + VTABLE && word(p + 4) == 0 } {
        let slot = sender as usize;
        let manager = unsafe { word(base + MANAGER) };
        let mut item = 0;
        if manager != 0
            && unsafe {
                word(p + ATTR) & 0xfe00_0000 != TAG && word(p + OWNER + 24) == LOOK && named_tail(p)
            }
        {
            let value = unsafe { word(p + OWNER + 28) };
            if unsafe { matches_row(p + 8, value as u16, value >> 16) } {
                item = value as u16;
                unsafe { ((p + OWNER + 24) as *mut [u32; 2]).write_unaligned([0, 0]) };
            }
        }
        let old = ROOM.with(|room| room[slot].as_ref().map(|look| (look.manager, look.item)));
        if old != Some((manager, item)) && (old.is_some() || item != 0) {
            swap(slot, Look::open(manager, item));
        }
    }
    original!(process, p, sender)
}

unsafe fn remote(part: u32, hand: usize) -> Option<(Resource, u8)> {
    unsafe {
        let manager = word(forge::mem::text_addr() + MANAGER);
        let actor = word(part + 48);
        if manager == 0 || actor == 0 || word(actor + 5068) & 8 != 0 {
            return None;
        }
        let start = match word(actor + 5064) {
            0 => 1500,
            1 => 7004,
            _ => return None,
        };
        let eq = word(actor + 5060);
        let slot = (0..4)
            .find(|&s| eq == manager + start + 1376 * s && word(manager + 28 + 4 * s) == actor)?;
        ROOM.with(|room| {
            let look = room[slot as usize].as_ref()?;
            let (kind, row) = starter_row(look.item)?;
            if look.manager != manager || !matches_row(eq, look.item, u32::from(row)) {
                return None;
            }
            Some((look.parts.get(hand)?.as_ref()?.retain(), kind))
        })
    }
}

// All fourteen starter rows already use the GU skeleton for their class.
// 307F18 retains its mesh via 939DA4. Only replace this temporary argument.
#[forge::hook(offset = 0x307f18)]
unsafe fn bind(part: u32, params: *const [u32; 10]) -> u32 {
    if part != 0
        && !params.is_null()
        && unsafe { (*params)[4] != 0 }
        && let Some((mesh, kind)) = unsafe { remote(part, (*params)[0] as usize) }
    {
        let mut args = unsafe { *params };
        (args[1], args[2]) = match kind {
            3 => (0, 3),
            8 => (20, 3),
            10 => (20, 0),
            _ => (0, 0),
        };
        args[3] = 0;
        args[4] = mesh.0;
        args[5..].fill(0);
        return original!(part, &args);
    }
    original!(part, params)
}

#[forge::hook(offset = 0x2776d4)]
unsafe fn leave(manager: u32, slot: u32) -> u32 {
    if slot < 4 {
        swap(slot as usize, None);
    }
    original!(manager, slot)
}

#[forge::hook(offset = 0x273be0)]
unsafe fn reset(manager: u32) -> u32 {
    for i in 0..4 {
        swap(i, None);
    }
    original!(manager)
}

pub(super) fn install(base: u32) {
    forge::install_hook!(base, receive);
    forge::install_hook!(base, bind);
    forge::install_hook!(base, leave);
    forge::install_hook!(base, reset);
}
