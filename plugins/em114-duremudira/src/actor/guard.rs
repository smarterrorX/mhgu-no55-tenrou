//! Per-hunter guard policy for a single, accepted monster contact.
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use mhgu_sdk::combat::collision::Contact;
use mhgu_sdk::monster::{context::MonsterContext, hit::HunterHit};

pub(super) fn install() {
    forge::install_hook!(forge::mem::text_addr(), prowler);
}

// GU 16B15C calls 169878 for each pair. The Prowler's 16:38 shortcut
// (11E28B4) runs inside 178B00 *before* GU examines bit 5. Scope the
// exception by the accepted serial, never by the most recent monster.
// Zero means no candidate. No target, owner or contact pointer is retained.
static PREVIEW: AtomicU32 = AtomicU32::new(0);

pub(super) fn clear() {
    if PREVIEW.load(Relaxed) != 0 {
        PREVIEW.store(0, Relaxed);
    }
}

pub(super) unsafe fn pair(attack: u32, actor: u32) {
    unsafe {
        if !is_beam(
            *((attack + 56) as *const u16),
            *((attack + 136) as *const u32),
        ) || *((attack + 16) as *const u8) != 1
            || *((attack + 109) as *const u8) != 2
            || mhgu_sdk::hunter::local() != Some(actor)
            || *((actor + 5068) as *const u8) & 8 == 0
        {
            return;
        }
        if let Some(hit) = Contact::from_raw(attack)
            && let Some(owner) = MonsterContext::from_raw(hit.owner_address())
            && owner.kind() == crate::port::SPECIES
        {
            PREVIEW.store(1 + u32::from(hit.hit_serial()), Relaxed);
        }
    }
}

#[forge::hook(offset = 0x11e28b4)]
unsafe fn prowler(actor: u32) -> u32 {
    let accepted = original!(actor);
    let candidate = PREVIEW.load(Relaxed);
    if accepted == 1
        && candidate != 0
        && unsafe { mhgu_sdk::hunter::local() } == Some(actor)
        && unsafe { current(actor, (candidate - 1) as u16) }
        && !unsafe { support_guard_up(actor) }
    {
        // Fall through to GU's normal Guard Up test for this contact.
        return 0;
    }
    accepted
}

unsafe fn support_guard_up(actor: u32) -> bool {
    unsafe {
        let supports: unsafe extern "C" fn(u32, u32) -> u32 =
            core::mem::transmute(forge::mem::text_addr() + 0x2864e0);
        supports(actor, 18) != 0
    }
}

fn is_beam(power: u16, shape: u32) -> bool {
    power == 300 && matches!(shape, 37 | 38 | 40 | 48)
}

// GU 170758 appends hit +52 to this 20-entry ring. Only dereference a live
// hunter. A newer contact must never inherit a guard or ailment decision.
pub(crate) unsafe fn current(actor: u32, serial: u16) -> bool {
    unsafe {
        let cursor = *((actor + 12776) as *const u8);
        if cursor >= 20 {
            return false;
        }
        let slot = (u32::from(cursor) + 19) % 20;
        *((actor + 12778 + slot * 2) as *const u16) == serial
    }
}

// GU 2F2BA0 / SDK weapon::style::guard. Guard +1/+2 only changes recoil.
// Ask for the active skill rather than inspecting equipped armor or a UI bit.
fn guard_up(hit: &HunterHit<'_>) -> bool {
    let hunter = hit.hunter();
    let actor = hunter.actor_address();
    unsafe {
        if *((actor + 5068) as *const u8) & 8 != 0 {
            support_guard_up(actor)
        } else {
            hunter.has_skill(171) || hunter.has_skill(317)
        }
    }
}

pub(super) fn beam(hit: &HunterHit<'_>) {
    // SDT 34/35/41 and the swept substitute only. Neither the ground wave
    // nor other contacts in the same motion inherit a beam's exclusion.
    clear();
    if !is_beam(hit.hit_power(), hit.shape_group()) {
        return;
    }
    let actor = hit.hunter().actor_address();
    unsafe {
        if mhgu_sdk::hunter::local() != Some(actor)
            || !current(actor, hit.hit_serial())
            || guard_up(hit)
        {
            return;
        }
        // HDE +8 bit 5 already gates the initial probe. Require an absolute
        // rejection for GU's later guard/GP settlement on this hunter only.
        // 178B00 clears all 72 bytes before each accepted hit. Never mutate
        // the shared attack, style callbacks, stamina or invulnerability.
        *((actor + 12820) as *mut u16) |= 0x100;
    }
}
