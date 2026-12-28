//! The GU-native snow restraint is a gameplay adaptation of FZ reaction 152.
//! Never start or cancel an action here. The native impact, skills, item
//! release, struggle and recovery still own the entire state transition.
use mhgu_sdk::{hunter::Hunter, sync::Shared};

#[derive(Clone, Copy)]
struct Offer {
    hunter: u32,
    serial: u16,
    remaining: f32,
}

static WAITING: Shared<Option<Offer>> = Shared::new(None);

pub(super) fn clear() {
    WAITING.with(|p| *p = None);
}

// Only accepted after a fresh, local, living District II hit. Exclude a
// previously active restraint: the next tick must belong to this reaction.
pub(super) unsafe fn propose(hunter: u32, serial: u16) {
    if unsafe { *((hunter + 10532) as *const u8) } != 0
        || unsafe { Hunter::from_raw(hunter) }
            .is_none_or(|h| matches!(h.current_action(), (64, 39 | 40)))
    {
        return;
    }
    WAITING.with(|p| {
        *p = Some(Offer {
            hunter,
            serial,
            remaining: 120.,
        })
    });
}

pub(super) fn update(local: Option<Hunter<'_>>) {
    let Some(offer) = WAITING.with(|p| *p) else {
        return;
    };
    let Some(h) = local else {
        clear();
        return;
    };
    let actor = h.actor_address();
    let entered = h.current_action() == (64, 39);
    if actor!=offer.hunter || !crate::encounter::district_fighting(actor)
        || !unsafe{h.is_alive()} || !unsafe { crate::actor::guard::current(actor,offer.serial) }
        // 2BF3AC consumes the pending bit when 64:39 initializes.
        || (!entered && unsafe{*((actor+10532) as *const u8)}==0)
    {
        clear();
        return;
    }
    let dt = h.character().scene_frames();
    if dt.is_finite() && dt > 0. {
        WAITING.with(|p| {
            if let Some(t) = p {
                t.remaining -= dt;
                if t.remaining <= 0. {
                    *p = None;
                }
            }
        });
    }
    if !entered {
        return;
    }
    // GU 2BF3AC initializes the live 64:39 timer. Never extend an existing
    // shorter timer. 2C1B80 will still deduct the player's struggle inputs.
    let timer = (actor + 10536) as *mut f32;
    let previous = unsafe { timer.read_unaligned() };
    if !previous.is_finite() || previous <= 0. {
        return;
    }
    clear();
    if previous > 600. {
        unsafe { timer.write_unaligned(600.) };
        forge::log::prelude::info!(
            "[em115-restraint] serial={} GU 64:39 timer={previous}->600",
            offer.serial
        );
    }
}
