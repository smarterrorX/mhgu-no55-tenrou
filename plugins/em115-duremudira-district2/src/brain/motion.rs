//! Each split identifies a point that a controller or replica can resume.
//! Positions, actual contacts and graphics are supplied by the caller.

#[path = "capture.rs"]
pub mod capture;

pub const IDLE: u8 = 128;
pub const OPENER: u8 = 129;
pub const FIRST_WAIT: u8 = 130;
pub const FIRST_ROAR: u8 = 131;
pub const COLLAPSE: u8 = 132;
pub const SUSPEND: u8 = 133;
pub const STORM: u8 = 134;
pub const ASCENT: u8 = 135;
pub const DESCENT: u8 = 136;
pub const LAND: u8 = 137;
pub const AWAKEN: u8 = 138;

pub(super) const FIRST_FACE: u8 = 139;
pub(super) const FIRST_SIDE: u8 = 141;
pub const FIRST_JUMP: u8 = 142;
pub(super) const HOME_FACE: u8 = 143;
pub(super) const HOME_SIDE: u8 = 145;
pub const HOME_JUMP: u8 = 146;
pub(super) const ICE_FACE: u8 = 147;
pub(super) const ICE_SIDE: u8 = 149;
pub(super) const CHARGE_FACE: u8 = 150;
pub(super) const CHARGE_SIDE: u8 = 152;

// 153..185 use 152 + macro. The four unreachable 05/08/18/20 macros
// leave room for the second wing, ice and dive continuations instead.
pub(super) const fn direct(id: u8) -> u8 {
    152 + id
}
pub const ICE_PREP: u8 = direct(4);
pub const ICE_RISE: u8 = direct(5);
pub(super) const SLAM: u8 = direct(6);
pub const ICE_DIVE: u8 = direct(8);
pub const AIR_WAIT: u8 = direct(10);
pub(super) const CUT: u8 = direct(13);
pub(super) const RESTORE: u8 = direct(14);
pub(super) const RIGHT: u8 = direct(18);
pub const AIR_FINISH: u8 = direct(20);
pub(super) const SPIKES: u8 = direct(21);
pub(super) const BURST: u8 = direct(25);
pub(super) const FINAL_RESTORE: u8 = direct(26);
pub(super) const ICE_BEAM: u8 = direct(27);
pub const ICE_LAND: u8 = direct(29);
pub(super) const RUSH_TURN: u8 = direct(33);
pub(super) const RUSH_CAST: u8 = 186;
pub(super) const DISCHARGE: u8 = 187;
pub(super) const WALL_FIRST: u8 = 188;
pub(super) const FOLLOW_BURST: u8 = 34;

const TURN: u8 = 189;
const TURNS: [u8; 18] = [
    6,
    7,
    9,
    10,
    11,
    12,
    13,
    16,
    19,
    21,
    22,
    23,
    25,
    27,
    30,
    31,
    32,
    FOLLOW_BURST,
];
// A voluntary 3:4 can precede the one-time HP override. Preserve the
// distinction in the action ID until both paths join the same ICE_RISE.
pub const ICE_OPTIONAL: u8 = TURN + TURNS.len() as u8 * 3;

pub(super) fn needs_turn(id: u8) -> bool {
    TURNS.contains(&id)
}

pub(super) fn turn(id: u8, facing: u8) -> u8 {
    match TURNS.iter().position(|&n| n == id) {
        Some(i) => TURN + 3 * i as u8 + facing,
        None => IDLE,
    }
}

pub(super) fn pending(slot: u8) -> Option<u8> {
    TURNS.get(usize::from(slot.checked_sub(TURN)? / 3)).copied()
}

pub(super) fn continuation(slot: u8) -> bool {
    matches!(
        slot,
        FIRST_ROAR | SUSPEND
            ..=AWAKEN | ICE_RISE | ICE_DIVE | ICE_LAND | AIR_FINISH | RUSH_CAST | capture::MISS
    )
}

// The FZ counters in 10E57890 advance once for a group-3 request,
// even when its implementation plays several MOTs.
pub(super) fn counted(slot: u8) -> bool {
    matches!(slot,
        153..=156 | 158..=159 | 161..=165 | 167..=171
        | 173..=177 | 179..=180 | 182..=184 | WALL_FIRST | ICE_OPTIONAL | 244..=246)
}

pub fn valid(slot: u8) -> bool {
    (IDLE..=capture::MISS).contains(&slot)
}

pub fn arrival(slot: u8) -> bool {
    slot == OPENER
}

pub fn airborne(slot: u8) -> bool {
    matches!(slot, ASCENT | DESCENT | ICE_RISE | ICE_DIVE)
}

pub fn protected(slot: u8) -> bool {
    matches!(
        slot,
        OPENER
            ..=FIRST_JUMP
                | ICE_PREP
                | ICE_OPTIONAL
                | ICE_RISE
                | ICE_DIVE
                | ICE_LAND
                | AIR_WAIT
                | AIR_FINISH
                | 174..=176
                | RESTORE
                | DISCHARGE
                | FINAL_RESTORE
                | RUSH_TURN
                | RUSH_CAST
                | capture::FIRST..=capture::MISS
    )
}

pub fn home(slot: u8) -> bool {
    matches!(slot, FIRST_FACE..=CHARGE_SIDE)
}

pub fn turning(slot: u8) -> bool {
    matches!(slot, FIRST_FACE..=FIRST_SIDE | HOME_FACE..=HOME_SIDE | ICE_FACE..=CHARGE_SIDE)
        || (TURN..ICE_OPTIONAL).contains(&slot)
}

fn face_index(slot: u8) -> u8 {
    match slot {
        FIRST_FACE..=FIRST_SIDE => slot - FIRST_FACE,
        HOME_FACE..=HOME_SIDE => slot - HOME_FACE,
        ICE_FACE..=ICE_SIDE => slot - ICE_FACE,
        CHARGE_FACE..=CHARGE_SIDE => slot - CHARGE_FACE,
        TURN.. => (slot - TURN) % 3,
        _ => 0,
    }
}

/// HD 10DD4070 owns MOT 11. It is already in progress when a hunter
/// trips the gate. The accepted action begins with 10DD41F0 (MOT 120).
pub const SKY_WAIT: u16 = 11;
pub const SKY_END: f32 = 64.;

pub fn admitted(played: f32, ended: bool, tracked: f32, distance: f32) -> bool {
    (ended || played >= SKY_END) && (tracked >= 1800. || distance <= 3000.)
}

pub fn clips(slot: u8) -> &'static [u16] {
    match slot {
        IDLE | FIRST_WAIT => &[31],
        OPENER => &[120, 93],
        FIRST_ROAR => &[122],
        COLLAPSE => &[68],
        SUSPEND..=ASCENT => &[],
        DESCENT | ICE_DIVE => &[118],
        LAND => &[141],
        AWAKEN => &[108],
        FIRST_JUMP | HOME_JUMP => &[121],
        153 => &[89, 107],
        154 => &[90],
        155 => &[91],
        ICE_PREP | ICE_OPTIONAL => &[92],
        ICE_RISE => &[128, 116, 117],
        SLAM => &[96],
        159 => &[94, 47, 48],
        161 => &[97],
        AIR_WAIT => &[98],
        163 => &[99, 123, 124],
        164 => &[100],
        CUT => &[101],
        RESTORE => &[106, 108],
        167 => &[25, 26],
        168 => &[55],
        169 => &[77],
        RIGHT => &[56],
        171 => &[46],
        AIR_FINISH => &[114],
        SPIKES | WALL_FIRST => &[82],
        174 => &[87, 88],
        175 => &[10, 125, 70],
        176 => &[78, 80],
        BURST => &[135],
        FINAL_RESTORE => &[136],
        ICE_BEAM => &[137],
        180 => &[138],
        ICE_LAND => &[119],
        182 => &[140],
        183 => &[131, 132],
        184 => &[133, 134],
        RUSH_TURN => &[7],
        RUSH_CAST => &[142],
        DISCHARGE => &[93],
        capture::FIRST..=capture::MISS => capture::clips(slot),
        _ if turning(slot) => match face_index(slot) {
            0 => &[7],
            1 => &[104],
            _ => &[105],
        },
        _ => &[],
    }
}

// HD 10DD4390 supplies the base turns. MOT 98 has its own cap in
// 10DD7F00. The remaining five ranges come from 117D15C0.
pub fn turn_window(clip: u16) -> Option<(f32, f32)> {
    Some(match clip {
        7 => (0., 40.),
        104 | 105 => (2., 46.),
        111 | 112 => (16., 60.),
        89 => (128., 172.),
        98 => (188., 240.),
        99 => (76., 106.),
        123 => (30., 52.),
        124 => (30., 64.),
        _ => return None,
    })
}

#[cfg(test)]
pub fn turn_limit(slot: u8) -> u16 {
    // Half a revolution / number of HD steps in the shortest applicable
    // interval. The caller also clips to the frozen target on this entry.
    match slot {
        _ if turning(slot) && face_index(slot) == 0 => 547,
        _ if turning(slot) || slot == 153 => 1490,
        AIR_WAIT => 91,
        163 => 2979,
        _ => 0,
    }
}

/// Advance at most the yaw debt for this MOT interval. The actor samples
/// the target once on entry. For 1:1, 10DD4390 divides the *initial* angle
/// by the duration, so dividing current debt by remaining time also works
/// after a handoff. 1085EC90 instead budgets a half-turn for each of the
/// four attack windows. Integrate the budget before rounding to GU units.
pub fn turn_step(slot: u8, clip: u16, sample: f32, delta: i16, frames: f32) -> u16 {
    turn_interval(slot, clip, sample, sample + frames, delta, 1.)
}

pub fn turn_interval(slot: u8, clip: u16, sample: f32, now: f32, delta: i16, speed: f32) -> u16 {
    if !sample.is_finite() || sample < 0. || !now.is_finite() || now <= sample || delta == 0 {
        return 0;
    }
    let Some((start, end)) = turn_window(clip) else {
        return 0;
    };
    let from = sample.max(start);
    let to = now.min(end);
    if to <= from {
        return 0;
    }
    let debt = delta.unsigned_abs();
    if (slot, clip) == (AIR_WAIT, 98) {
        // 10DD8067 / Vita 81AE10B0: 0x5b per 30 Hz update. Two MOT
        // samples per source tick at 1x. Round cumulative budgets so
        // fractional frames cannot repeatedly claim the same residual.
        if !speed.is_finite() || speed <= 0. {
            return 0;
        }
        let cap = |at: f32| ((at - start) * 91. / (2. * speed) + 0.5) as u16;
        return debt.min(cap(to) - cap(from));
    }
    if (turning(slot) || matches!(slot, 244..=246)) && clips(slot).first() == Some(&clip) {
        let amount = (f32::from(debt) * (to - from) / (end - from) + 0.5) as u16;
        return amount.min(debt);
    }
    if !matches!(
        (slot, clip),
        (153, 89) | (163, 99 | 123 | 124) | (247..=252, 111 | 112)
    ) {
        return 0;
    }
    let budget = |at: f32| (32768. * (at - start) / (end - start) + 0.5) as u16;
    debt.min(budget(to) - budget(from))
}

/// Minimum elapsed GU frames, independent of rage and playback rate.
/// The three long countdowns compare the value before decrementing.
pub fn hold_frames(slot: u8) -> u16 {
    match slot {
        IDLE => 2,
        FIRST_WAIT => 120,
        SUSPEND | ASCENT | DESCENT | ICE_DIVE => 302,
        STORM => 522,
        ICE_PREP | ICE_OPTIONAL => 180,
        AIR_WAIT => 420,
        _ => 0,
    }
}

pub fn ready(slot: u8, done: bool, elapsed: f32, landed: bool) -> bool {
    if !valid(slot) || !elapsed.is_finite() || elapsed < 0. {
        return false;
    }
    let expired = elapsed >= f32::from(hold_frames(slot));
    match slot {
        IDLE | SUSPEND..=ASCENT => expired,
        DESCENT | ICE_DIVE => landed || (expired && done),
        _ => expired && done,
    }
}

// 10DD4CF0 and 10DD6F50 use the *remaining* displacement at each step.
// Interpolate the two adjacent source results, not a straight-line fall.
fn remaining(elapsed: f32, ticks: u16) -> f32 {
    if !elapsed.is_finite() || elapsed <= 0. {
        return 1.;
    }
    let at = (elapsed * 0.5).min(f32::from(ticks));
    let step = at as u16;
    let mut y = 1.;
    for k in 1..=step {
        y *= f32::from(ticks - k) / f32::from(ticks);
    }
    y * (1. - (at - f32::from(step)) * (f32::from(step) + 1.) / f32::from(ticks))
}

pub fn descent_height(elapsed: f32) -> f32 {
    6000. * remaining(elapsed, 150)
}

pub fn rise_fraction(elapsed: f32) -> f32 {
    1. - remaining(elapsed, 28)
}

/// Authored yaw, distinct from aiming. 111A8510 tests [start+2, end+2)
/// at the 30 Hz update, so the equivalent sample integral is [start,end].
/// 10E5D5C0 tests [92,148) directly and rotates 390 degrees in 28 ticks.
/// Integrate before quantization so odd GU frames, skipped samples and a
/// following replica all converge without spending the same turn twice.
pub fn spin_delta(clip: u16, before: f32, after: f32) -> i32 {
    if !before.is_finite() || !after.is_finite() || after <= before {
        return 0;
    }
    let turn = |start: f32, end: f32, degrees: f32| {
        let part = |at: f32| {
            let fraction = ((at - start) / (end - start)).clamp(0., 1.);
            (fraction * (degrees * (65536. / 360.)) + 0.5) as i32
        };
        part(after) - part(before)
    };
    match clip {
        82 => turn(82., 122., 210.),
        87 => turn(24., 34., 90.) - turn(42., 74., 180.),
        94 => turn(122., 142., 180.),
        96 => turn(108., 156., 270.) + turn(208., 248., 90.),
        100 => turn(180., 208., 180.),
        101 => turn(96., 132., 246.) - turn(156., 192., 156.),
        113 => turn(16., 90., 180.),
        125 => -turn(192., 252., 180.),
        140 => turn(90., 146., 390.),
        _ => 0,
    }
}
