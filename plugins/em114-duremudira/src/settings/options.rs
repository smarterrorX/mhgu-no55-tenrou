//! GU 1.4 cUIOOptionWindowForGame. The stock list has 27 rows, eight per
//! page. Extend that window only. Other mods can still use the base window.
use super::{NEXT, Relaxed};
use core::ffi::c_char;

const TABLE: u32 = 0x1772c88;
const UPDATE: u32 = 0x5e7000;
const DESCRIBE: u32 = 0x5e7558;
const VALUE: u32 = 0x5e7d34;
const DRAW: u32 = 0x5e87d0;
const EXTRA: (u32, u32) = (3, 3);
const EDIT: u32 = 2;

macro_rules! gu {
    ($offset:expr, $signature:ty) => {
        core::mem::transmute::<u32, $signature>(forge::mem::text_addr() + $offset)
    };
}

pub fn install() {
    let base = forge::mem::text_addr();
    let table = base + TABLE;
    let methods = [
        (76, UPDATE, update as *const ()),
        (96, 0x5e7534, count as *const ()),
        (104, DESCRIBE, describe as *const ()),
        (108, VALUE, value as *const ()),
        (144, DRAW, draw as *const ()),
    ];
    // Writable data, initialized once on the game thread. Check the entire
    // interface before changing any slot. Do not overwrite another extension.
    unsafe {
        if methods.iter().any(|&(offset, original, _)| {
            ((table + offset) as *const u32).read() != base + original
        }) {
            forge::log::prelude::warn!("[em114-menu] incompatible GU options table");
            return;
        }
        for (offset, _, callback) in methods {
            ((table + offset) as *mut u32).write(callback as u32);
        }
    }
    forge::log::prelude::info!("[em114-menu] GU options 4/4");
}

extern "C" fn count(_: u32) -> u32 {
    28
}

unsafe fn selected(panel: u32) -> bool {
    unsafe {
        let page = *((panel + 92) as *const u16);
        let row = *((panel + 89) as *const u8);
        (page as u32, row as u32) == EXTRA
    }
}

// GU 5E635C reads an 80-byte type-8 option with explicit labels.
unsafe extern "C" fn describe(panel: u32, out: *mut [u32; 20], page: u32, row: u32) {
    if (page, row) != EXTRA {
        return unsafe {
            gu!(DESCRIBE, extern "C" fn(u32, *mut [u32; 20], u32, u32))(panel, out, page, row)
        };
    }
    let mut item = [0; 20];
    item[..7].copy_from_slice(&[
        c"极傲皇冰龙模式".as_ptr() as u32,
        8,
        1,
        0x30001,
        c"原表".as_ptr() as u32,
        c"加强".as_ptr() as u32,
        c"经典".as_ptr() as u32,
    ]);
    unsafe { out.write(item) };
}

unsafe extern "C" fn value(panel: u32, page: u32, row: u32) -> u32 {
    unsafe {
        if (page, row) != EXTRA {
            return gu!(VALUE, extern "C" fn(u32, u32, u32) -> u32)(panel, page, row);
        }
        if selected(panel) && *((panel + 116) as *const u32) == EDIT {
            return *((panel + 124) as *const u32) % 3;
        }
    }
    NEXT.load(Relaxed) as u32
}

unsafe extern "C" fn draw(panel: u32) {
    unsafe {
        if !selected(panel) {
            return gu!(DRAW, extern "C" fn(u32))(panel);
        }
        gu!(0x5e635c, extern "C" fn(u32))(panel);
        gu!(
            0x65e5bc,
            extern "C" fn(u32, u32, u32, u32, u32, u32, *const c_char) -> u32
        )(
            4,
            0,
            1,
            14,
            0,
            1,
            c"默认经典，前方久攻会触发快拍回旋。加强附坏毒与连招。\r\n下次出发生效，本次任务不变。"
                .as_ptr(),
        );
    }
}

// GU owns navigation and entering edit mode. 5E60C4 copies the selected
// value to +124. Preview in that field and commit only on confirmation.
unsafe extern "C" fn update(panel: u32) {
    unsafe {
        let state = (panel + 116) as *mut u32;
        if *((panel + 24) as *const u8) == 0
            || *((panel + 133) as *const u8) != 0
            || *state != EDIT
            || !selected(panel)
        {
            return gu!(UPDATE, extern "C" fn(u32))(panel);
        }
        let pad = *((forge::mem::text_addr() + 0x188c670) as *const u32);
        if pad == 0 {
            return;
        }
        let keys = *((pad + 0x6bfc) as *const u32);
        let preview = (panel + 124) as *mut u32;
        let sound = if keys & 0x6000 != 0 {
            let accept = keys & 0x4000 == 0;
            if accept {
                let mode = (*preview % 3) as u8;
                NEXT.store(mode, Relaxed);
                let enabled = mode == super::ENHANCED;
                let classic = mode == super::CLASSIC;
                forge::log::prelude::info!(
                    "[em114-menu] next enhanced={enabled} classic={classic}"
                );
            }
            gu!(0x54ecc0, extern "C" fn(u32, u32))(panel + 76, 0);
            *state = 1;
            if accept { 1 } else { 2 }
        } else if matches!(keys & 0xa0, 0x20 | 0x80) {
            *preview = (*preview % 3 + if keys & 0x20 != 0 { 1 } else { 2 }) % 3;
            4
        } else {
            return;
        };
        gu!(0x54f260, extern "C" fn(u32, u32))(0, sound);
        draw(panel);
    }
}
