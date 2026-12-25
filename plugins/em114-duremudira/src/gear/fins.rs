//! Dual blade ornaments. GU owns and retires each bound motion bank. There
//! are no cached actor pointers, part references, emitters or new hooks.
use super::{resource::Resource, word};
use core::ffi::CStr;
use mhgu_sdk::{
    equipment::effects::{native_state::DB_DEMON, part_fx},
    hunter::party::{PLAYER_COUNT, Roster},
    weapon::style::action::weapon_drawn,
};

// GU 313E64 drives layers 0..3. Use one spare layer only on our own model.
const BANK: u32 = 15;
const LAYER: u32 = 4;
const ICE: &CStr = cr"weapon\frontier\no55\t16711";
const STORM: &CStr = cr"weapon\frontier\no55\t16751";

unsafe fn matches(resource: u32, path: &CStr) -> bool {
    resource != 0 && unsafe { CStr::from_ptr((resource + 8) as *const _) == path }
}

unsafe fn drive(part: u32, path: &CStr, open: bool) {
    unsafe {
        let resource = word(part + 3844 + 4 * BANK);
        if resource == 0 {
            if !open || word(part + 1188) == 0 {
                return;
            }
            let Some(motion) = Resource::acquire(0x2125210, path) else {
                return;
            };
            // 957400 retains the resource. Drop our temporary reference as
            // soon as it is bound, including on partial allocation failure.
            if part_fx::bind_lmt_bank(part, motion.0, BANK, BANK).is_none() {
                return;
            }
            part_fx::ensure_motion_layers(part, LAYER + 1);
        } else if !matches(resource, path) {
            return;
        }
        if word(part + 1188) <= LAYER {
            return;
        }
        let layer = part + 320 * LAYER;
        let current = *((layer + 1204) as *const u16);
        let slot = u16::from(open);
        if current == ((BANK as u16) << 8) | slot {
            return;
        }
        // Never displace an externally bound track. Reverse a partial
        // opening at its current angle, including an interrupted sheathe.
        let frame = match current {
            0xffff => 0.,
            0x0f00 | 0x0f01 => {
                let sample = f32::from_bits(word(layer + 1280));
                if !sample.is_finite() {
                    return;
                }
                (11. - sample).clamp(0., 11.)
            }
            _ => return,
        };
        part_fx::play_motion_layer(part, LAYER, BANK, slot, 0., frame, false);
    }
}

pub(super) fn update() {
    let Some(roster) = (unsafe { Roster::current() }) else {
        return;
    };
    for i in 0..PLAYER_COUNT {
        let Some(member) = roster.get(i) else {
            continue;
        };
        unsafe {
            let Some(hunter) = member.hunter() else {
                continue;
            };
            if hunter.equipped_weapon() != Some(11) || !hunter.is_quest() {
                continue;
            }
            let actor = member.actor;
            let main = word(actor + 9120);
            if main == 0 || word(main + 48) != actor {
                continue;
            }
            let (off, path) = if hunter.uses_primary_model(ICE) {
                (
                    cr"weapon\frontier\no55\t16711_off",
                    cr"weapon\frontier\no55\t16711_fin",
                )
            } else if hunter.uses_primary_model(STORM) {
                (
                    cr"weapon\frontier\no55\t16751_off",
                    cr"weapon\frontier\no55\t16751_fin",
                )
            } else {
                continue;
            };
            let open = hunter.is_alive()
                && weapon_drawn(actor)
                && word(main + 5088) & (1 << DB_DEMON) != 0;
            drive(main, path, open);
            let second = word(actor + 9124);
            if second != 0 && word(second + 48) == actor && matches(word(second + 240), off) {
                drive(second, path, open);
            }
        }
    }
}
