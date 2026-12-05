//! Small runtime helpers ported from `src/legacy_c/entry_helpers.c`.
//!
//! Signals, `setjmp`/`longjmp` and `ucontext` stay in C shims in
//! `rust_abi.c`; the portable parts (game directory lookup, TLS bounds checks,
//! tick and fake hinstance) live here.

#![forbid(unsafe_code)]

use crate::abi;
use crate::memory;
use std::ffi::c_char;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const TEB_MIN: u32 = 0x7FF0_0000;
const TEB_MAX: u32 = 0x8000_0000;
const TLS_SLOTS: u32 = 64;

fn teb_ok(teb: u32) -> bool { (TEB_MIN..TEB_MAX).contains(&teb) }

pub(crate) fn find_game_dir(out: *mut c_char, cap: usize) -> i32 {
    let env = std::env::var_os("OTOMEDIUS_DIR")
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_owned());
    let mut candidates = vec![env, ".".to_owned()];
    candidates.dedup();
    for dir in candidates {
        if Path::new(&dir).join("otomedius.exe").is_file() {
            return abi::write_cstr(out, cap, &dir);
        }
    }
    -1
}

pub(crate) fn tls_set(idx: u32, value: u32) {
    let teb = abi::cpu_teb();
    if idx < TLS_SLOTS && teb_ok(teb) {
        abi::mem_set_u32(teb + 0x1000 + idx * 4, value);
    }
}

pub(crate) fn tls_get(idx: u32) -> u32 {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if idx >= TLS_SLOTS { return 0; }
    let teb = abi::cpu_teb();
    if !teb_ok(teb) {
        if !WARNED.swap(true, Ordering::Relaxed) {
            eprintln!("x86: TlsGetValue with invalid TEB {teb:08x} (thread eip={:08x}), returning 0",
                      abi::cpu_eip());
        }
        return 0;
    }
    abi::mem_u32(teb + 0x1000 + idx * 4)
}

pub(crate) fn tick(out: *mut u32) {
    if !out.is_null() { abi::write_u32(out, abi::clock_ms() as u32); }
}

pub(crate) fn hinstance() -> u32 {
    static HANDLE: AtomicU32 = AtomicU32::new(0);
    let value = HANDLE.load(Ordering::Relaxed);
    if value != 0 { return value; }
    let base = memory::pe_image_base();
    HANDLE.store(base, Ordering::Relaxed);
    base
}
