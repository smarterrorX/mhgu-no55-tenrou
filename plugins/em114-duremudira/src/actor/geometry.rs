//! Local conversions for PC HD's angle conventions. One turn is 65536 units.
use mhgu_sdk::geometry::{Angle, Bearing};

// Add half a unit before truncation, including for negative angles.
pub(crate) fn angle(y: f32, x: f32) -> Angle {
    let units = libm::atan2f(y, x) * (65536. / core::f32::consts::TAU);
    Angle::from_units((units + 0.5) as i32 as u16)
}

// 10855830 normalizes the horizontal vector, measures from -X, then
// subtracts a quarter turn. Rounding after the offset changes EMD ties.
pub(super) fn bearing(from: [f32; 3], to: [f32; 3]) -> Bearing {
    let (x, z) = (from[0] - to[0], from[2] - to[2]);
    let distance = libm::sqrtf(x * x + z * z);
    let scale = if distance > 0. { 1. / distance } else { 0. };
    Bearing {
        distance,
        yaw: angle(-z * scale, x * scale).offset(-0x4000),
    }
}

// 1015EF80 corrects a windup in the positive direction on an exact
// half-turn. 10DD4390 uses the negative side for the separate turn clip.
pub(super) fn track(yaw: Angle, goal: Angle, step: u16) -> Angle {
    if yaw.delta_to(goal) == i16::MIN {
        yaw.offset(i32::from(step))
    } else {
        yaw.step_toward(goal, step)
    }
}

// HD 10220DA0, 1021E7E0 and 1021EAA0 follow joint 49 for the
// lifetime of SDT 50. Shape 121 rotates (0,0,-800) by X then Y,
// dropping roll. Transforming -Z directly gives a different sweep.
pub(super) fn wing_capsule(m: [f32; 16]) -> Option<[f32; 6]> {
    let axis_z = |i: usize| {
        let len = libm::sqrtf(m[i] * m[i] + m[i + 1] * m[i + 1] + m[i + 2] * m[i + 2]);
        (len > 0.).then(|| m[i + 2] / len)
    };
    let sy = (-axis_z(0)?).clamp(-1., 1.);
    let cy = libm::sqrtf(1. - sy * sy);
    let (sp, cp) = if cy == 0. {
        (0., 1.)
    } else {
        angle(axis_z(4)?, axis_z(8)?).sin_cos()
    };
    let (sy, cy) = angle(sy, cy).sin_cos();
    let (x, y, z) = (m[12], m[13], m[14]);
    Some([
        x,
        y,
        z,
        x - 800. * cp * sy,
        y + 800. * sp,
        z - 800. * cp * cy,
    ])
}
