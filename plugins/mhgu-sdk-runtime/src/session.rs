//! Fan out existing engine events. Registration happens on the startup thread.
//! Store only NRO-lifetime descriptors, and never hold a lock across a callback.
use core::{ptr, sync::atomic::{AtomicPtr, Ordering::{Acquire, Release}}};
use mhgu_sdk::session::{self, SessionApi, SessionCallbacks};

const CAPACITY: usize = 16;
static HANDLERS: [AtomicPtr<SessionCallbacks>; CAPACITY] =
    [const { AtomicPtr::new(ptr::null_mut()) }; CAPACITY];

unsafe extern "C" fn subscribe(entry: &'static SessionCallbacks) -> bool {
    if !mhgu_sdk::service::on_game_thread() {
        return false;
    }
    let ptr = ptr::from_ref(entry).cast_mut();
    for slot in &HANDLERS {
        let prior = slot.load(Acquire);
        if prior == ptr {
            return true;
        }
        if prior.is_null() {
            if entry.rates.is_some() {
                crate::monster::install_stat_refresh();
            }
            if entry.contact.is_some() {
                crate::monster::install_contact_events();
            }
            slot.store(ptr, Release);
            return true;
        }
    }
    false
}

pub(crate) fn install() {
    static API: SessionApi = SessionApi { subscribe };
    unsafe { session::publish(&API) };
}

#[inline]
pub(crate) fn observers() -> impl Iterator<Item = &'static SessionCallbacks> {
    HANDLERS.iter().map_while(|slot| unsafe { slot.load(Acquire).as_ref() })
}

pub(crate) unsafe fn save_pouch(owner: u32, save: impl FnOnce() -> u32) -> u32 {
    // A stack-local snapshot survives a nested save and is never shared between filters.
    let mut filters = observers().filter_map(|e| e.pouch).peekable();
    if owner == 0 || filters.peek().is_none() {
        return save();
    }
    let mut snapshots = alloc::vec::Vec::new();
    for filter in filters {
        let mut counts = [0; 50];
        unsafe { filter(owner, true, &mut counts) };
        snapshots.push((filter, counts));
    }
    let result = save();
    for (filter, mut counts) in snapshots.into_iter().rev() {
        unsafe { filter(owner, false, &mut counts) };
    }
    result
}
