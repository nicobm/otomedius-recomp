//! Guest address space and PE image loader: Rust translation of
//! the original `memory` module.
//!
//! The loader walks the original PE headers and copies the sections into the
//! reserved 4 GiB mapping.  All raw memory access goes through `crate::abi`.

#![forbid(unsafe_code)]

use crate::abi;
use std::ffi::c_char;
use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};

const X86_MEM_SIZE: u64 = 0x1_0000_0000;
const TEB_ADDR: u32 = 0x7ffd_e000;
const PEB_ADDR: u32 = 0x7ffd_c000;
const STACK_TOP: u32 = 0x0180_0000;
const STACK_SIZE: u32 = 8 * 1024 * 1024;

static IMAGE_BASE: AtomicU32 = AtomicU32::new(0);
static IMAGE_SIZE: AtomicU32 = AtomicU32::new(0);
static ENTRY: AtomicU32 = AtomicU32::new(0);

fn rd16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn rd32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn setup_teb() {
    abi::mem_zero(TEB_ADDR, 0x2000);
    abi::mem_zero(PEB_ADDR, 0x200);
    let base = IMAGE_BASE.load(Ordering::Relaxed);
    for (addr, value) in [
        (TEB_ADDR + 0x00, u32::MAX),          // SEH chain terminator
        (TEB_ADDR + 0x04, STACK_TOP),         // stack base
        (TEB_ADDR + 0x08, STACK_TOP - STACK_SIZE),
        (TEB_ADDR + 0x18, TEB_ADDR),
        (TEB_ADDR + 0x1c, 0),
        (TEB_ADDR + 0x20, 1),                 // process id
        (TEB_ADDR + 0x24, 1),                 // thread id
        (TEB_ADDR + 0x2c, TEB_ADDR + 0x1000), // TLS slots (0x7ffd_f000, separate from PEB)
        (TEB_ADDR + 0x30, PEB_ADDR),          // PEB pointer
        (TEB_ADDR + 0x34, 0),                 // last error
        (PEB_ADDR + 0x00, 0),
        (PEB_ADDR + 0x08, base),
        (PEB_ADDR + 0x18, PEB_ADDR + 0x20),
        (PEB_ADDR + 0x30, 0x0501),            // NT 5.1
    ] {
        abi::mem_set_u32(addr, value);
    }
    abi::cpu_set_teb(TEB_ADDR);
    abi::cpu_set_stack(STACK_TOP - 0x1000);
}

pub(crate) fn mem_init() -> i32 {
    match abi::reserve_mem() {
        Some(ptr) => {
            abi::set_mem(ptr);
            0
        }
        None => {
            abi::log("memory: cannot reserve 4 GiB of address space");
            -1
        }
    }
}

pub(crate) fn load_image(exe_path: *const c_char) -> i32 {
    let path = abi::host_cstr(exe_path);
    let file = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => {
            abi::log(&format!("loader: cannot read {path}"));
            return -1;
        }
    };
    if file.len() < 0x200 || file[0] != b'M' || file[1] != b'Z' {
        abi::log(&format!("loader: {path} is not an MZ/PE image"));
        return -1;
    }
    let lfanew = rd32(&file, 0x3c) as usize;
    if lfanew + 0x200 > file.len() || file[lfanew..lfanew + 4] != *b"PE\0\0" {
        abi::log(&format!("loader: {path} has no PE signature"));
        return -1;
    }
    let coff = lfanew + 4;
    if coff + 20 > file.len() {
        return -1;
    }
    let nsec = rd16(&file, coff + 2) as usize;
    let opt_size = rd16(&file, coff + 16) as usize;
    let opt = coff + 20;
    if opt + 2 > file.len() || rd16(&file, opt) != 0x10b {
        abi::log(&format!("loader: {path} is not a PE32 image"));
        return -1;
    }
    if opt + 64 > file.len() {
        return -1;
    }
    let base = rd32(&file, opt + 28);
    let size = rd32(&file, opt + 56);
    let headers = rd32(&file, opt + 60) as usize;
    let entry = base.wrapping_add(rd32(&file, opt + 16));
    if (base as u64) + (size as u64) > X86_MEM_SIZE {
        abi::log("loader: image does not fit the 32-bit space");
        return -1;
    }
    let to_copy = headers.min(file.len()).min(size as usize);
    abi::mem_write(base, &file[..to_copy]);

    let mut sec = opt + opt_size;
    for _ in 0..nsec {
        if sec + 40 > file.len() {
            break;
        }
        let vsize = rd32(&file, sec + 8);
        let va = rd32(&file, sec + 12);
        let rawsize = rd32(&file, sec + 16) as usize;
        let raw = rd32(&file, sec + 20) as usize;
        sec += 40;
        if vsize == 0 && rawsize == 0 {
            continue;
        }
        let mut n = if vsize != 0 { rawsize.min(vsize as usize) } else { rawsize };
        if raw.saturating_add(n) > file.len() {
            n = file.len().saturating_sub(raw);
        }
        if n != 0 && (va as usize).saturating_add(n) <= size as usize {
            abi::mem_write(base.wrapping_add(va), &file[raw..raw + n]);
        }
    }

    IMAGE_BASE.store(base, Ordering::Relaxed);
    IMAGE_SIZE.store(size, Ordering::Relaxed);
    ENTRY.store(entry, Ordering::Relaxed);
    setup_teb();
    abi::log(&format!(
        "loader: image {base:08x}-{:08x} entry {entry:08x}",
        base.wrapping_add(size)
    ));
    if abi::bind_imports(base) != 0 {
        return -1;
    }
    0
}

pub(crate) fn pe_image_base() -> u32 { IMAGE_BASE.load(Ordering::Relaxed) }

pub(crate) fn pe_image_size() -> u32 { IMAGE_SIZE.load(Ordering::Relaxed) }

pub(crate) fn x86_entry_address() -> u32 { ENTRY.load(Ordering::Relaxed) }

pub(crate) fn x86_stack_top() -> u32 { STACK_TOP }

pub(crate) fn x86_teb_address() -> u32 { TEB_ADDR }
