//! Offline weapon-surface pass. Reconstruct the 128-pixel PC maps before
//! computing normals. Do not interpolate across transparent UV islands.
use anyhow::{Result, ensure};
use glam::{Vec3, Vec4};
use mhfz_resource::image::Image;
use std::{fs, path::Path};
pub struct Maps {
    pub w: u32,
    pub h: u32,
    pub base: Vec<u8>,
    pub normal: Vec<u8>,
    pub spec: Vec<u8>,
}
fn rgb(l: f32, stops: &[[u8; 3]]) -> Vec3 {
    let i = l.clamp(0., 0.99999) * (stops.len() - 1) as f32;
    let get = |n: usize| Vec3::from_array(stops[n].map(f32::from));
    get(i as usize).lerp(get(i as usize + 1), i.fract())
}
fn lum(p: Vec3) -> f32 {
    p.dot(Vec3::new(0.23, 0.64, 0.13))
}
// Retain the plate/handle boundaries of the PC atlas. Restrict intense
// highlights to the inserts, cold edge and the faceted cutting surfaces.
fn shade(p: Vec3, mode: &str, style: usize, u: f32, v: f32) -> Vec3 {
    const ICE: [[u8; 3]; 6] = [
        [20, 31, 65],
        [52, 83, 138],
        [91, 152, 198],
        [146, 204, 234],
        [197, 232, 249],
        [235, 249, 255],
    ];
    const STORM: [[u8; 3]; 6] = [
        [12, 15, 55],
        [26, 42, 115],
        [31, 78, 178],
        [32, 146, 215],
        [74, 220, 239],
        [200, 247, 255],
    ];
    let ramp = [
        [9, 8, 20],
        [34, 29, 54],
        [69, 62, 93],
        [118, 111, 144],
        [168, 167, 192],
        [215, 224, 244],
        [245, 248, 255],
    ];
    let gem = if style == 0 { &ICE } else { &STORM };
    let (x, y) = (u * 256., v * 256.);
    if mode == "prism" {
        if u < 0.039 {
            return rgb(v, &[[43, 21, 73], [116, 68, 157], [208, 154, 225]]);
        }
        // A pair of engraved channels and a coloured ridge. No extra
        // emitter, voice, light or material animation is needed per blade.
        let ridge = (1. - (u - 0.52).abs() * 2.).max(0.);
        let flute = ((u - 0.5).abs() - 0.33).abs();
        let cut = (1. - flute * 48.).max(0.);
        let vein = (1. - ((u + v * 0.21 + 0.014 * (y * 0.09).sin()) - 0.56).abs() * 42.).max(0.);
        let value =
            0.17 + 0.52 * v + 0.21 * ridge + 0.18 * cut + 0.16 * vein + 0.06 * lum(p) / 255.;
        return rgb(value, gem);
    }
    let l = lum(p) / 255.;
    let chroma = (p.max_element() - p.min_element()) / 255.;
    let blue = ((p.z - p.x + 8.) / 70.).clamp(0., 1.);
    let edge = (chroma * 2.2 + 0.12).clamp(0., 1.);
    let mut mix = blue * edge;
    if mode == "original" {
        let masked = ((p.z - p.x - 9.) / 68.).clamp(0., 1.);
        let highlight = rgb((l + 0.03).min(1.), gem);
        let coverage = if style == 0 { 0.58 } else { 0.92 };
        let body = p.lerp(
            rgb(l.powf(0.91), &ramp),
            if style == 0 { 0.18 } else { 0.07 },
        );
        return body.lerp(highlight, masked * coverage);
    }
    if mode == "drive" {
        mix = mix.max((blue * 1.45 + chroma * 0.4).clamp(0., 1.));
    }
    let veins = (0.5 + 0.5 * ((x + y * 0.56) * 0.33 + 0.47 * (y * 0.22).cos()).sin()).powi(12);
    let tint = rgb((l * 0.96 + 0.09 + veins * 0.055).min(1.), gem);
    let plate = rgb(l.powf(0.86), &ramp);
    if mode == "alloy" {
        // Pale raised edges, violet recesses, a cyan fracture at the
        // boundary of each steel plate. Preserve the source value pattern.
        let band = (1. - ((l - 0.53) * 4.1).abs()).max(0.);
        let seam = ((x * 0.135 + y * 0.28 + 2.2 * (x * 0.065).sin()).sin() * 0.5 + 0.5).powi(8);
        mix = mix.max(0.10 + 0.28 * band + seam * (0.14 + 0.37 * band) + veins * 0.17);
    }
    let steel = plate.lerp(rgb(l, gem), if style == 0 { 0.08 } else { 0.29 });
    steel.lerp(tint, mix.clamp(0., 1.))
}
fn bytes(v: Vec3, a: u8) -> [u8; 4] {
    let [r, g, b] = v.to_array().map(|c| c.round().clamp(0., 255.) as u8);
    [r, g, b, a]
}
fn png(path: &Path, w: u32, h: u32, d: &[u8]) -> Result<()> {
    let mut enc = png::Encoder::new(fs::File::create(path)?, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header()?;
    writer.write_image_data(d)?;
    Ok(())
}
impl Maps {
    pub fn preview(&self, dest: &Path, key: &str) -> Result<()> {
        for (suffix, data) in [("BM", &self.base), ("NM", &self.normal), ("SM", &self.spec)] {
            png(
                &dest.join(format!("{key}_{suffix}.png")),
                self.w,
                self.h,
                data,
            )?;
        }
        Ok(())
    }
    pub fn create(src: &Image, mode: &str, style: usize) -> Result<Self> {
        ensure!(
            matches!(style, 0 | 2) && matches!(mode, "original" | "alloy" | "prism" | "drive"),
            "unknown surface"
        );
        let (a, b) = (src.width as i32, src.height as i32);
        ensure!(a >= 2 && b >= 2 && a <= 1024 && b <= 1024, "bad atlas");
        // Keep hand inserts compact. The atlas is 128² on the PC build.
        let scale = if mode == "prism" || a >= 512 || b >= 512 {
            1
        } else if a <= 128 && b <= 128 {
            4
        } else {
            2
        };
        let (w, h) = (a * scale, b * scale);
        let px = |x: i32, y: i32| {
            let i = ((y.clamp(0, b - 1) * a + x.clamp(0, a - 1)) * 4) as usize;
            Vec4::new(
                src.rgba[i] as f32,
                src.rgba[i + 1] as f32,
                src.rgba[i + 2] as f32,
                src.rgba[i + 3] as f32,
            )
        };
        let mut data = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let (cx, cy) = (x / scale, y / scale);
                let base = px(cx, cy);
                let offset = |p: i32| ((p % scale) as f32 + 0.5) / (scale as f32) - 0.5;
                let (sx, sy) = (offset(x), offset(y));
                let (dx, dy) = (sx.signum() as i32, sy.signum() as i32);
                let (fx, fy) = (sx.abs(), sy.abs());
                let mut sum = (1. - fx) * (1. - fy);
                let mut c = base * sum;
                for (i, j, w) in [
                    (dx, 0, fx * (1. - fy)),
                    (0, dy, (1. - fx) * fy),
                    (dx, dy, fx * fy),
                ] {
                    if w == 0. {
                        continue;
                    }
                    let t = px(cx + i, cy + j);
                    if (t.w - base.w).abs() > 60. {
                        continue;
                    }
                    let delta = lum(t.truncate()) - lum(base.truncate());
                    let weight = w / (1. + (delta / 107.).powi(2));
                    c += weight * t;
                    sum += weight;
                }
                let u = (x as f32 + 0.5) / w as f32;
                let v = (y as f32 + 0.5) / h as f32;
                let albedo = shade(c.truncate() / sum, mode, style, u, v);
                data.push((albedo, if mode == "prism" { 255 } else { base.w as u8 }));
            }
        }
        let at = |x: i32, y: i32| data[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
        let mut result = Self {
            w: w as u32,
            h: h as u32,
            base: vec![],
            normal: vec![],
            spec: vec![],
        };
        for y in 0..h {
            for x in 0..w {
                let (c, a) = at(x, y);
                let neighbor = |i, j| {
                    let (n, t) = at(x + i, y + j);
                    if t < 128 || a < 128 { c } else { n }
                };
                let (l, r, b, t) = (
                    neighbor(-1, 0),
                    neighbor(1, 0),
                    neighbor(0, 1),
                    neighbor(0, -1),
                );
                let local = c - (l + r + b + t) * 0.25;
                let detail = local.clamp(Vec3::splat(-14.), Vec3::splat(14.)) * 0.49;
                let n = Vec3::new(lum(l - r) * 0.0036, lum(t - b) * 0.0036, 1.).normalize();
                let cold = ((c.z - c.x) / 110.).clamp(0., 1.);
                let gloss =
                    (9. + 0.105 * lum(c) + cold * 11. + 0.13 * lum(detail).abs()).clamp(4., 52.);
                result.base.extend(bytes(c + detail, a));
                result.normal.extend(bytes((n + Vec3::ONE) * 127.5, 255));
                result
                    .spec
                    .extend(bytes(Vec3::new(0.88, 0.94, 1.) * gloss, 255));
            }
        }
        Ok(result)
    }
}
