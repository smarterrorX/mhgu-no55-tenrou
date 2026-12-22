//! Local status only. The monster's synchronized Brain selects the policy.
//! GU owns contact, thunder, HP, cart and replication of the hunter's health.
use super::{Clock, Plume, carries};
use mhgu_sdk::{hunter::Hunter, monster::hit::HunterHit, sync::Shared};

#[derive(Default)]
struct Toxin {
    hunter: u32,
    clock: Clock,
    plume: Plume,
    armor: u32,
    defense: i16,
}

// Addresses are identity tokens. Only dereference a live callback argument.
static ACTIVE: Shared<Option<Toxin>> = Shared::new(None);
static CONTACT: Shared<Option<Ticket>> = Shared::new(None);

#[derive(Clone, Copy)]
struct Ticket {
    actor: u32,
    serial: u16,
    shell: bool,
    immune: bool,
}

impl Ticket {
    fn current(self, actor: u32) -> bool {
        self.actor == actor
            && crate::encounter::fighting(actor)
            && unsafe { latest(actor) == Some(self.serial) && *field::<i16>(actor, 5078) > 0 }
    }
}

pub(super) fn active(actor: u32) -> bool {
    ACTIVE.with(|s| s.as_ref().is_some_and(|t| t.hunter == actor))
}

pub fn reset() {
    CONTACT.with(|p| *p = None);
    ACTIVE.with(|s| *s = None);
}

pub fn contact(hit: &HunterHit<'_>, enhanced: bool, immune: bool) {
    let actor = hit.hunter().actor_address();
    if unsafe { mhgu_sdk::hunter::local() } != Some(actor) {
        return;
    }
    let shell = matches!(
        (hit.shape_group(), hit.hit_reaction(), hit.hit_power()),
        (46, 46, 10) | (47, 19, 10)
    );
    // GU can still accept a charge blade GP with High Grade Earplugs
    // or Tremor Res. Keep the contact until the guard result is known.
    let armed =
        enhanced && (shell || carries(hit.shape_group())) && crate::encounter::fighting(actor);
    CONTACT.with(|p| {
        *p = armed.then(|| Ticket {
            actor,
            serial: hit.hit_serial(),
            shell,
            immune,
        })
    });
}

unsafe fn field<T>(actor: u32, offset: u32) -> *mut T {
    (actor + offset) as *mut T
}

// 170758 appends hit +52 to this 20-entry ring. A later contact, including
// one from a different monster, must not consume an old status request.
unsafe fn latest(actor: u32) -> Option<u16> {
    unsafe {
        let cursor = *field::<u8>(actor, 12776);
        if cursor >= 20 {
            return None;
        }
        let slot = (u32::from(cursor) + 19) % 20;
        Some(*field(actor, 12778 + slot * 2))
    }
}

impl Toxin {
    unsafe fn protect(&mut self, actor: u32) {
        unsafe {
            let armor = *field::<u32>(actor, 5060);
            if armor != 0 {
                let value = field::<i16>(armor, 842);
                if armor != self.armor || *value != 1 {
                    self.armor = armor;
                    self.defense = *value;
                    *value = 1;
                }
            }
            // HD 11224330 clears +1954 (defense) but leaves +1952 (attack).
            // GU 301EE8 writes Armorskin here; 2F4788 also clears it.
            let defense = field::<i8>(actor, 10241);
            if *defense > 0 {
                *defense = 0;
            }
            // HD also clears both timed lists (10A6CBF0, 10A6CC60).
            // Match GU expiry (29CEC4, 302000) for positive timed buffs.
            if *field::<i8>(actor, 10242) > 0 && *field::<f32>(actor, 10248) > 0. {
                *field::<i8>(actor, 10242) = 0;
                *field::<f32>(actor, 10248) = 0.;
            }
            if *field::<f32>(actor, 10244) > 0. && *field::<f32>(actor, 10252) > 0. {
                *field::<f32>(actor, 10244) = 0.;
                *field::<f32>(actor, 10252) = 0.;
                *field::<u32>(actor, 10096) &= !128;
            }
            // HD 10A86170 via 10A7D0B0 and GU E2F50/E5264 both read
            // melody 2 for defense. Clear its level, clock and cached bit.
            *field::<u8>(actor, 10716 + 2) = 0;
            *field::<f32>(actor, 10748 + 4 * 2) = 0.;
            *field::<u32>(actor, 10328) &= !4;
            // Borrow GU's severe-poison indicator. Hold both native counters
            // beyond this update, so 2A49C0 never adds a second poison tick.
            let flags = field::<u32>(actor, 0x2770);
            *flags = (*flags & !0x10000) | 0x10000000;
            *field::<i16>(actor, 10380) = 1;
            *field::<f32>(actor, 10384) = 120.;
            *field::<f32>(actor, 10388) = 120.;
        }
    }

    unsafe fn release(&self, actor: u32) {
        unsafe {
            let armor = *field::<u32>(actor, 5060);
            if armor != 0 && armor == self.armor && *field::<i16>(armor, 842) == 1 {
                *field::<i16>(armor, 842) = self.defense;
            }
            *field::<u32>(actor, 0x2770) &= !0x10010000;
            *field::<i16>(actor, 10380) = 0;
            *field::<f32>(actor, 10384) = 0.;
            *field::<f32>(actor, 10388) = 0.;
        }
    }
}

// GU 2EE508 calls this before the normal status branch. Keep the guard
// result (including style guards), chip, recoil and stamina under GU control.
#[forge::hook(offset = 0x2f0670)]
unsafe fn guard(actor: u32, kind: u32, damage: *mut i32, special: *mut u8) -> u32 {
    let result = original!(actor, kind, damage, special);
    if result == 1 {
        unsafe { settle(actor) };
    }
    result
}

// 11DDD34 is the charge blade's accepted guard reaction. Its bit 5
// distinguishes an actual GP from holding the shield. Only the two
// empowered shells use this adjustment. 2A609C spends stamina once,
// using the skill-adjusted guard power (40/15/0 thresholds).
#[forge::hook(offset = 0x11ddd34)]
unsafe fn point(actor: u32, recoil: u32, impact: u32, damage: *mut i32) -> u32 {
    let shell = actor != 0
        && impact == actor + 12820
        && unsafe { *field::<u8>(actor, 13120) & 0x20 != 0 }
        && CONTACT.with(|c| c.is_some_and(|t| t.shell && t.current(actor)));
    if !shell {
        return original!(actor, recoil, impact, damage);
    }
    unsafe {
        // Neutral shield at Guard 0/+1/+2 gives 40/30/14. Retain GU's
        // own charged-shield and Constitution modifiers.
        let strong = Hunter::from_raw(actor)
            .is_some_and(|h| [168, 279, 297].into_iter().any(|id| h.has_skill(id)));
        let power = field::<u8>(actor, 12823);
        let saved = power.replace(if strong { 34 } else { 40 });
        let result = original!(actor, recoil.min(1), impact, damage);
        power.write(saved);
        result
    }
}

// GU's native ailment handler is reached only for a surviving, unblocked hit.
#[forge::hook(offset = 0x2f38f8)]
unsafe fn apply(actor: u32) -> u32 {
    let result = original!(actor);
    unsafe { settle(actor) };
    result
}

unsafe fn settle(actor: u32) {
    if actor == 0 {
        return;
    }
    let start = CONTACT
        .with(|p| p.take_if(|t| t.actor == actor))
        .filter(|t| !t.immune && t.current(actor));
    ACTIVE.with(|state| {
        if let Some(ticket) = start
            && state.is_none()
        {
            *state = Some(Toxin {
                hunter: actor,
                plume: Plume {
                    seed: ticket.serial,
                    next: 0,
                },
                ..Default::default()
            });
        }
        // A later GU dose can arm the native timer. Keep the first HD clock.
        if let Some(t) = state.as_mut().filter(|t| t.hunter == actor) {
            unsafe { t.protect(actor) };
        }
    });
}

// GU 27BCA0 calls E1FE4 on equipment +4. Run *after* GU and any equipped
// traits, keeping their most recent defense for expiry. No save data edits.
#[forge::hook(offset = 0x27b9c8)]
unsafe fn refreshed(actor: u32) -> u32 {
    let result = original!(actor);
    ACTIVE.with(|state| {
        if let Some(t) = state.as_mut().filter(|t| t.hunter == actor) {
            unsafe { t.protect(actor) };
        }
    });
    result
}

pub fn update(hunter: Option<Hunter<'_>>, fighting: bool) -> u32 {
    let hunter = match hunter {
        Some(h) => h,
        None if ACTIVE.with(|s| s.is_none()) => return 0,
        None => {
            let local = unsafe { Hunter::local() };
            let Some(h) = local.filter(|h| active(h.actor_address()) && h.is_quest()) else {
                reset();
                return 0;
            };
            h
        }
    };
    let actor = hunter.actor_address();
    let (seconds, ticks, puff) = ACTIVE.with(|state| {
        let Some(t) = state else { return (0, 0, false) };
        if t.hunter != actor {
            *state = None;
            return (0, 0, false);
        }
        let (seconds, ticks) = if fighting && unsafe { hunter.is_alive() } {
            let ticks = t.clock.advance(hunter.character().scene_frames());
            (t.clock.seconds(), ticks)
        } else {
            (0, 0)
        };
        if seconds == 0 {
            unsafe { t.release(actor) };
            *state = None;
            return (0, ticks, false);
        }
        unsafe { t.protect(actor) };
        (seconds, ticks, t.plume.due(t.clock.0 as u16))
    });
    // Never call back into GU with the lock held. A tick may cause a cart.
    for _ in 0..ticks {
        unsafe { hunter.deal_environment_damage(1) };
        if !unsafe { hunter.is_alive() } {
            ACTIVE.with(|s| {
                if let Some(t) = s.take_if(|t| t.hunter == actor) {
                    unsafe { t.release(actor) };
                }
            });
            return 0;
        }
    }
    // 10848420 reads FSKL 20 (GU bone 4), 112247BE emits 1402:2 in world space.
    if puff
        && let Some(point) = hunter.character().direct_joint_position(4)
        && point.iter().all(|v| v.is_finite())
    {
        use crate::port::{EFFECTS, FX_1402_2, SOUND_HUNTER};
        static SOUND: mhgu_sdk::sound::Bank = mhgu_sdk::sound::Bank::new(SOUND_HUNTER);
        unsafe { EFFECTS.emit(FX_1402_2, mhgu_sdk::particle::Anchor::World(point, 0)) };
        SOUND.play_hunter_at(hunter, 35, point);
    }
    seconds
}

pub fn install() {
    let base = forge::mem::text_addr();
    forge::install_hook!(base, guard);
    forge::install_hook!(base, point);
    forge::install_hook!(base, apply);
    forge::install_hook!(base, refreshed);
    super::medicine::install();
}
