//! Kernel32 surface: Rust translation of the original `win32_kernel32` module.
//!
//! Every public entry point reads its stdcall arguments from the emulated
//! stack through `crate::abi` and returns via `RET32`, exactly like the original
//! thunks.  The static `k32_imports` table (in `kernel32_wrappers.rs`) keeps
//! the same symbol name and layout the previous build exported.

#![forbid(unsafe_code)]

use crate::abi;
use crate::imports;
use crate::memory;
use std::ffi::{CStr, CString, OsString};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

const INVALID_HANDLE: u32 = 0xFFFF_FFFF;
const HANDLE_BASE: u32 = 0x1000;
const MAX_HANDLES: usize = 4096;

const HEAP_ARENA_BASE: u32 = 0x1000_0000;
const HEAP_ARENA_END: u32 = 0x2000_0000;
const MAP_ARENA_BASE: u32 = 0x2000_0000;
const MAP_ARENA_END: u32 = 0x3000_0000;
const PAGE_ARENA_BASE: u32 = 0x3000_0000;
const MAP_PAGE_SHIFT: u32 = 16;
const MAP_PAGE_SIZE: u32 = 1 << MAP_PAGE_SHIFT;
const MAP_PAGES: usize = ((MAP_ARENA_END - MAP_ARENA_BASE) >> MAP_PAGE_SHIFT) as usize;
const MAX_MAP_VIEWS: usize = 256;
const HDR_MAGIC: u32 = 0x4F54_4D48;
const HDR_SIZE: u32 = 16;
const WATCH_LO: u32 = 0x1003_D000;
const WATCH_HI: u32 = 0x1003_E000;

const TLS_SLOTS: usize = 64;
const MAX_CS: usize = 512;
const THREAD_ARENA_BASE: u32 = 0x0200_0000;
const THREAD_TEB_BASE: u32 = 0x7FF0_0000;
const THREAD_STACK_SIZE: u32 = 1024 * 1024;

fn arg(i: i32) -> u32 { abi::arg32(i) }
fn ret(v: u32) { abi::ret32(v) }
fn cstr(i: i32) -> Vec<u8> { abi::guest_bytes(arg(i)) }
fn text(bytes: &[u8]) -> String { String::from_utf8_lossy(bytes).into_owned() }
fn verbose() -> bool { std::env::var_os("OTOMEDIUS_LOG").is_some() }
fn log(msg: &str) { abi::log(msg) }

/* ------------------------------------------------------------- game dir */

static GAME_DIR_C: Mutex<Option<&'static CStr>> = Mutex::new(None);

pub(crate) fn game_dir_ptr() -> *const std::ffi::c_char {
    static DOT: &CStr = c".";
    GAME_DIR_C.lock().unwrap_or_else(|e| e.into_inner())
        .map(|s| s.as_ptr()).unwrap_or(DOT.as_ptr())
}

pub(crate) fn set_game_dir_c(dir: &str) {
    let text = CString::new(dir).unwrap_or_default();
    let leaked: &'static CStr = Box::leak(text.into_boxed_c_str());
    *GAME_DIR_C.lock().unwrap_or_else(|e| e.into_inner()) = Some(leaked);
}

/* --------------------------------------------------------------- handles */

enum Kind {
    Unknown,
    File(File),
    Event(Arc<(Mutex<bool>, Condvar)>, bool),
    Sem(Arc<(Mutex<i32>, Condvar)>, i32),
    Thread(Arc<AtomicBool>),
    Mapping { file: Option<File>, size: u32 },
}

struct Handle { kind: Kind }

static HANDLES: OnceLock<Mutex<Vec<Option<Handle>>>> = OnceLock::new();

fn handles() -> &'static Mutex<Vec<Option<Handle>>> {
    HANDLES.get_or_init(|| Mutex::new((0..MAX_HANDLES).map(|_| None).collect()))
}

fn handle_new(kind: Kind) -> u32 {
    let mut list = handles().lock().unwrap_or_else(|e| e.into_inner());
    for (i, slot) in list.iter_mut().enumerate() {
        if slot.is_none() {
            *slot = Some(Handle { kind });
            return HANDLE_BASE + i as u32 * 4;
        }
    }
    0
}

fn handle_index(h: u32) -> Option<usize> {
    if h < HANDLE_BASE { return None; }
    let i = ((h - HANDLE_BASE) / 4) as usize;
    if i >= MAX_HANDLES { None } else { Some(i) }
}

fn with_handle<T>(h: u32, f: impl FnOnce(&Handle) -> T) -> Option<T> {
    let i = handle_index(h)?;
    let list = handles().lock().unwrap_or_else(|e| e.into_inner());
    list[i].as_ref().map(f)
}

/* ------------------------------------------------------------- path names */

fn host_path_bytes(guest: &[u8]) -> Option<PathBuf> {
    let mut start = 0usize;
    if guest.len() >= 2 && guest[1] == b':' { start = 2; }
    while start < guest.len() && (guest[start] == b'\\' || guest[start] == b'/') {
        start += 1;
    }
    let tail = &guest[start..];
    if tail.len() >= 6
        && tail[..5].eq_ignore_ascii_case(b"nvmem")
        && (tail[5] == b'\\' || tail[5] == b'/')
    {
        start += 6;
    }
    let mut relative = Vec::new();
    for &b in &guest[start..] {
        relative.push(if b == b'\\' { b'/' } else { b });
    }
    let mut path = OsString::from(abi::game_dir()).into_vec();
    path.push(b'/');
    path.extend_from_slice(&relative);
    Some(PathBuf::from(OsString::from_vec(path)))
}

pub(crate) fn host_path(guest: &str) -> Option<String> {
    host_path_bytes(guest.as_bytes()).map(|p| p.to_string_lossy().into_owned())
}

fn open_shipped_ini(host: &PathBuf) -> Option<File> {
    let bytes = host.as_os_str().as_encoded_bytes();
    const WANTED: &[u8] = b"oto.ini";
    const SHIPPED: &[u8] = b"otomedius.ini";
    if bytes.len() < WANTED.len()
        || !bytes[bytes.len() - WANTED.len()..].eq_ignore_ascii_case(WANTED)
    {
        return None;
    }
    if bytes.len() > WANTED.len() && bytes[bytes.len() - WANTED.len() - 1] != b'/' {
        return None;
    }
    let mut alt = OsString::from_vec(bytes[..bytes.len() - WANTED.len()].to_vec()).into_vec();
    alt.extend_from_slice(SHIPPED);
    let alt_path = PathBuf::from(OsString::from_vec(alt));
    match File::open(&alt_path) {
        Ok(f) => {
            log(&format!("kernel32: {} not shipped, opened {} instead",
                         host.display(), alt_path.display()));
            Some(f)
        }
        Err(_) => None,
    }
}

/* ------------------------------------------------------------- arenas */

static HEAP_BUMP: Mutex<u32> = Mutex::new(HEAP_ARENA_BASE);
static PAGE_BUMP: Mutex<u32> = Mutex::new(PAGE_ARENA_BASE);

struct MapState {
    used: Vec<bool>,
    views: Vec<(u32, u32)>,
}

static MAP: OnceLock<Mutex<MapState>> = OnceLock::new();

fn map_state() -> &'static Mutex<MapState> {
    MAP.get_or_init(|| Mutex::new(MapState {
        used: vec![false; MAP_PAGES],
        views: Vec::new(),
    }))
}

fn map_arena_alloc(size: u32) -> u32 {
    let size = if size == 0 { MAP_PAGE_SIZE } else { (size + MAP_PAGE_SIZE - 1) & !(MAP_PAGE_SIZE - 1) };
    let pages = (size >> MAP_PAGE_SHIFT) as usize;
    if pages > MAP_PAGES { return 0; }
    let mut state = map_state().lock().unwrap_or_else(|e| e.into_inner());
    let mut first = 0usize;
    while first + pages <= MAP_PAGES {
        if state.used[first] { first += 1; continue; }
        let mut run = 0usize;
        while run < pages && first + run < MAP_PAGES && !state.used[first + run] { run += 1; }
        if run == pages {
            for k in 0..pages { state.used[first + k] = true; }
            let base = MAP_ARENA_BASE + first as u32 * MAP_PAGE_SIZE;
            if state.views.len() < MAX_MAP_VIEWS { state.views.push((base, pages as u32)); }
            drop(state);
            abi::mem_zero(base, size as usize);
            return base;
        }
        first += run;
    }
    0
}

fn map_arena_free(base: u32) {
    let mut state = map_state().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(pos) = state.views.iter().position(|v| v.0 == base) {
        let (_, pages) = state.views[pos];
        let first = ((base - MAP_ARENA_BASE) >> MAP_PAGE_SHIFT) as usize;
        for k in 0..pages as usize {
            if first + k < MAP_PAGES { state.used[first + k] = false; }
        }
        state.views.swap_remove(pos);
    }
}

fn heap_alloc(heap: u32, size: u32) -> u32 {
    let size = if size == 0 { 8 } else { (size + 7) & !7 };
    let mut bump = HEAP_BUMP.lock().unwrap_or_else(|e| e.into_inner());
    let mut a = HEAP_ARENA_BASE;
    while a < *bump {
        let hsize = abi::mem_u32(a);
        let magic = abi::mem_u32(a + 12);
        if magic == HDR_MAGIC && abi::mem_u32(a + 4) == 0 && hsize >= size {
            abi::mem_set_u32(a + 4, 1);
            abi::mem_set_u32(a + 8, heap);
            return a + HDR_SIZE;
        }
        if magic != HDR_MAGIC { break; }
        a = a.wrapping_add(HDR_SIZE + hsize);
    }
    if *bump + HDR_SIZE + size > HEAP_ARENA_END {
        eprintln!("kernel32: heap arena exhausted (bump={:08x} size={})", *bump, size);
        return 0;
    }
    let p = *bump + HDR_SIZE;
    abi::mem_set_u32(*bump, size);
    abi::mem_set_u32(*bump + 4, 1);
    abi::mem_set_u32(*bump + 8, heap);
    abi::mem_set_u32(*bump + 12, HDR_MAGIC);
    *bump += HDR_SIZE + size;
    abi::mem_zero(p, size as usize);
    if verbose() && p >= WATCH_LO && p < WATCH_HI {
        eprintln!("kernel32: HeapAlloc({}) -> {:08x}  [manager range]", size, p);
    }
    p
}

fn heap_free(ptr: u32) -> bool {
    if ptr < HEAP_ARENA_BASE + HDR_SIZE || ptr >= HEAP_ARENA_END { return false; }
    let h = ptr - HDR_SIZE;
    if abi::mem_u32(h + 12) != HDR_MAGIC { return false; }
    if verbose() && ptr >= WATCH_LO && ptr < WATCH_HI {
        eprintln!("kernel32: HeapFree({:08x}) [manager range]", ptr);
    }
    abi::mem_set_u32(h + 4, 0);
    true
}

fn heap_size_of(ptr: u32) -> u32 {
    if ptr < HEAP_ARENA_BASE + HDR_SIZE || ptr >= HEAP_ARENA_END { return 0; }
    let h = ptr - HDR_SIZE;
    if abi::mem_u32(h + 12) == HDR_MAGIC { abi::mem_u32(h) } else { 0 }
}

/* ------------------------------------------------------------- kernel32 */

pub(crate) fn k_exit_process() { std::process::exit(arg(0) as i32); }
pub(crate) fn k_terminate_process() { std::process::exit(0); }

pub(crate) fn k_get_startup_info_a() {
    let p = arg(0);
    if p == 0 { return; }
    abi::mem_zero(p, 68);
    abi::mem_set_u32(p, 68);
    abi::mem_set_u32(p + 44, 0);
    abi::mem_set_u32(p + 48, 0);
    abi::mem_set_u32(p + 60, 1);
    abi::mem_set_u16(p + 64, 1);
    ret(0);
}

pub(crate) fn k_get_command_line_a() { ret(0x0010_0000); }

pub(crate) fn k_get_environment_strings() {
    let p = 0x0011_0000u32;
    if abi::mem_u8(p) == 0 { abi::mem_write(p, b"PATH=.\0\0"); }
    ret(p);
}
pub(crate) fn k_get_environment_strings_a() { ret(0x0011_0000); }
pub(crate) fn k_get_environment_strings_w() { ret(0x0011_0000); }
pub(crate) fn k_free_environment_strings() { ret(1); }
pub(crate) fn k_free_environment_strings_w() { ret(1); }

pub(crate) fn k_get_module_handle_a() { ret(memory::pe_image_base()); }

pub(crate) fn k_get_module_file_name_a() {
    let _hmod = arg(0);
    let buf = arg(1);
    let size = arg(2);
    let name = b"C:\\otomedius\\otomedius.exe";
    let mut n = name.len() as u32;
    if size != 0 && n >= size { n = size - 1; }
    if buf != 0 && size != 0 { abi::mem_write(buf, &name[..n as usize]); abi::mem_set_u8(buf + n, 0); }
    ret(n);
}

pub(crate) fn k_load_library_a() {
    let name = text(&cstr(0));
    log(&format!("kernel32: LoadLibraryA({})", if name.is_empty() { "(null)" } else { &name }));
    ret(memory::pe_image_base());
}
pub(crate) fn k_free_library() { ret(1); }

pub(crate) fn k_get_proc_address() {
    let name_addr = arg(1);
    if name_addr < 0x1_0000 { ret(0); return; }
    let want = cstr(1);
    let base = memory::pe_image_base();
    let lfanew = abi::mem_u8(base + 0x3C) as u32
        | (abi::mem_u8(base + 0x3D) as u32) << 8
        | (abi::mem_u8(base + 0x3E) as u32) << 16
        | (abi::mem_u8(base + 0x3F) as u32) << 24;
    let exp = abi::mem_u32(base + lfanew + 24 + 96);
    if exp == 0 { ret(0); return; }
    let n_names = abi::mem_u32(base + exp + 24);
    let funcs = abi::mem_u32(base + exp + 28);
    let names = abi::mem_u32(base + exp + 32);
    let ords = abi::mem_u32(base + exp + 36);
    for i in 0..n_names {
        let nrva = abi::mem_u32(base + names + i * 4);
        let mut at = base + nrva;
        let mut j = 0usize;
        while j < want.len() && abi::mem_u8(at) == want[j] { at += 1; j += 1; }
        if j == want.len() && abi::mem_u8(at) == 0 {
            let ord = abi::mem_u16(base + ords + i * 2) as u32;
            let found = abi::mem_u32(base + funcs + ord * 4);
            ret(if found != 0 { base.wrapping_add(found) } else { 0 });
            return;
        }
    }
    ret(0);
}

pub(crate) fn k_get_current_process() { ret(0xFFFF_FFFF); }
pub(crate) fn k_get_current_process_id() { ret(1); }
pub(crate) fn k_get_current_thread_id() { ret(abi::thread_id()); }
pub(crate) fn k_get_current_thread() { ret(0xFFFF_FFFE); }
pub(crate) fn k_get_last_error() { ret(imports::win_last_error()); }
pub(crate) fn k_set_last_error() { imports::win_set_last_error(arg(0)); }

pub(crate) fn k_get_tick_count() { ret(abi::clock_ms() as u32); }

pub(crate) fn k_query_performance_counter() {
    let p = arg(0);
    let v = abi::clock_us();
    if p != 0 { abi::mem_set_u32(p, v as u32); abi::mem_set_u32(p + 4, (v >> 32) as u32); }
    ret(1);
}

pub(crate) fn k_get_system_time_as_file_time() {
    let p = arg(0);
    let t = abi::filetime();
    if p != 0 { abi::mem_set_u32(p, t as u32); abi::mem_set_u32(p + 4, (t >> 32) as u32); }
    ret(0);
}

pub(crate) fn k_get_time_zone_information() {
    let p = arg(0);
    if p != 0 {
        abi::mem_zero(p, 68);
        abi::mem_set_u32(p, 0);
        abi::mem_set_u32(p + 4, 0xFFFF_FFFF);
    }
    ret(0);
}

pub(crate) fn k_get_version_ex_a() {
    let p = arg(0);
    if p != 0 {
        let cb = abi::mem_u32(p);
        abi::mem_set_u32(p + 4, 5);
        abi::mem_set_u32(p + 8, 1);
        abi::mem_set_u32(p + 12, 2600);
        abi::mem_set_u32(p + 16, 2);
        abi::mem_set_u8(p + 20, 0);
        if cb >= 156 {
            abi::mem_zero(p + 148, 8);
            abi::mem_set_u16(p + 148, 3);
        }
    }
    ret(1);
}

pub(crate) fn k_get_system_info() {
    let p = arg(0);
    if p != 0 {
        abi::mem_zero(p, 36);
        for (off, value) in [
            (0, 0u32),
            (4, 4096),
            (8, 0x0001_0000),
            (12, 0x7FFE_FFFF),
            (16, 1),
            (20, 1),
            (24, 586),
            (28, 0x0001_0000),
            (32, 6),
        ] {
            abi::mem_set_u32(p + off, value);
        }
    }
    ret(0);
}

pub(crate) fn k_is_debugger_present() { ret(0); }
pub(crate) fn k_set_unhandled_exception_filter() { ret(0); }

pub(crate) fn k_unhandled_exception_filter() {
    let ep = arg(0);
    let er = if ep != 0 { abi::mem_u32(ep) } else { 0 };
    let ctx = if ep != 0 { abi::mem_u32(ep + 4) } else { 0 };
    let mut msg = format!("kernel32: unhandled exception (caller {:08x}", abi::cpu_esp());
    if er != 0 { msg.push_str(&format!(", code {:08x} at {:08x}", abi::mem_u32(er), abi::mem_u32(er + 12))); }
    if ctx != 0 {
        msg.push_str(&format!(", ctx eip {:08x} esp {:08x} ebp {:08x}",
                              abi::mem_u32(ctx + 0xB8), abi::mem_u32(ctx + 0xC4),
                              abi::mem_u32(ctx + 0xB4)));
    }
    msg.push_str(")\n  stack:");
    let esp = abi::cpu_esp();
    for i in 0..48u32 {
        let v = abi::mem_u32(esp + i * 4);
        if (0x401_000..0x54d_000).contains(&v) { msg.push_str(&format!(" [{}]{:08x}", i, v)); }
    }
    msg.push_str("\n  ebp chain:");
    let mut bp = abi::cpu_ebp();
    for _ in 0..24 {
        if bp <= 0x1_0000 || bp >= 0x7FFF_0000 { break; }
        msg.push_str(&format!(" {:08x}", abi::mem_u32(bp + 4)));
        let next = abi::mem_u32(bp);
        if next <= bp { break; }
        bp = next;
    }
    log(&msg);
    ret(1);
}

pub(crate) fn k_raise_exception() {
    eprintln!("kernel32: RaiseException(code={:08x}, flags={:08x}) - aborting", arg(0), arg(1));
    std::process::abort();
}
pub(crate) fn k_rtl_unwind() {
    eprintln!("kernel32: RtlUnwind is not supported yet");
    std::process::abort();
}

pub(crate) fn k_sleep() {
    thread::sleep(Duration::from_millis(arg(0) as u64));
}

pub(crate) fn k_output_debug_string_a() {
    let s = text(&cstr(0));
    if verbose() { eprint!("debug: {s}"); }
}

pub(crate) fn k_set_console_mode() { ret(1); }
pub(crate) fn k_get_console_mode() { ret(1); }
pub(crate) fn k_get_console_cp() { ret(932); }
pub(crate) fn k_get_console_output_cp() { ret(932); }
pub(crate) fn k_set_std_handle() { ret(1); }
pub(crate) fn k_get_std_handle() { ret(0xF000_0000u32.wrapping_add(arg(0))); }
pub(crate) fn k_set_handle_count() { ret(1); }
pub(crate) fn k_get_drive_type_a() { ret(3); }

pub(crate) fn k_get_full_path_name_a() {
    let name = cstr(0);
    let size = arg(1);
    let buf = arg(2);
    let file_part = arg(3);
    if name.is_empty() { ret(0); return; }
    let full_len = name.len() as u32;
    if buf == 0 || size <= full_len {
        if file_part != 0 { abi::mem_set_u32(file_part, 0); }
        ret(full_len + 1);
        return;
    }
    abi::mem_write(buf, &name);
    abi::mem_set_u8(buf + full_len, 0);
    if file_part != 0 {
        let base_off = name.iter().rposition(|&b| b == b'\\' || b == b'/').map(|i| i + 1).unwrap_or(0);
        abi::mem_set_u32(file_part, buf.wrapping_add(base_off as u32));
    }
    ret(full_len);
}

pub(crate) fn k_get_current_directory_a() {
    let size = arg(0);
    let buf = arg(1);
    let d = b"C:\\otomedius";
    let len = d.len() as u32;
    if buf == 0 || size <= len {
        ret(len + 1);
        return;
    }
    abi::mem_write(buf, d);
    abi::mem_set_u8(buf + len, 0);
    ret(len);
}

pub(crate) fn k_get_locale_info_a() {
    let which = arg(1);
    let buf = arg(2);
    let size = arg(3);
    let value: &[u8] = match which & 0xFFFF {
        0x0e => b"1",
        0x10 | 0x11 => b"932",
        0x0c => b"41",
        0x1001 => b"\x93\xfa\x96\x7b\x8c\xea",
        _ => b"1",
    };
    let n = value.len() as u32;
    if size != 0 {
        let copy = n.min(size - 1);
        if buf != 0 {
            abi::mem_write(buf, &value[..copy as usize]);
            abi::mem_set_u8(buf + copy, 0);
        }
    }
    ret(n + 1);
}

pub(crate) fn k_is_valid_code_page() { ret(1); }
pub(crate) fn k_get_oemcp() { ret(932); }
pub(crate) fn k_get_acp() { ret(932); }

pub(crate) fn k_get_cp_info() {
    let cp = arg(0);
    let p = arg(1);
    if p != 0 {
        abi::mem_zero(p, 20);
        let max_ch = if cp == 932 || cp == 0 { 2 } else { 1 };
        abi::mem_set_u32(p, max_ch);
        abi::mem_set_u8(p + 4, b'?');
        if max_ch == 2 {
            abi::mem_set_u8(p + 6, 0x81);
            abi::mem_set_u8(p + 7, 0x9f);
            abi::mem_set_u8(p + 8, 0xe0);
            abi::mem_set_u8(p + 9, 0xfc);
        }
    }
    ret(1);
}

fn codepage_name(cp: u32) -> &'static str {
    match cp {
        932 => "SHIFT-JIS",
        936 => "GBK",
        949 => "EUC-KR",
        950 => "BIG5",
        _ => "WINDOWS-1252",
    }
}

pub(crate) fn k_multi_byte_to_wide_char() {
    let cp = arg(0);
    let src = cstr(2);
    let mut srclen = arg(3) as i32;
    let dst = arg(4);
    let dstlen = arg(5) as i32;
    if src.is_empty() { return; }
    if srclen < 0 { srclen = src.len() as i32 + 1; }
    let len = srclen as usize;

    if cp == 65001 {
        let bytes = &src[..len.min(src.len())];
        let decoded = String::from_utf8_lossy(bytes);
        let mut n = 0i32;
        for ch in decoded.chars() {
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf) {
                if dst != 0 && n + 1 <= dstlen { abi::mem_set_u16(dst + n as u32 * 2, *unit); }
                n += 1;
            }
        }
        if dst != 0 && n < dstlen { abi::mem_set_u16(dst + n as u32 * 2, 0); }
        ret((n + 1) as u32);
        return;
    }
    // The original uses an 8192-byte scratch buffer when the caller only asks for the
    // size (dst == 0), so keep the same capacity here.
    let cap = if dst != 0 { dstlen.max(0) as usize * 2 } else { 8192 };
    let mut output = vec![0u8; cap];
    let written = abi::iconv(codepage_name(cp), "UTF-16LE", &src[..len.min(src.len())], &mut output);
    let n = written.max(0) as usize / 2;
    if dst != 0 && n < dstlen as usize {
        abi::mem_write(dst, &output[..n * 2]);
        abi::mem_set_u16(dst + n as u32 * 2, 0);
    } else if dst != 0 {
        abi::mem_write(dst, &output[..(dstlen as usize) * 2]);
    }
    ret((n + 1) as u32);
}

pub(crate) fn k_wide_char_to_multi_byte() {
    let cp = arg(0);
    let src_addr = arg(2);
    let mut srclen = arg(3) as i32;
    let dst = arg(4);
    let dstlen = arg(5) as i32;
    if src_addr == 0 { return; }
    if srclen < 0 {
        srclen = 0;
        while abi::mem_u16(src_addr + srclen as u32 * 2) != 0 { srclen += 1; }
        srclen += 1;
    }
    let units: Vec<u16> = (0..srclen.max(0) as u32)
        .map(|i| abi::mem_u16(src_addr + i * 2)).collect();

    if cp == 65001 {
        let mut n = 0i32;
        for (i, unit) in units.iter().enumerate() {
            if *unit == 0 {
                if dst != 0 && n < dstlen { abi::mem_set_u8(dst + n as u32, 0); }
                n += 1;
                break;
            }
            let ch = if (0xD800..0xDC00).contains(unit) && i + 1 < units.len() {
                let pair = 0x1_0000u32 + (((*unit as u32 - 0xD800) << 10) | (units[i + 1] as u32 - 0xDC00));
                char::from_u32(pair).unwrap_or('\u{fffd}')
            } else { char::from_u32(*unit as u32).unwrap_or('\u{fffd}') };
            let mut buf = [0u8; 4];
            for b in ch.encode_utf8(&mut buf).as_bytes() {
                if dst != 0 && n < dstlen { abi::mem_set_u8(dst + n as u32, *b); }
                n += 1;
            }
        }
        ret(n as u32);
        return;
    }
    let mut input = Vec::with_capacity(units.len() * 2);
    for unit in units { input.extend_from_slice(&unit.to_le_bytes()); }
    let cap = if dst != 0 { dstlen.max(0) as usize } else { 8192 };
    let mut output = vec![0u8; cap];
    let written = abi::iconv("UTF-16LE", codepage_name(cp), &input, &mut output);
    let written = written.max(0) as usize;
    if dst != 0 { abi::mem_write(dst, &output[..written]); }
    ret(written as u32);
}

pub(crate) fn k_lc_map_string_a() { ret(0); }
pub(crate) fn k_lc_map_string_w() { ret(0); }
pub(crate) fn k_get_string_type_a() { ret(1); }
pub(crate) fn k_get_string_type_w() { ret(1); }

pub(crate) fn k_compare_string_a() {
    let a = cstr(2);
    let b = cstr(4);
    let la = arg(3) as usize;
    let lb = arg(5) as usize;
    if a.is_empty() || b.is_empty() { ret(0); return; }
    let n = la.min(lb);
    let mut result = match a[..n.min(a.len())].cmp(&b[..n.min(b.len())]) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    if result == 0 { result = la as i32 - lb as i32; }
    ret(if result < 0 { 1 } else if result > 0 { 3 } else { 2 });
}

pub(crate) fn k_compare_string_w() { ret(2); }

pub(crate) fn k_mul_div() {
    let a = arg(0) as i32 as i64;
    let b = arg(1) as i32 as i64;
    let c = arg(2) as i32 as i64;
    let r = if c != 0 { a * b / c } else { -1 };
    ret(r as u32);
}

/* ------------------------------------------------------------- filesystem */

pub(crate) fn k_create_file_a() {
    let name = cstr(0);
    let access = arg(1);
    let disposition = arg(4);
    if name.is_empty() {
        imports::win_set_last_error(87);
        ret(INVALID_HANDLE);
        return;
    }
    let Some(host) = host_path_bytes(&name) else {
        ret(INVALID_HANDLE);
        return;
    };
    let wants_write = access & 0x4000_0000 != 0;
    let mut opts = OpenOptions::new();
    match disposition {
        1 => { opts.create_new(true).read(true).write(true); }
        2 | 5 => { opts.create(true).truncate(true).read(true).write(true); }
        3 => { opts.read(true).write(wants_write); }
        4 => {
            if wants_write {
                opts.create(true).read(true).write(true);
            } else {
                opts.read(true);
            }
        }
        _ => { opts.read(true).write(wants_write); }
    }
    let mut last_error = None;
    let opened = match opts.open(&host) {
        Ok(f) => Some(f),
        Err(e) => {
            let kind = e.kind();
            last_error = Some(e);
            if kind == std::io::ErrorKind::NotFound && disposition == 4 && !wants_write {
                OpenOptions::new().create(true).read(true).write(true).open(&host).ok()
            } else if kind == std::io::ErrorKind::NotFound
                && disposition == 3
                && !wants_write
            {
                open_shipped_ini(&host)
            } else { None }
        }
    };
    match opened {
        Some(f) => {
            log(&format!("kernel32: CreateFileA({}) -> host {}", text(&name), host.display()));
            ret(handle_new(Kind::File(f)));
        }
        None => {
            let not_found = last_error.map(|e| e.kind() == std::io::ErrorKind::NotFound).unwrap_or(false);
            log(&format!("kernel32: CreateFileA({}) failed", text(&name)));
            imports::win_set_last_error(if not_found { 2 } else { 5 });
            ret(INVALID_HANDLE);
        }
    }
}

fn guest_range(addr: u32, len: u32) -> bool {
    addr.checked_add(len).is_some()
}

pub(crate) fn k_read_file() {
    let h = arg(0);
    let buf = arg(1);
    let n = arg(2);
    let readp = arg(3);
    let ok = with_handle(h, |hd| match &hd.kind {
        Kind::File(f) if guest_range(buf, n) => {
            let mut slice = abi::guest_mut_slice(buf, n as usize);
            let got = (&*f).read(&mut slice).unwrap_or(0);
            if readp != 0 { abi::mem_set_u32(readp, got as u32); }
            if verbose() { eprintln!("kernel32: ReadFile -> {}", got); }
            true
        }
        _ => false,
    });
    if ok != Some(true) { imports::win_set_last_error(6); ret(0); } else { ret(1); }
}

pub(crate) fn k_write_file() {
    let h = arg(0);
    let buf = arg(1);
    let n = arg(2);
    let writep = arg(3);
    let ok = with_handle(h, |hd| match &hd.kind {
        Kind::File(f) if guest_range(buf, n) => {
            let slice = abi::guest_slice(buf, n as usize);
            let wrote = (&*f).write(slice).unwrap_or(0);
            if writep != 0 { abi::mem_set_u32(writep, wrote as u32); }
            true
        }
        _ => false,
    });
    if ok != Some(true) { imports::win_set_last_error(6); ret(0); } else { ret(1); }
}

pub(crate) fn k_set_file_pointer() {
    let h = arg(0);
    let lo = arg(1) as i32 as i64;
    let hip = arg(2);
    let method = arg(3);
    let off = if hip != 0 { lo | ((abi::mem_u32(hip) as i64) << 32) } else { lo };
    let result = with_handle(h, |hd| match &hd.kind {
        Kind::File(f) => {
            let from = match method { 0 => SeekFrom::Start(off as u64), 1 => SeekFrom::Current(off), _ => SeekFrom::End(off) };
            (&*f).seek(from).ok().map(|p| p as u32)
        }
        _ => None,
    });
    ret(result.flatten().unwrap_or(INVALID_HANDLE));
}

pub(crate) fn k_get_file_size() {
    let h = arg(0);
    let hi = arg(1);
    let size = with_handle(h, |hd| match &hd.kind {
        Kind::File(f) => f.metadata().ok().map(|m| m.len() as u32),
        _ => None,
    });
    match size.flatten() {
        Some(n) => { if hi != 0 { abi::mem_set_u32(hi, 0); } ret(n); }
        None => ret(INVALID_HANDLE),
    }
}

pub(crate) fn k_close_handle() {
    let h = arg(0);
    let Some(i) = handle_index(h) else { ret(1); return; };
    let mut list = handles().lock().unwrap_or_else(|e| e.into_inner());
    match list[i].as_ref().map(|hd| &hd.kind) {
        // Thread handles are kept as zombies: the game polls them after CloseHandle.
        Some(Kind::Thread(_)) => {}
        _ => list[i] = None,
    }
    ret(1);
}

pub(crate) fn k_get_file_type() {
    let is_file = with_handle(arg(0), |hd| matches!(hd.kind, Kind::File(_))).unwrap_or(false);
    ret(if is_file { 1 } else { 0 });
}

pub(crate) fn k_get_file_attributes_a() {
    let name = cstr(0);
    let Some(host) = host_path_bytes(&name) else { imports::win_set_last_error(2); ret(INVALID_HANDLE); return; };
    match std::fs::metadata(&host) {
        Ok(m) if m.is_dir() => ret(0x10),
        Ok(_) => {
            let lower = name.to_ascii_lowercase();
            ret(if lower.ends_with(b".dll") || lower.ends_with(b".exe") { 0x20 } else { 0x80 });
        }
        Err(_) => { imports::win_set_last_error(2); ret(INVALID_HANDLE); }
    }
}

pub(crate) fn k_set_file_attributes_a() { ret(1); }

pub(crate) fn k_delete_file_a() {
    let name = cstr(0);
    let ok = host_path_bytes(&name).map(|p| std::fs::remove_file(p).is_ok()).unwrap_or(false);
    ret(u32::from(ok));
}

pub(crate) fn k_create_directory_a() {
    let name = cstr(0);
    let ok = host_path_bytes(&name).map(|p| {
        match std::fs::create_dir(&p) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::AlreadyExists,
        }
    }).unwrap_or(false);
    ret(u32::from(ok));
}

pub(crate) fn k_remove_directory_a() {
    let name = cstr(0);
    let ok = host_path_bytes(&name).map(|p| std::fs::remove_dir(p).is_ok()).unwrap_or(false);
    ret(u32::from(ok));
}

pub(crate) fn k_move_file_a() {
    let a = cstr(0);
    let b = cstr(1);
    let ok = match (host_path_bytes(&a), host_path_bytes(&b)) {
        (Some(x), Some(y)) => std::fs::rename(x, y).is_ok(),
        _ => false,
    };
    ret(u32::from(ok));
}

pub(crate) fn k_set_end_of_file() {
    let ok = with_handle(arg(0), |hd| match &hd.kind {
        Kind::File(f) => {
            let cur = (&*f).stream_position().unwrap_or(0);
            f.set_len(cur).is_ok()
        }
        _ => true,
    });
    ret(u32::from(ok.unwrap_or(true)));
}

pub(crate) fn k_flush_file_buffers() { ret(1); }
pub(crate) fn k_get_overlapped_result() { ret(1); }

pub(crate) fn k_create_file_mapping_a() {
    let h = arg(0);
    let mut size = arg(4);
    let file = with_handle(h, |hd| match &hd.kind {
        Kind::File(f) => {
            if size == 0 { size = f.metadata().map(|m| m.len() as u32).unwrap_or(0); }
            f.try_clone().ok()
        }
        _ => None,
    }).flatten();
    ret(handle_new(Kind::Mapping { file, size }));
}

pub(crate) fn k_map_view_of_file() {
    let h = arg(0);
    let size = arg(4);
    let (file, hsize) = with_handle(h, |hd| match &hd.kind {
        Kind::Mapping { file, size } => (file.as_ref().and_then(|f| f.try_clone().ok()), *size),
        _ => (None, 0),
    }).unwrap_or((None, 0));
    if with_handle(h, |_| true) != Some(true) {
        imports::win_set_last_error(6);
        ret(0);
        return;
    }
    let want = if size != 0 { size } else { hsize };
    let base = map_arena_alloc(want);
    if base == 0 { imports::win_set_last_error(8); ret(0); return; }
    if let Some(f) = file {
        if want != 0 {
            // pread semantics: do not disturb the shared file offset that
            // ReadFile/SetFilePointer on the original handle rely on.
            let mut slice = abi::guest_mut_slice(base, want as usize);
            let offset = ((arg(2) as u64) << 32) | (arg(3) as u64);
            let _ = f.read_at(&mut slice, offset);
        }
    }
    log(&format!("kernel32: MapViewOfFile({} bytes) -> {:08x}", want, base));
    ret(base);
}

pub(crate) fn k_unmap_view_of_file() {
    let base = arg(0);
    if (MAP_ARENA_BASE..MAP_ARENA_END).contains(&base) { map_arena_free(base); }
    ret(1);
}

/* ------------------------------------------------------------- memory */

pub(crate) fn k_get_process_heap() { ret(0x00F0_0000); }

pub(crate) fn k_heap_create() {
    static NEXT: Mutex<u32> = Mutex::new(0x00F0_0000);
    let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    if *next == 0 { *next = 0x00F0_0000; }
    *next = next.wrapping_add(0x1_0000);
    ret(*next);
}

pub(crate) fn k_heap_destroy() { ret(1); }

pub(crate) fn k_heap_alloc() {
    let heap = arg(0);
    let flags = arg(1);
    let size = arg(2);
    let p = heap_alloc(heap, size);
    if flags & 8 != 0 && p != 0 { abi::mem_zero(p, size as usize); }
    if p == 0 { eprintln!("kernel32: HeapAlloc({}) failed (heap {:08x})", size, heap); }
    ret(p);
}

pub(crate) fn k_heap_free() { ret(u32::from(heap_free(arg(2)))); }
pub(crate) fn k_heap_size() { ret(heap_size_of(arg(2))); }

pub(crate) fn k_heap_re_alloc() {
    let heap = arg(0);
    let ptr = arg(2);
    let size = arg(3);
    let old = heap_size_of(ptr);
    let p = heap_alloc(heap, size);
    if p != 0 {
        let n = old.min(size);
        let bytes = abi::guest_slice(ptr, n as usize).to_vec();
        abi::mem_write(p, &bytes);
        heap_free(ptr);
    }
    ret(p);
}

pub(crate) fn k_virtual_alloc() {
    let wanted = arg(0);
    let mut size = arg(1);
    let ty = arg(2);
    size = (size.saturating_add(4095)) & !4095;
    if size == 0 { size = 4096; }
    let mut addr = wanted;
    if addr == 0 {
        let mut b = PAGE_BUMP.lock().unwrap_or_else(|e| e.into_inner());
        addr = *b;
        *b = b.wrapping_add(size);
    } else {
        addr &= !4095;
    }
    if addr >= 0x6000_0000 || !guest_range(addr, size) { ret(0); return; }
    abi::mem_zero(addr, size as usize);
    log(&format!("kernel32: VirtualAlloc(addr={:08x} size={} type={:x}) -> {:08x}",
                 wanted, size, ty, addr));
    ret(addr);
}

pub(crate) fn k_virtual_free() { ret(1); }
pub(crate) fn k_virtual_protect() { ret(1); }
pub(crate) fn k_virtual_query() { ret(0); }

/* ---------------------------------------------------------- interlocked */

static INTERLOCK: Mutex<()> = Mutex::new(());

pub(crate) fn k_interlocked_increment() {
    let _g = INTERLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let p = arg(0);
    let v = abi::mem_u32(p).wrapping_add(1);
    abi::mem_set_u32(p, v);
    ret(v);
}
pub(crate) fn k_interlocked_decrement() {
    let _g = INTERLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let p = arg(0);
    let v = abi::mem_u32(p).wrapping_sub(1);
    abi::mem_set_u32(p, v);
    ret(v);
}
pub(crate) fn k_interlocked_exchange() {
    let _g = INTERLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let p = arg(0);
    let v = arg(1);
    let old = abi::mem_u32(p);
    abi::mem_set_u32(p, v);
    ret(old);
}

/* ------------------------------------------------------ critical sections */

struct RecursiveLock {
    state: Mutex<(Option<std::thread::ThreadId>, usize)>,
    cv: Condvar,
}

impl RecursiveLock {
    fn new() -> Self {
        Self { state: Mutex::new((None, 0)), cv: Condvar::new() }
    }
    fn lock(&self) {
        let me = thread::current().id();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while let Some(owner) = state.0 {
            if owner == me { state.1 += 1; return; }
            state = self.cv.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        state.0 = Some(me);
        state.1 = 1;
    }
    fn unlock(&self) {
        let me = thread::current().id();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.0 == Some(me) && state.1 > 0 {
            state.1 -= 1;
            if state.1 == 0 { state.0 = None; self.cv.notify_all(); }
        }
    }
}

static CS: OnceLock<Vec<RecursiveLock>> = OnceLock::new();
static CS_USED: OnceLock<Mutex<Vec<bool>>> = OnceLock::new();

fn cs_locks() -> &'static Vec<RecursiveLock> {
    CS.get_or_init(|| (0..MAX_CS).map(|_| RecursiveLock::new()).collect())
}
fn cs_used() -> &'static Mutex<Vec<bool>> {
    CS_USED.get_or_init(|| Mutex::new(vec![false; MAX_CS]))
}

fn cs_index(p: u32, create: bool) -> Option<usize> {
    let marker = abi::mem_u32(p);
    let used = cs_used().lock().unwrap_or_else(|e| e.into_inner());
    for i in 0..MAX_CS {
        if used[i] && marker != 0 && marker == i as u32 + 1 { return Some(i); }
    }
    if !create { return None; }
    for i in 0..MAX_CS {
        if !used[i] {
            drop(used);
            abi::mem_set_u32(p, i as u32 + 1);
            cs_used().lock().unwrap_or_else(|e| e.into_inner())[i] = true;
            return Some(i);
        }
    }
    None
}

pub(crate) fn k_initialize_critical_section() { let _ = cs_index(arg(0), true); }

pub(crate) fn k_enter_critical_section() {
    let p = arg(0);
    if let Some(i) = cs_index(p, true) {
        let _guard = cs_locks()[i].lock();
    }
}
pub(crate) fn k_leave_critical_section() {
    // The lock guard is released when the guest calls LeaveCriticalSection;
    // ReentrantLock counts owners, so we release one level here.
    if let Some(i) = cs_index(arg(0), false) { cs_locks()[i].unlock(); }
}
pub(crate) fn k_delete_critical_section() {
    if let Some(i) = cs_index(arg(0), false) {
        cs_used().lock().unwrap_or_else(|e| e.into_inner())[i] = false;
    }
}

/* ------------------------------------------------------------- sync objects */

pub(crate) fn k_create_event_a() {
    let manual = arg(1) != 0;
    let init = arg(2) != 0;
    let event = Arc::new((Mutex::new(init), Condvar::new()));
    ret(handle_new(Kind::Event(event, manual)));
}
pub(crate) fn k_set_event() {
    let _ = with_handle(arg(0), |hd| if let Kind::Event(e, _) = &hd.kind {
        let (flag, cv) = &**e;
        *flag.lock().unwrap_or_else(|x| x.into_inner()) = true;
        cv.notify_all();
    });
    ret(1);
}
pub(crate) fn k_reset_event() {
    let _ = with_handle(arg(0), |hd| if let Kind::Event(e, _) = &hd.kind {
        *e.0.lock().unwrap_or_else(|x| x.into_inner()) = false;
    });
    ret(1);
}
pub(crate) fn k_create_semaphore_a() {
    let init = arg(1) as i32;
    let max = (arg(2) as i32).max(1);
    let sem = Arc::new((Mutex::new(init), Condvar::new()));
    ret(handle_new(Kind::Sem(sem, max)));
}
pub(crate) fn k_release_semaphore() {
    let h = arg(0);
    let add = arg(1) as i32;
    let prev = arg(2);
    let ok = with_handle(h, |hd| {
        if let Kind::Sem(sem, max) = &hd.kind {
            let (cnt, cv) = &**sem;
            let mut g = cnt.lock().unwrap_or_else(|x| x.into_inner());
            if prev != 0 { abi::mem_set_u32(prev, *g as u32); }
            if add > 0 && *g + add <= *max {
                *g += add;
                cv.notify_all();
                true
            } else {
                false
            }
        } else {
            false
        }
    }).unwrap_or(false);
    ret(u32::from(ok));
}

#[derive(Clone)]
enum WaitTarget {
    Thread(Arc<AtomicBool>),
    Event(Arc<(Mutex<bool>, Condvar)>, bool),
    Sem(Arc<(Mutex<i32>, Condvar)>),
}

fn wait_target_of(h: u32) -> Option<WaitTarget> {
    with_handle(h, |hd| match &hd.kind {
        Kind::Thread(done) => Some(WaitTarget::Thread(done.clone())),
        Kind::Event(ev, manual) => Some(WaitTarget::Event(ev.clone(), *manual)),
        Kind::Sem(sem, _) => Some(WaitTarget::Sem(sem.clone())),
        _ => None,
    }).flatten()
}

fn wait_one(target: &WaitTarget, ms: u32) -> u32 {
    match target {
        WaitTarget::Thread(done) => {
            if done.load(Ordering::Acquire) { return 0; }
            if ms == 0 { return 258; }
            if ms == 0xFFFF_FFFF {
                while !done.load(Ordering::Acquire) { thread::sleep(Duration::from_micros(200)); }
                return 0;
            }
            let deadline = Instant::now() + Duration::from_millis(ms as u64);
            while !done.load(Ordering::Acquire) {
                if Instant::now() >= deadline { return 258; }
                thread::sleep(Duration::from_millis(1));
            }
            0
        }
        WaitTarget::Event(ev, manual) => {
            let (flag, cv) = &**ev;
            let mut g = flag.lock().unwrap_or_else(|x| x.into_inner());
            if !*g {
                if ms == 0 { return 258; }
                if ms == 0xFFFF_FFFF {
                    while !*g {
                        g = cv.wait(g).unwrap_or_else(|x| x.into_inner());
                    }
                } else {
                    let deadline = Instant::now() + Duration::from_millis(ms as u64);
                    while !*g {
                        let Some(rem) = deadline.checked_duration_since(Instant::now()) else { return 258; };
                        let (ng, res) = cv.wait_timeout(g, rem).unwrap_or_else(|x| x.into_inner());
                        g = ng;
                        if res.timed_out() && !*g { return 258; }
                    }
                }
            }
            if !*manual { *g = false; }
            0
        }
        WaitTarget::Sem(sem) => {
            let (cnt, cv) = &**sem;
            let mut g = cnt.lock().unwrap_or_else(|x| x.into_inner());
            if *g <= 0 {
                if ms == 0 { return 258; }
                if ms == 0xFFFF_FFFF {
                    while *g <= 0 {
                        g = cv.wait(g).unwrap_or_else(|x| x.into_inner());
                    }
                } else {
                    let deadline = Instant::now() + Duration::from_millis(ms as u64);
                    while *g <= 0 {
                        let Some(rem) = deadline.checked_duration_since(Instant::now()) else { return 258; };
                        let (ng, res) = cv.wait_timeout(g, rem).unwrap_or_else(|x| x.into_inner());
                        g = ng;
                        if res.timed_out() && *g <= 0 { return 258; }
                    }
                }
            }
            *g -= 1;
            0
        }
    }
}

pub(crate) fn k_wait_for_single_object() {
    let h = arg(0);
    let ms = arg(1);
    let Some(target) = wait_target_of(h) else { ret(INVALID_HANDLE); return; };
    ret(wait_one(&target, ms));
}

pub(crate) fn k_wait_for_multiple_objects() {
    let count = arg(0);
    let arr = arg(1);
    let wait_all = arg(2) != 0;
    let ms = arg(3);
    if count == 0 || arr == 0 {
        if ms != 0xFFFF_FFFF && ms != 0 { thread::sleep(Duration::from_millis(ms as u64)); }
        ret(258);
        return;
    }
    let mut targets = Vec::with_capacity((count as usize).min(64));
    for i in 0..count.min(64) {
        let h = abi::mem_u32(arr.wrapping_add(i * 4));
        let Some(t) = wait_target_of(h) else { ret(INVALID_HANDLE); return; };
        targets.push(t);
    }
    if wait_all {
        let deadline = if ms == 0xFFFF_FFFF { None } else { Some(Instant::now() + Duration::from_millis(ms as u64)) };
        for t in &targets {
            let rem = match deadline {
                None => 0xFFFF_FFFF,
                Some(dl) => dl.saturating_duration_since(Instant::now()).as_millis() as u32,
            };
            let rc = wait_one(t, rem);
            if rc != 0 { ret(rc); return; }
        }
        ret(0);
        return;
    }
    let deadline = if ms == 0xFFFF_FFFF { None } else { Some(Instant::now() + Duration::from_millis(ms as u64)) };
    loop {
        for (i, t) in targets.iter().enumerate() {
            if wait_one(t, 0) == 0 {
                ret(i as u32);
                return;
            }
        }
        if ms == 0 { ret(258); return; }
        if let Some(dl) = deadline {
            if Instant::now() >= dl { ret(258); return; }
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/* --------------------------------------------------------------- threads */

static THREAD_SLOTS: AtomicU32 = AtomicU32::new(0);
static THREAD_IDS: AtomicU32 = AtomicU32::new(1);

pub(crate) fn k_create_thread() {
    let start = arg(2);
    let param = arg(3);
    let idp = arg(5);
    let slot = THREAD_SLOTS.fetch_add(1, Ordering::Relaxed).min(60);
    let stack_top = THREAD_ARENA_BASE + (slot + 1) * THREAD_STACK_SIZE;
    let teb = THREAD_TEB_BASE + slot * 0x2000;
    let done = Arc::new(AtomicBool::new(false));
    let task_done = done.clone();
    let nothreads = std::env::var_os("OTOMEDIUS_NOTHREDS").is_some();
    if !nothreads {
        let id = THREAD_IDS.fetch_add(1, Ordering::Relaxed);
        if idp != 0 { abi::mem_set_u32(idp, id); }
        thread::spawn(move || {
            abi::thread_begin(start, param, stack_top, teb);
            task_done.store(true, Ordering::Release);
        });
    } else {
        if idp != 0 { abi::mem_set_u32(idp, 0); }
    }
    ret(handle_new(Kind::Thread(done)));
}

pub(crate) fn k_resume_thread() { ret(1); }
pub(crate) fn k_set_thread_priority() { ret(1); }
pub(crate) fn k_get_thread_priority() { ret(0); }
pub(crate) fn k_exit_thread() { abi::thread_exit(); }

pub(crate) fn k_duplicate_handle() {
    let src = arg(1);
    let target = arg(3);
    let cloned = with_handle(src, |hd| match &hd.kind {
        Kind::Unknown => Some(Kind::Unknown),
        Kind::File(f) => f.try_clone().ok().map(Kind::File),
        Kind::Event(ev, manual) => Some(Kind::Event(ev.clone(), *manual)),
        Kind::Sem(sem, max) => Some(Kind::Sem(sem.clone(), *max)),
        Kind::Thread(done) => Some(Kind::Thread(done.clone())),
        Kind::Mapping { file, size } => Some(Kind::Mapping {
            file: file.as_ref().and_then(|f| f.try_clone().ok()),
            size: *size,
        }),
    }).flatten().unwrap_or(Kind::Unknown);
    let dup = handle_new(cloned);
    if target != 0 { abi::mem_set_u32(target, dup); }
    ret(u32::from(dup != 0));
}

/* ------------------------------------------------------------------ TLS */

static TLS_USED: OnceLock<Mutex<[bool; TLS_SLOTS]>> = OnceLock::new();

fn tls_used() -> &'static Mutex<[bool; TLS_SLOTS]> {
    TLS_USED.get_or_init(|| Mutex::new([false; TLS_SLOTS]))
}

pub(crate) fn k_tls_alloc() {
    let mut used = tls_used().lock().unwrap_or_else(|e| e.into_inner());
    for (i, slot) in used.iter_mut().enumerate() {
        if !*slot { *slot = true; ret(i as u32); return; }
    }
    ret(INVALID_HANDLE);
}
pub(crate) fn k_tls_free() {
    let i = arg(0) as usize;
    if i < TLS_SLOTS { tls_used().lock().unwrap_or_else(|e| e.into_inner())[i] = false; }
    ret(1);
}
pub(crate) fn k_tls_set_value() { abi::tls_set(arg(0), arg(1)); ret(1); }
pub(crate) fn k_tls_get_value() { ret(abi::tls_get(arg(0))); }

pub(crate) fn k_set_environment_variable_a() { ret(1); }
pub(crate) fn k_set_thread_priority_impl() { ret(1); }
