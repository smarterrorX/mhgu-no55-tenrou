//! GU 1.4. Keep current and English texts in the three lobby quest indices.
#![no_std]
mod filter;
use core::sync::atomic::{
    AtomicU32,
    Ordering::{Relaxed, SeqCst},
};

const ARCHIVE_FILTER: u32 = 0x2124da0;
const GMD: u32 = 0x21262e8;
static SHARED: AtomicU32 = AtomicU32::new(0);
static READING: AtomicU32 = AtomicU32::new(0);
static OMITTED: AtomicU32 = AtomicU32::new(0);

// rArchive, ARC entries and the EXT scratch path each have 64-byte names.
unsafe fn field<'a>(ptr: u32) -> &'a [u8] {
    let buf = unsafe { core::slice::from_raw_parts(ptr as *const u8, 64) };
    &buf[..buf.iter().position(|&b| b == 0).unwrap_or(64)]
}

fn language(base: u32) -> u8 {
    let system = unsafe { *((base + 0x188ca48) as *const u32) };
    if system == 0 {
        return 0;
    }
    unsafe { *((system + 165) as *const u8) }
}

// GU passes this, archive name, resource descriptor and entry name at 0xb3a374.
// The cookie is this particular archive's name address. Other archives pass through.
unsafe extern "C" fn accept(cookie: u32, archive: u32, kind: u32, name: u32) -> u32 {
    if archive != cookie || name == 0 || READING.load(SeqCst) != cookie {
        return 1;
    }
    let base = forge::mem::text_addr();
    if kind != base + GMD {
        return 1;
    }
    let path = unsafe { field(name) };
    if filter::omit(path, language(base)) {
        OMITTED.fetch_add(1, Relaxed);
        return 0;
    }
    1
}

#[forge::hook(offset = 0xb39f58)]
unsafe fn read_archive(resource: u32, stream: u32) -> u32 {
    if resource == 0 {
        return original!(resource, stream);
    }
    let cookie = resource + 8;
    let name = unsafe { field(cookie) };
    let Some(index) = filter::lobby(name) else {
        return original!(resource, stream);
    };
    let base = forge::mem::text_addr();
    let lang = language(base);
    if !filter::supported(lang) || unsafe { *((base + GMD + 28) as *const u32) } != 0x242bb29a {
        return original!(resource, stream);
    }

    // Borrow GU's optional archive filter only for this read. Never replace an
    // existing binding. Publish the context last and detach it first.
    let slot = (base + ARCHIVE_FILTER) as *mut u32;
    let owner = unsafe { AtomicU32::from_ptr(slot) };
    let function = unsafe { AtomicU32::from_ptr(slot.wrapping_add(1)) };
    let adjustment = unsafe { AtomicU32::from_ptr(slot.wrapping_add(2)) };
    let handler = accept as *const () as u32;
    if owner.load(SeqCst) != 0
        || adjustment.load(SeqCst) != 0
        || function
            .compare_exchange(0, handler, SeqCst, Relaxed)
            .is_err()
    {
        forge::log::prelude::info!("[quest-index] {index} busy");
        return original!(resource, stream);
    }
    let before = OMITTED.load(Relaxed);
    if owner.compare_exchange(0, cookie, SeqCst, Relaxed).is_err() {
        let _ = function.compare_exchange(handler, 0, SeqCst, Relaxed);
        return original!(resource, stream);
    }
    let old = SHARED.load(Relaxed);
    READING.store(cookie, SeqCst);
    let result = original!(resource, stream);
    READING.store(0, SeqCst);
    let shared = SHARED.load(Relaxed).wrapping_sub(old);
    let _ = owner.compare_exchange(cookie, 0, SeqCst, Relaxed);
    let _ = function.compare_exchange(handler, 0, SeqCst, Relaxed);
    let count = OMITTED.load(Relaxed).wrapping_sub(before);
    forge::log::prelude::info!(
        "[quest-index] {index} lang={lang} skipped={count} shared={shared} result={result}"
    );
    result
}

// The embedded EXT reads all its language slots through GU's 0x2321e8
// scratch path. Ask GU for a separate reference to the English fallback for
// a non-selected translation. Only alter these synchronous index references.
#[forge::hook(offset = 0xbcad18)]
unsafe fn lookup(manager: u32, kind: u32, path: u32, flags: u32) -> u32 {
    let base = forge::mem::text_addr();
    if path == base + 0x18846d0 && flags == 1 && kind == base + GMD && READING.load(SeqCst) != 0 {
        let source = unsafe { field(path) };
        if filter::omit(source, language(base)) {
            let mut target = [0u8; 64];
            let n = source.len();
            target[..n].copy_from_slice(source);
            target[..3].copy_from_slice(b"eng");
            target[n - 3..n].copy_from_slice(b"eng");
            let shared = original!(manager, kind, target.as_ptr() as u32, flags);
            if shared != 0 {
                SHARED.fetch_add(1, Relaxed);
                return shared;
            }
        }
    }
    original!(manager, kind, path, flags)
}

#[forge::entry]
fn start() {
    let base = forge::mem::text_addr();
    forge::install_hook!(base, read_archive);
    forge::install_hook!(base, lookup);
}
