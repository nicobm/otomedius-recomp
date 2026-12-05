//! Thin, documented compatibility layer to the C runtime.
//!
//! Everything `unsafe` in the Rust port lives here.  The C side exports a
//! handful of helpers from `src/legacy_c/rust_abi.c`; game modules call the
//! safe wrappers below and never touch raw pointers themselves.
//!
//! The emulated address space is a reserved 4 GiB mapping whose base pointer is
//! `MEM`.  Guest addresses come from the original executable, so every access
//! is inherently unchecked; the wrappers name that fact and keep it in one
//! place.  A future Rust runtime will replace this bridge with a `GuestMem`
//! type that performs the same bounds-checked conversions.

use core::ffi::c_void;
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

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct TextureObj {
    pub vt: u32, pub refcount: u32, pub kind: u32,
    pub w: u32, pub h: u32, pub levels: u32, pub usage: u32,
    pub format: u32, pub pool: u32, pub data: u32, pub data_size: u32,
    pub fmt: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BufferObj {
    pub vt: u32, pub refcount: u32, pub size: u32, pub usage: u32,
    pub fvf: u32, pub format: u32, pub data: u32, pub is_index: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SurfaceObj {
    pub vt: u32, pub refcount: u32, pub w: u32, pub h: u32,
    pub format: u32, pub renderable: u32, pub data: u32, pub is_backbuffer: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct ShaderObj {
    pub vt: u32, pub refcount: u32, pub code: u32, pub pixel: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FtMetrics {
    pub height: i64, pub ascender: i64, pub descender: i64, pub max_advance: i64,
    pub adv_x: i64, pub bearing_x: i64, pub bearing_y: i64,
    pub width: i64, pub glyph_height: i64,
    pub bitmap_left: i32, pub bitmap_top: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FtBitmap {
    pub width: u32, pub rows: u32, pub pitch: u32, pub pixel_mode: i32,
    pub buffer: *const u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FtVector { pub x: i64, pub y: i64 }

pub type FtMove = Option<unsafe extern "C" fn(*const FtVector, *mut c_void) -> i32>;
pub type FtLine = Option<unsafe extern "C" fn(*const FtVector, *mut c_void) -> i32>;
pub type FtConic = Option<unsafe extern "C" fn(*const FtVector, *const FtVector, *mut c_void) -> i32>;
pub type FtCubic = Option<unsafe extern "C" fn(*const FtVector, *const FtVector, *const FtVector, *mut c_void) -> i32>;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Method {
    pub func: Option<unsafe extern "C" fn()>,
    pub nargs: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DsBuffer {
    pub vt: u32, pub refcount: u32, pub cap: u32, pub data: u32, pub playing: u32,
    pub volume: i32, pub pan: i32,
    pub freq: u32, pub position: u32, pub channels: u32, pub rate: u32,
    pub bits: u32, pub format_tag: u32, pub is_primary: u32, pub play_flags: u32,
    pub phase: f64,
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

/// Base of the flat 4 GiB emulated address space.  Defined here (not in C) so
/// the last C shim can simply `extern` it; the mapping itself is reserved in
/// `memory.rs` and installed with `set_mem`.
#[unsafe(no_mangle)]
pub static mut MEM: *mut u8 = ptr::null_mut();

/// Logger verbosity (`OTOMEDIUS_LOG`).  Kept as a C-visible global for the
/// thread-start messages that still live in `rust_abi.c`.
#[unsafe(no_mangle)]
pub static mut g_verbose: i32 = 1;

/// Diagnostic name of the import currently executing on each emulated thread,
/// read by the C fault handler when it prints a crash report.
#[unsafe(no_mangle)]
pub static mut x86_import_name: [*const c_char; 64] = [ptr::null(); 64];

/// Per-thread liveness flags, written by the C thread trampoline.
#[unsafe(no_mangle)]
pub static mut x86_cpu_dead: [i32; 64] = [0; 64];

thread_local! {
    /// Per-thread CPU owned by `x86rt::cpu()`.  A `Cell` with a const
    /// initialiser is a plain TLS slot (no allocation, no lazy init), so the
    /// signal-safe read path stays simple.
    static TLS_CPU: std::cell::Cell<*mut crate::x86rt::Cpu> =
        const { std::cell::Cell::new(ptr::null_mut()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_tls_cpu_get() -> *mut crate::x86rt::Cpu {
    TLS_CPU.with(|slot| slot.get())
}

#[unsafe(no_mangle)]
pub extern "C" fn oto_tls_cpu_set(cpu: *mut crate::x86rt::Cpu) {
    TLS_CPU.with(|slot| slot.set(cpu))
}

unsafe extern "C" {
    /* Thread trampoline and process-wide C runtime pieces that need
     * setjmp/longjmp, sigaction or ucontext. */
    #[link_name = "x86_thread_begin"]
    fn c_thread_begin(start: u32, param: u32, stack_top: u32, teb: u32) -> i32;
    #[link_name = "x86_thread_exit"]
    fn c_thread_exit() -> i32;
    fn oto_install_fault_handler();
    fn oto_start_watchdog();
}

/* ------------------------------------------------------------ libc bridge */
#[repr(C)]
struct Timespec { tv_sec: i64, tv_nsec: i64 }

unsafe extern "C" {
    fn clock_gettime(clock: i32, out: *mut Timespec) -> i32;
    fn pthread_self() -> usize;
    fn strdup(text: *const c_char) -> *mut c_char;
    fn iconv_open(to: *const c_char, from: *const c_char) -> *mut c_void;
    #[link_name = "iconv"]
    fn libc_iconv(cd: *mut c_void, inbuf: *mut *mut u8, inleft: *mut usize,
                  outbuf: *mut *mut u8, outleft: *mut usize) -> usize;
    fn iconv_close(cd: *mut c_void) -> i32;
    fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32,
            fd: i32, offset: i64) -> *mut c_void;
}

const CLOCK_MONOTONIC: i32 = 1;
const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_PRIVATE: i32 = 2;
const MAP_ANONYMOUS: i32 = 0x20;
const MAP_NORESERVE: i32 = 0x4000;
const X86_MEM_SIZE: usize = 0x1_0000_0000;

fn monotonic() -> Timespec {
    let mut ts = Timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid writable timespec.
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut ts) };
    ts
}

#[inline]
fn cpu() -> *mut crate::x86rt::Cpu {
    crate::x86rt::cpu()
}

/// Monotonic counter for the emulated RDTSC instruction (~3 GHz ticks).
#[unsafe(no_mangle)]
pub extern "C" fn oto_rdtsc_value() -> u64 {
    let ts = monotonic();
    (ts.tv_sec as u64).wrapping_mul(3_000_000_000)
        .wrapping_add((ts.tv_nsec as u64).wrapping_mul(3))
}

/// Read a 32-bit stack argument of the native import call (cdecl, arg 0-based).
pub fn arg32(i: i32) -> u32 {
    mem_u32(cpu_esp().wrapping_add(4).wrapping_add(4u32.wrapping_mul(i as u32)))
}

/// Write the native import's return value into EAX.
pub fn ret32(v: u32) {
    cpu_set_eax(v)
}

/// Borrow `len` bytes of emulated guest memory at `addr`.
///
/// SAFETY: the caller must know that `[addr, addr + len)` is mapped; for the
/// card records those ranges are fixed game buffers.
pub fn mem_slice(addr: u32, len: usize) -> &'static [u8] {
    // SAFETY: see above; the 4 GiB mapping is resident for the process lifetime.
    unsafe { std::slice::from_raw_parts(MEM.add(addr as usize), len) }
}

pub fn mem_write(addr: u32, data: &[u8]) {
    // SAFETY: see `mem_slice`; the destination is a game-owned buffer.
    unsafe { ptr::copy_nonoverlapping(data.as_ptr(), MEM.add(addr as usize), data.len()) }
}

pub fn mem_zero(addr: u32, len: usize) {
    // SAFETY: see `mem_slice`; the destination is a game-owned buffer.
    unsafe { ptr::write_bytes(MEM.add(addr as usize), 0, len) }
}

pub fn mem_u8(addr: u32) -> u8 {
    // SAFETY: one byte inside the resident guest mapping.
    unsafe { ptr::read_unaligned(MEM.add(addr as usize) as *const u8) }
}

pub fn mem_u16(addr: u32) -> u16 {
    // SAFETY: two bytes inside the resident guest mapping.
    unsafe { ptr::read_unaligned(MEM.add(addr as usize) as *const u16) }
}

pub fn mem_u32(addr: u32) -> u32 {
    // SAFETY: four bytes inside the resident guest mapping; unaligned reads are
    // allowed on x86-64.
    unsafe { ptr::read_unaligned(MEM.add(addr as usize) as *const u32) }
}


pub fn mem_set_u8(addr: u32, value: u8) {
    // SAFETY: one byte inside the resident guest mapping.
    unsafe { ptr::write_unaligned(MEM.add(addr as usize) as *mut u8, value) }
}

pub fn mem_set_u16(addr: u32, value: u16) {
    // SAFETY: two bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(MEM.add(addr as usize) as *mut u16, value) }
}

pub fn mem_set_u32(addr: u32, value: u32) {
    // SAFETY: four bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(MEM.add(addr as usize) as *mut u32, value) }
}

pub fn mem_u64(addr: u32) -> u64 {
    // SAFETY: eight bytes inside the resident guest mapping.
    unsafe { ptr::read_unaligned(MEM.add(addr as usize) as *const u64) }
}

pub fn mem_set_u64(addr: u32, value: u64) {
    // SAFETY: eight bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(MEM.add(addr as usize) as *mut u64, value) }
}

pub fn mem_set_f64(addr: u32, value: f64) {
    // SAFETY: eight bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(MEM.add(addr as usize) as *mut f64, value) }
}

pub fn mem_set_f32(addr: u32, value: f32) {
    // SAFETY: four bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(MEM.add(addr as usize) as *mut f32, value) }
}

/// Game directory (`win_game_dir()`), valid for the lifetime of the process.
pub fn game_dir() -> &'static str {
    // SAFETY: the kernel32 module hands out a leaked C string.
    unsafe { CStr::from_ptr(crate::kernel32::game_dir_ptr()) }
        .to_str()
        .unwrap_or(".")
}

/// Reserve the flat 4 GiB guest address space.
pub fn reserve_mem() -> Option<*mut u8> {
    // SAFETY: anonymous private mapping; the process never frees it.
    let ptr = unsafe {
        mmap(ptr::null_mut(), X86_MEM_SIZE, PROT_READ | PROT_WRITE,
             MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0)
    };
    if ptr as usize == usize::MAX {
        None
    } else {
        Some(ptr as *mut u8)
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
    unsafe { (*cpu()).teb = v }
}

pub fn cpu_set_stack(v: u32) {
    // SAFETY: see `cpu_set_teb`.
    unsafe { let c = &mut *cpu(); c.esp = v; c.ebp = v; }
}

pub fn cpu_esp() -> u32 {
    // SAFETY: a live emulated CPU always exists during a native import call.
    unsafe { (*cpu()).esp }
}

pub fn cpu_set_esp(v: u32) {
    // SAFETY: see `cpu_esp`.
    unsafe { (*cpu()).esp = v }
}

pub fn cpu_eax() -> u32 {
    // SAFETY: see `cpu_esp`.
    unsafe { (*cpu()).eax }
}

pub const X86_RET_SENTINEL: u32 = 0xffff_fff1;

pub fn guest_push(v: u32) {
    // SAFETY: the dispatcher owns the guest stack frame.
    unsafe {
        let c = &mut *cpu();
        c.esp = c.esp.wrapping_sub(4);
        mem_set_u32(c.esp, v);
    }
}

pub fn dispatch(addr: u32) { crate::x86rt::dispatch(addr) }

pub fn run_cpu() { crate::x86rt::run() }

pub fn bad_target(addr: u32) { crate::x86rt::bad_target(addr) }

pub fn trace_dump() { crate::x86rt::trace_dump() }

pub fn call_thunk(func: Option<unsafe extern "C" fn()>) {
    // SAFETY: the pointer came from a registered native import.
    if let Some(f) = func {
        unsafe { f() }
    }
}

pub fn note_import(name: &CStr) {
    let idx = cpu_idx_get();
    if (0..64).contains(&idx) {
        // SAFETY: the thunk table owns `name` for the process lifetime.
        unsafe { x86_import_name[idx as usize] = name.as_ptr() }
    }
}

pub fn clear_import() {
    let idx = cpu_idx_get();
    if (0..64).contains(&idx) {
        // SAFETY: clears a TLS diagnostic pointer.
        unsafe { x86_import_name[idx as usize] = ptr::null() }
    }
}

pub fn cpu_eip() -> u32 {
    // SAFETY: a live emulated CPU exists during import dispatch.
    unsafe { (*cpu()).eip }
}

pub fn cpu_set_eip(v: u32) {
    // SAFETY: see `cpu_eip`.
    unsafe { (*cpu()).eip = v }
}

pub fn cpu_teb() -> u32 {
    // SAFETY: see `cpu_eip`.
    unsafe { (*cpu()).teb }
}

/* ---------------------------------------------------------- CPU registers
 * Field accessors for the dispatcher and diagnostics.  They never hold a Rust
 * reference across a call into generated/native code, so re-entry through
 * `x86_cpu()` stays sound.  The per-thread index stays in C because the signal
 * handler reads it directly. */
unsafe extern "C" {
    fn oto_cpu_idx_get() -> i32;
    fn oto_cpu_idx_set(v: i32);
}

pub fn cpu_edx() -> u32 { unsafe { (*cpu()).edx } }
pub fn cpu_cont() -> u16 { unsafe { (*cpu()).cont } }
pub fn cpu_set_cont(v: u16) { unsafe { (*cpu()).cont = v } }
pub fn cpu_entry_esp() -> u32 { unsafe { (*cpu()).entry_esp } }
pub fn cpu_set_entry_esp(v: u32) { unsafe { (*cpu()).entry_esp = v } }
pub fn cpu_esp_check() -> u8 { unsafe { (*cpu()).esp_check } }
pub fn cpu_set_esp_check(v: u8) { unsafe { (*cpu()).esp_check = v } }
pub fn cpu_idx_get() -> i32 { unsafe { oto_cpu_idx_get() } }
pub fn cpu_idx_set(v: i32) { unsafe { oto_cpu_idx_set(v) } }

pub fn emu_alloc(size: u32) -> u32 { crate::d3d9::emu_alloc(size) }

/// Write a NUL-terminated string into a C buffer; returns 0 when too small.
pub fn host_slice<'a>(p: *const u8, len: usize) -> &'a [u8] {
    // SAFETY: C caller provides a readable buffer of `len` bytes.
    unsafe { std::slice::from_raw_parts(p, len) }
}

pub fn ptr_offset<T>(p: *const T, n: usize) -> *const T {
    // SAFETY: caller bounds-checks the offset against its allocation.
    unsafe { p.add(n) }
}

pub fn guest_ptr(addr: u32) -> *const u8 {
    // SAFETY: the 4 GiB guest mapping is resident.
    unsafe { MEM.add(addr as usize) }
}

pub fn guest_addr(p: *const u8) -> u32 {
    // SAFETY: `p` points inside the guest mapping.
    unsafe { p.offset_from(MEM) as u32 }
}

pub fn write_u32(out: *mut u32, value: u32) {
    // SAFETY: C caller owns a 4-byte writable slot at `out`.
    unsafe { if !out.is_null() { *out = value } }
}

pub fn write_i32(out: *mut i32, value: i32) {
    // SAFETY: C caller owns a 4-byte writable slot at `out`.
    unsafe { if !out.is_null() { *out = value } }
}

pub fn read_c_argv(argv: *const *const c_char) -> Vec<String> {
    let mut out = Vec::new();
    if argv.is_null() {
        return out;
    }
    // SAFETY: C callers pass a NULL-terminated array of C strings.
    unsafe {
        let mut p = argv;
        while !(*p).is_null() {
            out.push(CStr::from_ptr(*p).to_string_lossy().into_owned());
            p = p.add(1);
        }
    }
    out
}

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
    crate::platform_sdl::read_pad(&mut pad);
    pad
}

pub fn read_touch() -> TouchState {
    let mut touch = TouchState::default();
    crate::platform_sdl::read_touch(&mut touch);
    touch
}

pub fn win_tick() -> u32 {
    let mut lo = 0u32;
    crate::entry_helpers::tick(&mut lo);
    lo
}

/* Font calls take the module lock that the C ABI entry points use, so the
 * locking discipline survives the removal of the C forwarding layer. */
pub fn font_lock() -> std::sync::MutexGuard<'static, ()> {
    crate::font::LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn font_init() {
    let _g = font_lock();
    crate::font::init();
}
pub fn font_shutdown() {
    let _g = font_lock();
    crate::font::shutdown();
}
pub fn font_available() -> bool {
    let _g = font_lock();
    crate::font::available() != 0
}

pub fn font_add_memory(data: &[u8]) -> bool {
    let _g = font_lock();
    crate::font::add_memory(data) != 0
}

pub fn font_create(height: i32, face: &str) -> u32 {
    let _g = font_lock();
    crate::font::create(height, face)
}

pub fn font_select(handle: u32) {
    let _g = font_lock();
    crate::font::select(handle);
}
pub fn font_destroy(handle: u32) {
    let _g = font_lock();
    crate::font::destroy(handle);
}

pub fn font_text_metrics(handle: u32, tm: u32) -> bool {
    let _g = font_lock();
    crate::font::text_metrics(handle, tm) != 0
}

pub fn font_abc_widths(handle: u32, first: u32, last: u32, abc: u32) -> bool {
    let _g = font_lock();
    crate::font::abc_widths(handle, first, last, abc) != 0
}

/* ----------------------------------------------------------- FreeType
 * FreeType is a C library, so the structures are mirrored here.  Only the
 * prefix up to the field the port reads is declared; the `const` assertions
 * pin the offsets against FreeType 2.x's stable public ABI. */
#[repr(C)]
pub struct FtGeneric {
    pub data: *mut c_void,
    pub finalizer: Option<unsafe extern "C" fn(*mut c_void)>,
}

#[repr(C)]
pub struct FtBBox { pub x_min: i64, pub y_min: i64, pub x_max: i64, pub y_max: i64 }

#[repr(C)]
pub struct FtFaceRec {
    num_faces: i64, face_index: i64, face_flags: i64, style_flags: i64,
    num_glyphs: i64,
    family_name: *mut c_char, style_name: *mut c_char,
    num_fixed_sizes: i32, available_sizes: *mut c_void,
    num_charmaps: i32, charmaps: *mut c_void,
    generic: FtGeneric, bbox: FtBBox,
    units_per_em: u16, ascender: i16, descender: i16, height: i16,
    max_advance_width: i16, max_advance_height: i16,
    underline_position: i16, underline_thickness: i16,
    pub glyph: *mut FtGlyphSlotRec, pub size: *mut FtSizeRec,
    charmap: *mut c_void,
}

#[repr(C)]
pub struct FtSizeMetrics {
    x_ppem: u16, y_ppem: u16,
    x_scale: i64, y_scale: i64,
    pub ascender: i64, pub descender: i64,
    pub height: i64, pub max_advance: i64,
}

#[repr(C)]
pub struct FtSizeRec {
    face: *mut FtFaceRec,
    generic: FtGeneric,
    pub metrics: FtSizeMetrics,
}

#[repr(C)]
pub struct FtGlyphMetrics {
    pub width: i64, pub height: i64,
    pub hori_bearing_x: i64, pub hori_bearing_y: i64,
    pub hori_advance: i64,
    vert_bearing_x: i64, vert_bearing_y: i64, vert_advance: i64,
}

#[repr(C)]
pub struct FtBitmapRec {
    pub rows: u32, pub width: u32, pub pitch: i32, pub buffer: *mut u8,
    num_grays: u16, pub pixel_mode: u8, palette_mode: u8, palette: *mut c_void,
}

#[repr(C)]
pub struct FtOutline {
    n_contours: u16, n_points: u16,
    points: *mut FtVector, tags: *mut u8, contours: *mut u16, flags: i32,
}

#[repr(C)]
pub struct FtGlyphSlotRec {
    library: *mut c_void,
    face: *mut FtFaceRec,
    next: *mut FtGlyphSlotRec,
    glyph_index: u32,
    generic: FtGeneric,
    pub metrics: FtGlyphMetrics,
    linear_hori_advance: i64,
    linear_vert_advance: i64,
    pub advance: FtVector,
    format: i32,
    pub bitmap: FtBitmapRec,
    pub bitmap_left: i32,
    pub bitmap_top: i32,
    pub outline: FtOutline,
}

#[repr(C)]
pub struct FtOutlineFuncs {
    move_to: FtMove, line_to: FtLine, conic_to: FtConic, cubic_to: FtCubic,
    shift: i32, delta: i64,
}

/* Offsets checked against the installed FreeType headers; these are the
 * invariants the mirror above depends on. */
const _: () = {
    assert!(core::mem::offset_of!(FtFaceRec, glyph) == 152);
    assert!(core::mem::offset_of!(FtFaceRec, size) == 160);
    assert!(core::mem::offset_of!(FtSizeRec, metrics) == 24);
    assert!(core::mem::offset_of!(FtSizeMetrics, ascender) == 24);
    assert!(core::mem::offset_of!(FtSizeMetrics, height) == 40);
    assert!(core::mem::offset_of!(FtGlyphSlotRec, metrics) == 48);
    assert!(core::mem::offset_of!(FtGlyphSlotRec, advance) == 128);
    assert!(core::mem::offset_of!(FtGlyphSlotRec, bitmap) == 152);
    assert!(core::mem::offset_of!(FtGlyphSlotRec, outline) == 200);
    assert!(core::mem::offset_of!(FtBitmapRec, pitch) == 8);
    assert!(core::mem::offset_of!(FtBitmapRec, buffer) == 16);
    assert!(core::mem::offset_of!(FtOutline, points) == 8);
    assert!(core::mem::offset_of!(FtOutline, flags) == 32);
    assert!(core::mem::size_of::<FtOutlineFuncs>() == 48);
};

unsafe extern "C" {
    fn FT_Init_FreeType(library: *mut *mut c_void) -> i32;
    fn FT_Done_FreeType(library: *mut c_void) -> i32;
    fn FT_New_Face(library: *mut c_void, path: *const c_char, index: i64,
                   face: *mut *mut FtFaceRec) -> i32;
    fn FT_New_Memory_Face(library: *mut c_void, data: *const u8, size: i64,
                          index: i64, face: *mut *mut FtFaceRec) -> i32;
    fn FT_Done_Face(face: *mut FtFaceRec) -> i32;
    fn FT_Set_Pixel_Sizes(face: *mut FtFaceRec, width: u32, height: u32) -> i32;
    fn FT_Get_Char_Index(face: *mut FtFaceRec, ch: u64) -> u32;
    fn FT_Load_Glyph(face: *mut FtFaceRec, index: u32, flags: i32) -> i32;
    fn FT_Load_Char(face: *mut FtFaceRec, ch: u64, flags: i32) -> i32;
    fn FT_Outline_Decompose(outline: *const FtOutline, funcs: *const FtOutlineFuncs,
                            user: *mut c_void) -> i32;
}

static FT_LIB: std::sync::atomic::AtomicPtr<c_void> =
    std::sync::atomic::AtomicPtr::new(ptr::null_mut());

fn ft_lib() -> *mut c_void {
    FT_LIB.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn ft_init() -> bool {
    let mut lib: *mut c_void = ptr::null_mut();
    // SAFETY: FreeType writes the library handle into `lib`.
    if unsafe { FT_Init_FreeType(&mut lib) } == 0 {
        FT_LIB.store(lib, std::sync::atomic::Ordering::Relaxed);
        true
    } else {
        false
    }
}
pub fn ft_done() {
    let lib = FT_LIB.swap(ptr::null_mut(), std::sync::atomic::Ordering::Relaxed);
    if !lib.is_null() {
        // SAFETY: `lib` came from FT_Init_FreeType and is released once.
        unsafe { FT_Done_FreeType(lib) };
    }
}
pub fn ft_face_file(path: &str) -> u64 {
    let Ok(text) = CString::new(path) else { return 0 };
    let mut face: *mut FtFaceRec = ptr::null_mut();
    // SAFETY: `text` is NUL terminated and outlives the call.
    if unsafe { FT_New_Face(ft_lib(), text.as_ptr(), 0, &mut face) } == 0 {
        face as u64
    } else {
        0
    }
}
pub fn ft_face_mem(data: &[u8]) -> u64 {
    let mut face: *mut FtFaceRec = ptr::null_mut();
    // SAFETY: FreeType borrows `data`, which the caller keeps alive.
    if unsafe { FT_New_Memory_Face(ft_lib(), data.as_ptr(), data.len() as i64, 0, &mut face) } == 0 {
        face as u64
    } else {
        0
    }
}
pub fn ft_done_face(h: u64) {
    if h != 0 {
        // SAFETY: handles come from `ft_face_file`/`ft_face_mem`.
        unsafe { FT_Done_Face(h as usize as *mut FtFaceRec) };
    }
}
pub fn ft_set_px(h: u64, px: u32) -> bool {
    unsafe { FT_Set_Pixel_Sizes(h as usize as *mut FtFaceRec, 0, px) == 0 }
}
pub fn ft_char_index(h: u64, ch: u32) -> u32 {
    unsafe { FT_Get_Char_Index(h as usize as *mut FtFaceRec, ch as u64) }
}
pub fn ft_load(h: u64, gi: u32, flags: i32) -> bool {
    unsafe { FT_Load_Glyph(h as usize as *mut FtFaceRec, gi, flags) == 0 }
}
pub fn ft_load_char(h: u64, ch: u32, flags: i32) -> bool {
    unsafe { FT_Load_Char(h as usize as *mut FtFaceRec, ch as u64, flags) == 0 }
}
pub fn ft_metrics(h: u64) -> FtMetrics {
    let mut out = FtMetrics::default();
    let face = h as usize as *mut FtFaceRec;
    // SAFETY: `face` is live while the caller holds the font lock.
    unsafe {
        let size = (*face).size;
        if !size.is_null() {
            let m = &(*size).metrics;
            out.height = m.height;
            out.ascender = m.ascender;
            out.descender = m.descender;
            out.max_advance = m.max_advance;
        }
        let g = (*face).glyph;
        if !g.is_null() {
            out.adv_x = (*g).advance.x;
            out.bearing_x = (*g).metrics.hori_bearing_x;
            out.bearing_y = (*g).metrics.hori_bearing_y;
            out.width = (*g).metrics.width;
            out.glyph_height = (*g).metrics.height;
            out.bitmap_left = (*g).bitmap_left;
            out.bitmap_top = (*g).bitmap_top;
        }
    }
    out
}
pub fn ft_bitmap(h: u64) -> FtBitmap {
    let mut out = FtBitmap::default();
    let face = h as usize as *mut FtFaceRec;
    // SAFETY: see `ft_metrics`.
    unsafe {
        let g = (*face).glyph;
        if !g.is_null() {
            let bm = &(*g).bitmap;
            out.width = bm.width;
            out.rows = bm.rows;
            out.pitch = bm.pitch as u32;
            out.pixel_mode = bm.pixel_mode as i32;
            out.buffer = bm.buffer;
        }
    }
    out
}
pub unsafe fn ft_decompose(h: u64, mv: FtMove, ln: FtLine, cn: FtConic,
                           cb: FtCubic, user: *mut c_void) -> bool {
    let face = h as usize as *mut FtFaceRec;
    let funcs = FtOutlineFuncs {
        move_to: mv, line_to: ln, conic_to: cn, cubic_to: cb, shift: 0, delta: 0,
    };
    // SAFETY: the caller holds the font lock and `face` is live.
    unsafe {
        let g = (*face).glyph;
        if g.is_null() {
            return false;
        }
        FT_Outline_Decompose(&(*g).outline, &funcs, user) == 0
    }
}

pub fn font_glyph_outline(h: u32, ch: u32, fmt: u32, gm: u32, cb: u32,
                          buf: u32, size: &mut u32) -> i32 {
    let _g = font_lock();
    crate::font::glyph_outline(h, ch, fmt, gm, cb, buf, size)
}

pub fn font_glyph_bitmap(h: u32, ch: u32, fmt: u32, gm: u32, cb: u32,
                         buf: u32, size: &mut u32) -> i32 {
    let _g = font_lock();
    crate::font::glyph_bitmap(h, ch, fmt, gm, cb, buf, size)
}

pub fn install_fault_handler() { unsafe { oto_install_fault_handler() } }
pub fn find_game_dir(out: *mut c_char, cap: usize) -> i32 {
    crate::entry_helpers::find_game_dir(out, cap)
}
pub fn start_watchdog() { unsafe { oto_start_watchdog() } }
pub fn set_game_dir(path: &str) { crate::kernel32::set_game_dir_c(path) }
pub fn mem_init() -> i32 { crate::memory::mem_init() }
pub fn load_image(path: &str) -> i32 {
    let Ok(text) = CString::new(path) else { return -1 };
    crate::memory::load_image(text.as_ptr())
}
pub fn config_load() { crate::config::game_config_load() }
/// Logger verbosity (`g_verbose`).
pub fn verbose() -> i32 { unsafe { g_verbose } }
pub fn state_init() { crate::config::game_state_init() }
pub fn platform_init() -> i32 { crate::platform_sdl::init() }
pub fn platform_shutdown() { crate::platform_sdl::shutdown() }
pub fn dsound_shutdown() { crate::dsound::shutdown() }
pub fn stack_top() -> u32 { crate::memory::x86_stack_top() }
pub fn entry_address() -> u32 { crate::memory::x86_entry_address() }
pub fn run() { crate::x86rt::run() }

pub fn cpu_ebp() -> u32 { unsafe { (*cpu()).ebp } }
pub fn cpu_ecx() -> u32 { unsafe { (*cpu()).ecx } }
pub fn cpu_ebx() -> u32 { unsafe { (*cpu()).ebx } }
pub fn cpu_esi() -> u32 { unsafe { (*cpu()).esi } }
pub fn cpu_edi() -> u32 { unsafe { (*cpu()).edi } }
pub fn cpu_set_eax(v: u32) { unsafe { (*cpu()).eax = v } }
pub fn cpu_set_ebp(v: u32) { unsafe { (*cpu()).ebp = v } }
pub fn cpu_set_ebx(v: u32) { unsafe { (*cpu()).ebx = v } }
pub fn cpu_set_esi(v: u32) { unsafe { (*cpu()).esi = v } }
pub fn cpu_set_edi(v: u32) { unsafe { (*cpu()).edi = v } }

pub fn render_presents() -> u32 { crate::render::presents() }

pub fn call_stdcall(target: u32, args: &[u32]) -> u32 {
    crate::x86rt::call_stdcall(target, args)
}

/// Empty COM interface used when the `.x` animation data is missing.
pub fn fake_model_iface() -> u32 {
    use std::sync::OnceLock;
    static OBJ: OnceLock<u32> = OnceLock::new();
    *OBJ.get_or_init(|| {
        let stub: unsafe extern "C" fn() = crate::exports::oto_model_stub;
        let methods = [Method { func: Some(stub), nargs: 3 }; 4];
        let obj = crate::d3d9::com_create(methods.as_ptr(), 4, 0x50);
        // SAFETY: `obj` is a guest COM object with the extra 0x50 bytes.
        unsafe { *MEM.add((obj + 0x44) as usize).cast::<u32>() = obj + 4 };
        obj
    })
}

pub fn framebuffer_guest() -> u32 { crate::render::framebuffer_guest() }
pub fn framebuffer_ptr() -> Option<(usize, u32, u32)> {
    let (w, h, guest) = crate::render::framebuffer_info();
    if guest == 0 {
        None
    } else {
        Some((guest_ptr(guest) as usize, w.max(0) as u32, h.max(0) as u32))
    }
}

pub fn framebuffer() -> Option<(u32, u32)> {
    let (w, h, _) = crate::render::framebuffer_info();
    Some((w.max(0) as u32, h.max(0) as u32))
}

pub fn texture_argb(obj: u32) -> Option<(u32, u32, u32)> {
    crate::d3d9_objects::texture_argb(obj)
}

pub fn strdup_c(text: &CStr) -> *mut c_char { unsafe { strdup(text.as_ptr()) } }

pub fn clock_ms() -> u64 {
    let ts = monotonic();
    (ts.tv_sec as u64).wrapping_mul(1000)
        .wrapping_add(ts.tv_nsec as u64 / 1_000_000)
}
pub fn clock_us() -> u64 {
    let ts = monotonic();
    (ts.tv_sec as u64).wrapping_mul(1_000_000)
        .wrapping_add(ts.tv_nsec as u64 / 1000)
}
pub fn filetime() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    (now.as_secs() + 11_644_473_600)
        .wrapping_mul(10_000_000)
        .wrapping_add(now.subsec_nanos() as u64 / 100)
}
pub fn thread_id() -> u32 { unsafe { pthread_self() as u32 } }

pub fn thread_begin(start: u32, param: u32, stack_top: u32, teb: u32) {
    unsafe { c_thread_begin(start, param, stack_top, teb); }
}
pub fn thread_exit() { unsafe { c_thread_exit(); } }
pub fn tls_set(idx: u32, v: u32) { crate::entry_helpers::tls_set(idx, v) }
pub fn tls_get(idx: u32) -> u32 { crate::entry_helpers::tls_get(idx) }

/// Convert between codepages using libc iconv. `from`/`to` are iconv names.
/// Returns bytes written into `dst`, or -1 on failure.
pub fn iconv(from: &str, to: &str, src: &[u8], dst: &mut [u8]) -> isize {
    let Ok(a) = CString::new(from) else { return -1 };
    let Ok(b) = CString::new(to) else { return -1 };
    // SAFETY: both strings are NUL terminated and live through the call.
    let cd = unsafe { iconv_open(b.as_ptr(), a.as_ptr()) };
    if cd as isize == -1 {
        return -1;
    }
    let mut in_ptr = src.as_ptr() as *mut u8;
    let mut in_left = src.len();
    let mut out_ptr = dst.as_mut_ptr();
    let mut out_left = dst.len();
    // SAFETY: the pointers refer to the slices above and are updated in place.
    unsafe {
        libc_iconv(cd, &mut in_ptr, &mut in_left, &mut out_ptr, &mut out_left);
        iconv_close(cd);
    }
    // Matches the old C bridge: a partial conversion still counts.
    (dst.len() - out_left) as isize
}

pub fn guest_bytes(addr: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = addr;
    loop {
        let b = mem_u8(at);
        if b == 0 { break; }
        out.push(b);
        at = at.wrapping_add(1);
    }
    out
}

pub fn guest_slice(addr: u32, len: usize) -> &'static [u8] {
    // SAFETY: the guest mapping is resident and the caller bounds the range.
    unsafe { std::slice::from_raw_parts(guest_ptr(addr), len) }
}

pub fn guest_mut_slice(addr: u32, len: usize) -> &'static mut [u8] {
    // SAFETY: the guest mapping is resident and the caller bounds the range.
    unsafe { std::slice::from_raw_parts_mut(guest_ptr(addr) as *mut u8, len) }
}

pub fn win_host_path(path: &str) -> Option<String> {
    crate::kernel32::host_path(path)
}


pub fn com_create_named(name: &str, methods: &[Method], extra: u32) -> u32 {
    let obj = crate::d3d9::com_create_named(name, methods.as_ptr(), methods.len() as i32, extra);
    if std::env::var_os("OTOMEDIUS_COMDBG").is_some() {
        let vt = unsafe { ptr::read_unaligned(MEM.add(obj as usize) as *const u32) };
        let m18 = unsafe { ptr::read_unaligned(MEM.add(vt.wrapping_add(0x48) as usize) as *const u32) };
        log(&format!("com: {name} obj={obj:08x} vt={vt:08x} m18={m18:08x}"));
    }
    obj
}

/// Read a DirectSound buffer object from guest memory.
pub fn dsbuffer(addr: u32) -> DsBuffer {
    // SAFETY: the object lives inside the resident guest mapping.
    unsafe { ptr::read_unaligned(MEM.add(addr as usize) as *const DsBuffer) }
}

pub fn set_dsbuffer(addr: u32, value: &DsBuffer) {
    // SAFETY: see `dsbuffer`.
    unsafe { ptr::write_unaligned(MEM.add(addr as usize) as *mut DsBuffer, *value) }
}

macro_rules! guest_struct {
    ($read:ident, $write:ident, $ty:ty) => {
        pub fn $read(addr: u32) -> $ty {
            // SAFETY: the object lives inside the resident guest mapping.
            unsafe { ptr::read_unaligned(MEM.add(addr as usize) as *const $ty) }
        }
        pub fn $write(addr: u32, value: &$ty) {
            // SAFETY: see the matching read function.
            unsafe { ptr::write_unaligned(MEM.add(addr as usize) as *mut $ty, *value) }
        }
    };
}
guest_struct!(read_texture, write_texture, TextureObj);
guest_struct!(read_buffer, write_buffer, BufferObj);
guest_struct!(read_surface, write_surface, SurfaceObj);
guest_struct!(read_shader, write_shader, ShaderObj);


pub fn audio_open(rate: i32, channels: i32) -> i32 {
    crate::platform_sdl::audio_open(rate, channels)
}

pub fn audio_write(data: &[u8]) {
    crate::platform_sdl::audio_write(data)
}

pub fn audio_close() {
    crate::platform_sdl::audio_close()
}

pub fn com_method_name(thunk: u32) -> Option<String> {
    crate::d3d9::com_method_name(thunk)
}

pub fn wait_platform() {
    crate::platform_sdl::wait()
}

pub fn bind_imports(base: u32) -> i32 {
    crate::imports::bind_imports(base)
}

/// Borrow a NUL-terminated string from a host pointer (used by the loader).
pub fn read_cstr(p: *const c_char) -> String {
    // SAFETY: caller passes a pointer to a NUL-terminated C string.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

pub fn host_cstr<'a>(p: *const c_char) -> &'a str {
    // SAFETY: callers pass a valid C string that outlives the call.
    unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("")
}

/// Borrow a NUL-terminated string from guest memory.
pub fn guest_cstr(addr: u32) -> &'static str {
    // SAFETY: the table entries point to strings inside the mapped image.
    unsafe { CStr::from_ptr(MEM.add(addr as usize) as *const c_char) }
        .to_str()
        .unwrap_or("")
}

/// Log through the project's logger (`log_printf` semantics: one line to
/// stderr, gated by `g_verbose`).
pub fn log(msg: &str) {
    if verbose() != 0 {
        eprintln!("{msg}");
    }
}

/* ---------------------------------------------------------------- D3D9/runtime C helpers */
unsafe extern "C" {
    #[link_name = "render_width"] fn c_render_width() -> i32;
    #[link_name = "render_height"] fn c_render_height() -> i32;
    #[link_name = "render_init"] fn c_render_init(w: i32, h: i32);
    #[link_name = "render_present"] fn c_render_present();
    #[link_name = "render_clear"] fn c_render_clear(count: i32, rects: u32, flags: u32, color: u32);
    #[link_name = "render_set_viewport"] fn c_render_set_viewport(x: i32, y: i32, w: i32, h: i32);
    #[link_name = "render_set_transform"] fn c_render_set_transform(state: u32, matrix: *const u8);
    #[link_name = "render_get_transform"] fn c_render_get_transform(state: u32, out: *mut u8) -> i32;
    #[link_name = "render_set_state"] fn c_render_set_state(state: u32, value: u32);
    #[link_name = "render_set_sampler"] fn c_render_set_sampler(stage: u32, ty: u32, value: u32);
    #[link_name = "render_set_texture"] fn c_render_set_texture(stage: u32, tex: u32);
    #[link_name = "render_set_texture_stage_state"] fn c_render_set_texture_stage_state(stage: u32, ty: u32, value: u32);
    #[link_name = "render_set_stream"] fn c_render_set_stream(stream: u32, vb: u32, off: u32, stride: u32);
    #[link_name = "render_set_fvf"] fn c_render_set_fvf(fvf: u32);
    #[link_name = "render_set_indices"] fn c_render_set_indices(ib: u32, base: u32);
    #[link_name = "render_set_pixel_shader"] fn c_render_set_pixel_shader(ps: u32);
    #[link_name = "render_draw"] fn c_render_draw(prim: u32, base: u32, min: u32, num: u32, start: u32, indexed: i32, count: u32);
    #[link_name = "render_draw_up"] fn c_render_draw_up(prim: u32, count: u32, data: u32, stride: u32, fvf: u32);
    #[link_name = "render_set_target"] fn c_render_set_target(guest: u32, w: i32, h: i32);
    #[link_name = "texture_create"] fn c_texture_create(w: u32, h: u32, levels: u32, usage: u32, fmt: u32, pool: u32) -> u32;
    #[link_name = "buffer_create"] fn c_buffer_create(size: u32, usage: u32, fvf: u32, index: i32) -> u32;
    #[link_name = "shader_create"] fn c_shader_create(code: u32, pixel: i32) -> u32;
    #[link_name = "surface_create"] fn c_surface_create(w: u32, h: u32, fmt: u32, rt: i32) -> u32;
    #[link_name = "surface_alias_backbuffer"] fn c_surface_alias(s: u32);
    #[link_name = "surface_copy"] fn c_surface_copy(dst: u32, src: u32) -> i32;
    #[link_name = "surface_pixels"] fn c_surface_pixels(s: u32) -> u32;
    #[link_name = "surface_width"] fn c_surface_width(s: u32) -> i32;
    #[link_name = "surface_height"] fn c_surface_height(s: u32) -> i32;
    /* Platform backend. These symbols are exported by `exports.rs` (Rust), but
     * the renderer reaches them through this C ABI just like the old C file. */
    #[link_name = "platform_set_size"] fn c_platform_set_size(w: i32, h: i32);
    #[link_name = "platform_clear"] fn c_platform_clear(flags: u32, color: u32);
    #[link_name = "platform_present"] fn c_platform_present();
    #[link_name = "platform_viewport"] fn c_platform_viewport(x: i32, y: i32, w: i32, h: i32);
    #[link_name = "platform_transform"] fn c_platform_transform(state: u32, matrix: *const u8);
    #[link_name = "platform_state"] fn c_platform_state(state: u32, value: u32);
    #[link_name = "platform_sampler"] fn c_platform_sampler(stage: u32, ty: u32, value: u32);
    #[link_name = "platform_texture"] fn c_platform_texture(stage: u32, tex: u32);
    #[link_name = "platform_stream"] fn c_platform_stream(stream: u32, vb: u32, off: u32, stride: u32);
    #[link_name = "platform_indices"] fn c_platform_indices(ib: u32, base: u32);
    #[link_name = "platform_pixel_shader"] fn c_platform_pixel_shader(ps: u32);
    #[link_name = "platform_draw"] fn c_platform_draw(prim: u32, base: u32, min: u32, num: u32, start: u32, indexed: i32, count: u32);
    #[link_name = "platform_draw_up"] fn c_platform_draw_up(prim: u32, count: u32, data: u32, stride: u32, fvf: u32);
    /* Still in C: vertex-buffer data; the name->texture lookup is exported by
     * the Rust d3dx9 module. */
    #[link_name = "buffer_data"] fn c_buffer_data(obj: u32, size: *mut u32, is_index: *mut i32, format: *mut u32) -> *const u8;
    #[link_name = "texture_by_name"] fn c_texture_by_name(name: *const c_char) -> u32;
    #[link_name = "texture_upload"] fn c_texture_upload(obj: u32, data: *const u8, size: u32, fmt: i32);
    /* HLE draw helpers exported by exports.rs (render.rs). */
    #[link_name = "render_draw_ship"] fn c_render_draw_ship(world: *const f32);
    #[link_name = "render_draw_model"] fn c_render_draw_model(world: *const f32, mesh: i32);
    #[link_name = "render_set_effect_light"] fn c_render_set_effect_light(which: *const c_char, m: *const f32);
    #[link_name = "render_set_effect_matrix"] fn c_render_set_effect_matrix(matrix: *const c_void);
}

pub fn render_width() -> i32 { unsafe { c_render_width() } }
pub fn render_height() -> i32 { unsafe { c_render_height() } }
pub fn render_init(w: u32, h: u32) { unsafe { c_render_init(w as i32, h as i32) } }
pub fn render_present() { unsafe { c_render_present() } }
pub fn render_clear(count: u32, rects: u32, flags: u32, color: u32) { unsafe { c_render_clear(count as i32, rects, flags, color) } }
pub fn render_set_viewport(x: u32, y: u32, w: u32, h: u32) { unsafe { c_render_set_viewport(x as i32, y as i32, w as i32, h as i32) } }
pub fn render_set_transform(state: u32, matrix: u32) { unsafe { c_render_set_transform(state, guest_ptr(matrix)) } }
pub fn render_get_transform(state: u32, out: u32) { unsafe { c_render_get_transform(state, guest_ptr(out) as *mut u8) }; }
pub fn render_set_state(state: u32, value: u32) { unsafe { c_render_set_state(state, value) } }
pub fn render_set_sampler(stage: u32, ty: u32, value: u32) { unsafe { c_render_set_sampler(stage, ty, value) } }
pub fn render_set_texture(stage: u32, tex: u32) { unsafe { c_render_set_texture(stage, tex) } }
pub fn render_set_texture_stage_state(stage: u32, ty: u32, value: u32) { unsafe { c_render_set_texture_stage_state(stage, ty, value) } }
pub fn render_set_stream(stream: u32, vb: u32, off: u32, stride: u32) { unsafe { c_render_set_stream(stream, vb, off, stride) } }
pub fn render_set_fvf(fvf: u32) { unsafe { c_render_set_fvf(fvf) } }
pub fn render_set_indices(ib: u32, base: u32) { unsafe { c_render_set_indices(ib, base) } }
pub fn render_set_pixel_shader(ps: u32) { unsafe { c_render_set_pixel_shader(ps) } }
pub fn render_draw(prim: u32, base: u32, min: u32, num: u32, start: u32, indexed: i32, count: u32) {
    unsafe { c_render_draw(prim, base, min, num, start, indexed, count) }
}
pub fn render_draw_up(prim: u32, count: u32, data: u32, stride: u32, fvf: u32) { unsafe { c_render_draw_up(prim, count, data, stride, fvf) } }
pub fn render_set_target(guest: u32, w: i32, h: i32) { unsafe { c_render_set_target(guest, w, h) } }
pub fn texture_create(w: u32, h: u32, levels: u32, usage: u32, fmt: u32, pool: u32) -> u32 {
    unsafe { c_texture_create(w, h, levels, usage, fmt, pool) }
}
/// Upload pixels to a texture object.  `data` may point into guest memory or
/// into a host-side buffer; the C/Rust implementation clamps `size` to the
/// texture allocation and copies from that pointer.
pub fn texture_upload(obj: u32, data: *const u8, size: u32, fmt: i32) {
    unsafe { c_texture_upload(obj, data, size, fmt) }
}
pub fn render_draw_ship_ptr(world: *const f32) { unsafe { c_render_draw_ship(world) } }
pub fn render_draw_model_ptr(world: *const f32, mesh: i32) {
    unsafe { c_render_draw_model(world, mesh) }
}
pub fn render_set_effect_light(which: &str, m: *const f32) {
    if let Ok(text) = CString::new(which) {
        unsafe { c_render_set_effect_light(text.as_ptr(), m) }
    }
}
pub fn render_set_effect_matrix(matrix: *const c_void) {
    unsafe { c_render_set_effect_matrix(matrix) }
}
pub fn buffer_create(size: u32, usage: u32, fvf: u32, index: i32) -> u32 { unsafe { c_buffer_create(size, usage, fvf, index) } }
pub fn shader_create(code: u32, pixel: i32) -> u32 { unsafe { c_shader_create(code, pixel) } }
pub fn surface_create(w: u32, h: u32, fmt: u32, rt: i32) -> u32 { unsafe { c_surface_create(w, h, fmt, rt) } }
pub fn surface_alias_backbuffer(s: u32) { unsafe { c_surface_alias(s) } }
pub fn surface_copy(dst: u32, src: u32) -> bool { unsafe { c_surface_copy(dst, src) != 0 } }
pub fn surface_pixels(s: u32) -> u32 { unsafe { c_surface_pixels(s) } }
pub fn surface_width(s: u32) -> i32 { unsafe { c_surface_width(s) } }
pub fn surface_height(s: u32) -> i32 { unsafe { c_surface_height(s) } }

/* Platform backend wrappers (the renderer is the only Rust caller). */
pub fn platform_set_size(w: i32, h: i32) { unsafe { c_platform_set_size(w, h) } }
pub fn platform_clear(flags: u32, color: u32) { unsafe { c_platform_clear(flags, color) } }
pub fn platform_present() { unsafe { c_platform_present() } }
pub fn platform_viewport(x: i32, y: i32, w: i32, h: i32) { unsafe { c_platform_viewport(x, y, w, h) } }
pub fn platform_transform(state: u32, matrix: u32) { unsafe { c_platform_transform(state, guest_ptr(matrix)) } }
pub fn platform_state(state: u32, value: u32) { unsafe { c_platform_state(state, value) } }
pub fn platform_sampler(stage: u32, ty: u32, value: u32) { unsafe { c_platform_sampler(stage, ty, value) } }
pub fn platform_texture(stage: u32, tex: u32) { unsafe { c_platform_texture(stage, tex) } }
pub fn platform_stream(stream: u32, vb: u32, off: u32, stride: u32) { unsafe { c_platform_stream(stream, vb, off, stride) } }
pub fn platform_indices(ib: u32, base: u32) { unsafe { c_platform_indices(ib, base) } }
pub fn platform_pixel_shader(ps: u32) { unsafe { c_platform_pixel_shader(ps) } }
pub fn platform_draw(prim: u32, base: u32, min: u32, num: u32, start: u32, indexed: i32, count: u32) {
    unsafe { c_platform_draw(prim, base, min, num, start, indexed, count) }
}
pub fn platform_draw_up(prim: u32, count: u32, data: u32, stride: u32, fvf: u32) {
    unsafe { c_platform_draw_up(prim, count, data, stride, fvf) }
}

/// Vertex-buffer data as a guest address plus the buffer metadata.
pub fn buffer_data(obj: u32) -> Option<(u32, u32, i32, u32)> {
    let (mut size, mut is_index, mut format) = (0u32, 0i32, 0u32);
    // SAFETY: the C helper writes all three out-params and returns either NULL
    // or a pointer inside the resident 4 GiB guest mapping.
    let p = unsafe { c_buffer_data(obj, &mut size, &mut is_index, &mut format) };
    if p.is_null() { None } else { Some((guest_addr(p), size, is_index, format)) }
}

pub fn texture_by_name(name: &str) -> u32 {
    let Ok(text) = CString::new(name) else { return 0 };
    // SAFETY: `text` outlives the call; the C lookup only reads the string.
    unsafe { c_texture_by_name(text.as_ptr()) }
}

pub fn method_at(methods: *const Method, i: usize) -> Method {
    // SAFETY: C callers pass a static array of `count` method_t entries.
    unsafe { ptr::read_unaligned(methods.add(i)) }
}

pub fn native_register(func: Option<unsafe extern "C" fn()>, nargs: i32) -> u32 {
    crate::imports::native_register(func, nargs, "")
}

/* ------------------------------------------------------------ platform/SDL
 * SDL3 is linked into the binary, so the calls go straight to it.  The only
 * public struct read here is SDL_Surface (a documented, stable layout); event
 * decoding stays in C because `SDL_Event` is a union. */
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct OtoEvent {
    pub kind: i32, pub key: i32, pub x: f32, pub y: f32,
    pub button: i32, pub which: u32,
}

/// Prefix of `SDL_Surface`; only the read-only fields used by the bezels and
/// the screenshot path are named.
#[repr(C)]
pub struct SdlSurface {
    pub flags: u32,
    pub format: i32,
    pub w: i32,
    pub h: i32,
    pub pitch: i32,
    pub pixels: *mut c_void,
    pub refcount: i32,
    pub reserved: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SdlFRect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

#[repr(C)]
pub struct SdlAudioSpec { pub format: u16, pub channels: i32, pub freq: i32 }

const SDL_INIT_AUDIO: u32 = 0x10;
const SDL_INIT_VIDEO: u32 = 0x20;
const SDL_INIT_GAMEPAD: u32 = 0x2000;
const SDL_WINDOW_RESIZABLE: u32 = 0x20;
const SDL_WINDOW_HIGH_PIXEL_DENSITY: u32 = 0x2000;
const SDL_WINDOWPOS_CENTERED: i32 = 0x2FFF_0000u32 as i32;
const SDL_PIXELFORMAT_ARGB8888: i32 = 0x1636_2004;
const SDL_TEXTUREACCESS_STREAMING: i32 = 1;
const SDL_BLENDMODE_BLEND: i32 = 1;
const SDL_SCALEMODE_LINEAR: i32 = 1;
const SDL_AUDIO_S16LE: u16 = 0x8010;
const SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK: u32 = 0xFFFF_FFFF;

unsafe extern "C" {
    fn SDL_Init(flags: u32) -> bool;
    fn SDL_InitSubSystem(flags: u32) -> bool;
    fn SDL_Quit();
    fn SDL_GetError() -> *const c_char;
    fn SDL_CreateWindow(title: *const c_char, w: i32, h: i32, flags: u32) -> *mut c_void;
    fn SDL_DestroyWindow(win: *mut c_void);
    fn SDL_SetWindowSize(win: *mut c_void, w: i32, h: i32) -> bool;
    fn SDL_SetWindowFullscreen(win: *mut c_void, on: bool) -> bool;
    fn SDL_SetWindowPosition(win: *mut c_void, x: i32, y: i32) -> bool;
    fn SDL_GetWindowSizeInPixels(win: *mut c_void, w: *mut i32, h: *mut i32) -> bool;
    fn SDL_GetWindowSize(win: *mut c_void, w: *mut i32, h: *mut i32) -> bool;
    fn SDL_SetHint(name: *const c_char, value: *const c_char) -> bool;
    fn SDL_ResetHint(name: *const c_char) -> bool;
    fn SDL_CreateRenderer(win: *mut c_void, name: *const c_char) -> *mut c_void;
    fn SDL_DestroyRenderer(ren: *mut c_void);
    fn SDL_GetRendererName(ren: *mut c_void) -> *const c_char;
    fn SDL_SetRenderVSync(ren: *mut c_void, vsync: i32) -> bool;
    fn SDL_LoadPNG(path: *const c_char) -> *mut SdlSurface;
    fn SDL_ConvertSurface(surface: *mut SdlSurface, format: i32) -> *mut SdlSurface;
    fn SDL_DestroySurface(surface: *mut SdlSurface);
    fn SDL_CreateTextureFromSurface(ren: *mut c_void, surface: *mut SdlSurface) -> *mut c_void;
    fn SDL_SetTextureBlendMode(tex: *mut c_void, mode: i32) -> bool;
    fn SDL_SetTextureScaleMode(tex: *mut c_void, mode: i32) -> bool;
    fn SDL_CreateTexture(ren: *mut c_void, format: i32, access: i32, w: i32, h: i32) -> *mut c_void;
    fn SDL_DestroyTexture(tex: *mut c_void);
    fn SDL_UpdateTexture(tex: *mut c_void, rect: *const c_void, pixels: *const c_void, pitch: i32) -> bool;
    fn SDL_SetRenderDrawColor(ren: *mut c_void, r: u8, g: u8, b: u8, a: u8) -> bool;
    fn SDL_RenderClear(ren: *mut c_void) -> bool;
    fn SDL_RenderTexture(ren: *mut c_void, tex: *mut c_void, src: *const SdlFRect,
                         dst: *const SdlFRect) -> bool;
    fn SDL_RenderPresent(ren: *mut c_void);
    fn SDL_RenderReadPixels(ren: *mut c_void, rect: *const c_void) -> *mut SdlSurface;
    fn SDL_GetKeyboardState(numkeys: *mut i32) -> *const bool;
    fn SDL_GetScancodeFromKey(key: u32, modstate: *mut i32) -> u32;
    fn SDL_OpenGamepad(which: u32) -> *mut c_void;
    fn SDL_GetGamepadButton(pad: *mut c_void, button: i32) -> bool;
    fn SDL_GetGamepadAxis(pad: *mut c_void, axis: i32) -> i16;
    fn SDL_OpenAudioDeviceStream(devid: u32, spec: *const SdlAudioSpec,
                                 callback: *const c_void, userdata: *mut c_void) -> *mut c_void;
    fn SDL_ResumeAudioStreamDevice(stream: *mut c_void) -> bool;
    fn SDL_DestroyAudioStream(stream: *mut c_void);
    fn SDL_GetAudioStreamQueued(stream: *mut c_void) -> i32;
    fn SDL_PutAudioStreamData(stream: *mut c_void, data: *const c_void, len: i32) -> bool;
    fn SDL_Delay(ms: u32);
    fn SDL_WaitEventTimeout(event: *mut c_void, timeout_ms: i32) -> bool;
    fn oto_poll(out: *mut OtoEvent) -> i32;
    #[link_name = "render_dump_fb"] fn c_render_dump_fb(path: *const c_char);
    #[link_name = "movie_close"] fn c_movie_close();
    #[link_name = "win_request_quit"] fn c_win_request_quit();
}

pub fn sdl_init() -> bool {
    // SAFETY: SDL's usual init sequence; audio is optional.
    unsafe {
        if !SDL_Init(SDL_INIT_VIDEO | SDL_INIT_GAMEPAD) {
            return false;
        }
        SDL_InitSubSystem(SDL_INIT_AUDIO);
    }
    true
}
pub fn sdl_quit() { unsafe { SDL_Quit() } }
pub fn sdl_error() -> String {
    unsafe { CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned() }
}
pub fn window_create(w: i32, h: i32) -> *mut c_void {
    // SAFETY: title is a static string; SDL copies what it needs.
    unsafe {
        SDL_CreateWindow(c"Otomedius".as_ptr(), w, h,
                         SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY)
    }
}
pub fn window_destroy(win: *mut c_void) { unsafe { SDL_DestroyWindow(win) } }
pub fn window_set_size(win: *mut c_void, w: i32, h: i32) { unsafe { SDL_SetWindowSize(win, w, h) }; }
pub fn window_fullscreen(win: *mut c_void, on: bool) { unsafe { SDL_SetWindowFullscreen(win, on) }; }
pub fn window_center(win: *mut c_void) {
    unsafe { SDL_SetWindowPosition(win, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED) };
}
pub fn window_sizes(win: *mut c_void) -> (i32, i32, i32, i32) {
    let (mut pw, mut ph, mut lw, mut lh) = (0, 0, 0, 0);
    // SAFETY: four writable ints.
    unsafe {
        SDL_GetWindowSizeInPixels(win, &mut pw, &mut ph);
        SDL_GetWindowSize(win, &mut lw, &mut lh);
    }
    (pw, ph, lw, lh)
}
pub fn renderer_create(win: *mut c_void, driver: &str) -> *mut c_void {
    let Ok(text) = CString::new(driver) else { return ptr::null_mut() };
    // SAFETY: hint strings live for the call; SDL copies them.
    unsafe {
        SDL_SetHint(c"SDL_RENDER_DRIVER".as_ptr(), text.as_ptr());
        let mut r = SDL_CreateRenderer(win, ptr::null());
        if r.is_null() {
            SDL_ResetHint(c"SDL_RENDER_DRIVER".as_ptr());
            r = SDL_CreateRenderer(win, ptr::null());
        }
        if !r.is_null() {
            SDL_SetRenderVSync(r, 1);
        }
        r
    }
}
pub fn renderer_destroy(ren: *mut c_void) { unsafe { SDL_DestroyRenderer(ren) } }
pub fn renderer_name(ren: *mut c_void) -> String {
    // SAFETY: a live renderer returns a static name.
    unsafe { CStr::from_ptr(SDL_GetRendererName(ren)).to_string_lossy().into_owned() }
}
pub fn bezel_surface(path: &str) -> Option<(*mut c_void, i32, i32, i32, *const u8)> {
    let Ok(text) = CString::new(path) else { return None };
    // SAFETY: surface fields are read-only and the surface stays alive.
    unsafe {
        let surface = SDL_LoadPNG(text.as_ptr());
        if surface.is_null() { return None; }
        let argb = SDL_ConvertSurface(surface, SDL_PIXELFORMAT_ARGB8888);
        SDL_DestroySurface(surface);
        if argb.is_null() { return None; }
        Some((argb as *mut c_void, (*argb).w, (*argb).h, (*argb).pitch,
              (*argb).pixels as *const u8))
    }
}
pub fn bezel_texture(ren: *mut c_void, surface: *mut c_void) -> *mut c_void {
    // SAFETY: `surface` comes from `bezel_surface` and is consumed here.
    unsafe {
        let t = SDL_CreateTextureFromSurface(ren, surface as *mut SdlSurface);
        SDL_DestroySurface(surface as *mut SdlSurface);
        if !t.is_null() {
            SDL_SetTextureBlendMode(t, SDL_BLENDMODE_BLEND);
            SDL_SetTextureScaleMode(t, SDL_SCALEMODE_LINEAR);
        }
        t
    }
}
pub fn surface_destroy(s: *mut c_void) { unsafe { SDL_DestroySurface(s as *mut SdlSurface) } }
pub fn stream_texture(ren: *mut c_void, w: i32, h: i32) -> *mut c_void {
    // SAFETY: a streaming texture owned by the renderer.
    unsafe {
        let t = SDL_CreateTexture(ren, SDL_PIXELFORMAT_ARGB8888,
                                  SDL_TEXTUREACCESS_STREAMING, w, h);
        if !t.is_null() { SDL_SetTextureScaleMode(t, SDL_SCALEMODE_LINEAR); }
        t
    }
}
pub fn texture_destroy(tex: *mut c_void) { unsafe { SDL_DestroyTexture(tex) } }
pub fn texture_update(tex: *mut c_void, fb: &[u8], pitch: i32) {
    // SAFETY: `fb` holds the whole frame described by `pitch`.
    unsafe { SDL_UpdateTexture(tex, ptr::null(), fb.as_ptr() as *const c_void, pitch) };
}
pub fn present_frame(ren: *mut c_void, tex: *mut c_void, bezel: *mut c_void,
                     game: (f32, f32, f32, f32), art: (f32, f32, f32, f32),
                     overlay: bool, color: u32) {
    let g = SdlFRect { x: game.0, y: game.1, w: game.2, h: game.3 };
    let b = SdlFRect { x: art.0, y: art.1, w: art.2, h: art.3 };
    // SAFETY: all handles are live renderer objects.
    unsafe {
        SDL_SetRenderDrawColor(ren, ((color >> 16) & 0xFF) as u8,
                               ((color >> 8) & 0xFF) as u8, (color & 0xFF) as u8, 255);
        SDL_RenderClear(ren);
        if !bezel.is_null() && !overlay { SDL_RenderTexture(ren, bezel, ptr::null(), &b); }
        if !tex.is_null() {
            SDL_RenderTexture(ren, tex, ptr::null(),
                              if bezel.is_null() { ptr::null() } else { &g });
        }
        if !bezel.is_null() && overlay { SDL_RenderTexture(ren, bezel, ptr::null(), &b); }
        SDL_RenderPresent(ren);
    }
}
pub fn render_read(ren: *mut c_void) -> Option<(*mut c_void, i32, i32, i32, *const u8)> {
    // SAFETY: same surface ownership rules as `bezel_surface`.
    unsafe {
        let surface = SDL_RenderReadPixels(ren, ptr::null());
        if surface.is_null() { return None; }
        let argb = SDL_ConvertSurface(surface, SDL_PIXELFORMAT_ARGB8888);
        SDL_DestroySurface(surface);
        if argb.is_null() { return None; }
        Some((argb as *mut c_void, (*argb).w, (*argb).h, (*argb).pitch,
              (*argb).pixels as *const u8))
    }
}
pub fn poll() -> Option<OtoEvent> {
    let mut ev = OtoEvent::default();
    if unsafe { oto_poll(&mut ev) } != 0 { Some(ev) } else { None }
}
pub fn key_down(name: &str) -> bool {
    let key = match name {
        "up" => 0x4000_0092, "w" => 119, "down" => 0x4000_0091, "s" => 115,
        "left" => 0x4000_0090, "a" => 97, "right" => 0x4000_008F, "d" => 100,
        "z" => 122, "j" => 106, "x" => 120, "k" => 107,
        "c" => 99, "l" => 108, "v" => 118, "i" => 105,
        "return" => 13, "kp_enter" => 0x4000_00A8, "5" => 53, "6" => 54,
        "f1" => 0x4000_003A, "f2" => 0x4000_003B, "f3" => 0x4000_003C,
        _ => return false,
    };
    // SAFETY: SDL returns the process-wide keyboard state array.
    unsafe {
        let state = SDL_GetKeyboardState(ptr::null_mut());
        if state.is_null() {
            false
        } else {
            *state.add(SDL_GetScancodeFromKey(key, ptr::null_mut()) as usize)
        }
    }
}
pub fn gamepad_open(which: u32) -> *mut c_void { unsafe { SDL_OpenGamepad(which) } }
pub fn gamepad_button(pad: *mut c_void, button: i32) -> bool {
    unsafe { SDL_GetGamepadButton(pad, button) }
}
pub fn gamepad_axis(pad: *mut c_void, axis: i32) -> i32 {
    unsafe { SDL_GetGamepadAxis(pad, axis) as i32 }
}
pub fn platform_audio_stream(rate: i32, channels: i32) -> *mut c_void {
    let spec = SdlAudioSpec { format: SDL_AUDIO_S16LE, channels, freq: rate };
    // SAFETY: the stream owns its copy of the spec.
    unsafe {
        let s = SDL_OpenAudioDeviceStream(SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK, &spec,
                                          ptr::null(), ptr::null_mut());
        if !s.is_null() { SDL_ResumeAudioStreamDevice(s); }
        s
    }
}
pub fn platform_audio_stream_close(stream: *mut c_void) {
    unsafe { SDL_DestroyAudioStream(stream) }
}
pub fn audio_queued(stream: *mut c_void) -> i32 { unsafe { SDL_GetAudioStreamQueued(stream) } }
pub fn audio_put(stream: *mut c_void, data: &[u8]) {
    unsafe { SDL_PutAudioStreamData(stream, data.as_ptr() as *const c_void, data.len() as i32) };
}
pub fn sleep_ms(ms: i32) { unsafe { SDL_Delay(ms.max(0) as u32) } }
pub fn wait_event(ms: i32) { unsafe { SDL_WaitEventTimeout(ptr::null_mut(), ms) }; }

pub fn render_dump_fb(path: &str) {
    let Ok(text) = CString::new(path) else { return };
    unsafe { c_render_dump_fb(text.as_ptr()) }
}
pub fn movie_close() { unsafe { c_movie_close() } }
pub fn request_quit() { unsafe { c_win_request_quit() } }
pub fn read_touch_state() -> TouchState { read_touch() }
