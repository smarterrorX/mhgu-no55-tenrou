//! Tenrou's content layer. No new game hooks or save records are owned by this crate.
#![no_std]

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
        flags & 0x60 == 0x20 && target == self.target.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
