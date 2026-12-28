//! Fixed-point budgeting of a single confirmed dose. No clock or HP writes.
//! The caller owns identity, status type, protection, timing and reset events.

/// Keep three tenths of the cumulative loss by default. Other encounters can
/// specify their own integer proportion without sharing per-hunter state.
#[derive(Clone, Copy, Debug)]
pub struct Budget<const KEEP: u32 = 3, const TOTAL: u32 = 10> {
    carry: u32,
}

impl<const KEEP: u32, const TOTAL: u32> Default for Budget<KEEP, TOTAL> {
    fn default() -> Self {
        assert!(TOTAL > 0 && KEEP <= TOTAL);
        Self { carry: TOTAL / 2 }
    }
}

impl<const KEEP: u32, const TOTAL: u32> Budget<KEEP, TOTAL> {
    /// Round cumulative loss to nearest HP, retaining the fractional remainder.
    /// The product and carry fit in u64, even for u32::MAX.
    pub fn scale(&mut self, loss: u32) -> u32 {
        let budget = u64::from(loss) * u64::from(KEEP) + u64::from(self.carry);
        self.carry = (budget % u64::from(TOTAL)) as u32;
        (budget / u64::from(TOTAL)) as u32
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forty_ticks_of_two_points_keep_twenty_four() {
        let mut budget: Budget = Budget::default();
        for _ in 0..8 {
            assert_eq!([2; 5].map(|loss| budget.scale(loss)), [1, 0, 1, 0, 1]);
        }
    }

    #[test]
    fn mixed_intervals_keep_the_rounded_total() {
        let mut budget: Budget = Budget::default();
        let (mut before, mut after) = (0u64, 0u64);
        for n in (0u32..=8192).chain([0, 0, u32::MAX]) {
            let spent = budget.scale(n);
            assert!(spent <= n);
            before += u64::from(n);
            after += u64::from(spent);
            assert_eq!(after, (before * 3 + 5) / 10);
        }
    }

    #[test]
    fn ending_the_status_drops_its_remainder() {
        let mut budget: Budget = Budget::default();
        assert_eq!(budget.scale(2), 1);
        budget.reset();
        assert_eq!(budget.scale(2), 1);
        assert_eq!(budget.scale(2), 0);
    }

    #[test]
    fn full_loss_and_zero_are_supported() {
        assert_eq!(Budget::<1, 1>::default().scale(u32::MAX), u32::MAX);
        assert_eq!(Budget::<0, 1>::default().scale(u32::MAX), 0);
    }
}
