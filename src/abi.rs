//! Thin, documented compatibility layer to the C runtime.
//!
//! Everything `unsafe` in the Rust port lives here.  The C side exports a
//! handful of helpers from `tools/legacy_c/rust_abi.c`; game modules call the
//! safe wrappers below and never touch raw pointers themselves.
//!
//! The emulated address space is a reserved 4 GiB mapping whose base pointer is
//! `MEM`.  Guest addresses come from the original executable, so every access
//! is inherently unchecked; the wrappers name that fact and keep it in one
//! place.  A future Rust runtime will replace this bridge with a `GuestMem`
//! type that performs the same bounds-checked conversions.

use std::ffi::{CStr, CString, c_char};
use std::ptr;

/// C `import_def_t`, used by the static user32 import table below.
#[repr(C)]
pub struct ImportDef {
    pub dll: *const c_char,
    pub name: *const c_char,
    pub func: Option<unsafe extern "C" fn()>,
    pub nargs: i32,
}

// SAFETY: the table is immutable after static initialisation; its pointers
// point to string literals and to exported functions.
unsafe impl Sync for ImportDef {}

unsafe extern "C" {
    #[link_name = "k32_imports"]
    static K32_IMPORTS: ImportDef;
    #[link_name = "gdi32_imports"]
    static GDI32_IMPORTS: ImportDef;
    #[link_name = "ole_imports"]
    static OLE_IMPORTS: ImportDef;
    #[link_name = "winmm_imports"]
    static WINMM_IMPORTS: ImportDef;
    #[link_name = "imm32_imports"]
    static IMM32_IMPORTS: ImportDef;
    #[link_name = "d3d9_imports"]
    static D3D9_IMPORTS: ImportDef;
    #[link_name = "d3dx9_imports"]
    static D3DX9_IMPORTS: ImportDef;
    #[link_name = "dsound_imports"]
    static DSOUND_IMPORTS: ImportDef;
    #[link_name = "avs_imports"]
    static AVS_IMPORTS: ImportDef;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct PadState {
    pub coin: i32, pub start: i32, pub up: i32, pub down: i32,
    pub left: i32, pub right: i32,
    pub b1: i32, pub b2: i32, pub b3: i32, pub b4: i32,
    pub test: i32, pub service: i32, pub coinmech: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct TouchState {
    pub x: f32, pub y: f32, pub pressed: i32, pub pressure: i32,
}

pub struct FoundImport {
    pub func: Option<unsafe extern "C" fn()>,
    pub nargs: i32,
    pub name: &'static str,
}

/// Search the C import tables (everything except user32, which lives in Rust).
pub fn find_c_import(dll: &str, name: &str) -> Option<FoundImport> {
    // SAFETY: the tables are static arrays terminated by a NULL `dll` field.
    unsafe {
        for table in [
            &K32_IMPORTS as *const ImportDef, &GDI32_IMPORTS as *const ImportDef,
            &OLE_IMPORTS as *const ImportDef, &WINMM_IMPORTS as *const ImportDef,
            &IMM32_IMPORTS as *const ImportDef, &D3D9_IMPORTS as *const ImportDef,
            &D3DX9_IMPORTS as *const ImportDef, &DSOUND_IMPORTS as *const ImportDef,
            &AVS_IMPORTS as *const ImportDef,
        ] {
            let mut entry = table;
            while !(*entry).dll.is_null() {
                let e = &*entry;
                let e_dll = CStr::from_ptr(e.dll).to_str().unwrap_or("");
                let e_name = CStr::from_ptr(e.name).to_str().unwrap_or("");
                if e_dll.eq_ignore_ascii_case(dll) && e_name == name {
                    return Some(FoundImport {
                        func: e.func,
                        nargs: e.nargs,
                        name: e_name,
                    });
                }
                entry = entry.add(1);
            }
        }
    }
    None
}

unsafe extern "C" {
    fn oto_arg32(i: i32) -> u32;
    fn oto_ret32(v: u32);
    fn oto_mem() -> *mut u8;
    fn oto_game_dir() -> *const c_char;
    fn oto_log_line(msg: *const c_char);
    fn oto_reserve_mem() -> *mut u8;
    fn oto_cpu_set_teb(v: u32);
    fn oto_cpu_set_stack(v: u32);
    fn oto_cpu_esp() -> u32;
    fn oto_cpu_set_esp(v: u32);
    fn oto_cpu_eax() -> u32;
    fn oto_guest_push(v: u32);
    fn x86_dispatch(addr: u32);
    fn x86_run();
    fn platform_wait();
    #[link_name = "x86_bad_target"]
    fn oto_bad_target(addr: u32);
    #[link_name = "x86_trace_dump"]
    fn oto_trace_dump();
    fn oto_note_import(name: *const c_char);
    fn oto_clear_import();
    fn oto_cpu_eip() -> u32;
    fn oto_cpu_set_eip(v: u32);
    fn oto_cpu_teb() -> u32;
    fn oto_com_method_name(thunk: u32) -> *const c_char;
    fn oto_emu_alloc(size: u32) -> u32;
    fn oto_read_pad(out: *mut PadState);
    fn oto_read_touch(out: *mut TouchState);
    #[link_name = "bind_imports"]
    fn oto_bind_imports(base: u32) -> i32;
    static mut MEM: *mut u8;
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

pub fn mem_u16(addr: u32) -> u16 {
    // SAFETY: two bytes inside the resident guest mapping.
    unsafe { ptr::read_unaligned(oto_mem().add(addr as usize) as *const u16) }
}

pub fn mem_u32(addr: u32) -> u32 {
    // SAFETY: four bytes inside the resident guest mapping; unaligned reads are
    // allowed on x86-64.
    unsafe { ptr::read_unaligned(oto_mem().add(addr as usize) as *const u32) }
}

pub fn mem_set_u8(addr: u32, value: u8) {
    // SAFETY: one byte inside the resident guest mapping.
    unsafe { ptr::write_unaligned(oto_mem().add(addr as usize) as *mut u8, value) }
}

pub fn mem_set_u16(addr: u32, value: u16) {
    // SAFETY: two bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(oto_mem().add(addr as usize) as *mut u16, value) }
}

pub fn mem_set_u32(addr: u32, value: u32) {
    // SAFETY: four bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(oto_mem().add(addr as usize) as *mut u32, value) }
}

pub fn mem_set_f32(addr: u32, value: f32) {
    // SAFETY: four bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(oto_mem().add(addr as usize) as *mut f32, value) }
}

/// Game directory (`win_game_dir()`), valid for the lifetime of the process.
pub fn game_dir() -> &'static str {
    // SAFETY: the C runtime returns a pointer to a static/owning buffer.
    unsafe { CStr::from_ptr(oto_game_dir()) }
        .to_str()
        .unwrap_or(".")
}

/// Reserve the flat 4 GiB guest address space (C `mmap` bridge).
pub fn reserve_mem() -> Option<*mut u8> {
    // SAFETY: the C side maps anonymous memory and never frees it.
    let ptr = unsafe { oto_reserve_mem() };
    if ptr as usize == usize::MAX {
        None
    } else {
        Some(ptr)
    }
}

/// Install the reserved mapping as the guest memory base.
///
/// Install the reserved mapping as the guest memory base. The pointer must
/// come from `reserve_mem()`; the bridge owns that invariant.
pub fn set_mem(ptr: *mut u8) {
    // SAFETY: the caller obtained `ptr` from `reserve_mem()`.
    unsafe { MEM = ptr }
}

pub fn cpu_set_teb(v: u32) {
    // SAFETY: a live emulated CPU always exists inside the game loop.
    unsafe { oto_cpu_set_teb(v) }
}

pub fn cpu_set_stack(v: u32) {
    // SAFETY: see `cpu_set_teb`.
    unsafe { oto_cpu_set_stack(v) }
}

pub fn cpu_esp() -> u32 {
    // SAFETY: a live emulated CPU always exists during a native import call.
    unsafe { oto_cpu_esp() }
}

pub fn cpu_set_esp(v: u32) {
    // SAFETY: see `cpu_esp`.
    unsafe { oto_cpu_set_esp(v) }
}

pub fn cpu_eax() -> u32 {
    // SAFETY: see `cpu_esp`.
    unsafe { oto_cpu_eax() }
}

pub const X86_RET_SENTINEL: u32 = 0xffff_fff1;

pub fn guest_push(v: u32) {
    // SAFETY: the dispatcher owns the guest stack frame.
    unsafe { oto_guest_push(v) }
}

pub fn dispatch(addr: u32) {
    // SAFETY: `addr` is a game code address resolved by the dispatcher.
    unsafe { x86_dispatch(addr) }
}

pub fn run_cpu() {
    // SAFETY: called only from a native import while the CPU is active.
    unsafe { x86_run() }
}

pub fn bad_target(addr: u32) {
    // SAFETY: only reports an invalid dispatcher address.
    unsafe { oto_bad_target(addr) }
}

pub fn trace_dump() {
    // SAFETY: diagnostic only.
    unsafe { oto_trace_dump() }
}

pub fn call_thunk(func: Option<unsafe extern "C" fn()>) {
    // SAFETY: the pointer came from a registered native import.
    if let Some(f) = func {
        unsafe { f() }
    }
}

pub fn note_import(name: &CStr) {
    // SAFETY: `name` outlives the call (it is owned by the thunk table).
    unsafe { oto_note_import(name.as_ptr()) }
}

pub fn clear_import() {
    // SAFETY: clears a TLS diagnostic pointer.
    unsafe { oto_clear_import() }
}

pub fn cpu_eip() -> u32 {
    // SAFETY: a live emulated CPU exists during import dispatch.
    unsafe { oto_cpu_eip() }
}

pub fn cpu_set_eip(v: u32) {
    // SAFETY: see `cpu_eip`.
    unsafe { oto_cpu_set_eip(v) }
}

pub fn cpu_teb() -> u32 {
    // SAFETY: see `cpu_eip`.
    unsafe { oto_cpu_teb() }
}

pub fn emu_alloc(size: u32) -> u32 {
    // SAFETY: the C allocator returns aligned guest memory.
    unsafe { oto_emu_alloc(size) }
}

/// Write a NUL-terminated string into a C buffer; returns 0 when too small.
pub fn write_cstr(out: *mut c_char, cap: usize, text: &str) -> i32 {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let bytes = text.as_bytes();
    if bytes.len() + 1 > cap {
        return 0;
    }
    // SAFETY: the C caller owns `cap` writable bytes at `out`.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr() as *const c_char, out, bytes.len());
        *out.add(bytes.len()) = 0;
    }
    1
}

pub fn read_pad() -> PadState {
    let mut pad = PadState::default();
    // SAFETY: `pad` is a valid C struct passed by pointer.
    unsafe { oto_read_pad(&mut pad) };
    pad
}

pub fn read_touch() -> TouchState {
    let mut touch = TouchState::default();
    // SAFETY: `touch` is a valid C struct passed by pointer.
    unsafe { oto_read_touch(&mut touch) };
    touch
}

pub fn com_method_name(thunk: u32) -> Option<&'static str> {
    // SAFETY: the D3D9 table returns a static string or NULL.
    let ptr = unsafe { oto_com_method_name(thunk) };
    if ptr.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(ptr) }.to_str().ok()
    }
}

pub fn wait_platform() {
    // SAFETY: the SDL platform layer is initialised before the message loop.
    unsafe { platform_wait() }
}

pub fn bind_imports(base: u32) -> i32 {
    // SAFETY: the image is already mapped when this is called.
    unsafe { oto_bind_imports(base) }
}

/// Borrow a NUL-terminated string from a host pointer (used by the loader).
pub fn host_cstr<'a>(p: *const c_char) -> &'a str {
    // SAFETY: callers pass a valid C string that outlives the call.
    unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("")
}

/// Borrow a NUL-terminated string from guest memory.
pub fn guest_cstr(addr: u32) -> &'static str {
    // SAFETY: the table entries point to strings inside the mapped image.
    unsafe { CStr::from_ptr(oto_mem().add(addr as usize) as *const c_char) }
        .to_str()
        .unwrap_or("")
}

/// Log through the project's logger without C varargs in Rust.
pub fn log(msg: &str) {
    if let Ok(text) = CString::new(msg) {
        // SAFETY: `text` outlives the call and the C side only reads it.
        unsafe { oto_log_line(text.as_ptr()) }
    }
}
