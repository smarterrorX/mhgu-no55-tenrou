//! Hunter reactions to the two Zenith shells in the enhanced Tenrou hunt.
//! GU chooses 64:15/22 only after guard, evasion, death and skill handling.
//! Leave the native action IDs intact, including on non-owning players.
use mhgu_sdk::{
    hunter::Hunter,
    weapon::style::action::{self, MotionBanks},
};

static BANK: MotionBanks<1> = MotionBanks::new([crate::port::HUNTER_REACTION]);
const TREMOR: u8 = 0;
const ROAR: u8 = 2;

pub fn install() {
    let text = forge::mem::text_addr();
    forge::install_hook!(text, roar);
    forge::install_hook!(text, tremor);
}

pub fn preload() {
    unsafe { BANK.preload(0, 0) };
}

// Called by the final monster destructor, outside the actor registry lock.
pub(super) fn release() -> bool {
    unsafe { BANK.release_cached(0) }
}

fn play(actor: u32, slot: u8) -> bool {
    unsafe {
        let Some(clip) = BANK.encode(actor, 0, slot) else {
            return false;
        };
        // GU 27C6A0 encodes request = 1000 * bank + slot. The SDK chooses
        // a vacant bank and resolves the model variant on this peer.
        let request = u32::from(clip >> 8) * 1000 + u32::from(clip & 255);
        let started = action::play_motion(actor, request, 0., 2.) == Some(clip);
        if started {
            forge::log::prelude::info!("[em114-zenith] motion={slot} packed={clip}");
        }
        started
    }
}

// Keep the original setup, facing and movement state. At the end of recovery,
// return control to the original release branch on the very same update.
fn handle(actor: u32, first: u8, mut native: impl FnMut() -> u32) -> u32 {
    if !crate::settings::current() || !crate::encounter::fighting(actor) {
        return native();
    }
    let Some(hunter) = (unsafe { Hunter::from_raw(actor) }) else {
        return native();
    };
    let slot = if first == ROAR { 15 } else { 22 };
    if !hunter.is_quest()
        || !unsafe { hunter.is_alive() }
        || hunter.current_action() != (64, slot)
        || !matches!(hunter.equipped_weapon(), Some(0..=13))
    {
        return native();
    }
    // GU 2BC420 and 2BCBAC own this byte for their entire action.
    let phase = (actor + 5) as *mut u8;
    if unsafe { *phase } == 0 {
        let result = native();
        if unsafe { *phase } == 1 && hunter.current_action() == (64, slot) {
            play(actor, first);
        }
        return result;
    }
    let model = hunter.character();
    let clip = model.packed_motion();
    let id = clip as u8 & 127;
    if !matches!(id, n if n==first || n==first+1) || unsafe { BANK.group(actor, clip) }.is_none() {
        return native();
    }
    if !model.motion_ended() {
        return 0;
    }
    if id == first && play(actor, first + 1) {
        return 0;
    }
    unsafe {
        if first == ROAR {
            *phase = 2;
        } else {
            *((actor + 9512) as *mut f32) = 0.;
        }
    }
    native()
}

#[forge::hook(offset = 0x2bc420)]
unsafe fn roar(actor: u32, grade: u32) -> u32 {
    if grade != 4 {
        return original!(actor, grade);
    }
    handle(actor, ROAR, || original!(actor, grade))
}
#[forge::hook(offset = 0x2bcbac)]
unsafe fn tremor(actor: u32, grade: u32) -> u32 {
    if grade != 1 {
        return original!(actor, grade);
    }
    handle(actor, TREMOR, || original!(actor, grade))
}
