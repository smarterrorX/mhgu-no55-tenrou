//! Install only adapters for optional services absent from the live SDK.
//! Forge chains original! to the previous detour.
//! Never replace a service registration that actively rejected this client.
use super::EVENTS;
#[cfg(tenrou_gear)]
pub(crate) mod profile;
use mhgu_sdk::{service::on_game_thread, sync::Shared};

// Bind after the SDK damage observer. An event can occur inside a nested
// GU dispatch. Save the outer frame on the stack and consume each match once.
struct Frame {
    target: u32,
    attack: u32,
    part: u32,
    queued: u32,
    ambiguous: bool,
}
static CURRENT: Shared<Option<Frame>> = Shared::new(None);
static HAS_SESSION: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[forge::hook(offset = 0x170968)]
unsafe fn dispatch(
    manager: u32,
    hit: u32,
    target: u32,
    point: u32,
    from: u32,
    to: u32,
    part: u32,
    flags: u32,
) -> u32 {
    if !on_game_thread() {
        return original!(manager, hit, target, point, from, to, part, flags);
    }
    let frame =
        (hit != 0 && target != 0 && part != 0 && unsafe { *((hit + 109) as *const u8) } == 1)
            .then_some(Frame {
                target,
                attack: hit,
                part,
                queued: 0,
                ambiguous: false,
            });
    let outer = CURRENT.with(|slot| core::mem::replace(slot, frame));
    let value = original!(manager, hit, target, point, from, to, part, flags);
    CURRENT.with(|slot| *slot = outer);
    value
}

// Only called for the active GU 170968 frame after an accepted 9D6F8
// entry. Derive the containing object from that live inline contact;
// never follow the attack's unverified owner or vtable as a pointer.
unsafe fn native_projectile(attack: u32) -> bool {
    let Some(shell) = attack.checked_sub(5032) else {
        return false;
    };
    if shell & 3 != 0 || shell < 0x0800_0000 || attack > 0xefff_ff8c {
        return false;
    }
    unsafe {
        if *((attack + 16) as *const u8) == 0
            || *((attack + 110) as *const u8) != 0
            || ((attack + 12) as *const u32).read() != shell
        {
            return false;
        }
        let Some(local) = mhgu_sdk::hunter::local() else {
            return false;
        };
        if ((attack + 112) as *const u32).read() != local {
            return false;
        }
        // GU 1.4 uShellPlw10 (bow) and uShellPlw04 (both bowguns).
        // Check relocated module offsets, not fixed guest addresses.
        let vt = (shell as *const u32)
            .read()
            .checked_sub(forge::mem::text_addr());
        matches!(
            (mhgu_sdk::hunter::equipped_weapon(local), vt),
            (Some(10), Some(0x1761870 | 0x1761a08))
                | (Some(4 | 6), Some(0x1760820 | 0x17609b8 | 0x1760b50))
        )
    }
}

pub(super) fn observed(hit: &mhgu_sdk::combat::damage::HunterDamage) -> Option<(u32, u32, bool)> {
    if !HAS_SESSION.load(core::sync::atomic::Ordering::Relaxed)
        && hit.source.is_none()
        && hit.amount != 0
        && let Some(notify) = EVENTS.contact
        && let Some(Frame {
            target,
            attack,
            part,
            queued,
            ambiguous,
        }) = CURRENT.with(Option::take)
    {
        // A damage observer alone does not identify an actual arrow.
        // Require one matching native queue result and its live shooter.
        // If this adapter is not installed, the optional proof stays off.
        let queued = if ambiguous { u32::MAX } else { queued };
        let direct = hit.local
            && hit.kind == crate::port::SPECIES
            && queued == hit.amount
            && queued != u32::MAX
            && unsafe { *((part + 8) as *const u8) == hit.part && native_projectile(attack) };
        unsafe { notify(target, attack, hit.hunter_slot, hit.local) };
        return Some((target, queued, direct));
    }
    None
}

// Chain the SDK's already occupied queue address, inside Recomp's HitSync
// snapshot. An outer post-damage observer runs too late for a guest's report.
#[cfg(tenrou_gear)]
#[forge::hook(offset = 0x9d6f8)]
unsafe fn queue(actor: u32, part: u32, amount: i32, mode: i32) -> i32 {
    let accepted = original!(actor, part, amount, mode);
    if accepted > 0 && part < 8 && on_game_thread() {
        let hit = CURRENT.with(|frame| {
            let f = frame.as_mut()?;
            if f.target != actor {
                return None;
            }
            if f.queued != 0 || u32::from(unsafe { *((f.part + 8) as *const u8) }) != part {
                // Decline the isolated proof even if two accepted hits
                // target different parts. Keep the first matching venom
                // callback independent of this stricter qualification.
                f.ambiguous = true;
                return None;
            }
            f.queued = accepted as u32;
            Some(f.attack)
        });
        if let Some(hit) = hit {
            unsafe { crate::gear::venom::queued(actor, hit, part as u8, mode, 0.) }
        }
    }
    accepted
}

#[cfg(tenrou_gear)]
pub(super) fn install_queue(has_session: bool) {
    let base = forge::mem::text_addr();
    if has_session {
        // SEV1 without QUE1 still delivers the post-contact callback.
        HAS_SESSION.store(true, core::sync::atomic::Ordering::Relaxed);
        forge::install_hook!(base, dispatch);
    }
    forge::install_hook!(base, queue);
}

#[forge::hook(offset = 0xc0528)]
unsafe fn refresh(actor: u32) -> u32 {
    let result = original!(actor);
    if on_game_thread()
        && let Some(after) = EVENTS.rates
    {
        unsafe { after(actor) };
    }
    result
}

#[forge::hook(offset = 0x9d67c)]
unsafe fn damage_reset(actor: u32) -> u32 {
    let status = original!(actor);
    if on_game_thread()
        && let Some(f) = EVENTS.damage_reset
    {
        unsafe { f(actor, status) };
    }
    status
}

#[forge::hook(offset = 0x2f0670)]
unsafe fn guard(actor: u32, kind: u32, damage: *mut i32, special: *mut u8) -> u32 {
    let result = original!(actor, kind, damage, special);
    if result == 1
        && on_game_thread()
        && let Some(f) = EVENTS.guarded
    {
        unsafe { f(actor) };
    }
    result
}

#[forge::hook(offset = 0x1f51f4)]
unsafe fn receive(process: u32, packet: u32, incoming: u32, source: u32) -> u32 {
    let result = original!(process, packet, incoming, source);
    if incoming == 1
        && result == 1
        && source < 4
        && on_game_thread()
        && let Some(f) = EVENTS.received
    {
        unsafe { f(packet, source) };
    }
    result
}

#[forge::hook(offset = 0x19e180)]
unsafe fn save(owner: u32, stream: u32) -> u32 {
    let Some(filter) = EVENTS.pouch else {
        return original!(owner, stream);
    };
    let mut counts = [0; 50];
    unsafe { filter(owner, true, &mut counts) };
    let result = original!(owner, stream);
    unsafe { filter(owner, false, &mut counts) };
    result
}

#[forge::hook(offset = 0x202894)]
unsafe fn observe_profile(process: u32, packet: u32, sender: u32) {
    if let Some(f) = EVENTS.profile {
        unsafe { f(packet, sender) };
    }
    #[cfg(tenrou_gear)]
    unsafe {
        profile::receive(packet, sender, |msg| original!(process, msg, sender))
    };
    #[cfg(not(tenrou_gear))]
    {
        original!(process, packet, sender)
    }
}
#[forge::hook(offset = 0x2776d4)]
unsafe fn leave(manager: u32, slot: u32) -> u32 {
    if let Some(f) = EVENTS.leave {
        f(slot)
    }
    original!(manager, slot)
}
#[forge::hook(offset = 0x273be0)]
unsafe fn reset(manager: u32) -> u32 {
    if let Some(f) = EVENTS.reset {
        f()
    }
    original!(manager)
}
#[forge::hook(offset = 0x307f18)]
unsafe fn model(part: u32, params: *const [u32; 10]) -> u32 {
    if !params.is_null()
        && let Some(select) = EVENTS.model
    {
        let mut args = unsafe { *params };
        if unsafe { select(part, &mut args) } && args[4] != 0 {
            let result = original!(part, &args);
            let release: unsafe extern "C" fn(u32) =
                unsafe { core::mem::transmute(forge::mem::text_addr() + 0x887660) };
            unsafe { release(args[4]) };
            return result;
        }
    }
    original!(part, params)
}

pub(super) fn install() {
    let base = forge::mem::text_addr();
    forge::install_hook!(base, damage_reset);
    forge::install_hook!(base, guard);
    forge::install_hook!(base, receive);
    forge::install_hook!(base, save);
    if EVENTS.profile.is_some() {
        #[cfg(tenrou_gear)]
        profile::install(base);
        forge::install_hook!(base, observe_profile);
        forge::install_hook!(base, leave);
        forge::install_hook!(base, reset);
        forge::install_hook!(base, model);
    }
    if EVENTS.contact.is_some() {
        forge::install_hook!(base, dispatch);
        forge::install_hook!(base, refresh);
    }
    forge::log::prelude::info!("[em114] stock SDK adapter, no SEV1");
}
