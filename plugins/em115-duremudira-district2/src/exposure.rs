//! Export only locally verified District II contacts. The shared tower host
//! consumes each claim on the real settlement callback after GU protection.
use crate::{ACTORS, combat, effects};
use mhgu_sdk::hunter;
use tenrou_sdk::exposure::{self, Contact, Provider};

extern "C" fn take(hunter: u32) -> u32 {
    let Some(mark) = combat::take_exposure(hunter) else {
        return 0;
    };
    if !ACTORS.with(|actors| actors.contains_key(&mark.actor)) {
        return 0;
    }
    Contact {
        serial: mark.serial,
        corrosion: mark.corrosion,
        frost: mark.fatigue,
        freeze: mark.freeze,
    }
    .encode()
}

extern "C" fn blocked(hunter: u32) {
    combat::guarded(hunter);
}

extern "C" fn reset() {
    combat::reset();
}

extern "C" fn plume(hunter: u32, emit: bool) {
    if !emit {
        effects::stop_puffs(hunter);
    } else if hunter != 0
        && unsafe { hunter::local() } == Some(hunter)
        && ACTORS.with(|actors| !actors.is_empty())
    {
        effects::puff(hunter);
    }
}

static PROVIDER: Provider = Provider {
    take,
    blocked,
    reset,
    plume,
    attach: crate::register,
    arena: tenrou_sdk::tower::MAP.get() as u32,
};

pub extern "C" fn install() {
    if !unsafe { exposure::publish(&PROVIDER) } {
        forge::log::prelude::warn!("[em115] TEX3 unavailable, District II left locked");
        return;
    }
    // The tower host completes this when it is the last NRO to initialize.
    unsafe { exposure::connect() };
}
