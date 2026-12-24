//! GU 1.4 netPlData only. The SDK already negotiates the 14 wide native kinds.
//! For an independent kind a peer without this pack needs a *registered*
//! trial weapon. The game can supply a nonempty temporary owner for a human.
//! Preserve that string, unrelated tail data, and the full WID1 session.
mod named;
use core::ptr::{read_unaligned, write_unaligned};

const VTABLE: u32 = 0x17425bc;
const TAG: u32 = 0x9800_0000;
const OWNER: u32 = 1436;
const ATTR: u32 = 1400;
const STAMP: u32 = u32::from_le_bytes(*b"T55a");
const LOOK: u32 = u32::from_le_bytes(*b"T55b");
const TAIL: usize = (OWNER as usize + 24) / 4;
const WID1: u32 = u32::from_le_bytes(*b"WID1");

// Order is explicit. Never infer the weapon type from an equipment ID.
const PAIRS: [(u16, u16); 3] = [(16716, 4097), (16717, 4353), (16718, 4609)];

unsafe fn word(p: u32) -> u32 {
    unsafe { read_unaligned(p as *const u32) }
}

unsafe fn profile(p: u32) -> Option<u32> {
    unsafe {
        if p == 0
            || word(p) != forge::mem::text_addr() + VTABLE
            || word(p + 4) != 0
            || *((p + 1244) as *const u8) == 15
        {
            return None;
        }
        let flags = word(p + ATTR);
        (flags & 0xfe00_0000 == TAG && (flags >> 17) as u8 <= 2).then_some(flags)
    }
}

fn equip(flags: u32) -> u16 {
    (flags >> 1) as u16
}

// A named owner may use up to 23 bytes before the terminating NUL.
// Other data after the first NUL belongs to the game or another plugin.
unsafe fn named_tail(p: u32) -> bool {
    let prefix = unsafe { read_unaligned((p + OWNER) as *const [u8; 24]) };
    prefix[0] != 0
        && prefix
            .iter()
            .position(|v| *v == 0)
            .is_some_and(|i| prefix[i..].iter().all(|v| *v == 0))
}

unsafe fn empty_tail(p: u32) -> bool {
    if unsafe { named_tail(p) } {
        return true;
    }
    // Owner[0..4] must be empty. The SDK consumes [4..18] for the session
    // and [18..32] only for a negotiated, native weapon (never an extension).
    unsafe {
        let a = p + OWNER;
        let magic = word(a + 4);
        word(a) == 0
            && (magic == WID1
                || (magic == 0 && word(a + 8) == 0 && word(a + 12) == 0 && word(a + 16) == 0))
            && read_unaligned((a + 18) as *const [u8; 6]) == [0; 6]
    }
}

// The SDK keeps its stock class and sends the true ID only after peer
// negotiation. Substitute a known GU 1.4 starter row on the wire. On the
// receiving side restore the SDK's row 1 for the SDK's WID1 checks.
// Base indices come from weaponNNMsgData (six consecutive text records).
fn starter_row(item: u16) -> Option<(u8, u16)> {
    Some(match item {
        16700 | 16720 => (0, 11), // Iron Sword
        16701 => (1, 11),
        16702 => (2, 8),
        16703 => (3, 10),
        16704 | 16724 => (4, 15),
        16706 => (6, 15),
        16707 => (7, 9), // Iron Katana
        16708 | 16728 => (8, 11),
        16709 => (9, 13),
        16710 => (10, 13),
        16711 => (11, 9),
        16712 => (12, 9),
        16713 => (13, 10),
        16714 => (14, 8),
        _ => return None,
    })
}

unsafe fn native_carrier(p: u32, sending: bool) -> Option<(u16, u16)> {
    unsafe {
        if p == 0
            || word(p) != forge::mem::text_addr() + VTABLE
            || word(p + 4) != 0
            || word(p + ATTR) & 0xfe00_0000 == TAG
        {
            return None;
        }
        let named = *((p + OWNER) as *const u8) != 0;
        if named {
            // An actual human can have a named owner. WID1 is then disabled.
            // Only the local SDK's registered weapon can select a replacement.
            if !sending {
                return None;
            }
        } else if word(p + OWNER) != 0 || word(p + OWNER + 4) != WID1 || word(p + OWNER + 8) == 0 {
            return None;
        }
        let announced = if named {
            0
        } else {
            read_unaligned((p + OWNER + 18) as *const u16)
        };
        let id = if announced == 0 && sending {
            mhgu_sdk::equipment::EquipmentManager::current()?
                .weapons()
                .equipped_instance()?
                .equipment
                .get()
        } else {
            announced
        };
        let (kind, row) = starter_row(id)?;
        if *((p + 1244) as *const u8) != kind
            || (announced != 0
                && (*((p + OWNER + 21) as *const u8) != kind
                    || *((p + OWNER + 20) as *const u8) > 2
                    || word(p + OWNER + 12) == 0))
        {
            return None;
        }
        let expected = if sending { 1 } else { u32::from(row) };
        (word(p + 36) & !0x8000 == ((u32::from(kind) + 7) | (expected << 16)))
            .then_some((if sending { row } else { 1 }, id))
    }
}

#[forge::hook(offset = 0x1e4d14)]
unsafe fn write_profile(p: u32, stream: u32) -> u32 {
    if stream != 0
        && let Some(flags) = unsafe { profile(p) }
        && let Some(&(_, trial)) = PAIRS.iter().find(|pair| pair.0 == equip(flags))
    {
        let mut copy = unsafe { read_unaligned(p as *const [u32; 368]) };
        if unsafe { empty_tail(p) } && copy[TAIL..TAIL + 2] == [0, 0] {
            copy[TAIL] = STAMP;
            copy[TAIL + 1] = flags;
        }
        // Even with busy padding, fall back safely. No change to the sender,
        // the request/reply bit, the player's inventory, jewels or stat block.
        copy[ATTR as usize / 4] = TAG | u32::from(trial) << 1 | (flags & 1);
        return original!(copy.as_ptr() as u32, stream);
    }
    if stream != 0
        && let Some((row, id)) = unsafe { native_carrier(p, true) }
    {
        let mut copy = unsafe { read_unaligned(p as *const [u32; 368]) };
        copy[9] = (copy[9] & 0xffff) | (u32::from(row) << 16);
        if unsafe { named_tail(p) } && copy[TAIL..TAIL + 2] == [0, 0] {
            // Appearance only. No raw model pointers, player state or file
            // paths on the network. Match the class and starter on receipt.
            copy[TAIL] = LOOK;
            copy[TAIL + 1] = u32::from(id) | (u32::from(row) << 16);
        }
        return original!(copy.as_ptr() as u32, stream);
    }
    original!(p, stream)
}

#[forge::hook(offset = 0x1e4f84)]
unsafe fn read_profile(p: u32, stream: u32) -> u32 {
    let result = original!(p, stream);
    if stream != 0
        && let Some((row, _)) = unsafe { native_carrier(p, false) }
    {
        unsafe { write_unaligned((p + 38) as *mut u16, row) };
    }
    if stream != 0
        && let Some(flags) = unsafe { profile(p) }
        && (flags >> 17) as u8 == 0
        && PAIRS.iter().any(|pair| pair.1 == equip(flags))
        && unsafe { empty_tail(p) && word(p + OWNER + 24) == STAMP }
    {
        let real = unsafe { word(p + OWNER + 28) };
        if real & 0xfe00_0001 == TAG | (flags & 1)
            && (real >> 17) as u8 <= 2
            && PAIRS.contains(&(equip(real), equip(flags)))
        {
            unsafe {
                write_unaligned((p + ATTR) as *mut u32, real);
                write_unaligned((p + OWNER + 24) as *mut [u32; 2], [0; 2]);
            }
        }
    }
    result
}

pub fn install() {
    let base = forge::mem::text_addr();
    let vt = base + VTABLE;
    // The serializer is shared by different messages. Verify the owning
    // vtable before installation and dispatch unrelated records unchanged.
    if unsafe {
        word(vt + 16) == base + 0x201de8
            && word(vt + 24) == base + 0x1e4d14
            && word(vt + 28) == base + 0x1e4f84
    } {
        forge::install_hook!(base, write_profile);
        forge::install_hook!(base, read_profile);
        named::install(base);
        forge::log::prelude::info!("[em114-gear] trial profiles 4097/4353/4609");
    }
}
