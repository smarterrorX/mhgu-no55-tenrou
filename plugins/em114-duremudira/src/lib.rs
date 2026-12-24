//! Arrogant Duremudira, Frontier em167. The tower is owned by frontier-maps.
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
    mhgu_sdk::monster::when_ready(actor::register);
    settings::install();
}
