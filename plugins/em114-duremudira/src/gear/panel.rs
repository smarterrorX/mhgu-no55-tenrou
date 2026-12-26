//! GU 57F9BC / 57FBC0 pass the projected record to 586398. Reuse only
//! the empty bonus-defense line. GU still owns real defense, ammo, coating,
//! kinsect, phial and the two native rows of a dual-element weapon.
use super::{venom, word};
use core::mem::transmute;

type Widget = unsafe extern "C" fn(u32, u32, u32, u32) -> u32;
type Number = unsafe extern "C" fn(u32, u32, u32, u32, u32, u32) -> u32;

#[forge::hook(offset = 0x586398)]
unsafe fn status_line(
    panel: u32,
    record: u32,
    other: u32,
    group: u32,
    label: u32,
    number: u32,
    sign: u32,
) -> u32 {
    let result = original!(panel, record, other, group, label, number, sign);
    if panel == 0 || record == 0 {
        return result;
    }
    let header = unsafe { word(record + 4) };
    let id = (header >> 16) as u16;
    let Some(kind) = (header as u16 & 31).checked_sub(7) else {
        return result;
    };
    if !matches!(kind, 0..=4 | 6..=10 | 12..=14) || (id != 16700 + kind && id != 16740 + kind) {
        return result;
    }
    let row = if matches!(kind, 4 | 6 | 10) {
        (4, 12, 14, 13)
    } else {
        (2, 30, 32, 31)
    };
    let dose = venom::base(kind, (header as u16 >> 5) & 31);
    if dose == 0 || (group, label, number, sign) != row {
        return result;
    }
    let title = match kind {
        4 | 6 if id < 16720 => c"冰弹+毒",
        4 | 6 => c"雷弹+毒",
        _ => c"毒积蓄",
    };
    unsafe {
        let base = forge::mem::text_addr();
        let defense: unsafe extern "C" fn(u32) -> i32 = transmute(base + 0xdbe74);
        if defense(record) > 0 {
            return result;
        }
        let show: Widget = transmute(base + 0x56e530);
        let text: Widget = transmute(base + 0x56e808);
        let set: Number = transmute(base + 0x56fde0);
        let palette: unsafe extern "C" fn(u32, u32) -> u32 = transmute(base + 0x560e90);
        let color: Widget = transmute(base + 0x56e6fc);
        let manager = word(base + 0x1899458);
        if manager == 0 {
            return result;
        }
        let normal = palette(manager, 0);
        for part in [label, number] {
            show(panel, group, part, 1);
            color(panel, group, part, normal);
        }
        text(panel, group, label, title.as_ptr() as u32);
        set(panel, group, number, dose.into(), 0, 0);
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
    static FX: EffectTemplate = EffectTemplate {
        on_part_update: Some(turntable),
        ..EffectTemplate::new(c"no55:turntable", &[], create)
    };
    if let Some(manager) = EquipmentManager::current() {
        let _ = manager.effects().register_template(&FX);
    }
}
