//! GU 31B37C sums byte weights in u16. Keep one draw per successful carve.
//! The packed PSB uses 100 tickets. Enhanced transfers 10% of the original
//! blue weight from yellow to blue using the equivalent 500-ticket table.
use super::{QUESTS, read, tenrou};

const fn body(rank: usize, enhanced: bool) -> [u32; 10] {
    let items = [
        34893,
        31468,
        31467,
        31469,
        31662,
        31661,
        31465,
        31466,
        [409, 414, 416][rank],
    ];
    let mut weights = [
        [14, 9, 8, 7, 6, 5, 4, 2, 45],
        [18, 12, 10, 9, 8, 7, 6, 4, 26],
        [22, 16, 13, 11, 10, 9, 8, 6, 5],
    ][rank];
    let mut rows = [0xffff; 10];
    let mut i = 0;
    while i < items.len() {
        if enhanced {
            weights[i] *= 5;
        }
        let quantity = if i == 0 { 2 + rank as u32 } else { 1 };
        rows[i] = items[i] << 16 | quantity << 8 | weights[i];
        i += 1;
    }
    if enhanced {
        let transfer = weights[7] / 10;
        rows[1] -= transfer;
        rows[7] += transfer;
    }
    rows
}

static BODY: [[u32; 10]; 3] = [body(0, false), body(1, false), body(2, false)];
static RARE: [[u32; 10]; 3] = [body(0, true), body(1, true), body(2, true)];

// Also called for field pickups. Stop on the first mismatch, including an
// early terminator. Never edit or retain a native PSB pointer.
unsafe fn enhanced_body(rows: u32) -> Option<usize> {
    if rows == 0 || !crate::settings::current() {
        return None;
    }
    let quest = unsafe { read(forge::mem::text_addr() as u32, 0x188ad90) };
    unsafe { tenrou(quest) }?;
    let number = unsafe { read::<u32>(quest, 224) };
    let rank = QUESTS.iter().position(|&id| id == number)?;
    BODY[rank]
        .iter()
        .enumerate()
        .all(|(i, &entry)| unsafe { read::<u32>(rows, i as u32 * 4) == entry })
        .then_some(rank)
}

#[forge::hook(offset = 0x31b37c)]
unsafe fn select(manager: u32, rows: u32, item: u32, quantity: u32) -> u32 {
    let table = if let Some(rank) = unsafe { enhanced_body(rows) } {
        RARE[rank].as_ptr() as u32
    } else {
        rows
    };
    original!(manager, table, item, quantity)
}

pub(super) fn install() {
    forge::install_hook!(forge::mem::text_addr(), select);
}
