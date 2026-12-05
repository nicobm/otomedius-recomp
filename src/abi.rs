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
    fn oto_audio_open(rate: i32, channels: i32) -> i32;
    fn oto_audio_write(data: *const u8, len: i32);
    fn oto_audio_close();
    fn oto_win_tick() -> u32;
    fn oto_font_init();
    fn oto_font_shutdown();
    fn oto_font_available() -> i32;
    fn oto_font_add_memory(data: *const u8, size: u64) -> i32;
    fn oto_font_create(height: i32, face: *const c_char) -> u32;
    fn oto_font_select(handle: u32);
    fn oto_font_destroy(handle: u32);
    fn oto_font_text_metrics(handle: u32, tm: u32) -> i32;
    fn oto_font_abc_widths(handle: u32, first: u32, last: u32, abc: u32) -> i32;
    fn oto_font_glyph_outline(h: u32, ch: u32, fmt: u32, gm: u32, cb: u32,
                              buf: u32, size: *mut u32) -> i32;
    fn oto_font_glyph_bitmap(h: u32, ch: u32, fmt: u32, gm: u32, cb: u32,
                             buf: u32, size: *mut u32) -> i32;
    fn oto_ft_init() -> i32;
    fn oto_ft_done();
    fn oto_ft_face_file(path: *const c_char) -> u64;
    fn oto_ft_face_mem(data: *const u8, size: i64) -> u64;
    fn oto_ft_done_face(h: u64);
    fn oto_ft_set_px(h: u64, px: u32) -> i32;
    fn oto_ft_char_index(h: u64, ch: u32) -> u32;
    fn oto_ft_load(h: u64, gi: u32, flags: i32) -> i32;
    fn oto_ft_load_char(h: u64, ch: u32, flags: i32) -> i32;
    fn oto_ft_metrics(h: u64, out: *mut FtMetrics);
    fn oto_ft_bitmap(h: u64, out: *mut FtBitmap);
    fn oto_ft_decompose(h: u64, mv: FtMove, ln: FtLine, cn: FtConic,
                        cb: FtCubic, user: *mut c_void) -> i32;
    fn oto_cpu_ebp() -> u32;
    fn oto_cpu_ecx() -> u32;
    fn oto_cpu_ebx() -> u32;
    fn oto_cpu_esi() -> u32;
    fn oto_cpu_edi() -> u32;
    fn oto_cpu_set_eax(v: u32);
    fn oto_cpu_set_ebp(v: u32);
    fn oto_cpu_set_ebx(v: u32);
    fn oto_cpu_set_esi(v: u32);
    fn oto_cpu_set_edi(v: u32);
    fn oto_render_presents() -> u32;
    fn oto_call_stdcall(target: u32, args: *const u32, nargs: i32) -> u32;
    fn oto_fake_model_iface() -> u32;
    fn oto_render_framebuffer_guest() -> u32;
    fn oto_render_framebuffer(w: *mut i32, h: *mut i32) -> *const u8;
    fn oto_texture_argb(obj: u32, w: *mut u32, h: *mut u32) -> u32;
    fn oto_strdup_c(text: *const c_char) -> *mut c_char;
    fn oto_thread_begin(start: u32, param: u32, stack_top: u32, teb: u32);
    fn oto_thread_exit();
    fn oto_tls_set(idx: u32, v: u32);
    fn oto_tls_get(idx: u32) -> u32;
    fn oto_clock_ms() -> u64;
    fn oto_clock_us() -> u64;
    fn oto_filetime() -> u64;
    fn oto_thread_id() -> u32;
    fn oto_iconv(from: *const c_char, to: *const c_char, src: *const u8,
                 srclen: usize, dst: *mut u8, dstlen: usize) -> isize;
    fn oto_com_create_named(name: *const c_char, methods: *const Method,
                            count: i32, extra: u32) -> u32;
    fn oto_install_fault_handler();
    fn oto_find_game_dir(out: *mut c_char, cap: usize) -> i32;
    fn oto_start_watchdog();
    #[link_name = "win_set_game_dir"]
    fn oto_set_game_dir(path: *const c_char);
    #[link_name = "x86_mem_init"]
    fn oto_mem_init() -> i32;
    #[link_name = "x86_load_image"]
    fn oto_load_image(path: *const c_char) -> i32;
    #[link_name = "g_verbose"]
    static G_VERBOSE: i32;
    #[link_name = "game_config_load"]
    fn oto_config_load();
    #[link_name = "game_state_init"]
    fn oto_state_init();
    #[link_name = "platform_init"]
    fn oto_platform_init() -> i32;
    #[link_name = "platform_shutdown"]
    fn oto_platform_shutdown();
    #[link_name = "dsound_shutdown"]
    fn oto_dsound_shutdown();
    #[link_name = "x86_stack_top"]
    fn oto_stack_top() -> u32;
    #[link_name = "x86_entry_address"]
    fn oto_entry_address() -> u32;
    #[link_name = "x86_run"]
    fn oto_run();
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

pub fn mem_u64(addr: u32) -> u64 {
    // SAFETY: eight bytes inside the resident guest mapping.
    unsafe { ptr::read_unaligned(oto_mem().add(addr as usize) as *const u64) }
}

pub fn mem_set_u64(addr: u32, value: u64) {
    // SAFETY: eight bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(oto_mem().add(addr as usize) as *mut u64, value) }
}

pub fn mem_set_f64(addr: u32, value: f64) {
    // SAFETY: eight bytes inside the resident guest mapping.
    unsafe { ptr::write_unaligned(oto_mem().add(addr as usize) as *mut f64, value) }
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

/* ---------------------------------------------------------- CPU registers
 * Field accessors for the dispatcher and diagnostics.  They never hold a Rust
 * reference across a call into generated/native code, so re-entry through
 * `x86_cpu()` stays sound. */
unsafe extern "C" {
    fn oto_cpu_edx() -> u32;
    fn oto_cpu_cont() -> u16;
    fn oto_cpu_set_cont(v: u16);
    fn oto_cpu_entry_esp() -> u32;
    fn oto_cpu_set_entry_esp(v: u32);
    fn oto_cpu_esp_check() -> u8;
    fn oto_cpu_set_esp_check(v: u8);
    fn oto_cpu_idx_get() -> i32;
    fn oto_cpu_idx_set(v: i32);
}

pub fn cpu_edx() -> u32 { unsafe { oto_cpu_edx() } }
pub fn cpu_cont() -> u16 { unsafe { oto_cpu_cont() } }
pub fn cpu_set_cont(v: u16) { unsafe { oto_cpu_set_cont(v) } }
pub fn cpu_entry_esp() -> u32 { unsafe { oto_cpu_entry_esp() } }
pub fn cpu_set_entry_esp(v: u32) { unsafe { oto_cpu_set_entry_esp(v) } }
pub fn cpu_esp_check() -> u8 { unsafe { oto_cpu_esp_check() } }
pub fn cpu_set_esp_check(v: u8) { unsafe { oto_cpu_set_esp_check(v) } }
pub fn cpu_idx_get() -> i32 { unsafe { oto_cpu_idx_get() } }
pub fn cpu_idx_set(v: i32) { unsafe { oto_cpu_idx_set(v) } }

pub fn emu_alloc(size: u32) -> u32 {
    // SAFETY: the C allocator returns aligned guest memory.
    unsafe { oto_emu_alloc(size) }
}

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
    unsafe { oto_mem().add(addr as usize) }
}

pub fn guest_addr(p: *const u8) -> u32 {
    // SAFETY: `p` points inside the guest mapping.
    unsafe { p.offset_from(oto_mem()) as u32 }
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

pub fn win_tick() -> u32 {
    // SAFETY: the platform tick counter has no preconditions.
    unsafe { oto_win_tick() }
}

pub fn font_init() { unsafe { oto_font_init() } }
pub fn font_shutdown() { unsafe { oto_font_shutdown() } }
pub fn font_available() -> bool { unsafe { oto_font_available() != 0 } }

pub fn font_add_memory(data: &[u8]) -> bool {
    // SAFETY: the font backend reads `size` bytes from `data` synchronously.
    unsafe { oto_font_add_memory(data.as_ptr(), data.len() as u64) != 0 }
}

pub fn font_create(height: i32, face: &str) -> u32 {
    let Ok(name) = CString::new(face) else { return 0 };
    // SAFETY: `name` outlives the call; the backend copies what it needs.
    unsafe { oto_font_create(height, name.as_ptr()) }
}

pub fn font_select(handle: u32) { unsafe { oto_font_select(handle) } }
pub fn font_destroy(handle: u32) { unsafe { oto_font_destroy(handle) } }

pub fn font_text_metrics(handle: u32, tm: u32) -> bool {
    unsafe { oto_font_text_metrics(handle, tm) != 0 }
}

pub fn font_abc_widths(handle: u32, first: u32, last: u32, abc: u32) -> bool {
    unsafe { oto_font_abc_widths(handle, first, last, abc) != 0 }
}

pub fn ft_init() -> bool { unsafe { oto_ft_init() != 0 } }
pub fn ft_done() { unsafe { oto_ft_done() } }
pub fn ft_face_file(path: &str) -> u64 {
    let Ok(text) = CString::new(path) else { return 0 };
    unsafe { oto_ft_face_file(text.as_ptr()) }
}
pub fn ft_face_mem(data: &[u8]) -> u64 {
    unsafe { oto_ft_face_mem(data.as_ptr(), data.len() as i64) }
}
pub fn ft_done_face(h: u64) { unsafe { oto_ft_done_face(h) } }
pub fn ft_set_px(h: u64, px: u32) -> bool { unsafe { oto_ft_set_px(h, px) != 0 } }
pub fn ft_char_index(h: u64, ch: u32) -> u32 { unsafe { oto_ft_char_index(h, ch) } }
pub fn ft_load(h: u64, gi: u32, flags: i32) -> bool { unsafe { oto_ft_load(h, gi, flags) != 0 } }
pub fn ft_load_char(h: u64, ch: u32, flags: i32) -> bool { unsafe { oto_ft_load_char(h, ch, flags) != 0 } }
pub fn ft_metrics(h: u64) -> FtMetrics {
    let mut out = FtMetrics::default();
    unsafe { oto_ft_metrics(h, &mut out) };
    out
}
pub fn ft_bitmap(h: u64) -> FtBitmap {
    let mut out = FtBitmap::default();
    unsafe { oto_ft_bitmap(h, &mut out) };
    out
}
pub unsafe fn ft_decompose(h: u64, mv: FtMove, ln: FtLine, cn: FtConic,
                           cb: FtCubic, user: *mut c_void) -> bool {
    unsafe { oto_ft_decompose(h, mv, ln, cn, cb, user) != 0 }
}

pub fn font_glyph_outline(h: u32, ch: u32, fmt: u32, gm: u32, cb: u32,
                          buf: u32, size: &mut u32) -> i32 {
    unsafe { oto_font_glyph_outline(h, ch, fmt, gm, cb, buf, size) }
}

pub fn font_glyph_bitmap(h: u32, ch: u32, fmt: u32, gm: u32, cb: u32,
                         buf: u32, size: &mut u32) -> i32 {
    unsafe { oto_font_glyph_bitmap(h, ch, fmt, gm, cb, buf, size) }
}

pub fn install_fault_handler() { unsafe { oto_install_fault_handler() } }
pub fn find_game_dir(out: *mut c_char, cap: usize) -> i32 {
    unsafe { oto_find_game_dir(out, cap) }
}
pub fn start_watchdog() { unsafe { oto_start_watchdog() } }
pub fn set_game_dir(path: &str) {
    let Ok(text) = CString::new(path) else { return };
    unsafe { oto_set_game_dir(text.as_ptr()) }
}
pub fn mem_init() -> i32 { unsafe { oto_mem_init() } }
pub fn load_image(path: &str) -> i32 {
    let Ok(text) = CString::new(path) else { return -1 };
    unsafe { oto_load_image(text.as_ptr()) }
}
pub fn config_load() { unsafe { oto_config_load() } }
/// The C logger's verbosity level (`g_verbose` in `rust_abi.c`).
pub fn verbose() -> i32 { unsafe { G_VERBOSE } }
pub fn state_init() { unsafe { oto_state_init() } }
pub fn platform_init() -> i32 { unsafe { oto_platform_init() } }
pub fn platform_shutdown() { unsafe { oto_platform_shutdown() } }
pub fn dsound_shutdown() { unsafe { oto_dsound_shutdown() } }
pub fn stack_top() -> u32 { unsafe { oto_stack_top() } }
pub fn entry_address() -> u32 { unsafe { oto_entry_address() } }
pub fn run() { unsafe { oto_run() } }

pub fn cpu_ebp() -> u32 { unsafe { oto_cpu_ebp() } }
pub fn cpu_ecx() -> u32 { unsafe { oto_cpu_ecx() } }
pub fn cpu_ebx() -> u32 { unsafe { oto_cpu_ebx() } }
pub fn cpu_esi() -> u32 { unsafe { oto_cpu_esi() } }
pub fn cpu_edi() -> u32 { unsafe { oto_cpu_edi() } }
pub fn cpu_set_eax(v: u32) { unsafe { oto_cpu_set_eax(v) } }
pub fn cpu_set_ebp(v: u32) { unsafe { oto_cpu_set_ebp(v) } }
pub fn cpu_set_ebx(v: u32) { unsafe { oto_cpu_set_ebx(v) } }
pub fn cpu_set_esi(v: u32) { unsafe { oto_cpu_set_esi(v) } }
pub fn cpu_set_edi(v: u32) { unsafe { oto_cpu_set_edi(v) } }

pub fn render_presents() -> u32 { unsafe { oto_render_presents() } }

pub fn call_stdcall(target: u32, args: &[u32]) -> u32 {
    // SAFETY: `args` lives for the call; the C runtime reads `nargs` words.
    unsafe { oto_call_stdcall(target, args.as_ptr(), args.len() as i32) }
}

pub fn fake_model_iface() -> u32 { unsafe { oto_fake_model_iface() } }

pub fn framebuffer_guest() -> u32 { unsafe { oto_render_framebuffer_guest() } }
pub fn framebuffer_ptr() -> Option<(usize, u32, u32)> {
    let mut w = 0i32;
    let mut h = 0i32;
    let p = unsafe { oto_render_framebuffer(&mut w, &mut h) };
    if p.is_null() { None } else { Some((p as usize, w.max(0) as u32, h.max(0) as u32)) }
}

pub fn framebuffer() -> Option<(u32, u32)> {
    let mut w = 0i32;
    let mut h = 0i32;
    // SAFETY: the renderer writes dimensions and returns a guest framebuffer.
    let _p = unsafe { oto_render_framebuffer(&mut w, &mut h) };
    Some((w.max(0) as u32, h.max(0) as u32))
}

pub fn texture_argb(obj: u32) -> Option<(u32, u32, u32)> {
    crate::d3d9_objects::texture_argb(obj)
}

pub fn strdup_c(text: &CStr) -> *mut c_char { unsafe { oto_strdup_c(text.as_ptr()) } }

pub fn clock_ms() -> u64 { unsafe { oto_clock_ms() } }
pub fn clock_us() -> u64 { unsafe { oto_clock_us() } }
pub fn filetime() -> u64 { unsafe { oto_filetime() } }
pub fn thread_id() -> u32 { unsafe { oto_thread_id() } }

pub fn thread_begin(start: u32, param: u32, stack_top: u32, teb: u32) {
    unsafe { oto_thread_begin(start, param, stack_top, teb) }
}
pub fn thread_exit() { unsafe { oto_thread_exit() } }
pub fn tls_set(idx: u32, v: u32) { unsafe { oto_tls_set(idx, v) } }
pub fn tls_get(idx: u32) -> u32 { unsafe { oto_tls_get(idx) } }

/// Convert between codepages using libc iconv. `from`/`to` are iconv names.
/// Returns bytes written into `dst`, or -1 on failure.
pub fn iconv(from: &str, to: &str, src: &[u8], dst: &mut [u8]) -> isize {
    let Ok(a) = CString::new(from) else { return -1 };
    let Ok(b) = CString::new(to) else { return -1 };
    unsafe { oto_iconv(a.as_ptr(), b.as_ptr(), src.as_ptr(), src.len(),
                       dst.as_mut_ptr(), dst.len()) }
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
    let Ok(text) = CString::new(name) else { return 0 };
    // SAFETY: `methods` lives for the call; the C side copies the vtable.
    let obj = unsafe { oto_com_create_named(text.as_ptr(), methods.as_ptr(), methods.len() as i32, extra) };
    if std::env::var_os("OTOMEDIUS_COMDBG").is_some() {
        let vt = unsafe { ptr::read_unaligned(oto_mem().add(obj as usize) as *const u32) };
        let m18 = unsafe { ptr::read_unaligned(oto_mem().add(vt.wrapping_add(0x48) as usize) as *const u32) };
        log(&format!("com: {name} obj={obj:08x} vt={vt:08x} m18={m18:08x}"));
    }
    obj
}

/// Read a DirectSound buffer object from guest memory.
pub fn dsbuffer(addr: u32) -> DsBuffer {
    // SAFETY: the object lives inside the resident guest mapping.
    unsafe { ptr::read_unaligned(oto_mem().add(addr as usize) as *const DsBuffer) }
}

pub fn set_dsbuffer(addr: u32, value: &DsBuffer) {
    // SAFETY: see `dsbuffer`.
    unsafe { ptr::write_unaligned(oto_mem().add(addr as usize) as *mut DsBuffer, *value) }
}

macro_rules! guest_struct {
    ($read:ident, $write:ident, $ty:ty) => {
        pub fn $read(addr: u32) -> $ty {
            // SAFETY: the object lives inside the resident guest mapping.
            unsafe { ptr::read_unaligned(oto_mem().add(addr as usize) as *const $ty) }
        }
        pub fn $write(addr: u32, value: &$ty) {
            // SAFETY: see the matching read function.
            unsafe { ptr::write_unaligned(oto_mem().add(addr as usize) as *mut $ty, *value) }
        }
    };
}
guest_struct!(read_texture, write_texture, TextureObj);
guest_struct!(read_buffer, write_buffer, BufferObj);
guest_struct!(read_surface, write_surface, SurfaceObj);
guest_struct!(read_shader, write_shader, ShaderObj);


pub fn audio_open(rate: i32, channels: i32) -> i32 {
    // SAFETY: the SDL audio backend is initialised by the platform layer.
    unsafe { oto_audio_open(rate, channels) }
}

pub fn audio_write(data: &[u8]) {
    // SAFETY: the C backend copies `len` bytes from `data` synchronously.
    unsafe { oto_audio_write(data.as_ptr(), data.len() as i32) }
}

pub fn audio_close() {
    // SAFETY: closes the SDL audio device if it was opened.
    unsafe { oto_audio_close() }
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

/* ------------------------------------------------------------ platform/SDL */
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct OtoEvent {
    pub kind: i32, pub key: i32, pub x: f32, pub y: f32,
    pub button: i32, pub which: u32,
}

unsafe extern "C" {
    fn oto_sdl_init() -> i32;
    fn oto_sdl_quit();
    fn oto_sdl_error() -> *const c_char;
    fn oto_window_create(w: i32, h: i32) -> *mut c_void;
    fn oto_window_destroy(win: *mut c_void);
    fn oto_window_set_size(win: *mut c_void, w: i32, h: i32);
    fn oto_window_fullscreen(win: *mut c_void, on: i32);
    fn oto_window_center(win: *mut c_void);
    fn oto_window_sizes(win: *mut c_void, pw: *mut i32, ph: *mut i32, lw: *mut i32, lh: *mut i32);
    fn oto_renderer_create(win: *mut c_void, driver: *const c_char) -> *mut c_void;
    fn oto_renderer_destroy(ren: *mut c_void);
    fn oto_renderer_name(ren: *mut c_void) -> *const c_char;
    fn oto_bezel_surface(path: *const c_char, w: *mut i32, h: *mut i32,
                         pitch: *mut i32, px: *mut *const u8) -> *mut c_void;
    fn oto_bezel_texture(ren: *mut c_void, surface: *mut c_void) -> *mut c_void;
    fn oto_surface_destroy(surface: *mut c_void);
    fn oto_stream_texture(ren: *mut c_void, w: i32, h: i32) -> *mut c_void;
    fn oto_texture_destroy(tex: *mut c_void);
    fn oto_texture_update(tex: *mut c_void, fb: *const u8, w: i32, pitch: i32);
    fn oto_present_frame(ren: *mut c_void, tex: *mut c_void, bezel: *mut c_void,
                         gx: f32, gy: f32, gw: f32, gh: f32,
                         bx: f32, by: f32, bw: f32, bh: f32,
                         overlay: i32, color: u32);
    fn oto_render_read(ren: *mut c_void, w: *mut i32, h: *mut i32,
                       pitch: *mut i32, px: *mut *const u8) -> *mut c_void;
    fn oto_poll(out: *mut OtoEvent) -> i32;
    fn oto_key_down(name: *const c_char) -> i32;
    fn oto_gamepad_open(which: u32) -> *mut c_void;
    fn oto_gamepad_button(pad: *mut c_void, button: i32) -> i32;
    fn oto_gamepad_axis(pad: *mut c_void, axis: i32) -> i32;
    fn oto_audio_open_stream(rate: i32, channels: i32) -> *mut c_void;
    fn oto_audio_close_stream(stream: *mut c_void);
    fn oto_audio_queued(stream: *mut c_void) -> i32;
    fn oto_audio_put(stream: *mut c_void, data: *const u8, len: i32);
    fn oto_sleep_ms(ms: i32);
    fn oto_wait_event(ms: i32) -> i32;
    #[link_name = "render_dump_fb"] fn c_render_dump_fb(path: *const c_char);
    #[link_name = "movie_close"] fn c_movie_close();
    #[link_name = "win_request_quit"] fn c_win_request_quit();
}

pub fn sdl_init() -> bool { unsafe { oto_sdl_init() == 0 } }
pub fn sdl_quit() { unsafe { oto_sdl_quit() } }
pub fn sdl_error() -> String {
    unsafe { CStr::from_ptr(oto_sdl_error()).to_string_lossy().into_owned() }
}
pub fn window_create(w: i32, h: i32) -> *mut c_void { unsafe { oto_window_create(w, h) } }
pub fn window_destroy(win: *mut c_void) { unsafe { oto_window_destroy(win) } }
pub fn window_set_size(win: *mut c_void, w: i32, h: i32) { unsafe { oto_window_set_size(win, w, h) } }
pub fn window_fullscreen(win: *mut c_void, on: bool) { unsafe { oto_window_fullscreen(win, i32::from(on)) } }
pub fn window_center(win: *mut c_void) { unsafe { oto_window_center(win) } }
pub fn window_sizes(win: *mut c_void) -> (i32, i32, i32, i32) {
    let (mut pw, mut ph, mut lw, mut lh) = (0, 0, 0, 0);
    unsafe { oto_window_sizes(win, &mut pw, &mut ph, &mut lw, &mut lh) }
    (pw, ph, lw, lh)
}
pub fn renderer_create(win: *mut c_void, driver: &str) -> *mut c_void {
    let Ok(text) = CString::new(driver) else { return ptr::null_mut() };
    unsafe { oto_renderer_create(win, text.as_ptr()) }
}
pub fn renderer_destroy(ren: *mut c_void) { unsafe { oto_renderer_destroy(ren) } }
pub fn renderer_name(ren: *mut c_void) -> String {
    unsafe { CStr::from_ptr(oto_renderer_name(ren)).to_string_lossy().into_owned() }
}
pub fn bezel_surface(path: &str) -> Option<(*mut c_void, i32, i32, i32, *const u8)> {
    let Ok(text) = CString::new(path) else { return None };
    let (mut w, mut h, mut pitch, mut px) = (0, 0, 0, ptr::null());
    let surface = unsafe { oto_bezel_surface(text.as_ptr(), &mut w, &mut h, &mut pitch, &mut px) };
    if surface.is_null() { None } else { Some((surface, w, h, pitch, px)) }
}
pub fn bezel_texture(ren: *mut c_void, surface: *mut c_void) -> *mut c_void {
    unsafe { oto_bezel_texture(ren, surface) }
}
pub fn surface_destroy(s: *mut c_void) { unsafe { oto_surface_destroy(s) } }
pub fn stream_texture(ren: *mut c_void, w: i32, h: i32) -> *mut c_void {
    unsafe { oto_stream_texture(ren, w, h) }
}
pub fn texture_destroy(tex: *mut c_void) { unsafe { oto_texture_destroy(tex) } }
pub fn texture_update(tex: *mut c_void, fb: &[u8], pitch: i32) {
    unsafe { oto_texture_update(tex, fb.as_ptr(), fb.len() as i32 / pitch.max(1), pitch) }
}
pub fn present_frame(ren: *mut c_void, tex: *mut c_void, bezel: *mut c_void,
                     game: (f32, f32, f32, f32), art: (f32, f32, f32, f32),
                     overlay: bool, color: u32) {
    unsafe { oto_present_frame(ren, tex, bezel, game.0, game.1, game.2, game.3,
                              art.0, art.1, art.2, art.3, i32::from(overlay), color) }
}
pub fn render_read(ren: *mut c_void) -> Option<(*mut c_void, i32, i32, i32, *const u8)> {
    let (mut w, mut h, mut pitch, mut px) = (0, 0, 0, ptr::null());
    let surface = unsafe { oto_render_read(ren, &mut w, &mut h, &mut pitch, &mut px) };
    if surface.is_null() { None } else { Some((surface, w, h, pitch, px)) }
}
pub fn poll() -> Option<OtoEvent> {
    let mut ev = OtoEvent::default();
    if unsafe { oto_poll(&mut ev) } != 0 { Some(ev) } else { None }
}
pub fn key_down(name: &str) -> bool {
    let Ok(text) = CString::new(name) else { return false };
    unsafe { oto_key_down(text.as_ptr()) != 0 }
}
pub fn gamepad_open(which: u32) -> *mut c_void { unsafe { oto_gamepad_open(which) } }
pub fn gamepad_button(pad: *mut c_void, button: i32) -> bool { unsafe { oto_gamepad_button(pad, button) != 0 } }
pub fn gamepad_axis(pad: *mut c_void, axis: i32) -> i32 { unsafe { oto_gamepad_axis(pad, axis) } }
pub fn platform_audio_stream(rate: i32, channels: i32) -> *mut c_void { unsafe { oto_audio_open_stream(rate, channels) } }
pub fn platform_audio_stream_close(stream: *mut c_void) { unsafe { oto_audio_close_stream(stream) } }
pub fn audio_queued(stream: *mut c_void) -> i32 { unsafe { oto_audio_queued(stream) } }
pub fn audio_put(stream: *mut c_void, data: &[u8]) { unsafe { oto_audio_put(stream, data.as_ptr(), data.len() as i32) } }
pub fn sleep_ms(ms: i32) { unsafe { oto_sleep_ms(ms) } }
pub fn wait_event(ms: i32) { unsafe { oto_wait_event(ms) }; }

pub fn render_dump_fb(path: &str) {
    let Ok(text) = CString::new(path) else { return };
    unsafe { c_render_dump_fb(text.as_ptr()) }
}
pub fn movie_close() { unsafe { c_movie_close() } }
pub fn request_quit() { unsafe { c_win_request_quit() } }
pub fn read_touch_state() -> TouchState { let mut out = TouchState::default(); unsafe { oto_read_touch(&mut out) }; out }
