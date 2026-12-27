//! Optional handshake between equipment providers and the Frontier gunlance.
//! Either NRO may initialize first. The first publishes the local startup
//! queue, so an older GU runtime needs no new service or descriptor layout.
use alloc::vec::Vec;
use mhgu_sdk::{service, sync::Shared};

/// Live quest actor, family and GU's raw 0..=4 level. Return the actual
/// Frontier level (1..=9), or zero for an unrecognized or stale loadout.
pub type Level = extern "C" fn(u32, u32, u32) -> u32;
/// True only when both native and Frontier shelling are available.
pub type Register = extern "C" fn(Level) -> bool;
type Init = extern "C" fn(Register);

const NAME: &core::ffi::CStr = c"mhfz::GunlanceLevelsV1";
const MAGIC: u32 = u32::from_le_bytes(*b"FGL1");

#[repr(C)]
struct Service {
    wait: extern "C" fn(Init),
    offer: extern "C" fn(Register) -> bool,
}

static PROVIDER: Shared<Option<Register>> = Shared::new(None);
static WAITING: Shared<Vec<Init>> = Shared::new(Vec::new());

extern "C" fn wait(init: Init) {
    if let Some(register) = PROVIDER.with(|p| *p) {
        init(register);
    } else {
        WAITING.with(|v| v.push(init));
    }
}

extern "C" fn offer(register: Register) -> bool {
    if PROVIDER.with(|p| p.is_some()) {
        return false;
    }
    PROVIDER.with(|p| *p = Some(register));
    for init in WAITING.with(core::mem::take) {
        init(register);
    }
    true
}

fn api() -> Option<&'static Service> {
    static LOCAL: Service = Service { wait, offer };
    if !service::on_game_thread() {
        return None;
    }
    // Forge serializes initialization. Only functions cross the NRO boundary.
    unsafe {
        service::find::<Service>(NAME, MAGIC)
            .or_else(|| service::publish(NAME, MAGIC, &LOCAL).then_some(&LOCAL))
    }
}

/// Call once at Forge startup. Do not change the displayed level until
/// the callback receives a successful registration from the controller.
pub fn when_ready(init: Init) {
    if let Some(api) = api() {
        (api.wait)(init);
    }
}

/// Gunlance controller only. The provider and callbacks must remain resident.
pub fn provide(register: Register) -> bool {
    api().is_some_and(|api| (api.offer)(register))
}
