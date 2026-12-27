//! Never put a virtual level in a GU row, equipped instance or peer packet.
use core::sync::atomic::{AtomicBool, Ordering};
use mhfz_sdk::weapon::shelling;
use mhgu_sdk::hunter::party;

static ENABLED: AtomicBool = AtomicBool::new(false);

pub(super) fn install() {
    shelling::when_ready(register);
}

extern "C" fn register(bind: shelling::Register) {
    let enabled = bind(resolve);
    ENABLED.store(enabled, Ordering::Release);
    forge::log::prelude::info!("[em114-shelling] enabled={enabled}");
}

pub(super) fn level(item: u16, upgrade: u16) -> Option<u16> {
    (matches!(item, 16709 | 16749) && upgrade < 3 && ENABLED.load(Ordering::Acquire))
        .then(|| 7 + upgrade)
}

extern "C" fn resolve(actor: u32, family: u32, raw: u32) -> u32 {
    let Some(owner) = party::member(actor).and_then(super::hunt::weapon) else {
        return 0;
    };
    // Reject a legal but stale shell from a different weapon or tier. In
    // particular 16729 shares a model, not a level, with the thunder lance.
    if !matches!((owner.item, family), (16709, 0) | (16749, 2))
        || [1, 2, 4].get(usize::from(owner.rank)) != Some(&raw)
    {
        return 0;
    }
    u32::from(level(owner.item, owner.rank).unwrap_or(0))
}
