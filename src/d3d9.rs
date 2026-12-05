//! Direct3D 9 façade: Rust translation of the original `d3d9` module.
//! COM objects live in guest memory; method calls arrive as native thunks.

#![forbid(unsafe_code)]

use crate::abi::{self, Method};
use std::ffi::c_char;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

const RT_OFF: u32 = 120;
const VIEWPORT_OFF: u32 = 96;
const TEXTURES_OFF: u32 = 32;

struct DevState { present: bool, width: u32, height: u32, scene: bool }

static DEV_STATE: OnceLock<Mutex<DevState>> = OnceLock::new();
fn dev_state() -> &'static Mutex<DevState> {
    DEV_STATE.get_or_init(|| Mutex::new(DevState { present: false, width: 0, height: 0, scene: false }))
}

struct VtEntry { ptr: usize, count: u32, vt: u32, name: String }
static VTS: OnceLock<Mutex<Vec<VtEntry>>> = OnceLock::new();
fn vts() -> &'static Mutex<Vec<VtEntry>> { VTS.get_or_init(|| Mutex::new(Vec::new())) }
static OBJ_BUMP: Mutex<u32> = Mutex::new(0x6000_0000);

fn arg(i: i32) -> u32 { abi::arg32(i) }
fn ret(v: u32) { abi::ret32(v) }
fn log(msg: &str) { abi::log(msg) }
fn warn_once(what: &str, args: &[u32]) {
    static SEEN: Mutex<[bool; 16]> = Mutex::new([false; 16]);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let index = what.as_bytes().iter().map(|b| *b as usize).sum::<usize>() % 16;
    if !seen[index] {
        seen[index] = true;
        eprintln!("d3d9: UNIMPLEMENTED {what} args {}",
                  args.iter().map(|a| format!("{a:08x}")).collect::<Vec<_>>().join(" "));
    }
}

pub(crate) fn emu_alloc(size: u32) -> u32 {
    let size = (size + 15) & !15;
    let mut bump = OBJ_BUMP.lock().unwrap_or_else(|e| e.into_inner());
    let p = *bump;
    *bump = bump.wrapping_add(size);
    abi::mem_zero(p, size as usize);
    p
}

pub(crate) fn com_create_named(name: &str, methods: *const Method,
                               count: i32, extra: u32) -> u32 {
    let ptr = methods as usize;
    let mut cache = vts().lock().unwrap_or_else(|e| e.into_inner());
    for entry in cache.iter() {
        if entry.ptr == ptr && entry.count == count as u32 { return com_object(entry.vt, extra); }
    }
    let vt = emu_alloc(count as u32 * 4);
    for i in 0..count.max(0) as usize {
        let m = abi::method_at(methods, i);
        abi::mem_set_u32(vt + i as u32 * 4, abi::native_register(m.func, m.nargs));
    }
    if cache.len() < 64 { cache.push(VtEntry { ptr, count: count as u32, vt, name: name.to_owned() }); }
    com_object(vt, extra)
}

fn com_object(vt: u32, extra: u32) -> u32 {
    let obj = emu_alloc(8 + extra);
    abi::mem_set_u32(obj, vt);
    abi::mem_set_u32(obj + 4, 1);
    obj
}

pub(crate) fn com_create(methods: *const Method, count: i32, extra: u32) -> u32 {
    com_create_named("COM", methods, count, extra)
}

pub(crate) fn com_create_unused(methods: *const Method, count: i32, extra: u32) -> u32 {
    let vt = emu_alloc(count as u32 * 4);
    for i in 0..count.max(0) as usize {
        let m = abi::method_at(methods, i);
        abi::mem_set_u32(vt + i as u32 * 4, abi::native_register(m.func, m.nargs));
    }
    com_object(vt, extra)
}

pub(crate) fn com_vtable(obj: u32) -> u32 { abi::mem_u32(obj) }
pub(crate) fn com_refcount(obj: u32) -> u32 { abi::mem_u32(obj + 4) }

pub(crate) fn com_method_name(thunk: u32) -> Option<String> {
    let cache = vts().lock().unwrap_or_else(|e| e.into_inner());
    for entry in cache.iter() {
        for i in 0..entry.count {
            if abi::mem_u32(entry.vt + i * 4) == thunk {
                return Some(format!("{}[{}]", entry.name, i));
            }
        }
    }
    None
}

pub(crate) fn create_device(w: u32, h: u32) -> u32 {
    let obj = com_create_named("IDirect3DDevice9", DEVICE_METHODS.as_ptr(),
                               DEVICE_METHODS.len() as i32, 128);
    for (i, v) in [w, h, w, h].iter().enumerate() {
        abi::mem_set_u32(obj + VIEWPORT_OFF + (i as u32 + 2) * 4, *v);
    }
    {
        let mut state = dev_state().lock().unwrap_or_else(|e| e.into_inner());
        state.present = true; state.width = w; state.height = h;
    }
    abi::render_init(w, h);
    ret(0);
    obj
}

pub(crate) fn k_d9_queryinterface() { ret(0); }
pub(crate) fn k_d9_addref() { ret(2); }
pub(crate) fn k_d9_release() { ret(0); }
pub(crate) fn k_d9_registersoftwaredevice() { ret(0x8876086Au32); }
pub(crate) fn k_d9_getadaptercount() { ret(1); }
pub(crate) fn k_d9_getadaptermodecount() { ret(1); }
pub(crate) fn k_d9_checkdevicetype() { ret(0); }
pub(crate) fn k_d9_checkdeviceformat() { ret(0); }
pub(crate) fn k_d9_checkdevicemultisampletype() { ret(0); }
pub(crate) fn k_d9_checkdepthstencilmatch() { ret(0); }
pub(crate) fn k_d9_checkdeviceformatconversion() { ret(0); }
pub(crate) fn k_d9_getdevicecaps2() { ret(0); }
pub(crate) fn k_d9_getadaptermonitor() { ret(0x00010001u32); }
pub(crate) fn k_dev_queryinterface() { ret(0); }
pub(crate) fn k_dev_addref() { ret(2); }
pub(crate) fn k_dev_release() { ret(0); }
pub(crate) fn k_dev_testcooperativelevel() { ret(0); }
pub(crate) fn k_dev_getavailabletexturemem() { ret(64u32 * 1024u32 * 1024u32); }
pub(crate) fn k_dev_evictmanagedresources() { ret(0); }
pub(crate) fn k_dev_getdirect3d() { ret(0); }
pub(crate) fn k_dev_getdevicecaps() { ret(0); }
pub(crate) fn k_dev_getdisplaymode() { ret(0); }
pub(crate) fn k_dev_getcreationparameters() { ret(0); }
pub(crate) fn k_dev_setcursorproperties() { ret(0); }
pub(crate) fn k_dev_setcursorposition() { ret(0); }
pub(crate) fn k_dev_showcursor() { ret(0); }
pub(crate) fn k_dev_createadditionalswapchain() { ret(0x8876086Cu32); }
pub(crate) fn k_dev_getswapchain() { ret(0); }
pub(crate) fn k_dev_getnumberofswapchains() { ret(1); }
pub(crate) fn k_dev_getrasterstatus() { ret(0); }
pub(crate) fn k_dev_setdialogboxmode() { ret(0); }
pub(crate) fn k_dev_setgammaramp() { ret(0); }
pub(crate) fn k_dev_getgammaramp() { ret(0); }
pub(crate) fn k_dev_createvolumetexture() { ret(0x8876086Au32); }
pub(crate) fn k_dev_createcubetexture() { ret(0x8876086Au32); }
pub(crate) fn k_dev_updatetexture() { ret(0); }
pub(crate) fn k_dev_getfrontbufferdata() { ret(0); }
pub(crate) fn k_dev_setdepthstencilsurface() { ret(0); }
pub(crate) fn k_dev_getdepthstencilsurface() { ret(0); }
pub(crate) fn k_dev_multiplytransform() { ret(0); }
pub(crate) fn k_dev_setmaterial() { ret(0); }
pub(crate) fn k_dev_getmaterial() { ret(0); }
pub(crate) fn k_dev_setlight() { ret(0); }
pub(crate) fn k_dev_getlight() { ret(0); }
pub(crate) fn k_dev_lightenable() { ret(0); }
pub(crate) fn k_dev_getlightenable() { ret(0); }
pub(crate) fn k_dev_setclipplane() { ret(0); }
pub(crate) fn k_dev_getclipplane() { ret(0); }
pub(crate) fn k_dev_getrenderstate() { ret(0); }
pub(crate) fn k_dev_createstateblock() { ret(0); }
pub(crate) fn k_dev_beginstateblock() { ret(0); }
pub(crate) fn k_dev_endstateblock() { ret(0); }
pub(crate) fn k_dev_setclipstatus() { ret(0); }
pub(crate) fn k_dev_getclipstatus() { ret(0); }
pub(crate) fn k_dev_gettexture() { ret(0); }
pub(crate) fn k_dev_gettexturestagestate() { ret(0); }
pub(crate) fn k_dev_getsamplerstate() { ret(0); }
pub(crate) fn k_dev_validatedevice() { ret(0); }
pub(crate) fn k_dev_setpaletteentries() { ret(0); }
pub(crate) fn k_dev_getpaletteentries() { ret(0); }
pub(crate) fn k_dev_setcurrenttexturepalette() { ret(0); }
pub(crate) fn k_dev_getcurrenttexturepalette() { ret(0); }
pub(crate) fn k_dev_getscissorrect() { ret(0); }
pub(crate) fn k_dev_setsoftwarevertexprocessing() { ret(0); }
pub(crate) fn k_dev_getsoftwarevertexprocessing() { ret(0); }
pub(crate) fn k_dev_setnpatchmode() { ret(0); }
pub(crate) fn k_dev_getnpatchmode() { ret(0); }
pub(crate) fn k_dev_createvertexdeclaration() { ret(0); }
pub(crate) fn k_dev_setvertexdeclaration() { ret(0); }
pub(crate) fn k_dev_getvertexdeclaration() { ret(0); }
pub(crate) fn k_dev_getfvf() { ret(0); }
pub(crate) fn k_dev_setvertexshader() { ret(0); }
pub(crate) fn k_dev_getvertexshader() { ret(0); }
pub(crate) fn k_dev_setvertexshaderconstantf() { ret(0); }
pub(crate) fn k_dev_getvertexshaderconstantf() { ret(0); }
pub(crate) fn k_dev_setvertexshaderconstanti() { ret(0); }
pub(crate) fn k_dev_getvertexshaderconstanti() { ret(0); }
pub(crate) fn k_dev_setvertexshaderconstantb() { ret(0); }
pub(crate) fn k_dev_getvertexshaderconstantb() { ret(0); }
pub(crate) fn k_dev_getstreamsource() { ret(0); }
pub(crate) fn k_dev_setstreamsourcefreq() { ret(0); }
pub(crate) fn k_dev_getstreamsourcefreq() { ret(0); }
pub(crate) fn k_dev_getindices() { ret(0); }
pub(crate) fn k_dev_getpixelshader() { ret(0); }
pub(crate) fn k_dev_setpixelshaderconstantf() { ret(0); }
pub(crate) fn k_dev_getpixelshaderconstantf() { ret(0); }
pub(crate) fn k_dev_setpixelshaderconstanti() { ret(0); }
pub(crate) fn k_dev_getpixelshaderconstanti() { ret(0); }
pub(crate) fn k_dev_setpixelshaderconstantb() { ret(0); }
pub(crate) fn k_dev_getpixelshaderconstantb() { ret(0); }
pub(crate) fn k_dev_deletepatch() { ret(0); }
pub(crate) fn k_dev_createquery() { ret(0x8876086Au32); }
pub(crate) fn k_d9c_queryinterface() { ret(0); }
pub(crate) fn k_d9c_addref() { ret(2); }
pub(crate) fn k_d9c_release() { ret(0); }
pub(crate) fn k_d9_getadapteridentifier() {
    let p = arg(3);
    if p != 0 {
        abi::mem_zero(p, 152);
        for (o, v) in [(0, 0x10DEu32), (4, 0x0409), (48, 0x10000), (52, 1), (56, 1), (60, 0)] {
            abi::mem_set_u32(p + o, v);
        }
        abi::mem_write(p + 8, b"Recompiled adapter\0");
    }
    ret(0);
}
pub(crate) fn k_d9_enumadaptermodes() {
    let p = arg(4);
    if p != 0 {
        let state = dev_state().lock().unwrap_or_else(|e| e.into_inner());
        abi::mem_zero(p, 16);
        abi::mem_set_u32(p, if state.width != 0 { state.width } else { abi::render_width() as u32 });
        abi::mem_set_u32(p + 4, if state.height != 0 { state.height } else { abi::render_height() as u32 });
        abi::mem_set_u32(p + 8, 60);
        abi::mem_set_u32(p + 12, 22);
    }
    ret(0);
}
pub(crate) fn k_d9_getadapterdisplaymode() {
    let p = arg(2);
    if p != 0 {
        abi::mem_zero(p, 16);
        abi::mem_set_u32(p, abi::render_width() as u32);
        abi::mem_set_u32(p + 4, abi::render_height() as u32);
        abi::mem_set_u32(p + 8, 60);
        abi::mem_set_u32(p + 12, 22);
    }
    ret(0);
}
pub(crate) fn k_d9_getdevicecaps() {
    let p = arg(3);
    log(&format!("d3d9: GetDeviceCaps(this={:08x} adapter={} type={} caps={:08x})",
                 arg(0), arg(1), arg(2), p));
    if p == 0 { return; }
    abi::mem_zero(p, 212);
    abi::mem_set_u32(p + 0, 1);
    abi::mem_set_u32(p + 4, 0);
    abi::mem_set_u32(p + 8, 0x00020000);
    abi::mem_set_u32(p + 12, 0x00000080);
    abi::mem_set_u32(p + 20, 0x80000000 | 0x40000000 | 0x20000000 | 0x10000000 | 0x8000000);
    abi::mem_set_u32(p + 24, 0x00010001);
    abi::mem_set_u32(p + 28, 0x00010000 | 0x00020000 | 0x00000020 | 0x00000001);
    abi::mem_set_u32(p + 32, 0x0000000F);
    abi::mem_set_u32(p + 36, 0x00010000 | 0x00000001 | 0x00000080);
    abi::mem_set_u32(p + 40, 0x000000FF);
    abi::mem_set_u32(p + 44, 0x00001000 | 0x0000000F);
    abi::mem_set_u32(p + 48, 0x00001000 | 0x0000000F);
    abi::mem_set_u32(p + 52, 0x000000FF);
    abi::mem_set_u32(p + 56, 0x00000001 | 0x00000200);
    abi::mem_set_u32(p + 60, 0x00000010 | 0x00000020 | 0x00000040 | 0x00001000);
    abi::mem_set_u32(p + 64, 0x03000000);
    abi::mem_set_u32(p + 68, 0x03000000);
    abi::mem_set_u32(p + 72, 0x07000000);
    abi::mem_set_u32(p + 76, 0x00003300);
    abi::mem_set_u32(p + 80, 0x00003300);
    abi::mem_set_u32(p + 84, 0x001F0000);
    abi::mem_set_u32(p + 88, 8192);
    abi::mem_set_u32(p + 92, 8192);
    abi::mem_set_u32(p + 96, 2048);
    abi::mem_set_u32(p + 100, 8192);
    abi::mem_set_u32(p + 104, 8192);
    abi::mem_set_u32(p + 108, 16);
    abi::mem_set_f32(p + 112, 1.0f32);
    abi::mem_set_f32(p + 116, -32768.0f32);
    abi::mem_set_f32(p + 120, -32768.0f32);
    abi::mem_set_f32(p + 124, 32768.0f32);
    abi::mem_set_f32(p + 128, 32768.0f32);
    abi::mem_set_f32(p + 132, 0.0f32);
    abi::mem_set_u32(p + 136, 0x000000FF);
    abi::mem_set_u32(p + 140, 0x00100000 | 0x00000020);
    abi::mem_set_u32(p + 144, 0x0041FFFF);
    abi::mem_set_u32(p + 148, 8);
    abi::mem_set_u32(p + 152, 8);
    abi::mem_set_u32(p + 156, 0x00000031);
    abi::mem_set_u32(p + 160, 8);
    abi::mem_set_u32(p + 164, 6);
    abi::mem_set_u32(p + 168, 4);
    abi::mem_set_u32(p + 172, 0);
    abi::mem_set_f32(p + 176, 64.0f32);
    abi::mem_set_u32(p + 180, 0x007FFFFF);
    abi::mem_set_u32(p + 184, 0x00FFFFFF);
    abi::mem_set_u32(p + 188, 16);
    abi::mem_set_u32(p + 192, 255);
    abi::mem_set_u32(p + 196, 0xFFFE0300);
    abi::mem_set_u32(p + 200, 256);
    abi::mem_set_u32(p + 204, 0xFFFF0300);
    abi::mem_set_f32(p + 208, 1.0f32);
    ret(0);
}
pub(crate) fn k_d9_createdevice() {
    let pp = arg(5);
    let ppdev = arg(6);
    let w = if pp != 0 { abi::mem_u32(pp) } else { 0 };
    let h = if pp != 0 { abi::mem_u32(pp + 4) } else { 0 };
    log(&format!("d3d9: CreateDevice({w}x{h}) windowed={}", if pp != 0 { abi::mem_u32(pp + 32) } else { 0 }));
    let device = create_device(w, h);
    if ppdev != 0 { abi::mem_set_u32(ppdev, device); }
    ret(0);
}
pub(crate) fn k_dev_reset() {
    log("d3d9: Reset");
    ret(0);
}
pub(crate) fn k_dev_present() {
    abi::render_present();
    ret(0);
}
pub(crate) fn k_dev_getbackbuffer() {
    static SURFACE: Mutex<u32> = Mutex::new(0);
    let pp = arg(4);
    let mut guard = SURFACE.lock().unwrap_or_else(|e| e.into_inner());
    if *guard == 0 {
        *guard = abi::surface_create(abi::render_width() as u32,
                                     abi::render_height() as u32, 0x15, 1);
    }
    abi::surface_alias_backbuffer(*guard);
    if pp != 0 { abi::mem_set_u32(pp, *guard); }
    ret(0);
}
pub(crate) fn k_dev_createtexture() {
    let w = arg(1); let h = arg(2); let levels = arg(3);
    let usage = arg(4); let format = arg(5); let pool = arg(6); let pp = arg(7);
    let tex = abi::texture_create(w, h, levels, usage, format, pool);
    if pp != 0 { abi::mem_set_u32(pp, tex); }
    ret(0);
}
pub(crate) fn k_dev_createvertexbuffer() {
    let pp = arg(6);
    let vb = abi::buffer_create(arg(1), arg(2), arg(3), 0);
    if pp != 0 { abi::mem_set_u32(pp, vb); }
    ret(0);
}
pub(crate) fn k_dev_createindexbuffer() {
    let pp = arg(6);
    let ib = abi::buffer_create(arg(1), arg(2), arg(3), 1);
    if pp != 0 { abi::mem_set_u32(pp, ib); }
    ret(0);
}
pub(crate) fn k_dev_createrendertarget() {
    let pp = arg(6);
    let s = abi::surface_create(arg(1), arg(2), arg(3), 1);
    if pp != 0 { abi::mem_set_u32(pp, s); }
    ret(0);
}
pub(crate) fn k_dev_createdepthstencilsurface() {
    let pp = arg(6);
    let s = abi::surface_create(arg(1), arg(2), arg(3), 0);
    if pp != 0 { abi::mem_set_u32(pp, s); }
    ret(0);
}
pub(crate) fn k_dev_createoffscreenplainsurface() {
    let pp = arg(5);
    let s = abi::surface_create(arg(1), arg(2), arg(3), 1);
    if pp != 0 { abi::mem_set_u32(pp, s); }
    ret(0);
}
pub(crate) fn k_dev_getrendertargetdata() {
    let dst = arg(2);
    let src = arg(1);
    if src != 0 && dst != 0 && !abi::surface_copy(dst, src) {
        warn_once("GetRenderTargetData copy failed", &[src, dst]);
    }
    ret(0);
}
pub(crate) fn k_dev_stretchrect() {
    let src = arg(1);
    let dst = arg(3);
    if src != 0 && dst != 0 && !abi::surface_copy(dst, src) {
        warn_once("StretchRect copy failed", &[src, dst]);
    }
    ret(0);
}
pub(crate) fn k_dev_setrendertarget() {
    let idx = arg(1);
    let s = arg(2);
    if idx == 0 {
        abi::mem_set_u32(arg(0) + RT_OFF, s);
        if s != 0 {
            let px = abi::surface_pixels(s);
            abi::render_set_target(px, abi::surface_width(s), abi::surface_height(s));
        } else {
            abi::render_set_target(0, 0, 0);
        }
    }
    ret(0);
}
pub(crate) fn k_dev_getrendertarget() {
    let pp = arg(2);
    if pp != 0 { abi::mem_set_u32(pp, abi::mem_u32(arg(0) + RT_OFF)); }
    ret(0);
}
pub(crate) fn k_dev_beginscene() {
    dev_state().lock().unwrap_or_else(|e| e.into_inner()).scene = true;
    ret(0);
}
pub(crate) fn k_dev_endscene() {
    dev_state().lock().unwrap_or_else(|e| e.into_inner()).scene = false;
    ret(0);
}
pub(crate) fn k_dev_clear() {
    abi::render_clear(arg(1), arg(2), arg(3), arg(4));
    ret(0);
}
pub(crate) fn k_dev_settransform() {
    let state = arg(1);
    let m = arg(2);
    if m != 0 { abi::render_set_transform(state, m); }
    ret(0);
}
pub(crate) fn k_dev_gettransform() {
    let state = arg(1);
    let m = arg(2);
    if m != 0 { abi::render_get_transform(state, m); }
    ret(0);
}
pub(crate) fn k_dev_setviewport() {
    let p = arg(1);
    let obj = arg(0);
    if p != 0 {
        for i in 0..6 { abi::mem_set_u32(obj + VIEWPORT_OFF + i * 4, abi::mem_u32(p + i * 4)); }
        abi::render_set_viewport(abi::mem_u32(p), abi::mem_u32(p + 4),
                                 abi::mem_u32(p + 8), abi::mem_u32(p + 12));
    }
    ret(0);
}
pub(crate) fn k_dev_getviewport() {
    let p = arg(1);
    if p != 0 {
        let obj = arg(0);
        for i in 0..6 { abi::mem_set_u32(p + i * 4, abi::mem_u32(obj + VIEWPORT_OFF + i * 4)); }
    }
    ret(0);
}
pub(crate) fn k_dev_setrenderstate() {
    abi::render_set_state(arg(1), arg(2));
    ret(0);
}
pub(crate) fn k_dev_settexture() {
    let stage = arg(1);
    let tex = arg(2);
    if stage < 16 { abi::mem_set_u32(arg(0) + TEXTURES_OFF + stage * 4, tex); }
    abi::render_set_texture(stage, tex);
    ret(0);
}
pub(crate) fn k_dev_settexturestagestate() {
    abi::render_set_texture_stage_state(arg(1), arg(2), arg(3));
    ret(0);
}
pub(crate) fn k_dev_setsamplerstate() {
    abi::render_set_sampler(arg(1), arg(2), arg(3));
    ret(0);
}
pub(crate) fn k_dev_drawprimitive() {
    abi::render_draw(arg(1), 0, 0, arg(2), 0, 0, arg(3));
    ret(0);
}
pub(crate) fn k_dev_drawindexedprimitive() {
    abi::render_draw(arg(1), arg(3), arg(4), arg(5), arg(6), 1, arg(2));
    ret(0);
}
pub(crate) fn k_dev_drawprimitiveup() {
    abi::render_draw_up(arg(1), arg(2), arg(3), arg(4), arg(5));
    ret(0);
}
pub(crate) fn k_dev_setfvf() {
    abi::render_set_fvf(arg(1));
    ret(0);
}
pub(crate) fn k_dev_createvertexshader() {
    let pp = arg(2);
    let sh = abi::shader_create(arg(1), 0);
    if pp != 0 { abi::mem_set_u32(pp, sh); }
    ret(0);
}
pub(crate) fn k_dev_createpixelshader() {
    let pp = arg(2);
    let sh = abi::shader_create(arg(1), 1);
    if pp != 0 { abi::mem_set_u32(pp, sh); }
    ret(0);
}
pub(crate) fn k_dev_setstreamsource() {
    abi::render_set_stream(arg(1), arg(2), arg(3), arg(4));
    ret(0);
}
pub(crate) fn k_dev_setindices() {
    abi::render_set_indices(arg(1), arg(2));
    ret(0);
}
pub(crate) fn k_dev_setpixelshader() {
    abi::render_set_pixel_shader(arg(1));
    ret(0);
}
pub(crate) fn k_direct3dcreate9() {
    let obj = com_create_named("IDirect3D9", D3D9_METHODS.as_ptr(), D3D9_METHODS.len() as i32, 0);
    log(&format!("d3d9: Direct3DCreate9({}) -> {:08x}", arg(0), obj));
    ret(obj);
}
pub(crate) fn k_dev_updatesurface() {
    warn_once("UpdateSurface called", &[arg(1), arg(2), arg(3), arg(4)]);
    ret(0);
}
pub(crate) fn k_dev_colorfill() {
    warn_once("ColorFill called", &[arg(1), arg(2), arg(3), arg(4)]);
    ret(0);
}
pub(crate) fn k_dev_setscissorrect() {
    warn_once("SetScissorRect called", &[arg(1), arg(2), arg(3), arg(4)]);
    ret(0);
}
pub(crate) fn k_dev_drawindexedprimitiveup() {
    warn_once("DrawIndexedPrimitiveUP called", &[arg(1), arg(2), arg(3), arg(4)]);
    ret(0);
}
pub(crate) fn k_dev_processvertices() {
    warn_once("ProcessVertices called", &[arg(1), arg(2), arg(3), arg(4)]);
    ret(0);
}
pub(crate) fn k_dev_drawrectpatch() {
    warn_once("DrawRectPatch called", &[arg(1), arg(2), arg(3), arg(4)]);
    ret(0);
}
pub(crate) fn k_dev_drawtripatch() {
    warn_once("DrawTriPatch called", &[arg(1), arg(2), arg(3), arg(4)]);
    ret(0);
}
pub(crate) static D3D9_METHODS: [Method; 17] = [
    Method { func: Some(crate::d3d9_wrappers::t_d9_queryinterface), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_addref), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_release), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_registersoftwaredevice), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_getadaptercount), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_getadapteridentifier), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_getadaptermodecount), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_enumadaptermodes), nargs: 5 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_getadapterdisplaymode), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_checkdevicetype), nargs: 6 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_checkdeviceformat), nargs: 7 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_checkdevicemultisampletype), nargs: 7 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_checkdepthstencilmatch), nargs: 6 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_checkdeviceformatconversion), nargs: 5 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_getdevicecaps), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_getadaptermonitor), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_d9_createdevice), nargs: 7 },
];
pub(crate) static DEVICE_METHODS: [Method; 119] = [
    Method { func: Some(crate::d3d9_wrappers::t_dev_queryinterface), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_addref), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_release), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_testcooperativelevel), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getavailabletexturemem), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_evictmanagedresources), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getdirect3d), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getdevicecaps), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getdisplaymode), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getcreationparameters), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setcursorproperties), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setcursorposition), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_showcursor), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createadditionalswapchain), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getswapchain), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getnumberofswapchains), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_reset), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_present), nargs: 5 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getbackbuffer), nargs: 5 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getrasterstatus), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setdialogboxmode), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setgammaramp), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getgammaramp), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createtexture), nargs: 9 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createvolumetexture), nargs: 10 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createcubetexture), nargs: 8 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createvertexbuffer), nargs: 7 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createindexbuffer), nargs: 7 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createrendertarget), nargs: 9 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createdepthstencilsurface), nargs: 9 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_updatesurface), nargs: 5 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_updatetexture), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getrendertargetdata), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getfrontbufferdata), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_stretchrect), nargs: 6 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_colorfill), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createoffscreenplainsurface), nargs: 7 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setrendertarget), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getrendertarget), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setdepthstencilsurface), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getdepthstencilsurface), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_beginscene), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_endscene), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_clear), nargs: 7 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_settransform), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_gettransform), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_multiplytransform), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setviewport), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getviewport), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setmaterial), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getmaterial), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setlight), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getlight), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_lightenable), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getlightenable), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setclipplane), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getclipplane), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setrenderstate), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getrenderstate), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createstateblock), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_beginstateblock), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_endstateblock), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setclipstatus), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getclipstatus), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_gettexture), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_settexture), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_gettexturestagestate), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_settexturestagestate), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getsamplerstate), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setsamplerstate), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_validatedevice), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setpaletteentries), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getpaletteentries), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setcurrenttexturepalette), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getcurrenttexturepalette), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setscissorrect), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getscissorrect), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setsoftwarevertexprocessing), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getsoftwarevertexprocessing), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setnpatchmode), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getnpatchmode), nargs: 1 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_drawprimitive), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_drawindexedprimitive), nargs: 7 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_drawprimitiveup), nargs: 5 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_drawindexedprimitiveup), nargs: 9 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_processvertices), nargs: 7 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createvertexdeclaration), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setvertexdeclaration), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getvertexdeclaration), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setfvf), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getfvf), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createvertexshader), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setvertexshader), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getvertexshader), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setvertexshaderconstantf), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getvertexshaderconstantf), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setvertexshaderconstanti), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getvertexshaderconstanti), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setvertexshaderconstantb), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getvertexshaderconstantb), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setstreamsource), nargs: 5 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getstreamsource), nargs: 5 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setstreamsourcefreq), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getstreamsourcefreq), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setindices), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getindices), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createpixelshader), nargs: 3 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setpixelshader), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getpixelshader), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setpixelshaderconstantf), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getpixelshaderconstantf), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setpixelshaderconstanti), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getpixelshaderconstanti), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_setpixelshaderconstantb), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_getpixelshaderconstantb), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_drawrectpatch), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_drawtripatch), nargs: 4 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_deletepatch), nargs: 2 },
    Method { func: Some(crate::d3d9_wrappers::t_dev_createquery), nargs: 3 },
];
