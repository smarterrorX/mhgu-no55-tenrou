//! Keep the original GU lottery and exactly one RNG draw per carve.
//! 11/250 = 4.4%. One ticket comes from the most common yellow stone.
use super::{read, tenrou};

const fn table(weights: [u8; 7]) -> [u32; 8] {
    let items = [31465, 31466, 31467, 31468, 31469, 31661, 31662];
    let mut rows = [0xffff; 8];
    let mut i = 0;
    while i < weights.len() {
        rows[i] = items[i] << 16 | 1 << 8 | weights[i] as u32;
        i += 1;
    }
    rows
}
const BODY: [u32; 8] = table([8, 4, 22, 30, 16, 10, 10]);
static RARE: [u32; 8] = table([20, 11, 55, 74, 40, 25, 25]);

// 31B37C also selects field items. Check the full sequence in order,
// stopping at the first mismatch, including an early GU terminator.
unsafe fn enhanced_body(rows: u32) -> bool {
    if rows == 0 || !crate::settings::current() {
        return false;
    }
    let quest = unsafe { read(forge::mem::text_addr() as u32, 0x188ad90) };
    unsafe { tenrou(quest) }.is_some()
        && BODY
            .into_iter()
            .enumerate()
            .all(|(i, value)| unsafe { read::<u32>(rows, i as u32 * 4) == value })
}

#[forge::hook(offset = 0x31b37c)]
unsafe fn select(manager: u32, rows: u32, item: u32, quantity: u32) -> u32 {
    let table = if unsafe { enhanced_body(rows) } {
        RARE.as_ptr() as u32
    } else {
        rows
    };
    original!(manager, table, item, quantity)
}

pub(super) fn install() {
    forge::install_hook!(forge::mem::text_addr(), select);
}
