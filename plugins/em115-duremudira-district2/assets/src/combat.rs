//! Only CEnemy145's native damage records. The converter uses its own
//! species descriptor for the body, EMD, hitzones and perception.
use anyhow::{Result, ensure};
use mhfz_monster_port::{Attack, Combat, LegacyStrikes, Vita};
use std::fmt::Write;

#[path = "../../src/combat/schedule.rs"]
#[allow(dead_code)]
mod schedule;

pub fn combat(vita: &Vita<'_>, bindings: &mut String) -> Result<Combat> {
    // Vita 82583DB0, 28-byte parts. Never borrow a variant's break
    // thresholds just because its skeleton happens to match.
    writeln!(bindings, "pub const BREAKS: [(u8,u8,u8);3] = [")?;
    for (i, joint) in [37, 19, 18].into_iter().enumerate() {
        let address = 0x8258_3db0 + 28 * i as u32;
        let [species, variant, part, hits] = vita.ptr(address)?.to_le_bytes();
        let flags = vita.ptr(address + 4)?;
        let bit = (flags >> 16) as u16;
        ensure!(
            (species, variant, usize::from(part), hits) == (145, 0, i, 2)
                && flags as u16 == 0xffff
                && usize::from(bit) == i + 1
                && vita.ptr(address + 8)? == joint,
            "unexpected em145 break row {i}"
        );
        writeln!(bindings, "({part}, {hits}, {bit}),")?;
    }
    writeln!(bindings, "];")?;

    // SDT 0 is empty. 13, 19–23 and 29–30 reference a zero-radius
    // placeholder, not a GU contact. Preserve the native elemental byte.
    let mut attacks = Vec::new();
    for row in (1..=12).chain(14..=18).chain(24..=28) {
        let strike = Attack::sdt(format!("SDT_{row}"), row);
        attacks.push(match row {
            1 => strike.with_radius_scale(1.).directional_shell(),
            10 | 17 | 27 | 28 => strike.compact_body(),
            4 => strike.with_radius_scale(1.).with_world_endpoints(),
            // Only these em145 rows use Frontier reaction 152. Route to
            // GU's own 64:39 ice restraint (21) including its immunities.
            15 | 24 => strike
                .with_radius_scale(1.)
                .with_gu_reaction(152, 21)
                .with_world_endpoints(),
            _ => strike.with_radius_scale(1.),
        });
    }
    family132(vita, &mut attacks, bindings)?;
    // Keep the original directional capsule in the archive for comparison.
    // A second geometry lets the SDK update endpoints without reissuing a hit.
    attacks.push(
        Attack::sdt("RAY_145", 1)
            .with_radius_scale(1.)
            .swept_shell(),
    );
    // HD 10DDA1F0 / Vita 81AE1D4A dispatch family 62, not 132.
    // The original +2 is a sentinel. The MOT callback owns the timer:
    // T0 creates the emitter, T1..T81 is the maximum active interval.
    // Keep all earlier HDE indices stable, including the swept SDT 1.
    ensure!(attacks.len() == 109, "em145 attack prefix changed");
    let bank = LegacyStrikes::read(vita, 0x8277_174c, 0x82c7_b2c8)?;
    let row = vita.ptr(0x8277_174c)? + 328 * 40;
    let shape = vita.ptr(0x82c7_b2c8)?;
    ensure!(
        row == 0x8277_16d4
            && vita.ptr(row + 4)? == ((2 << 16) | 100)
            && vita.ptr(row + 16)? == 0
            && vita.ptr(row + 20)? == 0x4000
            && vita.ptr(row + 24)? == 50
            && vita.ptr(shape)? == 126
            && vita.ptr(shape + 12)? == 120f32.to_bits(),
        "unexpected family 62 beam source"
    );
    // Joint 126 has coincident endpoints; the SDK sweeps its radius-120
    // world sphere between the two animated endpoints without a second hit.
    attacks.push(bank.strike("BEAM_62_328", 328).lasting(81));
    Ok(Combat {
        hitzones: [0, 0],
        area_priority: 3,
        promoted_reactions: false,
        attacks,
    })
}

// HD 11225AA0 explicitly creates family 132 even on an em145 owner.
// The alternate bank uses actor +2726, not the ordinary anger timer.
// 11322980 already advances one 30 Hz tick on creation.
fn family132(vita: &Vita<'_>, attacks: &mut Vec<Attack>, out: &mut String) -> Result<()> {
    let normal = LegacyStrikes::read(vita, 0x8272_12fc, 0x82c7_85b8)?;
    let alternate = LegacyStrikes::read(vita, 0x8272_1b20, 0x82c7_85b8)?;
    let mut rows: std::collections::BTreeSet<_> = schedule::BODY
        .iter()
        .map(|&(_, _, row, ticks, _)| (row, ticks))
        .collect();
    rows.extend([
        (1, 300),
        (2, 10),
        (3, 10),
        (4, 36),
        (5, 30),
        (6, 30),
        (7, 8),
        (8, 4),
        (9, 20),
        (15, 300),
        (16, 4),
        (27, 4),
        (28, 300),
        (32, 8),
        (33, 4),
        (38, 50),
        (39, 54),
    ]);
    writeln!(out, "pub const FAMILY_132: &[(u16,u16,[u16;2])] = &[")?;
    for (row, ticks) in rows {
        let first = attacks.len();
        for (phase, bank) in [normal, alternate].into_iter().enumerate() {
            let name = format!("COMMON_{row}_{ticks}_{phase}");
            let strike = bank.strike(name, row).lasting(ticks - 1);
            let strike = match row {
                10..=14 | 17..=20 => strike.compact_body(),
                9 => strike.swept_shell(),
                _ => strike,
            };
            // Only translate the reaction. Retain power and the native
            // guard mode for both aerial strikes and the area pulse.
            let strike = match row {
                19 | 20 | 27 => strike.with_reaction(2),
                _ => strike,
            };
            attacks.push(if (row, ticks, phase) == (10, 13, 0) {
                strike.with_subsets(&[
                    &[4, 5, 6, 7, 9, 10, 11, 12],
                    &[14, 15, 16, 17, 18],
                    &[21, 22, 23, 24, 25, 27, 28, 29, 30],
                    &[43, 44, 45, 46, 47, 48, 49, 50],
                ])
            } else {
                strike
            });
        }
        writeln!(out, "({row},{ticks},[{first},{}]),", first + 1)?;
    }
    writeln!(out, "];")?;
    Ok(())
}
