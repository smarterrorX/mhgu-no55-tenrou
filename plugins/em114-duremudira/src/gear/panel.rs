//! Decorate GU's resolved page, never an equipment record or the defense row.
//! 57F468 (SDK) projects the two records for the lifetime of 57F5AC.
use super::{shelling, venom, word};
use core::mem::transmute;

type Widget = unsafe extern "C" fn(u32, u32, u32, u32) -> u32;
type Number = unsafe extern "C" fn(u32, u32, u32, u32, u32, u32) -> u32;
type Query = unsafe extern "C" fn(u32, u32) -> u32;
type ElementRows = unsafe extern "C" fn(u32, u32, u32, *const [u32; 3], *const [u32; 3]) -> u32;

#[derive(Clone, Copy)]
struct Entry {
    kind: u16,
    id: u16,
    rank: u16,
}

impl Entry {
    unsafe fn read(record: u32) -> Option<Self> {
        if record == 0 {
            return None;
        }
        let header = unsafe { word(record + 4) };
        Some(Self {
            kind: (header as u16 & 31).checked_sub(7)?,
            id: (header >> 16) as u16,
            rank: (header as u16 >> 5) & 31,
        })
    }

    fn ice(self) -> bool {
        self.id == 16700 + self.kind
    }

    fn dose(self) -> Option<u32> {
        if matches!(self.kind, 4 | 6)
            || self.rank > 2
            || !self.ice() && self.id != 16740 + self.kind
        {
            return None;
        }
        Some(u32::from(venom::base(self.kind, self.rank)))
    }
}

// Both halves of an equipment comparison keep their own layout. A bowgun
// hides the bow container without updating its caption. Reclaim borrowed
// fields *before* GU redraws the next item, including old IDs and other mods.
// Keys are compared only. All reads and writes use the current live panel.
type Paint = (u32, u32, u32);
static PAINTED: mhgu_sdk::sync::Shared<[Paint; 8]> = mhgu_sdk::sync::Shared::new([(0, 0, 0); 8]);

unsafe fn restore(panel: u32) {
    if panel == 0 {
        return;
    }
    let layout = unsafe { word(panel + 36) };
    if layout == 0 {
        return;
    }
    let previous = PAINTED.with(|slots| {
        let slot = slots.iter_mut().find(|s| s.0 == panel && s.1 == layout)?;
        Some(core::mem::take(slot).2)
    });
    let Some(group) = previous else { return };
    let base = forge::mem::text_addr();
    unsafe {
        let show: Widget = transmute(base + 0x56e530);
        let text: Widget = transmute(base + 0x56e808);
        let palette: Query = transmute(base + 0x560e90);
        let color: Widget = transmute(base + 0x56e6fc);
        let hidden: &[u32] = if group == 4 {
            &[20, 25, 26]
        } else {
            &[5, 6, 38, 41, 42, 43, 44]
        };
        for &id in hidden {
            show(panel, group, id, 0);
        }
        // 586574 sets the title on every armed melee page, but only toggles
        // the 4:20 container on a ranged page. Restore its native child too.
        if group == 4 {
            let messages = word(base + 0x1899220);
            let manager = word(base + 0x1899458);
            if messages != 0 && manager != 0 {
                let msg: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(base + 0x55bc4c);
                text(panel, 4, 21, msg(messages, 1, 55));
                color(panel, 4, 21, palette(manager, 5));
            }
        }
    }
}

fn comparison(now: u32, other: Option<u32>) -> u32 {
    match other {
        Some(previous) if now < previous => 3,
        Some(previous) if now > previous => 10,
        _ => 0,
    }
}

// Independent controllers can replace the projected item after GU built
// its pause copy. Only read a live participant wearing this exact instance.
fn live_poison(hunter: u32, id: u16, rank: u16) -> Option<u16> {
    use mhgu_sdk::hunter::party;
    let player = party::member(hunter)?;
    if player.role != party::Role::Player {
        return None;
    }
    let owner = super::hunt::weapon(player)?;
    if (owner.item, owner.rank) != (id, rank) {
        return None;
    }
    unsafe {
        let eq = word(player.actor + 5060);
        if eq == 0 {
            return None;
        }
        // GU copies the unconverted poison into some pause panels. For a
        // retired, single-poison weapon the live primary and action snapshot
        // must agree. Never treat a bowgun's ammo, a phial or an insect as one.
        if matches!(id, 16720..=16738) {
            let dose = *((eq + 838) as *const u16);
            return (*((eq + 834) as *const u16) == 6
                && *((eq + 836) as *const u16) == 0
                && *((eq + 804) as *const u16) == dose
                && (1..=400).contains(&dose))
            .then_some(dose);
        }
        if *((eq + 836) as *const u16) == 6 {
            let amount = *((eq + 840) as *const u16);
            if (1..=400).contains(&amount) {
                return Some(amount);
            }
        }
    }
    super::status::current(hunter, id, rank).map(|s| s.amount)
}

// GU's pause menu calculates the equipped hunter's attack in cEquip
// field 15 but 585910 prints the unmodified table number. Only project
// the finished value. Never re-run a skill or edit an item or damage.
unsafe fn skill_attack(panel: u32, group: u32, id: u16, rank: u16) {
    if panel == 0 || rank > 2 || unsafe { word(panel + 80) } != 0x8000 {
        return;
    }
    let Some(manager) = EquipmentManager::current() else {
        return;
    };
    let Some(weapon) = mhgu_sdk::weapon::EquipmentId::new(id) else {
        return;
    };
    let Some(level) = manager.weapons().level(weapon, rank) else {
        return;
    };
    let base = forge::mem::text_addr();
    unsafe {
        let equipment = word(panel + 184);
        let colors = word(base + 0x1899458);
        if equipment == 0 || colors == 0 || *((equipment + 336) as *const i16) != level.attack {
            return;
        }
        let effective: Query = transmute(base + 0xe173c);
        let set: Number = transmute(base + 0x56fde0);
        let color: Widget = transmute(base + 0x56e6fc);
        let palette: Query = transmute(base + 0x560e90);
        // Draw only the current owner's actual channel. Comparison and
        // inventory pages still use the original equipment definitions.
        let legacy = matches!(id, 16720..=16738) && !matches!(id % 20, 4 | 6);
        let row = if legacy {
            use mhgu_sdk::weapon::Element;
            manager.weapons().definition(weapon).and_then(|def| {
                (def.elements == [Element::POISON, Element::NONE])
                    .then_some((if group == 4 { 26 } else { 6 }, level.element_values[0]))
            })
        } else if group == 2 && matches!(id % 20, 11 | 16..=18) {
            Some((6, level.element_values[1]))
        } else {
            None
        };
        if let Some((field, base_dose)) = row
            && base_dose > 0
            && let Some(dose) = live_poison(word(equipment + 1292), id, rank)
            && dose != base_dose as u16
        {
            let tint = if dose < base_dose as u16 { 3 } else { 6 };
            set(panel, group, field, u32::from(dose), 0, 0);
            color(panel, group, field, palette(colors, tint));
        }
        let value = effective(equipment + 4, 15) as i32;
        if value <= 0 || value == i32::from(level.attack) {
            return;
        }
        let stat: Query = transmute(base + 0xe1bb0);
        let tint = if stat(equipment + 4, 15) != 0 { 6 } else { 0 };
        set(panel, group, 2, value as u32, 0, 0);
        color(panel, group, 2, palette(colors, tint));
    }
}

// Some runtimes render independent weapon classes after GU returns. The
// optional post-draw notification avoids a second hook on the SDK's own site.
type AfterDraw = unsafe extern "C" fn(u32, u32, u32, u32, u32);

#[repr(C)]
struct DetailDrawV1 {
    register: unsafe extern "C" fn(AfterDraw) -> u32,
}

unsafe extern "C" fn extended_attack(panel: u32, record: u32, other: u32, page: u32, group: u32) {
    if panel == 0 || record == 0 || other != 0 || (page, group) != (1, 2) {
        return;
    }
    let Some(manager) = EquipmentManager::current() else {
        return;
    };
    let Some(mhgu_sdk::equipment::EquipmentView::Weapon {
        class, id, level, ..
    }) = (unsafe { manager.record(record) })
    else {
        return;
    };
    if (16..=18).contains(&class)
        && crate::gear::weapon_kind(id) == Some(class)
        && (1..=3).contains(&level)
    {
        unsafe { skill_attack(panel, group, id, level - 1) };
    }
}

// GU 586CE0 reads DC80C as a zero-based level. Keep both native records
// unchanged. The virtual value exists only when both shell paths support it.
unsafe fn shell_level(panel: u32, record: u32, current: Entry, other: u32, manager: u32) {
    let active = shelling::level(current.id, current.rank);
    let peer = unsafe { Entry::read(other) }.filter(|e| e.kind == 9);
    let reference = peer.and_then(|e| shelling::level(e.id, e.rank));
    if active.is_none() && reference.is_none() {
        return;
    }
    let base = forge::mem::text_addr();
    unsafe {
        let native: unsafe extern "C" fn(u32) -> u32 = transmute(base + 0xdc80c);
        let compared = peer.map(|_| reference.map_or_else(|| native(other) + 1, u32::from));
        let palette: Query = transmute(base + 0x560e90);
        let color: Widget = transmute(base + 0x56e6fc);
        // The reverse comparison may need a new color, never a changed
        // number on an ordinary gunlance or the retired No.55 model.
        let level = if let Some(n) = active {
            let set: Number = transmute(base + 0x56fe88);
            set(panel, 2, 52, u32::from(n), 0, 0);
            u32::from(n)
        } else {
            native(record) + 1
        };
        color(panel, 2, 52, palette(manager, comparison(level, compared)));
    }
}

// The phial, horn notes, shell type and bow trajectory occupy the upper
// line in their respective pages. 56E808 consumes the UTF-8 text
// synchronously, as it does for GU's own stack-local formatted labels.
fn primary_group(ice: bool, value: u32) -> [u8; 11] {
    let mut title = [0; 11];
    title[..3].copy_from_slice((if ice { "冰" } else { "雷" }).as_bytes());
    // At GU's font size two spaces take approximately one digit. Allow
    // the third digit where a skill changes the displayed amount.
    let mut at = 3 + if value >= 100 {
        2
    } else if value >= 10 {
        4
    } else {
        6
    };
    title[3..at].fill(b' ');
    for divisor in [100, 10, 1] {
        if value >= divisor || divisor == 1 {
            title[at] = b'0' + (value / divisor % 10) as u8;
            at += 1;
        }
    }
    title
}

// Preserve the current/compared side of the same GU stat pair as 586574.
// Keep a different element neutral rather than comparing ice against thunder.
unsafe fn primary(panel: u32, record: u32, other: u32, flags: u32) -> (u32, u32) {
    let base = forge::mem::text_addr();
    unsafe {
        let element: Query = transmute(base + 0xdb984);
        let magnitude: Query = transmute(base + 0xdba5c);
        let adjusted: Query = transmute(base + 0xe173c);
        let skill: Query = transmute(base + 0xe1bb0);
        let equipment = word(panel + 184);
        let aggregate = flags & 0x8000 != 0 && equipment != 0;
        let value = if aggregate {
            adjusted(equipment + 4, 19)
        } else {
            magnitude(record, 0)
        };
        let prior = if other != 0 && element(record, 0) == element(other, 0) {
            let peer = word(panel + 188);
            Some(if flags & 0x8000 != 0 && peer != 0 {
                adjusted(peer + 4, 19)
            } else {
                magnitude(other, 0)
            })
        } else {
            None
        };
        let tint = comparison(value, prior);
        if tint == 0 && aggregate && skill(equipment + 4, 19) != 0 {
            (value, 6)
        } else {
            (value, tint)
        }
    }
}

// 57FF24 passes the stored weapon field to 56E704 as a palette index.
// Our one-based SDK R11 would read as 12. Use GU's localized number
// format and index 10 without modifying the row or other equipment.
unsafe fn rarity(panel: u32, item: Entry) {
    if item.rank > 2 || crate::gear::weapon_kind(item.id) != Some(item.kind) {
        return;
    }
    let base = forge::mem::text_addr();
    unsafe {
        let texts = word(base + 0x1899220);
        let manager = word(base + 0x1899458);
        if texts == 0 || manager == 0 {
            return;
        }
        let msg: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(base + 0x55bc4c);
        let format = msg(texts, 9, 508);
        if format == 0 {
            return;
        }
        let draw: unsafe extern "C" fn(u32, u32, u32, u32, u32) -> u32 = transmute(base + 0x56e7b8);
        let palette: unsafe extern "C" fn(u32, u32, u32) -> u32 = transmute(base + 0x560ef0);
        let tint: Widget = transmute(base + 0x56e6fc);
        draw(panel, 17, 4, format, 11);
        tint(panel, 17, 4, palette(manager, 10, 1));
    }
}

#[forge::hook(offset = 0x57f5ac)]
unsafe fn status_line(panel: u32, record: u32, other: u32, arg3: u32, arg4: u32, page: u32) -> u32 {
    unsafe { restore(panel) };
    let result = original!(panel, record, other, arg3, arg4, page);
    if panel == 0 || !matches!(page, 1 | 2 | 5) {
        return result;
    }
    let Some(item) = (unsafe { Entry::read(record) }) else {
        return result;
    };
    if page == 5 {
        unsafe { rarity(panel, item) };
        return result;
    }
    if item.rank > 2 || crate::gear::weapon_kind(item.id) != Some(item.kind) {
        return result;
    }
    let (group, label, number) = match (page, item.kind) {
        (1, 0..=3 | 7..=9 | 11..=14) => (2, 5, 6),
        (2, 4 | 6 | 10) => (4, 25, 26),
        _ => return result,
    };
    let base = forge::mem::text_addr();
    let manager = unsafe { word(base + 0x1899458) };
    if manager == 0 {
        return result;
    }
    unsafe {
        let flags = word(panel + 80);
        let compared = if flags & 0x4000 != 0 { other } else { 0 };
        if flags == 0x8000 && compared == 0 {
            skill_attack(panel, group, item.id, item.rank);
        }
        // Dual blades already have two element rows. Guns use native ammo.
        if matches!(item.kind, 4 | 6 | 11) {
            return result;
        }
        if item.kind == 9 {
            shell_level(panel, record, item, compared, manager);
        }
        let Some(dose) = item.dose() else {
            return result;
        };
        // The hunter's pause view can show the live buildup. Shop and
        // comparison previews must continue to use their own unmodified row.
        let dose = if flags == 0x8000 && word(panel + 184) != 0 {
            crate::gear::status::current(word(word(panel + 184) + 1292), item.id, item.rank)
                .map_or(dose, |status| u32::from(status.amount))
        } else {
            dose
        };
        let show: Widget = transmute(base + 0x56e530);
        let text: Widget = transmute(base + 0x56e808);
        let set: Number = transmute(base + 0x56fde0);
        let palette: Query = transmute(base + 0x560e90);
        let color: Widget = transmute(base + 0x56e6fc);
        let normal = palette(manager, 0);
        if group == 2 && !matches!(item.kind, 8 | 9 | 12 | 14) {
            // Render the one real element in GU's upper dual-attribute row.
            // GU owns the skill-adjusted value, label and comparison colors.
            // A second native element takes precedence over this decoration.
            let element: Query = transmute(base + 0xdb984);
            if element(record, 0) != (if item.ice() { 5 } else { 3 }) || element(record, 1) != 0 {
                return result;
            }
            let draw: ElementRows = transmute(base + 0x586574);
            let upper = [2, 42 | (43 << 16), 44];
            let lower = [2, 38 | (5 << 16), 6];
            draw(panel, record, other, &upper, &lower);
            show(panel, 2, 41, 1);
        } else {
            let (value, tint) = primary(panel, record, compared, flags);
            if value > 999 {
                return result;
            }
            let name = primary_group(item.ice(), value);
            let title = if group == 2 {
                show(panel, 2, 41, 0);
                38
            } else {
                // 4:20 is a container. Put the primary value in its real
                // heading (x=186). Part 24 is at x=274 beside 25 (x=288)
                // and it stays visible when switching back to an ordinary bow.
                show(panel, 4, 20, 1);
                21
            };
            let caption: Widget = transmute(base + 0x56ea08);
            caption(panel, group, title, name.as_ptr() as u32);
            color(panel, group, title, palette(manager, tint));
        }
        let prior = Entry::read(compared)
            .filter(|e| e.kind == item.kind)
            .and_then(Entry::dose);
        show(panel, group, label, 1);
        color(panel, group, label, normal);
        text(panel, group, label, c"毒".as_ptr() as u32);
        show(panel, group, number, 1);
        color(
            panel,
            group,
            number,
            palette(manager, comparison(dose, prior)),
        );
        set(panel, group, number, dose, 0, 0);
        let layout = word(panel + 36);
        PAINTED.with(|slots| {
            // Repainting the right pane repeatedly must not evict a
            // still-visible left pane. Move only the occupied prefix.
            let end = slots
                .iter()
                .position(|s| s.0 == 0 || s.0 == panel)
                .unwrap_or(slots.len() - 1);
            slots[..=end].rotate_right(1);
            slots[0] = (panel, layout, group);
        });
    }
    result
}

// SDK part_motion::track writes the hunter's back socket even for a
// single-part extension on the smith's turntable. Its post-socket callback
// can call GU's 307C8C just for our two models. No shared preview hook.
use mhgu_sdk::equipment::{
    EquipmentManager, EquipmentTarget, InstanceHandle, ParamView,
    effects::{EffectTemplate, PartUpdateContext},
};

unsafe extern "C" fn create(target: EquipmentTarget, _: *const ParamView) -> InstanceHandle {
    usize::from(target.id)
}

unsafe extern "C" fn turntable(handle: InstanceHandle, ctx: *const PartUpdateContext) {
    unsafe {
        let Some(c) = ctx.as_ref() else { return };
        if c.role != 3
            || c.part_slot != 0
            || c.part == 0
            || c.actor == 0
            || c.is_quest
            || handle != usize::from(c.target.id)
        {
            return;
        }
        let part = c.part;
        let field = (part + 5132) as *mut u32;
        let model = word(part + 240);
        if model == 0 || *field == 0 || word(part + 48) != c.actor || word(c.actor + 9120) != part {
            return;
        }
        // On a rapid switch the mesh can still belong to the last selection.
        let path = core::ffi::CStr::from_ptr((model + 8) as *const _).to_bytes();
        let pose: &[f32; 8] = match (super::appearance(c.target.id), path) {
            (16716, br"weapon\frontier\no55\t16716") | (16756, br"weapon\frontier\no55\t16756") => {
                &[0., 90., -36., 0., 38., 20., -17., 0.]
            }
            (16718, br"weapon\frontier\no55\t16718") | (16758, br"weapon\frontier\no55\t16758") => {
                &[-49., 142., -8., 0., 0., 90., -25., 0.]
            }
            _ => return,
        };
        let display: unsafe extern "C" fn(u32) -> u32 =
            transmute(forge::mem::text_addr() + 0x307c8c);
        let saved = core::mem::replace(&mut *field, pose.as_ptr() as u32);
        display(part);
        *field = saved;
    }
}

pub(super) fn install() {
    forge::install_hook!(forge::mem::text_addr(), status_line);
    if let Some(draw) = unsafe {
        mhgu_sdk::service::find_on_game_thread::<DetailDrawV1>(
            c"mhgu::WeaponDetailDrawV1",
            u32::from_le_bytes(*b"WDD1"),
        )
    } {
        let result = unsafe { (draw.register)(extended_attack) };
        forge::log::prelude::info!("[em114-panel] extension detail registration={result}");
    }
    static FX: EffectTemplate = EffectTemplate {
        on_part_update: Some(turntable),
        ..EffectTemplate::new(c"no55:turntable", &[], create)
    };
    if let Some(manager) = EquipmentManager::current() {
        let _ = manager.effects().register_template(&FX);
    }
}
