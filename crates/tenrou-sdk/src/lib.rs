//! Tenrou's content layer. No new game hooks or save records are owned by this crate.
#![no_std]

pub mod exposure;
pub mod poison;

#[cfg(all(target_arch = "arm", target_endian = "little"))]
pub mod runtime;

use mhgu_sdk::quest::is_valid_custom_quest_id;
pub use mhgu_sdk::{monster::MonsterKind, stage::MapId};

/// A family of slay commissions with a common target and a single EXT map byte.
/// Order is content-defined and is also the index of each tier's drop table.
#[derive(Clone, Copy)]
pub struct Series<const N: usize> {
    numbers: [u32; N],
    map: MapId,
    target: MonsterKind,
}

impl<const N: usize> Series<N> {
    pub const fn new(numbers: [u32; N], map: MapId, target: MonsterKind) -> Self {
        assert!(N > 0 && map.is_custom() && target.is_valid_large());
        let mut i = 0;
        while i < N {
            assert!(is_valid_custom_quest_id(numbers[i]));
            let mut j = 0;
            while j < i {
                assert!(numbers[j] != numbers[i]);
                j += 1;
            }
            i += 1;
        }
        Self {
            numbers,
            map,
            target,
        }
    }

    pub const fn target(&self) -> MonsterKind {
        self.target
    }

    pub const fn numbers(&self) -> &[u32; N] {
        &self.numbers
    }

    pub fn tier(&self, quest: u32) -> Option<usize> {
        self.numbers.iter().position(|&id| id == quest)
    }

    /// Do not use a stale quest number, an adjacent variant or a night-map
    /// alias to arm the tower's status, reward or map-specific callbacks.
    pub fn resolve(&self, active: u32, descriptor: u32, map: u8) -> Option<MonsterKind> {
        if active != descriptor || map != self.map.get() {
            return None;
        }
        self.tier(active).map(|_| self.target)
    }

    /// Only call after checking the live descriptor and GU's result state.
    pub fn slay_matches(&self, flags: u32, target: u16) -> bool {
        slay_matches(self.target, flags, target)
    }
}

/// Reject non-slay objectives, the failure bit, and any other packed variant.
pub fn slay_matches(expected: MonsterKind, flags: u32, actual: u16) -> bool {
    expected.is_valid_large() && flags & 0x60 == 0x20 && actual == expected.get()
}

/// Stable content IDs shared by the two guardian plugins. The query describes
/// the commission, not whether GU has loaded its map or spawned its target.
pub mod tower {
    use super::{MapId, MonsterKind, Series};

    // One definition for the standalone map and the player bundle.
    // The old m74 is occupied by a different map in external mod packs.
    pub const MAP: MapId = MapId(87);
    pub const AREAS: u8 = 2;
    pub const NAMES: [Option<&core::ffi::CStr>; mhgu_sdk::stage::LANGUAGE_SLOTS] = [
        Some(c"天廊"),
        Some(c"Sky Corridor"),
        Some(c"Tour céleste"),
        Some(c"Torre celeste"),
        Some(c"Himmelsturm"),
        Some(c"Torre celeste"),
        Some(c"천랑"),
        Some(c"天廊"),
        Some(c"天廊"),
    ];
    pub const THUNDER: Series<3> = Series::new(
        [11_010_015, 11_010_016, 11_010_017],
        MAP,
        MonsterKind::new(114),
    );
    pub const DISTRICT_II: Series<1> = Series::new([11_010_018], MAP, MonsterKind::new(115));

    pub fn resolve(active: u32, descriptor: u32, map: u8) -> Option<MonsterKind> {
        THUNDER
            .resolve(active, descriptor, map)
            .or_else(|| DISTRICT_II.resolve(active, descriptor, map))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guardians_share_the_arena_but_not_clear_credit() {
        use super::tower::{DISTRICT_II, MAP, THUNDER, resolve};
        let second = DISTRICT_II.numbers()[0];
        for alien in [71, 74, 171, 174, 187] {
            for &id in THUNDER.numbers().iter().chain(DISTRICT_II.numbers()) {
                assert_eq!(resolve(id, id, alien), None);
            }
        }
        assert_eq!(
            resolve(second, second, MAP.get()),
            Some(DISTRICT_II.target())
        );
        for &thunder in THUNDER.numbers() {
            assert_eq!(resolve(thunder, thunder, MAP.get()), Some(THUNDER.target()));
            assert_eq!(resolve(thunder, second, MAP.get()), None);
            assert_eq!(resolve(second, thunder, MAP.get()), None);
        }
        assert_eq!(THUNDER.tier(second), None);
        assert!(!THUNDER.slay_matches(0x20, DISTRICT_II.target().get()));
        assert!(!DISTRICT_II.slay_matches(0x20, THUNDER.target().get()));
        assert_eq!(resolve(second, second, 71), None);
        assert_eq!(resolve(second + 1, second + 1, MAP.get()), None);
    }

    fn sample() -> Series<3> {
        Series::new(
            [11_900_001, 11_900_010, 11_900_099],
            MapId(79),
            MonsterKind::large(194, 2).unwrap(),
        )
    }

    #[test]
    fn scope_is_exact() {
        let s = sample();
        for (tier, &id) in s.numbers().iter().enumerate() {
            assert_eq!(s.tier(id), Some(tier));
            assert_eq!(s.resolve(id, id, 79), Some(s.target()));
            assert_eq!(s.resolve(id, id + 1, 79), None);
            assert_eq!(s.resolve(id, id, 78), None);
            assert_eq!(s.resolve(id, id, 179), None);
        }
        assert_eq!(s.resolve(11_900_002, 11_900_002, 79), None);
    }

    #[test]
    fn slay_requires_expected_variant_and_no_failure_bit() {
        let s = sample();
        assert!(s.slay_matches(0x129, s.target().get()));
        assert!(!s.slay_matches(0x169, s.target().get()));
        assert!(!s.slay_matches(0x109, s.target().get()));
        assert!(!s.slay_matches(0x129, u16::from(s.target().base_id())));
    }

    #[test]
    #[should_panic]
    fn duplicate_tier_is_rejected() {
        Series::new([11_900_001; 2], MapId(79), sample().target());
    }

    #[test]
    #[should_panic]
    fn protected_quest_is_rejected() {
        Series::new([10334], MapId(79), sample().target());
    }

    #[test]
    #[should_panic]
    fn no_native_map() {
        Series::new([11_900_001], MapId(16), sample().target());
    }

    #[test]
    #[should_panic]
    fn no_small_monster() {
        Series::new([11_900_001], MapId(79), MonsterKind::new(0x10c2));
    }
}
