//! Keep one GU archive reference while the hand effects use it.
use super::word;
use core::{ffi::CStr, mem::transmute};

// GU resource loader and owned references, as in mhgu-sdk resource.rs.
// Do not call a filesystem loader in the model binding worker.
pub(super) struct Resource(pub(super) u32);
impl Resource {
    pub(super) fn acquire(kind: u32, path: &CStr) -> Option<Self> {
        let base = forge::mem::text_addr();
        unsafe {
            let manager = word(base + 0x2126a64);
            if manager == 0 {
                return None;
            }
            let load: unsafe extern "C" fn(u32, u32, *const core::ffi::c_char, u32) -> u32 =
                transmute(word(word(manager) + 48));
            let p = load(manager, base + kind, path.as_ptr(), 1);
            if p == 0 {
                return None;
            }
            let owned = Self(p);
            (word(p + 80) & 0x51 == 1).then_some(owned)
        }
    }
    pub(super) fn retain(&self) -> Self {
        unsafe {
            let retain: unsafe extern "C" fn(u32) = transmute(forge::mem::text_addr() + 0x887648);
            retain(self.0);
        }
        Self(self.0)
    }
}
impl Drop for Resource {
    fn drop(&mut self) {
        unsafe {
            let release: unsafe extern "C" fn(u32) = transmute(forge::mem::text_addr() + 0x887660);
            release(self.0);
        }
    }
}
