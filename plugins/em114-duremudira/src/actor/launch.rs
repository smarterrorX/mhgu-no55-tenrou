//! MOT 138 only. The GU short launch normally lands before the second
//! shell. Keep GU's action, facing, guard, terrain and landing handling.
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use mhgu_sdk::{combat::collision::Contact, hunter::Hunter, monster::hit::HunterHit, sync::Shared};

#[derive(Default)]
struct Launch {
    enemy: u32,
    hunter: u32,
    airborne: bool,
}
static LAUNCH: Shared<Launch> = Shared::new(Launch {
    enemy: 0,
    hunter: 0,
    airborne: false,
});
// GU checks the attack/target pair immediately before asking this hunter
// whether to skip the contact. The exception is scoped to that one query.
static PAIR: AtomicU32 = AtomicU32::new(0);

pub fn install() {
    let base = forge::mem::text_addr();
    forge::install_hook!(base, launch);
    forge::install_hook!(base, pair);
    forge::install_hook!(base, protected);
}

pub fn reset(enemy: u32) {
    LAUNCH.with(|s| {
        if s.enemy == enemy {
            *s = Launch::default();
        }
    });
    crate::actor::guard::clear();
    PAIR.store(0, Relaxed);
}

pub fn contact(enemy: u32, hit: &HunterHit<'_>) {
    let hunter = hit.hunter().actor_address();
    if unsafe { mhgu_sdk::hunter::local() } != Some(hunter) {
        return;
    }
    // A guarded contact will never enter 64:6/7. A different hit cancels it.
    // Only SDT46 (MOT 138) uses this group and response.
    if (hit.shape_group(), hit.hit_reaction(), hit.hit_power()) == (21, 3, 90) {
        LAUNCH.with(|s| {
            *s = Launch {
                enemy,
                hunter,
                airborne: false,
            }
        });
    } else if hit.hit_power() > 10 {
        if hit.shape_group() == 43 && LAUNCH.with(|s| s.airborne && s.enemy == enemy) {
            forge::log::prelude::info!("[em114-launch] SDT48");
        }
        reset(enemy);
    }
}

// PC HD 10A1B760 / 11880DFC. Velocity is halved, acceleration quartered.
// GU 2BB164 starts from the joint height and integrates on the next frame.
#[forge::hook(offset = 0x2bb164)]
unsafe fn launch(actor: u32, kind: u32) -> u32 {
    let enter = kind < 2 && actor != 0 && unsafe { *((actor + 5) as *const u8) } == 0;
    let result = original!(actor, kind);
    if enter
        // 12822 is the reusable contact buffer. The reaction was already
        // checked on SDT46. Verify the action GU actually entered instead.
        && unsafe { Hunter::from_raw(actor) }
            .is_some_and(|h| matches!(h.current_action(), (64, 6 | 7)))
        && unsafe { *((actor + 5) as *const u8) } == 1
        && LAUNCH.with(|s| {
            if s.hunter != actor || s.airborne {
                return false;
            }
            s.airborne = true;
            true
        })
    {
        unsafe {
            let v = (actor + 4112) as *mut [f32; 3];
            let [x, _, z] = v.read();
            let g = -1. / 11.;
            v.write([x * (5. / 7.), 12. - g * 0.25, z * (5. / 7.)]);
            ((actor + 4132) as *mut f32).write(g);
        }
        forge::log::prelude::info!("[em114-launch] SDT46");
    }
    result
}

// GU 16B15C has already checked serial, area and target mask. Only the
// original SDT48 strike may pass the short launch's own airborne flag.
// GU 2A680C treats only positive timer values as active. Never accept NaN.
fn expired(timer: f32) -> bool {
    timer.is_finite() && timer <= 0.
}

#[forge::hook(offset = 0x169878)]
unsafe fn pair(attack: u32, actor: u32) -> u32 {
    let result = original!(attack, actor);
    crate::actor::guard::clear();
    PAIR.store(0, Relaxed);
    if result != 1 || actor == 0 || attack == 0 {
        return result;
    }
    unsafe { crate::actor::guard::pair(attack, actor) };
    if matches!(unsafe { *((attack + 136) as *const u32) }, 43 | 46)
        && let Some(owner) = unsafe { Contact::from_raw(attack) }.map(Contact::owner_address)
        && LAUNCH.with(|s| s.airborne && s.hunter == actor && owner == s.enemy)
    {
        let hit = unsafe { HunterHit::new(actor, attack) };
        if !matches!(hit.hunter_action(), (64, 6 | 7))
            || unsafe { *((actor + 5) as *const u8) } != 1
            || unsafe { *((actor + 9488) as *const u32) } & 0x40000000 != 0
        {
            return result;
        }
        // 16B15C skips every later shape as soon as +12768 has a hit.
        // The common roar can be visited first in a shared collision pass.
        // Reserve this launched hunter's slot for SDT48 only. Other targets
        // retain earplug checks, and no damage is injected on a spatial miss.
        if hit.shape_group() == 46 && hit.hit_reaction() == 46 && hit.hit_power() <= 10 {
            return 0;
        }
        if hit.shape_group() == 43
            && hit.hit_power() == 95
            && hit.hit_reaction() == 2
            && expired(hit.evade_invulnerability_remaining())
        {
            PAIR.store(actor, Relaxed);
        }
    }
    result
}

#[forge::hook(offset = 0x2a680c)]
unsafe fn protected(actor: u32) -> u32 {
    let matched = PAIR.swap(0, Relaxed) == actor && actor != 0;
    let result = original!(actor);
    if matched
        && result == 1
        && let Some(h) = unsafe { Hunter::from_raw(actor) }
        && expired(unsafe { h.evade_invulnerability_remaining() })
    {
        0
    } else {
        result
    }
}
