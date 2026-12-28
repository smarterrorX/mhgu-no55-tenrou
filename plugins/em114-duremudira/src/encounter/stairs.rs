//! Quest +5736 is a starter count. It survives a controller disconnect.
//! Remember the largest seated party observed during this monster's fight.
//! A missing actor alone never changes the requirement.
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};

static PARTY: AtomicU8 = AtomicU8::new(0);
static INITIAL_RETRY: AtomicU8 = AtomicU8::new(0);

pub(super) fn reset() {
    PARTY.store(0, Relaxed);
    INITIAL_RETRY.store(0, Relaxed);
}

// The independent District II actor never calls No.55's network tick.
// Establish the same starting roster here. Only the initial full group
// needs an actor scan. The final decision still rechecks every live actor.
pub(super) fn district(expected: u8, live: u8, confirm: impl FnOnce() -> bool) {
    if !(2..=4).contains(&expected) || live > 15 {
        return;
    }
    let saved = PARTY.load(Relaxed);
    if saved & 15 == live {
        return;
    }
    let starters = saved >> 4;
    if starters != 0 {
        // A stale character can survive a departure. Remember the current
        // network mask without admitting a new seat to the starting group.
        let seen = if live & !starters == 0 { live } else { 0 };
        PARTY.store(starters << 4 | seen, Relaxed);
        return;
    }
    if live.count_ones() != u32::from(expected) {
        return;
    }
    let retry = INITIAL_RETRY.load(Relaxed);
    if retry > 0 {
        INITIAL_RETRY.store(retry - 1, Relaxed);
    } else if confirm() {
        observe(live);
    } else {
        // No full party yet. During scene loading, retry at most once per
        // sixteen quest updates. A retry never supplies missing evidence.
        INITIAL_RETRY.store(15, Relaxed);
    }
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

// The last hunter can disconnect after the monster has died. The actor
// tick is no longer a reliable source at that point. Accept only a strict
// contraction of a party already confirmed during combat. The finish hook
// separately requires matching live actors, arena positions and an open gate.
pub(super) fn after_slay(expected: u8, live: u8) {
    let saved = PARTY.load(Relaxed);
    let starters = saved >> 4;
    let previous = saved & 15;
    if (3..=4).contains(&expected)
        && starters.count_ones() == u32::from(expected)
        && previous & !starters == 0
        && live != previous
        && live.count_ones() >= 2
        && live & !previous == 0
    {
        PARTY.store((saved & 0xf0) | live, Relaxed);
    }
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

        // No No.55 actor in the room. A partial start cannot qualify.
        district(4, 13, || {
            panic!("three seats cannot prove a four-seat start")
        });
        assert!(!ready(4, 13, 13));
        district(4, 15, || false);
        for _ in 0..15 {
            district(4, 15, || panic!("repeated full actor scan during loading"));
        }
        assert!(!ready(4, 13, 13));
        district(4, 15, || true);
        for _ in 0..60 {
            district(4, 15, || panic!("stable full roster scanned again"));
        }
        assert!(!ready(4, 13, 13)); // not yet observed by quest update
        district(4, 13, || {
            panic!("the initial full roster was already confirmed")
        });
        assert!(!ready(4, 15, 13)); // stale departed actor
        assert!(!ready(4, 13, 15)); // different current membership
        assert!(ready(4, 13, 13));
        district(4, 1, || unreachable!());
        assert!(!ready(4, 1, 1));
        reset();
        district(3, 7, || true);
        district(3, 9, || unreachable!()); // includes an unproven new seat
        assert!(!ready(3, 9, 9));
        assert!(!ready(3, 7, 7));
        reset();
        assert!(!ready(4, 13, 13));
        // A timer tick can shrink an observed group, never manufacture it.
        after_slay(4, 13);
        assert!(!ready(4, 13, 13));
        observe(15);
        after_slay(4, 13);
        assert!(ready(4, 13, 13));
        assert!(!ready(4, 15, 13));
        after_slay(4, 11);
        assert!(!ready(4, 11, 11));
        after_slay(4, 15);
        assert!(!ready(4, 15, 15));
        after_slay(4, 5);
        assert!(ready(4, 5, 5));
        after_slay(4, 1);
        assert!(!ready(4, 1, 1));
        reset();
        district(1, 15, || unreachable!());
        assert!(ready(1, 1, 0));
    }
}
