//! Native part resets and visible breaks are separate events. Collapse
//! simultaneous resets into one interrupt on the same controller action.
use crate::brain;

pub(super) const PARTS: u8 = 7;
pub(super) const GROUND: u16 = 61;
pub(super) type Origin = (u8, u16);

pub(super) fn mask(rows: &[(u8, u8, u8)], count: impl Fn(u8) -> u8) -> u16 {
    let mut bits = 0;
    for &(part, threshold, bit) in rows {
        if count(part) >= threshold {
            bits |= 1 << bit;
        }
    }
    bits
}

pub(super) fn origin(slot: u8, seed: u16, phase: u8, (hp, maximum): (u32, u32)) -> Option<Origin> {
    if !brain::valid(slot) || brain::protected(slot) || slot == brain::HOME_JUMP {
        return None;
    }
    // A phase change can become due between the hit and the next think.
    // Preserve its priority even before the first protected GU slot enters.
    if hp == 0 || maximum == 0 || phase > 2 {
        return None;
    }
    let threshold = u64::from(2 - phase) * u64::from(maximum);
    (3 * u64::from(hp) > threshold).then_some((slot, seed))
}

#[derive(Default)]
pub(super) struct Queue {
    pending: Option<Origin>,
    permit: Option<Origin>,
}

impl Queue {
    pub(super) fn crossed(&mut self, part: u8, action: Option<Origin>) {
        if part < PARTS {
            self.pending = action;
        }
    }

    pub(super) fn offer(&mut self, current: Option<Origin>) -> bool {
        self.permit = self.pending.take().filter(|&from| Some(from) == current);
        self.permit.is_some()
    }

    pub(super) fn take(&mut self, current: Option<Origin>) -> bool {
        let permit = self.permit.take();
        permit.is_some() && permit == current
    }
}
