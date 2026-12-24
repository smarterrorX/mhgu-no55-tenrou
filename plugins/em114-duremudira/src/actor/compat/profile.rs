//! Only for the SDK without named WID1 transport. It owns the session,
//! signature, upgrade and jewel validation. Handle temporary labels only.
use crate::gear::labels::{self as named, Label, Labels};
use core::ptr::{read_unaligned, write_unaligned};
use core::sync::atomic::{AtomicBool, Ordering};
use mhgu_sdk::sync::Shared;

/// Never negotiate WID1 after our own runtime has produced WID2.
/// A remote peer cannot opt the local runtime in or out.
static LOCAL_V2: AtomicBool = AtomicBool::new(false);

pub(crate) fn local_v2() -> bool {
    LOCAL_V2.load(Ordering::Relaxed)
}

const STAGED: [u8; 4] = *b"DN55";
const EQ: u32 = 1300;
const NAME: u32 = 1404;

fn stage(names: Labels) -> Option<Label> {
    if !named::available(&names) {
        return None;
    }
    let n = names[0].iter().position(|v| *v == 0)?;
    let m = names[1].iter().position(|v| *v == 0)?;
    let mut slot = names[0];
    // The temporary owner often repeats the same human name. An omitted
    // second string in the local scratch record stands for that exact copy.
    if names[0] != names[1] {
        if n + m > 26 {
            return None;
        }
        slot[n + 1..n + 1 + m].copy_from_slice(&names[1][..m]);
    }
    slot[28..].copy_from_slice(&STAGED);
    Some(slot)
}
fn recover(source: Label) -> Option<Labels> {
    if source[28..] != STAGED {
        return None;
    }
    let n = source[..28].iter().position(|v| *v == 0)?;
    let m = source[n + 1..28].iter().position(|v| *v == 0)?;
    let mut names = [[0; 32]; 2];
    names[0][..n].copy_from_slice(&source[..n]);
    if m == 0 {
        names[1] = names[0];
    } else {
        names[1][..m].copy_from_slice(&source[n + 1..n + 1 + m]);
    }
    (stage(names) == Some(source)).then_some(names)
}

/// Keep both labels in a scratch record. GU constructs the transmit snapshot
/// by copying all 32 bytes of each label. Neither the inventory nor any live
/// cEquip is modified. Release the scratch via the matching GU destructor.
unsafe fn offer(eq: u32, send: impl FnOnce(u32) -> u32) -> u32 {
    let base = forge::mem::text_addr();
    let manager = unsafe { read_unaligned((base + 0x1885b58) as *const u32) };
    if local_v2()
        || eq == 0
        || manager == 0
        || eq != manager + 124
        || !mhgu_sdk::service::on_game_thread()
        || unsafe { *((manager + 40028) as *const u8) != 0 || *((eq + 1236) as *const u8) >= 15 }
    {
        return send(eq);
    }
    let Some(mark) = stage(unsafe { read_unaligned((eq + EQ) as *const Labels) }) else {
        return send(eq);
    };
    if let Some(w) = mhgu_sdk::equipment::EquipmentManager::current()
        .and_then(|m| m.weapons().equipped_instance())
        && crate::gear::starter_row(w.equipment.get()).is_none()
    {
        return send(eq);
    }
    unsafe {
        let init: unsafe extern "C" fn(u32) -> u32 = core::mem::transmute(base + 0x26e354);
        let copy: unsafe extern "C" fn(u32, u32) -> u32 = core::mem::transmute(base + 0x26e600);
        let drop: unsafe extern "C" fn(u32) -> u32 = core::mem::transmute(base + 0x26e50c);
        let mut tmp = [0u32; 344];
        let at = tmp.as_mut_ptr() as u32;
        init(at);
        copy(at, eq);
        write_unaligned((at + EQ) as *mut Labels, [mark, [0; 32]]);
        let value = send(at);
        drop(at);
        value
    }
}
#[forge::hook(offset = 0x202640)]
unsafe fn broadcast(proc: u32, eq: u32, flags: u32) -> u32 {
    unsafe { offer(eq, |p| original!(proc, p, flags)) }
}
// A guest can receive an equipment request before GU moves its local
// hunter out of slot zero. A directed WID2 reply here gets cleared by
// the peer's pending join (2776D4), retiring the *live* session. Let
// GU's normal post-bind broadcast be the first advertisement instead.
// Leave the receiver and its stale-session checks completely untouched.
unsafe fn before_guest_bind(eq: u32) -> bool {
    let base = forge::mem::text_addr();
    unsafe {
        let mgr = read_unaligned((base + 0x1885b58) as *const u32);
        let session = read_unaligned((base + 0x188ca48) as *const u32);
        if mgr == 0 || session == 0 || eq != mgr + 124 || *((eq + 1236) as *const u8) >= 15 {
            return false;
        }
        let scene = read_unaligned((session + 28) as *const u32);
        let local = read_unaligned((session + 48) as *const u32);
        scene == 2
            && (1..4).contains(&local)
            && matches!(
                read_unaligned((mgr + 28) as *const [u32; 4]),
                [actor, 0, 0, 0] if actor != 0
            )
            && mhgu_sdk::service::on_game_thread()
            && mhgu_sdk::equipment::EquipmentManager::current()
                .and_then(|m| m.weapons().equipped_instance())
                .is_some()
    }
}

#[forge::hook(offset = 0x202764)]
unsafe fn unicast(proc: u32, eq: u32, flags: u32, peer: u32) -> u32 {
    if flags == 0 && peer < 4 && unsafe { before_guest_bind(eq) } {
        forge::log::prelude::info!("[em114-gear] awaiting local slot before lobby reply");
        return 0;
    }
    unsafe { offer(eq, |p| original!(proc, p, flags, peer)) }
}

// Recover the labels before GU writes one byte of the message.
pub(crate) unsafe fn packet(p: u32) -> Option<[u32; 368]> {
    if p == 0
        || unsafe { read_unaligned(p as *const u32) } != forge::mem::text_addr() + 0x17425bc
        || unsafe { read_unaligned((p + 4) as *const u32) } != 0
    {
        return None;
    }
    if local_v2() {
        return None;
    }
    if unsafe { crate::gear::wid2(p) } {
        LOCAL_V2.store(true, Ordering::Relaxed);
    }
    let wire = unsafe { read_unaligned((p + NAME) as *const Labels) };
    if wire[1] != [0; 32] && wire[1][..8] != *b"\0\0\0\0WID1" {
        return None;
    }
    let names = recover(wire[0])?;
    let output = if unsafe { crate::gear::wid2(p) } {
        names
    } else {
        named::encode(names, wire[1]).unwrap_or(names)
    };
    let mut buffer = unsafe { read_unaligned(p as *const [u32; 368]) };
    unsafe { write_unaligned((buffer.as_mut_ptr() as u32 + NAME) as *mut Labels, output) };
    Some(buffer)
}

#[derive(Clone, Copy)]
struct Original {
    entity: u32,
    sender: u32,
    owner: Label,
}
static RESTORE: Shared<Option<Original>> = Shared::new(None);

pub(super) unsafe fn receive(p: u32, slot: u32, run: impl FnOnce(u32)) {
    if local_v2()
        || slot >= 4
        || p == 0
        || unsafe { read_unaligned(p as *const u32) } != forge::mem::text_addr() + 0x17425bc
        || unsafe { read_unaligned((p + 4) as *const u32) } != 0
    {
        return run(p);
    }
    if unsafe { crate::gear::wid2(p) } {
        return run(p);
    }
    let Some((labels, profile)) =
        named::decode(unsafe { read_unaligned((p + NAME) as *const Labels) })
    else {
        return run(p);
    };
    if unsafe {
        *((p + 1244) as *const u8) >= 15
            || read_unaligned((p + 1400) as *const u32) & 0xfe000000 == 0x98000000
    } || !crate::gear::supports_named(u16::from_le_bytes([profile[18], profile[19]]))
    {
        return run(p);
    }
    let mut buffer = unsafe { read_unaligned(p as *const [u32; 368]) };
    let addr = buffer.as_mut_ptr() as u32;
    unsafe { write_unaligned((addr + NAME) as *mut Labels, [labels[0], profile]) };
    let previous = RESTORE.with(|o| {
        o.replace(Original {
            entity: addr + 8,
            sender: slot,
            owner: labels[1],
        })
    });
    run(addr);
    RESTORE.with(|o| *o = previous);
}

#[forge::hook(offset = 0x274400)]
unsafe fn store(manager: u32, slot: u32, eq: u32) -> u32 {
    if let Some(s) = RESTORE.with(|o| *o)
        && slot == s.sender
        && eq == s.entity
    {
        unsafe { write_unaligned((eq + EQ + 32) as *mut Label, s.owner) };
    }
    original!(manager, slot, eq)
}
pub(super) fn install(base: u32) {
    forge::install_hook!(base, broadcast);
    forge::install_hook!(base, unicast);
    forge::install_hook!(base, store);
}
