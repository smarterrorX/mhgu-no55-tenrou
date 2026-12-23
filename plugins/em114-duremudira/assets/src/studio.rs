//! Build-only bridge. Blender receives PNGs and a copy of the skinned mesh.
//! Only RGBA and unit normals may return. Topology and weights stay in Rust.
use anyhow::{Result, ensure};
use glam::Vec3;
use mhfz_resource::image::{self, Image};
use mhgu_resource::model::MeshGroup;
use std::{
    env, fs,
    io::{BufWriter, Write},
    path::PathBuf,
    process::Command,
};

pub(super) fn finish(
    groups: &mut [MeshGroup],
    images: &mut [Image],
    atlases: &[usize],
) -> Result<()> {
    ensure!(
        images.len() == 36 && groups.len() == 9,
        "unexpected em167 HD layout"
    );
    let tmp = tempfile::tempdir()?;
    let root = if let Some(path) = env::var_os("DUREMUDIRA_STUDIO") {
        let path = PathBuf::from(path);
        fs::create_dir(&path)?; // Export only into a fresh directory.
        path.canonicalize()?
    } else {
        tmp.path().to_owned()
    };
    // Export decoded HD texels before resizing. Keep hue and luminance
    // in the source domain, including on the shared cutout/glow atlas.
    for (id, img) in images.iter().enumerate() {
        // Only the package builder consumes the original HD sample grid.
        if id < 27
            && id % 3 != 2
            && let Some(out) = env::var_os("DUREMUDIRA_REFERENCE")
        {
            fs::write(PathBuf::from(out).join(format!("{id:02}.rgba")), &img.rgba)?;
        }
        let file = fs::File::create(root.join(format!("base_{id:02}.png")))?;
        let mut png = png::Encoder::new(BufWriter::new(file), img.width, img.height);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        png.set_compression(png::Compression::Fast);
        png.write_header()?.write_image_data(&img.rgba)?;
    }
    let mut file = BufWriter::new(fs::File::create(root.join("body.bin"))?);
    for g in groups.iter() {
        let faces = g
            .strips
            .iter()
            .flat_map(|(&id, strip)| {
                let diffuse = atlases[id as usize] as u16;
                mhfz_monster_port::triangles(strip)
                    .into_iter()
                    .map(move |[a, b, c]| [a, b, c, diffuse])
            })
            .collect::<Vec<_>>();
        for count in [g.vertices.len(), faces.len()] {
            file.write_all(&u32::try_from(count)?.to_le_bytes())?;
        }
        for v in &g.vertices {
            for f in v
                .position
                .to_array()
                .into_iter()
                .chain(v.normal.to_array())
                .chain(v.uv.to_array())
                .chain(v.weights)
            {
                file.write_all(&f.to_le_bytes())?;
            }
            file.write_all(&v.bones)?;
        }
        for face in faces {
            for i in face {
                file.write_all(&i.to_le_bytes())?;
            }
        }
    }
    file.flush()?;
    drop(file);
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("studio.py");
    let status = Command::new(env::var("DUREMUDIRA_BLENDER")?)
        // Blender ships its own Python ABI. Host packages such as NumPy
        // may have been compiled for a different interpreter.
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .args([
            "--background",
            "--factory-startup",
            "--disable-autoexec",
            "--threads",
            "2",
            "--python-exit-code",
            "1",
            "--python",
        ])
        .arg(script)
        .arg("--")
        .arg(&root)
        .status()?;
    ensure!(status.success(), "Blender failed: {status}");
    let raw = fs::read(root.join("normals.bin"))?;
    let mut normals = raw.chunks_exact(12);
    ensure!(
        normals.remainder().is_empty()
            && normals.len() == groups.iter().map(|g| g.vertices.len()).sum::<usize>(),
        "HD normal count mismatch"
    );
    for (v, bytes) in groups
        .iter_mut()
        .flat_map(|g| &mut g.vertices)
        .zip(&mut normals)
    {
        let n = Vec3::from_array(std::array::from_fn(|i| {
            f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
        }));
        ensure!(
            n.is_normalized() && n.dot(v.normal) > 0.997,
            "HD normal outside cone"
        );
        if n != v.normal {
            let sign = v.normal.cross(v.tangent).dot(v.bitangent).signum();
            v.normal = n;
            v.tangent = (v.tangent - n * n.dot(v.tangent)).normalize();
            v.bitangent = n.cross(v.tangent) * sign;
        }
    }
    for (id, img) in images.iter_mut().take(30).enumerate() {
        if id % 3 == 2 {
            continue;
        }
        let revised = image::decode(&fs::read(root.join(format!("detail_{id:02}.png")))?)?;
        ensure!(
            revised.width == img.width * 2 && revised.height == img.height * 2,
            "HD atlas dimension mismatch"
        );
        *img = revised;
        // GU's lit pass clips the HD scales in the tower. Compress only
        // body albedo, once, before mip generation. One gain per pixel
        // preserves RGB ratios. Atlas 27 is shared with the crystal glow.
        if id < 27 && id % 3 == 0 {
            for px in img.rgba.chunks_exact_mut(4) {
                let gain = 768 - u32::from(px[0].max(px[1]).max(px[2]));
                for channel in &mut px[..3] {
                    *channel = ((u32::from(*channel) * gain + 384) / 768) as u8;
                }
            }
        }
    }
    Ok(())
}
