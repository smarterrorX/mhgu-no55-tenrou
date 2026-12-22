//! Reuse just the east (blue) camp chest. Contents belong to each quest.
use super::*;

pub(crate) const NSO: u32 = 1588;
const CENTER: [f32; 2] = [5260., 15160.];
const RADIUS: f32 = 280.;

pub(super) fn place(camp: &mut StagePac, dat: &Path) -> Result<SiActCylinder> {
    let [x, z] = CENTER;
    let y = snap_floor_y(&camp.ground_hits, x, z, "st414 supply box")?;
    let donor = AreaSource {
        id: 460,
        shift: A00_SHIFT,
    }
    .load(dat)?;
    let mut nso = donor
        .nso_bundle
        .and_then(|mut b| b.nsos.remove(&NSO))
        .context("st460 camp chest NSO missing")?;
    let objects = &mut nso
        .meta
        .as_mut()
        .context("missing chest placement")?
        .sub_objects;
    objects.retain(|s| s.mesh_index == 7);
    ensure!(
        objects.len() == 1 && objects[0].flags == 0,
        "unexpected st460 chest layout"
    );
    objects[0].pos = [x - 13020., y, z - 10201.];
    let bundle = camp.nso_bundle.as_mut().context("st414 NSOs missing")?;
    ensure!(
        bundle.nsos.insert(NSO, nso).is_none(),
        "st414 NSO collision"
    );

    // The original box backs onto the camp wall. Here it is freestanding.
    // Give it a closed footprint, well below the hunter camera.
    let corners = [[-135., -46.], [-46., -135.], [121., 15.], [32., 104.]];
    for i in 0..4 {
        let vertex = |j: usize, h| [x + corners[j % 4][0], y + h, z + corners[j % 4][1]];
        let a = vertex(i, -10.);
        let b = vertex(i, 180.);
        let c = vertex(i + 1, 180.);
        let d = vertex(i + 1, -10.);
        let edge = Vec3::from_array(d) - Vec3::from_array(a);
        let normal = Vec3::Y.cross(edge).normalize();
        for vertices in [[a, b, c], [a, c, d]] {
            camp.wall_hits
                .triangles
                .push(mhfz_resource::hits::HitsTriangle {
                    attr: 0x0101_0000,
                    vertices,
                    normal: normal.to_array(),
                    plane_d: -normal.dot(Vec3::from_array(a)),
                });
        }
    }

    let pos = shift_pos([x - 60., y, z + 64.], CAMP.shift);
    Ok(SiActCylinder::new(ActKind::SupplyBox, pos, 0, RADIUS, 300.))
}

// Both chests share a mesh, two materials and interleaved vertex indices.
// Filter by complete strips, keeping the restart words and winding intact.
pub(crate) fn blue_only(
    vertices: &mut Vec<StageVertex>,
    batches: [&mut BTreeMap<u32, Vec<u16>>; 2],
) -> Result<()> {
    let split = CENTER[0] + CAMP.shift[0] - 520.;
    let mut east = Vec::new();
    let mut remap = vec![u16::MAX; vertices.len()];
    for batch in batches {
        for indices in batch.values_mut() {
            for strip in std::mem::take(indices)
                .split(|&i| i == u16::MAX)
                .filter(|s| !s.is_empty())
            {
                let blue = |i: u16| vertices[i as usize].position.x > split;
                ensure!(
                    strip.iter().all(|&i| blue(i) == blue(strip[0])),
                    "joined st460 chests"
                );
                if !blue(strip[0]) {
                    continue;
                }
                if !indices.is_empty() {
                    indices.push(u16::MAX);
                }
                for &i in strip {
                    let id = &mut remap[i as usize];
                    if *id == u16::MAX {
                        *id = u16::try_from(east.len())?;
                        east.push(vertices[i as usize]);
                    }
                    indices.push(*id);
                }
            }
        }
        batch.retain(|_, v| !v.is_empty());
    }
    ensure!(east.len() == 614, "unexpected st460 supply mesh");
    *vertices = east;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supply_stays_clear_of_gate_and_cart() {
        let [x, z] = CENTER;
        let point = Vec2::new(x - 60., z + 64.);
        assert!(point.distance(Vec2::new(GATE[0], GATE[2])) > GATE_RADIUS + RADIUS);
        assert!(point.y + RADIUS + 2. * 170. < CART_LANDING[1]);
    }
}
