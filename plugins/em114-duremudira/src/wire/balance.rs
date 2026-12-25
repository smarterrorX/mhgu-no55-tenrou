//! A final, bounded reconciliation after the native queue and the fast
//! receipt path have both drained. One running sum per seat and part.
//! A live session never authorizes a hit. Only a single missing authority,
//! one previous agreement and another agreement by *every* survivor can.
use super::{PartEffect, Parts, Record, Shot, add};

const FULL: Parts = [1500, 2000, 1200, 1200, 1200, 1200, 2000];
const QUIET: f32 = 32.;
const TIMEOUT: f32 = 180.;
const CAP: u32 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    pub slot: u8,
    pub owner: u8,
    pub live: u8,
    pub maximum: u32,
    pub spawn: u32,
}

impl Group {
    fn route(self, peer: u8) -> u32 {
        self.spawn | u32::from((peer << 6) | (self.owner << 4) | self.live)
    }

    fn consistent(self) -> bool {
        self.slot < 4
            && self.owner < 4
            && self.live < 16
            && self.live & (1 << self.slot) != 0
            && self.live & (1 << self.owner) != 0
            && self.maximum > 0
            && self.maximum <= i32::MAX as u32
            && self.spawn & 255 == 0
    }

    fn key(self) -> Record {
        Record {
            hp: self.maximum,
            stagger: [0; 7],
            parts: FULL,
            // Native sever durability is independent of the seven flinch slots.
            cut: 2400,
        }
    }
}

#[derive(Clone, Copy)]
struct Anchor {
    body: Record,
    totals: Parts,
}

fn sum(v: Parts) -> u32 {
    v.into_iter().map(u32::from).sum()
}

// One part reset loses the overrun in GU. HP still includes it. Derive
// that debit by conservation only when every other slot is exact.
impl Anchor {
    fn residual(self, next: Anchor) -> Option<Parts> {
        let base = self.body;
        let body = next.body;
        if base.cut != body.cut {
            return None;
        }
        let mut spent = base.hp.checked_sub(body.hp)?;
        let mut due = [0; 7];
        let mut reset = None;
        for i in 0..7 {
            let hits = next.totals[i].checked_sub(self.totals[i])?;
            match body.stagger[i].checked_sub(base.stagger[i])? {
                0 => {
                    let debit = base.parts[i].checked_sub(body.parts[i])?;
                    spent = spent.checked_sub(u32::from(debit))?;
                    due[i] = hits.checked_sub(debit)?;
                }
                1 if reset.is_none() => reset = Some((i, hits)),
                _ => return None,
            }
        }
        if let Some((i, hits)) = reset {
            let minimum = base.parts[i] + FULL[i].checked_sub(body.parts[i])?;
            let debit = u16::try_from(spent).ok()?;
            if debit < minimum || debit - minimum >= CAP as u16 {
                return None;
            }
            due[i] = hits.checked_sub(debit)?;
        } else if spent != 0 {
            return None;
        }
        // A real threshold crossing is deliberately left to GU's native pass.
        // Never force a death, a second break or an unexplained negative debit.
        let amount = sum(due);
        ((1..=CAP).contains(&amount)
            && amount < body.hp
            && (0..7).all(|i| due[i] < body.parts[i] + FULL[i]))
        .then_some(due)
    }
}

#[derive(Default)]
pub struct Balance {
    group: Option<Group>,
    seats: [Parts; 4],
    serial: [u16; 4],
    trusted: u8,
    disabled: bool,
    last: Option<Anchor>,
    age: f32,
    absent: f32,
    clock: f32,
    repeat: bool,
    dirty: bool,
    close: Option<Closing>,
    ready: Option<(u8, Record, Parts)>,
}
struct Closing {
    time: f32,
    still: f32,
    body: Record,
    seen: u8,
}
impl Balance {
    pub fn checkpoint(&self) -> (u8, bool, u32, u32, [u16; 4]) {
        (
            self.trusted,
            self.disabled,
            self.last.map_or(0, |v| v.body.hp),
            self.age as u32,
            self.serial,
        )
    }

    fn stop(&mut self) {
        self.disabled = true;
        self.ready = None;
        self.close = None;
    }
    pub fn note(&mut self, slot: u8, part: u8, value: u32, effect: Option<PartEffect>) {
        if self.disabled {
            return;
        }
        let Some(g) = self.group else {
            self.stop();
            return;
        };
        if slot != g.slot
            || part >= 7
            || !(1..=CAP).contains(&value)
            || effect != Some(PartEffect::NORMAL)
        {
            self.stop();
            return;
        }
        let p = &mut self.seats[slot as usize][part as usize];
        let Some(v) = p.checked_add(value as u16) else {
            self.stop();
            return;
        };
        *p = v;
        self.dirty = true;
        if let Some(c) = &mut self.close {
            c.still = 0.;
        }
    }

    pub fn receive(&mut self, peer: u8, live: u8, sealed: bool, shot: Shot) -> bool {
        let Some(g) = self.group else {
            return false;
        };
        if self.disabled
            || peer >= 4
            || g.slot == peer
            || g.live != live
            || live & (1 << peer) == 0
            || sealed != self.close.is_some()
        {
            return false;
        }
        let i = peer as usize;
        let previous = self.serial[i];
        if shot.serial == 0
            || shot.serial <= previous
            || shot
                != Shot::new(
                    self.close.as_ref().map_or(g.key(), |c| c.body),
                    g.maximum,
                    shot.serial,
                    g.route(peer),
                    shot.damage,
                )
        {
            return false;
        }
        let prior = self.seats[i];
        let changed = prior != shot.damage;
        if sum(shot.damage) >= g.maximum
            || (0..7).any(|j| prior[j] > shot.damage[j])
            || (previous != 0 && sum(shot.damage) - sum(prior) > 4 * CAP)
        {
            return false;
        }
        self.serial[i] = shot.serial;
        self.seats[i] = shot.damage;
        self.trusted |= 1 << peer;
        if let Some(c) = &mut self.close {
            if changed {
                c.still = 0.;
            }
            c.seen |= 1 << peer;
        }
        true
    }

    fn total(&self) -> Option<Parts> {
        let mut total = [0; 7];
        for seat in self.seats {
            add(&mut total, seat)?;
        }
        Some(total)
    }

    // The LDN roster usually drops the departed peer before GU picks
    // its successor. Tolerate this order for a bounded, unchanged group.
    pub fn tick(&mut self, g: Group, body: Record, dt: f32) -> Option<(bool, Shot)> {
        if self.disabled {
            return None;
        }
        // During spawn, hpscale briefly publishes the scaled, truncated
        // E6 before GU restores the quest values. Never use that record
        // as an anchor. Once any damage is known, fail closed as usual.
        if (0.0..=12.).contains(&dt)
            && self.group.is_none_or(|old| old == g)
            && body.hp == g.maximum
            && body != g.key()
            && self.close.is_none()
            && self.total() == Some([0; 7])
            && self.last.is_none_or(|a| a.body == g.key())
        {
            return None;
        }
        if !(0.0..=12.).contains(&dt) || !body.valid(g.maximum) {
            self.stop();
            return None;
        }
        if let Some(old) = self.group {
            if old != g {
                if old.slot != g.slot
                    || old.maximum != g.maximum
                    || old.spawn != g.spawn
                    || self.close.is_some()
                {
                    self.stop();
                    return None;
                }
                if body.hp == g.maximum && self.total() == Some([0; 7]) {
                    *self = Self::default();
                } else if g.live == old.live & !(1 << old.owner) && self.absent + dt <= 24. {
                    self.absent += dt;
                    if old.owner == g.owner {
                        return None;
                    }
                    if !g.consistent()
                        || self.last.is_none()
                        || self.age + self.absent > 90.
                        || self.trusted & old.live != old.live
                    {
                        self.stop();
                        return None;
                    }
                    self.group = Some(g);
                    self.absent = 0.;
                    self.close = Some(Closing {
                        time: 0.,
                        still: 0.,
                        body,
                        seen: 1 << g.slot,
                    });
                    self.clock = 100.;
                } else {
                    self.stop();
                    return None;
                }
            } else if self.absent > 0. {
                self.stop();
                return None;
            }
        }
        if self.group.is_none() {
            if !g.consistent() || g.live.count_ones() < 2 || body.hp != g.maximum {
                return None;
            }
            self.group = Some(g);
            self.trusted = 1 << g.slot;
            self.dirty = true;
            self.clock = 100.;
            self.last = Some(Anchor {
                body,
                totals: [0; 7],
            });
        }
        let Some(totals) = self.total() else {
            self.stop();
            return None;
        };
        let point = Anchor { body, totals };
        if let Some(c) = &mut self.close {
            c.time += dt;
            if body != c.body {
                c.body = body;
                c.seen = 1 << g.slot;
                c.still = 0.;
            } else {
                c.still += dt;
            }
            if c.time > TIMEOUT {
                self.stop();
                return None;
            }
            if g.owner == g.slot && c.still >= QUIET && c.seen == g.live {
                // The previous queue can still drain for 24 frames. Wait
                // through that entire window even on a quiet creator.
                if let Some(due) = self.last?.residual(point)
                    && sum(due).checked_add(g.maximum - body.hp) == Some(sum(totals))
                {
                    self.ready = Some((g.slot, body, due));
                    self.disabled = true;
                    return None;
                }
            }
        } else if self.trusted & g.live == g.live && sum(totals) == g.maximum - body.hp {
            self.last = Some(point);
            self.age = 0.;
        } else {
            self.age += dt;
        }
        self.clock += dt;
        let closing = self.close.is_some();
        // One aggregate for a frame, never one per pellet. During recovery
        // the survivors also sign off on the exact HP and all seven parts.
        let send = if closing {
            g.slot != g.owner && self.clock >= 12.
        } else if self.dirty {
            g.slot == g.owner || self.clock >= 5.
        } else {
            self.repeat && self.clock >= 16.
        };
        if !send {
            return None;
        }
        self.repeat = self.dirty;
        self.dirty = false;
        self.clock = 0.;
        let i = g.slot as usize;
        let Some(seq) = self.serial[i].checked_add(1) else {
            self.stop();
            return None;
        };
        self.serial[i] = seq;
        Some((
            closing,
            Shot::new(
                if closing { body } else { g.key() },
                g.maximum,
                seq,
                g.route(g.slot),
                self.seats[i],
            ),
        ))
    }

    pub fn take(&mut self) -> Option<(u8, Record, Parts, PartEffect)> {
        self.ready
            .take()
            .map(|(slot, state, due)| (slot, state, due, PartEffect::NORMAL))
    }
}
#[cfg(test)]
#[path = "balance_tests.rs"]
mod tests;
