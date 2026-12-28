//! Only numeric IDs cross callbacks. On every registration GU may reuse
//! the address of a released unit, including one on the same beam.
extern crate alloc;
use alloc::{collections::BTreeMap, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub address: u32,
    serial: u32,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Follow(u32);

struct Beam {
    owner: u32,
    tickets: Vec<Ticket>,
    ground_delay: Option<f32>,
}

pub struct Registry {
    serial: u32,
    units: BTreeMap<u32, (u32, u32)>,
    rays: BTreeMap<u32, Beam>,
}

impl Registry {
    pub const fn new() -> Self {
        Self {
            serial: 0,
            units: BTreeMap::new(),
            rays: BTreeMap::new(),
        }
    }

    pub fn counts(&self) -> (usize, usize) {
        (self.units.len(), self.rays.len())
    }

    pub fn register(&mut self, owner: u32, address: u32) -> Ticket {
        self.serial = self.serial.wrapping_add(1);
        self.units.insert(address, (owner, self.serial));
        Ticket {
            address,
            serial: self.serial,
        }
    }

    pub fn release(&mut self, address: u32) {
        self.units.remove(&address);
    }

    pub fn valid(&self, owner: u32, ticket: Ticket) -> bool {
        self.units.get(&ticket.address) == Some(&(owner, ticket.serial))
    }

    pub fn take(&mut self, owner: u32, ticket: Ticket) -> bool {
        self.valid(owner, ticket) && self.units.remove(&ticket.address).is_some()
    }

    pub fn follow(&mut self, owner: u32, tickets: Vec<Ticket>, trail: bool) -> Follow {
        loop {
            self.serial = self.serial.wrapping_add(1);
            if self.serial != 0 && !self.rays.contains_key(&self.serial) {
                break;
            }
        }
        self.rays.insert(
            self.serial,
            Beam {
                owner,
                tickets,
                ground_delay: trail.then_some(0.),
            },
        );
        Follow(self.serial)
    }

    pub fn layer(&self, owner: u32, id: Follow, at: usize) -> Option<Ticket> {
        self.rays
            .get(&id.0)
            .filter(|beam| beam.owner == owner)?
            .tickets
            .get(at)
            .copied()
    }

    pub fn trail(&mut self, owner: u32, id: Follow, step: f32) -> bool {
        // 11224FE0 tests the counter before incrementing by two. The next
        // pulse uses a 30-frame clock, independent of accepted layer count.
        if !step.is_finite() || step <= 0. {
            return false;
        }
        let Some(left) = self
            .rays
            .get_mut(&id.0)
            .filter(|b| b.owner == owner)
            .and_then(|b| b.ground_delay.as_mut())
        else {
            return false;
        };
        let due = *left <= 0.;
        if due {
            *left += 30.;
        }
        *left -= step.min(4.);
        due
    }

    pub fn detach(&mut self, owner: u32, id: Follow) -> Option<Vec<Ticket>> {
        if self.rays.get(&id.0)?.owner != owner {
            return None;
        }
        self.rays.remove(&id.0).map(|beam| beam.tickets)
    }

    pub fn retire(&mut self, owner: u32) -> Vec<Ticket> {
        self.rays.retain(|_, beam| beam.owner != owner);
        self.units
            .iter()
            .filter_map(|(&address, &(actor, serial))| {
                (actor == owner).then_some(Ticket { address, serial })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn released_addresses_cannot_be_moved_by_stale_rays() {
        let mut r = Registry::new();
        let old = r.register(11, 7);
        let ray = r.follow(11, vec![old], false);
        assert_eq!(r.layer(11, ray, 0), Some(old));
        r.release(7);
        let replacement = r.register(11, 7);
        assert!(!r.valid(11, old));
        assert!(!r.take(11, r.layer(11, ray, 0).unwrap()));
        assert!(r.valid(11, replacement));
        assert_eq!(r.detach(11, ray), Some(vec![old]));
        assert!(r.take(11, replacement));
        assert_eq!(r.counts(), (0, 0));
    }

    #[test]
    fn stopping_one_owner_cannot_clear_another_owner() {
        let mut r = Registry::new();
        let a = r.register(11, 7);
        let b = r.register(22, 8);
        let ray = r.follow(22, vec![b], true);
        assert_eq!(r.layer(11, ray, 0), None);
        assert_eq!(r.detach(11, ray), None);
        assert_eq!(r.retire(11), [a]);
        assert!(r.take(11, a));
        assert!(r.valid(22, b));
        assert!(!r.trail(11, ray, 1.));
        assert!(r.trail(22, ray, 1.));
        assert_eq!(r.retire(22), [b]);
        assert!(r.take(22, b));
        assert_eq!(r.counts(), (0, 0));
    }

    #[test]
    fn a_native_stop_may_recycle_a_sibling_immediately() {
        let mut r = Registry::new();
        for id in 1..=25 {
            r.register(4, id);
        }
        let pending = r.retire(4);
        assert!(r.take(4, pending[0]));
        r.release(pending[1].address);
        let next = r.register(4, pending[1].address);
        assert_eq!(pending[1..].iter().filter(|&&t| r.take(4, t)).count(), 23);
        assert_eq!(r.retire(4), [next]);
        assert!(r.take(4, next));
        assert_eq!(r.counts(), (0, 0));
    }

    #[test]
    fn ground_pulse_is_independent_of_layer_failure_and_frame_step() {
        let mut r = Registry::new();
        for updates in [15, 30, 60, 120] {
            let beam = r.follow(4, Vec::new(), true);
            assert_ne!(beam, Follow::default());
            assert!(!r.trail(4, beam, f32::NAN));
            assert!(!r.trail(4, beam, 0.));
            let sample = 60. / updates as f32;
            let pulses: Vec<_> = (0..updates).filter(|_| r.trail(4, beam, sample)).collect();
            assert_eq!(pulses.len(), 2);
            assert_eq!(pulses[0], 0);
            assert!(r.detach(4, beam).unwrap().is_empty());
            assert!(!r.trail(4, beam, sample));
        }
    }

    #[test]
    fn wrapping_ids_avoid_zero_and_existing_beams() {
        let mut r = Registry::new();
        let first = r.follow(1, Vec::new(), true);
        r.serial = u32::MAX;
        let second = r.follow(2, Vec::new(), true);
        assert_ne!(first, second);
        assert_ne!(second, Follow::default());
    }
}
