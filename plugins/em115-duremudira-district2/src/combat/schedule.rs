//! CEnemy145 callbacks. The first two columns are MOT and sample, never AI
//! slot and render frame. Family 132 calls pass row in EDX, timer on stack.
pub const BODY: &[(u16, u32, u16, u16, bool)] = &[
    // (clip, stamp, row, callback ticks at 30 Hz, secondary channel)
    (55, 52, 13, 14, false),
    (56, 52, 18, 14, false),
    (77, 46, 10, 13, false),
    (78, 84, 10, 6, false),
    (82, 82, 10, 17, false),
    (88, 64, 10, 37, false),
    (91, 256, 17, 4, false),
    (91, 264, 11, 5, false),
    (91, 264, 12, 5, true),
    (94, 102, 10, 33, false),
    (94, 102, 12, 33, true),
    (96, 96, 10, 16, false),
    (96, 132, 11, 10, false),
    (96, 132, 12, 10, true),
    (100, 102, 13, 6, false),
    (100, 102, 14, 6, true),
    (100, 114, 12, 4, false),
    (100, 182, 12, 17, true),
    (100, 200, 10, 11, false),
    (101, 102, 10, 5, false),
    (101, 156, 10, 11, false),
    (104, 4, 18, 14, false),
    (105, 4, 13, 14, false),
    (108, 186, 17, 6, false),
    (109, 2, 19, 19, false),
    (111, 2, 10, 24, false),
    (112, 2, 10, 24, false),
    (113, 88, 20, 19, false),
    (114, 106, 10, 4, false),
    (120, 2, 10, 30, false),
    (121, 44, 10, 30, false),
    (125, 318, 10, 4, false),
];

// HD 11225D90 dispatches em145 to 11225EB0. Both contacts credit row 3.
// The ±200 lateral offset is in the monster's yaw frame, not the wing axis.
pub const WINGS: &[(u16, u32, f32, f32)] = &[
    (90, 390, 0., 0.),
    (97, 310, 0., 0.),
    (101, 336, 0., 0.),
    (107, 140, 0., 0.),
    (108, 236, 0., 0.),
    (114, 214, 0., 0.),
    (124, 182, 0., 0.),
    (132, 210, 0., 0.),
    (134, 210, 0., 0.),
    (135, 264, 200., 0.),
    (136, 406, 0., 0.),
    (137, 246, 0., -200.),
];
