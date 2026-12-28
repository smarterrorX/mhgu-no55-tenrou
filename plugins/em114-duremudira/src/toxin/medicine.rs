//! HD 10A7A55A handles item 0x29B2. Availability belongs to the quest,
//! not the map. There is no implicit stock or permanent inventory grant.
pub const ID: u32 = 20000 + 0x29b2;

pub fn eligible(actor: u32) -> bool {
    super::gu::active(actor)
        && (crate::encounter::fighting(actor) || crate::encounter::district_fighting(actor))
}

unsafe fn stocked(actor: u32) -> bool {
    let count: extern "C" fn(u32, u32) -> i32 =
        unsafe { core::mem::transmute(forge::mem::text_addr() + 0x28813c) };
    count(actor, ID) > 0
}

type Resolve = unsafe extern "C" fn(u32, u32, u32, u32, u32, u32, u32, u32) -> u32;

// Mirror GU 2F8778's drink actions. The native item command has already
// selected a real stack. Never alias an antidote or rewrite a bag slot.
unsafe extern "C" fn resolve(
    actor: u32,
    group: u32,
    slot: u32,
    a: u32,
    b: u32,
    item: u32,
    c: u32,
    d: u32,
) -> u32 {
    let base = forge::mem::text_addr();
    unsafe {
        if item != ID {
            let gu: Resolve = core::mem::transmute(base + 0x2f80f8);
            return gu(actor, group, slot, a, b, item, c, d);
        }
        let usable: extern "C" fn(u32, u32, *mut u32) -> u32 =
            core::mem::transmute(base + 0x2f9238);
        *(group as *mut u16) = 255;
        *(slot as *mut u16) = 255;
        let mut out = 0;
        if !stocked(actor) || usable(actor, item, &mut out) == 0 {
            return 0;
        }
        *(group as *mut u16) = 1;
        *(slot as *mut u16) = if *((actor + 0x2510) as *const u32) & 0x4000 != 0 {
            109
        } else {
            85
        };
    }
    1
}

// 2FB094 consumes the actual item via vtable +864. The native Free Meal
// roll and interruption timing are unchanged. Only a completed drink cures.
#[forge::hook(offset = 0x2fafc4)]
unsafe fn consume(actor: u32) -> u32 {
    let cure = unsafe { *((actor + 0x2520) as *const u16) } == ID as u16
        && eligible(actor)
        && unsafe { stocked(actor) };
    let result = original!(actor);
    if cure {
        crate::toxin::update(unsafe { mhgu_sdk::hunter::Hunter::from_raw(actor) }, false);
    }
    result
}

pub fn install() {
    let base = forge::mem::text_addr();
    // GU 2EBA04 looks up slot 1464 on the active weapon, not a shared
    // hunter table. Leave the function entry to Battle Ball, and skip
    // slots already owned by another extension. Exclude title actors.
    let mut installed = false;
    for table in [
        0x1749a88, 0x174a354, 0x174ac20, 0x174b4f0, 0x174bdc4, 0x174c694, 0x174cf64, 0x174d838,
        0x174e110, 0x174e9e0, 0x174f2b4, 0x174fb80, 0x1750450, 0x1750d20,
    ] {
        let slot = (base + table + 1464) as *mut u32;
        unsafe {
            if slot.read() == base + 0x2f80f8 {
                slot.write(resolve as *const () as u32);
                installed = true;
            }
        }
    }
    if installed {
        forge::install_hook!(base, consume);
    }
}
