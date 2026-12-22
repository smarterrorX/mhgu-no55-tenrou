//! Shared Frontier hunter skeleton and lower/upper track mapping.
use crate::{lmt::bake, motion::MotionArchive, pac, rig::Rig};
use anyhow::{Context, Result, ensure};
use glam::{Quat, Vec4};
use mhgu_resource::lmt::{Track, Usage, Writer};
use std::path::Path;

// Source FSKL id -> GU logical bone ID, not the index in an armor part MOD.
// The first two FSKL nodes are the unanimated container and the motion carrier.
pub const BONES: [u8; 19] = [
    0, 14, 15, 16, 17, 18, 19, 1, 2, 5, 6, 7, 8, 9, 10, 11, 12, 3, 4,
];

pub fn sample(tracks: &[Track], bone: u8, usage: Usage, frame: usize, default: Vec4) -> Vec4 {
    tracks
        .iter()
        .find(|t| t.bone == bone && t.usage == usage)
        .map_or(default, |t| t.samples[frame.min(t.samples.len() - 1)])
}

pub fn merge(rig: &Rig, layers: [Vec<Track>; 2], frames: usize) -> Result<Vec<Track>> {
    let mut tracks: Vec<_> = layers
        .into_iter()
        .flatten()
        .filter(|t| t.bone != 255)
        .collect();
    ensure!(
        tracks
            .iter()
            .all(|t| t.bone != 0 && (t.bone != 1 || t.usage != Usage::Scale)),
        "unexpected animated scene root or carrier scale"
    );
    let mut root = Vec::new();
    let mut hips = Vec::new();
    let mut pos = Vec::new();
    let bind = Vec4::from_array(crate::rig::rotation(rig.joints[2].angles).to_array());
    for frame in 0..frames {
        let carrier =
            Quat::from_array(sample(&tracks, 1, Usage::Rotation, frame, Vec4::W).to_array());
        let rot = sample(&tracks, 2, Usage::Rotation, frame, bind);
        let offset = sample(
            &tracks,
            2,
            Usage::Translation,
            frame,
            rig.joints[2].pos.extend(1.),
        );
        let q = Vec4::from_array((carrier * Quat::from_array(rot.to_array())).to_array());
        hips.push(if hips.last().is_some_and(|p: &Vec4| p.dot(q) < 0.) {
            -q
        } else {
            q
        });
        pos.push((carrier * offset.truncate()).extend(1.));
        root.push(sample(&tracks, 1, Usage::Translation, frame, Vec4::W));
    }
    tracks.retain(|t| t.bone > 2 || t.bone == 2 && t.usage == Usage::Scale);
    for t in &mut tracks {
        t.bone = BONES[t.bone as usize - 2];
        if t.samples.len() > 1 {
            t.samples.resize(frames, *t.samples.last().unwrap());
        }
    }
    for (bone, usage, mut samples) in [
        (255, Usage::RootTranslation, root),
        (0, Usage::Translation, pos),
        (0, Usage::Rotation, hips),
    ] {
        if samples.iter().all(|v| *v == samples[0]) {
            samples.truncate(1);
        }
        tracks.push(Track {
            bone,
            usage,
            samples,
        });
    }
    Ok(tracks)
}

pub fn hunter_rig(dat: &Path, sex: &str) -> Result<Rig> {
    let model = pac::decode(std::fs::read(
        dat.join(format!("parts/{sex}00/{sex}_editpl.bin")),
    )?)?;
    let rig = Rig::parse(&pac::member(&model, 1)?)?;
    ensure!(
        rig.joints.len() == 21 && (0..21).all(|i| rig.by_id.get(&(i as u16)) == Some(&i)),
        "unrecognized hunter skeleton"
    );
    Ok(rig)
}

/// Adapt a monster's paired hunter reactions to a private GU motion bank.
/// A source actor selects the upper layer by adding 200 to the lower ID.
pub fn reaction_bank(dat: &Path, bytes: &[u8], pairs: &[(u16, u8)]) -> Result<Vec<u8>> {
    ensure!(
        !pairs.is_empty() && pairs.len() <= 128,
        "invalid hunter reaction count"
    );
    let archive = MotionArchive::from_directory(bytes)?;
    let mut writer = Writer::new(128 + pairs.len())?;
    for (model, sex) in ["m", "f"].into_iter().enumerate() {
        let rig = hunter_rig(dat, sex)?;
        for (slot, &(id, passes)) in pairs.iter().enumerate() {
            let layer = |number: usize, channel| -> Result<_> {
                let m = archive
                    .motion_by_native_id(number)?
                    .with_context(|| format!("missing hunter motion {number}"))?;
                let (frames, tracks) = bake(&m, &rig, Some(channel), Some(0))
                    .with_context(|| format!("invalid hunter motion {number}"))?;
                Ok((frames, tracks, (m.metadata_present, m.metadata)))
            };
            let (lo, lower, start) = layer(usize::from(id), 0)?;
            let (hi, upper, other) = layer(usize::from(id) + 200, 1)?;
            ensure!(
                lo == hi && lo > 1,
                "inconsistent hunter layers at {id}: {lo}/{hi}"
            );
            ensure!(start == other && passes > 0, "inconsistent loop at {id}");
            let mut frames = lo + 2;
            let mut tracks = merge(&rig, [lower, upper], frames as usize)?;
            if passes > 1 {
                let restart = f32::from_bits(start.1);
                ensure!(
                    start.0 == 1 && restart.fract() == 0. && (0. ..lo as f32).contains(&restart),
                    "missing loop point for hunter motion {id}"
                );
                frames = repeat(&mut tracks, frames, restart as u32, passes)?;
            }
            writer.clip(model * 128 + slot, frames, &tracks)?;
            eprintln!(
                "hunter {sex} MOT {id}/{} -> slot {} ({frames} frames)",
                id + 200,
                model * 128 + slot
            );
        }
    }
    Ok(writer.finish())
}

// 108FE370 advances past the inclusive final pose before wrapping. GU must
// reach a real terminal flag after the last pass so the hunter can recover.
fn repeat(tracks: &mut [Track], frames: u32, restart: u32, passes: u8) -> Result<u32> {
    let stride = frames - 1 - restart;
    let mut total = frames;
    for _ in 1..passes {
        crate::lmt::finish_loop(tracks, restart, total)?;
        for track in tracks.iter_mut().filter(|t| t.samples.len() > 1) {
            let keys = &mut track.samples;
            let offset = keys[total as usize - 1] - keys[restart as usize];
            for i in restart + 1..=frames - 3 {
                let mut key = keys[i as usize];
                if track.usage == Usage::RootTranslation {
                    key += offset;
                } else if track.usage == Usage::Rotation && key.dot(*keys.last().unwrap()) < 0. {
                    key = -key;
                }
                keys.push(key);
            }
            keys.resize((total + stride) as usize, *keys.last().unwrap());
        }
        total += stride;
    }
    Ok(total)
}
