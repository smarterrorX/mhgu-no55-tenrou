//! em167 request selection. See docs/ai.md for script offsets and GU adaptations.
//! Only observe() commits a transition. An owner can retry choose() if GU rejects it.

#[path = "classic.rs"]
mod classic;
pub use classic::Front;
#[path = "home.rs"]
pub mod home;
#[path = "ranged.rs"]
pub mod ranged;
#[path = "timing.rs"]
pub mod timing;

pub const IDLE: u8 = 128;
pub const OPENER: u8 = 149;
pub const HEALTH: u8 = 133;
const TURN: u8 = 160;
const TURN_STRIDE: u8 = 20;
const TURN_CLIPS: [&[u16]; 3] = [&[7], &[104], &[105]];

// mhfemd scripts 435 and 436. Each entry is a Frontier macro ID, not a GU slot.
// First row covers all headings. Each further range has rear and front rows.
// Keep identical far rows so a script dump compares directly, roll for roll.
use crate::port::SELECTOR;

// HD 10DD26E0 and 10850D70. The GU action seed substitutes for Frontier's
// shared scene state. Keep the owner's accepted word in the existing snapshot.
fn script_seed(seed: u16) -> u16 {
    (176 * u32::from(seed.max(1)) % 0xff53) as u16
}

fn bucket(distance: f32, yaw_delta: i16) -> usize {
    // HD 11953BC8. Exact distance ties stay in the nearer band.
    let band = [600., 1200., 2500., 4000.].partition_point(|&limit| distance > limit);
    let rear = band != 0 && yaw_delta.unsigned_abs() >= 0x5555;
    2 * band - usize::from(rear)
}

// HD 10DD4390. EMD 1:1 also turns toward the map point on a return.
fn turn_index(yaw: i16) -> u8 {
    match yaw {
        -0x2aab..=0x2aab => 0,
        ..0 => 1,
        _ => 2,
    }
}

fn has_turn(id: u8) -> bool {
    matches!(id, 4..=9 | 12..=16 | 19)
}

// Store the follow-up in the action itself, including while a peer takes ownership.
pub fn turning(slot: u8) -> bool {
    (TURN..home::TURN).contains(&slot) && has_turn(slot % TURN_STRIDE)
}

// The front turn has no contact. Only collapse a near-zero correction
// on entry, never the end of an actual pivot or the return to the map point.
pub fn aligned(slot: u8, sample: f32, delta: i16) -> bool {
    turning(slot)
        && slot < TURN + TURN_STRIDE
        && (0.0..2.0).contains(&sample)
        && delta.unsigned_abs() <= 910
}

// A small correction stays on the entry pose. From 30 degrees on, play
// the whole front step with both footfalls. No effect on either body hit.
#[derive(Clone, Copy)]
pub struct Pivot {
    start: u16,
    delta: i16,
    frames: f32,
}

impl Pivot {
    pub fn front(slot: u8, start: u16, aim: u16) -> Option<Self> {
        let delta = aim.wrapping_sub(start) as i16;
        if !turning(slot) || slot >= TURN + TURN_STRIDE {
            return None;
        }
        // Join the 5°, 15°, 30° and 60° cases at 2, 9, 31 and 62 frames.
        // MOT 7 has 58 intervals plus the normal four-frame entry.
        let frames = match delta.unsigned_abs() {
            n @ 911..=2730 => 2. + f32::from(n - 910) * (7. / 1820.),
            n @ 2731..=5460 => 9. + f32::from(n - 2730) * (22. / 2731.),
            n @ 5461..=10923 => 31. + f32::from(n - 5461) * (31. / 5462.),
            _ => return None,
        };
        Some(Self {
            start,
            delta,
            frames,
        })
    }

    pub fn speed(self) -> f32 {
        if self.frames < 31. {
            1.
        } else {
            62. / self.frames
        }
    }

    pub fn at(self, frames: f32) -> Option<(u16, bool, f32)> {
        if self.frames >= 31. {
            return None;
        }
        let t = (frames / self.frames).clamp(0., 1.);
        let amount = f32::from(self.delta) * (t * t * (3. - 2. * t));
        let yaw = self.start.wrapping_add_signed(amount as i16);
        Some((yaw, t == 1., (self.frames - 3.).max(2.)))
    }
}

/// An EMD macro can issue two distinct 05 requests. Keep its target and
/// roll across the first one, including the 3:20 retreat in macro 20.
pub fn pending(slot: u8) -> bool {
    turning(slot) || slot == 153 || home::turning(slot)
}

pub fn valid(slot: u8) -> bool {
    (IDLE..TURN).contains(&slot) || turning(slot) || home::returning(slot)
}

pub fn clips(slot: u8) -> &'static [u16] {
    match slot {
        129 => &[95, 109],
        130 => &[91],
        131 => &[137],
        132 => &[146],
        HEALTH => &[147],
        134 => &[106, 108],
        135 => &[93],
        136 => &[136],
        137 => &[143],
        138 => &[144],
        139 => &[145],
        140 => &[90],
        141 => &[96],
        142 => &[100],
        143 => &[101],
        144 => &[89, 107],
        145 => &[131, 132],
        146 => &[133, 134],
        147 => &[138],
        148 => &[140],
        OPENER => &[11, 120, 147],
        150..=152 => &[109],
        153 => &[25, 26],
        154 => &[77],
        155 => &[110],
        156 => &[7, 96, 145],
        157 => &[7, 96, 146],
        158 => &[7, 77, 131, 132],
        159 => &[7, 77, 133, 134],
        home::JUMP => &[121],
        _ if home::turning(slot) => TURN_CLIPS[usize::from(slot - home::TURN)],
        _ if turning(slot) => TURN_CLIPS[usize::from((slot - TURN) / TURN_STRIDE)],
        _ => &[31],
    }
}

// Only the uncommitted windup of a grounded ordinary attack may flinch.
// The first gameplay event closes its window, even if a hitbox opens later.
// Protected by omission: the entire opener and HP sequence, ground eruptions,
// beams, aerial moves, special chains, charge loops, and all follow-through.
pub fn flinch_window(slot: u8, clip: u16, sample: f32) -> bool {
    let first = match (slot, clip) {
        (129, 95) => 70,
        (130, 91) => 82,
        (131, 137) => 50,
        (137, 143) => 30,
        (140, 90) => 66,
        (141, 96) => 86,
        (142, 100) => 50,
        (148, 140) => 32,
        _ => return false,
    };
    (0.0..first as f32).contains(&sample)
}

// HD 1015F390 case 2, EMD 61. Count completed repeats in the GU slot,
// so the new controller cannot accidentally restart an interrupted chain.
pub fn running(slot: u8) -> bool {
    matches!(slot, 129 | 150..=152)
}

pub fn charge_next(slot: u8, distance: f32, front_blocked: bool) -> u8 {
    if !running(slot) {
        return IDLE;
    }
    if slot == 152 || !distance.is_finite() || distance <= 1000. || front_blocked {
        return 155;
    }
    if slot == 129 { 150 } else { slot + 1 }
}

// Nominal GU request by EMD macro (0 = idle). A leading 1:1 turn has
// its own slot. Only the three branch cases below override this table.
const REQUESTS: [u8; 21] = [
    IDLE, 144, 140, 130, 135, 141, 142, 143, 134, 131, // 0..=9
    136, 147, 148, 145, 146, 137, 138, 139, HEALTH, 129, 153, // 10..=20
];

fn resolve(id: u8, yaw: i16, wall: bool, subroll: usize) -> u8 {
    match id {
        13 | 14 if wall => 131,
        // Opcode 20 splits at 0x8000 inclusive, using unsigned angle units.
        17 if yaw as u16 > 0x8000 => 132,
        20 if wall => match subroll {
            0..=9 => 129,
            10..=19 => 154,
            _ => 130,
        },
        _ => REQUESTS.get(usize::from(id)).copied().unwrap_or(IDLE),
    }
}

// Enhanced only. Each entry ends in a different MOT with a live SDT 34/35/41 beam.
// The last attack uses the original retreat branch when there is room behind it.
const VOLLEY: [u8; 7] = [143, 144, 139, 132, 145, 146, 138];
// Keep the existing five-bit wire encoding for an interrupted volley.
const VOLLEY_BITS: [u8; 7] = [5, 21, 22, 23, 24, 25, 27];

// Enhanced only. Keep mirrored attacks together, including the retreat
// that always leads to 138. Continuations never draw a fresh column.
fn family(slot: u8) -> u8 {
    match slot {
        139 => 132,
        146 => 145,
        153 => 138,
        129..=132 | 134..=148 | 154 => slot,
        _ => 0,
    }
}

/// Unknown equipment and Prowlers are valid targets but belong to neither set.
#[derive(Clone, Copy, Default)]
pub struct WeaponMasks {
    pub melee: u8,
    pub ranged: u8,
}

// Historical replays describe a known mixed team by the gunner mask alone.
impl From<u8> for WeaponMasks {
    fn from(ranged: u8) -> Self {
        Self {
            melee: !ranged & 15,
            ranged,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Brain {
    seed: u16,
    active: u8,
    script: bool,
    classic: bool,
    gunner: bool,
    phase: u8,
    last: u8,
    volley: u8, // next one-based attack after the final native HP cast
    opened: bool,
    // Owner samples these from the scene at each decision. They are not history.
    blocked: bool,
    enraged: bool,
}

impl Brain {
    pub fn new(enhanced: bool) -> Self {
        Self {
            script: !enhanced,
            ..Self::default()
        }
    }

    pub fn classic() -> Self {
        Self {
            classic: true,
            ..Self::new(false)
        }
    }

    pub fn is_classic(&self) -> bool {
        self.classic
    }

    pub fn set_gunner(&mut self, gunner: bool) {
        self.gunner = gunner;
    }

    pub fn select_target(
        &self,
        threat: &ranged::Threat,
        eligible: u8,
        squared: [f32; 4],
        weapons: impl Into<WeaponMasks>,
        previous: Option<u8>,
    ) -> Option<u8> {
        if !self.opened {
            // 10DD4070 -> 10846130 scans the in-area roster in slot order.
            return (0..4).find(|i| eligible & (1 << i) != 0);
        }
        let first = threat.select(eligible, self.seed, squared)?;
        // Only an independent enhanced draw can favor a comparable gunner.
        // Keep the low 5 bits for the script. Never advance the network seed.
        let WeaponMasks { melee, ranged } = weapons.into();
        if self.enhanced() && self.seed & 0x60 == 0 && melee & (1 << first) != 0 {
            let candidates = eligible & ranged;
            if let Some(next) = threat.select(candidates, self.seed, squared)
                && Some(next) != previous
                && squared[next as usize] <= 5000. * 5000.
                && threat.near_tie(first, next)
            {
                return Some(next);
            }
        }
        Some(first)
    }

    pub fn enhanced(&self) -> bool {
        !self.script
    }

    /// Hunters enter st398 facing +X. Both the waiting pose and all three
    /// opening clips face down that axis toward the front gate. MOT 147 is
    /// also used by later HP casts, so use the accepted slot, not the MOT.
    pub fn gate_yaw(&self, slot: u8) -> Option<u16> {
        (slot == OPENER || (slot == IDLE && !self.opened)).then_some(0xc000)
    }

    pub fn health_due(&self, hp: u32, max_hp: u32) -> bool {
        if hp == 0 || max_hp == 0 {
            return false;
        }
        let percent = u64::from(hp) * 100;
        let max = u64::from(max_hp);
        match self.phase {
            0 => percent < max * 50,
            1 => percent < max * 20,
            _ => false,
        }
    }

    /// Only confirmed completion of the second 3:55 can arm this sequence.
    /// Phase 3 is the existing wire tag for a closed HP gate, not a third cast.
    pub fn finish_health(&mut self, hp: u32, max_hp: u32) {
        if self.enhanced() && self.phase == 2 && self.active == HEALTH && hp > 0 && hp <= max_hp {
            self.phase = 3;
            self.volley = 1;
        }
    }

    pub fn no_target(&self, slot: u8, distance: f32, scale: f32, delta: i16) -> u8 {
        if slot == IDLE && self.opened {
            home::turn(distance, scale, delta)
        } else {
            IDLE
        }
    }

    /// HD 11953F24 resumes after 1:1 even if a hunter has returned.
    /// The HP request still has priority. Only custom modes may cancel
    /// a committed jump to re-engage a hunter early.
    pub fn resume_home(&self, slot: u8, hp: u32, max: u32, present: bool) -> u8 {
        if !home::turning(slot) {
            return IDLE;
        }
        let request = self.choose(slot, hp, max, 0., 0);
        if request == home::JUMP && present && (self.classic || self.enhanced()) {
            IDLE
        } else {
            request
        }
    }

    pub fn set_wall(&mut self, blocked: bool) {
        self.blocked = blocked;
    }

    pub fn set_enraged(&mut self, enraged: bool) {
        self.enraged = enraged;
    }

    pub fn packed(&self) -> u32 {
        // Active slots and their complements are disjoint, including the
        // uninitialized 0 / 255 pair. Keep enhanced snapshots byte compatible.
        let slot = if self.script {
            !self.active
        } else {
            self.active
        };
        // HD never uses the family bits. Classic uses 31 until its
        // first attack (159 is stored as 158). Enhanced is unchanged.
        let history = if self.classic && self.last == 0 {
            31
        } else if self.volley != 0 {
            VOLLEY_BITS[usize::from(self.volley - 1)]
        } else {
            self.last & 31
        };
        u32::from(self.seed)
            | (u32::from(slot) << 16)
            | (u32::from(history) << 24)
            | (u32::from(self.phase) << 29)
            | (u32::from(self.opened) << 31)
    }

    pub fn restore(&mut self, word: u32) {
        let slot = (word >> 16) as u8;
        self.script = slot == u8::MAX || valid(!slot);
        let active = if self.script { !slot } else { slot };
        self.active = if valid(active) { active } else { 0 };
        self.seed = word as u16;
        self.phase = ((word >> 29) as u8 & 3).min(if self.script { 2 } else { 3 });
        let history = (word >> 24) as u8 & 31;
        let last = IDLE + history;
        // Only a sentinel or an attack family can opt a script owner into
        // classic. Health casts, turns and mirrored aliases are not history.
        self.classic = self.script
            && (history == 31 || matches!(last,129..=132 | 134..=148 | 154 | 156 | 158));
        self.volley = if self.phase == 3 {
            VOLLEY_BITS
                .iter()
                .position(|&v| v == history)
                .map_or(0, |i| i as u8 + 1)
        } else {
            0
        };
        // Enhanced families and VOLLEY_BITS occupy disjoint codes.
        self.last = if (self.classic && history != 31) || (self.enhanced() && family(last) == last)
        {
            last
        } else {
            0
        };
        self.opened = word >> 31 != 0;
    }

    /// The GU action message carries this seed. After the opener, authoritative
    /// snapshots already contain the evolved seed, including on owner handoff.
    pub fn observe_seeded(&mut self, slot: u8, action_seed: u16) {
        if slot == OPENER && !self.opened {
            self.seed = action_seed;
        }
        self.observe(slot);
    }

    pub fn observe(&mut self, slot: u8) {
        if !valid(slot) || self.active == slot {
            return;
        }
        let previous = self.active;
        if self.enhanced() && self.phase == 2 {
            // Leaving the final cast without its terminal callback cancels
            // the follow-up. A late callback cannot arm it on an unrelated 147.
            self.phase = 3;
        }
        self.active = slot;
        // HD 10850D70 advances the scene word for each accepted request,
        // including 0:1. GU folds that bridge into a turn/retreat follow-up.
        // The extra 109 loops and 110 are motions inside one HD request.
        if matches!(slot, 150..=152 | 155) {
            return;
        }
        if !self.classic && self.opened && slot != OPENER {
            if pending(previous) && slot != IDLE {
                self.seed = script_seed(self.seed);
            }
            self.seed = script_seed(self.seed);
        }
        if slot == IDLE || pending(slot) || slot == home::JUMP {
            return;
        }
        self.opened = true;
        if self.classic && !matches!(slot, OPENER | HEALTH) {
            self.last = classic::family(slot);
            self.seed = self.seed.wrapping_mul(25173).wrapping_add(13849);
        } else if self.enhanced() {
            self.last = family(slot);
        }
        if slot == HEALTH {
            if self.phase < 2 {
                self.phase += 1;
            }
        } else if self.volley != 0 && VOLLEY[usize::from(self.volley - 1)] == slot {
            self.volley = if usize::from(self.volley) == VOLLEY.len() {
                0
            } else {
                self.volley + 1
            };
        }
    }

    // Only the decision tick may divert focus. Return the attack and its
    // actual hunter together, so a suppressed counter never changes aggro.
    pub fn counter(
        &self,
        slot: u8,
        health: (u32, u32),
        front: &Front,
        eligible: u8,
        sight: impl FnOnce(u8) -> Option<(f32, i16)>,
    ) -> Option<(u8, u8)> {
        let (hp, max) = health;
        if !self.classic
            || !self.opened
            || self.last == 142
            || hp == 0
            || max == 0
            || slot != IDLE
            || self.health_due(hp, max)
        {
            return None;
        }
        let hunter = front.ready(eligible)?;
        let (distance, yaw) = sight(hunter)?;
        let action = if yaw.unsigned_abs() <= 910 {
            142
        } else {
            TURN + 6
        };
        Front::contains(distance, yaw).then_some((hunter, action))
    }

    /// Input yaw is target minus actor, wrapping one turn at 65536.
    pub fn choose(&self, slot: u8, hp: u32, max_hp: u32, distance: f32, yaw_delta: i16) -> u8 {
        if hp == 0 || !distance.is_finite() || distance < 0. {
            return IDLE;
        }
        // Use the final cast's natural transition directly. A turn or a
        // retreat already in progress still resumes its committed attack.
        let follow = slot == HEALTH && self.active == HEALTH && self.volley == 1;
        if slot != IDLE && !pending(slot) && !follow {
            return IDLE;
        }
        if !self.opened && slot == IDLE {
            return OPENER;
        }

        // HD 1015ECD0 -> 1015ED90 tests HP on each script request, even
        // between a turn/retreat and its attack. Internal motion changes
        // (e.g. 89 -> 107, or a repeated 109) do not pass that gate.
        if self.health_due(hp, max_hp) {
            return HEALTH;
        }
        if home::turning(slot) {
            return home::JUMP;
        }
        if slot == 153 {
            return 138; // macro 20: 3:20 -> 3:52
        }

        if self.volley != 0 {
            let attack = VOLLEY[usize::from(self.volley - 1)];
            if slot == IDLE || follow {
                let id = match attack {
                    143 => 7,
                    145 => 13,
                    146 => 14,
                    138 if !self.blocked => return 153,
                    138 => 16,
                    _ => return attack,
                };
                return TURN + TURN_STRIDE * turn_index(yaw_delta) + id;
            }
            return attack;
        }

        // HD query 10 includes a range gate. Opcode 80 reuses the same
        // low five bits for nested macro 20 until a request commits.
        let wall = self.blocked && distance <= 1600.;
        let roll = if self.classic {
            usize::from(self.seed >> 11)
        } else {
            usize::from(self.seed & 31)
        };
        let action = |id, col| resolve(id, yaw_delta, wall, col);
        if slot != IDLE {
            let id = slot % TURN_STRIDE;
            return action(
                if self.classic {
                    classic::after_turn(id, distance, wall)
                } else {
                    id
                },
                roll,
            );
        }
        if self.classic
            && self.gunner
            && let Some(combo) =
                classic::combo(self.seed, distance, yaw_delta, self.enraged, self.blocked)
            && classic::family(combo) != self.last
        {
            return combo;
        }
        let row = &SELECTOR[self.enraged as usize][bucket(distance, yaw_delta)];
        let repeats = |col: usize| family(action(row[col], col)) == self.last;
        let (id, roll) = if self.classic {
            classic::select(row, self.seed, distance, self.last, yaw_delta, action)
        } else if self.enhanced() && self.last != 0 && repeats(roll) {
            // Reuse the upper bits, preserving the nested column, duplicate
            // entries and request seed. Never reroll a committed follow-up.
            let mut other = (0..row.len()).filter(|&i| !repeats(i));
            let rank = (usize::from(self.seed >> 5) * other.clone().count()) >> 11;
            let next = other.nth(rank).unwrap_or(roll);
            (row[next], next)
        } else {
            (row[roll], roll)
        };
        if has_turn(id) {
            TURN + TURN_STRIDE * turn_index(yaw_delta) + id
        } else {
            action(id, roll)
        }
    }
}

#[cfg(test)]
#[path = "ai/tests.rs"]
mod tests;
