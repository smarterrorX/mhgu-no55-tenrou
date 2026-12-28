//! A single in-process inbox. The District II plugin knows which of its
//! attacks was live. The tower host owns the existing GU guard and ailment
//! callbacks. Do not add a second HP hook or transmit effects to a peer.
#[cfg(all(target_arch = "arm", target_endian = "little"))]
use mhgu_sdk::service;

#[cfg(all(target_arch = "arm", target_endian = "little"))]
const NAME: &core::ffi::CStr = c"tenrou::ExposureV3";
#[cfg(all(target_arch = "arm", target_endian = "little"))]
const ABI: u32 = u32::from_le_bytes(*b"TEX3");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Contact {
    pub serial: u16,
    pub corrosion: bool,
    pub frost: bool,
    pub freeze: bool,
}

impl Contact {
    pub fn encode(self) -> u32 {
        u32::from(self.serial)
            | (u32::from(self.corrosion) << 16)
            | (u32::from(self.frost) << 17)
            | (u32::from(self.freeze) << 18)
    }

    pub fn decode(word: u32) -> Option<Self> {
        if word >> 16 == 0 || word >> 19 != 0 {
            return None;
        }
        Some(Self {
            serial: word as u16,
            corrosion: word & 0x10000 != 0,
            frost: word & 0x20000 != 0,
            freeze: word & 0x40000 != 0,
        })
    }
}

/// Each u32 hunter argument is a local identity token. No pointer is retained
/// or dereferenced by the API. Providers must revalidate before a live read.
#[repr(C)]
pub struct Provider {
    pub take: extern "C" fn(hunter: u32) -> u32,
    pub blocked: extern "C" fn(hunter: u32),
    pub reset: extern "C" fn(),
    pub plume: extern "C" fn(hunter: u32, emit: bool),
    // Invoked after both services are published, in either load order.
    pub attach: extern "C" fn(),
    // TEX3 binds this pairing to the exact daytime field. The older
    // five-pointer TEX2 producer may belong to a different map overlay.
    pub arena: u32,
}

/// # Safety
/// Call once during registration, with a process-lifetime provider.
#[cfg(all(target_arch = "arm", target_endian = "little"))]
pub unsafe fn publish(provider: &'static Provider) -> bool {
    service::on_game_thread() && unsafe { service::publish(NAME, ABI, provider) }
}

/// # Safety
/// Use only from GU's game thread while the registry and provider are live.
#[cfg(all(target_arch = "arm", target_endian = "little"))]
pub unsafe fn current() -> Option<&'static Provider> {
    let provider: &Provider = unsafe { service::find_on_game_thread(NAME, ABI) }?;
    (provider.arena == u32::from(crate::tower::MAP.get())).then_some(provider)
}

/// Notify the producer only if the actual tower host recognizes this quest.
/// Older TWR1 hosts can still serve all three No.55 quests, but they cannot
/// handle District II's zero-payout faint budget, supplies or exit.
///
/// # Safety
/// Only during serialized GU startup, with both NROs resident.
#[cfg(all(target_arch = "arm", target_endian = "little"))]
pub unsafe fn connect() {
    use crate::tower::{DISTRICT_II, MAP};
    let quest = DISTRICT_II.numbers()[0];
    if unsafe { crate::runtime::lookup(quest, quest, MAP.get()) } == Some(DISTRICT_II.target()) {
        if let Some(owner) = unsafe { current() } {
            (owner.attach)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_contact_serial_survives_or_is_rejected_when_empty() {
        for serial in 0..=u16::MAX {
            for bits in 0..8 {
                let contact = Contact {
                    serial,
                    corrosion: bits & 1 != 0,
                    frost: bits & 2 != 0,
                    freeze: bits & 4 != 0,
                };
                assert_eq!(contact.encode(), u32::from(serial) | (bits << 16));
                assert_eq!(
                    Contact::decode(contact.encode()),
                    (bits != 0).then_some(contact)
                );
            }
        }
    }

    #[test]
    fn reserved_bits_never_dispatch_a_future_format() {
        for bit in 19..32 {
            assert_eq!(Contact::decode(0x7ffff | (1 << bit)), None);
        }
    }
}
