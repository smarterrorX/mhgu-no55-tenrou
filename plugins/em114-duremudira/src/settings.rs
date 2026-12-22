//! The menu writes only the next departure. A replica adopts the owner’s
//! policy with the rest of the AI state, even after an ownership change.
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

static CONFIRMED: AtomicBool = AtomicBool::new(false);
const SCRIPT: u8 = 0;
const ENHANCED: u8 = 1;
const CLASSIC: u8 = 2;
static NEXT: AtomicU8 = AtomicU8::new(CLASSIC);
static CURRENT: AtomicU8 = AtomicU8::new(CLASSIC);

pub fn begin_quest() {
    CONFIRMED.store(false, Relaxed);
    CURRENT.store(NEXT.load(Relaxed), Relaxed);
}

// The active owner can change. Do not overwrite the next departure.
pub fn accept_owner(enhanced: bool, classic: bool) {
    let mode = if enhanced {
        ENHANCED
    } else if classic {
        CLASSIC
    } else {
        SCRIPT
    };
    CURRENT.store(mode, Relaxed);
    if !CONFIRMED.swap(true, Relaxed) {
        #[cfg(not(test))]
        forge::log::prelude::info!("[em114-policy] enhanced={enhanced} classic={classic}");
    }
}

pub fn confirmed() -> bool {
    CONFIRMED.load(Relaxed)
}

pub fn current() -> bool {
    CURRENT.load(Relaxed) == ENHANCED
}

pub fn classic() -> bool {
    CURRENT.load(Relaxed) == CLASSIC
}

#[cfg(not(test))]
mod options;
#[cfg(not(test))]
pub use options::install;

#[cfg(test)]
#[test]
fn toggling_in_either_direction_only_changes_the_next_quest() {
    assert!(!current() && classic());
    begin_quest();
    assert!(classic() && !confirmed());
    NEXT.store(ENHANCED, Relaxed);
    assert!(!current());
    begin_quest();
    assert!(current());
    NEXT.store(CLASSIC, Relaxed);
    assert!(current());
    begin_quest();
    assert!(!current() && classic());
    accept_owner(true, false);
    assert!(current() && !classic() && confirmed());
    begin_quest();
    assert!(classic() && !confirmed());
    NEXT.store(SCRIPT, Relaxed);
    accept_owner(false, true);
    assert!(classic() && !current());
    begin_quest();
    assert!(!classic() && !current());
}
