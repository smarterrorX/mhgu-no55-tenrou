//! em145 District II. Only the owner proposes requests; every peer commits
//! an accepted entry once. GU slots also identify the pending FZ command.
#[path = "brain/motion.rs"]
mod motion;
pub use motion::*;

use crate::port;

/// Only these three turns consult rear cover. No terrain query while
/// handing a timed airborne sequence directly to its landing animation.
pub fn needs_rear_probe(slot: u8, distance: f32) -> bool {
    (0.0..=port::REAR_CHECK).contains(&distance) && matches!(pending(slot), Some(25 | 31 | 32))
}

/// Distance is horizontal. Yaw is (target - current) in signed GU units.
/// The native selector tests rear cover, not a generic line-of-sight bit.
#[derive(Clone, Copy)]
pub struct Input {
    pub slot: u8,
    pub hp: i32,
    pub max_hp: i32,
    pub distance: f32,
    pub yaw: i16,
    pub rear_blocked: bool,
    pub ranged: bool,
    pub target: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Brain {
    seed: u16,
    stage: u8,
    charge: u8,
    counted: u8,
    bonus: u8,
    ice_used: bool,
    // Recomputed from the current arena position before each decision.
    away: bool,
}

// HD 10DD26E0, 10850D70. GU supplies the first action seed. The original
// global scene word is not shared by the two games.
fn advance(seed: u16) -> u16 {
    (176 * u32::from((seed % 65363).max(1)) % 65363) as u16
}

fn facing(yaw: i16) -> u8 {
    match yaw {
        -10923..=10923 => 0,
        ..0 => 1,
        _ => 2,
    }
}

/// Several scripts first replace the hunter by the arena's map point.
/// Select the animation using that point as well as aiming at it.
pub fn face_home(slot: u8, delta: i16) -> u8 {
    let side = facing(delta);
    match slot {
        FIRST_FACE..=FIRST_SIDE => FIRST_FACE + side,
        HOME_FACE..=HOME_SIDE => HOME_FACE + side,
        ICE_FACE..=ICE_SIDE => ICE_FACE + side,
        CHARGE_FACE..=CHARGE_SIDE => CHARGE_FACE + side,
        _ => slot,
    }
}

fn at_fraction(hp: i32, maximum: i32, numerator: i64) -> bool {
    3 * i64::from(hp) <= numerator * i64::from(maximum)
}

impl Brain {
    pub fn opened(&self) -> bool {
        self.seed != 0
    }

    pub fn phase(&self) -> u8 {
        self.stage
    }

    /// Native +3269. It is a four-value scale, not a charge count.
    pub fn charge(&self) -> u8 {
        self.charge
    }

    pub fn charged(&self) -> bool {
        self.charge == 6
    }

    pub fn set_home_distance(&mut self, distance: f32) {
        self.away = distance.is_finite() && distance > 1000.;
    }

    /// HD 10DD6090 applies rage speed and then adds the conditional bonus.
    /// 10E58440 forces 1.2 during the first motion of 3:45, then 1.0.
    pub fn speed(&self, slot: u8) -> f32 {
        if slot == RUSH_TURN {
            return 1.2;
        }
        if matches!(slot, RUSH_CAST | CUT | OPENER) {
            return 1.;
        }
        let base = if self.phase() == 0 {
            1.
        } else {
            port::RAGE_SPEED
        };
        if self.bonus == 0 {
            base
        } else {
            base + port::BONUS_SPEED
        }
    }

    /// +3269 and the cooldowns advance only at source action boundaries.
    /// A selector retry must not consume a random word or a health phase.
    pub fn observe(&mut self, slot: u8, seed: u16) {
        if !valid(slot) {
            return;
        }
        if !self.opened() {
            if slot != OPENER {
                return;
            }
            self.seed = advance(seed);
            self.charge = 6;
            return;
        }
        if slot == OPENER {
            return;
        }
        // Split internal MOTs of a single 05 request do not advance RNG.
        if !continuation(slot) {
            self.seed = advance(self.seed);
        }
        // Each attempt bundles one turn request and one attack request.
        if capture::attempt(slot) {
            self.seed = advance(self.seed);
        }
        match slot {
            FIRST_ROAR => self.stage = 1,
            COLLAPSE => {
                self.charge = 0;
                self.counted = 0;
            }
            ASCENT => self.charge = 6,
            DESCENT => {
                self.stage = 2;
                self.charge = 6;
            }
            RESTORE | DISCHARGE | FINAL_RESTORE => {
                self.counted = 0;
                self.bonus = port::BONUS_COUNT;
                if slot == RESTORE {
                    self.charge = match self.charge {
                        0 => 4,
                        4 => 5,
                        _ => 6,
                    };
                }
            }
            _ => {}
        }
        if counted(slot) {
            if slot == ICE_PREP {
                self.ice_used = true;
            }
            self.counted = (self.counted + 1).min(port::BONUS_EVERY);
            self.bonus = self.bonus.saturating_sub(1);
        }
    }

    /// Idempotent on a repeated sample or an owner handoff. During the
    /// non-MOT STORM segment pass clip 0 and its elapsed GU frames.
    pub fn progress(&mut self, clip: u16, sample: f32) {
        if !self.opened() || !sample.is_finite() {
            return;
        }
        match clip {
            93 if sample >= 374. => self.charge = 0,
            136 if sample >= 258. => self.charge = 6,
            0 if sample >= 460. && self.stage == 1 => self.charge = 6,
            _ => {}
        }
    }

    /// The three phases share an EMD selector family, not a GU rage toggle.
    /// Reject a failed 0x14 or callback 2 by incrementing the original column
    /// (HD 108696D0 opcode 84). A full sweep is sufficient for a 32-entry band.
    fn pick(&self, distance: f32, yaw: i16, ranged: bool) -> Option<u8> {
        let table = match self.stage {
            0 => 0,
            1 => 1,
            _ if self.charged() => 3,
            _ => 2,
        };
        let band = port::DISTANCES.partition_point(|&limit| distance > limit);
        let row = &port::SELECTOR[2 * table + usize::from(self.bonus > 0)][band];
        // One in eight ordinary far-range gunner decisions can prefer a
        // ranged response already in this phase's PC table. No extra RNG,
        // no retarget, no change to HP interrupts or committed sequences.
        if ranged && band >= 3 && (self.seed >> 5) & 7 == 1 {
            for offset in 0..row.len() {
                let id = row[(usize::from(self.seed) + offset) & 31];
                if matches!(id, 7 | 10 | 23) {
                    return Some(id);
                }
            }
        }
        let angle = yaw.unsigned_abs();
        for attempt in 0..row.len() {
            let id = row[(usize::from(self.seed) + attempt) & 31];
            let accept = match id {
                2 => angle < 10923,
                3 => angle >= 16384,
                4 => self.away,
                17 => angle >= 5461,
                _ => true,
            };
            if accept {
                return Some(id);
            }
        }
        None
    }

    fn recovery(&self) -> u8 {
        if self.charged() {
            DISCHARGE
        } else if self.stage == 2 {
            FINAL_RESTORE
        } else {
            RESTORE
        }
    }

    // HD 10E5FDE0. FZ uses a scene random stream distinct from the
    // 32-way selector. Derive the branch from the synchronized seed.
    fn follow(&self, macro_id: u8, input: Input) -> u8 {
        let blast = if self.stage == 2 && !self.charged() {
            SLAM
        } else {
            BURST
        };
        match macro_id {
            16 if input.yaw < 0 && input.yaw != i16::MIN => RIGHT,
            25 | 31 | 32 if input.distance <= port::REAR_CHECK && input.rear_blocked => {
                let draw = (advance(self.seed) % 100) as u8;
                let [first, second] = port::WALL_CHANCES;
                if draw < first {
                    if macro_id == 25 { WALL_FIRST } else { SPIKES }
                } else if draw < first + second {
                    ICE_BEAM
                } else if macro_id == 25 {
                    blast
                } else {
                    direct(macro_id)
                }
            }
            25 | FOLLOW_BURST => blast,
            _ => direct(macro_id),
        }
    }

    pub fn choose(&self, input: Input) -> u8 {
        let Input {
            slot,
            hp,
            max_hp,
            distance,
            yaw,
            target,
            ..
        } = input;
        if !valid(slot) || hp <= 0 || max_hp <= 0 {
            return IDLE;
        }
        let tracked = target && distance.is_finite() && distance >= 0.;
        if !self.opened() {
            return if tracked { OPENER } else { IDLE };
        }

        // These are substeps, never new target checks. A cart or a move
        // across the threshold during 0:3 must not skip the first roar.
        match slot {
            FIRST_FACE..=FIRST_SIDE => return FIRST_JUMP,
            FIRST_JUMP => return FIRST_WAIT,
            FIRST_WAIT => return FIRST_ROAR,
            COLLAPSE..=LAND => return slot + 1,
            ICE_PREP | ICE_OPTIONAL => return ICE_RISE,
            ICE_RISE => return ICE_DIVE,
            ICE_DIVE => return ICE_LAND,
            AIR_WAIT => return AIR_FINISH,
            RUSH_TURN => return RUSH_CAST,
            _ => {}
        }
        // Ignore distance and angle during HP interrupts. An absolute
        // half-health attack in 10E57890 is a separate one-use override.
        if self.stage == 0 && at_fraction(hp, max_hp, 2) {
            return FIRST_FACE + facing(yaw);
        }
        if self.stage == 1 && at_fraction(hp, max_hp, 1) {
            return COLLAPSE;
        }

        // The last miss always recovers, even if the target just carted.
        if matches!(slot, 251 | 252) {
            return capture::MISS;
        }
        if !tracked {
            return match slot {
                HOME_FACE..=HOME_SIDE => HOME_JUMP,
                HOME_JUMP => IDLE,
                _ if self.away => HOME_FACE + facing(yaw),
                _ => IDLE,
            };
        }
        // Only macro 14 invokes descriptor +4[0]. No selector weight or
        // free-standing occurrence of MOT 93 can launch this pursuit.
        if matches!(slot, RESTORE | FINAL_RESTORE | DISCHARGE) {
            return capture::FIRST + facing(yaw);
        }
        if let Some(next) = capture::retry(slot, self.stage, yaw) {
            return next;
        }
        let force_ice = self.stage == 1 && !self.ice_used && self.bonus == 0 && hp <= port::ICE_HP;
        let face = facing(yaw);
        match slot {
            ICE_FACE..=ICE_SIDE => return if force_ice { ICE_PREP } else { ICE_OPTIONAL },
            CHARGE_FACE..=CHARGE_SIDE => return if force_ice { ICE_PREP } else { self.recovery() },
            WALL_FIRST => return turn(FOLLOW_BURST, face),
            _ => {}
        }
        if let Some(id) = pending(slot) {
            return if force_ice {
                ICE_PREP
            } else {
                self.follow(id, input)
            };
        }
        if slot != IDLE {
            return IDLE;
        }
        if force_ice {
            return ICE_PREP;
        }
        if self.counted >= port::BONUS_EVERY {
            return CHARGE_FACE + face;
        }
        match self.pick(distance, yaw, input.ranged) {
            None => IDLE,
            Some(4) => ICE_FACE + face,
            Some(id) if needs_turn(id) => turn(id, face),
            Some(id) => self.follow(id, input),
        }
    }

    /// A type-1 frame is serialized before observe. Type 9 can only
    /// describe the accepted action after its entry. Never admit a
    /// post-transition state as the input of the same transition.
    pub fn accepts(&self, slot: u8, opened: bool, entry: bool, targeted: bool) -> bool {
        if !valid(slot) || self.opened() != opened {
            return false;
        }
        if !opened {
            return slot == IDLE || (entry && slot == OPENER && targeted);
        }
        match slot {
            OPENER => !entry && self.stage == 0 && matches!(self.charge, 0 | 6),
            FIRST_WAIT | FIRST_FACE..=FIRST_JUMP => self.stage == 0,
            FIRST_ROAR => self.stage == u8::from(!entry),
            COLLAPSE..=ASCENT => self.stage == 1,
            DESCENT => self.stage == if entry { 1 } else { 2 },
            LAND | AWAKEN => self.stage == 2,
            capture::FIRST..=capture::MISS => {
                let initial = entry && slot <= 246;
                let cost = u8::from(!initial);
                (targeted || slot == capture::MISS)
                    && (!matches!(slot, 249 | 250) || self.stage > 0)
                    && self.counted == cost
                    && self.bonus == port::BONUS_COUNT - cost
            }
            DISCHARGE if entry => {
                targeted && self.charged() && self.counted == port::BONUS_EVERY && self.bonus == 0
            }
            DISCHARGE => {
                matches!(self.charge, 0 | 6) && self.counted == 0 && self.bonus == port::BONUS_COUNT
            }
            _ => true,
        }
    }

    /// A later owner sample is not a local MOT cursor. Keep charge until
    /// the local callback consumed 93:374 (after firing), 136:258 or the
    /// storm clock. Retain the owner's RNG and counters for handoff.
    pub fn sync_sample(&mut self, sample: Self) -> bool {
        if sample.stage != self.stage || sample.opened() != self.opened() {
            return false;
        }
        *self = Self {
            charge: self.charge,
            ..sample
        };
        true
    }

    /// No pointers, owner indices, target coordinates or floating-point
    /// timers travel in this word. The transport owns the accepted slot.
    pub fn packed(&self) -> u32 {
        let tier = if self.charge == 0 { 0 } else { self.charge - 3 };
        u32::from(self.seed)
            | u32::from(self.stage) << 16
            | u32::from(tier) << 18
            | u32::from(self.counted) << 20
            | u32::from(self.bonus) << 24
            | u32::from(self.ice_used) << 27
            | u32::from(self.opened()) << 28
    }

    pub fn restore(word: u32) -> Option<Self> {
        if word == 0 {
            return Some(Self::default());
        }
        let seed = word as u16;
        let stage = (word >> 16) as u8 & 3;
        let tier = (word >> 18) as u8 & 3;
        let counted = (word >> 20) as u8 & 15;
        let bonus = (word >> 24) as u8 & 7;
        if word >> 28 != 1
            || !(1..65363).contains(&seed)
            || stage > 2
            || counted > port::BONUS_EVERY
            || bonus > port::BONUS_COUNT
        {
            return None;
        }
        Some(Self {
            seed,
            stage,
            charge: if tier == 0 { 0 } else { tier + 3 },
            counted,
            bonus,
            ice_used: word & (1 << 27) != 0,
            away: false,
        })
    }
}
