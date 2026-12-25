//! A checkpoint of settled damage for a direct GU controller handoff.
//! No shot reports or simulated hunter contacts are replayed. A second,
//! independently routed packet carries the exact low part counters lost
//! if GU's type-2 update was delayed as the controller left.
#[path = "wire/balance.rs"]
mod balance;
use super::{PARTS, PartStream, Parts, Words, counts, low_key};
pub use balance::{Balance, Group};

pub(super) const RECEIPT: u32 = 0xe800_0000;
pub(super) const SCALED: u32 = 0xe900_0000;
pub(super) const BASE_HP: u32 = 30_000;
pub(super) const EXTENDED: u32 = 1 << 23;
#[path = "wire/late.rs"]
mod late;
pub(super) use late::Late;

const LIFE: f32 = 45.;
// Age of a previously settled status and age of a fresh hunter report
// measure different things. A quiet owner refreshes once per 90 frames.
const HIT_LIFE: f32 = 24.;
// A second controller can still be catching up with the two initial
// part states and four periodic states for a single burst.
pub(super) const HISTORY: usize = 7;
// Shooter reports accept the current receipt and its two predecessors.
const SHOT_WINDOW: u16 = 3;
const CHECKPOINT_LIFE: f32 = super::STATUS_INTERVAL + HIT_LIFE;

// E6 retains its full HP, 16-bit part fingerprint and all seven counts.
// When each counter fits in 12 bits, reserve bit 23 for a scaled header,
// then store maximum bits 0..22 and 23..26 in the otherwise unused space.
// E9 supplies bits 27..30. GU's health and maximum are positive i32s.
pub(super) fn bind_maximum(header: &mut Words, maximum: u32) {
    if maximum != BASE_HP {
        header[2] |= (maximum >> 23) << 28;
        header[3] |= EXTENDED | (maximum & (EXTENDED - 1));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Record {
    pub hp: u32,
    pub parts: Parts,
    pub stagger: [u8; 7],
    pub cut: u16,
}

impl Record {
    // Two arrows can straddle the last complete status. Compare the
    // native part debit, but subtract the HP debit from the shot queue.
    fn unpaid(self, next: Self, mut damage: Parts, effect: PartEffect) -> Option<Parts> {
        if self == next {
            return Some(damage);
        }
        if self.cut != next.cut || self.stagger != next.stagger {
            return None;
        }
        let debit = self.hp.checked_sub(next.hp)?;
        if !(1..=2000).contains(&debit) {
            return None;
        }
        let single = self
            .parts
            .iter()
            .zip(next.parts)
            .filter(|(a, b)| **a != *b)
            .count()
            == 1;
        let mut spent = 0u32;
        for (i, out) in damage.iter_mut().enumerate() {
            let paid = self.parts[i].checked_sub(next.parts[i])?;
            if paid > 0 {
                *out = if single && effect.explains(debit, paid) {
                    out.saturating_sub(debit as u16)
                } else {
                    0
                };
            }
            spent += u32::from(paid);
        }
        (spent <= 4 * debit && debit <= 4 * spent).then_some(damage)
    }

    // Live No.55 only. Reject a changed ruleset instead of truncating it.
    fn valid(self, maximum: u32) -> bool {
        maximum <= i32::MAX as u32
            && (1..=maximum).contains(&self.hp)
            && self.cut <= 2400
            && self.stagger.iter().all(|&n| n <= 14)
            && self
                .parts
                .into_iter()
                .zip([1500, 2000, 1200, 1200, 1200, 1200, 2000])
                .all(|(n, limit)| (1..=limit).contains(&n))
    }

    // Called *after* native publication, with its corresponding E6 header.
    pub fn seal(self, header: Words, maximum: u32) -> Option<Words> {
        if !self.valid(maximum) {
            return None;
        }
        let key = u32::from(low_key(self.parts));
        let serial = header[0] & 65535;
        let mut expected = [
            PARTS | ((key & 255) << 16) | serial,
            self.hp,
            counts(self.stagger),
            (key >> 8) << 24,
        ];
        bind_maximum(&mut expected, maximum);
        if header != expected {
            return None;
        }
        let (tag, proof) = if maximum == BASE_HP {
            // Preserve the exact 15-bit E8 field for the original scale.
            (RECEIPT, self.hp)
        } else {
            // The E6 header carries HP without truncation. Confirm all
            // 31 maximum bits and cross-check the full HP in the receipt.
            let h = self.hp
                ^ maximum.rotate_left(5)
                ^ counts(self.stagger).rotate_left(13)
                ^ u32::from(self.cut);
            let check = (h ^ (h >> 11) ^ (h >> 22)) & 0x7ff;
            (SCALED, ((maximum >> 27) << 11) | check)
        };
        let [a, b, c, d, e, f, g] = self.parts.map(u32::from);
        Some([
            tag | ((proof & 255) << 16) | serial,
            (proof >> 8) | (u32::from(self.cut) << 7) | (a << 19) | (b << 30),
            (b >> 2) | (c << 9) | (d << 20) | (e << 31),
            (e >> 1) | (f << 10) | (g << 21),
        ])
    }

    fn unpack([_, x, y, z]: Words, hp: u32, stagger: [u8; 7]) -> Self {
        let values = [
            x >> 19,
            (x >> 30) | (y << 2),
            y >> 9,
            y >> 20,
            (y >> 31) | (z << 1),
            z >> 10,
            z >> 21,
        ];
        Self {
            hp,
            parts: values.map(|v| (v & 2047) as u16),
            cut: ((x >> 7) & 4095) as u16,
            stagger,
        }
    }
}

impl PartStream {
    // An update may stop after either half of the next status. Keep
    // the last fully verified pair only when its other half is still
    // current. Never read any HP or parts from the unmatched update.
    fn last_complete(&self) -> Option<(u8, u16, Record)> {
        self.verified().or_else(|| {
            let (peer, serial, base) = self.recent[0]?;
            let (a, header) = self.header.pending?;
            let (b, receipt) = self.receipt.pending?;
            let delta = |words: Words| (words[0] as u16).wrapping_sub(serial);
            (a == peer
                && b == peer
                && self.current_checkpoint()
                && matches!((delta(header), delta(receipt)), (0, 1) | (1, 0)))
            .then_some((peer, serial, base))
        })
    }

    // Diagnostics and the inheritance guard validate exactly the same pair.
    fn verified(&self) -> Option<(u8, u16, Record)> {
        let (peer, header) = self.header.pending?;
        let (sender, seal) = self.receipt.pending?;
        let serial = header[0] as u16;
        if sender != peer || seal[0] as u16 != serial {
            return None;
        }
        let stagger = core::array::from_fn(|i| ((header[2] >> (4 * i)) & 15) as u8);
        let record = Record::unpack(seal, header[1], stagger);
        (record.seal(header, self.maximum())? == seal).then_some((peer, serial, record))
    }

    // These serials refer to complete controller states, not to the
    // individual report numbers used by the host-side lag compensator.
    pub fn diagnostic(&mut self) -> Option<(u8, u16, Record)> {
        let (peer, serial, record) = self.verified()?;
        let key = (peer, serial);
        if self.reported.replace(key) == Some(key) {
            return None;
        }
        self.recent.rotate_right(1);
        self.recent[0] = Some((peer, serial, record));
        self.recent[0]
    }

    pub fn inherit(
        &mut self,
        role: (Option<u8>, bool),
        native: Record,
        frames: f32,
    ) -> Option<Record> {
        let accepted = self.checkpoint(role, native, frames);
        self.header.age += frames;
        self.receipt.age += frames;
        self.previous = None;
        if let (Some(peer @ 0..=3), false) = role {
            if native.valid(self.maximum()) {
                self.previous = Some((peer, native));
            }
            if self.receipt.pending.is_some_and(|(p, _)| p != peer) {
                self.receipt.pending = None;
            }
        } else {
            self.receipt.pending = None;
        }
        accepted
    }

    // Use the same record for both the one-time repair and the deduction
    // of hits already included in that repair.
    fn checkpoint(&self, role: (Option<u8>, bool), native: Record, dt: f32) -> Option<Record> {
        let (Some(owner @ 0..=3), true) = role else {
            return None;
        };
        let (source, _, next) = self.last_complete()?;
        let (old, before) = self.previous?;
        if owner == old
            || source != old
            || !(0.0..=LIFE).contains(&(self.header.age + dt))
            || !(0.0..=LIFE).contains(&(self.receipt.age + dt))
            || !native.valid(self.maximum())
        {
            return None;
        }
        // Accept only an unchanged stale native record, or a rollback from
        // the exact same committed record already observed on the replica.
        if (native != before && next != before) || next.hp >= native.hp || next.cut != native.cut {
            return None;
        }
        native.unpaid(next, [0; 7], PartEffect::NORMAL)?;
        Some(next)
    }
}

// GU 97DDC applies these once to the whole pending damage pass. The
// attack multiplier and two native part flags are reset by A5900.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartEffect {
    pub rate: u32,
    pub flags: u16,
}

impl PartEffect {
    const NORMAL: Self = Self {
        rate: 1f32.to_bits(),
        flags: 0,
    };

    pub fn new(rate: u32, flags: u16) -> Option<Self> {
        ((0.0..=4.0).contains(&f32::from_bits(rate)) && flags & !0x101 == 0)
            .then_some(Self { rate, flags })
    }

    fn explains(self, debit: u32, paid: u16) -> bool {
        // 97DDC rounds positive part damage. Avoid estimating conditional
        // bonuses on a break or a skill; only exact balances are usable.
        u32::from(paid) == debit || (self.flags == 0 && paid == self.wear(debit as u16))
    }

    fn wear(self, amount: u16) -> u16 {
        ((f32::from(amount) * f32::from_bits(self.rate) + 0.5) as u16).max(1)
    }

    // Each of the seven amounts is capped at 2000, leaving 5 spare bits.
    // Keep the original 40-byte envelope and identical plain-shot payload.
    fn pack(self, mut damage: Parts) -> Parts {
        let mut bits = u64::from(self.rate ^ Self::NORMAL.rate)
            | (u64::from(self.flags & 1) << 32)
            | (u64::from(self.flags >> 8) << 33);
        for value in &mut damage {
            *value |= ((bits & 31) as u16) << 11;
            bits >>= 5;
        }
        damage
    }

    fn unpack(words: Parts) -> Option<(Parts, Self)> {
        let bits = words
            .iter()
            .rev()
            .fold(0u64, |acc, v| (acc << 5) | u64::from(v >> 11));
        let flags = ((bits >> 32) & 1) | ((bits >> 33) << 8);
        let effect = Self::new(bits as u32 ^ Self::NORMAL.rate, flags as u16)?;
        Some((words.map(|n| n & 0x7ff), effect))
    }
}

// A direct handoff can outrun the old owner's last type-2 status. The
// shooter's own accepted amounts are cumulative per unchanged checkpoint.
// Replica contacts never count as damage. A retransmit replaces, never adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Shot {
    pub hp: u32,
    check: u32,
    serial: u16,
    damage: Parts,
}

impl Shot {
    pub fn detail(self) -> (u16, Parts) {
        (self.serial, self.damage.map(|amount| amount & 0x7ff))
    }

    fn new(base: Record, maximum: u32, serial: u16, route: u32, damage: Parts) -> Self {
        // An integrity check for incompatible, torn or stale reports. GU
        // supplies sender identity separately from the packet itself.
        let check = [
            base.hp,
            maximum,
            route,
            u32::from(serial),
            u32::from(base.cut),
        ]
        .into_iter()
        .chain(base.parts.map(u32::from))
        .chain(base.stagger.map(u32::from))
        .chain(damage.map(u32::from))
        .fold(0x811c9dc5u32, |h, n| (h ^ n).wrapping_mul(0x01000193));
        Self {
            hp: base.hp,
            check,
            serial,
            damage,
        }
    }
}

#[derive(Clone, Copy)]
struct Claim {
    base: Record,
    serial: u16,
    amounts: Parts,
    effect: PartEffect,
}

// Only a prior owner's own accepted skill hits need this sender-side
// copy. The other hunters already have a record of their own contacts.
pub(super) struct Counter {
    from: u8,
    roster: u8,
    elapsed: f32,
    claim: Claim,
}

impl Counter {
    fn new(from: u8, roster: u8, base: Record, serial: u16) -> Self {
        Self {
            from,
            roster,
            elapsed: 0.,
            claim: Claim {
                base,
                serial,
                amounts: [0; 7],
                effect: PartEffect::NORMAL,
            },
        }
    }
}

impl Claim {
    // Rebase a new volley only when HP and every part independently
    // account for the entire previous one. A partial debit needs its anchor.
    fn paid_by(self, next: Record) -> bool {
        let cost: u32 = self.amounts.into_iter().map(u32::from).sum();
        self.base.hp.checked_sub(next.hp) == Some(cost)
            && self.amounts.into_iter().enumerate().all(|(i, amount)| {
                self.base.parts[i]
                    .checked_sub(next.parts[i])
                    .is_some_and(|paid| {
                        if amount == 0 {
                            paid == 0
                        } else {
                            self.effect.explains(u32::from(amount), paid)
                        }
                    })
            })
    }

    // Retire only spend GU had already acknowledged while this hit was
    // live. A later, same-size hit must never make an expired hit payable.
    fn covered(self, native: Record) -> bool {
        self.effect == PartEffect::NORMAL
            && self.base.hp.checked_sub(native.hp).is_some_and(|hp| {
                let mut debit = 0;
                for (i, amount) in self.amounts.into_iter().enumerate() {
                    let Some(spent) = self.base.parts[i].checked_sub(native.parts[i]) else {
                        return false;
                    };
                    if amount > spent {
                        return false;
                    }
                    debit += u32::from(spent);
                }
                hp == debit
            })
    }

    fn push(&mut self, part: u8, amount: u32, effect: PartEffect) -> Option<()> {
        let total = self.amounts.get_mut(usize::from(part))?;
        *total = total.checked_add(u16::try_from(amount).ok()?)?;
        self.effect = effect;
        (amount > 0 && valid_cost(self.amounts, self.base)).then_some(())
    }

    fn encode(self, maximum: u32, route: u32) -> Shot {
        Shot::new(
            self.base,
            maximum,
            self.serial,
            route,
            self.effect.pack(self.amounts),
        )
    }
}

pub(super) struct LocalHits {
    from: u8,
    slot: u8,
    roster: u8,
    elapsed: [f32; 4],
    claims: [Option<Claim>; 4],
    newest: [u8; 4],
    echo: Option<u32>,
    ready: Option<(Record, Parts, PartEffect)>,
}

fn add(to: &mut Parts, amounts: Parts) -> Option<()> {
    for (n, amount) in to.iter_mut().zip(amounts) {
        *n = n.checked_add(amount)?;
    }
    Some(())
}

fn valid_cost(amounts: Parts, base: Record) -> bool {
    let cost = amounts.into_iter().map(u32::from).sum::<u32>();
    (1..=2000).contains(&cost)
        && cost < base.hp
        && amounts.into_iter().zip(base.parts).all(|(n, d)| n < d)
}

impl LocalHits {
    fn active(&self, slot: usize) -> Option<Claim> {
        self.claims[slot].filter(|_| self.elapsed[slot] <= HIT_LIFE)
    }

    fn active_claims(&self) -> impl Iterator<Item = Claim> + '_ {
        (0..4).filter_map(|seat| self.active(seat))
    }

    // During a four-seat burst an older, already debited hit may expire
    // just before the final debit. It can explain spend at the same
    // receipt, never grant credit, extend a volley, or set its modifier.
    fn outstanding_spend(&self, anchor: Claim, mut spent: Parts) -> Option<Parts> {
        for (&age, claim) in self.elapsed.iter().zip(self.claims) {
            if age > HIT_LIFE
                && let Some(c) = claim
                && c.base == anchor.base
                && c.serial == anchor.serial
                && c.effect == PartEffect::NORMAL
            {
                for (n, old) in spent.iter_mut().zip(c.amounts) {
                    *n = n.checked_sub(old)?;
                }
            }
        }
        Some(spent)
    }

    // Four fixed seats, newest first. An ignored duplicate must not change
    // the modifier of a batch if its most recent seat has been settled.
    fn accepted(&mut self, slot: u8) {
        self.elapsed[slot as usize] = 0.;
        if let Some(i) = self.newest.iter().position(|&seat| seat == slot) {
            self.newest[..=i].rotate_right(1);
        }
    }

    // GU can debit one of the reported hits on the first owner tick,
    // before any receipt from the new controller exists. Only accept one
    // whole claim on one part. The other shooters must be disjoint.
    fn explains_handoff(&self, base: Record, next: Record) -> bool {
        let Some(debit @ 1..=2000) = base.hp.checked_sub(next.hp) else {
            return false;
        };
        let mut changed = base
            .parts
            .iter()
            .zip(next.parts)
            .enumerate()
            .filter(|(_, (old, new))| **old != *new);
        let Some((part, (&old, new))) = changed.next() else {
            return false;
        };
        if changed.next().is_some() || new >= old {
            return false;
        }
        let mut matched = false;
        for c in self.active_claims() {
            if c.base != base {
                return false;
            }
            if c.amounts[part] == 0 {
                continue;
            }
            let mut paid = [0; 7];
            paid[part] = debit as u16;
            if matched || c.amounts != paid || !c.effect.explains(debit, old - new) {
                return false;
            }
            matched = true;
        }
        matched
    }

    // Each shooter reports from a verified receipt. At each known point,
    // count only hits on or after it and charge all debits since then.
    // Taking the largest proven remainder per part avoids deducting the
    // same HP change once for every distinct starting receipt.
    fn remaining(&self, next: Record) -> Option<(Parts, PartEffect)> {
        let mut total = [0; 7];
        for anchor in self.active_claims() {
            let mut amounts = [0; 7];
            let mut effect = anchor.effect;
            let mut unit = true;
            for c in self.active_claims().filter(|c| c.base.hp <= anchor.base.hp) {
                anchor.base.unpaid(c.base, [0; 7], PartEffect::NORMAL)?;
                add(&mut amounts, c.amounts)?;
                unit &= c.effect == PartEffect::NORMAL;
                if c.effect != effect {
                    effect = PartEffect::NORMAL;
                }
            }
            let mut unpaid = anchor.base.unpaid(next, amounts, effect)?;
            if unit && anchor.base != next {
                // A mixed-part burst is attributable only when the native
                // debits are covered on every part and exactly sum to HP.
                let spent: Parts = core::array::from_fn(|i| anchor.base.parts[i] - next.parts[i]);
                if spent.into_iter().map(u32::from).sum::<u32>() == anchor.base.hp - next.hp
                    && let Some(spent) = self.outstanding_spend(anchor, spent)
                    && spent.into_iter().zip(amounts).all(|(d, n)| d <= n)
                {
                    unpaid = core::array::from_fn(|i| amounts[i] - spent[i]);
                }
            }
            for (amt, pending) in total.iter_mut().zip(unpaid) {
                *amt = (*amt).max(pending);
            }
        }
        // GU keeps the last contact's fields for a batch. A shot that
        // has already settled on another part must not supply them.
        let effect = self.newest.iter().find_map(|&slot| {
            let claim = self.active(slot as usize)?;
            claim
                .amounts
                .iter()
                .zip(total)
                .any(|(&a, b)| a != 0 && b != 0)
                .then_some(claim.effect)
        })?;
        // A low HP cost can still exhaust durability after native scaling.
        let intact = total
            .into_iter()
            .zip(next.parts)
            .all(|(amount, left)| amount == 0 || effect.wear(amount) < left);
        (intact && valid_cost(total, next)).then_some((total, effect))
    }
}

impl PartStream {
    // sEnemy publishes a departure before GU changes controller. The
    // same proof is still valid during that gap if exactly its owner left.
    pub fn accepts_roster(&self, live: Option<u8>, roster: u8) -> bool {
        let Some((from @ 0..=3, _)) = self.previous else {
            return false;
        };
        roster < 16
            && roster & (1 << from) != 0
            && (live == Some(roster) || live == Some(roster & !(1 << from)))
    }
    // Retain the last *observed* squad for a shot that lands after the
    // disconnect event but before GU reassigns the actor. Never synthesize
    // a departed member or cross a second membership change.
    pub fn shot_roster(&self, live: u8) -> Option<u8> {
        let (from, roster, age) = self.previous_roster?;
        (self.previous?.0 == from
            && (0.0..=HIT_LIFE).contains(&age)
            && self.accepts_roster(Some(live), roster))
        .then_some(roster)
    }
    fn current_checkpoint(&self) -> bool {
        [self.header.age, self.receipt.age]
            .into_iter()
            .all(|age| (0.0..=CHECKPOINT_LIFE).contains(&age))
    }
    fn pending_hits(&mut self, slot: u8, roster: u8, from: u8) -> Option<&mut LocalHits> {
        if slot >= 4
            || from >= 4
            || slot == from
            || roster & (1 << from | 1 << slot) != (1 << from | 1 << slot)
            || self.previous.is_none_or(|(p, _)| p != from)
        {
            return None;
        }
        let h = self.local.get_or_insert(LocalHits {
            from,
            slot,
            roster,
            elapsed: [0.; 4],
            claims: [None; 4],
            newest: [0, 1, 2, 3],
            echo: None,
            ready: None,
        });
        (h.slot == slot && h.from == from && h.roster == roster && h.ready.is_none()).then_some(h)
    }

    // Each receipt already carries the old owner's final native state.
    // During a rapid counter the next receipt can still be in transit.
    // Keep a bounded, cumulative report on the prior state. Peers must
    // have verified that state independently before using this report.
    pub fn counter(
        &mut self,
        route: u32,
        base: Record,
        part: u8,
        amount: u32,
        effect: PartEffect,
    ) -> Option<Shot> {
        let roster = route as u8 & 15;
        let from = route as u8 >> 6;
        if roster & (1 << from) == 0
            || from != (route as u8 >> 4) & 3
            || !base.valid(self.maximum())
            || amount == 0
            || part >= 7
        {
            return None;
        }
        let mut proof = self
            .credit
            .take()
            .filter(|x| {
                x.from == from
                    && x.roster == roster
                    && self.serial.wrapping_sub(x.claim.serial) < HISTORY as u16
                    && x.claim
                        .base
                        .unpaid(base, x.claim.amounts, x.claim.effect)
                        .is_some()
            })
            .unwrap_or_else(|| Counter::new(from, roster, base, self.serial));
        proof.claim.push(part, amount, effect)?;
        let shot = proof.claim.encode(self.maximum(), route);
        self.credit = Some(proof);
        Some(shot)
    }

    pub fn local_hit(
        &mut self,
        slot: u8,
        roster: u8,
        part: u8,
        amount: u32,
        effect: PartEffect,
    ) -> bool {
        let Some((from, serial, base)) = self.last_complete() else {
            return false;
        };
        if part >= 7
            || amount == 0
            || self.previous.is_none_or(|(p, observed)| {
                // Native HP and E6/E8 have independent delivery times.
                // Retain the verified starting point through either ordering
                // only for a monotone transition with intact part counters.
                p != from
                    || (base.unpaid(observed, [0; 7], effect).is_none()
                        && observed.unpaid(base, [0; 7], effect).is_none())
            })
            || !self.current_checkpoint()
        {
            return false;
        }
        let Some(h) = self.pending_hits(slot, roster, from) else {
            return false;
        };
        let mut claim = h
            .active(slot as usize)
            .filter(|c| {
                let distance = serial.wrapping_sub(c.serial);
                c.base == base
                    || (distance < HISTORY as u16
                        && ((distance < SHOT_WINDOW && c.effect == effect) || !c.paid_by(base))
                        && c.base.unpaid(base, c.amounts, c.effect).is_some())
            })
            .unwrap_or(Claim {
                base,
                serial,
                amounts: [0; 7],
                effect,
            });
        if claim.base == base {
            claim.serial = serial;
        }
        let entry = &mut h.claims[slot as usize];
        *entry = claim.push(part, amount, effect).map(|()| claim);
        if entry.is_some() {
            h.accepted(slot);
            h.echo = None;
            return true;
        }
        false
    }
    pub fn shot(&self, slot: u8, route: u32) -> Option<Shot> {
        let h = self.local.as_ref()?;
        if slot != h.slot || h.ready.is_some() {
            return None;
        }
        Some(h.active(slot as usize)?.encode(self.maximum(), route))
    }
    // One additional copy of the final direct gunner proof, never another
    // native hit. A newer local contact supersedes the scheduled copy.
    pub fn queue_shot(&mut self, slot: u8, route: u32) -> Option<Shot> {
        let proof = self.shot(slot, route)?;
        let h = self.local.as_mut()?;
        if route as u8 != (slot << 6 | h.from << 4 | h.roster) {
            return None;
        }
        h.echo = Some(route);
        Some(proof)
    }

    // Called after transfer and inherit. Both native HP and the most
    // recent sealed record must still allow an outstanding debit. Waiting
    // four ticks lets a missing first receipt catch up without a new tag.
    pub fn echo(&mut self, live: u8) -> Option<(u8, u32, Shot)> {
        let h = self.local.as_mut()?;
        let age = h.elapsed[h.slot as usize];
        if age < 4. {
            return None;
        }
        let route = h.echo.take()?;
        let (from, slot, roster) = (h.from, h.slot, h.roster);
        let c = h.claims[slot as usize]?;
        let (owner, native) = self.previous?;
        let (peer, serial, settled) = self.last_complete()?;
        if age > HIT_LIFE / 2.
            || from != owner
            || from != peer
            || self.shot_roster(live) != Some(roster)
            || !self.current_checkpoint()
            || serial.wrapping_sub(c.serial) >= SHOT_WINDOW
        {
            return None;
        }
        for record in [native, settled] {
            if c.base.unpaid(record, c.amounts, c.effect)? == [0; 7] {
                return None;
            }
        }
        Some((slot, route, self.shot(slot, route)?))
    }

    pub fn observe_shot(&mut self, slot: u8, roster: u8, peer: u8, route: u32, shot: Shot) -> bool {
        self.observe(slot, roster, peer, route, shot, false)
    }

    pub fn observe_counter(
        &mut self,
        slot: u8,
        roster: u8,
        peer: u8,
        route: u32,
        shot: Shot,
    ) -> bool {
        self.observe(slot, roster, peer, route, shot, true)
    }

    fn observe(
        &mut self,
        slot: u8,
        roster: u8,
        peer: u8,
        route: u32,
        shot: Shot,
        counter: bool,
    ) -> bool {
        let Some((from, serial, current)) = self.last_complete() else {
            return false;
        };
        let delta = serial.wrapping_sub(shot.serial) as i16;
        let window = if counter {
            HISTORY as i16
        } else {
            SHOT_WINDOW as i16
        };
        if peer >= 4
            || (!counter && peer == from)
            || (counter && route as u8 != ((peer << 6) | (from << 4) | roster))
            || peer == slot
            || roster & (1 << peer) == 0
            || !(-1..window).contains(&delta)
            || !self.current_checkpoint()
        {
            return false;
        }
        let Some((amounts, effect)) = PartEffect::unpack(shot.damage) else {
            return false;
        };
        let matches = |r| shot == Shot::new(r, self.maximum(), shot.serial, route, shot.damage);
        let base = if matches(current) {
            current
        } else {
            let Some((_, _, old)) = self
                .recent
                .iter()
                .flatten()
                .copied()
                .find(|&(p, n, r)| p == from && n == shot.serial && matches(r))
            else {
                return false;
            };
            if old.unpaid(current, amounts, effect).is_none() {
                return false;
            }
            old
        };
        if !valid_cost(amounts, base) {
            return false;
        }
        let Some(h) = self.pending_hits(slot, roster, from) else {
            return false;
        };
        let entry = &mut h.claims[peer as usize];
        if let Some(c) = *entry
            && ((shot.serial.wrapping_sub(c.serial) as i16) < 0
                || (c.base == base
                    && (c.amounts == amounts
                        || c.amounts.into_iter().zip(amounts).any(|(a, b)| a > b))))
        {
            return false;
        }
        *entry = Some(Claim {
            base,
            serial: shot.serial,
            amounts,
            effect,
        });
        h.accepted(peer);
        true
    }
    // Called before inherit consumes the outgoing receipt. Only an
    // unambiguous direct handoff can consume a surviving balance.
    pub fn transfer(&mut self, role: (Option<u8>, bool), live: u8, native: Record, dt: f32) {
        // A peer may hit first. Remember the state immediately before
        // the burst even when our own counter follows one or two frames
        // later, after the peer's debit has already changed native HP.
        self.credit = match role {
            (Some(owner @ 0..=3), true)
                if live < 16
                    && live.count_ones() > 1
                    && live & (1 << owner) != 0
                    && (0.0..=HIT_LIFE).contains(&dt)
                    && native.valid(self.maximum()) =>
            {
                let recent = self.credit.take().filter(|c| {
                    c.from == owner
                        && c.roster == live
                        && c.elapsed + dt <= HIT_LIFE
                        && self.serial.wrapping_sub(c.claim.serial) < HISTORY as u16
                        && c.claim
                            .base
                            .unpaid(native, [0; 7], PartEffect::NORMAL)
                            .is_some()
                });
                let mut c =
                    recent.unwrap_or_else(|| Counter::new(owner, live, native, self.serial));
                if c.claim.base == native && c.claim.amounts == [0; 7] {
                    c.claim.serial = self.serial;
                    c.elapsed = 0.;
                } else {
                    c.elapsed += dt;
                }
                Some(c)
            }
            _ => None,
        };
        let departing = self.previous_roster.filter(|&(_, _, age)| age > 0.);
        self.previous_roster = match role {
            (Some(from @ 0..=3), false) if live < 16 && live & (1 << from) != 0 => {
                Some((from, live, 0.))
            }
            (Some(from @ 0..=3), false) => self.previous_roster.and_then(|(p, roster, age)| {
                (p == from
                    && live == roster & !(1 << from)
                    && (0.0..=HIT_LIFE).contains(&dt)
                    && age + dt <= HIT_LIFE)
                    .then_some((p, roster, age + dt))
            }),
            _ => None,
        };
        self.late = self
            .late
            .take()
            .and_then(|t| t.advance(role, live, native, dt));
        let Some(mut h) = self.local.take() else {
            return;
        };
        if h.ready.is_some()
            || !(0.0..=HIT_LIFE).contains(&dt)
            || self.previous.is_none_or(|(p, old)| {
                p != h.from || old.unpaid(native, [0; 7], PartEffect::NORMAL).is_none()
            })
        {
            return;
        }
        let remaining = h.roster & !(1 << h.from);
        // Count the first roster change and the transfer tick as usual.
        // Only consecutive frames waiting on the *same* absent controller
        // use the independent, bounded roster clock. Never resume after
        // a rejoin, a second departure or an overdue role assignment.
        if let Some((peer, roster, age)) = departing
            && (peer != h.from || roster != h.roster || live != remaining || age + dt > HIT_LIFE)
        {
            return;
        }
        let waiting = departing.is_some() && role == (Some(h.from), false);
        for (i, (age, claim)) in h.elapsed.iter_mut().zip(&mut h.claims).enumerate() {
            // A scheduled echo keeps its real four-frame timer.
            if !waiting || (i == usize::from(h.slot) && h.echo.is_some()) {
                *age += dt;
            }
            if *age > LIFE || (*age > HIT_LIFE && claim.is_some_and(|c| !c.covered(native))) {
                *claim = None;
            }
        }
        if h.active_claims().next().is_none() {
            return;
        }
        if role == (Some(h.from), false) && (live == h.roster || live == remaining) {
            self.local = Some(h);
        } else if role == (Some(h.slot), true)
            && live == remaining
            && let Some((from, seq, base)) = self.last_complete()
            && from == h.from
            && let Some(balance) = self.settlement(&h, role, native, base, dt)
        {
            let due = h.remaining(balance);
            self.late = Late::start(&h, base, seq, balance, due.map_or([0; 7], |v| v.0));
            if let Some((amounts, effect)) = due {
                h.ready = Some((balance, amounts, effect));
                self.local = Some(h);
            }
        }
    }
    fn settlement(
        &self,
        h: &LocalHits,
        role: (Option<u8>, bool),
        native: Record,
        base: Record,
        dt: f32,
    ) -> Option<Record> {
        if native == base {
            return Some(native);
        }
        if let Some(accepted) = self.checkpoint(role, native, dt) {
            return Some(accepted);
        }
        if !self.current_checkpoint() || !native.valid(self.maximum()) {
            return None;
        }
        let previous = self.previous?.1;
        // A native state may arrive before the paired receipt. Only use
        // a monotone debit seen while following the same owner. A change
        // on the transfer tick must still match one complete report.
        if previous == native {
            base.unpaid(native, [0; 7], PartEffect::NORMAL)?;
        } else if previous != base || !h.explains_handoff(base, native) {
            return None;
        }
        Some(native)
    }

    pub fn take_hits(&mut self) -> Option<(u8, Record, Parts, PartEffect)> {
        let Some(h) = self.local.take_if(|h| h.ready.is_some()) else {
            return self.late_hits();
        };
        let (r, damage, effect) = h.ready?;
        Some((h.slot, r, damage, effect))
    }
}

#[cfg(test)]
#[path = "wire/handoff_tests.rs"]
mod tests;
