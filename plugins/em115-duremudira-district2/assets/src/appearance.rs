//! District II FMOD material changes, shared by the two PC rendering modes.
use anyhow::{Result, ensure};
use mhfz_monster_port::appearance::{Plan, Slot, Source, Visibility};
use std::collections::BTreeMap;

// PC HD CEnemy145::draw (10E5FA50) uses 11A2193C. The corresponding Vita
// directory below was compared slot by slot, including both broken models.
const DIRECTORY: u32 = 0x82c5_6fcc;
const SLOT_COUNTS: [usize; 13] = [7, 7, 5, 6, 5, 2, 1, 7, 6, 4, 4, 2, 1];
const ROW_COUNTS: [usize; 11] = [38, 11, 15, 57, 2, 2, 2, 2, 4, 4, 4];
type Table = BTreeMap<Slot, bool>;

fn states(tables: &[Table]) -> Vec<(u16, Table)> {
    let mut result = Vec::with_capacity(24);
    for phase in 0..3 {
        for broken in (0..16u16).step_by(2) {
            let mut selected = tables[0].clone();
            let mut overlay = |index: usize| {
                selected.extend(tables[index].iter().map(|(&k, &v)| (k, v)));
            };
            overlay([2, 1, 3][phase]);
            // 10DD2BE0 maps credit bits 2/4/8 to display bits 2/8/4.
            let final_body = usize::from(phase == 2);
            if broken & 2 != 0 {
                overlay(4 + final_body);
            }
            if broken & 4 != 0 {
                overlay(6 + final_body);
            }
            if broken & 8 != 0 {
                overlay([9, 8, 10][phase]);
            }
            // High bits are local predicates, never GU part states.
            result.push((broken | [0, 0x100, 0x200][phase], selected));
        }
    }
    result
}

pub fn build(source: &Source<'_>) -> Result<Plan> {
    let mut tables = Vec::new();
    for (id, expected) in ROW_COUNTS.into_iter().enumerate() {
        let table = source.table(DIRECTORY, id as u8)?;
        ensure!(table.len() == expected, "em145 visibility table {id}");
        tables.push(table);
    }
    let states = states(&tables);
    let mut plan = Plan::default();
    // Derive an AND predicate from every visible case. Test against ALL 24
    // states: an unrepresentable change must fail instead of showing two skins.
    for (object, count) in SLOT_COUNTS.into_iter().enumerate() {
        for slot in 0..count {
            let key = (object, slot);
            let visible = |t: &Table| t.get(&key).copied().unwrap_or(true);
            let mut required = 0x30e;
            let mut forbidden = 0x30e;
            for (mask, table) in &states {
                if visible(table) {
                    required &= *mask;
                    forbidden &= !*mask;
                }
            }
            ensure!(
                required & forbidden == 0 && required | forbidden != 0,
                "em145 unexpected static slot {key:?}"
            );
            for &(mask, ref table) in &states {
                ensure!(
                    visible(table) == (mask & required == required && mask & forbidden == 0),
                    "em145 incompatible slot {key:?}, mask {mask:#x}"
                );
            }
            plan.visibility.insert(
                key,
                Visibility::When {
                    required,
                    forbidden,
                },
            );
        }
    }
    Ok(plan)
}
