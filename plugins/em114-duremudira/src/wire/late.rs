//! A final cumulative report can follow the GU controller change.
//! This window is private to the direct heir and never transmits a hit.
use super::*;

// One old checkpoint, four fixed seats. Keep only the last amounts,
// not a second copy of the terminal queue or an unbounded packet log.
pub(crate) struct Late {
    base: Record,
    serial: u16,
    old: u8,
    heir: u8,
    roster: u8,
    seats: [Parts; 4],
    initial: Parts,
    extra: Parts,
    elapsed: f32,
    quiet: u8,
    ready: Option<(Record, Parts)>,
}

fn debits(base: Record, current: Record) -> Option<Parts> {
    base.unpaid(current, [0; 7], PartEffect::NORMAL)?;
    let parts: Parts = core::array::from_fn(|i| base.parts[i] - current.parts[i]);
    (parts.into_iter().map(u32::from).sum::<u32>() == base.hp - current.hp).then_some(parts)
}

impl Late {
    // Refuse an ambiguous starting balance. Every old debit and the
    // complete provisional GU queue must exactly match the four proofs.
    pub(super) fn start(
        h: &LocalHits,
        base: Record,
        seq: u16,
        before: Record,
        queue: Parts,
    ) -> Option<Self> {
        let mut seats = [[0; 7]; 4];
        let mut total = [0; 7];
        for (i, seat) in seats.iter_mut().enumerate() {
            if let Some(c) = h.active(i) {
                if c.base != base || c.serial != seq || c.effect != PartEffect::NORMAL {
                    return None;
                }
                *seat = c.amounts;
                add(&mut total, *seat)?;
            }
        }
        let mut initial = debits(base, before)?;
        add(&mut initial, queue)?;
        if total != initial || !valid_cost(total, base) {
            return None;
        }
        Some(Self {
            base,
            serial: seq,
            old: h.from,
            heir: h.slot,
            roster: h.roster,
            seats,
            initial,
            extra: [0; 7],
            elapsed: 0.,
            quiet: 0,
            ready: None,
        })
    }

    fn live(&self) -> u8 {
        self.roster & !(1 << self.old)
    }

    pub(super) fn advance(
        mut self,
        role: (Option<u8>, bool),
        live: u8,
        native: Record,
        dt: f32,
    ) -> Option<Self> {
        if role != (Some(self.heir), true)
            || live != self.live()
            || self.ready.is_some()
            || !(0.0..=HIT_LIFE).contains(&dt)
        {
            return None;
        }
        self.elapsed += dt;
        if self.elapsed > HIT_LIFE {
            return None;
        }
        // Let at least two subsequent native collision passes settle. All
        // new debits on the same part count against a late increase, even
        // if the sender is unknown. Never infer a balance across a break.
        if self.extra != [0; 7] && dt > 0. {
            self.quiet = self.quiet.saturating_add(1);
            let spent = debits(self.base, native)?;
            if self.quiet >= 3 {
                let mut due = [0; 7];
                for (i, p) in due.iter_mut().enumerate() {
                    let paid = spent[i].checked_sub(self.initial[i])?;
                    *p = self.extra[i].saturating_sub(paid);
                }
                if valid_cost(due, native) {
                    self.ready = Some((native, due));
                }
            }
        }
        Some(self)
    }
}

impl PartStream {
    // A currently owned actor must have exactly one absent former owner.
    // The peer layer checks spawn, quest, weapon and source independently.
    pub fn late_owner(&self, heir: u8, live: u8, roster: u8) -> Option<u8> {
        let t = self.late.as_ref()?;
        (t.heir == heir && t.roster == roster && t.live() == live && t.ready.is_none())
            .then_some(t.old)
    }

    pub fn observe_late(&mut self, peer: u8, route: u32, shot: Shot) -> bool {
        let maximum = self.maximum();
        let Some(t) = &mut self.late else {
            return false;
        };
        if peer >= 4
            || peer == t.heir
            || t.live() & (1 << peer) == 0
            || t.ready.is_some()
            || route as u8 != (peer << 6 | t.old << 4 | t.roster)
            || shot.serial != t.serial
            || shot != Shot::new(t.base, maximum, t.serial, route, shot.damage)
        {
            return false;
        }
        let Some((next, PartEffect::NORMAL)) = PartEffect::unpack(shot.damage) else {
            return false;
        };
        let prior = t.seats[peer as usize];
        if prior == [0; 7] || next == prior || !valid_cost(next, t.base) {
            return false;
        }
        let mut delta = t.extra;
        for i in 0..7 {
            let Some(n) = next[i]
                .checked_sub(prior[i])
                .and_then(|n| delta[i].checked_add(n))
            else {
                return false;
            };
            delta[i] = n;
        }
        let mut total = t.initial;
        if add(&mut total, delta).is_none() || !valid_cost(total, t.base) {
            return false;
        }
        t.seats[peer as usize] = next;
        t.extra = delta;
        t.quiet = 0;
        true
    }

    pub(super) fn late_hits(&mut self) -> Option<(u8, Record, Parts, PartEffect)> {
        let t = self.late.take_if(|t| t.ready.is_some())?;
        let (before, amounts) = t.ready?;
        Some((t.heir, before, amounts, PartEffect::NORMAL))
    }
}
