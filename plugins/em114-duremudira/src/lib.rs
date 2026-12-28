//! Arrogant Duremudira, Frontier em167. Tower resources are built by frontier-maps.
#![no_std]
extern crate alloc;
mod actor;
mod ai;
mod encounter;
mod frost;
#[cfg(tenrou_gear)]
mod gear;
#[rustfmt::skip]
#[path = "../target/assets/bindings.rs"]
#[allow(dead_code)]
mod port;
mod pose;
mod settings;
mod shadow;
use ai::timing;
mod toxin;
mod units;
mod wire;
mod zenith;

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[forge::entry]
fn start() {
    #[cfg(tenrou_bundle)]
    mhgu_sdk::stage::when_ready(register_tower);
    #[cfg(not(tenrou_bundle))]
    mhgu_sdk::monster::when_ready(actor::register);
    settings::install();
}

// In a player bundle, the two-area tower has no per-frame map hook of its
// own. Keep the same SDK path as the standalone build. If a different
// stage has taken this ID, never unlock the hunts on the wrong terrain.
#[cfg(tenrou_bundle)]
extern "C" fn register_tower() {
    use tenrou_sdk::tower::{AREAS, MAP, NAMES};
    let Some(stage) = mhgu_sdk::stage::StageManager::current() else {
        return;
    };
    if let Err(error) = stage.register(MAP, AREAS, NAMES) {
        forge::log::prelude::error!("[tenrou-map] m87 conflict {error:?}; quests locked");
        return;
    }
    forge::log::prelude::info!("[tenrou-map] m87 ready");
    mhgu_sdk::monster::when_ready(actor::register);
}
