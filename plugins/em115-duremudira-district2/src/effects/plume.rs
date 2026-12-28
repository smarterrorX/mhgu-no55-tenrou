//! 11224330 / 112246E7 select 1165:38 when em167 is absent. The final
//! cue is a hunter request (1122471A) on common01, not the monster program.
use super::units;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use mhgu_sdk::{hunter::Hunter, particle::Anchor, sound::Bank};

// A GU actor address is always nonzero. Reserve zero for the local status
// rather than using a disappearing character as a lifetime handle.
const STATUS: u32 = 0;
static OWNER: AtomicU32 = AtomicU32::new(0);
pub(super) static COMMON: Bank = Bank::new(crate::port::SOUND_HUNTER);

/// Triggered on the local status clock. An old address is only an identity;
/// GU must still return that same live quest hunter on this callback.
pub fn puff(hunter: u32) {
    let Some(h) = (unsafe { Hunter::local() }).filter(|h| {
        h.actor_address() == hunter && h.is_quest() && h.area() == 1 && unsafe { h.is_alive() }
    }) else {
        stop_puffs(hunter);
        return;
    };
    let body = h.character();
    // HD joint 20 is a hunter anchor. GU's torso joint is 4 (shared with
    // em114). A weapon swap can temporarily remove this joint.
    let p = body
        .direct_joint_position(4)
        .filter(|v| v.iter().all(|x| x.is_finite()))
        .unwrap_or_else(|| {
            let [x, y, z] = body.position();
            [x, y + 80., z]
        });
    if !p.iter().all(|v| v.is_finite()) {
        return;
    }
    let old = OWNER.swap(hunter, Relaxed);
    if old != 0 && old != hunter {
        units::clear(STATUS);
    }
    units::batch(|b| {
        units::emit(b, STATUS, crate::port::FX_1165_38, Anchor::World(p, 0));
    });
    let queued = COMMON.try_play_hunter_at(h, 35, p);
    forge::log::prelude::debug!("[em115-plume] route=1165/38 xyz={p:?} cue35={queued}");
}

/// The address may already have been retired, e.g. during a cart or warp.
pub fn stop_puffs(hunter: u32) {
    if hunter != 0 && OWNER.compare_exchange(hunter, 0, Relaxed, Relaxed).is_ok() {
        units::clear(STATUS);
    }
}

pub(super) fn finish() -> usize {
    OWNER.store(0, Relaxed);
    units::clear(STATUS)
}
