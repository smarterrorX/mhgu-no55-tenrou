//! Tower-wide stage changes and the three No.55 hunts. GU owns area changes, kill credit, rewards and network play.

mod carve;
mod rewards;
pub(crate) mod stairs;
pub(crate) mod supply;
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use forge::{imgui, sys::imgui::ImVec2};
use mhgu_sdk::{hunter::Hunter, stage, weapon::style::movement};
pub use tenrou_sdk::tower::THUNDER;
use tenrou_sdk::{
    MonsterKind,
    runtime::EncountersV1,
    tower::{self, DISTRICT_II},
};

pub const TENROU: u8 = tower::MAP.get();
const QUESTS: [u32; 3] = *THUNDER.numbers();
pub const LOW_QUEST: u32 = QUESTS[0];
pub const HIGH_QUEST: u32 = QUESTS[1];
pub const G_QUEST: u32 = QUESTS[2];

extern "C" fn resolve(active: u32, descriptor: u32, map: u8) -> u16 {
    tower::resolve(active, descriptor, map).map_or(0, MonsterKind::get)
}

pub static CATALOGUE: EncountersV1 = EncountersV1 { resolve };

const FAINT_LIMIT: u8 = 5;
const GATE: f32 = 4200.;
// Quest callbacks run on the game thread. Keep no hunter pointer across the cart.
static RETURN: AtomicU8 = AtomicU8::new(0);
static TOXIN_HINT: AtomicU32 = AtomicU32::new(0);

// GU 1.4 sQuest, sGameControl and sPlayer. Borrow only in the native game-thread
// callbacks below. No scene pointers cross a frame or reach the render callback.
unsafe fn read<T: Copy>(base: u32, offset: u32) -> T {
    unsafe { ((base + offset) as *const T).read_unaligned() }
}

// Check the EXT and live quest together. Stale IDs alone cannot identify this map.
unsafe fn tower_quest(quest: u32) -> Option<(u32, MonsterKind)> {
    unsafe {
        if quest == 0 {
            return None;
        }
        let id = read::<u32>(quest, 224);
        THUNDER.tier(id).or_else(|| DISTRICT_II.tier(id))?;
        let desc = read::<u32>(quest, 164);
        if desc == 0 {
            return None;
        }
        let target = tower::resolve(id, read(desc, 8), read(desc, 16))?;
        Some((desc, target))
    }
}

// Only No.55 may opt into the personal chest, ranked carves and two REM lanes.
unsafe fn tenrou(quest: u32) -> Option<u32> {
    let (desc, target) = unsafe { tower_quest(quest) }?;
    (target == THUNDER.target()).then_some(desc)
}

// GU 3ABCF4..3ABD2C derives the faint budget from the reward. At zero
// zenny it discards the EXT limit and 3A9934 / 3AE260 fail on the first cart.
unsafe fn zero_pay_hunt(quest: u32) -> bool {
    unsafe {
        tower_quest(quest).is_some_and(|(desc, _)| {
            read::<u8>(desc, 19) == FAINT_LIMIT && read::<u32>(desc, 56) == 0
        })
    }
}

#[forge::hook(offset = 0x3abc00)]
unsafe fn start(quest: u32) -> u32 {
    #[cfg(tenrou_gear)]
    crate::gear::hunt::reset();
    crate::toxin::reset();
    crate::settings::begin_quest();
    supply::reset();
    stairs::reset();
    rewards::reset();
    RETURN.store(0, Ordering::Relaxed);
    let result = original!(quest);
    if unsafe { zero_pay_hunt(quest) } {
        // Initialize once. GU still owns local and remote faint processing,
        // insurance, per-player counts and the final quest failure.
        unsafe {
            ((quest + 192) as *mut u32).write_unaligned(u32::from(FAINT_LIMIT));
            ((quest + 196) as *mut u32).write_unaligned(1);
            ((quest + 5737) as *mut u8).write(FAINT_LIMIT);
        }
    }
    result
}

// The status screen and result tally (38A950) read this getter. Never pay
// out the internal units, even if nobody fainted.
#[forge::hook(offset = 0x3a9e38)]
unsafe fn reward(quest: u32) -> u32 {
    if unsafe { zero_pay_hunt(quest) } {
        return 0;
    }
    original!(quest)
}

struct Hunt {
    quest: u32,
    thunder: bool,
    area: u8,
    language: u8,
    clear: bool,
}

impl Hunt {
    unsafe fn current() -> Option<Self> {
        let base = forge::mem::text_addr();
        unsafe {
            let quest = read::<u32>(base, 0x188ad90);
            let (_, target) = tower_quest(quest)?;
            let thunder = target == THUNDER.target();
            let scene = read::<u32>(base, 0x188ca48);
            if scene == 0 || !matches!(read::<u32>(scene, 28), 5 | 6 | 8) {
                return None;
            }
            let state = read::<u8>(quest, 80);
            // 3A027C accepts a slay only when the main objective has 0x20, not
            // the failure bit 0x40. 3A9490 copies this record and the result,
            // but does not propagate the sender's local +81 marker to peers.
            let clear =
                state == 3 && tenrou_sdk::slay_matches(target, read(quest, 236), read(quest, 240));
            if state != 2 && !clear {
                return None;
            }
            Some(Self {
                quest,
                thunder,
                area: read(scene, 73),
                language: read(scene, 165),
                clear,
            })
        }
    }

    fn poison_timer(&self, seconds: u32) {
        // Expire after a few renders even if the quest is abandoned between ticks.
        TOXIN_HINT.store(
            seconds | (u32::from(self.language) << 8) | (8 << 16),
            Ordering::Relaxed,
        );
    }
}

fn stairs([x, y, z]: [f32; 3]) -> bool {
    // The exit cylinder from the 23649 room link, translated into m87 area 1.
    let dx = x - 6952.;
    let dz = z + 508.;
    (-60. ..=1550.).contains(&y) && dx * dx + dz * dz <= 708. * 708.
}

// Capture the positions that actually decide the transition. A separate
// sampler can miss the final hunter crossing the boundary just before fade.
struct StairParty {
    local: u8,
    expected: u8,
    live: u8,
    present: u8,
    inside: u8,
    xyz: [[f32; 3]; 4],
}

unsafe fn stair_party(quest: u32) -> Option<StairParty> {
    let base = forge::mem::text_addr();
    unsafe {
        let players = read::<u32>(base, 0x1885b58);
        let stage = read::<u32>(base, 0x18977a0);
        if players == 0 || stage == 0 || read::<u8>(stage, 420) & 2 != 0 {
            return None;
        }
        // 3ABC00 records one for offline play and the actual starter count
        // online. The lobby's transient participant list can be empty offline.
        let expected = read::<u8>(quest, 5736);
        if !(1..=4).contains(&expected) {
            return None;
        }
        let local = Hunter::local()?.actor_address();
        let mut seats = [0; 4];
        let mut party = StairParty {
            local: 4,
            expected,
            live: if expected == 1 {
                0
            } else {
                crate::actor::members()
            },
            present: 0,
            inside: 0,
            xyz: [[0.; 3]; 4],
        };
        // 274CE4 is GU's four-slot query. Read each copy, never move another hunter.
        for slot in 0..4 {
            let actor = read::<u32>(players, 28 + slot as u32 * 4);
            let Some(hunter) = Hunter::from_raw(actor) else {
                continue;
            };
            if seats[..slot].contains(&actor) || !hunter.is_quest() {
                return None;
            }
            seats[slot] = actor;
            if actor == local {
                party.local = slot as u8;
            }
            party.present |= 1 << slot;
            let pos = hunter.character().position();
            party.xyz[slot] = pos;
            if hunter.area() == 1 && hunter.is_alive() && stairs(pos) {
                party.inside |= 1 << slot;
            }
        }
        (party.local < 4).then_some(party)
    }
}

fn in_arena(actor: u32) -> bool {
    unsafe { Hunt::current() }.is_some_and(|hunt| hunt.area == 1)
        && actor != 0
        && unsafe { read::<u8>(actor, 4180) } == 1
}

pub(crate) fn district_fighting(actor: u32) -> bool {
    actor != 0
        && unsafe { read::<u8>(actor, 4180) } == 1
        && unsafe { Hunt::current() }.is_some_and(|h| !h.thunder && h.area == 1 && !h.clear)
}

pub fn fighting(actor: u32) -> bool {
    actor != 0
        && unsafe { read::<u8>(actor, 4180) } == 1
        && unsafe { Hunt::current() }.is_some_and(|h| h.thunder && h.area == 1 && !h.clear)
}

// A confirmed dose can outlive the kill or a walk back to the gate. Never
// acquire a new dose through this broader check. Only fighting() may do that.
pub(crate) fn venom_quest(actor: u32) -> Option<u32> {
    let hunt = unsafe { Hunt::current() }?;
    if !hunt.thunder || actor == 0 || hunt.area > 1 || unsafe { read::<u8>(actor, 4180) } > 1 {
        return None;
    }
    Some(unsafe { read(hunt.quest, 224) })
}

fn blocked(actor: u32, item: u32) -> bool {
    // Farcaster, Battle Ball (replaces Garbage) and Supply Farcaster.
    matches!(item, 77 | 270 | 1735) && in_arena(actor)
}

// Prowlers spend support gauge instead of using a bag item. Mirror GU's
// native camp restriction for Far-cat-ster before 1218204 selects an action.
#[forge::hook(offset = 0x12188dc)]
unsafe fn support_flags(actor: u32, action: u32) -> u32 {
    let flags = original!(actor, action);
    if action == 49 && in_arena(actor) {
        flags | 8
    } else {
        flags
    }
}

// GU's item command at 2EB9DC asks for the selected stack before calling the
// animation resolver at vtable +1464. Battle Ball replaces that resolver and
// may bypass the availability check. Return GU's own "no stack" value here,
// without touching the bag or replacing another plugin's hook.
#[forge::hook(offset = 0x28802c)]
unsafe fn selected_stack(actor: u32, item: u32, flags: u32) -> u32 {
    if flags == 2 && blocked(actor, item) {
        return 0;
    }
    original!(actor, item, flags)
}

#[forge::hook(offset = 0x2f9238)]
unsafe fn can_use(actor: u32, item: u32, out: u32) -> u32 {
    if blocked(actor, item) {
        return 0;
    }
    if item == crate::toxin::medicine::ID {
        // Use GU's own drinking restrictions, including item use lockout.
        return if crate::toxin::medicine::eligible(actor) {
            original!(actor, 13, out)
        } else {
            0
        };
    }
    original!(actor, item, out)
}

// A returning hunter can be targeted while the area fade still owns input.
// Require a full local cart cycle. Do not restart a combo or delay other players.
fn cart_return(hunt: &Hunt, local: Hunter<'_>) {
    const ENTERED: u8 = 1;
    const FAINTED: u8 = 2;
    const AT_CAMP: u8 = 3;
    if hunt.clear || local.area() != hunt.area {
        return;
    }
    let before = RETURN.load(Ordering::Relaxed);
    let after = match (before, hunt.area, unsafe { local.is_alive() }) {
        (ENTERED, 1, false) => FAINTED,
        (FAINTED, 0, true) => AT_CAMP,
        (AT_CAMP, 1, true) => {
            // GU takes the longer of this and any native protection already present.
            unsafe { movement::grant_evade_invulnerability(local.actor_address(), 90.) };
            forge::log::prelude::info!("[em114-reentry] local cart, guard=90");
            ENTERED
        }
        (0, 1, true) => ENTERED,
        _ => return,
    };
    RETURN.store(after, Ordering::Relaxed);
}

#[forge::hook(offset = 0x39f8b8)]
unsafe fn update(quest: u32) -> u32 {
    let active = unsafe { tower_quest(quest).is_some() && read::<u8>(quest, 80) == 2 };
    let result = original!(quest);
    #[cfg(tenrou_gear)]
    crate::gear::hunt::update(quest != 0 && unsafe { read::<u8>(quest, 80) == 2 });
    // A change of area, a faint, or a host switch alone is not a quest exit.
    if active && unsafe { read::<u8>(quest, 80) != 2 } {
        supply::expire();
    }
    TOXIN_HINT.store(0, Ordering::Relaxed);
    let hunt = unsafe { Hunt::current() }.filter(|h| h.quest == quest);
    let local = hunt
        .as_ref()
        .and_then(|_| unsafe { Hunter::local() })
        .filter(|h| h.is_quest());
    if let (Some(hunt), Some(local)) = (&hunt, local) {
        let expected = unsafe { read::<u8>(quest, 5736) };
        if hunt.clear && expected > 2 {
            stairs::after_slay(expected, crate::actor::members());
        } else if !hunt.thunder && !hunt.clear && expected > 1 {
            let live = crate::actor::members();
            stairs::district(expected, live, || {
                unsafe { stair_party(quest) }.is_some_and(|party| {
                    party.expected == expected && party.live == live && party.present == live
                })
            });
        }
        cart_return(hunt, local);
    }
    let seconds = crate::toxin::update(
        local,
        hunt.as_ref().is_some_and(|h| h.area == 1 && !h.clear)
            && local.is_some_and(|h| h.area() == 1),
    );
    if let (Some(hunt), Some(local)) = (hunt, local)
        && local.area() == hunt.area
        && unsafe { local.is_alive() }
    {
        let [x, y, z] = local.character().position();
        match hunt.area {
            0 => supply::prepare(&hunt),
            1 if hunt.clear => {
                // GU 17C9D0 skips body pushout while 281920 is true. Renew only
                // on the arena floor after victory. A hunter approaching from
                // camp can then cross the fallen monster without being trapped
                // between its volumes. Stage walls and normal input stay live.
                if x <= GATE && z.is_finite() && x.is_finite() && y.is_finite() {
                    unsafe { movement::grant_body_push_ignore(local.actor_address(), 4.) };
                }
                if !stage::koware_is_triggered(1, 1) {
                    stage::trigger_koware(1, 1);
                }
            }
            1 if x > GATE - 450. => {
                // Backstop for a broken gate. Only touch the local model's X,
                // leaving actions, height, transport, remote actors and carts alone.
                if x > GATE && x.is_finite() {
                    unsafe { ((local.actor_address() + 64) as *mut f32).write_unaligned(GATE) };
                }
            }
            _ => {}
        }
        if seconds > 0 {
            hunt.poison_timer(seconds);
        }
    }
    result
}

// 6A0EB4 copies sQuest+208 into this controller. 6A11C8 counts down
// controller+188, then 6A1674 handles fanfare, fade, and normal result routing.
#[forge::hook(offset = 0x6a1674)]
unsafe fn finish(controller: u32) -> u32 {
    supply::expire();
    let mut decision = None;
    if controller != 0
        && unsafe { read::<u8>(controller, 7) } == 0
        && let Some(hunt) = unsafe { Hunt::current() }.filter(|h| h.clear)
        && let Some(party) = unsafe { stair_party(hunt.quest) }
    {
        let remaining = unsafe { read::<i32>(controller, 188) };
        let quick = remaining > 0
            && hunt.area == 1
            && party.present == party.inside
            && stairs::ready(party.expected, party.present, party.live)
            && stage::koware_is_triggered(1, 1);
        if quick {
            unsafe { ((controller + 188) as *mut i32).write_unaligned(0) };
        }
        if quick || remaining <= 0 {
            decision = Some((
                unsafe { read::<u32>(hunt.quest, 224) },
                remaining,
                quick,
                party,
            ));
        }
    }
    let result = original!(controller);
    if let Some((quest, remaining, quick, party)) = decision {
        let phase = unsafe { read::<u8>(controller, 7) };
        let mut timer = unsafe { read::<i32>(controller, 188) };
        if phase == 0 && quick && timer == 0 {
            // GU deferred the change. Recheck all hunters on the next tick.
            unsafe { ((controller + 188) as *mut i32).write_unaligned(remaining) };
        } else if phase == 1 {
            if quick && timer > 30 {
                timer = 30;
                unsafe { ((controller + 188) as *mut i32).write_unaligned(timer) };
            }
            forge::log::prelude::info!(
                "[em114-stairs] quest={quest} local={} expected={} live={} present={} inside={} remaining={remaining} timer={timer} quick={quick} xyz={:?}",
                party.local,
                party.expected,
                party.live,
                party.present,
                party.inside,
                party.xyz
            );
        }
    }
    result
}

pub fn install() {
    let base = forge::mem::text_addr();
    supply::install();
    carve::install();
    rewards::install();
    forge::install_hook!(base, start);
    forge::install_hook!(base, reward);
    forge::install_hook!(base, selected_stack);
    forge::install_hook!(base, can_use);
    forge::install_hook!(base, support_flags);
    forge::install_hook!(base, update);
    forge::install_hook!(base, finish);
}

#[forge::imgui_free_render]
fn poison_hint() {
    let Ok(value) = TOXIN_HINT.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
        v.checked_sub(1 << 16)
    }) else {
        return;
    };
    let lang = (value >> 8) & 255;
    let seconds = value & 255;
    let alert = match lang {
        8 => alloc::format!("坏毒  {seconds}秒   防御 1"),
        7 => alloc::format!("壞毒  {seconds}秒   防禦 1"),
        _ => alloc::format!("Corrosive poison  {seconds}s   DEF 1"),
    };
    let message = alert.as_str();
    let size = imgui::get_io().DisplaySize;
    if !(size.x > 0. && size.y > 0.) {
        return;
    }
    let text = imgui::calc_text_size(message, false, 0.);
    let list = imgui::DrawList::background();
    // Leave the hunter, status plume and nearby attack tells unobstructed.
    let (x, y) = ((size.x * 0.045).max(18.), size.y * 0.43);
    list.add_rect_filled(
        ImVec2::new(x - 16., y - 8.),
        ImVec2::new(x + text.x + 16., y + text.y + 8.),
        0xd5221813,
        6.,
    );
    list.add_text(ImVec2::new(x, y), 0xffd4f1ff, message);
}
