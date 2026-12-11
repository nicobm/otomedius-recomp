//! Textures, vertex/index buffers, surfaces and shaders: Rust translation of
//! the original `d3d9_objects` module. Objects live in guest memory with the
//! original layout; decoded texture pixels are cached in a Rust-side table and
//! exposed back as guest addresses.

#![forbid(unsafe_code)]

use crate::abi::{self, BufferObj, Method, ShaderObj, SurfaceObj, TextureObj};
use std::sync::{Mutex, OnceLock};

const TF_ARGB: i32 = 0;
const TF_DXT1: i32 = 1;
const TF_DXT3: i32 = 2;
const TF_DXT5: i32 = 3;
const TF_L8: i32 = 4;
const TF_A8: i32 = 5;
const TF_A4R4G4B4: i32 = 6;
const TF_A1R5G5B5: i32 = 7;
const TF_R5G6B5: i32 = 8;
const TF_R8G8B8: i32 = 9;
const TF_X8R8G8B8: i32 = 10;
const TF_X1R5G5B5: i32 = 11;

struct CacheEntry { obj: u32, w: u32, h: u32, addr: u32, cap: u32 }
const CACHE_CAP: usize = 256;
static CACHE: OnceLock<Mutex<Vec<CacheEntry>>> = OnceLock::new();
static NEXT: Mutex<u32> = Mutex::new(0);

fn cache() -> &'static Mutex<Vec<CacheEntry>> {
    CACHE.get_or_init(|| Mutex::new(Vec::with_capacity(CACHE_CAP)))
}

pub(crate) fn cache_invalidate(obj: u32) {
    let mut entries = cache().lock().unwrap_or_else(|e| e.into_inner());
    for entry in entries.iter_mut() {
        if entry.obj == obj {
            entry.obj = 0;
        }
    }
}

fn cache_slot(obj: u32, w: u32, h: u32, decode: impl FnOnce() -> Vec<u32>) -> u32 {
    let mut entries = cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = entries.iter().find(|e| e.obj == obj && e.w == w && e.h == h) {
        return entry.addr;
    }
    let pixels = decode();
    let slot = {
        let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
        let value = *next as usize % CACHE_CAP;
        *next = next.wrapping_add(1);
        value
    };
    let need = (w as u64 * h as u64 * 4 + 64) as u32;
    let reuse_idx = if entries.len() >= CACHE_CAP {
        Some(slot)
    } else {
        entries.iter().position(|e| e.obj == 0 && e.cap >= need)
    };
    let addr = match reuse_idx {
        Some(idx) if entries[idx].cap >= need => entries[idx].addr,
        _ => abi::emu_alloc(need),
    };
    let entry = CacheEntry { obj, w, h, addr, cap: need };
    let mut bytes = Vec::with_capacity(pixels.len() * 4);
    for pixel in pixels { bytes.extend_from_slice(&pixel.to_le_bytes()); }
    abi::mem_write(addr, &bytes);
    if let Some(idx) = reuse_idx {
        entries[idx] = entry;
    } else {
        entries.push(entry);
    }
    addr
}

pub(crate) fn texture_create(w: u32, h: u32, levels: u32, usage: u32, format: u32, pool: u32) -> u32 {
    let obj = abi::com_create_named("IDirect3DTexture9", texture_methods(),
                                    std::mem::size_of::<TextureObj>() as u32);
    let mut t = abi::read_texture(obj);
    t.kind = 1;
    t.w = w; t.h = h;
    t.levels = if levels != 0 { levels } else { 1 };
    t.usage = usage; t.format = format; t.pool = pool;
    let bytes = w.wrapping_mul(h).wrapping_mul(4).wrapping_add(64);
    t.data = abi::emu_alloc(bytes);
    t.data_size = w.wrapping_mul(h).wrapping_mul(4);
    abi::write_texture(obj, &t);
    obj
}

pub(crate) fn texture_upload(obj: u32, data: &[u8], fmt: i32) {
    let mut t = abi::read_texture(obj);
    let size = data.len().min(t.data_size as usize);
    if size != 0 { abi::mem_write(t.data, &data[..size]); }
    t.fmt = fmt;
    abi::write_texture(obj, &t);
    cache_invalidate(obj);
}

pub(crate) fn buffer_create(size: u32, usage: u32, fvf_or_fmt: u32, is_index: i32) -> u32 {
    let name = if is_index != 0 { "IDirect3DIndexBuffer9" } else { "IDirect3DVertexBuffer9" };
    let obj = abi::com_create_named(name, buffer_methods(),
                                    std::mem::size_of::<BufferObj>() as u32);
    let mut b = abi::read_buffer(obj);
    b.size = size; b.usage = usage; b.is_index = is_index;
    if is_index != 0 { b.format = fvf_or_fmt; } else { b.fvf = fvf_or_fmt; }
    b.data = abi::emu_alloc(size.wrapping_add(16));
    abi::write_buffer(obj, &b);
    obj
}

pub(crate) fn buffer_data(obj: u32) -> Option<(u32, u32, i32, u32)> {
    if obj == 0 { return None; }
    let b = abi::read_buffer(obj);
    if b.size > 0x4000_0000 { return None; }
    Some((b.data, b.size, b.is_index, b.format))
}

pub(crate) fn surface_create(w: u32, h: u32, format: u32, renderable: i32) -> u32 {
    let obj = abi::com_create_named("IDirect3DSurface9", surface_methods(),
                                    std::mem::size_of::<SurfaceObj>() as u32);
    let mut s = abi::read_surface(obj);
    s.w = w; s.h = h; s.format = format; s.renderable = renderable as u32;
    s.data = abi::emu_alloc(w.wrapping_mul(h).wrapping_mul(4).wrapping_add(64));
    abi::write_surface(obj, &s);
    obj
}

pub(crate) fn surface_alias_backbuffer(obj: u32) {
    let fb = abi::framebuffer_guest();
    if obj == 0 || fb == 0 { return; }
    if let Some((w, h)) = abi::framebuffer() {
        let mut s = abi::read_surface(obj);
        s.data = fb;
        if w > 0 { s.w = w; }
        if h > 0 { s.h = h; }
        s.is_backbuffer = 1;
        abi::write_surface(obj, &s);
    }
}

pub(crate) fn surface_copy(dst: u32, src: u32) -> i32 {
    let d = abi::read_surface(dst);
    let s = abi::read_surface(src);
    if d.data == 0 || s.data == 0 { return 0; }
    let w = d.w.min(s.w);
    let h = d.h.min(s.h);
    if w == 0 || h == 0 { return 0; }
    for y in 0..h {
        let from = s.data.wrapping_add(y.wrapping_mul(s.w).wrapping_mul(4));
        let to = d.data.wrapping_add(y.wrapping_mul(d.w).wrapping_mul(4));
        abi::mem_write(to, abi::mem_slice(from, (w * 4) as usize));
    }
    1
}

pub(crate) fn shader_create(code: u32, pixel: i32) -> u32 {
    let name = if pixel != 0 { "IDirect3DPixelShader9" } else { "IDirect3DVertexShader9" };
    let obj = abi::com_create_named(name, shader_methods(),
                                    std::mem::size_of::<ShaderObj>() as u32);
    let mut s = abi::read_shader(obj);
    s.code = code; s.pixel = pixel;
    abi::write_shader(obj, &s);
    abi::log(&format!("d3d9: {} shader {obj:08x} version {:08x}",
                      if pixel != 0 { "pixel" } else { "vertex" },
                      if code != 0 { abi::mem_u32(code) } else { 0 }));
    obj
}

fn add_ref() {
    let this = abi::arg32(0);
    let refs = abi::mem_u32(this.wrapping_add(4)).wrapping_add(1);
    abi::mem_set_u32(this.wrapping_add(4), refs);
    abi::ret32(refs);
}

fn get_level_count() {
    let t = abi::read_texture(abi::arg32(0));
    abi::ret32(t.levels);
}

fn get_surface_level() {
    let _level = abi::arg32(1);
    let pp = abi::arg32(2);
    if pp == 0 { abi::ret32(0x8876_086c); return; }
    let t = abi::read_texture(abi::arg32(0));
    let surface = abi::com_create_named("IDirect3DSurface9", surface_methods(),
                                        std::mem::size_of::<SurfaceObj>() as u32);
    if surface != 0 {
        let mut s = abi::read_surface(surface);
        s.w = t.w; s.h = t.h; s.format = t.format; s.renderable = 1; s.data = t.data;
        abi::write_surface(surface, &s);
    }
    abi::mem_set_u32(pp, surface);
    abi::ret32(0);
}

fn texture_lock_rect() {
    if std::env::var_os("OTOMEDIUS_TEXTURES").map(|v| v == "0").unwrap_or(false) {
        abi::ret32(0x8876_086a);
        return;
    }
    let t = abi::read_texture(abi::arg32(0));
    if t.data == 0 { abi::ret32(0x8876_086a); return; }
    let locked = abi::arg32(2);
    if locked != 0 {
        abi::mem_set_u32(locked, t.w.wrapping_mul(4));
        abi::mem_set_u32(locked.wrapping_add(4), t.data);
    }
    abi::ret32(0);
}

fn get_level_desc() {
    let t = abi::read_texture(abi::arg32(0));
    let desc = abi::arg32(2);
    if desc == 0 { abi::ret32(0x8876_086a); return; }
    for (i, value) in [t.format, 1, t.usage, t.pool, 0, 0, t.w, t.h].into_iter().enumerate() {
        abi::mem_set_u32(desc.wrapping_add((i * 4) as u32), value);
    }
    abi::ret32(0);
}

fn surface_lock_rect() {
    let s = abi::read_surface(abi::arg32(0));
    let locked = abi::arg32(1);
    if s.data == 0 { abi::ret32(0x8876_086a); return; }
    if locked != 0 {
        abi::mem_set_u32(locked, s.w.wrapping_mul(4));
        abi::mem_set_u32(locked.wrapping_add(4), s.data);
    }
    abi::ret32(0);
}

fn surface_get_desc() {
    let s = abi::read_surface(abi::arg32(0));
    let desc = abi::arg32(1);
    if desc == 0 { abi::ret32(0x8876_086a); return; }
    for (i, value) in [s.format, 2, 0, 0, 0, 0, s.w, s.h].into_iter().enumerate() {
        abi::mem_set_u32(desc.wrapping_add((i * 4) as u32), value);
    }
    abi::ret32(0);
}

fn buffer_lock() {
    let b = abi::read_buffer(abi::arg32(0));
    let offset = abi::arg32(1);
    let _size = abi::arg32(2);
    let pp = abi::arg32(3);
    let flags = abi::arg32(4);
    let ptr = if b.data == 0 {
        0
    } else if flags & 0x2000 != 0 && offset == 0 {
        b.data
    } else if offset < b.size {
        b.data.wrapping_add(offset)
    } else {
        b.data
    };
    if pp != 0 { abi::mem_set_u32(pp, ptr); }
    abi::ret32(0);
}

fn buffer_get_desc() {
    let b = abi::read_buffer(abi::arg32(0));
    let p = abi::arg32(1);
    if p != 0 {
        let rtype = if b.is_index != 0 { 7 } else { 6 };
        let values = [b.format, rtype, b.usage, 0, b.size];
        for (i, value) in values.into_iter().enumerate() {
            abi::mem_set_u32(p.wrapping_add((i * 4) as u32), value);
        }
        if b.is_index == 0 {
            abi::mem_set_u32(p.wrapping_add(20), b.fvf);
        }
    }
    abi::ret32(0);
}

fn shader_get_function() {
    let s = abi::read_shader(abi::arg32(0));
    let pp = abi::arg32(1);
    let ps = abi::arg32(2);
    let n = if s.code != 0 { abi::mem_u32(s.code.wrapping_add(4)).wrapping_mul(4) } else { 0 };
    if pp != 0 { abi::mem_set_u32(pp, s.code); }
    if ps != 0 { abi::mem_set_u32(ps, n); }
    abi::ret32(0);
}

fn rgb565(c: u32) -> u32 {
    let r = (c >> 11) & 0x1f;
    let g = (c >> 5) & 0x3f;
    let b = c & 0x1f;
    0xff00_0000 | (((r << 3) | (r >> 2)) << 16)
        | (((g << 2) | (g >> 4)) << 8) | ((b << 3) | (b >> 2))
}

fn mix2(a: u32, b: u32) -> u32 {
    let r = (((a >> 16) & 255) + ((b >> 16) & 255)) >> 1;
    let g = (((a >> 8) & 255) + ((b >> 8) & 255)) >> 1;
    let bl = ((a & 255) + (b & 255)) >> 1;
    0xff00_0000 | (r << 16) | (g << 8) | bl
}

fn mix3(a: u32, b: u32) -> u32 {
    let r = (2 * ((a >> 16) & 255) + ((b >> 16) & 255)) / 3;
    let g = (2 * ((a >> 8) & 255) + ((b >> 8) & 255)) / 3;
    let bl = (2 * (a & 255) + (b & 255)) / 3;
    0xff00_0000 | (r << 16) | (g << 8) | bl
}

fn dxt_color_block(block: &[u8], out: &mut [u32; 16], force4: bool) {
    let c0 = block[0] as u32 | ((block[1] as u32) << 8);
    let c1 = block[2] as u32 | ((block[3] as u32) << 8);
    let p0 = rgb565(c0);
    let p1 = rgb565(c1);
    let p = if force4 || c0 > c1 {
        [p0, p1, mix3(p0, p1), mix3(p1, p0)]
    } else {
        [p0, p1, mix2(p0, p1), 0]
    };
    let bits = block[4] as u32 | ((block[5] as u32) << 8)
        | ((block[6] as u32) << 16) | ((block[7] as u32) << 24);
    for i in 0..16 { out[i] = p[((bits >> (i * 2)) & 3) as usize]; }
}

fn decode_dxt(obj: u32, w: u32, h: u32, fmt: i32) -> u32 {
    let t = abi::read_texture(obj);
    let src = abi::mem_slice(t.data, (w * h * 4).max(64) as usize);
    let bw = (w + 3) / 4;
    let bh = (h + 3) / 4;
    let bs = if fmt == TF_DXT1 { 8usize } else { 16 };
    let pixels = cache_slot(obj, w, h, || {
        let mut dst = vec![0u32; (w * h) as usize];
        for by in 0..bh {
            for bx in 0..bw {
                let at = ((by * bw + bx) as usize) * bs;
                if at + bs > src.len() { continue; }
                let block = &src[at..at + bs];
                let mut px = [0u32; 16];
                match fmt {
                    TF_DXT3 => {
                        let mut abits = 0u64;
                        for i in 0..8 { abits |= (block[i] as u64) << (i * 8); }
                        dxt_color_block(&block[8..], &mut px, true);
                        for i in 0..16 {
                            let a = ((abits >> (i * 4)) & 0xf) as u32 * 17;
                            px[i] = (px[i] & 0x00ff_ffff) | (a << 24);
                        }
                    }
                    TF_DXT5 => {
                        let (a0, a1) = (block[0] as u32, block[1] as u32);
                        let mut abits = 0u64;
                        for i in 0..6 { abits |= (block[2 + i] as u64) << (i * 8); }
                        let mut al = [0u32; 8];
                        al[0] = a0; al[1] = a1;
                        if a0 > a1 {
                            for i in 1u32..=6 { al[(i + 1) as usize] = ((7 - i) * a0 + i * a1) / 7; }
                        } else {
                            for i in 1u32..=4 { al[(i + 1) as usize] = ((5 - i) * a0 + i * a1) / 5; }
                            al[6] = 0; al[7] = 255;
                        }
                        dxt_color_block(&block[8..], &mut px, true);
                        for i in 0..16 {
                            let a = al[((abits >> (i * 3)) & 7) as usize];
                            px[i] = (px[i] & 0x00ff_ffff) | (a << 24);
                        }
                    }
                    _ => dxt_color_block(block, &mut px, false),
                }
                for y in 0..4 {
                    let dy = by * 4 + y;
                    if dy >= h { break; }
                    for x in 0..4 {
                        let dx = bx * 4 + x;
                        if dx >= w { break; }
                        dst[(dy * w + dx) as usize] = px[(y * 4 + x) as usize];
                    }
                }
            }
        }
        dst
    });
    pixels
}

pub(crate) fn texture_argb(obj: u32) -> Option<(u32, u32, u32)> {
    if obj == 0 { return None; }
    let t = abi::read_texture(obj);
    if t.w == 0 || t.h == 0 || t.data == 0 { return None; }
    let (w, h) = (t.w, t.h);
    match t.fmt {
        TF_ARGB => Some((t.data, w, h)),
        TF_DXT1 | TF_DXT3 | TF_DXT5 => Some((decode_dxt(obj, w, h, t.fmt), w, h)),
        TF_L8 | TF_A8 | TF_A4R4G4B4 | TF_A1R5G5B5 | TF_R5G6B5
        | TF_R8G8B8 | TF_X8R8G8B8 | TF_X1R5G5B5 => {
            let addr = cache_slot(obj, w, h, || {
                let count = (w * h) as usize;
                let bytes = abi::mem_slice(t.data, (count * 4).max(64));
                let mut out = Vec::with_capacity(count);
                match t.fmt {
                    TF_L8 => for i in 0..count {
                        let v = bytes[i] as u32;
                        out.push(0xff00_0000 | (v << 16) | (v << 8) | v);
                    },
                    TF_A8 => for i in 0..count { out.push((bytes[i] as u32) << 24); },
                    TF_A4R4G4B4 => for i in 0..count {
                        let v = bytes[i * 2] as u32 | ((bytes[i * 2 + 1] as u32) << 8);
                        let (r, g, b, a) = ((v >> 8) & 15, (v >> 4) & 15, v & 15, (v >> 12) & 15);
                        out.push((a * 17) << 24 | (r * 17) << 16 | (g * 17) << 8 | b * 17);
                    },
                    TF_R5G6B5 => for i in 0..count {
                        // C texture_argb() scales each channel by 255/n; the
                        // bit-replication rgb565() helper (used for DXT blocks)
                        // rounds differently and gives wrong 16bpp texels.
                        let v = bytes[i * 2] as u32 | ((bytes[i * 2 + 1] as u32) << 8);
                        let r = (v >> 11) & 0x1f;
                        let g = (v >> 5) & 0x3f;
                        let b = v & 0x1f;
                        out.push(0xff00_0000 | ((r * 255 / 31) << 16)
                                 | ((g * 255 / 63) << 8) | (b * 255 / 31));
                    },
                    TF_R8G8B8 => for i in 0..count {
                        let p = i * 3;
                        out.push(0xff00_0000 | ((bytes[p + 2] as u32) << 16)
                                 | ((bytes[p + 1] as u32) << 8) | bytes[p] as u32);
                    },
                    TF_X8R8G8B8 => for i in 0..count {
                        let v = bytes[i * 4] as u32 | ((bytes[i * 4 + 1] as u32) << 8)
                            | ((bytes[i * 4 + 2] as u32) << 16) | ((bytes[i * 4 + 3] as u32) << 24);
                        out.push(v | 0xff00_0000);
                    },
                    _ => for i in 0..count {
                        let v = bytes[i * 2] as u32 | ((bytes[i * 2 + 1] as u32) << 8);
                        let r = (v >> 10) & 31;
                        let g = (v >> 5) & 31;
                        let b = v & 31;
                        let a = if t.fmt == TF_A1R5G5B5 && v & 0x8000 == 0 { 0 } else { 255 };
                        out.push((a << 24) | ((r * 255 / 31) << 16)
                                 | ((g * 255 / 31) << 8) | (b * 255 / 31));
                    },
                }
                out
            });
            Some((addr, w, h))
        }
        _ => Some((t.data, w, h)),
    }
}

use crate::d3d9_objects_wrappers as w;

fn m(f: unsafe extern "C" fn(), n: i32) -> Method { Method { func: Some(f), nargs: n } }
fn ok(n: i32) -> Method { m(w::obj_ok, n) }
fn addref(n: i32) -> Method { m(w::obj_add_ref, n) }

fn texture_methods() -> &'static [Method; 22] {
    static V: OnceLock<[Method; 22]> = OnceLock::new();
    V.get_or_init(|| [m(w::obj_ok,3), addref(1), ok(1), ok(2), ok(5), ok(4), ok(2),
     ok(2), ok(1), ok(1), m(w::obj_one,1), ok(2), ok(1), m(w::tex_level_count,1),
     ok(2), ok(1), ok(1), m(w::tex_level_desc,3), m(w::tex_surface_level,3),
     m(w::tex_lock_rect,5), m(w::tex_unlock_rect,2), ok(2)])
}
fn buffer_methods() -> &'static [Method; 14] {
    static V: OnceLock<[Method; 14]> = OnceLock::new();
    V.get_or_init(|| [m(w::obj_ok,3), addref(1), ok(1), ok(2), ok(5), ok(4), ok(2), ok(2),
     ok(1), ok(1), ok(1), m(w::buf_lock,5), ok(1), m(w::buf_desc,2)])
}
fn surface_methods() -> &'static [Method; 17] {
    static V: OnceLock<[Method; 17]> = OnceLock::new();
    V.get_or_init(|| [m(w::obj_ok,3), addref(1), ok(1), ok(2), ok(5), ok(4), ok(2), ok(2),
     ok(1), ok(1), m(w::obj_one,1), ok(3), m(w::surf_desc,2), m(w::surf_lock,4),
     ok(1), m(w::surf_get_dc,2), ok(2)])
}
fn shader_methods() -> &'static [Method; 5] {
    static V: OnceLock<[Method; 5]> = OnceLock::new();
    V.get_or_init(|| [m(w::obj_ok,3), addref(1), ok(1), ok(2), m(w::shader_function,3)])
}

pub(crate) fn obj_ok() { abi::ret32(0); }
pub(crate) fn obj_add_ref() { add_ref(); }
pub(crate) fn tex_level_count() { get_level_count(); }
pub(crate) fn tex_level_desc() { get_level_desc(); }
pub(crate) fn tex_surface_level() { get_surface_level(); }
pub(crate) fn tex_lock_rect() { texture_lock_rect(); }
pub(crate) fn tex_unlock_rect() {
    cache_invalidate(abi::arg32(0));
    abi::ret32(0);
}
pub(crate) fn buf_lock() { buffer_lock(); }
pub(crate) fn buf_desc() { buffer_get_desc(); }
pub(crate) fn surf_desc() { surface_get_desc(); }
pub(crate) fn surf_lock() { surface_lock_rect(); }
pub(crate) fn surf_get_dc() { abi::ret32(0xDC00_0002); }
pub(crate) fn shader_function() { shader_get_function(); }

pub(crate) fn surface_pixels(obj: u32) -> u32 { abi::read_surface(obj).data }
pub(crate) fn surface_width(obj: u32) -> i32 { abi::read_surface(obj).w as i32 }
pub(crate) fn surface_height(obj: u32) -> i32 { abi::read_surface(obj).h as i32 }
pub(crate) fn texture_data_of(obj: u32) -> u32 { abi::read_texture(obj).data }
pub(crate) fn texture_width(obj: u32) -> u32 { abi::read_texture(obj).w }
pub(crate) fn texture_height(obj: u32) -> u32 { abi::read_texture(obj).h }

pub(crate) fn obj_one() { abi::ret32(1); }
