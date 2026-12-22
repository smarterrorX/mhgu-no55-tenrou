//! Tower area BGM. Combat tracks belong to their respective monster packages.
use anyhow::Result;
use mhfz_resource::sound::Music;
use mhgu_resource::opus::SwitchOpusMeta;
use std::{fs, path::Path};

// PC music table at 0x1160DD80, stride 16: filename, loop start, loop end, flags.
const AMBIENT: Music = Music {
    name: "s_m72_03m.mus", // 633, sub_10B51120
    start: 1_538_715,
    end: 4_607_938,
};

pub(super) fn tower(dat: &Path, out: &Path, tag: &str) -> Result<SwitchOpusMeta> {
    let (ambient, meta) = AMBIENT.convert(dat)?;
    let map_dir = out.join(format!("sound/bgm/map/{tag}d/wav"));
    fs::create_dir_all(&map_dir)?;
    for area in 0..2 {
        fs::write(map_dir.join(format!("{tag}a{area:02}d.opus")), &ambient)?;
    }
    Ok(meta)
}
