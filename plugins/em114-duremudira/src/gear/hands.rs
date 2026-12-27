//! Two one-second 1402:2 layers per hand. Alternate two sets so the authored
//! fade overlaps the next pulse. At most eight registered units per hunter.
use super::{hunt::Owner, resource::Resource};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use mhgu_sdk::{
    hunter::party::{PLAYER_COUNT, Roster},
    particle::{self, Anchor, BankSource},
    scene::Scene,
    sync::Shared,
    weapon::style::action::weapon_drawn,
};

const PLUME: BankSource = BankSource::new(
    cr"effect\frontier_no55_hands\particles",
    &[0, 0, 2, 0, 2, 0, 2, 0, 4, 0, 2, 0, 6, 0, 2, 0, 8, 0, 2, 0],
);
const ARC: &core::ffi::CStr = cr"arc\frontier\no55\hands";
type Display = Option<(Owner, u8)>;
#[derive(Default)]
struct Hand {
    visible: Display,
    area: u8,
    wait: f32,
    lane: usize,
    units: [u32; 8],
}
static LIVE: Shared<[Option<Hand>; PLAYER_COUNT]> = Shared::new([const { None }; PLAYER_COUNT]);
static BANK: Shared<Option<Resource>> = Shared::new(None);
static TRACKING: AtomicBool = AtomicBool::new(false);

extern "C" fn released(unit: u32) {
    LIVE.with(|party| {
        for hand in party.iter_mut().flatten() {
            for id in &mut hand.units {
                if *id == unit {
                    *id = 0;
                }
            }
        }
    });
}

fn stop(slot: usize, from: usize, count: usize) {
    // A synchronous release can reenter released(). Take just one handle
    // at a time so the callback can invalidate any others before reuse.
    for i in from..from + count {
        let unit = LIVE.with(|p| {
            p[slot]
                .as_mut()
                .map_or(0, |h| core::mem::take(&mut h.units[i]))
        });
        if unit != 0 {
            unsafe { particle::stop_unit(unit) };
        }
    }
}

fn retire(slot: usize) {
    if LIVE.with(|p| p[slot].is_some()) {
        stop(slot, 0, 8);
        LIVE.with(|p| p[slot] = None);
    }
}

pub(super) fn clear() {
    for i in 0..PLAYER_COUNT {
        retire(i);
    }
    // Hold the private archive only while there are visible hands.
    drop(BANK.with(Option::take));
}

fn pulse(slot: usize, parent: u32, level: u8, first: usize) {
    if !TRACKING.load(Relaxed) {
        if !particle::observe_release(released) {
            return;
        }
        TRACKING.store(true, Relaxed);
    }
    if BANK.with(|v| v.is_none()) {
        let Some(arc) = Resource::acquire(0x2124df0, ARC) else {
            return;
        };
        BANK.with(|v| *v = Some(arc));
    }
    let Some(fx) = (unsafe { PLUME.open() }) else {
        return;
    };
    stop(slot, first, 4);
    for (hand, joint) in [8, 12].into_iter().enumerate() {
        let anchor = Anchor::ScaledJoint {
            parent,
            joint,
            offset: None,
            scale: 0.25 + 0.025 * f32::from(level),
        };
        unsafe {
            fx.emit_layers(usize::from(level - 1), anchor, 3, |layer, unit| {
                LIVE.with(|p| {
                    if let Some(h) = &mut p[slot] {
                        h.units[first + hand * 2 + layer] = unit;
                    }
                });
            });
        }
    }
}

pub(super) fn update(requests: [Display; PLAYER_COUNT], dt: f32) {
    if requests == [None; PLAYER_COUNT] {
        clear();
        return;
    }
    let Some(roster) = (unsafe { Roster::current() }) else {
        clear();
        return;
    };
    // A peer can keep its quest model and drawn weapon during a zone fade.
    // Retire only our visuals. Per-monster credit and timers stay in hunt.
    let area = unsafe { mhgu_sdk::hunter::area(roster.local()) };
    if area == u8::MAX || Scene::active_area().is_some_and(|shown| shown != area) {
        clear();
        return;
    }
    let mut visible = false;
    for (slot, request) in requests.into_iter().enumerate() {
        let actor = request.and_then(|(owner, level)| {
            let member = roster.get(slot)?;
            if member.generation != owner.generation {
                return None;
            }
            let equipped = member.loadout()?;
            if equipped.upgrade != owner.rank
                || (equipped.equipment != owner.item
                    && super::named::confirmed(member) != Some(owner.item))
            {
                return None;
            }
            let hunter = unsafe { member.hunter() }?;
            if !hunter.is_quest()
                || hunter.area() != area
                || !unsafe { hunter.is_alive() && weapon_drawn(member.actor) }
            {
                return None;
            }
            // 32AA44 calls the attachment object's vtable, not the hunter's.
            // A skeleton can be absent while a guest switches areas.
            Some((hunter.character().particle_parent()?, level))
        });
        let Some((parent, level)) = actor else {
            retire(slot);
            continue;
        };
        visible = true;
        if LIVE.with(|p| {
            p[slot]
                .as_ref()
                .is_some_and(|h| h.visible != request || h.area != area)
        }) {
            retire(slot);
        }
        let next = LIVE.with(|p| {
            let hand = p[slot].get_or_insert_with(Hand::default);
            hand.visible = request;
            hand.area = area;
            hand.wait -= dt;
            if hand.wait > 0. {
                return None;
            }
            hand.wait = (hand.wait + 30.).max(1.);
            hand.lane ^= 4;
            Some(hand.lane)
        });
        if let Some(first) = next {
            pulse(slot, parent, level, first);
        }
    }
    if !visible {
        clear();
    }
}
