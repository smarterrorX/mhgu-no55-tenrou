//! ARM-only bridge to the upstream services. The provider is compiled into
//! the guardian plugin, so a second copy of the GU runtime is never loaded.
use super::{MonsterKind, Series};
use mhgu_sdk::{
    monster::{MonsterDefinition, RegisterError},
    service,
};

/// Use the upstream registration path only for the declared single-species port.
pub fn register<const N: usize>(
    series: &Series<N>,
    definition: &'static MonsterDefinition,
) -> Result<(), RegisterError> {
    if definition.entities.len() != 1 || definition.entities[0].species.id != series.target() {
        return Err(RegisterError::InvalidEntity(series.target()));
    }
    mhfz_sdk::monster::register_port(definition)
}

/// A read-only query for other NROs. Arguments are values, never guest pointers.
/// Zero means an unrecognized quest/descriptor/map combination.
#[repr(C)]
pub struct EncountersV1 {
    pub resolve: extern "C" fn(active: u32, descriptor: u32, map: u8) -> u16,
}

const NAME: &core::ffi::CStr = c"tenrou::EncountersV1";
const ABI: u32 = u32::from_le_bytes(*b"TWR1");

/// # Safety
/// Supply one immutable callback table during GU's serialized initialization.
/// Neither its memory nor its code may be unloaded for the rest of the process.
pub unsafe fn publish(api: &'static EncountersV1) -> bool {
    service::on_game_thread() && unsafe { service::publish(NAME, ABI, api) }
}

/// # Safety
/// Query only while GU's type table and the provider are live, on the game
/// thread. Missing registration is not permission to assume a matching quest.
pub unsafe fn lookup(active: u32, descriptor: u32, map: u8) -> Option<MonsterKind> {
    let api = unsafe { service::find_on_game_thread::<EncountersV1>(NAME, ABI) }?;
    let kind = MonsterKind::new((api.resolve)(active, descriptor, map));
    kind.is_valid_large().then_some(kind)
}
