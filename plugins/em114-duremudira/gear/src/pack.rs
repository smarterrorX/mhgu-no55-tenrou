//! Build independent, self-contained weapon ARCs. No shared player archive edits.
use crate::skin::Maps;
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use mhfu::{
    arc::{self, Asset},
    model::{self, Bone, GroupedSkinMesh, MeshGroup, Vertex},
    mrl, tex,
};
use mhgu_resource as mhfu;
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Deserialize)]
struct Joint {
    id: u8,
    parent: Option<u8>,
    local: [f32; 16],
}
#[derive(Deserialize)]
struct Point([f32; 3], [f32; 3], [f32; 2], [u8; 4], [f32; 4]);
#[derive(Deserialize)]
struct Draw {
    group: u16,
    material: u32,
    v: Vec<Point>,
    triangles: Vec<[u16; 3]>,
}
#[derive(Deserialize)]
struct Part {
    name: String,
    bones: Vec<Joint>,
    draws: Vec<Draw>,
}
#[derive(Deserialize)]
struct Skin {
    source: String,
    mode: String,
}
#[derive(Deserialize)]
struct Weapon {
    id: u16,
    style: usize,
    parts: Vec<Part>,
    skins: Vec<Skin>,
}

fn mesh(draw: Draw, count: usize) -> Result<GroupedSkinMesh> {
    let mut vertices = Vec::with_capacity(draw.v.len());
    for Point(p, n, uv, bones, weights) in draw.v {
        ensure!(
            bones.iter().all(|&b| (b as usize) < count),
            "bone exceeds template"
        );
        ensure!(
            (weights.iter().sum::<f32>() - 1.).abs() < 0.001 && weights.iter().all(|&w| w >= 0.),
            "invalid influences"
        );
        let mut v = Vertex {
            position: p.into(),
            normal: Vec3::from(n).normalize_or_zero(),
            tangent: Vec3::ZERO,
            bitangent: Vec3::ZERO,
            uv: uv.into(),
            bones,
            weights,
        };
        ensure!(
            v.position.is_finite() && v.uv.is_finite(),
            "non-finite vertex"
        );
        if !v.normal.is_normalized() {
            v.normal = Vec3::Y;
        }
        vertices.push(v);
    }
    let mut indices = Vec::with_capacity(4 * draw.triangles.len());
    for tri in draw.triangles {
        let [a, b, c] = tri.map(usize::from);
        ensure!(
            a < vertices.len() && b < vertices.len() && c < vertices.len(),
            "face outside draw"
        );
        let ab = vertices[b].position - vertices[a].position;
        let ac = vertices[c].position - vertices[a].position;
        let u = vertices[b].uv - vertices[a].uv;
        let v = vertices[c].uv - vertices[a].uv;
        let det = u.perp_dot(v);
        if det.abs() > 1e-9 {
            let tan = (ab * v.y - ac * u.y) / det;
            let bitan = (ac * u.x - ab * v.x) / det;
            for i in [a, b, c] {
                vertices[i].tangent += tan;
                vertices[i].bitangent += bitan;
            }
        }
        if !indices.is_empty() {
            indices.push(65535);
        }
        indices.extend(tri);
    }
    ensure!(!indices.is_empty(), "empty mesh");
    for v in &mut vertices {
        v.tangent = (v.tangent - v.normal * v.tangent.dot(v.normal))
            .try_normalize()
            .unwrap_or_else(|| v.normal.any_orthonormal_vector());
        let ortho = v.normal.cross(v.tangent);
        v.bitangent = if ortho.dot(v.bitangent) < 0. {
            -ortho
        } else {
            ortho
        };
    }
    Ok(GroupedSkinMesh {
        group_id: draw.group,
        mesh: MeshGroup {
            vertices,
            strips: BTreeMap::from([(draw.material, indices)]),
        },
    })
}

fn part(src: Part, names: &[String]) -> Result<Vec<u8>> {
    let mut bones: Vec<Bone> = Vec::new();
    let mut ids = Vec::new();
    for b in src.bones {
        let local = Mat4::from_cols_array(&b.local);
        let world = if let Some(p) = b.parent {
            bones.get(p as usize).context("invalid parent order")?.world * local
        } else {
            local
        };
        ensure!(
            world.is_finite() && world.determinant().abs() > 0.00001,
            "singular joint"
        );
        bones.push(Bone {
            parent: b.parent,
            world,
            local,
        });
        ids.push(b.id);
    }
    let meshes = src
        .draws
        .into_iter()
        .map(|d| mesh(d, bones.len()))
        .collect::<Result<Vec<_>>>()?;
    model::encode_skinned_grouped(&bones, &meshes, names, &ids, &model::SkinLayers::default())
}

// Both hands bind the same local bank. The two non-looping tracks only
// rotate cosmetic child joints. The offhand, hit and grip transforms stay native.
fn fins(id: u16) -> Result<Asset> {
    use glam::{Quat, Vec4};
    use mhgu_resource::lmt::{Track, Usage, Writer};
    let angle = if id == 16711 { 12f32 } else { 15f32 }.to_radians();
    let mut bank = Writer::new(2)?;
    const N: u32 = 12;
    for slot in 0..2 {
        let tracks = [2, 3].map(|bone| Track {
            bone,
            usage: Usage::Rotation,
            samples: (0..N)
                .map(|frame| {
                    let t = frame as f32 / (N - 1) as f32;
                    let pos = if slot == 0 { 1. - t } else { t };
                    let smooth = pos * pos * (3. - 2. * pos);
                    let sign = if bone == 2 { -1. } else { 1. };
                    Vec4::from_array(Quat::from_rotation_y(sign * angle * smooth).to_array())
                })
                .collect(),
        });
        bank.clip_signed(slot, N, &tracks)?;
    }
    Ok(Asset {
        name: format!(r"weapon\frontier\no55\t{id}_fin"),
        kind: arc::MOTION,
        data: bank.finish(),
    })
}

pub fn build(nx: &Path, jobs: &Path, dest: &Path) -> Result<()> {
    let template = |path: &str, n: &str| -> Result<Vec<u8>> {
        let data = fs::read(nx.join("arc").join(path))?;
        arc::entries(&data)?
            .into_iter()
            .find(|e| e.name == n && e.kind == arc::MATERIAL)
            .context("GU MRL template")?
            .unpack()
    };
    let diffuse = template("weapon/w00/005.arc", r"weapon\w00\two005\two005")?;
    let relief = template("enemy/em001_00.arc", r"enemy\em001\em001_00\mod\em001_00")?;
    fs::create_dir_all(dest)?;
    let view = jobs.join("proof");
    fs::create_dir_all(&view)?;
    let work: Vec<String> = serde_json::from_slice(&fs::read(jobs.join("index.json"))?)?;
    for name in work {
        let src: Weapon = serde_json::from_slice(&fs::read(jobs.join(name))?)?;
        let id = src.id;
        let mut assets = Vec::new();
        let mut paths = Vec::new();
        let mut maps = mrl::SkinMaps::new(&relief);
        let mut materials = Vec::new();
        for (i, s) in src.skins.iter().enumerate() {
            let img = mhfz_resource::image::decode(&fs::read(jobs.join(&s.source))?)?;
            let baked = Maps::create(&img, &s.mode, src.style)?;
            baked.preview(&view, &format!("t{id}_{i}"))?;
            let (w, h) = (baked.w, baked.h);
            let index = paths.len();
            for (suffix, bytes) in [
                ("bm", tex::rgba8(w, h, &baked.base)?),
                ("nm", tex::rgba8_normals(w, h, &baked.normal)?),
                ("sm", tex::rgba8(w, h, &baked.spec)?),
            ] {
                let path = format!(r"weapon\frontier\no55\t{id}_{i}_{suffix}");
                assets.push(Asset {
                    name: path.clone(),
                    kind: arc::TEXTURE,
                    data: bytes,
                });
                paths.push(path);
            }
            let cutout = baked.base.chunks_exact(4).any(|p| p[3] < 120);
            materials.push(mrl::Material {
                name: format!("no55_{id}_{i}"),
                albedo: index,
                cutout,
            });
            maps.normal.insert(
                i as u32,
                mrl::NormalMappedSkin {
                    normal: index + 1,
                    specular: index + 2,
                    diffuse: [1., 1., 1., 1.],
                    double_sided: true,
                },
            );
        }
        let material = mrl::encode_skin_with_maps(
            &diffuse,
            &paths,
            &materials,
            2,
            &BTreeMap::new(),
            None,
            Some(&maps),
        )
        .with_context(|| format!("weapon {id}"))?;
        let names = materials.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        for p in src.parts {
            let name = p.name.clone();
            let data = part(p, &names).with_context(|| name.clone())?;
            assets.push(Asset {
                name: name.clone(),
                kind: arc::MATERIAL,
                data: material.clone(),
            });
            assets.push(Asset {
                name,
                kind: arc::MODEL,
                data,
            });
        }
        if matches!(id, 16711 | 16751) {
            assets.push(fins(id)?);
        }
        let out = arc::encode(&assets)?;
        println!("t{id}.arc {} resources, {} bytes", assets.len(), out.len());
        fs::write(dest.join(format!("t{id}.arc")), out)?;
    }
    Ok(())
}
