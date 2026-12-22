//! Tower masonry. Keep animated, transparent and distant passes on their original samplers.
use super::*;
use mhfz_resource::stage::NsoBundle;

fn static_surface(m: &StageMaterial) -> bool {
    !m.unlit && m.blend == StageBlendMode::Opaque && m.uv_anim == StageUvAnim::None
}

// The m16 rock pass used for normal mapping receives much more light than
// the original vertex-coloured pass. Keep black points, introduce a gentle
// shoulder and preserve the original metal vs wood colour separation.
fn grade(nso: u32, image: u32, rgb: Vec3) -> Vec3 {
    let y = rgb.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    let (gain, chroma, contrast) = match (nso, image) {
        // Same timber and iron in the torchlit approach and in the unlit chamber.
        (1160, 1) => (Vec3::new(0.644, 0.622, 0.611), 0.65, 0.15),
        (1154, 1) => (Vec3::new(0.319, 0.288, 0.307), 0.56, 0.20),
        (1160, 4 | 5) => (Vec3::new(0.741, 0.682, 0.663), 0.42, 0.18),
        (1160, _) => (Vec3::new(0.646, 0.604, 0.598), 0.45, 0.15),
        (1154, 3 | 4) => (Vec3::new(0.455, 0.423, 0.481), 0.32, 0.27),
        _ => (Vec3::new(0.299, 0.284, 0.326), 0.42, 0.28),
    };
    let t = ((y - 126.) / 126.).clamp(-1., 1.);
    let material = Vec3::splat(y).lerp(rgb, chroma);
    gain * material * (1. + contrast * t * (1. - 0.5 * t.abs()))
}

pub(crate) fn threshold(nso: u32, mesh: u8, vertices: &mut [StageVertex]) {
    // Frost and floor mist at the entrance are in front of the timber. Preserve
    // their authored cut line, avoiding a white silhouette around the door.
    let fade = match (nso, mesh) {
        // At full opacity the 128px moss/debris layer entirely covers
        // sections of the higher-density masonry underneath.
        (1160, 4 | 5) => 0.48,
        (1160, 11) | (1154, 17 | 18) => 0.24,
        (1160, 12) | (1154, 19) => 0.42,
        _ => return,
    };
    for v in vertices {
        v.color[3] = (v.color[3] as f32 * fade).round() as u8;
    }
}

// Soft falloff from the wall feet. Follow the actual st398 light painted on
// the slab vertices, with longer bands of shadow away from the broken wall.
fn floor_shade(v: StageVertex) -> f32 {
    let x = v.position.x;
    let z = v.position.z;
    let edge = ((x.abs() - 2850.) / 1250.)
        .max((z.abs() - 2000.) / 1180.)
        .clamp(0., 1.);
    let cavity = (1. - f32::from(v.color[0]) / 74.).clamp(0., 1.);
    let shade = 0.5 + 0.25 * ((x + 0.59 * z) / 325.).sin() + 0.25 * ((z - 0.37 * x) / 619.).cos();
    (0.012 + 0.31 * edge + 0.31 * cavity + 0.09 * shade).min(0.54)
}

// Accumulate ambient occlusion and the two warm sconces in one alpha
// layer. Follow the original stone silhouettes instead of gluing quads
// onto the wall. Neutral GU vertex colour here is 127.
fn corridor(v: StageVertex) -> [u8; 4] {
    let p = v.position;
    let cavity = (1. - v.color[0] as f32 / 83.).clamp(0., 1.);
    let foot = (1. - p.y / 420.).clamp(0., 1.);
    let shade = if v.normal.y > 0.9 && p.y.abs() < 5. {
        let edge = ((p.z + 250.).abs() - 780.) / 850.;
        (0.37 * cavity + 0.31 * edge.clamp(0., 1.)).min(0.62)
    } else {
        let facing = v.normal.dot(Vec3::new(0.70, 0.52, 0.49));
        (0.19 + 0.46 * cavity + 0.19 * foot - 0.16 * facing).clamp(0.02, 0.72)
    };
    let mut warm = 0.;
    for z in [-445., 940.] {
        let delta = Vec3::new(2260., 710., z) - p;
        let facing = v.normal.dot(delta.normalize_or_zero()).clamp(0., 1.);
        let a = (1. - delta.length_squared() / (1130. * 1130.)).max(0.);
        warm += (0.15 + 0.33 * facing) * a * a * a;
    }
    // Blend the dark and warm passes in premultiplied space, then
    // convert to the unassociated vertex colour required by GU.
    let alpha = shade * (1. - warm) + warm;
    let tint = Vec3::new(3., 3., 7.).lerp(Vec3::new(116., 54., 17.), warm / alpha.max(0.001));
    let [r, g, b] = tint.to_array().map(|v| v.round() as u8);
    [r, g, b, (alpha * 255.).round() as u8]
}

// The m16 normal shader leaves the vertex-painted contact shadows too pale.
// Reuse the wall and slab triangles as a single vertex-alpha pass. No new
// image or collision. Keep the distant sky, torches and moving door out.
pub(crate) fn colonnade(
    camp: bool,
    groups: &mut Vec<StageMeshGroup>,
    normals: &BTreeMap<u32, usize>,
    cache: &mut StageTexCache,
    materials: &mut Vec<StageMaterial>,
) -> Result<()> {
    let mut wall = Vec::new();
    let mut slabs = Vec::new();
    let (nso, images): (_, &[u32]) = if camp {
        (1160, &[0, 1, 4, 5, 6, 7, 8, 9])
    } else {
        (1154, &[3, 4, 5, 6, 7])
    };
    for &image in images {
        let slot = cache
            .decoded
            .get(&(nso, image, None))
            .context("missing Tower wall texture")?
            .0;
        let name = format!("{}_n", cache.tex_paths[slot]);
        let selected = if !camp && image < 5 {
            &mut slabs
        } else {
            &mut wall
        };
        selected.extend(
            normals
                .iter()
                .filter_map(|(&mat, &i)| (cache.tex_paths[i] == name).then_some(mat)),
        );
    }
    let mut vertices = Vec::new();
    let mut draw = Vec::new();
    let mut welded = BTreeMap::new();
    let light = Vec3::new(0.27, 0.65, 0.71).normalize();
    for group in groups.iter() {
        // Only NSO 1154 mesh 1 is a continuous, flat slab at the -3.5 placement.
        let floor = !camp
            && !group.transparent
            && group
                .vertices
                .iter()
                .all(|v| (v.position.y + 3.5).abs() < 0.01);
        let selected = if floor { &slabs } else { &wall };
        for (_, strip) in group.strips.iter().filter(|(m, _)| selected.contains(m)) {
            if !draw.is_empty() {
                draw.push(u16::MAX);
            }
            for &idx in strip {
                if idx == u16::MAX {
                    draw.push(idx);
                    continue;
                }
                let mut v = group.vertices[usize::from(idx)];
                let color = if camp {
                    corridor(v)
                } else if floor {
                    [3, 2, 5, (255. * floor_shade(v)).round() as u8]
                } else {
                    let cavity = (1. - f32::from(v.color[0]) / 62.).clamp(0., 1.);
                    let facing = v.normal.dot(light).clamp(-1., 1.);
                    let foot = (1. - v.position.y / 370.).clamp(0., 1.);
                    let shade = (0.13 + 0.41 * cavity - 0.24 * facing + 0.18 * foot).clamp(0., 0.7);
                    [3, 2, 5, (255. * shade).round() as u8]
                };
                v.position += v.normal * 1.25;
                v.color = color;
                v.uv = Vec2::ZERO;
                // Coincident shadow corners can ignore the base material UV seam.
                let key = (v.position.to_array().map(f32::to_bits), v.color);
                let id = *welded.entry(key).or_insert_with(|| {
                    vertices.push(v);
                    vertices.len() - 1
                });
                ensure!(id < u16::MAX as usize, "Tower shadow vertex overflow");
                draw.push(id as u16);
            }
        }
    }
    ensure!(!draw.is_empty(), "missing Tower masonry");
    let m = materials.len() as u32;
    materials.push(StageMaterial {
        name: format!("{}_m{m:03}", cache.tex_stem),
        albedo: cache.ensure_white_tex()?.0,
        blend: StageBlendMode::AlphaBlend,
        unlit: true,
        two_sided: false,
        wrap_uv: false,
        uv_anim: StageUvAnim::None,
    });
    let pos = groups
        .iter()
        .position(|g| g.transparent)
        .unwrap_or(groups.len());
    groups.insert(
        pos,
        StageMeshGroup {
            vertices,
            strips: BTreeMap::from([(m, draw)]),
            transparent: true,
        },
    );
    Ok(())
}

pub(crate) fn materials(
    bundle: &NsoBundle,
    cache: &mut StageTexCache,
    materials: &mut [StageMaterial],
) -> Result<BTreeMap<u32, usize>> {
    let mut bindings = BTreeMap::new();
    for (&(nso, image, grid), &(slot, cutout, _, _)) in &cache.decoded {
        if nso == 1002 && image == 2 && bundle.nsos.contains_key(&1154) {
            // Retain the actual st398 striations. The two cliff passes are
            // already tinted at the vertices and share this one sampler.
            let png = bundle.nsos[&nso].texture_png(2).context("missing Tower cliff")?;
            let mut rock = mhf_image::decode(&png)?;
            for pixel in rock.rgba.chunks_exact_mut(4) {
                let tone = (31. + 0.59 * f32::from(pixel[1])).round() as u8;
                pixel[..3].fill(tone);
            }
            cache.assets[slot].data = tex::rgba8(rock.width, rock.height, &rock.rgba)?;
        }
        if nso == 1002 && image == 4 && bundle.nsos.contains_key(&1154) {
            // Reuse the cloud dome, preserving the scrolling pass and its alpha.
            let png = bundle.nsos[&nso]
                .texture_png(image as usize)
                .context("missing Tower sky")?;
            let mut src = mhf_image::decode(&png)?;
            for p in src.rgba.chunks_exact_mut(4) {
                let h = f32::from(p[1]) / 255.;
                p[0] = (32. + 231. * h).round() as u8;
                p[1] = (14. + 149. * h).round() as u8;
                p[2] = (21. + 119. * h).round() as u8;
            }
            cache.assets[slot].data = tex::rgba8(src.width, src.height, &src.rgba)?;
        }
        if !matches!(nso, 1154 | 1160) || grid.is_some() || cutout {
            continue;
        }
        let mut mapped = Vec::new();
        let mut shared = false;
        for (i, m) in materials
            .iter()
            .enumerate()
            .filter(|(_, m)| m.albedo == slot)
        {
            if static_surface(m) {
                mapped.push(i);
            } else {
                shared = true;
            }
        }
        let Some(&first) = mapped.first() else {
            continue;
        };
        let png = bundle.nsos[&nso]
            .texture_png(image as usize)
            .context("missing Tower source")?;
        let src = mhf_image::decode(&png)?;
        let (w, h) = (src.width, src.height);
        if !(64..=256).contains(&w) || !(64..=256).contains(&h) {
            continue;
        }
        let wrap = materials[first].wrap_uv;
        // The approach uses a small set of 128/256 px textures directly
        // under the camera. Keep the atlas UVs, tiled boundaries and LODs.
        let close = matches!((nso, image), (1160, 0 | 1 | 4..=9) | (1154, 1 | 3 | 4));
        let masonry = matches!((nso, image), (1160, 0 | 4..=9) | (1154, 3..=7));
        let mut base = src.rgba;
        let (mut tw, mut th) = (w as usize, h as usize);
        if masonry {
            clean_stone(&mut base, tw, th, wrap);
        }
        if close {
            base = refine(&base, tw, th, wrap, masonry);
            tw *= 2;
            th *= 2;
        }
        let (mut diffuse, normal) = relief(&base, tw, th, wrap);
        for pixel in diffuse.chunks_exact_mut(4) {
            let rgb = Vec3::new(pixel[0] as f32, pixel[1] as f32, pixel[2] as f32);
            let graded = grade(nso, image, rgb).to_array().map(|v| v.round() as u8);
            pixel[..3].copy_from_slice(&graded);
        }
        let name = cache.tex_paths[slot].clone();
        let (w, h) = ((tw * 2) as u32, (th * 2) as u32);
        let color = tex::rgba8(w, h, &diffuse)?;
        // Mixed-use maps must retain an untouched copy for the original overlay pass.
        let albedo = if shared {
            let idx = cache.tex_paths.len();
            let path = format!("{name}_d");
            cache.assets.push(Asset {
                name: path.clone(),
                kind: TEXTURE,
                data: color,
            });
            cache.tex_paths.push(path);
            idx
        } else {
            cache.assets[slot].data = color;
            slot
        };
        let path = format!("{name}_n");
        let normal_slot = cache.tex_paths.len();
        cache.assets.push(Asset {
            name: path.clone(),
            kind: TEXTURE,
            data: tex::rgba8_normals(w, h, &normal)?,
        });
        cache.tex_paths.push(path);
        for index in mapped {
            materials[index].albedo = albedo;
            bindings.insert(index as u32, normal_slot);
        }
    }
    Ok(bindings)
}

fn edge(x: isize, n: usize, wrap: bool) -> usize {
    if wrap {
        x.rem_euclid(n as isize) as usize
    } else {
        x.clamp(0, n as isize - 1) as usize
    }
}

// Smooth only the grain around the central texel. Dark mortar, chips and
// deep cracks are separated from their neighbours by large luminance steps.
fn clean_stone(src: &mut [u8], w: usize, h: usize, wrap: bool) {
    let raw = src.to_vec();
    for (i, out) in src.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % w) as isize, (i / w) as isize);
        let mut total = 0.;
        let mut rgb = Vec3::ZERO;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let k = 4 * (edge(y + dy, h, wrap) * w + edge(x + dx, w, wrap));
                let d = (raw[k + 1] as f32 - out[1] as f32) / 47.;
                let weight = (1. - d * d).max(0.) / (1. + (dx * dx + dy * dy) as f32);
                total += weight;
                rgb += Vec3::new(raw[k] as f32, raw[k + 1] as f32, raw[k + 2] as f32) * weight;
            }
        }
        out[..3].copy_from_slice(&(rgb / total).to_array().map(|v| v.round() as u8));
    }
}

// Reuse the high-frequency component of the same stone at two repeats per
// tile. It carries no low-frequency features (e.g. duplicate grout lines).
// The second relief pass derives the normal and albedo from the same source.
fn refine(src: &[u8], w: usize, h: usize, wrap: bool, stone: bool) -> Vec<u8> {
    let values = upsample(src, w, h, wrap);
    let sample = |x: isize, y: isize| src[4 * (edge(y, h, wrap) * w + edge(x, w, wrap)) + 1] as f32;
    let mut out = Vec::with_capacity(values.len() * 4);
    for (i, rgb) in values.into_iter().enumerate() {
        let (x, y) = ((i % (2 * w)) as isize, (i / (2 * w)) as isize);
        let detail = if stone && wrap {
            let mean =
                0.25 * (sample(x - 1, y) + sample(x + 1, y) + sample(x, y - 1) + sample(x, y + 1));
            let mask = ((rgb.y - 25.) / 65.).clamp(0., 1.);
            (0.36 * (sample(x, y) - mean)).clamp(-9., 9.) * mask
        } else {
            0.
        };
        out.extend(
            (rgb + Vec3::splat(detail))
                .to_array()
                .map(|v| v.round() as u8),
        );
        out.push(255);
    }
    out
}

// At 2x scale each output texel is exactly a quarter or three quarters
// between input centres. Catmull-Rom taps are exact multiples of 1/128.
fn taps(i: usize) -> (isize, [f32; 4]) {
    let p = (i / 2) as isize;
    if i % 2 == 0 {
        (p - 2, [-3., 29., 111., -9.])
    } else {
        (p - 1, [-9., 111., 29., -3.])
    }
}

fn upsample(src: &[u8], w: usize, h: usize, wrap: bool) -> Vec<Vec3> {
    let mut pixels = Vec::with_capacity(4 * w * h);
    for y in 0..2 * h {
        let (iy, ky) = taps(y);
        for x in 0..2 * w {
            let (ix, kx) = taps(x);
            let mut sum = Vec3::ZERO;
            let mut lo = Vec3::splat(255.);
            let mut hi = Vec3::ZERO;
            for (v, wy) in ky.into_iter().enumerate() {
                let row = w * edge(iy + v as isize, h, wrap);
                for (u, wx) in kx.into_iter().enumerate() {
                    let i = 4 * (row + edge(ix + u as isize, w, wrap));
                    let p = Vec3::new(src[i] as f32, src[i + 1] as f32, src[i + 2] as f32);
                    sum += p * (wx * wy / 16384.);
                    if (1..=2).contains(&u) && (1..=2).contains(&v) {
                        lo = lo.min(p);
                        hi = hi.max(p);
                    }
                }
            }
            // Bound cubic lobes at dark grout lines and atlas seams.
            let rgb = sum.clamp(lo, hi);
            pixels.push(rgb);
        }
    }
    pixels
}

fn relief(src: &[u8], w: usize, h: usize, wrap: bool) -> (Vec<u8>, Vec<u8>) {
    let pixels = upsample(src, w, h, wrap);
    let height: Vec<_> = pixels
        .iter()
        .map(|p| p.dot(Vec3::new(0.2126, 0.7152, 0.0722)) / 255.)
        .collect();
    let mut diffuse = Vec::with_capacity(w * h * 16);
    let mut normal = Vec::with_capacity(w * h * 16);
    let at = |x, y| height[edge(y, 2 * h, wrap) * 2 * w + edge(x, 2 * w, wrap)];
    for (i, rgb) in pixels.into_iter().enumerate() {
        let (x, y) = ((i % (2 * w)) as isize, (i / (2 * w)) as isize);
        // Retain the fine contour and take a wider, cross-filtered sample
        // across mortar lines. Flat regions and linear slopes stay unbiased.
        let slope = |dx: isize, dy: isize| {
            let smooth = |distance: isize| {
                let (u, v) = (x + distance * dx, y + distance * dy);
                (at(u + dy, v - dx) + 2. * at(u, v) + at(u - dy, v + dx)) * 0.25
            };
            let fine = at(x - dx, y - dy) - at(x + dx, y + dy);
            0.75 * fine
                + 0.25 * (smooth(-1) - smooth(1))
                + 0.35 * (smooth(-2) - smooth(2))
                + 0.12 * (smooth(-4) - smooth(4))
        };
        let n = Vec3::new(0.62 * slope(1, 0), 0.62 * slope(0, 1), 1.).normalize();
        let ring = |r: isize| (at(x - r, y) + at(x + r, y) + at(x, y - r) + at(x, y + r)) * 0.25;
        let local = ring(2);
        let fine = ((height[i] - local) * 45.).clamp(-7., 7.);
        // A separate, bounded band brings out wider cracks after exposure
        // correction, without sharpening the same sample a second time.
        let lift = fine + ((local - ring(6)) * 32.).clamp(-5., 5.);
        diffuse.extend(
            (rgb + Vec3::splat(lift))
                .to_array()
                .map(|v| v.round() as u8),
        );
        diffuse.push(255);
        normal.extend([
            ((0.5 + 0.5 * n.x) * 255.).round() as u8,
            ((0.5 + 0.5 * n.y) * 255.).round() as u8,
            ((0.5 + 0.5 * n.z) * 255.).round() as u8,
            255,
        ]);
    }
    (diffuse, normal)
}

// A few shattered blocks in st398 have zero normals. Reconstruct only
// those corners using source strip winding. Preserve all authored seams.
fn repair_normals(group: &mut StageMeshGroup) {
    if group.vertices.iter().all(|v| v.normal.is_normalized()) {
        return;
    }
    let mut sum = vec![Vec3::ZERO; group.vertices.len()];
    for strip in group
        .strips
        .values()
        .flat_map(|s| s.split(|&i| i == u16::MAX))
    {
        for (i, face) in strip.windows(3).enumerate() {
            let ids = [face[0], face[1], face[2]].map(usize::from);
            let [a, b, c] = ids.map(|v| group.vertices[v].position);
            let cross = (b - a).cross(c - a);
            for j in ids {
                sum[j] += if i % 2 == 0 { cross } else { -cross };
            }
        }
    }
    for (v, n) in group.vertices.iter_mut().zip(sum) {
        if !v.normal.is_normalized() {
            v.normal = n.try_normalize().unwrap_or(Vec3::Y);
        }
    }
}

// An original unbumped corner can span both sides of a mirrored strip.
// Floor tiles also share corners rotated by 180 degrees: same handedness
// but their tangent vectors cancel. Split against the final half-precision
// UVs, without moving, welding or reorienting the source triangles.
fn split_mirrors(group: &mut StageMeshGroup) -> Result<()> {
    for v in &mut group.vertices {
        v.uv = v.uv.map(|x| half::f16::from_f32(x).to_f32());
    }
    let mut uses = vec![Vec::<(bool, Vec3, u16)>::new(); group.vertices.len()];
    for indices in group.strips.values_mut() {
        let mut rebuilt = Vec::with_capacity(indices.len());
        for strip in indices.split(|&i| i == u16::MAX) {
            for (ordinal, tri) in strip.windows(3).enumerate() {
                let ids = [tri[0], tri[1], tri[2]];
                let [a, b, c] = ids.map(|i| group.vertices[usize::from(i)]);
                let face = (b.position - a.position).cross(c.position - a.position);
                let det = (b.uv - a.uv).perp_dot(c.uv - a.uv);
                let mut corners = ids;
                if det.abs() > 1e-10 && face.length_squared() > 1e-16 {
                    let t = ((b.position - a.position) * (c.uv.y - a.uv.y)
                        - (c.position - a.position) * (b.uv.y - a.uv.y))
                        / det;
                    for id in &mut corners {
                        let v = group.vertices[*id as usize];
                        let tangent = (t - v.normal * t.dot(v.normal)).normalize_or_zero();
                        let sign = face.dot(v.normal) * det < 0.;
                        let chosen = &mut uses[*id as usize];
                        if let Some((_, _, mapped)) = chosen
                            .iter()
                            .find(|(s, axis, _)| *s == sign && axis.dot(tangent) > 0.0)
                        {
                            *id = *mapped;
                        } else {
                            if !chosen.is_empty() {
                                ensure!(
                                    group.vertices.len() < u16::MAX as usize,
                                    "too many Tower seams"
                                );
                                *id = group.vertices.len() as u16;
                                group.vertices.push(v);
                            }
                            chosen.push((sign, tangent, *id));
                        }
                    }
                }
                if ordinal > 0 && rebuilt.ends_with(&corners[..2]) {
                    rebuilt.push(corners[2]);
                } else {
                    if !rebuilt.is_empty() {
                        rebuilt.push(u16::MAX);
                    }
                    // The repeated head restores odd parity at a mid-strip seam.
                    if ordinal % 2 == 1 {
                        rebuilt.push(corners[0]);
                    }
                    rebuilt.extend(corners);
                }
            }
        }
        *indices = rebuilt;
    }
    Ok(())
}

// MOD stream layout belongs to a whole batch. Split only mixed runs and
// retain the original material order, strip restart words and render tier.
pub(crate) fn split_batches(
    groups: Vec<StageMeshGroup>,
    normals: &BTreeMap<u32, usize>,
) -> Result<Vec<StageMeshGroup>> {
    let mut out: Vec<StageMeshGroup> = Vec::new();
    for group in groups {
        let mapped = |m: &u32| normals.contains_key(m);
        if group.strips.keys().all(mapped) || !group.strips.keys().any(mapped) {
            out.push(group);
            continue;
        }
        let mut current = None;
        let mut remap = vec![u16::MAX; group.vertices.len()];
        for (mat, mut indices) in group.strips {
            if current != Some(mapped(&mat)) {
                current = Some(mapped(&mat));
                remap.fill(u16::MAX);
                out.push(StageMeshGroup {
                    vertices: Vec::new(),
                    strips: BTreeMap::new(),
                    transparent: group.transparent,
                });
            }
            let batch = out.last_mut().unwrap();
            for idx in indices.iter_mut().filter(|i| **i != u16::MAX) {
                let old = usize::from(*idx);
                if remap[old] == u16::MAX {
                    remap[old] = batch.vertices.len() as u16;
                    batch.vertices.push(group.vertices[old]);
                }
                *idx = remap[old];
            }
            batch.strips.insert(mat, indices);
        }
    }
    for group in &mut out {
        if group.strips.keys().any(|id| normals.contains_key(id)) {
            repair_normals(group);
            split_mirrors(group)?;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_black_and_separate_room_palettes() {
        for (nso, image) in [(1160, 4), (1160, 1), (1154, 3), (1154, 1)] {
            let mut prev = Vec3::ZERO;
            assert_eq!(grade(nso, image, prev), prev);
            for value in 1..=255 {
                let p = grade(nso, image, Vec3::splat(value as f32));
                assert!(p.cmpgt(prev).all() && p.max_element() < 255.);
                prev = p;
            }
            if nso == 1160 || image == 1 {
                assert!(prev.x > prev.y && prev.x > prev.z);
            } else {
                assert!(prev.z > prev.x && prev.x > prev.y);
            }
        }
    }

    #[test]
    fn tower_grain_filter_preserves_chips_and_flat_colour() {
        let mut stone = [85, 91, 100, 255].repeat(64);
        clean_stone(&mut stone, 8, 8, true);
        assert_eq!(
            refine(&stone, 8, 8, true, true),
            [85, 91, 100, 255].repeat(256)
        );
        stone[0..3].copy_from_slice(&[6; 3]);
        stone[4..7].copy_from_slice(&[105; 3]);
        clean_stone(&mut stone, 8, 8, true);
        assert_eq!(&stone[..3], &[6; 3]);
        assert!(stone[5] > 91 && stone[5] < 105);
    }

    #[test]
    fn gate_lighting_is_local_and_follows_the_surface() {
        let mut vertex = StageVertex {
            position: Vec3::new(2496., 710., -445.),
            normal: -Vec3::X,
            uv: Vec2::ZERO,
            color: [68, 68, 68, 255],
        };
        let first = corridor(vertex);
        assert!(first[0] > 55 && first[0] > first[1]);
        vertex.position.z = 940.;
        assert_eq!(first, corridor(vertex));
        vertex.position.x = -1500.;
        assert_eq!(&corridor(vertex)[..3], &[3, 3, 7]);
    }

    #[test]
    fn mirrors_and_rotated_tiles_keep_odd_triangle_winding() {
        let mut vertices =
            [Vec3::ZERO, Vec3::X, Vec3::Z, Vec3::X + Vec3::Z].map(|position| StageVertex {
                normal: Vec3::Y,
                uv: Vec2::new(position.x, position.z),
                position,
                color: StageVertex::NEUTRAL_COLOR,
            });
        vertices[3].uv = Vec2::ZERO;
        let mut group = StageMeshGroup {
            vertices: vertices.to_vec(),
            strips: BTreeMap::from([(0, vec![0, 1, 2, 3])]),
            transparent: false,
        };
        split_mirrors(&mut group).unwrap();
        assert_eq!(group.strips[&0], vec![0, 1, 2, u16::MAX, 4, 4, 5, 3]);
        for j in 1..=2 {
            assert_eq!(group.vertices[j].position, group.vertices[j + 3].position);
        }
    }

    #[test]
    fn mixed_streams_keep_indices_and_patch_only_missing_normals() {
        let mut vertices =
            [Vec3::ZERO, Vec3::X, Vec3::Z, Vec3::X + Vec3::Z].map(|position| StageVertex {
                position,
                normal: Vec3::ZERO,
                uv: Vec2::ZERO,
                color: StageVertex::NEUTRAL_COLOR,
            });
        vertices[1].normal = Vec3::X;
        let g = StageMeshGroup {
            vertices: vertices.to_vec(),
            strips: BTreeMap::from([(0, vec![0, 1, 2, 3]), (1, vec![3, 1, 2, u16::MAX, 3, 2, 1])]),
            transparent: false,
        };
        let out = split_batches(vec![g], &BTreeMap::from([(0, 0)])).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].vertices[1].normal, Vec3::X);
        assert_eq!(out[0].vertices[3].normal, -Vec3::Y);
        assert_eq!(out[1].strips[&1], vec![0, 1, 2, u16::MAX, 0, 2, 1]);
        assert_eq!(out[1].vertices[0].position, Vec3::X + Vec3::Z);
    }
    #[test]
    fn constant_and_tiled_surfaces() {
        let src = [45, 100, 200, 255].repeat(16);
        for wrap in [true, false] {
            let (a, n) = relief(&src, 4, 4, wrap);
            assert_eq!(a, [45, 100, 200, 255].repeat(64));
            assert_eq!(n, [128, 128, 255, 255].repeat(64));
        }
        let ramp: Vec<_> = (0u8..16)
            .flat_map(|i| [i % 4 * 70, i % 4 * 70, i % 4 * 70, 255])
            .collect();
        let (_, normal) = relief(&ramp, 4, 4, true);
        assert!(normal[0] > 128 && normal[16] < 128);
        assert!(normal.chunks_exact(4).all(|p| p[1] == 128 && p[3] == 255));
    }
    #[test]
    fn relief_normals_are_unit_length_across_tile_edges() {
        let tiles: Vec<u8> = (0..64)
            .flat_map(|i| [if (i % 8) < (i / 8) { 12 } else { 244 }; 4])
            .collect();
        let (_, normal) = relief(&tiles, 8, 8, true);
        let twice: Vec<_> = tiles
            .chunks_exact(32)
            .flat_map(|row| row.iter().chain(row).copied())
            .collect();
        let (_, repeat) = relief(&twice, 16, 8, true);
        for (row, tiled) in normal.chunks_exact(64).zip(repeat.chunks_exact(128)) {
            assert_eq!(row, &tiled[..64]);
            assert_eq!(row, &tiled[64..]);
            for p in row.chunks_exact(4) {
                let n = Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) - Vec3::splat(127.5);
                assert!((n.length() - 127.5).abs() < 1.);
            }
        }
    }
}
