//! District II uses the em145 callback-selected scripts, not em132's
//! default descriptor or the two No.55 tables. Keep macro IDs as data.
use anyhow::{Result, ensure};
use mhfz_monster_port::behavior::{
    ACTION_GROUP, Band, Control::*, FIRST_SLOT, Program, Script, Source,
};

pub fn dispatch(source: &Source<'_>) -> Result<Program> {
    // HD 10E579D0 selects four EMD programs. Query 0 forces restoration;
    // query 1 tests the temporary bonus. The first five bands are boosted.
    let mut rows = Vec::<Band>::new();
    for id in 200..=203 {
        let mut script = source.emd_script(id)?;
        script.controls(&[Callback { cases: 1, query: 0 }, Case(1)])?;
        script.expect(&[0x82, 3, 14])?;
        script.controls(&[DefaultCase, Callback { cases: 1, query: 1 }, Case(1)])?;
        let bonus = script.bands()?;
        script.controls(&[DefaultCase])?;
        let regular = script.bands()?;
        script.controls(&[EndCallback, EndCallback, Return(1)])?;
        ensure!(
            bonus.len() == 5 && regular.len() == 5,
            "em145 EMD {id} band count"
        );
        // Preserve the source order in each band; the runtime indexes
        // regular then boosted for each script.
        rows.extend(regular);
        rows.extend(bonus);
    }
    let bands: Vec<&[Band]> = rows.chunks_exact(5).collect();
    ensure!(
        bands.len() == 8 && rows.iter().flatten().all(|id|
            matches!(*id, 1..=4 | 6..=7 | 9..=13 | 15..=17 | 19 | 21..=25 | 27..=28 | 30..=33)),
        "em145 EMD refers to a macro without a motion route"
    );
    let distances = source.distances(4)?;
    ensure!(
        distances == [300., 700., 2500., 5000.],
        "unexpected em145 ranges"
    );

    // The descriptor's +72 table is specific to the district. The +60 table
    // contains the centre jump that leads to the first transformation.
    let vita = source.vita;
    ensure!(
        vita.ptr(0x82c57148)? == 0x82c57008,
        "wrong em145 command directory"
    );
    let table = vita.ptr(0x82c5713c)?;
    let mut change = Script(vita.at(vita.ptr(table + 4)?)?);
    change.expect(&[6, 2, 0, 0, 0x4d])?;
    ensure!(
        change.action()? == (1, 1) && change.action()? == (1, 5) && change.action()? == (0, 3),
        "unexpected em145 transition"
    );
    change.controls(&[Return(2)])?;

    let rage = source.rage()?;
    let cadence = source.action_row(145, 0)?;
    let boost = source.action_row(145, 1)?;
    let ordered = source.action_row(145, 2)?;
    let final_rates = source.action_row(145, 33)?;
    let wall = source.action_row(145, 34)?;
    ensure!(
        rage.threshold == 600
            && rage.ticks == 5400
            && rage.speed == 1.05
            && rage.attack == 1.5
            && rage.gains == [1.5; 11]
            && cadence.shorts[..2] == [10, 4]
            && boost.floats[0] == 0.1
            && ordered.shorts[0] == 15_000
            && final_rates.floats[..2] == [20., 0.1]
            && wall.floats[..2] == [1600., 1500.]
            && wall.shorts[..2] == [35, 15],
        "unexpected em145 behavior parameters"
    );
    let bindings = format!(
        "pub const SELECTOR: [[[u8; 32]; 5]; 8] = {bands:?};\n\
         pub const DISTANCES: [f32; 4] = {distances:?};\n\
         pub const RAGE_THRESHOLD: u16 = {};\npub const RAGE_FRAMES: f32 = {}.;\n\
         pub const RAGE_GAINS: [f32; 11] = {:?};\n\
         pub const RAGE_SPEED: f32 = {:?};\npub const RAGE_ATTACK: f32 = {:?};\n\
         pub const FINAL_ATTACK: f32 = {:?};\npub const FINAL_DEFENSE: f32 = {:?};\n\
         pub const BONUS_SPEED: f32 = {:?};\npub const BONUS_EVERY: u8 = {};\n\
         pub const BONUS_COUNT: u8 = {};\npub const ICE_HP: i32 = {};\n\
         pub const REAR_CHECK: f32 = {:?};\npub const WALL_PROBE: f32 = {:?};\n\
         pub const WALL_CHANCES: [u8; 2] = {:?};\n",
        rage.threshold,
        u32::from(rage.ticks) * 2,
        rage.gains,
        rage.speed,
        rage.attack,
        final_rates.floats[0],
        final_rates.floats[1],
        boost.floats[0],
        cadence.shorts[0],
        cadence.shorts[1],
        ordered.shorts[0],
        wall.floats[0],
        wall.floats[1],
        &wall.shorts[..2],
    );
    let idle = vec![0, ACTION_GROUP, FIRST_SLOT, 0x20, 0, 255];
    Ok(Program {
        bindings,
        states: vec![idle.clone(), vec![255], vec![255], idle],
        ..Default::default()
    })
}
