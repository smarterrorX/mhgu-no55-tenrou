//! Optional callbacks at existing GU dispatch boundaries. Register a static
//! descriptor from monster::when_ready. References expire before GU resumes.
use crate::service;

/// A single save can temporarily set aside any of the 50 pouch stack counts.
pub type PouchCounts = [u16; 50];
pub type PouchFilter = unsafe extern "C" fn(owner: u32, during_save: bool, counts: &mut PouchCounts);

/// Called on the binding thread. On success, transfer one retained model
/// reference in words[4]. The provider drops it after native binding returns.
/// Reject unrelated actors, never block on loading, and do not retain words.
pub type SelectModel = unsafe extern "C" fn(part: u32, words: &mut [u32; 10]) -> bool;

#[derive(Default)]
#[repr(C)]
pub struct SessionCallbacks {
    /// GU cleared queued monster damage. The second argument is GU's result.
    pub damage_reset: Option<unsafe extern "C" fn(actor: u32, status: u32)>,
    /// Positive settlement, including an in-place guard.
    pub guarded: Option<unsafe extern "C" fn(actor: u32)>,
    /// Successful incoming unique data. The packet belongs to GU.
    pub received: Option<unsafe extern "C" fn(packet: u32, sender: u32)>,
    /// Inspect accepted profiles after the SDK has consumed its transport data.
    pub profile: Option<unsafe extern "C" fn(packet: u32, sender: u32)>,
    pub leave: Option<extern "C" fn(slot: u32)>,
    pub reset: Option<extern "C" fn()>,
    pub model: Option<SelectModel>,
    /// Paired before/after callbacks. Only edit owned stacks in the live pouch.
    pub pouch: Option<PouchFilter>,
    /// Runs after GU and species-specific stat modifiers. Never cache actor
    /// pointers outside the current frame.
    pub rates: Option<unsafe extern "C" fn(actor: u32)>,
    /// A resolved hunter contact which queued damage, independent of ownership.
    /// Reports no synthetic or periodic damage events.
    pub contact: Option<unsafe extern "C" fn(actor: u32, hit: u32, slot: u8, local: bool)>,
    /// Reserved for binary compatibility with early test descriptors.
    /// Send None. The runtime owns native equipment synchronization.
    #[doc(hidden)]
    pub reserved: Option<extern "C" fn(u16) -> bool>,
}

const SERVICE: service::Endpoint<SessionApi> =
    service::Endpoint::new(c"mhgu::SessionEventsV1", *b"SEV1");

#[repr(C)]
#[doc(hidden)]
pub struct SessionApi {
    pub subscribe: unsafe extern "C" fn(&'static SessionCallbacks) -> bool,
}

/// Returns None for a runtime without this service, Some(false) for a rejected
/// registration. Repeated registration of the same descriptor is idempotent.
///
/// # Safety
/// Use only on the game thread after runtime startup. Callbacks must respect
/// GU object lifetimes and the binding thread and reference rules above.
pub unsafe fn subscribe(callbacks: &'static SessionCallbacks) -> Option<bool> {
    unsafe { SERVICE.find_on_game_thread().map(|api| (api.subscribe)(callbacks)) }
}

/// # Safety
/// Only the runtime may publish a process-lifetime service during startup.
#[doc(hidden)]
pub unsafe fn publish(api: &'static SessionApi) -> bool {
    unsafe { SERVICE.publish(api) }
}

/// A direct contact whose positive HP delta has just entered GU's queue.
/// Runs before the engine takes its multiplayer snapshot. Do not retain the
/// pointers, launch another hit or run scene transitions in this callback.
/// The existing post-dispatch observer remains suitable for HUDs and audio.
pub type QueuedContact = unsafe extern "C" fn(actor: u32, hit: u32, part: u8, mode: i32, affinity: f32);

#[doc(hidden)]
#[repr(C)]
pub struct QueueApi {
    pub subscribe: extern "C" fn(QueuedContact) -> bool,
}

// Keep the SEV1 descriptor size and ABI unchanged for existing clients.
const QUEUE: service::Endpoint<QueueApi> =
    service::Endpoint::new(c"mhgu::QueuedContactV1", *b"QUE1");

pub fn observe_queued_contact(callback: QueuedContact) -> Option<bool> {
    unsafe { QUEUE.find_on_game_thread().map(|api| (api.subscribe)(callback)) }
}

/// # Safety
/// Only the runtime may publish this process-lifetime service during startup.
#[doc(hidden)]
pub unsafe fn publish_queue(api: &'static QueueApi) -> bool {
    unsafe { QUEUE.publish(api) }
}
