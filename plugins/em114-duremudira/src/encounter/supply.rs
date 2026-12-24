//! The blue box has one private stack per starting hunter. GU's ordinary
//! network receipt (3AFD54) marks a slot for everyone and cannot express
//! this quota. Keep the native cursor, capacity test and pouch transaction.
use super::{Hunt, read};
use crate::{settings, toxin::medicine::ID};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

const BOX: u32 = 6740;
const LIMIT: u32 = 6;
static LEFT: AtomicU32 = AtomicU32::new(0);

fn guard() {
    // Install once after SDK item registration. Forge chains the previous
    // handler, so the SDK sees only the remaining, permanent stacks.
    static GUARDED: AtomicBool = AtomicBool::new(false);
    if !GUARDED.swap(true, Relaxed) {
        forge::install_hook!(forge::mem::text_addr(), save);
    }
}

pub(super) fn reset(tenrou: bool) {
    if tenrou {
        guard();
    }
    expire();
    LEFT.store(LIMIT, Relaxed);
}

// GU 19C21C searches 50 pouch slots. 19C27C clears one slot in place.
// Never compact the pouch or walk save data, the equipment box or the chest.
const SLOTS: usize = 50;

fn strip(bag: u32) -> [u16; SLOTS] {
    let mut counts = [0; SLOTS];
    if bag == 0 {
        return counts;
    }
    unsafe {
        let clear: extern "C" fn(u32, u32) -> u32 =
            core::mem::transmute(forge::mem::text_addr() + 0x19c27c);
        for (index, count) in counts.iter_mut().enumerate() {
            let at = 26 + 4 * index as u32;
            if u32::from(read::<u16>(bag, at)) == ID {
                *count = read(bag, at + 2);
                clear(bag, index as u32);
            }
        }
    }
    counts
}

fn pouch() -> u32 {
    unsafe { read(forge::mem::text_addr(), 0x18584b8) }
}

pub(super) fn expire() {
    let removed: u32 = strip(pouch()).iter().map(|&n| u32::from(n)).sum();
    if removed > 0 {
        forge::log::prelude::info!("[em114-supply] expired={removed}");
    }
}

// GU calls 19E180 at 3E7620. Strip before the SDK snapshots custom_pouch,
// not after serialization. A transient snapshot *during* play must neither
// consume an unused dose nor reinsert one after the pouch owner has changed.
#[forge::hook(offset = 0x19e180)]
unsafe fn save(owner: u32, stream: u32) -> u32 {
    if owner == 0 || owner != pouch() {
        return original!(owner, stream);
    }
    let bag = owner;
    let before = strip(bag);
    let result = original!(owner, stream);
    if bag != 0 && bag == pouch() && before.iter().any(|&n| n != 0) {
        let quest = unsafe { read::<u32>(forge::mem::text_addr(), 0x188ad90) };
        if unsafe { crate::encounter::tenrou(quest).is_some() && read::<u8>(quest, 80) == 2 } {
            for (i, n) in before.into_iter().enumerate() {
                let at = bag + 26 + 4 * i as u32;
                if n > 0 && unsafe { read::<u32>(at, 0) == 0 } {
                    unsafe { (at as *mut u32).write_unaligned(ID | (u32::from(n) << 16)) };
                }
            }
        }
    }
    result
}

fn allowed(hunt: &Hunt) -> bool {
    let starters = unsafe { read::<u8>(hunt.quest, 5736) };
    hunt.area == 0
        && !hunt.clear
        && (1..=4).contains(&starters)
        && (starters == 1 || settings::confirmed())
        && settings::current()
}

// The shipped cSupplyList is empty. Leave other slots, delayed supplies
// and any third-party item in the first slot alone.
pub(super) fn prepare(hunt: &Hunt) {
    let left = LEFT.load(Relaxed);
    let chest = hunt.quest + BOX;
    unsafe {
        if !matches!(u32::from(read::<u16>(chest, 12)), 0 | ID) {
            return;
        }
        if left != 0 && allowed(hunt) {
            // A late join may observe the descriptor only after quest init.
            guard();
            if read::<u32>(chest, 12) != ID | (left << 16) {
                ((chest + 12) as *mut u32).write(ID | (left << 16));
                *((chest + 192) as *mut u32) |= 1;
                forge::log::prelude::info!(
                    "[em114-supply] starters={} personal={left}",
                    read::<u8>(hunt.quest, 5736)
                );
            }
        } else if u32::from(read::<u16>(chest, 12)) == ID {
            ((chest + 12) as *mut u32).write(0);
        }
    }
}

// 3AF5B4: only replace the confirm branch on this stack. B, animation
// cooldowns, scrolling, other quests and the empty box stay native.
#[forge::hook(offset = 0x3af5b4)]
unsafe fn input(chest: u32) -> u32 {
    let base = forge::mem::text_addr();
    unsafe {
        let pad = read::<u32>(base, 0x188c670);
        if chest == 0
            || pad == 0
            || read::<u32>(pad, 27644) & 0x6000 != 0x2000
            || read::<u8>(chest, 173) != 0
            || read::<u8>(chest, 174) != 0
            || u32::from(read::<u16>(chest, 12)) != ID
            || read::<f32>(chest, 176) > 0.
            || read::<f32>(chest, 180) > 0.
            || read::<i8>(chest, 234) >= 0
        {
            return original!(chest);
        }
        let Some(hunt) = Hunt::current().filter(|h| h.quest + BOX == chest) else {
            return original!(chest);
        };
        let bag = read::<u32>(base, 0x18584b8);
        let left = LEFT.load(Relaxed);
        if !allowed(&hunt)
            || left == 0
            || bag == 0
            || mhgu_sdk::hunter::local().is_none()
            || read::<u32>(chest, 184) & 1 != 0
            || read::<u32>(chest, 192) & 1 == 0
        {
            return 1;
        }

        let capacity: extern "C" fn(u32, u32) -> i32 = core::mem::transmute(base + 0x19cbb4);
        let count: extern "C" fn(u32, u32) -> i32 = core::mem::transmute(base + 0x19c21c);
        let add: extern "C" fn(u32, u32, i32, u32) -> u32 = core::mem::transmute(base + 0x19b7fc);
        let cue: extern "C" fn(u32, u32) = core::mem::transmute(base + 0x54f260);
        let before = count(bag, ID);
        if capacity(bag, ID) < left as i32 {
            cue(0, 3);
            return 1;
        }
        add(bag, ID, left as i32, 0);
        let received = (count(bag, ID) - before).clamp(0, left as i32) as u32;
        if received == 0 {
            cue(0, 3);
            return 1;
        }
        LEFT.store(left - received, Relaxed);
        // Native single-player pickup animation at 3AF5B4.
        ((chest + 234) as *mut u8).write(0);
        ((chest + 236) as *mut u32).write(ID | (received << 16));
        ((chest + 12) as *mut u32).write(0);
        cue(0, 9);
        forge::log::prelude::info!(
            "[em114-supply] received={received} left={}",
            left - received
        );
    }
    1
}

pub(super) fn install() {
    forge::install_hook!(forge::mem::text_addr(), input);
}
