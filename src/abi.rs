//! Thin, documented compatibility layer to the C runtime.
//!
//! Everything `unsafe` in the Rust port should live here.  The C side exports
//! exactly five helpers from `native/rust_abi.c`; game modules call the safe
//! wrappers below and never touch raw pointers themselves.
//!
//! The emulated address space is a reserved 4 GiB mapping whose base pointer is
//! `MEM`.  Guest addresses come from the original executable, so every access
//! is inherently unchecked; the wrappers name that fact and keep it in one
//! place.  A future Rust runtime will replace this bridge with a `GuestMem`
//! type that performs the same bounds-checked conversions.

use std::ffi::{CStr, CString, c_char};
use std::ptr;

unsafe extern "C" {
    fn oto_arg32(i: i32) -> u32;
    fn oto_ret32(v: u32);
    fn oto_mem() -> *mut u8;
    fn oto_game_dir() -> *const c_char;
    fn oto_log_line(msg: *const c_char);
}

/// Read a 32-bit stack argument of the native import call (cdecl, arg 0-based).
pub fn arg32(i: i32) -> u32 {
    // SAFETY: the C runtime always has a live cpu_t and a valid stack frame
    // while an import thunk is executing.
    unsafe { oto_arg32(i) }
}

/// Write the native import's return value into EAX.
pub fn ret32(v: u32) {
    // SAFETY: same call frame as `arg32`.
    unsafe { oto_ret32(v) }
}

/// Borrow `len` bytes of emulated guest memory at `addr`.
///
/// SAFETY: the caller must know that `[addr, addr + len)` is mapped; for the
/// card records those ranges are fixed game buffers.
pub fn mem_slice(addr: u32, len: usize) -> &'static [u8] {
    // SAFETY: see above; the 4 GiB mapping is resident for the process lifetime.
    unsafe { std::slice::from_raw_parts(oto_mem().add(addr as usize), len) }
}

pub fn mem_write(addr: u32, data: &[u8]) {
    // SAFETY: see `mem_slice`; the destination is a game-owned buffer.
    unsafe { ptr::copy_nonoverlapping(data.as_ptr(), oto_mem().add(addr as usize), data.len()) }
}

pub fn mem_zero(addr: u32, len: usize) {
    // SAFETY: see `mem_slice`; the destination is a game-owned buffer.
    unsafe { ptr::write_bytes(oto_mem().add(addr as usize), 0, len) }
}

pub fn mem_u8(addr: u32) -> u8 {
    // SAFETY: one byte inside the resident guest mapping.
    unsafe { ptr::read_unaligned(oto_mem().add(addr as usize) as *const u8) }
}

pub fn mem_u32(addr: u32) -> u32 {
    // SAFETY: four bytes inside the resident guest mapping; unaligned reads are
    // allowed on x86-64.
    unsafe { ptr::read_unaligned(oto_mem().add(addr as usize) as *const u32) }
}

pub fn mem_set_u32(addr: u32, value: u32) {
    // SAFETY: four bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(oto_mem().add(addr as usize) as *mut u32, value) }
}

/// Game directory (`win_game_dir()`), valid for the lifetime of the process.
pub fn game_dir() -> &'static str {
    // SAFETY: the C runtime returns a pointer to a static/owning buffer.
    unsafe { CStr::from_ptr(oto_game_dir()) }
        .to_str()
        .unwrap_or(".")
}

/// Log through the project's logger without C varargs in Rust.
pub fn log(msg: &str) {
    if let Ok(text) = CString::new(msg) {
        // SAFETY: `text` outlives the call and the C side only reads it.
        unsafe { oto_log_line(text.as_ptr()) }
    }
}
