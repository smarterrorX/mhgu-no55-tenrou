//! Direct Tower route. Source st414 connects to the st398 guardian arena.
use super::*;
pub(super) mod lighting;
pub(super) mod surface;
pub(super) mod supply;

pub(super) const CAMP: AreaSource = AreaSource {
    id: 414,
    shift: [-3900.0, 0.0, -15750.0],
};
pub(super) const ARENA: AreaSource = AreaSource {
    id: 398,
    shift: [-10958.0, 0.0, -15993.0],
};
// The guardian chamber includes an extra 3,200-unit corridor to the stairs.
pub(super) const ARENA_SPAN: i16 = 15000;
const ARENA_SCALE: f32 = A01_DETAIL_PX_PER_UNIT * MINIMAP_HALF_SPAN as f32 / ARENA_SPAN as f32;
// Quest 23649, all six variants, area move at 0x8E0. Its centre is
// behind the door. The near edge covers the straight path from the box.
const GATE: [f32; 3] = [7334.0, -64.0, 15987.0];
const GATE_RADIUS: f32 = 1333.0;
// NSO 1160 mesh 3 is the emblem on the door. Use the centre of the
// timber, not the offset area trigger. One hunter length here is 170.
const DOOR_XZ: [f32; 2] = [6429., 16000.];
const CART_LANDING: [f32; 2] = [DOOR_XZ[0] - 8. * 170., DOOR_XZ[1]];
// GU starts action 0x200 at the first SIPosition. Its ride and dismount
// travel about (+1244, -35) when facing +X, before per-slot offsets.
const CART_ORIGIN: [f32; 2] = [CART_LANDING[0] - 1244., CART_LANDING[1] + 35.];

// In st398 the door and its overlays are part of the same NSO as the
// surrounding architecture, unlike the standalone props in Ancient Ruins.
pub(super) fn gate_mesh(nso: u32, mesh: u32) -> bool {
    nso == 1154 && matches!(mesh, 6 | 7 | 16 | 13)
}

pub(super) fn gate_obstacle(pac: &StagePac) -> Result<DestructibleObstacle> {
    // HITS conditional group 10 is a pair of walls at X=15231 and X=15541.
    // Exclude them from static collision and keep them in GU's intact group.
    let walls: Vec<_> = pac
        .wall_hits
        .triangles
        .iter()
        .filter(|t| t.cond_group() == 10)
        .map(|t| t.vertices.map(|v| shift_pos(v, ARENA.shift)))
        .collect();
    ensure!(walls.len() == 4, "st398 conditional exit walls changed");
    Ok(DestructibleObstacle {
        nso_id: 1154,
        group_id: 1,
        center_xz: [4542.0, -493.0],
        min_y: 0.0,
        max_y: 1424.0,
        radius: 350.0,
        walls,
    })
}

// Retain the full PC boundary. A second layer outside each active face
// catches fast movement at wall junctions and extends beyond the wall crest.
// Door walls are excluded, so this layer never blocks the path to the stairs.
pub(super) fn reinforce_walls(walls: &mut Vec<StageCollisionTriangle>, pac: &StagePac) {
    for t in &pac.wall_hits.triangles {
        if t.attr != 0x0101_0000 || t.normal[1].abs() >= 0.75 {
            continue;
        }
        let v = t.vertices.map(|p| {
            let [x, y, z] = shift_pos(p, ARENA.shift);
            [
                x - t.normal[0] * 96.0,
                if y > 0.0 { 11000.0 } else { -1600.0 },
                z - t.normal[2] * 96.0,
            ]
        });
        if non_degenerate(&v) {
            walls.push(StageCollisionTriangle {
                v,
                stage_index: 0,
                surface_attr: WALL_SURFACE_ATTR,
            });
        }
    }
}

pub(super) fn stage_info(
    camp: &mut StagePac,
    arena: &StagePac,
    dat: &Path,
) -> Result<(StageInfoSet, StageInfoSet)> {
    let camp_y = snap_ground_y(&camp.ground_hits, 1484.0, 15503.0, "st414 entrance")?;
    let arena_y = snap_ground_y(&arena.ground_hits, 7442.0, 16006.0, "st398 entrance")?;
    let floor = snap_ground_y(&arena.ground_hits, 10958.0, 15993.0, "st398 guardian")?;
    ensure!(floor.abs() < 0.1, "st398 guardian floor changed to {floor}");
    let start = shift_pos([1484.0, camp_y, 15503.0], CAMP.shift);
    let [x, z] = CART_ORIGIN;
    let cart_y = snap_ground_y(&camp.ground_hits, x, z, "st414 cart")?;
    let cart = shift_pos([x, cart_y, z], CAMP.shift);
    for i in 0..=16 {
        let [x, z] = std::array::from_fn(|j| {
            CART_ORIGIN[j] + (CART_LANDING[j] - CART_ORIGIN[j]) * i as f32 / 16.
        });
        let y = snap_ground_y(&camp.ground_hits, x, z, "st414 cart path")?;
        ensure!((cart_y - y).abs() < 0.1, "st414 cart path obstructed");
    }
    let arrival = shift_pos([7442.0, arena_y, 16006.0], ARENA.shift);

    // Quest 23649: 0xA40 arrives in st414 at (1484, 0, 15503). The 0x8E0
    // cylinder extends from X=6001 through the door at X=6363. Keep the
    // reachable part of the trigger on the corridor side of the wall.
    let gate = shift_pos(GATE, CAMP.shift);
    let camp_sis = StageInfoSet {
        default_spawn: SiSpawn {
            pos: start,
            pad: 0,
            angle: 0x4000,
        },
        acts: vec![supply::place(camp, dat)?],
        area_moves: vec![SiAreaMove::new(1, gate, GATE_RADIUS, 1545.0)],
        area_appears: vec![
            SiAreaAppear::new(0xff, cart, 0x4000),
            SiAreaAppear::new(1, start, 0x4000),
        ],
        sun_shades: vec![],
    };
    let arena_sis = StageInfoSet {
        default_spawn: SiSpawn {
            pos: arrival,
            pad: 0,
            angle: 0x4000,
        },
        acts: vec![],
        area_moves: vec![],
        area_appears: vec![
            SiAreaAppear::new(0, arrival, 0x4000),
            SiAreaAppear::new(0xff, arrival, 0x4000),
        ],
        sun_shades: vec![],
    };
    Ok((camp_sis, arena_sis))
}

// Two distant mountain passes behind the broken wall use the same ochre
// texture. Keep them in the warm haze outside the dark, broken wall.
pub(super) fn cliff_color([r, g, b, alpha]: [u8; 4]) -> [u8; 4] {
    let luma = 0.21 * r as f32 + 0.72 * g as f32 + 0.07 * b as f32;
    [
        (63.0 + luma * 0.31).round() as u8,
        (46.0 + luma * 0.264).round() as u8,
        (45.0 + luma * 0.258).round() as u8,
        alpha,
    ]
}

fn draw_floor(grid: &PlayableGrid, center: (f32, f32), scale: f32, offset: (i32, i32)) -> Vec<u8> {
    let mut pixels = vec![0; 256 * 256 * 4];
    for z in 0..256 {
        for x in 0..256 {
            let sample = |dx: f32, dz: f32| {
                grid.contains_world(
                    (x as f32 + 0.5 + dx - center.0) / scale - offset.0 as f32,
                    (z as f32 + 0.5 + dz - center.1) / scale - offset.1 as f32,
                )
            };
            let color = if sample(0.0, 0.0) {
                [164, 193, 219, 215]
            } else if sample(1.0, 0.0) || sample(-1.0, 0.0) || sample(0.0, 1.0) || sample(0.0, -1.0)
            {
                [20, 40, 62, 235]
            } else {
                continue;
            };
            let i = (z * 256 + x) * 4;
            pixels[i..i + 4].copy_from_slice(&color);
        }
    }
    pixels
}

pub(super) fn minimap(
    camp: &PlayableGrid,
    arena: &PlayableGrid,
    camp_sis: &StageInfoSet,
    arena_sis: &StageInfoSet,
) -> Result<Minimap> {
    let portal = &camp_sis.area_moves[0];
    // Keep the minimap arrow on walkable ground inside the area move.
    let gate = [6170. + CAMP.shift[0], portal.pos[1], portal.pos[2]];
    let cart = camp_sis.area_appears[0].pos;
    let entrance = arena_sis.default_spawn.pos;
    ensure!(
        camp.contains_world(camp_sis.default_spawn.pos[0], camp_sis.default_spawn.pos[2])
            && camp.contains_world(cart[0], cart[2])
            && camp.contains_world(
                CART_LANDING[0] + CAMP.shift[0],
                CART_LANDING[1] + CAMP.shift[2]
            )
            && camp.contains_world(gate[0], gate[2])
            && (gate[0] - portal.pos[0]).abs() < portal.radius,
        "st414 spawn and exit disconnected"
    );
    ensure!(
        arena.contains_world(entrance[0], entrance[2])
            && arena.contains_world(0.0, 0.0)
            && arena.contains_world(6502.0, -508.0),
        "st398 entrance and guardian disconnected"
    );
    for grid in [camp, arena] {
        let (left, right, top, bottom) = grid.world_bounds();
        ensure!(
            left > -9800.0 && right < 9800.0 && top > -9800.0 && bottom < 9800.0,
            "Tower minimap leaked to exterior"
        );
    }

    // This route bypasses the random floors. Use the playable islands in the
    // exact same projection as the GU hunter marker, including overview offsets.
    let a00_overview_offset = (-8200, 0);
    let a01_overview_offset = (1200, 0);
    let detail = |grid: &PlayableGrid, center, scale, marker: [f32; 3]| {
        let mut rgba = draw_floor(grid, center, scale, (0, 0));
        draw_minimap_marker(
            &mut rgba,
            center,
            scale,
            (marker[0], marker[2]),
            3,
            [99, 230, 239, 255],
        );
        rgba
    };
    let overview = |grid: &PlayableGrid, offset| {
        draw_floor(grid, OVERVIEW_CENTER_PX, OVERVIEW_PX_PER_UNIT, offset)
    };
    let mut overview_rgba = overview(arena, a01_overview_offset);
    let camp_pixels = overview(camp, a00_overview_offset);
    for (fg, bg) in camp_pixels
        .chunks_exact(4)
        .zip(overview_rgba.chunks_exact_mut(4))
    {
        if fg[3] != 0 {
            bg.copy_from_slice(fg);
        }
    }
    let mut arena_rgba = detail(arena, A01_DETAIL_CENTER_PX, ARENA_SCALE, entrance);
    draw_minimap_marker(
        &mut arena_rgba,
        A01_DETAIL_CENTER_PX,
        ARENA_SCALE,
        (6952.0, -508.0),
        3,
        [254, 218, 120, 255],
    );
    Ok(Minimap {
        a00_overview_offset,
        a01_overview_offset,
        camp_rgba: detail(camp, A00_DETAIL_CENTER_PX, A00_DETAIL_PX_PER_UNIT, gate),
        arena_rgba,
        overview_rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walking_straight_reaches_the_door_before_its_wall() {
        let spawn = shift_pos([1484.0, 0.0, 15503.0], CAMP.shift);
        let gate = shift_pos(GATE, CAMP.shift);
        let dz = gate[2] - spawn[2];
        // Positive-X movement at unchanged Z crosses the trigger in front
        // of the door at raw X=6363, even with a hunter-sized clearance.
        let first_x = gate[0] - (GATE_RADIUS.powi(2) - dz.powi(2)).sqrt();
        assert!(first_x > spawn[0] && first_x + 65.0 < 6363.0 + CAMP.shift[0]);
    }

    #[test]
    fn supply_box_lane_reaches_the_door_before_the_wall() {
        let [x, _, z] = shift_pos(GATE, CAMP.shift);
        let box_center = [1300., -526.];
        assert!((x - box_center[0]).hypot(z - box_center[1]) > GATE_RADIUS + 280.);
        // Centre of the box, the two blocked approaches and paths on both sides.
        for lane in [-526., -413.5, -407.1, 237., 1000.] {
            let near = x - (GATE_RADIUS.powi(2) - (z - lane).powi(2)).sqrt();
            assert!(near > 1580. && near + 65. < 6363. + CAMP.shift[0]);
        }
    }

    #[test]
    fn cart_dismount_stays_outside_transition_for_all_slots() {
        assert_eq!(CART_ORIGIN, [3825., 16035.]);
        assert_eq!(CART_LANDING, [5069., 16000.]);
        for (x, z) in [(0., 0.), (80., -80.), (80., 80.), (120., 0.)] {
            let dx = GATE[0] - CART_LANDING[0] - x;
            let dz = GATE[2] - CART_LANDING[1] - z;
            assert!(dx.hypot(dz) > GATE_RADIUS + 350.);
        }
    }

    #[test]
    fn guardian_origin_and_entrance_are_distinct() {
        assert_eq!(shift_pos([10958.0, 0.0, 15993.0], ARENA.shift), [0.0; 3]);
        assert_eq!(
            shift_pos([7442.0, 0.0, 16006.0], ARENA.shift),
            [-3516.0, 0.0, 13.0]
        );
    }

    #[test]
    fn distant_cliff_retains_fade_and_detail() {
        assert_eq!(cliff_color([0, 0, 0, 0]), [63, 46, 45, 0]);
        let [r, g, b, a] = cliff_color([111, 80, 57, 160]);
        assert!(r > 63 && r > g && g > b);
        assert_eq!(a, 160);
    }

    #[test]
    fn overview_uses_world_offsets() {
        let floor = [
            [
                [-800.0, 0.0, -800.0],
                [800.0, 0.0, -800.0],
                [800.0, 0.0, 800.0],
            ],
            [
                [-800.0, 0.0, -800.0],
                [800.0, 0.0, 800.0],
                [-800.0, 0.0, 800.0],
            ],
        ];
        let grid = build_playable_floor_grid(&floor, &[], [0.0, 0.0]).unwrap();
        let pixels = draw_floor(&grid, OVERVIEW_CENTER_PX, OVERVIEW_PX_PER_UNIT, (-8200, 0));
        let alpha = |x: usize| pixels[(128 * 256 + x) * 4 + 3];
        assert!(alpha(58) > 0);
        assert_eq!(alpha(128), 0);
    }
}
