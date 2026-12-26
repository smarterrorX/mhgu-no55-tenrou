//! A final, bounded reconciliation after the native queue and the fast
//! receipt path have both drained. One running sum per seat and part.
//! A live session never authorizes a hit. Only a single missing authority,
//! one previous agreement and another agreement by *every* survivor can.
use super::{PartEffect, Parts, Record, Shot, add};

const FULL: Parts = [1500, 2000, 1200, 1200, 1200, 1200, 2000];
const QUIET: f32 = 32.;
const TIMEOUT: f32 = 180.;
const SEAL_INTERVAL: f32 = 12.;
// An actual HP debit near the deadline can leave the survivors less
// than one round trip to agree on the new parts. Allow four broadcasts
// and the full quiet period. Neither repeated proofs nor continuous
// attacks may move the deadline past TIMEOUT + DRAIN.
const DRAIN: f32 = 4. * SEAL_INTERVAL + QUIET;
const CAP: u32 = 2000;
// DHF5 only. HP always has one spare bit. SINGLE is available only
// below 2^30. Neither bit ever reaches the native HP field.
const POST: u32 = 1 << 31;
const SINGLE: u32 = 1 << 30;
const OWNER_WAIT: f32 = 24.;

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
fn debits(base: Record, body: Record) -> Option<Parts> {
    if base.cut != body.cut {
        return None;
    }
    let mut spent = base.hp.checked_sub(body.hp)?;
    let mut paid = [0; 7];
    let mut reset = None;
    for i in 0..7 {
        match body.stagger[i].checked_sub(base.stagger[i])? {
            0 => {
                let debit = base.parts[i].checked_sub(body.parts[i])?;
                spent = spent.checked_sub(u32::from(debit))?;
                paid[i] = debit;
            }
            1 if reset.is_none() => reset = Some(i),
            _ => return None,
        }
    }
    if let Some(i) = reset {
        let minimum = base.parts[i] + FULL[i].checked_sub(body.parts[i])?;
        let debit = u16::try_from(spent).ok()?;
        if debit < minimum || debit - minimum >= CAP as u16 {
            return None;
        }
        paid[i] = debit;
    } else if spent != 0 {
        return None;
    }
    Some(paid)
}

impl Anchor {
    fn residual(self, next: Anchor) -> Option<Parts> {
        let body = next.body;
        let paid = debits(self.body, body)?;
        let mut due = [0; 7];
        for i in 0..7 {
            let hits = next.totals[i].checked_sub(self.totals[i])?;
            due[i] = hits.checked_sub(paid[i])?;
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
    absent: Option<f32>,
    // None before any old hit or once the last one has matured. A
    // negative sample waits for the next observed frame boundary.
    old_age: Option<f32>,
    first_arrow: bool,
    clock: f32,
    repeat: bool,
    dirty: bool,
    close: Option<Closing>,
    ready: Option<(u8, Record, Parts)>,
    report: Option<Report>,
}
type Report = (&'static str, f32, f32, u8, f32, Parts);
struct Closing {
    time: f32,
    deadline: f32,
    still: f32,
    body: Record,
    seen: u8,
    inherited: Record,
    prior: [Parts; 4],
    advanced: u8,
    reserved: Parts,
    held: Parts,
    fixed: u8,
    refreshed: bool,
    offered: bool,
    // First full-health message and whether its immediate repeat was sent.
    retry: Option<(Shot, bool)>,
    initial_agreed: bool,
    // Shooter: body at its one post-transfer shot. Heir: previous native body.
    previous: Option<Record>,
    confirmed: u8,
}

// One slot, one whole positive contact, a full initial roster and
// a single actual debit. Do not infer causality from equal sums alone.
fn isolated_debit(before: Record, after: Record, prior: Parts, current: Parts) -> bool {
    if before.cut != 2400
        || after.cut != 2400
        || before.stagger != [0; 7]
        || after.stagger != [0; 7]
        || !(1..=CAP).contains(&sum(prior))
    {
        return false;
    }
    let Some(i) = prior.iter().position(|&n| n != 0) else {
        return false;
    };
    let old = sum(prior);
    let delta = sum(current).saturating_sub(old);
    if before.parts[i] != FULL[i]
        || u32::from(prior[i]) != old
        || delta <= old
        || delta > CAP
        || u32::from(current[i]) != delta + old
        || delta + old >= u32::from(FULL[i])
    {
        return false;
    }
    let Some(paid) = debits(before, after) else {
        return false;
    };
    sum(paid) == delta && u32::from(paid[i]) == delta
}
impl Closing {
    // Reuse the existing checked record format. A sealed post report
    // attests the same old cumulative and the preceding native body.
    fn origin(&self, g: Group, peer: u8, seq: u16, current: Parts) -> Option<u32> {
        let source = self.previous?;
        let old = self.prior[peer as usize];
        if g.maximum >= SINGLE
            || self.inherited != g.key()
            || !isolated_debit(source, self.body, old, current)
        {
            return None;
        }
        Some(Shot::new(source, g.maximum, seq, g.route(peer), old).check)
    }
    fn separate(
        &self,
        peer: usize,
        slot: usize,
        seats: &[Parts; 4],
        fresh: u16,
        paid: u16,
    ) -> bool {
        self.initial_agreed
            && self.confirmed & (1 << peer) != 0
            && self.reserved == [0; 7]
            && self.prior[peer][slot] > 0
            && paid == fresh
            && fresh > self.prior[peer][slot]
            && (0..4).all(|who| who == peer || (self.prior[who] == [0; 7] && seats[who][slot] == 0))
    }

    // A fast or late receipt is only queued, not yet paid. It needs its
    // own subsequent native debit. Never spend an earlier change twice.
    fn reserve(&mut self, before: Record, damage: Parts) -> Option<()> {
        let paid = debits(self.inherited, before)?;
        for i in 0..7 {
            if self.reserved[i] > paid[i] {
                return None;
            }
            if damage[i] > 0 {
                self.reserved[i] = paid[i].checked_add(damage[i])?;
            }
        }
        self.still = 0.;
        Some(())
    }

    // Do not turn a slow or rejected *new* shot into a debit owed by the
    // departed controller. If the first seal already includes new damage,
    // the last trusted pre-transfer total is a conservative lower bound.
    fn eligible(&mut self, seats: &[Parts; 4], mut due: Parts) -> Result<Parts, &'static str> {
        self.held = [0; 7];
        if self.advanced == 0 && self.reserved == [0; 7] {
            return Ok(due);
        }
        let mut paid = debits(self.inherited, self.body).ok_or("debit")?;
        for (p, booked) in paid.iter_mut().zip(self.reserved) {
            *p = p.checked_sub(booked).ok_or("unpaid-fast")?;
        }
        // A delayed native payment of an old arrow can match the exact
        // amount of an in-flight new one. A slot total cannot identify
        // that arrow, even when all survivors agree on it.
        for (peer, (prior, current)) in self.prior.iter().zip(seats).enumerate() {
            for i in 0..7 {
                let fresh = current[i].checked_sub(prior[i]).ok_or("debit")?;
                if fresh > 0
                    && due[i] > 0
                    && !(due[i] == prior[i] && self.separate(peer, i, seats, fresh, paid[i]))
                {
                    self.held[i] = core::mem::take(&mut due[i]);
                }
                paid[i] = paid[i].checked_sub(fresh).ok_or("unpaid-new")?;
            }
        }
        if due == [0; 7] {
            Err("same-part")
        } else {
            Ok(due)
        }
    }
}
impl Balance {
    pub fn native_kind(
        kind: u16,
        id: u16,
        actor_kind: Option<u8>,
        registered: Option<u16>,
    ) -> bool {
        matches!(kind, 0..=4 | 6..=14)
            && actor_kind.map(u16::from) == Some(kind)
            && id != 0
            && (id <= 255 || registered == Some(kind))
    }

    pub fn has_credit(shot: Shot) -> bool {
        shot.damage != [0; 7]
    }

    pub fn unsupported(&mut self) {
        if !self.disabled {
            self.stop("weapon");
        }
    }

    pub fn fast(&mut self, before: Record, damage: Parts, accepted: Option<PartEffect>) {
        if self.disabled {
            return;
        }
        if accepted != Some(PartEffect::NORMAL)
            || !self.group.is_some_and(|g| g.slot == g.owner)
            || self
                .close
                .as_mut()
                .is_none_or(|c| c.body != before || c.reserve(before, damage).is_none())
        {
            self.stop("fast-unverified");
        }
    }

    pub fn checkpoint(&self) -> (u8, bool, u32, u32, [u16; 4]) {
        (
            self.trusted,
            self.disabled,
            self.last.map_or(0, |v| v.body.hp),
            self.age as u32,
            self.serial,
        )
    }

    fn mark(&mut self, why: &'static str) {
        let (seen, elapsed, held) = self
            .close
            .as_ref()
            .map_or((0, 0., [0; 7]), |c| (c.seen, c.time, c.held));
        self.report = Some((
            why,
            self.age,
            self.absent.unwrap_or(0.),
            seen,
            elapsed,
            held,
        ));
    }
    pub fn report(&mut self) -> Option<Report> {
        self.report.take()
    }
    fn stop(&mut self, why: &'static str) {
        self.mark(why);
        self.disabled = true;
        self.ready = None;
        self.close = None;
    }
    pub fn interrupt(&mut self) {
        if self.group.is_some() && (!self.disabled || self.ready.is_some()) {
            self.stop("inactive");
        }
    }
    pub fn note(&mut self, slot: u8, part: u8, value: u32, effect: Option<PartEffect>) {
        self.credit(slot, part, value, effect, false)
    }
    pub fn credit(
        &mut self,
        slot: u8,
        part: u8,
        value: u32,
        effect: Option<PartEffect>,
        direct_arrow: bool,
    ) {
        if self.disabled {
            return;
        }
        let Some(g) = self.group else {
            self.stop("no-group");
            return;
        };
        if slot != g.slot
            || part >= 7
            || !(1..=CAP).contains(&value)
            || effect != Some(PartEffect::NORMAL)
        {
            self.stop("invalid-hit");
            return;
        }
        let p = &mut self.seats[slot as usize][part as usize];
        let Some(v) = p.checked_add(value as u16) else {
            self.stop("overflow");
            return;
        };
        *p = v;
        self.dirty = true;
        if let Some(c) = &mut self.close {
            if slot != g.owner {
                c.previous = None;
                if self.first_arrow && direct_arrow && c.advanced & (1 << slot) == 0 {
                    c.previous = Some(c.body);
                }
            }
            c.advanced |= 1 << slot;
            c.still = 0.;
            c.held = [0; 7];
        } else {
            self.first_arrow = direct_arrow && sum(self.seats[slot as usize]) == value;
            self.old_age = Some(-1.);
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
        let post = sealed && shot.hp & POST != 0;
        let mut signed = self.close.as_ref().map_or(g.key(), |c| c.body);
        if post {
            signed.hp |= POST;
        }
        let candidate = post && g.maximum < SINGLE && shot.hp & SINGLE != 0;
        let mut path = g.route(peer);
        if candidate {
            let Some(c) = self.close.as_ref() else {
                return false;
            };
            if c.fixed & (1 << peer) == 0 || !c.initial_agreed || g.owner != g.slot {
                return false;
            }
            let Some(bound) = c.origin(g, peer, shot.serial, shot.damage) else {
                return false;
            };
            path = bound;
            signed.hp |= SINGLE;
        }
        if shot.serial == 0
            || shot.serial <= previous
            || shot != Shot::new(signed, g.maximum, shot.serial, path, shot.damage)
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
        if let Some(c) = &mut self.close {
            if post {
                c.confirmed &= !(1 << peer);
                if candidate {
                    c.confirmed |= 1 << peer;
                }
                c.advanced |= 1 << peer;
            } else if c.advanced & (1 << peer) != 0 || (changed && c.fixed & (1 << peer) != 0) {
                return false;
            } else {
                c.fixed |= 1 << peer;
                c.prior[i] = shot.damage;
            }
            if changed {
                c.held = [0; 7];
                // The sender already waited QUIET for the frozen old
                // totals. A fresh total still starts a new quiet period.
                if post {
                    c.still = 0.;
                }
            }
            let previous_seen = c.seen;
            c.seen |= 1 << peer;
            if g.owner == g.slot && c.seen == g.live && previous_seen != c.seen {
                if c.advanced == 0
                    && c.body == g.key()
                    && c.previous.is_none()
                    && c.inherited == c.body
                {
                    c.initial_agreed = true;
                }
                self.mark("all-sealed");
            }
        }
        self.serial[i] = shot.serial;
        self.seats[i] = shot.damage;
        self.trusted |= 1 << peer;
        true
    }

    fn total(&self) -> Option<Parts> {
        let mut total = [0; 7];
        for seat in self.seats {
            add(&mut total, seat)?;
        }
        Some(total)
    }

    // The first absent sample observes a transition, not the start of
    // its frame. Charge that entire step to the age of the HP evidence,
    // but count only elapsed time *between observations* for the roster.
    fn transition(
        &mut self,
        old: Group,
        g: Group,
        body: Record,
        dt: f32,
    ) -> Result<(), &'static str> {
        if old.slot != g.slot || old.maximum != g.maximum || old.spawn != g.spawn {
            return Err("identity");
        }
        if self.close.is_some() {
            return Err("second-change");
        }
        // Only a full, damage-free transfer with every former seat still
        // present can be a pre-fight promotion. An unobserved first hit
        // is possible when the original owner alone disappeared.
        if self.absent.is_none()
            && g.consistent()
            && g.live & old.live == old.live
            && body == g.key()
            && self.total() == Some([0; 7])
        {
            *self = Self::default();
            return Ok(());
        }
        if g.live != old.live & !(1 << old.owner) {
            return Err("roster");
        }
        let first = self.absent.is_none();
        let gap = self.absent.map_or(0., |elapsed| elapsed + dt);
        self.absent = Some(gap);
        self.age += dt;
        if gap > OWNER_WAIT {
            return Err("owner-timeout");
        }
        if self.last.is_none() || self.age > 90. {
            return Err("stale-anchor");
        }
        if old.owner == g.owner {
            if first {
                self.mark("wait");
            }
            return Ok(());
        }
        if !g.consistent() {
            return Err("successor");
        }
        if self.trusted & old.live != old.live {
            return Err("no-proof");
        }
        self.group = Some(g);
        self.close = Some(Closing {
            time: 0.,
            deadline: TIMEOUT,
            still: 0.,
            body,
            seen: 1 << g.slot,
            inherited: body,
            prior: self.seats,
            advanced: 0,
            reserved: [0; 7],
            held: [0; 7],
            fixed: 0,
            refreshed: false,
            offered: false,
            retry: None,
            initial_agreed: false,
            previous: None,
            confirmed: 0,
        });
        self.mark("seal");
        self.absent = None;
        self.clock = 100.;
        Ok(())
    }

    pub fn tick(&mut self, g: Group, body: Record, dt: f32) -> Option<(bool, Shot)> {
        if self.disabled {
            if let Some((_, before, _)) = self.ready
                && (Some(g) != self.group || before != body)
            {
                self.stop("stale-ready");
            }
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
        if !(0.0..=12.).contains(&dt) {
            self.stop("clock");
            return None;
        }
        if !body.valid(g.maximum) {
            self.stop("record");
            return None;
        }
        if let Some(age) = self.old_age {
            // The shooter clock includes the owner-election gap. Never
            // count the frame that first observed the contact itself.
            let elapsed = if age < 0. { 0. } else { age + dt };
            self.old_age = (elapsed < QUIET).then_some(elapsed);
        }
        if let Some(old) = self.group {
            if old != g {
                if let Err(why) = self.transition(old, g, body, dt) {
                    self.stop(why);
                    return None;
                }
                if self.absent.is_some() {
                    return None;
                }
            } else if self.absent.is_some() {
                self.stop("rejoin");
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
            self.stop("sum-overflow");
            return None;
        };
        let point = Anchor { body, totals };
        if let Some(c) = &mut self.close {
            c.time += dt;
            if c.time > c.deadline {
                let why = if g.slot != g.owner {
                    "witness-end"
                } else if c.seen != g.live {
                    "no-proof"
                } else if sum(totals) == g.maximum - body.hp {
                    "no-hp-gap"
                } else {
                    self.last
                        .and_then(|a| a.residual(point))
                        .and_then(|due| c.eligible(&self.seats, due).err())
                        .unwrap_or("seal-timeout")
                };
                self.stop(why);
                return None;
            }
            if body != c.body {
                if body.hp < c.body.hp {
                    c.deadline = c.deadline.max(c.time.min(TIMEOUT) + DRAIN);
                }
                if g.owner == g.slot {
                    c.confirmed = 0;
                    c.previous = Some(c.body);
                }
                c.body = body;
                c.retry = None;
                c.seen = 1 << g.slot;
                c.still = 0.;
                c.held = [0; 7];
                c.refreshed = true;
            } else if c.time > dt {
                c.still += dt;
            }
            if g.owner == g.slot && c.still >= QUIET && self.old_age.is_none() && c.seen == g.live {
                // The previous queue can still drain for 24 frames. Wait
                // through that entire window even on a quiet creator.
                if let Some(due) = self.last?.residual(point)
                    && sum(due).checked_add(g.maximum - body.hp) == Some(sum(totals))
                    && let Ok(due) = c.eligible(&self.seats, due)
                {
                    self.ready = Some((g.slot, body, due));
                    self.mark("ready");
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
        // The normal send always wins. A repeat never advances the
        // serial or changes a normal send, expiry or quiet clock.
        let send = if let Some(c) = &mut self.close {
            let refresh = c.refreshed && c.time <= QUIET && self.clock >= SEAL_INTERVAL / 2.;
            let send = g.slot != g.owner
                && self.old_age.is_none()
                && (self.clock >= SEAL_INTERVAL || refresh);
            if send {
                c.refreshed = false;
                c.retry = None;
            } else if dt > 0.
                && let Some((first, sent_once)) = c.retry.take()
            {
                // The initial full body may disappear before the next
                // regular seal. Revalidate the original for every attempt.
                // DHF5 has no delivery ACK. Only its receiver accepts it.
                if g.slot != g.owner
                    && body == c.inherited
                    && body == g.key()
                    && self.old_age.is_none()
                    && c.advanced == 0
                    && c.seen & (1 << g.owner) == 0
                    && first
                        == Shot::new(
                            body,
                            g.maximum,
                            self.serial[g.slot as usize],
                            g.route(g.slot),
                            self.seats[g.slot as usize],
                        )
                {
                    if !sent_once && self.clock <= 4. {
                        c.retry = Some((first, true));
                        return Some((true, first));
                    }
                    if sent_once && c.time <= QUIET && self.clock <= 9.6 {
                        if self.clock >= SEAL_INTERVAL / 2. {
                            return Some((true, first));
                        }
                        c.retry = Some((first, true));
                    }
                }
            }
            send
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
            self.stop("serial-overflow");
            return None;
        };
        self.serial[i] = seq;
        let mut signed = if closing { body } else { g.key() };
        if self
            .close
            .as_ref()
            .is_some_and(|c| c.advanced & (1 << g.slot) != 0)
        {
            signed.hp |= POST;
        }
        let mut route = g.route(g.slot);
        if let Some(c) = &self.close
            && c.advanced & (1 << g.slot) != 0
            && let Some(bound) = c.origin(g, g.slot, seq, self.seats[i])
        {
            signed.hp |= SINGLE;
            route = bound;
        }
        let shot = Shot::new(signed, g.maximum, seq, route, self.seats[i]);
        if let Some(c) = &mut self.close
            && !c.offered
        {
            c.offered = true;
            if body == g.key() && c.inherited == body && c.advanced == 0 {
                c.retry = Some((shot, false));
            }
        }
        Some((closing, shot))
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
