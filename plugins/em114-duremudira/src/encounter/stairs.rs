//! Quest +5736 is a starter count. It survives a controller disconnect.
//! Remember the largest seated party observed during this monster's fight.
//! A missing actor alone never changes the requirement.
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

static PARTY: AtomicU8 = AtomicU8::new(0);

pub(super) fn reset() {
    PARTY.store(0, Relaxed);
}

// Called only on membership transitions, on the game thread. The high
// nibble records a group actually seen together, not a union across teams.
pub(crate) fn observe(live: u8) {
    let live = live & 15;
    let first = PARTY.load(Relaxed) >> 4;
    let largest = if live.count_ones() > first.count_ones() {
        live
    } else {
        first
    };
    PARTY.store(largest << 4 | live, Relaxed);
}

pub(super) fn ready(expected: u8, present: u8, live: u8) -> bool {
    let evidence = PARTY.load(Relaxed);
    let starters = evidence >> 4;
    let count = present.count_ones();
    // Offline play has no reliable live network mask. Never promote a
    // disconnected multiplayer instance to a solo clear.
    if expected == 1 {
        return count == 1 && starters.count_ones() <= 1;
    }
    // 274CE4 can still return a living actor after its seat has left.
    // Equal counts also miss a different hunter occupying another slot.
    if present != live || count < 2 || count > u32::from(expected) {
        return false;
    }
    if evidence == 0 {
        return count == u32::from(expected);
    }
    starters.count_ones() == u32::from(expected)
        && present & !starters == 0
        && present == evidence & 15
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stairs_require_the_same_seats_even_if_the_actor_count_is_unchanged() {
        for seats in 1u8..16 {
            let n = seats.count_ones() as u8;
            for now in 0u8..16 {
                reset();
                assert!(ready(n, seats, seats));
                if n == 1 {
                    assert!(ready(n, seats, 0));
                    continue;
                }
                assert!(!ready(n, seats, 0));
                if now.count_ones() < seats.count_ones() {
                    assert!(!ready(n, now, now));
                }
                observe(seats);
                assert!(!ready(1, 1, 0));
                assert_eq!(ready(n, seats, now), now == seats);
                assert_eq!(ready(n, now, now), now == seats);
                observe(now);
                assert_eq!(ready(n, seats, seats), now == seats);
                assert_eq!(ready(n, now, seats), now == seats);
                assert_eq!(
                    ready(n, now, now),
                    now & !seats == 0 && now.count_ones() >= 2
                );
                observe(seats);
                assert_eq!(ready(n, now, now), now == seats);
            }
        }
        // The last confirmed survivors from a previous hunt cannot release
        // a new quest that has not yet seen its original party.
        observe(15);
        observe(13);
        assert!(ready(4, 13, 13));
        reset();
        assert!(!ready(4, 13, 13));
        assert!(ready(1, 1, 0));
    }
}
