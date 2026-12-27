//! Materialize em167 assets from the local game files.
mod children;
#[path = "../../src/pose.rs"]
pub mod pose;
#[path = "../../src/senses.rs"]
mod senses;
mod studio;
use mhfz_monster_port::{
    Attack, Combat, Extensions, LegacyStrikes, MonsterTables, MotionTransition, Music,
    ParticleBank, Vita,
    appearance::{self, Plan, Visibility},
    behavior::{ACTION_GROUP, FIRST_SLOT, Program, Source},
};
use mhfz_resource::effects::native::{Blend, Layer};

// Bright additive layers can cover the camera. Leave alpha-blended
// surfaces and reverse-subtract outlines at their authored opacity.
fn flash<const BANK: u16, const GROUP: u16>(mesh: u16, layer: &mut Layer) {
    let beam = (BANK, GROUP, mesh) == (1400, 5, 8);
    // Basis points applied once to the HD bank. The four white core layers
    // overlap at the camera. Keep the violet shell and other flashes separate.
    if matches!(BANK, 1400 | 1402) && mesh == 15 {
        return dust(mesh, layer);
    }
    let scale = match (BANK, GROUP, mesh) {
        _ if beam && !matches!(layer.blend, Blend::Additive) => 10_000,
        _ if !matches!(layer.blend, Blend::Additive) => return,
        // +2% relative to 8856 bp. Keep the near-camera input cap of 64.
        (1400, 5, 8) => 9033,
        (1400, 5, 6) => 2200,
        (1400, 5, 62) => 2400,
        (1400, 8, 1) => 46 * 108,
        (1400, 6, 10) => 21 * 108,
        (1400, 8, 16) => 43 * 108,
        (1400, 8, 18) => 26 * 108,
        (1400, 24, 37) => 14 * 108,
        (1400, 24, 1) => 39 * 108,
        (1400, 24, 16) => 35 * 108,
        (1401, 2, 22) => 12 * 108,
        (1401, 2, 10) => 10 * 108,
        (1401, 3, 16) => 40 * 108,
        (1401, 3, 18) => 18 * 108,
        (1400, 10, 57) => 4200,
        (1400, 11, 61) | (1402, 4, 1) | (1402, 14, 27) => 4000,
        (1400, 12, 1) => 3000,
        (1400, 12, 3) | (1402, 14, 3) => 2500,
        (1400, 12, 16) => 3100,
        (1400, 12, 18) | (1402, 4, 18) => 2200,
        // These mesh-0 selectors expand to animated local meshes 41-44.
        (1400, 12, 0) => 4500,
        (1402, 4, 38) => 6900,
        (1402, 4, 21) => 7800,
        (1402, 4, 16) => 5300,
        (1402, 14, 19) => 3800,
        (1402, 14, 0) => 5000,
        (1402, 14, 39) => 7300,
        (1402, 14, 6) => 3300,
        (1402, 14, 38) => 4200,
        (1402, 15, 18) => 1900,
        (1402, 15, 16) => 2900,
        (1402, 19, 16) => 4400,
        _ => return,
    };
    for (_, rgba) in &mut layer.color {
        let a = if beam { rgba[3].min(64) } else { rgba[3] };
        rgba[3] = ((u32::from(a) * scale + 5_000) / 10_000) as u8;
    }
}

fn dust(mesh: u16, layer: &mut Layer) {
    if mesh == 15 {
        for (_, [r, g, b, _]) in &mut layer.color {
            [*r, *g, *b] = [110, 100, 90];
        }
    }
}

fn particles(
    banks: &mut [ParticleBank],
    _: &Vita<'_>,
    _: &MonsterTables,
) -> anyhow::Result<String> {
    children::prepare(banks)?;
    // One HD transform drives all layers, including the rock and its
    // emissive surface (1400/22) and the core and arcs of the beam (1400/5).
    for emitter in banks.iter_mut().flat_map(|bank| bank.emitters.values_mut()) {
        emitter.shared_birth = true;
    }
    // 113D20E0 / 114068A0 replace the RGB of map dust only. em167
    // uses local mesh 15 with flag 0x40. st398 has palette index 40,
    // whereas the shared compiler defaults to area 0 (index 10).
    for bank in banks.iter_mut().filter(|b| matches!(b.id, 1400 | 1402)) {
        for e in bank.emitters.values_mut() {
            e.local_layer = Some(dust);
        }
    }
    for bank in &mut *banks {
        for (&group, emitter) in &mut bank.emitters {
            emitter.local_layer = match (bank.id, group) {
                (1400, 5) => Some(flash::<1400, 5>),
                (1400, 6) => Some(flash::<1400, 6>),
                (1400, 8) => Some(flash::<1400, 8>),
                (1400, 10) => Some(flash::<1400, 10>),
                (1400, 11) => Some(flash::<1400, 11>),
                (1400, 12) => Some(flash::<1400, 12>),
                (1400, 24) => Some(flash::<1400, 24>),
                (1401, 2) => Some(flash::<1401, 2>),
                (1401, 3) => Some(flash::<1401, 3>),
                (1402, 4) => Some(flash::<1402, 4>),
                (1402, 14) => Some(flash::<1402, 14>),
                (1402, 15) => Some(flash::<1402, 15>),
                (1402, 19) => Some(flash::<1402, 19>),
                _ => emitter.local_layer,
            };
        }
    }
    let storm = banks
        .iter_mut()
        .find(|b| b.id == 1402)
        .ok_or_else(|| anyhow::anyhow!("missing em167 lightning bank"))?;
    // HD 1021F960. The decal itself lives for 600 samples. Its parent
    // instead retires 10+3 samples after the 36-sample warning (14 when
    // quantized to the next 30 Hz tick). Keep each point independent.
    let marker = storm
        .emitters
        .get_mut(&18)
        .ok_or_else(|| anyhow::anyhow!("missing lightning marker"))?;
    marker.local_layer = Some(|mesh, layer| {
        if mesh == 30 {
            layer.life = 50;
        }
    });
    Ok(String::new())
}

fn appearance(source: &appearance::Source<'_>) -> anyhow::Result<Plan> {
    // HD 1015EBE0 credits bits 1,2,3. Routine 652 calls 10DD2BE0 on
    // the next update: +3240 bits 1,2,3 -> +2908 bits 1,3,2. Draw 660
    // (10164BF0) reads the latter in order 1,3,2. Compile the composition
    // directly against the GU break bits, including each matching glow.
    let table = |i| source.table(0x82b36ba4, i);
    let mut base = table(0)?;
    let mut plan = Plan::default();
    anyhow::ensure!(base.len() == 7 && base.values().all(|v| !v), "em167 base");
    for (index, count) in [(1, 4), (2, 4), (3, 6)] {
        let changes = table(index)?;
        anyhow::ensure!(changes.len() == count, "em167 visibility table {index}");
        for (slot, after) in changes {
            let before = base.remove(&slot).unwrap_or(true);
            let rule = Visibility::switch(1 << index, after);
            anyhow::ensure!(
                before != after && plan.visibility.insert(slot, rule).is_none(),
                "conflicting em167 visibility switch"
            );
        }
    }
    anyhow::ensure!(base.is_empty(), "unused em167 break materials");
    Ok(plan)
}

// Expand the original EMD programs while the converter owns the decoded
// table. Branch tags, angles, total weights and macro bounds are checked here.
fn selector(source: &Source<'_>, slot: u16) -> anyhow::Result<[[u8; 32]; 9]> {
    let mut script = source.emd_script(slot)?;
    script.expect(&[0x83, 0, 4, 0x83, 1])?;
    let mut rows = [[0; 32]; 9];
    rows[0] = script.weights()?;
    for (i, pair) in rows[1..].chunks_exact_mut(2).enumerate() {
        script.expect(&[0x83, i as u8 + 2, 0x14, 0, 120])?;
        pair[0] = script.weights()?;
        script.expect(&[0x14, 1])?;
        pair[1] = script.weights()?;
        script.expect(&[0x14, 2])?;
    }
    script.expect(&[0x83, 255, 255, 1])?;
    anyhow::ensure!(
        rows.iter().flatten().all(|&n| n < 21),
        "unexpected macro in EMD {slot}"
    );
    Ok(rows)
}

fn dispatch(source: &Source<'_>) -> anyhow::Result<Program> {
    let rage = source.rage()?;
    anyhow::ensure!(
        rage.threshold == 600 && rage.ticks == 5400 && rage.gains == [1.5; 11],
        "unexpected em167 rage parameters"
    );
    let rows = [selector(source, 435)?, selector(source, 436)?];
    let bindings = format!(
        "pub const SELECTOR: [[[u8; 32]; 9]; 2] = {rows:?};\n\
         pub const RAGE_THRESHOLD: u16 = {};\npub const RAGE_FRAMES: f32 = {}.;\n\
         pub const RAGE_GAINS: [f32; 11] = {:?};\n",
        rage.threshold,
        u32::from(rage.ticks) * 2,
        rage.gains,
    );
    // Enter the plugin's idle handler on spawn and after a native interruption.
    let idle = vec![0, ACTION_GROUP, FIRST_SLOT, 0x20, 0, 255];
    Ok(Program {
        bindings,
        states: vec![idle.clone(), vec![255], vec![255], idle],
        ..Default::default()
    })
}

fn combat(vita: &Vita<'_>, bindings: &mut String) -> anyhow::Result<Combat> {
    use std::fmt::Write;
    // 810FE624 indexes three 28-byte em167 records. These 84 bytes also
    // occur at HD 11953F98 and Standard 11968268. Count and flag are distinct.
    writeln!(bindings, "pub const BREAKS: [(u8,u8,u8); 3] = [")?;
    for i in 0..3 {
        let p = 0x824c5378 + i * 28;
        let [id, variant, part, count] = vita.ptr(p)?.to_le_bytes();
        let flags = vita.ptr(p + 4)?;
        let bit = (flags >> 16) as u16;
        anyhow::ensure!(
            id == 167
                && variant == 0
                && u32::from(part) == i
                && count == 2
                && flags as u16 == 0xffff
                && u32::from(bit) == i + 1,
            "unexpected em167 break row {i}"
        );
        writeln!(bindings, "({part}, {count}, {bit}),")?;
    }
    writeln!(bindings, "];")?;
    // em167 clip 147. The PC HD and standard builds hold the same 36 rows at
    // 0x1198D8F8 and 0x119A18E0. Reject a mismatched ELF before writing the ARC.
    writeln!(bindings, "pub const ERUPTIONS:[[f32;3];36]=[")?;
    for i in 0..36 {
        let p = 0x824c56bc + i * 16;
        let read = |addr| vita.ptr(addr).map(f32::from_bits);
        let pos = [read(p + 4)?, read(p + 8)?, read(p + 12)?];
        anyhow::ensure!(
            read(p)? == (430 + i * 4) as f32
                && pos.iter().all(|x| x.is_finite() && x.abs() <= 10000.),
            "unexpected eruption row {i}"
        );
        writeln!(bindings, "{pos:?},")?;
    }
    writeln!(bindings, "];")?;
    // GU Dreadqueen em001_04 HDE row 2. A thunder hit independently
    // requests thunderblight through +12. Keep both off the control rows.
    let strike = |n| {
        Attack::sdt(format!("SDT_{n}"), n)
            .with_attribute(0x40)
            .with_gu_status(1 << 35, 16)
    };
    let mut attacks: Vec<_> = (51..=68).map(|n| strike(n).compact_body()).collect();
    // At MOT 100 the second tail contact and three ground effects can
    // overlap SDT 60. Reserve room under GU's 64-shape pass limit.
    attacks[60 - 51] = strike(60).compact_body().with_subsets(&[
        &[35, 36, 37, 38],
        &[7, 16, 17, 18],
        &[12, 16, 17, 18],
        &[22, 23, 24, 25, 27, 28, 29, 30],
        &[4, 5, 6, 7, 9, 10, 11, 12],
    ]);
    // Preserve 217 (horizontal) and 202 (upward) as distinct reactions.
    for n in [2, 7, 8] {
        attacks.push(strike(n).compact_body());
    }
    for n in [
        46, 4, 13, 14, 15, 16, 17, 21, 24, 25, 26, 28, 29, 30, 31, 32, 33, 34, 35, 40, 41, 44, 45,
        48, 49, 50,
    ] {
        let shell = strike(n).with_radius_scale(1.);
        attacks.push(match n {
            34 | 35 | 41 => shell.directional_shell(),
            _ => shell,
        });
    }
    // HD 111A8E90 and 111A90A0 allocate from common family 154.
    // Standard GU keeps pure control. The enhanced variants retain SDT power.
    for (name, row, source) in [("ROAR", 5, 165), ("TREMOR", 7, 166)] {
        let gu = senses::highest_immune(source).expect("known Zenith reaction");
        attacks.push(Attack::shared_sdt(name, 154, row, source, gu).with_power_bonus(-10));
    }
    // All three beams share identical HDE fields and radius. The swept
    // version replaces a static capsule, never runs alongside it.
    attacks.push(
        Attack::sdt("BEAM", 34)
            .with_attribute(0x40)
            .with_gu_status(1 << 35, 16)
            .with_radius_scale(1.)
            .swept_shell(),
    );
    for (name, row, source) in [("ZENITH_ROAR", 5, 165), ("ZENITH_TREMOR", 7, 166)] {
        let gu = senses::highest_immune(source).expect("known Zenith reaction");
        attacks.push(Attack::shared_sdt(name, 154, row, source, gu));
    }
    // Family 132 is in the executable, outside mhfsdt. HD 11225CD0
    // supplies a timer. 11322980 consumes its first tick on creation.
    // The HD table 116A7D68 and all five shape sets match the Vita ELF.
    let common = LegacyStrikes::read(vita, 0x827212fc, 0x82c785b8)?;
    let damage = |attack: Attack| attack.with_attribute(0x40).with_gu_status(1 << 35, 16);
    attacks.push(damage(common.strike("BACKSTEP", 32).lasting(7)));
    // HD 11225960 selects 116A5740 on owner +2726. Only direction
    // bits differ. Row 32 above is byte-identical in both tables.
    let angry = LegacyStrikes::read(vita, 0x82721b20, 0x82c785b8)?;
    for (table, suffix) in [(common, ""), (angry, "_RAGE")] {
        for (name, row, ticks) in [
            ("LEAP", 10, 13),
            ("TAIL", 12, 17),
            ("TURN_LEFT", 18, 14),
            ("TURN_RIGHT", 13, 14),
            ("LAND", 10, 30),
        ] {
            let attack = table
                .strike(format!("{name}{suffix}"), row)
                .lasting(ticks - 1);
            attacks.push(damage(attack).compact_body());
        }
    }
    Ok(Combat {
        hitzones: [0, 0],
        area_priority: 3,
        promoted_reactions: false,
        attacks,
    })
}

fn main() -> anyhow::Result<()> {
    mhfz_monster_port::run(Extensions {
        refined_hd_body: true,
        motion_substeps: Some(pose::substeps),
        signed_rotations: true,
        // Only KO carries a verified continuous hold. Never wrap an attack
        // or replay the authored collapse before its source loop point.
        motion_loops: &[102],
        // The flight has no hit. Ease into the landing inside its last 14 samples.
        // 120 opens its own hit at sample 2. Blend only the last
        // 14 samples, after the hit has closed. GU holds 147 for four frames.
        motion_transitions: &[
            MotionTransition {
                from: 11,
                to: 120,
                tail: 14,
                entry: 0,
            },
            MotionTransition {
                from: 120,
                to: 147,
                tail: 14,
                entry: 4,
            },
        ],
        finish_hd: std::env::var_os("DUREMUDIRA_BLENDER").map(|_| studio::finish as _),
        // HD 1122471A requests common01 cue 35 with each local poison plume.
        hunter_cues: &[35],
        // HD 10A46E80, cases 185/186. Species 167, form query 11.
        // Quake enter/recover and roar enter/recover, with paired +200 tracks.
        // mhfdat +0x72C: rows 164 (tremor) and 163 (roar), +16 = 2 passes.
        hunter_reactions: &[(177, 2), (178, 1), (179, 2), (180, 1)],
        // PC 0x1160DD80[620], selected by 0x10B50A60.
        battle_music: Some(Music {
            name: "s_mhf07c.mus",
            start: 792_000,
            end: 6_424_000,
        }),
        appearance: Some(appearance),
        prepare_particles: Some(particles),
        particles: Some(|compiler, _, _| {
            let route = compiler.ground_shadow([525., 735.], 202)?;
            Ok(format!("pub const GROUND_SHADOW: usize = {route};\n"))
        }),
        behavior: Some(dispatch),
        combat: Some(combat),
        // HD 1084FE60 sets actor+812 to 1000 + clip. 113D4C50 does
        // one exact lookup. The 11000 entries are not an overlay.
        motion_effect_clips: &[
            89, 90, 91, 93, 96, 101, 106, 108, 131, 133, 136, 137, 138, 143, 144, 145, 146, 147,
        ],
        ..Default::default()
    })
}
