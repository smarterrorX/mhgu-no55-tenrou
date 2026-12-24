//! Read local Frontier archives with the same resource loaders as the upstream converter.
mod aura;
mod pack;
mod skin;
use anyhow::{Context, Result, ensure};
use mhfz_resource::{fmod::Fmod, image, model, pac, rig::Rig};
use serde_json::json;
use std::{env, fs, path::Path};

fn extract(dat: &Path, name: &str, dest: &Path) -> Result<()> {
    ensure!(name.len() == 5 && name.is_ascii(), "weapon name");
    let bank = format!(
        "{}{:03}.abn",
        &name[..2],
        name[2..].parse::<u16>()? / 500 * 500
    );
    let source = fs::read(dat.join("extend").join(bank))?;
    let src = pac::decode(pac::mha_member(&source, &format!("{name}.bin"))?.to_vec())?;
    let mesh = pac::member(&src, 0)?;
    let rig = Rig::parse(&pac::member(&src, 1)?)?;
    let images = pac::member(&src, 2)?;
    let f = Fmod::parse(&mesh)?;
    fs::create_dir_all(dest)?;
    let mut ids = std::collections::BTreeSet::new();
    let textures = f.textures().map(|t| t.image_id).collect::<Vec<_>>();
    for &id in &textures {
        if ids.insert(id) {
            let bytes = pac::member(&images, id as usize)?;
            image::decode(&bytes)?;
            fs::write(dest.join(format!("{name}_{id}.png")), bytes)?;
        }
    }
    let materials = f
        .materials()
        .map(|m| {
            m.texture_indices
                .iter()
                .map(|&i| textures[i as usize])
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let bones = rig.joints.iter().map(|b|json!({"parent": b.parent, "tag":b.tag, "local":b.local.to_cols_array(),"world":b.world.to_cols_array()})).collect::<Vec<_>>();
    let mut groups = Vec::new();
    for o in f.objects() {
        let mesh = model::extract_mesh(o, Some(&rig), model::TextureV::Source)?;
        let v = mesh
            .vertices
            .iter()
            .map(|v| {
                json!([
                    v.position.to_array(),
                    v.normal.to_array(),
                    v.uv.to_array(),
                    v.bones,
                    v.weights
                ])
            })
            .collect::<Vec<_>>();
        groups.push(json!({"v":v, "strips":mesh.strips}));
    }
    let path = dest.join(format!("{name}.json"));
    println!(
        "{name}: {} bones, {} draws, {materials:?}",
        bones.len(),
        groups.len()
    );
    fs::write(
        path,
        serde_json::to_vec(
            &json!({"name":name,"bones":bones,"draws":groups,"materials":materials}),
        )?,
    )?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() == 4 && args[0] == "aura" {
        return aura::build(
            Path::new(&args[1]),
            Path::new(&args[2]),
            Path::new(&args[3]),
        );
    }
    if args.len() == 4 && args[0] == "pack" {
        return pack::build(
            Path::new(&args[1]),
            Path::new(&args[2]),
            Path::new(&args[3]),
        );
    }
    ensure!(
        args.len() > 3 && args[0] == "extract",
        "extract DAT DEST NAME..."
    );
    let mut failures = 0;
    for name in &args[3..] {
        if let Err(e) =
            extract(Path::new(&args[1]), name, Path::new(&args[2])).with_context(|| name.to_owned())
        {
            eprintln!("{e:#}");
            failures += 1;
        }
    }
    ensure!(failures == 0, "{failures} incomplete models");
    Ok(())
}
