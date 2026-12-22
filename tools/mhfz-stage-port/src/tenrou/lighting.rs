//! GU m02 supplies the light rig, not the Tower palette. Update named, single-key
//! channels on the original SDL. Keep camera, shadow map size, flags and event timing.
use anyhow::{Context, Result, ensure};
use mhgu_resource::sdl::{Node, Scene, Value::*, Values, key_stride};

type Channel = (&'static str, &'static str, &'static [f32]);

// From the entrance, the broken wall is to the right (+Z). Share the
// direction between shadow casters and the floor, all in ShadowGroup0.
const DAYLIGHT: &[f32] = &[0.25, 0.75, 0.61237246];

// Amber spill at the threshold. Leave player lighting alone.
const ENTRY: &[Channel] = &[
    ("ColorFog", "mStart", &[400.]),
    ("ColorFog", "mEnd", &[6700.]),
    ("ColorFog", "mDensity", &[0.19]),
    ("ColorFog", "mColor", &[0.58, 0.315, 0.18]),
    ("StageDataSet", "light1-inf1-Color", &[1.45, 1.24, 1.08]),
    ("StageDataSet", "light1-inf2-Color", &[0.78, 0.65, 0.55]),
    ("StageDataSet", "light1-hemi-Color", &[0.32, 0.244, 0.178]),
    (
        "StageDataSet",
        "light1-hemi-RevColor",
        &[0.135, 0.09, 0.065],
    ),
    ("AmbientLight", "mColor", &[0.43, 0.32, 0.244]),
    ("PL01-InfiniteLight", "mDir", &[-0.111, 0.824, 0.5556]),
    ("s2-InfiniteLight", "mDir", &[-0.111, 0.824, 0.5556]),
    ("s2-InfiniteLight", "mBalance", &[0.]),
    ("s2-InfiniteLight", "mColor", &[0.97, 0.83, 0.69]),
    ("StableShadow", "mShadowDepthBias", &[1.5]),
];

// Match the still-unfrozen guardian room. Vanilla m02 has a green secondary
// light and cyan fog already at maximum before the player reaches the boss.
const ARENA: &[Channel] = &[
    ("ColorFog", "mStart", &[1250.]),
    ("ColorFog", "mEnd", &[8800.]),
    ("ColorFog", "mDensity", &[0.13]),
    ("ColorFog", "mColor", &[0.27, 0.224, 0.35]),
    ("StageDataSet", "light1-inf1-Color", &[1.32, 1.26, 1.35]),
    ("StageDataSet", "light1-inf2-Color", &[0.61, 0.56, 0.71]),
    ("StageDataSet", "light1-hemi-Color", &[0.27, 0.248, 0.34]),
    (
        "StageDataSet",
        "light1-hemi-RevColor",
        &[0.133, 0.118, 0.165],
    ),
    ("StageDataSet", "light2-inf2-Color", &[0.45, 0.43, 0.51]),
    ("StageDataSet", "light2-hemi-Color", &[0.18, 0.16, 0.24]),
    (
        "StageDataSet",
        "light2-hemi-RevColor",
        &[0.133, 0.118, 0.165],
    ),
    ("AmbientLight", "mColor", &[0.495, 0.465, 0.65]),
    // Match the receiver channel present in m03d, m14d and m25d a01.
    ("s2-InfiniteLight", "ShadowGroup0", &[1.]),
    ("s2-InfiniteLight", "mDir", DAYLIGHT),
    ("PL01-InfiniteLight", "mDir", DAYLIGHT),
    ("EM01-InfiniteLight", "mDir", DAYLIGHT),
    ("s2-InfiniteLight", "mBalance", &[0.]),
    ("s2-InfiniteLight", "mColor", &[1.18, 1.15, 1.21]),
    ("StableShadow", "mShadowDepthBias", &[1.5]),
    // The HD diffuse maps keep their authored values. Budget one unit
    // for key + upper hemisphere, excluding the opposite fill. Avoid a
    // second tint on silver highlights. Only the monster rig is affected.
    ("EM01-InfiniteLight", "mColor", &[0.75; 3]),
    ("EM03-HemiSphereLight", "mRevColor", &[0.20; 3]),
];

pub(crate) fn bake(d: &mut Vec<u8>, area: u8) -> Result<()> {
    let profile = match area {
        0 => ENTRY,
        1 => ARENA,
        _ => anyhow::bail!("unexpected Tower area"),
    };
    let mut channels = d.clone();
    patch(&mut channels, profile)?;
    let direction = profile
        .iter()
        .find(|(g, k, _)| *g == "PL01-InfiniteLight" && *k == "mDir")
        .context("missing PL01 direction")?
        .2;
    *d = shadows(&channels, direction)?;
    Ok(())
}

// m02 contains only nine StableShadow properties, relying on layer
// defaults. Supply the remaining m03a01d values explicitly for both
// Tower areas. Keep the PL01 target and its directional fallback in sync.
fn shadows(d: &[u8], dir: &[f32]) -> Result<Vec<u8>> {
    let count = u16::from_le_bytes([d[6], d[7]]) as usize;
    let word = |i: usize| u32::from_le_bytes(d[i..i + 4].try_into().unwrap());
    let strings = word(20) as usize;
    let mut s = Scene {
        hash: word(8),
        duration: word(12),
        flags: word(16),
        nodes: Vec::new(),
    };
    let mut parent = Vec::new();
    let mut shadow = None;
    for i in 0..count {
        let row = 24 + 32 * i;
        let kind = d[row];
        let ty = d[row + 1];
        let keys = word(row) >> 16;
        let name = d
            .get(strings + word(row + 8) as usize..)
            .context("bad light name")?;
        let end = name.iter().position(|&x| x == 0).context("SDL name")?;
        let name = std::str::from_utf8(&name[..end])?.to_owned();
        let owner = word(row + 4);
        ensure!(
            keys <= 1 && !matches!(kind, 13 | 14) && word(row + 16) == 0 && word(row + 20) == 0,
            "unexpected m02 track {name}"
        );
        let (times, bytes) = if keys == 1 {
            let t = word(row + 24) as usize;
            let v = word(row + 28) as usize;
            let n = key_stride(kind)?;
            ensure!(
                t >= 24 + count * 32
                    && v >= 24 + count * 32
                    && t + 4 <= strings
                    && v + n <= strings,
                "bad light track {name}"
            );
            if kind == 12 {
                ensure!(
                    name == "mpTargetLight"
                        && word(v) == 1
                        && s.nodes
                            .get(1)
                            .is_some_and(|n| n.name == "PL01-InfiniteLight"),
                    "unexpected m02 shadow target"
                );
            }
            (vec![word(t)], d[v..v + n].to_vec())
        } else {
            (vec![], vec![])
        };
        let is_shadow = name == "StableShadow";
        let id = s.push(Node {
            name,
            kind,
            ty,
            parent: if kind >= 5 {
                *parent.get(owner as usize).context("invalid light parent")?
            } else {
                owner
            },
            class: word(row + 12),
            times,
            values: Values::Bytes(bytes),
        });
        parent.push(id);
        if is_shadow {
            ensure!(
                kind == 2 && word(row + 12) == 0x032c_e905 && shadow.replace(i).is_none(),
                "bad StableShadow"
            );
            for (key, value) in [
                ("Move", Bool(true)),
                ("Draw", Bool(true)),
                ("Fix", Bool(false)),
                ("mDrawMode", Uint(1)),
                ("mDrawView", Uint(15)),
                ("mShadowGroup", Uint(0)),
                ("mShadowMapType", Uint(0)),
                ("mShadowDistanceScaledDepthBias", Float(0.)),
                ("mShadowSlopeDepthBias", Float(0.)),
                ("mStandBy", Bool(false)),
                ("mMappedToLight", Bool(false)),
                ("mDClipEnable", Bool(false)),
                ("mDeferredShadow", Bool(false)),
                ("mManagedType", Uint(0)),
                ("mPriorityBias", Float(0.)),
                ("mVSMBlurType", Uint(0)),
                ("mDispersion", Float(1.)),
                ("mVarianceEpsilon", Float(0.0001)),
                ("mPmaxPower", Float(4.)),
                ("mPCFType", Uint(1)),
                ("mBorderGradation", Float(0.35)),
                ("mLightDir", Vector([dir[0], dir[1], dir[2], 0.])),
                ("mCascadeEnable", Bool(true)),
                ("mCascadeMode", Uint(3)),
                ("mSmoothCascade", Bool(false)),
                ("mCascadeSplitCustomizeEnable", Bool(false)),
                ("mThreshold0", Float(0.083333)),
                ("mThreshold1", Float(0.25)),
            ] {
                s.set(id, key, value);
            }
        }
    }
    let target = parent[shadow.context("missing shadow rig")?];
    let tracks: std::collections::BTreeSet<_> = s
        .nodes
        .iter()
        .filter(|n| n.kind >= 5 && n.parent == target)
        .map(|n| &n.name)
        .collect();
    ensure!(
        tracks.len() == 37 && s.nodes.len() == count + 28,
        "unexpected shadow layout"
    );
    s.encode()
}

fn patch(d: &mut [u8], profile: &[Channel]) -> Result<()> {
    ensure!(
        d.len() >= 24 && d.starts_with(b"SDL\0\x16\0"),
        "expected SDL v22"
    );
    let count = u16::from_le_bytes([d[6], d[7]]) as usize;
    let table_end = 24 + 32 * count;
    let strings = u32::from_le_bytes(d[20..24].try_into()?) as usize;
    ensure!(
        table_end <= strings && strings < d.len(),
        "invalid SDL table"
    );
    let row = |i: usize, off: usize| -> usize {
        let p = 24 + i * 32 + off;
        u32::from_le_bytes(d[p..p + 4].try_into().unwrap()) as usize
    };
    let name = |i| -> Result<&str> {
        let bytes = d.get(strings + row(i, 8)..).context("SDL name offset")?;
        let n = bytes.iter().position(|&b| b == 0).context("SDL name")?;
        Ok(std::str::from_utf8(&bytes[..n])?)
    };
    let mut writes = Vec::new();
    for &(group, field, values) in profile {
        let mut at = None;
        for i in 0..count {
            let parent = row(i, 4);
            if parent >= count || name(i)? != field || name(parent)? != group {
                continue;
            }
            let tag = if group == "AmbientLight" {
                0x11508
            } else if values.len() == 3 {
                0x11408
            } else {
                0x10c09
            };
            ensure!(
                row(i, 0) == tag && row(parent, 0) == 2,
                "unexpected {group}.{field} channel"
            );
            let p = row(i, 28);
            ensure!(
                p >= table_end && p + values.len() * 4 <= strings && at.replace(p).is_none(),
                "ambiguous {group}.{field} channel"
            );
        }
        let p = at.with_context(|| format!("missing {group}.{field} channel"))?;
        writes.push((p, values));
    }
    for (p, values) in writes {
        for (dst, x) in d[p..].chunks_exact_mut(4).zip(values) {
            dst.copy_from_slice(&x.to_le_bytes());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_animation_or_missing_channels_without_partial_update() {
        let mut d = vec![0u8; 120];
        d[..8].copy_from_slice(b"SDL\0\x16\0\x02\0");
        d[20] = 92;
        d[24] = 2;
        d[56..60].copy_from_slice(&0x10c09_u32.to_le_bytes());
        d[64] = 9;
        d[84] = 88;
        d[92..108].copy_from_slice(b"ColorFog\0mStart\0");
        let original = d.clone();
        assert!(bake(&mut d, 1).is_err());
        assert_eq!(d, original);
        patch(&mut d, &ARENA[..1]).unwrap();
        assert_eq!(&d[88..92], &1250f32.to_le_bytes());
        d[58] = 2;
        assert!(patch(&mut d, &ENTRY[..1]).is_err());
        assert!(bake(&mut d[..23].to_vec(), 0).is_err());
        assert!(bake(&mut d, 2).is_err());
    }
}
