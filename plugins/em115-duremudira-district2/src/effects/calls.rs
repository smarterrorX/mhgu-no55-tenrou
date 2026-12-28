//! Fixed HD callback events. A cue is one original draw request, not an
//! attack. Keep order when several requests share a sampled frame.
use crate::port::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pivot {
    Actor,
    Joint(u16),
    Ground(u16),
    DiveTarget,
    JawFloor,
    HornTip,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub route: usize,
    pub pivot: Pivot,
    /// None is a fixed world orientation. Some(0) uses the actor's yaw.
    pub yaw: Option<i16>,
    pub scale: f32,
}

pub fn frames(clip: u16) -> &'static [u32] {
    match clip {
        92 => &[80],
        97 => &[120, 236],
        107 => &[30],
        135 => &[60, 66, 72, 78, 84, 90, 96, 134],
        136 => &[30, 246],
        137 => &[104, 108],
        138 => &[146, 156, 162, 202, 218, 234, 250, 266, 282, 298],
        142 => &[68, 204, 360],
        _ => &[],
    }
}

/// 11225C40 uses stage 0, 1 or 2. The late-only 145 handlers compare
/// +3276 against 2 after the simulated-death prefix (1123F350 etc.).
pub fn shell(family: u16, row: u16, phase: u8) -> Option<usize> {
    let final_form = phase == 2;
    Some(match (family, row) {
        (145, 6) => {
            if final_form {
                FX_1166_37
            } else {
                FX_1163_37
            }
        }
        (145, 7) => {
            if final_form {
                FX_1168_24
            } else {
                FX_1165_24
            }
        }
        (145, 9) => {
            if final_form {
                FX_1166_34
            } else {
                FX_1163_34
            }
        }
        (145, 16) => {
            if final_form {
                FX_1166_36
            } else {
                FX_1163_36
            }
        }
        _ => return None,
    })
}

pub fn dispatch(clip: u16, frame: u32, phase: u8, mut send: impl FnMut(Cue)) {
    use Pivot::*;
    if !frames(clip).contains(&frame) {
        return;
    }
    let stage = usize::from(phase.min(2));
    let mut emit = |route, pivot, yaw, scale| {
        send(Cue {
            route,
            pivot,
            yaw,
            scale,
        })
    };
    match (clip, frame) {
        // 10DD6E00. st398 target X/Z and the actor's floor height.
        (92, 80) => emit(
            [FX_1160_20, FX_1163_20, FX_1166_20][stage],
            DiveTarget,
            None,
            1.,
        ),
        // 10DD7BD0. The second burst precedes the radial attack by four samples.
        (97, 120) => emit([FX_1160_7, FX_1163_7, FX_1166_7][stage], Actor, None, 1.5),
        (97, 236) => emit([FX_1160_6, FX_1163_6, FX_1166_6][stage], Actor, None, 1.2),
        // 10DD61F0. The mouth beam is shell 132:4. Its floor cue is distinct.
        (107, 30) => emit(
            [FX_1161_10, FX_1164_10, FX_1167_10][stage],
            JawFloor,
            Some(0),
            1.,
        ),
        // 10E59310. Seven joint-38 flashes, then the jaw's floor projection.
        (135, 134) => emit(FX_1167_35, Ground(35), None, 1.),
        (135, _) => emit(FX_1166_25, Joint(38), None, 1.),
        // 10E59AB0. At 246 only the third call is projected onto the floor.
        (136, 30) => emit(FX_1166_38, Ground(0), Some(0), 1.),
        (136, 246) => {
            emit(FX_1168_24, Joint(38), Some(0), 1.);
            emit(FX_1167_45, Joint(38), Some(0), 1.);
            emit(FX_1167_46, Ground(38), Some(0), 1.);
        }
        // 10E5ABA0. The five branches remain one emission batch.
        (137, _) => {
            emit(FX_1167_9, Ground(18), Some(0), 1.);
            if frame == 108 {
                for offset in [0, 5461, -5460, 10923, -10922] {
                    emit(FX_1167_36, Ground(18), Some(offset), 1.);
                }
                emit(FX_1166_50, Ground(18), None, 1.);
            }
        }
        // 10E5BE10. The 145:7 shell at 202 separately owns selector 24.
        (138, 146 | 156 | 162) => emit(
            if stage == 2 { FX_1168_50 } else { FX_1165_50 },
            HornTip,
            Some(0),
            1.,
        ),
        (138, 202) if stage == 2 => emit(FX_1168_14, Joint(0), Some(0), 1.),
        (138, 202) => {
            emit(FX_1165_61, Joint(0), Some(0), 1.);
            emit(FX_1165_60, Joint(38), Some(0), 1.);
        }
        (138, _) => emit(
            if stage == 2 { FX_1168_13 } else { FX_1165_13 },
            Joint(38),
            Some(0),
            1.,
        ),
        // 10E5E660
        (142, 68) => emit(FX_1166_48, Ground(0), Some(0), 1.),
        (142, 204) => {
            emit(FX_1167_42, Joint(0), Some(0), 1.);
            emit(FX_1168_53, Joint(0), Some(0), 1.);
        }
        (142, 360) => {
            emit(FX_1166_49, Joint(0), Some(0), 1.);
            emit(FX_1167_44, Joint(0), Some(0), 1.);
            emit(FX_1168_52, Joint(0), Some(0), 1.);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use super::*;
    use alloc::vec::Vec;
    fn events(clip: u16, frame: u32, phase: u8) -> Vec<Cue> {
        let mut result = Vec::new();
        dispatch(clip, frame, phase, |cue| result.push(cue));
        result
    }

    #[test]
    fn phase_changes_select_their_own_material_and_never_double_the_shell() {
        for phase in 0..=2 {
            let rows = events(138, 202, phase);
            let shell = shell(145, 7, phase).unwrap();
            assert!(rows.iter().all(|r| r.route != shell));
            assert_eq!(rows.len(), if phase == 2 { 1 } else { 2 });
            assert_eq!(shell, if phase == 2 { FX_1168_24 } else { FX_1165_24 });
            assert_eq!(
                rows[0].route,
                if phase == 2 { FX_1168_14 } else { FX_1165_61 }
            );
            assert_eq!(
                events(92, 80, phase)[0].route,
                [FX_1160_20, FX_1163_20, FX_1166_20][phase as usize]
            );
            assert_eq!(events(97, 120, phase)[0].scale, 1.5);
            assert_eq!(events(97, 236, phase)[0].scale, 1.2);
            assert_eq!(events(107, 30, phase)[0].pivot, Pivot::JawFloor);
        }
        assert_eq!(shell(145, 6, 2), Some(FX_1166_37));
        assert_eq!(shell(145, 9, 2), Some(FX_1166_34));
        assert_eq!(shell(145, 16, 2), Some(FX_1166_36));
        assert_eq!(shell(132, 6, 2), None);
    }

    #[test]
    fn direct_calls_keep_same_frame_order_and_distinct_positions() {
        let e = events(136, 246, 2);
        assert_eq!(
            e.iter().map(|c| (c.route, c.pivot)).collect::<Vec<_>>(),
            [
                (FX_1168_24, Pivot::Joint(38)),
                (FX_1167_45, Pivot::Joint(38)),
                (FX_1167_46, Pivot::Ground(38))
            ]
        );
        let e = events(137, 108, 2);
        assert_eq!(e.len(), 7);
        assert_eq!(e[0].route, FX_1167_9);
        assert_eq!(e[6].route, FX_1166_50);
        assert_eq!(
            e[1..6].iter().map(|c| c.yaw.unwrap()).collect::<Vec<_>>(),
            [0, 5461, -5460, 10923, -10922]
        );
        assert!(events(135, 133, 2).is_empty());
        assert!(events(93, 274, 0).is_empty());
        assert!(events(137, 109, 2).is_empty());
    }

    #[test]
    fn crossed_motion_markers_have_identical_order_in_hitches_and_at_high_fps() {
        for (clip, source) in [
            (92, &[80][..]),
            (97, &[120, 236]),
            (107, &[30]),
            (135, &[60, 66, 72, 78, 84, 90, 96, 134]),
            (136, &[30, 246]),
            (137, &[104, 108]),
            (138, &[146, 156, 162, 202, 218, 234, 250, 266, 282, 298]),
            (142, &[68, 204, 360]),
        ] {
            assert_eq!(frames(clip), source);
            let expected: Vec<_> = source
                .iter()
                .flat_map(|&stamp| events(clip, stamp, 2))
                .collect();
            for dt in [0.5, 1., 2., 4., 9.5, 67.] {
                let mut t = 0.;
                let mut observed = Vec::new();
                while t <= 400. {
                    let next = t + dt;
                    for &stamp in frames(clip) {
                        if t < stamp as f32 && stamp as f32 <= next {
                            observed.extend(events(clip, stamp, 2));
                        }
                    }
                    t = next;
                }
                assert_eq!(observed, expected);
            }
        }
    }
}
