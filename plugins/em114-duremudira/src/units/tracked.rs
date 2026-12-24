//! A native callback may free a second unit and immediately reuse its address.
//! Never apply a queued stop or transform to that replacement, even on the
//! same actor, same channel and same frame.
extern crate alloc;
use alloc::collections::BTreeMap;

#[derive(Clone, Copy, Default)]
pub(super) struct Ticket {
    pub(super) unit: u32,
    serial: u32,
}

struct Entry {
    actor: u32,
    channel: u16,
    serial: u32,
}

pub(super) struct Track {
    // Moving rays should not have to scan every one-shot spark.
    live: [BTreeMap<u32, Entry>; 2],
    serial: u32,
    peak: usize,
    skipped: usize,
}

fn bucket(channel: u16) -> usize {
    usize::from(channel != 0)
}

impl Track {
    pub(super) const fn new() -> Self {
        Self {
            live: [BTreeMap::new(), BTreeMap::new()],
            serial: 0,
            peak: 0,
            skipped: 0,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.live[0].len() + self.live[1].len()
    }

    pub(super) fn record(&mut self, actor: u32, channel: u16, unit: u32) {
        self.serial = self.serial.wrapping_add(1);
        let index = bucket(channel);
        self.live[1 - index].remove(&unit);
        self.live[index].insert(
            unit,
            Entry {
                actor,
                channel,
                serial: self.serial,
            },
        );
        self.peak = self.peak.max(self.len());
    }

    pub(super) fn release(&mut self, unit: u32) {
        if self.live[0].remove(&unit).is_none() {
            self.live[1].remove(&unit);
        }
    }

    pub(super) fn tickets(
        &self,
        actor: u32,
        channel: Option<u16>,
    ) -> impl Iterator<Item = Ticket> + '_ {
        self.live
            .iter()
            .enumerate()
            .filter(move |(i, _)| channel.is_none_or(|ch| bucket(ch) == *i))
            .flat_map(|(_, map)| map)
            .filter(move |(_, e)| e.actor == actor && channel.is_none_or(|ch| ch == e.channel))
            .map(|(&unit, e)| Ticket {
                unit,
                serial: e.serial,
            })
    }

    /// Call outside any other borrow and immediately before the native call.
    pub(super) fn valid(&mut self, ticket: Ticket) -> bool {
        let valid = self.live.iter().any(|m| {
            m.get(&ticket.unit)
                .is_some_and(|e| e.serial == ticket.serial)
        });
        self.skipped += usize::from(!valid);
        valid
    }

    pub(super) fn take(&mut self, ticket: Ticket) -> bool {
        if !self.valid(ticket) {
            return false;
        }
        self.release(ticket.unit);
        true
    }

    pub(super) fn finish(&mut self) -> (usize, usize) {
        (
            core::mem::take(&mut self.peak),
            core::mem::take(&mut self.skipped),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synchronous_release_and_same_address_reuse() {
        let mut t = Track::new();
        t.record(1, 37, 11);
        t.record(1, 37, 12);
        let old: Vec<_> = t.tickets(1, None).collect();
        assert!(t.take(old[0]));
        // GU stops the second layer while handling the first one.
        t.release(12);
        t.record(1, 37, 12);
        assert!(!t.take(old[1]));
        assert!(!t.valid(old[1]));
        assert_eq!(t.len(), 1);
        let current = t.tickets(1, Some(37)).next().unwrap();
        assert!(t.take(current));
        assert_eq!(t.finish(), (2, 2));
        assert_eq!(t.finish(), (0, 0));
    }

    #[test]
    fn stop_is_scoped_to_owner_and_channel() {
        let mut t = Track::new();
        for &(a, c, id) in &[(1, 0, 1), (1, 37, 2), (2, 37, 3), (1, 18, 4)] {
            t.record(a, c, id);
        }
        let ray: Vec<_> = t.tickets(1, Some(37)).collect();
        assert_eq!(ray.len(), 1);
        t.record(2, 0, 2);
        assert!(!t.take(ray[0]));
        assert_eq!(t.tickets(1, None).count(), 2);
        assert_eq!(t.tickets(2, None).count(), 2);
        for id in 1..=4 {
            t.release(id);
        }
        assert_eq!(t.len(), 0);
    }
}
