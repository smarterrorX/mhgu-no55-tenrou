//! The two No.55 REM lanes, selected by GU on successful quest results.
//! Freeze row indices once per departure. GU still writes the result slots,
//! owns the reward screen, transfers to the item box and saves the character.
use super::{QUESTS, read, tenrou};
use mhgu_sdk::{service::on_game_thread, sync::Shared};

const EXTRA: [[u32; 4]; 3] = [[40, 52, 6, 2], [25, 55, 15, 5], [10, 50, 30, 10]];
const NATIVE: [[u32; 5]; 3] = [
    [20, 35, 30, 12, 3],
    [10, 24, 36, 22, 8],
    [5, 15, 30, 32, 18],
];
const WEIGHTS: [u32; 7] = [24, 20, 16, 14, 12, 10, 4];

// Index 0 is guaranteed. Index 8 substitutes the larger iron stack, never
// a second iron drop. All other drops come from distinct, existing REM rows.
#[derive(Clone, Copy)]
struct Lane {
    index: [u8; 5],
    len: usize,
}

fn pick(weights: &mut [u32], draw: &mut impl FnMut(u32) -> u32) -> usize {
    let mut roll = draw(weights.iter().sum());
    for (idx, weight) in weights.iter_mut().enumerate() {
        if roll < *weight {
            *weight = 0;
            return idx;
        }
        roll -= *weight;
    }
    unreachable!()
}

fn choose(rank: usize, mut draw: impl FnMut(u32) -> u32) -> [Lane; 2] {
    let mut picks = [Lane {
        index: [0; 5],
        len: 1,
    }; 2];
    let mut fz_counts = EXTRA[rank];
    let mut gu_counts = NATIVE[rank];
    let fz = pick(&mut fz_counts, &mut draw);
    let gu = pick(&mut gu_counts, &mut draw);
    if fz > 0 && draw(100) < [25, 40, 50][rank] {
        picks[0].index[0] = 8;
    }
    for (lane, count, mut weights) in [(0, fz, WEIGHTS), (1, gu, [1, 1, 1, 1, 0, 0, 0])] {
        for _ in 0..count {
            let at = picks[lane].len;
            picks[lane].index[at] = 1 + pick(&mut weights, &mut draw) as u8;
            picks[lane].len += 1;
        }
    }
    picks
}

static ROLLS: Shared<Option<(usize, [Lane; 2])>> = Shared::new(None);

pub(super) fn reset() {
    ROLLS.with(|table| *table = None);
}

// 39C8F4 / 37CFF0 decode each row as [weight, quantity, item-lo, item-hi].
// Check both complete resources including the end sentinels. A different
// mod, incomplete overlay or older bundle must retain its own lottery.
const fn row(item: u32, n: u32, weight: u32) -> u32 {
    item << 16 | n << 8 | weight
}

unsafe fn lane_ptr(links: u32, slot: u32, expected: &[u32]) -> Option<u32> {
    unsafe {
        let resource = read::<u32>(links, 36 + 4 * slot);
        if resource == 0 || read::<u32>(resource, 100) != 1 {
            return None;
        }
        let table = read::<u32>(resource, 108);
        if table == 0
            || read::<u64>(table, 4) != 1
            || read::<u64>(table, 12) != expected.len() as u64
        {
            return None;
        }
        let rows = table + 20;
        for (i, value) in expected.iter().enumerate() {
            if read::<u32>(rows, i as u32 * 4) != *value {
                return None;
            }
        }
        (read::<u32>(rows, expected.len() as u32 * 4) == 255).then_some(rows)
    }
}

unsafe fn context(rows: u32) -> Option<(usize, usize, u32)> {
    let base = forge::mem::text_addr();
    unsafe {
        let quest = read::<u32>(base, 0x188ad90);
        tenrou(quest)?;
        // GU 388D5C calls 3A5ED0(2, 1). The normal clear states and the
        // later 8/9 states all require a zero result byte. Also verify the
        // slay objective: never reinterpret a failure or a different target.
        if !matches!(read::<u8>(quest, 80), 3 | 4 | 8 | 9)
            || read::<u8>(quest, 90) != 0
            || read::<u32>(quest, 236) & 0x60 != 0x20
            || read::<u16>(quest, 240) != 114
        {
            return None;
        }
        let id = read::<u32>(quest, 224);
        let rank = QUESTS.iter().position(|&n| n == id)?;
        let links = read::<u32>(quest, 172);
        let scene = read::<u32>(base, 0x188ca48);
        if links == 0 || scene == 0 {
            return None;
        }
        let first = lane_ptr(
            links,
            0,
            &[
                row(34893, 15, 1),
                row(31468, 1, 23),
                row(31467, 1, 19),
                row(31469, 1, 16),
                row(31662, 1, 14),
                row(31661, 1, 12),
                row(31465, 1, 10),
                row(31466, 1, 4),
                row(34893, 18 + rank as u32, 1),
            ],
        )?;
        let ids = [
            [409, 408, 413, 418, 442],
            [415, 414, 418, 442, 443],
            [417, 415, 416, 419, 444],
        ][rank];
        let second = lane_ptr(
            links,
            1,
            &ids.map(|item| {
                let n = if item == ids[0] {
                    5
                } else if item < 418 {
                    2 + rank as u32
                } else {
                    [1, 2, 2][rank]
                };
                row(item, n, 20)
            }),
        )?;
        (rows == first || rows == second).then_some((rank, usize::from(rows == second), scene))
    }
}

// 381D30 and the inlined second-lane caller both prepare eight empty cells.
// Count is the ordinary luck-dependent draw count, not vector capacity.
#[forge::hook(offset = 0x38211c)]
unsafe fn select(out: u32, offset: u32, rows: u32, count: u32, guaranteed: u32) -> u32 {
    if offset != 0
        || guaranteed != 1
        || !(1..=8).contains(&count)
        || out == 0
        || rows == 0
        || !on_game_thread()
    {
        return original!(out, offset, rows, count, guaranteed);
    }
    let Some((rank, lane, scene)) = (unsafe { context(rows) }) else {
        return original!(out, offset, rows, count, guaranteed);
    };
    let dest = unsafe { read::<u32>(out, 0) };
    if dest == 0
        || unsafe { read::<u32>(out, 4) } != 8
        || (0..8).any(|i| unsafe { read::<u32>(dest, i * 4) } != 0)
    {
        return original!(out, offset, rows, count, guaranteed);
    }
    // Never call a native function or a previously registered detour under
    // our lock. Only the first view uses the game's existing random stream.
    let (source, lanes) = ROLLS.with(|cached| *cached).unwrap_or_else(|| {
        let rng: unsafe extern "C" fn(u32) -> u32 =
            unsafe { core::mem::transmute(forge::mem::text_addr() + 0x3f8344) };
        let mut fallback = false;
        let picks = choose(rank, |total| {
            // GU 3F8344 returns an unsigned 16-bit value. Reject only its
            // incomplete tail, with a finite bound even if a provider stalls.
            let limit = 65536 - 65536 % total;
            for _ in 0..3 {
                let value = unsafe { rng(scene) };
                if value < limit {
                    return value % total;
                }
            }
            let value = unsafe { rng(scene) };
            fallback |= value >= limit;
            value % total
        });
        let cached = ROLLS.with(|cell| *cell.get_or_insert((rank, picks)));
        forge::log::prelude::info!(
            "[em114-rewards] quest={} first={:?} second={:?} tail_fallback={fallback}",
            QUESTS[rank],
            &picks[0].index[..picks[0].len],
            &picks[1].index[..picks[1].len]
        );
        cached
    });
    if source != rank {
        return original!(out, offset, rows, count, guaranteed);
    }
    let choice = lanes[lane];
    for i in 0..choice.len {
        let at = rows + 4 * u32::from(choice.index[i]);
        // Ask GU to emit its own guaranteed first row of the selected suffix.
        original!(out, i as u32, at, 1, 1);
    }
    choice.len as u32
}

pub(super) fn install() {
    forge::install_hook!(forge::mem::text_addr(), select);
}
