//! Opt-in world-space particle for a soft, unlit contact shadow.
use super::{Blend, Compiler, Layer, NO_DEPTH_WRITE, NO_FOG};
use anyhow::{Result, ensure};
use glam::{Vec2, Vec3};
use mhgu_resource::{
    arc::{self, Asset},
    model::{MeshGroup, Vertex, particle_mesh},
    mrl::{EffectCull, EffectMaterial, encode_effects},
    tex,
};

const EDGE: u32 = 128;

fn falloff(x: u32, y: u32) -> u8 {
    let axis = |i| (2 * i + 1) as f32 / EDGE as f32 - 1.;
    let r = axis(x).hypot(axis(y));
    let u = ((1. - r) / 0.85).clamp(0., 1.);
    (255. * u * u * (3. - 2. * u)).round() as u8
}

fn plane([width, length]: [f32; 2]) -> MeshGroup {
    let vertices = [[0., 0.], [0., 1.], [1., 0.], [1., 1.]]
        .map(|[u, v]| Vertex {
            position: Vec3::new((2. * u - 1.) * width, 0., (2. * v - 1.) * length),
            normal: Vec3::Y,
            uv: Vec2::new(u, v),
            tangent: Vec3::X,
            bitangent: Vec3::Z,
            bones: [0; 4],
            weights: [1., 0., 0., 0.],
        })
        .into();
    MeshGroup {
        vertices,
        strips: [(0, vec![0, 1, 2, 3])].into(),
    }
}

impl Compiler {
    /// Add a single private XZ quad, after the source banks have been compiled.
    /// Half extents are world units. The owner must pose and release the unit.
    pub fn ground_shadow(&mut self, radii: [f32; 2], alpha: u8) -> Result<usize> {
        ensure!(
            radii.iter().all(|&v| v.is_finite() && v > 0.),
            "invalid shadow size"
        );
        ensure!((1..255).contains(&alpha), "expected translucent shadow");
        // Keep all source IDs stable. No lookup in either object bank.
        const ID: u16 = 999;
        let id = usize::from(ID);
        ensure!(!self.mesh_layers.contains_key(&id), "shadow mesh ID in use");
        let path = format!(r"effect\{}\m{ID}", self.namespace);
        let name = "ground";
        let rgba: Vec<_> = (0..EDGE)
            .flat_map(|y| (0..EDGE).flat_map(move |x| [4, 4, 8, falloff(x, y)]))
            .collect();
        let atlas = tex::rgba8_unmipped(EDGE, EDGE, &rgba)?;
        let material = encode_effects(&[EffectMaterial {
            name,
            atlas: path.clone(),
            wrap: false,
            cull: EffectCull::None,
            color: [1.; 4],
            emission: [0.; 3],
        }])?;
        let model = particle_mesh(&plane(radii), &[name.to_owned()], None)?;
        let route = self.routes.len() / 4;
        let first = self.count;
        // GU resolves a model when loading its EFL. Package even these
        // private dependencies first or the new generator is discarded.
        for (kind, data) in [
            (arc::TEXTURE, atlas),
            (arc::MATERIAL, material),
            (arc::MODEL, model),
        ] {
            self.assets.push(Asset {
                name: path.clone(),
                kind,
                data,
            });
        }
        let mut layer = Layer::legacy(ID, 30_000);
        layer.frames_per_second = 60.;
        layer.blend = Blend::Alpha;
        layer.color = vec![(0, [255, 255, 255, alpha])];
        layer.draw_flags = NO_FOG | NO_DEPTH_WRITE;
        self.layer(layer, None)?;
        self.meshes.remove(&id);
        self.route(first);
        Ok(route)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_has_soft_transparent_border() {
        for y in 0..EDGE {
            assert_eq!(falloff(0, y), 0);
            for x in 0..EDGE / 2 {
                assert_eq!(falloff(x, y), falloff(EDGE - 1 - x, y));
                assert_eq!(falloff(x, y), falloff(x, EDGE - 1 - y));
                assert!(falloff(x, y) <= falloff(x + 1, y));
            }
        }
        assert_eq!(falloff(EDGE / 2, EDGE / 2), 255);
    }

    #[test]
    fn plane_lies_flat_and_faces_up() {
        let mesh = plane([10., 20.]);
        let v = |i: usize| mesh.vertices[i].position;
        assert_eq!(v(3) - v(0), Vec3::new(20., 0., 40.));
        assert!((v(1) - v(0)).cross(v(2) - v(0)).y > 0.);
    }
}
