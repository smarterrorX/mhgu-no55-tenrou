//! No.55's GU Deadly Poison. GU retains its own grade, clock, cure and HP code.
use core::ffi::c_void;
use mhgu_sdk::{hunter, service::on_game_thread, sync::Shared};
use tenrou_sdk::poison::Budget;

#[derive(Clone, Copy)]
struct Source {
    hunter: u32,
    quest: u32,
    grade: u32,
    budget: Budget,
}

// Identity only. Never dereference a saved address after a cart or scene change.
static SOURCE: Shared<Option<Source>> = Shared::new(None);

pub(super) fn clear() {
    SOURCE.with(|s| *s = None);
}

fn source(actor: u32) -> Option<Source> {
    SOURCE.with(|s| s.filter(|t| t.hunter == actor))
}

unsafe fn read<T: Copy>(actor: u32, field: u32) -> T {
    unsafe { ((actor + field) as *const T).read_unaligned() }
}

// GU checks deadly first, then strong. Resistance can downgrade the
// originating +12834 dose without changing its source or native interval.
unsafe fn grade(actor: u32) -> u32 {
    let flags = unsafe { read::<u32>(actor, 0x2770) };
    if flags & 0x1000_0000 != 0 {
        0x1000_0000
    } else {
        flags & 0x10000
    }
}

pub(super) fn update(local: Option<hunter::Hunter<'_>>) {
    // A missing local player while the scene is swapping is not proof of a
    // cure. Never dereference the saved identity. A new quest always resets.
    let Some((actor, current)) = local.map(|h| h.actor_address()).zip(SOURCE.with(|s| *s)) else {
        return;
    };
    if current.hunter != actor
        || crate::encounter::venom_quest(actor) != Some(current.quest)
        || current.grade != unsafe { grade(actor) }
        || unsafe { read::<i16>(actor, 10380) <= 0 || read::<i16>(actor, 5078) <= 0 }
    {
        clear();
    }
}

// 2F3B7C delivers the actual poison amounts after guard and skill checks.
// 2A5970, 2FC258 and 2FC7E0 can add unrelated poison to the very same
// counter. Once mixed, leave the whole pool native until it clears.
#[forge::hook(offset = 0x2f4448)]
unsafe fn dose(actor: u32, plain: i32, strong: i32, deadly: i32) -> u32 {
    if actor == 0 || !on_game_thread() || unsafe { hunter::local() } != Some(actor) {
        return original!(actor, plain, strong, deadly);
    }
    let before = unsafe { read::<i16>(actor, 10380) };
    let ours = deadly > 0
        && plain == 0
        && strong == 0
        && i32::from(unsafe { read::<i16>(actor, 12834) }) == deadly
        && crate::toxin::gu::take_venom(actor)
        && !crate::toxin::gu::active(actor);
    let previous_grade = unsafe { grade(actor) };
    let result = original!(actor, plain, strong, deadly);
    let after = unsafe { read::<i16>(actor, 10380) };
    let current = unsafe { grade(actor) };
    if after <= 0 || current == 0 {
        clear();
    } else if after != before {
        let quest = crate::encounter::venom_quest(actor);
        let accepted = ours && i32::from(after) - i32::from(before) == deadly;
        let next = quest.filter(|_| accepted).and_then(|quest| {
            let budget = if before == 0 {
                Budget::default()
            } else {
                source(actor)
                    .filter(|t| t.quest == quest && t.grade == previous_grade)?
                    .budget
            };
            Some(Source {
                hunter: actor,
                quest,
                grade: current,
                budget,
            })
        });
        SOURCE.with(|s| *s = next);
    }
    result
}

// The same GU function handles burns, weather and HD corrosion. Capture
// the native BL return address before a Rust prologue changes LR, as in
// mhgu-sdk-runtime's weapon/party/input.rs. Do not detour Adam's HP route.
static mut ORIGINAL: *const c_void = core::ptr::null();
core::arch::global_asm!(
    ".syntax unified",
    ".arm",
    ".text",
    ".align 2",
    ".global em114_environment",
    ".hidden em114_environment",
    ".hidden em114_venom_tick",
    ".type em114_environment,%function",
    "em114_environment:",
    "mov r2,lr",
    "b em114_venom_tick",
);
unsafe extern "C" {
    fn em114_environment();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn em114_venom_tick(actor: u32, delta: i32, caller: u32) -> u32 {
    let original: unsafe extern "C" fn(u32, i32) -> u32 = unsafe { core::mem::transmute(ORIGINAL) };
    if caller.wrapping_sub(forge::mem::text_addr()) != 0x2a4b24
        || !matches!(delta, -2 | -4)
        || !on_game_thread()
    {
        return unsafe { original(actor, delta) };
    }
    let Some(mut dose) = source(actor).filter(|_| unsafe { hunter::local() } == Some(actor)) else {
        return unsafe { original(actor, delta) };
    };
    let hp = unsafe { read::<i16>(actor, 5078) };
    // 2A4A64 decrements the dose *before* this call. The last pulse
    // at dose zero still belongs to the afflicted hunter.
    if hp <= 0
        || crate::encounter::venom_quest(actor) != Some(dose.quest)
        || dose.grade != unsafe { grade(actor) }
    {
        clear();
        return unsafe { original(actor, delta) };
    }
    // 27C9D8 would reject these ticks. Never spend their fractional share.
    if unsafe { read::<f32>(actor, 5220) > 0. || read::<u32>(actor, 5232) != 0 } {
        return unsafe { original(actor, delta) };
    }
    let loss = dose.budget.scale(delta.unsigned_abs());
    // A zero delta sent to 2F0C9C would still notify unrelated traits.
    // A normal zero return advances GU's native 2F5170 poison timer.
    let result = if loss == 0 {
        0
    } else {
        unsafe { original(actor, -(loss as i32)) }
    };
    if result != 0 {
        clear();
    } else if loss == 0 || unsafe { read::<i16>(actor, 5078) < hp } {
        SOURCE.with(|s| {
            if let Some(t) = s
                .as_mut()
                .filter(|t| t.hunter == actor && t.quest == dose.quest && t.grade == dose.grade)
            {
                t.budget = dose.budget;
            }
        });
    }
    result
}

pub(super) fn install() {
    let base = forge::mem::text_addr();
    // GU 1.4: BL 2F4930 and two relocatable prologues. Keep native
    // behavior if an unknown code image would break caller provenance.
    let supported = unsafe {
        read::<u32>(base, 0x2a4b20) == 0xeb01_3f82
            && read::<[u32; 2]>(base, 0x2f4448) == [0xe92d_41f0, 0xe1a0_4000]
            && read::<[u32; 2]>(base, 0x2f4930) == [0xe92d_4830, 0xe24d_d008]
    };
    if !supported {
        forge::log::prelude::warn!("[em114-venom] unknown poison call, keeping native damage");
        return;
    }
    forge::install_hook!(base, dose);
    unsafe {
        forge::sys::hook::forge_hook_create(
            (base + 0x2f4930) as *const _,
            em114_environment as *const _,
            &raw mut ORIGINAL,
        );
        if ORIGINAL.is_null() {
            forge::log::prelude::warn!("[em114-venom] native damage callback unavailable");
        }
    }
}
