//! District II uses em145's HD body, own channels and original effect banks.
mod appearance;
mod behavior;
mod combat;

use mhfz_monster_port::Extensions;

fn main() -> anyhow::Result<()> {
    mhfz_monster_port::run(Extensions {
        refined_hd_body: true,
        signed_rotations: true,
        hunter_cues: &[35],
        // KO is the same two-channel MOT as No.55, including its restart at 58.
        motion_loops: &[102],
        appearance: Some(appearance::build),
        behavior: Some(behavior::dispatch),
        combat: Some(combat::combat),
        // Only positive primary-motion entries. The eight negative keys
        // have no proven MOT trigger and must not be played unconditionally.
        motion_effect_clips: &[93, 95, 108, 109, 113, 126, 127],
        // 113D07AA/113D07B2 divides by the U period. These four
        // mesh-151 definitions have U=0. V=-200 is not a fallback.
        // Keep the authored model and original UV with no drifting U.
        prepare_particles: Some(|banks, _, _| {
            for (bank, definitions) in [(1165, &[31, 32, 33][..]), (1168, &[42][..])] {
                let source = banks
                    .iter_mut()
                    .find(|b| b.id == bank)
                    .ok_or_else(|| anyhow::anyhow!("missing local bank {bank}"))?;
                source.hold_zero_u(151, definitions, -200)?;
            }
            Ok(String::new())
        }),
        particles: Some(|compiler, _, _| {
            let route = compiler.ground_shadow([525., 735.], 202)?;
            Ok(format!("pub const GROUND_SHADOW: usize = {route};\n"))
        }),
        ..Default::default()
    })
}
