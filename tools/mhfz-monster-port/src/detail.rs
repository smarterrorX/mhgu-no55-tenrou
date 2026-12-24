//! HD body tangent frames and bounded point-normal edge subdivision.
use anyhow::{Context, Result, ensure};
use glam::{Vec2, Vec3};
use mhfz_resource::{
    fmod::{Component, Fmod, Object},
    image::Image,
};
use mhgu_resource::{
    model::{MeshGroup, Vertex},
    mrl,
};
use std::collections::BTreeMap;

type Triangle = [u16; 3];
type Edge = [u16; 2];

/// Decode strips, including restarts and the parity flip. Keep the original face order.
pub fn triangles(indices: &[u16]) -> Vec<[u16; 3]> {
    let mut result = Vec::new();
    for strip in indices.split(|&i| i == u16::MAX) {
        for (i, t) in strip.windows(3).enumerate() {
            let [a, b, c] = [t[0], t[1], t[2]];
            if a != b && b != c && c != a {
                result.push(if i % 2 == 0 { [a, b, c] } else { [b, a, c] });
            }
        }
    }
    result
}

fn edge(a: u16, b: u16) -> Edge {
    [a.min(b), a.max(b)]
}

// One atlas serves both the cutout ice and the additive eyes and arcs.
// Mark conservative UV bounds, including two filter texels. In ambiguous
// regions keep the lit material. No new draw or duplicate texture is needed.
fn mark(mask: &mut [u8], width: usize, height: usize, uv: [Vec2; 3], bit: u8) {
    let size = Vec2::new(width as f32, height as f32);
    let [a, b, c] = uv.map(|p| p * size);
    let lo = (a.min(b).min(c).floor() - 2.).clamp(Vec2::ZERO, size);
    let hi = (a.max(b).max(c).ceil() + 2.).clamp(Vec2::ZERO, size);
    for y in lo.y as usize..hi.y as usize {
        for pixel in &mut mask[y * width + lo.x as usize..y * width + hi.x as usize] {
            *pixel |= bit;
        }
    }
}

pub(super) fn bake_overlay_diffuse(
    index: usize,
    image: &mut Image,
    model: &Fmod<'_>,
    groups: &[MeshGroup],
    materials: &[mrl::Material],
    surfaces: &BTreeMap<u32, mrl::NormalMappedSkin>,
) -> Result<()> {
    let pixels = image.rgba.as_chunks_mut::<4>().0;
    let mut gain = None;
    let mut lit = false;
    for (id, (src, dst)) in model.materials().zip(materials).enumerate() {
        if dst.albedo != index {
            continue;
        }
        if surfaces.contains_key(&(id as u32)) {
            lit = true;
        } else {
            let color = src.diffuse_rgba();
            ensure!(
                *gain.get_or_insert(color) == color,
                "conflicting HD overlay colors"
            );
        }
    }
    // Only additive materials need their FMOD multiplier baked for GU.
    // Lit albedo, specular maps and normals use the original HD values.
    let Some(color) = gain else { return Ok(()) };
    let mut mask = vec![0u8; if lit { pixels.len() } else { 0 }];
    if lit {
        ensure!(
            image.width > 0 && image.height > 0
                && (image.width as usize).checked_mul(image.height as usize) == Some(pixels.len()),
            "invalid shared HD atlas size"
        );
        for group in groups {
            for (&id, strip) in &group.strips {
                if materials[id as usize].albedo == index {
                    let bit = if surfaces.contains_key(&id) { 1 } else { 2 };
                    for tri in triangles(strip) {
                        let uv = tri.map(|i| group.vertices[i as usize].uv);
                        mark(
                            &mut mask,
                            image.width as usize,
                            image.height as usize,
                            uv,
                            bit,
                        );
                    }
                }
            }
        }
    }
    for (i, p) in pixels.iter_mut().enumerate() {
        if !lit || mask[i] == 2 {
            for (channel, gain) in p[..3].iter_mut().zip(color) {
                *channel = (f32::from(*channel) * gain).round() as u8;
            }
        }
    }
    Ok(())
}

// Merge only consecutive triangles that a strip can reproduce verbatim,
// including winding and first vertex. Keep draw and primitive order stable.
fn compact(source: &[u16]) -> Result<Vec<u16>> {
    let mut out = Vec::new();
    let mut run = 0;
    for t in source.chunks(4) {
        let n = out.len();
        if run >= 3 && t[0] == out[n - 2 + run % 2] && t[1] == out[n - 1 - run % 2] {
            out.push(t[2]);
            run += 1;
        } else {
            if n != 0 {
                out.push(u16::MAX);
            }
            out.extend_from_slice(&t[..3]);
            run = 3;
        }
    }
    ensure!(
        triangles(source) == triangles(&out),
        "changed HD primitive order"
    );
    Ok(out)
}

fn split([a, b, c]: Triangle, points: &BTreeMap<Edge, u16>, out: &mut Vec<u16>) {
    let mut emit = |tri: Triangle| {
        if !out.is_empty() {
            out.push(u16::MAX);
        }
        out.extend(tri);
    };
    let mid = |a, b| points.get(&edge(a, b)).copied();
    for [x, y, z] in [[a, b, c], [b, c, a], [c, a, b]] {
        match (mid(x, y), mid(y, z), mid(z, x)) {
            (Some(p), Some(q), Some(r)) => {
                emit([x, p, r]);
                emit([p, y, q]);
                emit([r, q, z]);
                emit([p, q, r]);
            }
            (Some(p), Some(q), None) => {
                emit([x, p, z]);
                emit([p, y, q]);
                emit([p, q, z]);
            }
            (Some(p), None, None) => {
                emit([x, p, z]);
                emit([p, y, z]);
            }
            (None, None, None) => emit([x, y, z]),
            _ => continue,
        }
        return;
    }
}

// The four GU influences are a hard limit. Only split a soft transition
// when its entire union fits and the weight change is small. No truncation.
fn skin(a: &Vertex, b: &Vertex, finish: bool) -> Option<([u8; 4], [f32; 4])> {
    if a.bones == b.bones && a.weights == b.weights {
        return Some((a.bones, a.weights));
    }
    if !finish {
        return None;
    }
    let mut union = BTreeMap::<u8, [f32; 2]>::new();
    for (i, v) in [a, b].iter().enumerate() {
        for (bone, w) in v.bones.into_iter().zip(v.weights) {
            if w > 0. {
                union.entry(bone).or_default()[i] += w;
            }
        }
    }
    if union.len() > 4 || union.values().map(|[x, y]| (x - y).abs()).sum::<f32>() > 0.5 {
        return None;
    }
    let mut bones = [0; 4];
    let mut weights = [0.; 4];
    for (i, (bone, [x, y])) in union.into_iter().enumerate() {
        bones[i] = bone;
        weights[i] = 0.5 * (x + y);
    }
    Some((bones, weights))
}

fn midpoint(a: &Vertex, b: &Vertex, neighbors: &[Vec3], finish: bool) -> Option<Vertex> {
    // Keep open boundaries, UV cuts, non-manifold edges, ridges and sharp weight transitions.
    let &[left, right] = neighbors else {
        return None;
    };
    let d = b.position - a.position;
    let length = d.length();
    if length < 2.
        || a.normal.cross(a.tangent).dot(a.bitangent) * b.normal.cross(b.tangent).dot(b.bitangent)
            <= 0.
            && finish
        || a.normal.dot(b.normal) < 0.55
        || a.tangent.dot(b.tangent) < 0.
        || a.bitangent.dot(b.bitangent) < 0.
    {
        return None;
    }
    let height = left.length().min(right.length()) / length;
    if height < 2. || left.normalize().dot(right.normalize()) < 0.72 {
        return None;
    }
    // Cubic point-normal edge evaluated at 1/2. Cap the excursion using
    // BOTH face heights. Only a real change in curvature warrants a split.
    let offset = ((b.normal * b.normal.dot(d) - a.normal * a.normal.dot(d)) * 0.125)
        .clamp_length_max(1.75_f32.min(height * 0.08).min(length * 0.05));
    if offset.length() < if finish { 0.085 } else { 0.15 } {
        return None;
    }
    let (bones, weights) = skin(a, b, finish)?;
    // Project the interpolated normal towards the normal plane of the
    // cubic edge derivative at t=1/2. Limit the correction on bevels.
    let average = (a.normal + b.normal).normalize();
    let tangent = (a.tangent + b.tangent).normalize();
    let bitangent = (a.bitangent + b.bitangent).normalize();
    // Fix the handedness before tilting the normal. A mirrored seam can
    // otherwise send a nearly orthogonal averaged bitangent across zero.
    let sign = if average.cross(tangent).dot(bitangent) < 0. {
        -1.
    } else {
        1.
    };
    let derivative =
        (d + (a.normal * a.normal.dot(d) + b.normal * b.normal.dot(d)) * 0.25).normalize();
    let normal = (average - derivative * average.dot(derivative).clamp(-0.08, 0.08)).normalize();
    let tangent = (tangent - normal * normal.dot(tangent))
        .try_normalize()
        .unwrap_or_else(|| normal.any_orthonormal_vector());
    Some(Vertex {
        position: (a.position + b.position) * 0.5 + offset,
        normal,
        tangent,
        bitangent: normal.cross(tangent) * sign,
        uv: (a.uv + b.uv) * 0.5,
        bones,
        weights,
    })
}

fn subdivide(group: &mut MeshGroup, original: usize, finish: bool) -> Result<()> {
    let refinement = group.vertices.len() > original;
    let mut faces = BTreeMap::new();
    let mut adjacent = BTreeMap::<Edge, Vec<Vec3>>::new();
    let mut material = BTreeMap::new();
    for (&id, indices) in &group.strips {
        let tris = triangles(indices);
        ensure!(!tris.is_empty(), "empty HD draw");
        for &[a, b, c] in &tris {
            let [p, q, r] = [a, b, c].map(|i| group.vertices[i as usize].position);
            let face = (q - p).cross(r - p);
            for key in [edge(a, b), edge(b, c), edge(c, a)] {
                let owner = material.entry(key).or_insert(id);
                let entry = adjacent.entry(key).or_default();
                entry.push(if *owner == id { face } else { Vec3::ZERO });
            }
        }
        faces.insert(id, tris);
    }
    let mut points = BTreeMap::new();
    for (key, normals) in adjacent {
        let [a, b] = key.map(|i| &group.vertices[i as usize]);
        // Refine the new curved patches only. Keep the original boundary
        // decision, and avoid allocating extra triangles for tiny features.
        if refinement {
            let distance = a.position.distance_squared(b.position);
            if finish {
                if distance < 36. {
                    continue;
                }
            } else if (key[1] as usize) < original || distance < 144. {
                continue;
            }
        }
        if let Some(vertex) = midpoint(a, b, &normals, finish) {
            ensure!(
                group.vertices.len() < u16::MAX as usize,
                "HD draw exceeds index range"
            );
            points.insert(key, group.vertices.len() as u16);
            group.vertices.push(vertex);
        }
    }
    let mut old_count = 0;
    let mut new_count = 0;
    for (id, tris) in faces {
        let mut indices = Vec::new();
        old_count += tris.len();
        for tri in tris {
            let start = indices.len();
            split(tri, &points, &mut indices);
            if indices.len() - start > 4 {
                let face = |[a, b, c]: Triangle| {
                    let [x, y, z] = [a, b, c].map(|i| group.vertices[i as usize].position);
                    (y - x).cross(z - x)
                };
                let normal = face(tri);
                for child in indices[start..]
                    .split(|&i| i == u16::MAX)
                    .filter(|t| !t.is_empty())
                {
                    ensure!(
                        normal.dot(face(child.try_into()?)) > 0.,
                        "HD refinement reversed a face"
                    );
                }
            }
        }
        new_count += (indices.len() + 1) / 4;
        group.strips.insert(id, compact(&indices)?);
    }
    ensure!(
        new_count == old_count + 2 * points.len(),
        "unpaired HD split"
    );
    eprintln!(
        "HD {old_count} -> {new_count} triangles, {} curved edges",
        points.len()
    );
    Ok(())
}

pub(super) fn prepare(
    group: &mut MeshGroup,
    object: &Object<'_>,
    refine: bool,
    finish: bool,
) -> Result<()> {
    let tangents = object
        .components
        .iter()
        .find_map(|c| match c {
            Component::Attribute12(t) => Some(&t.values),
            _ => None,
        })
        .context("missing native HD tangent stream")?;
    ensure!(tangents.len() == group.vertices.len(), "HD tangent count");
    // A collapsed source face can have a non-finite authored normal.
    // Use the coincident skinned surface, without merging its UV or its indices.
    let mut fixes = vec![];
    for (i, v) in group.vertices.iter().enumerate() {
        if !v.normal.is_normalized() {
            let normal = group
                .vertices
                .iter()
                .filter(|u| {
                    u.normal.is_normalized()
                        && u.position == v.position
                        && u.bones == v.bones
                        && u.weights == v.weights
                })
                .map(|u| u.normal)
                .sum::<Vec3>()
                .try_normalize()
                .context("invalid HD normal without a matching skinned reference")?;
            fixes.push((i, normal));
        }
    }
    for (i, normal) in fixes {
        group.vertices[i].normal = normal;
    }
    for (v, &[x, y, z, w]) in group.vertices.iter_mut().zip(tangents) {
        let t = Vec3::new(x, y, z);
        ensure!(
            t.is_finite()
                && w.is_finite()
                && v.position.is_finite()
                && v.uv.is_finite()
                && v.normal.is_normalized(),
            "invalid HD vertex"
        );
        v.tangent = (t - v.normal * v.normal.dot(t))
            .try_normalize()
            .unwrap_or_else(|| v.normal.any_orthonormal_vector());
        v.bitangent = v.normal.cross(v.tangent) * w.signum();
    }
    if refine {
        let original = group.vertices.len();
        subdivide(group, original, false)?;
        if group.vertices.len() > original {
            subdivide(group, original, false)?;
            if finish {
                subdivide(group, original, true)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glow_bounds_keep_lit_overlap_and_clip_to_atlas() {
        let mut mask = [0u8; 16 * 16];
        mark(
            &mut mask,
            16,
            16,
            [Vec2::ZERO, Vec2::splat(0.5), Vec2::new(0., 0.5)],
            1,
        );
        mark(
            &mut mask,
            16,
            16,
            [Vec2::splat(0.5), Vec2::ONE, Vec2::new(1., 0.5)],
            2,
        );
        assert_eq!(mask[0], 1);
        assert_eq!(mask[7 * 16 + 7], 3);
        assert_eq!(mask[15], 0);
        assert_eq!(mask[255], 2);
    }
    #[test]
    fn coalesce_only_identical_wound_strips() {
        let r = u16::MAX;
        let flat = [0, 1, 2, r, 2, 1, 3, r, 2, 3, 4, r, 3, 4, 5, r, 5, 4, 6];
        assert_eq!(compact(&flat).unwrap(), [0, 1, 2, 3, 4, r, 3, 4, 5, 6]);
    }
    #[test]
    fn parity_and_restart() {
        assert_eq!(
            triangles(&[0, 1, 2, 3, 65535, 4, 4, 5, 6]),
            [[0, 1, 2], [2, 1, 3], [5, 4, 6]]
        );
    }
    #[test]
    fn preserve_area_and_winding_for_all_split_masks() {
        let p = [[0, 0], [2, 0], [0, 2], [1, 0], [1, 1], [0, 1]];
        for mask in 0..8u32 {
            let mut points = BTreeMap::new();
            for (i, e) in [[0, 1], [1, 2], [0, 2]].into_iter().enumerate() {
                if mask & (1 << i) != 0 {
                    points.insert(e, i as u16 + 3);
                }
            }
            let mut out = Vec::new();
            split([0, 1, 2], &points, &mut out);
            let tris = triangles(&out);
            assert_eq!(tris.len(), 1 + points.len());
            let mut sum = 0;
            for t in tris {
                let [[a, b], [c, d], [e, f]] = t.map(|i| p[i as usize]);
                let area = (c - a) * (f - b) - (e - a) * (d - b);
                assert!(area > 0);
                sum += area;
            }
            assert_eq!(sum, 4);
        }
    }
}
