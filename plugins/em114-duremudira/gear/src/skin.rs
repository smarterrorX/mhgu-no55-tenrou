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
fn shade(p: Vec3, mode: &str, x: f32, y: f32) -> Vec3 {
    // Preserve each original emperor/abyss atlas. The other tower arms
    // use silver lamellae, cold violet steel and the same cyan edge family.
    if mode == "original" {
        return p;
    }
    let ramp = [
        [9, 8, 20],
        [34, 29, 54],
        [69, 62, 93],
        [118, 111, 144],
        [168, 167, 192],
        [215, 224, 244],
        [245, 248, 255],
    ];
    let gem = [
        [15, 12, 47],
        [46, 36, 119],
        [51, 73, 175],
        [50, 154, 215],
        [102, 228, 252],
        [220, 251, 255],
    ];
    let l = lum(p) / 255.;
    let chroma = (p.max_element() - p.min_element()) / 255.;
    let blue = ((p.z - p.x + 8.) / 70.).clamp(0., 1.);
    let edge = (chroma * 2.2 + 0.12).clamp(0., 1.);
    let mut mix = if mode == "ice" {
        0.76 + 0.21 * edge
    } else {
        blue * edge
    };
    if mode == "drive" {
        mix = mix.max((blue * 1.45 + chroma * 0.4).clamp(0., 1.));
    }
    let veins = (0.5 + 0.5 * ((x + y * 0.56) * 0.33 + 0.47 * (y * 0.22).cos()).sin()).powi(12);
    let tint = rgb((l * 0.96 + 0.09 + veins * 0.055).min(1.), &gem);
    let plate = rgb(l.powf(0.86), &ramp);
    if mode == "alloy" {
        // Pale raised edges, violet recesses, a cyan fracture at the
        // boundary of each steel plate. Preserve the source value pattern.
        let band = (1. - ((l - 0.53) * 4.1).abs()).max(0.);
        let seam = ((x * 0.135 + y * 0.28 + 2.2 * (x * 0.065).sin()).sin() * 0.5 + 0.5).powi(8);
        mix = mix.max(0.10 + 0.28 * band + seam * (0.14 + 0.37 * band) + veins * 0.17);
    }
    plate.lerp(tint, mix.clamp(0., 1.))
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
    pub fn create(src: &Image, mode: &str) -> Result<Self> {
        ensure!(
            matches!(mode, "original" | "alloy" | "ice" | "drive"),
            "unknown surface"
        );
        let (a, b) = (src.width as i32, src.height as i32);
        ensure!(a >= 2 && b >= 2 && a <= 1024 && b <= 1024, "bad atlas");
        let (w, h) = (a * 2, b * 2);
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
                let (cx, cy) = (x / 2, y / 2);
                let base = px(cx, cy);
                let (dx, dy) = ((x % 2) * 2 - 1, (y % 2) * 2 - 1);
                let mut c = base * 9.;
                let mut sum = 9.;
                for (i, j, w) in [(dx, 0, 3.), (0, dy, 3.), (dx, dy, 1.)] {
                    let t = px(cx + i, cy + j);
                    if (t.w - base.w).abs() > 60. {
                        continue;
                    }
                    let delta = (lum(t.truncate()) - lum(base.truncate())).abs();
                    let weight = w / (1. + (delta / 97.).powi(2));
                    c += weight * t;
                    sum += weight;
                }
                let albedo = shade(c.truncate() / sum, mode, x as f32, y as f32);
                data.push((albedo, base.w as u8));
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
                let detail = local.clamp(Vec3::splat(-14.), Vec3::splat(14.)) * 0.38;
                let n = Vec3::new(lum(l - r) * 0.0026, lum(t - b) * 0.0026, 1.).normalize();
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
