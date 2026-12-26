//! Private model windows. Keep the SDK's context snapshots, Frontier shader
//! and native particle clock. None of these fixed meshes is a weapon trail.
use mhgu_sdk::particle::{self, DrawModel, ModelRenderer};

unsafe extern "C" fn matches(params: u32) -> bool {
    const PREFIX: &[u8] = b"effect\\frontier_em114_00\\m";
    unsafe {
        params != 0
            && ((params + 96) as *const [u8; 4]).read_unaligned() == *b"em11"
            && particle::model_path_starts_with(params, PREFIX)
            && ((params + 136) as *const [u8; 3]).read_unaligned() == *b"FZF"
    }
}

unsafe extern "C" fn draw(
    native: DrawModel,
    generator: u32,
    params: u32,
    context: u32,
    gain: u32,
) -> u32 {
    unsafe {
        // GU A95754/A9577C: first particle and next link. A95CD8 passes
        // node + 24 to C90380. Frontier already discards this exact zero at
        // particle + 200. Check earlier only for a solitary mesh window.
        // Never omit the rest of a chain, a fade, or any nonzero scale.
        if *((params + 139) as *const u8) & 0x10 != 0 {
            let node = *((generator + 176) as *const u32);
            if node != 0
                && *((node + 4) as *const u32) == 0
                && ((node + 224) as *const [f32; 3]).read_unaligned() == [0.; 3]
            {
                return 0;
            }
        }
        native(generator, context, gain)
    }
}

pub(crate) fn register() {
    static MODELS: ModelRenderer = ModelRenderer { matches, draw };
    // Older SDK without the service keeps its original draw path.
    particle::bind_model(&MODELS);
}
