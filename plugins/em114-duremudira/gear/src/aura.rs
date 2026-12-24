//! Compile only the two layers of the HD medium corrosion plume. A regular
//! GU hunt must not need to mount em114, its motions, sounds or the tower.
use anyhow::{Context, Result, ensure};
use mhfz_resource::{
    effects::{
        half, mesh_bank_assets,
        native::{Compiler, monster_emitters},
        particle_proof,
    },
    fmod::Fmod,
    pac,
};
use mhgu_resource::arc;
use std::{fs, path::Path};

const NS: &str = "frontier_no55_hands";

// em167 bank channel order is RGBA (HD 113CCAF0). Only 1402:2 is
// compiled from each copy. The last step uses the unmodified colour track.
fn shade(src: &[u8], amount: u16) -> Result<Vec<u8>> {
    let mut copy = src.to_vec();
    let start = 28 + usize::from(half(src, 2)?) * 112 + usize::from(half(src, 4)?) * 24;
    let end = start + usize::from(half(src, 6)?) * 16;
    let keys = copy.get_mut(start..end).context("1402 colour keys")?;
    for key in keys.chunks_exact_mut(16) {
        key[11] = ((u16::from(key[11]) * amount + 50) / 100) as u8;
        // Retain the authored hue, progressively restore saturation.
        let peak = key[8..11].iter().copied().max().unwrap_or(0);
        for v in &mut key[8..11] {
            *v += (u16::from(peak - *v) * (100 - amount) / 200) as u8;
        }
    }
    Ok(copy)
}

pub fn build(dat: &Path, nx: &Path, target: &Path) -> Result<()> {
    let body = pac::decode(fs::read(dat.join("emmodel-hd/em167-hd.pac"))?)?;
    let banks = pac::member(&body, 5)?;
    let index = pac::member(&banks, 0)?;
    ensure!(half(&index, 0)? == 1, "unexpected particle directory");
    let slot = (0..usize::from(half(&index, 2)?))
        .find(|&i| {
            half(&index, 4 + i * 4).ok() == Some(1) && half(&index, 6 + i * 4).ok() == Some(1402)
        })
        .context("missing HD bank 1402")?;
    let data = pac::member(&banks, slot + 1)?;
    let mut emitter = monster_emitters(&data)?
        .remove(&2)
        .context("missing 1402:2")?;
    ensure!(emitter.children.is_empty(), "unexpected secondary emitters");
    emitter.shared_birth = true;
    let source = fs::read(nx.join("arc/player/quest/w00.arc"))?;
    let template = arc::entries(&source)?;
    let mut fx = Compiler::new(&template, particle_proof(&template)?, NS)?;
    let model = pac::member(&pac::member(&body, 3)?, 0)?;
    let model = Fmod::parse(&model)?;
    fx.use_monster_meshes(model.objects().count());
    for step in [28, 44, 61, 79, 100] {
        fx.monster_emitter(&shade(&data, step)?, 1402, 2, emitter.clone())?;
    }
    // The HD plume references common meshes 45 and 77. Keep the two shared
    // meshes private to this bank so loading a weapon cannot pull in em114.
    ensure!(
        fx.meshes.iter().copied().eq([0x8000 + 45, 0x8000 + 77]),
        "unexpected plume mesh"
    );
    let shared = pac::decode(fs::read(dat.join("effect.bin"))?)?;
    let geometry = pac::member(&pac::member(&shared, 0)?, 0)?;
    let mut assets = mesh_bank_assets(
        &Fmod::parse(&geometry)?,
        &pac::member(&shared, 1)?,
        &mut fx,
        NS,
        None,
        &mut String::new(),
        0x8000..0x10000,
    )?;
    let (bank, routes) = fx.finish();
    ensure!(
        routes == [0, 0, 2, 0, 2, 0, 2, 0, 4, 0, 2, 0, 6, 0, 2, 0, 8, 0, 2, 0],
        "unexpected hand routes {routes:?}"
    );
    assets.extend(bank);
    let archive = arc::encode(&assets)?;
    fs::write(target, &archive)?;
    println!(
        "1402:2 hand aura, {} resources, {} bytes",
        assets.len(),
        archive.len()
    );
    Ok(())
}
