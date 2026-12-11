//! Rust translation of the original `render` module — the software rasteriser.
//!
//! The game submits fixed-function state and screen-space (or XYZ) vertices;
//! this module rasterises them into a frame buffer that lives in emulated
//! memory, so the game can read the back buffer back through `LockRect` and the
//! platform backend can present it.  All unsafe guest-memory access is confined
//! to `abi.rs`; every diagnostic and every pixel formula is translated from the original.

#![forbid(unsafe_code)]

use crate::abi;
use crate::{dshow, movie, xmodel};
use std::fs::File;
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const RS_ZENABLE: usize = 7;
const RS_ZWRITEENABLE: usize = 14;
const RS_ALPHATESTENABLE: usize = 15;
const RS_SRCBLEND: usize = 19;
const RS_DESTBLEND: usize = 20;
const RS_ZFUNC: usize = 23;
const RS_ALPHAREF: usize = 24;
const RS_ALPHAFUNC: usize = 25;
const RS_ALPHABLENDENABLE: usize = 27;
const RS_TEXTUREFACTOR: usize = 60;

#[derive(Clone, Copy, Default)]
struct Svtx {
    x: f32, y: f32, u: f32, v: f32,
    z: f32, iw: f32,
    color: u32,
    valid: bool,
}

#[derive(Default)]
struct Stat {
    presents: u32, clears: u32, draws: u32, draw_ups: u32, verts: u32,
    minx: i32, miny: i32, maxx: i32, maxy: i32,
    onscreen: u32,
    model_draws: u32, model_faces: u32,
    model_minx: i32, model_miny: i32, model_maxx: i32, model_maxy: i32,
    model_clip: u32, model_zout: u32,
    px: u64, px_model: u64,
}

#[derive(Default, Clone, Copy)]
struct FvfInfo {
    fvf: u32,
    pos3d: bool,
    pos_size: u32,
    diff_off: u32,
    tex_off: u32,
    has_diff: bool,
    ntex: i32,
    min_stride: u32,
}

struct Renderer {
    width: i32,
    height: i32,
    clear: u32,
    fb_guest: u32,
    fb_w: i32,
    fb_h: i32,
    vp_x: f32,
    vp_y: f32,
    vp_w: f32,
    vp_h: f32,
    zbuf: Vec<f32>,
    zb_w: i32,
    zb_h: i32,
    fb_primary_guest: u32,
    fb_bytes: usize,
    stat: Stat,
    in_model: bool,
    cur_ntex: i32,
    fvf: u32,
    stream_stride: u32,
    stream_vb: u32,
    tex0: u32,
    first_draw_logged: u32,
    orderdbg: bool,
    order_from: u32,
    order_seq: u32,
    last_model_draws: u32,
    rs: [u32; 256],
    tss: [u32; 32],
    ss: [u32; 16],
    xform: [[f32; 16]; 3],
    effect_xform: [f32; 16],
    ib: u32,
    ib_base: u32,
    stream_off: u32,
    light_dir: [f32; 3],
    light_col: [f32; 3],
    /* Static locals, kept per renderer instance. */
    norender_v: i32,
    skip_on: i32,
    skip_n: u32,
    vert_frame_no: u32,
    konami_loaded: bool,
    movie_done: bool,
    preview_started: bool,
    test3d_buf: u32,
    test3d_ang: f32,
    testquad_buf: u32,
    dbg_at: i32,
    model_dumped: bool,
    timing_last: Option<Instant>,
    quit_hold: i32,
    ship_dbg: u32,
    model_dbg: u32,
    texdump_done: bool,
}

static RENDERER: OnceLock<Mutex<Renderer>> = OnceLock::new();

fn renderer() -> &'static Mutex<Renderer> {
    RENDERER.get_or_init(|| Mutex::new(Renderer {
        width: 1280, height: 1024, clear: 0xFF00_0000,
        fb_guest: 0, fb_w: 0, fb_h: 0,
        vp_x: 0.0, vp_y: 0.0, vp_w: 1280.0, vp_h: 1024.0,
        zbuf: Vec::new(), zb_w: 0, zb_h: 0,
        fb_primary_guest: 0, fb_bytes: 0,
        stat: Stat { minx: i32::MAX, miny: i32::MAX,
                     maxx: -i32::MAX, maxy: -i32::MAX,
                     model_minx: i32::MAX, model_miny: i32::MAX,
                     model_maxx: -i32::MAX, model_maxy: -i32::MAX,
                     ..Stat::default() },
        in_model: false, cur_ntex: 0, fvf: 0, stream_stride: 0,
        stream_vb: 0, tex0: 0, first_draw_logged: 0,
        orderdbg: false, order_from: 0, order_seq: 0, last_model_draws: 0,
        rs: [0; 256], tss: [0; 32], ss: [0; 16],
        xform: [[0.0; 16]; 3], effect_xform: [0.0; 16],
        ib: 0, ib_base: 0, stream_off: 0,
        light_dir: [-0.42, 0.66, -0.62], light_col: [1.0, 1.0, 1.0],
        norender_v: -1, skip_on: -1, skip_n: 0, vert_frame_no: 0,
        konami_loaded: false, movie_done: false, preview_started: false,
        test3d_buf: 0, test3d_ang: 0.0, testquad_buf: 0, dbg_at: -2,
        model_dumped: false, timing_last: None, quit_hold: 0,
        ship_dbg: 0, model_dbg: 0, texdump_done: false,
    }))
}

fn lock() -> std::sync::MutexGuard<'static, Renderer> {
    renderer().lock().unwrap_or_else(|e| e.into_inner())
}

/* ---------------------------------------------------------- original semantics */

fn env_present(name: &str) -> bool { std::env::var_os(name).is_some() }

fn env_str(name: &str) -> String {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `getenv(x) && *x && *x != '0'` — the usual opt-in flag form.
fn env_flag(name: &str) -> bool {
    std::env::var_os(name)
        .map(|v| { let b = v.to_string_lossy(); !b.is_empty() && !b.starts_with('0') })
        .unwrap_or(false)
}

fn atoi(s: &str) -> i32 {
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() && (b[i] as char).is_ascii_whitespace() { i += 1; }
    let mut neg = false;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') { neg = b[i] == b'-'; i += 1; }
    let mut v: i64 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        v = v.saturating_mul(10).saturating_add((b[i] - b'0') as i64);
        i += 1;
    }
    if neg { (-v) as i32 } else { v as i32 }
}

fn hexval(s: &str) -> u32 {
    let s = s.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    let mut v = 0u32;
    for c in s.bytes() {
        let d = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            _ => break,
        };
        v = v.wrapping_mul(16).wrapping_add(d as u32);
    }
    v
}

/// `sscanf(e, "%ux%u", &w, &h)` for the `OTOMEDIUS_TEXDUMP` option.
fn parse_wh(s: &str) -> Option<(u32, u32)> {
    let (a, rest) = s.split_once('x')?;
    Some((a.trim().parse::<u32>().ok()?, rest.trim().parse::<u32>().ok()?))
}

fn clamp255(v: i32) -> u32 {
    if v < 0 { 0 } else if v > 255 { 255 } else { v as u32 }
}

fn mf32(addr: u32) -> f32 { f32::from_bits(abi::mem_u32(addr)) }

fn f32_slice(ptr: *const f32, len: usize) -> Vec<f32> {
    if ptr.is_null() || len == 0 { return Vec::new(); }
    let bytes = abi::host_slice(ptr as *const u8, len * 4);
    bytes.chunks_exact(4)
        .map(|c| f32::from_bits(u32::from_le_bytes([c[0], c[1], c[2], c[3]])))
        .collect()
}

fn u32_slice(ptr: *const u32, len: usize) -> Vec<u32> {
    if ptr.is_null() || len == 0 { return Vec::new(); }
    let bytes = abi::host_slice(ptr as *const u8, len * 4);
    bytes.chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn ident() -> [f32; 16] {
    let mut m = [0.0f32; 16];
    m[0] = 1.0; m[5] = 1.0; m[10] = 1.0; m[15] = 1.0;
    m
}

fn mat_mul_row(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for r in 0..4 {
        for c in 0..4 {
            let mut s = 0.0f32;
            for k in 0..4 { s += a[r * 4 + k] * b[k * 4 + c]; }
            out[r * 4 + c] = s;
        }
    }
    out
}

fn default_view() -> [f32; 16] {
    let mut m = [0.0f32; 16];
    m[0] = 1.0; m[5] = 1.0; m[10] = 1.0; m[15] = 1.0;
    m[14] = 8.0; // camera at z = -8, looking +z
    m
}

fn default_proj(w: i32, h: i32) -> [f32; 16] {
    let aspect = w as f32 / if h != 0 { h as f32 } else { 1.0 };
    let f = 1.0 / (0.5f32 * 1.047_197_55f32).tan();
    let zn = 0.1f32;
    let zf = 1000.0f32;
    let mut m = [0.0f32; 16];
    m[0] = f / if aspect > 0.01 { aspect } else { 1.0 };
    m[5] = f;
    m[10] = zf / (zf - zn);
    m[11] = 1.0;
    m[14] = -zn * zf / (zf - zn);
    m
}

/// Read a texel from guest memory.  The original renderer samples the texture data
/// directly through `texture_argb()`'s pointer; doing the same here (instead
/// of copying the whole texture) keeps `NORENDER` free of guest reads.
fn tex_texel(tex: u32, tw: i32, th: i32, mut tx: i32, mut ty: i32,
             modeu: u32, modev: u32) -> u32 {
    if tx < 0 || tx >= tw {
        if modeu == 3 { tx = if tx < 0 { 0 } else { tw - 1 }; }
        else if modeu == 2 {
            tx %= 2 * tw;
            if tx < 0 { tx += 2 * tw; }
            if tx >= tw { tx = 2 * tw - 1 - tx; }
        } else {
            tx %= tw;
            if tx < 0 { tx += tw; }
        }
    }
    if ty < 0 || ty >= th {
        if modev == 3 { ty = if ty < 0 { 0 } else { th - 1 }; }
        else if modev == 2 {
            ty %= 2 * th;
            if ty < 0 { ty += 2 * th; }
            if ty >= th { ty = 2 * th - 1 - ty; }
        } else {
            ty %= th;
            if ty < 0 { ty += th; }
        }
    }
    let i = (ty as u32) * (tw as u32) + (tx as u32);
    abi::mem_u32(tex.wrapping_add(i.wrapping_mul(4)))
}

fn tex_sample(tex: u32, tw: u32, th: u32, u: f32, v: f32, ss: &[u32; 16]) -> u32 {
    let (mu, mv) = (ss[1], ss[2]);
    if tw == 0 || th == 0 { return 0xFFFF_FFFF; }
    if ss[5] == 2 || ss[6] == 2 { // D3DSAMP_LINEAR
        let fx = u * tw as f32 - 0.5;
        let fy = v * th as f32 - 0.5;
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let ax = fx - x0 as f32;
        let ay = fy - y0 as f32;
        let c00 = tex_texel(tex, tw as i32, th as i32, x0, y0, mu, mv);
        let c10 = tex_texel(tex, tw as i32, th as i32, x0 + 1, y0, mu, mv);
        let c01 = tex_texel(tex, tw as i32, th as i32, x0, y0 + 1, mu, mv);
        let c11 = tex_texel(tex, tw as i32, th as i32, x0 + 1, y0 + 1, mu, mv);
        let mut out = 0u32;
        for sh in (0..32).step_by(8) {
            let t0 = ((c00 >> sh) & 255) as f32 * (1.0 - ax) + ((c10 >> sh) & 255) as f32 * ax;
            let t1 = ((c01 >> sh) & 255) as f32 * (1.0 - ax) + ((c11 >> sh) & 255) as f32 * ax;
            out |= clamp255((t0 * (1.0 - ay) + t1 * ay + 0.5) as i32) << sh;
        }
        out
    } else {
        tex_texel(tex, tw as i32, th as i32,
                  (u * tw as f32).floor() as i32,
                  (v * th as f32).floor() as i32, mu, mv)
    }
}

/// D3DTA_*: DIFFUSE 0, CURRENT 1, TEXTURE 2, TFACTOR 3;
/// flags 0x10 complement, 0x20 alpha replicate.
fn tss_arg(a: u32, diffuse: u32, current: u32, texel: u32, tfactor: u32) -> u32 {
    let mut c = match a & 15 {
        0 => diffuse, 1 => current, 2 => texel, 3 => tfactor, _ => 0xFFFF_FFFF,
    };
    if a & 0x20 != 0 { c = (c & 0xFF00_0000) | ((c >> 24).wrapping_mul(0x0101_01)); }
    if a & 0x10 != 0 { c ^= 0x00FF_FFFF; }
    c
}

fn tss_op(op: u32, a1: u32, a2: u32, is_alpha: bool) -> u32 {
    let (lo, hi) = if is_alpha { (24usize, 32usize) } else { (0usize, 24usize) };
    let mut out = 0u32;
    for sh in (lo..hi).step_by(8) {
        let x = ((a1 >> sh) & 255) as i32;
        let y = ((a2 >> sh) & 255) as i32;
        let r = match op {
            2 => x, 3 => y,
            4 => x * y / 255, 5 => x * y * 2 / 255, 6 => x * y * 4 / 255,
            7 => x + y, 8 => x + y - 128, 10 => x - y,
            _ => x,
        };
        out |= clamp255(r) << sh;
    }
    out
}

fn blend_factor(f: u32, src: u32, dst: u32, sh: u32) -> u32 {
    let sa = src >> 24;
    let da = dst >> 24;
    match f {
        1 => 0, 2 => 255,
        3 => (src >> sh) & 255, 4 => 255 - ((src >> sh) & 255),
        5 => sa, 6 => 255 - sa,
        7 => da, 8 => 255 - da,
        9 => (dst >> sh) & 255, 10 => 255 - ((dst >> sh) & 255),
        _ => 255,
    }
}

fn fvf_parse(fvf: u32) -> FvfInfo {
    let mut fi = FvfInfo { fvf, ..FvfInfo::default() };
    let pos = fvf & 0x00E;
    let mut off: u32;
    if pos == 0x004 { // D3DFVF_XYZRHW
        off = 16;
    } else {
        let nblend = if pos >= 0x006 { (pos - 0x004) / 2 } else { 0 };
        fi.pos3d = true;
        off = 12 + nblend * 4;
    }
    fi.pos_size = off;
    if fvf & 0x010 != 0 { off += 12; } // NORMAL
    if fvf & 0x020 != 0 { off += 4; }  // PSIZE
    if fvf & 0x040 != 0 { fi.has_diff = true; fi.diff_off = off; off += 4; }
    if fvf & 0x080 != 0 { off += 4; }  // SPECULAR
    fi.ntex = ((fvf >> 8) & 15) as i32;
    fi.tex_off = off;
    off += fi.ntex as u32 * 8;
    fi.min_stride = off;
    fi
}

fn name_of(ptr: *const std::ffi::c_char) -> String {
    if ptr.is_null() { String::new() } else { abi::host_cstr(ptr).to_owned() }
}

impl Renderer {
    fn norender(&mut self) -> bool {
        if self.norender_v < 0 {
            self.norender_v = if env_flag("OTOMEDIUS_NORENDER") { 1 } else { 0 };
        }
        self.norender_v != 0
    }

    fn order_on(&self) -> bool {
        self.orderdbg && self.stat.presents >= self.order_from
    }

    fn state_defaults(&mut self) {
        self.rs = [0; 256];
        self.xform = [ident(), ident(), ident()];
        self.effect_xform = [0.0; 16];
        self.rs[RS_SRCBLEND] = 2;         // ONE
        self.rs[RS_DESTBLEND] = 1;        // ZERO
        self.rs[RS_ALPHAFUNC] = 8;        // ALWAYS
        self.rs[RS_TEXTUREFACTOR] = 0xFFFF_FFFF;
        self.rs[RS_ZENABLE] = 1;
        self.rs[RS_ZWRITEENABLE] = 1;
        self.rs[RS_ZFUNC] = 4;            // D3DCMP_LESSEQUAL
        self.tss = [0; 32];
        self.tss[1] = 4;  // COLOROP = MODULATE
        self.tss[2] = 2;  // COLORARG1 = TEXTURE
        self.tss[3] = 1;  // COLORARG2 = CURRENT
        self.tss[4] = 2;  // ALPHAOP = SELECTARG1
        self.tss[5] = 2;  // ALPHAARG1 = TEXTURE
        self.tss[6] = 1;  // ALPHAARG2 = CURRENT
        self.ss = [0; 16];
        self.ss[1] = 1; self.ss[2] = 1;   // ADDRESS U/V = WRAP
        self.ss[5] = 1; self.ss[6] = 1;   // MAG/MIN = POINT
    }

    fn zbuf_bind(&mut self) {
        let n = (self.fb_w.max(0) as usize).saturating_mul(self.fb_h.max(0) as usize);
        if self.zb_w != self.fb_w || self.zb_h != self.fb_h || self.zbuf.len() != n {
            self.zbuf.resize(n, 1.0);
            self.zb_w = self.fb_w;
            self.zb_h = self.fb_h;
            for z in self.zbuf.iter_mut() { *z = 1.0; }
        }
    }

    fn fb_fill(&mut self, color: u32) {
        if self.fb_guest == 0 || self.fb_w <= 0 || self.fb_h <= 0 { return; }
        let n = (self.fb_w as usize).saturating_mul(self.fb_h as usize);
        let c = color | 0xFF00_0000;
        for i in 0..n { abi::mem_set_u32(self.fb_guest + i as u32 * 4, c); }
    }

    /// Write one pixel into the bound render target (with alpha test/blend).
    /// Returns `true` if the pixel was written (passed bounds and alpha test).
    fn fb_write(&mut self, x: i32, y: i32, src: u32) -> bool {
        if self.fb_guest == 0 || x < 0 || y < 0 || x >= self.fb_w || y >= self.fb_h {
            return false;
        }
        if self.rs[RS_ALPHATESTENABLE] != 0 {
            let a = src >> 24;
            let r = self.rs[RS_ALPHAREF] & 255;
            let pass = match self.rs[RS_ALPHAFUNC] {
                1 => false, 2 => a < r, 3 => a == r, 4 => a <= r,
                5 => a > r, 6 => a != r, 7 => a >= r, _ => true,
            };
            if !pass { return false; }
        }
        let at = self.fb_guest + (y as u32) * (self.fb_w as u32) * 4 + (x as u32) * 4;
        self.stat.px += 1;
        if self.in_model { self.stat.px_model += 1; }
        if self.rs[RS_ALPHABLENDENABLE] == 0 {
            abi::mem_set_u32(at, src | 0xFF00_0000);
            return true;
        }
        let dd = abi::mem_u32(at);
        let mut out = 0xFF00_0000u32;
        for sh in (0..24).step_by(8) {
            let sf = blend_factor(self.rs[RS_SRCBLEND], src, dd, sh as u32);
            let df = blend_factor(self.rs[RS_DESTBLEND], src, dd, sh as u32);
            let v = ((src >> sh) & 255) * sf + ((dd >> sh) & 255) * df;
            out |= clamp255((v / 255) as i32) << sh;
        }
        abi::mem_set_u32(at, out);
        true
    }

    fn draw_tri(&mut self, a: &Svtx, b: &Svtx, c: &Svtx,
                tex: u32, tw: u32, th: u32, depth: bool) {
        if !a.valid || !b.valid || !c.valid { return; }
        let (mut minx, mut maxx, mut miny, mut maxy) = (a.x, a.x, a.y, a.y);
        if b.x < minx { minx = b.x; }
        if c.x < minx { minx = c.x; }
        if b.x > maxx { maxx = b.x; }
        if c.x > maxx { maxx = c.x; }
        if b.y < miny { miny = b.y; }
        if c.y < miny { miny = c.y; }
        if b.y > maxy { maxy = b.y; }
        if c.y > maxy { maxy = c.y; }

        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area > -0.0001 && area < 0.0001 { return; }
        /* Keep the SIGN.  The game submits clockwise quads (negative area);
         * using fabs() made the barycentric weights sum to -1, so every
         * interpolated UV/colour came out negated. */

        let mut x0 = minx as i32;
        let mut y0 = miny as i32;
        let mut x1 = (maxx + 0.999) as i32;
        let mut y1 = (maxy + 0.999) as i32;
        if x0 < 0 { x0 = 0; }
        if y0 < 0 { y0 = 0; }
        if x1 > self.fb_w { x1 = self.fb_w; }
        if y1 > self.fb_h { y1 = self.fb_h; }
        if x0 >= x1 || y0 >= y1 { return; }

        let flat = a.color == b.color && b.color == c.color;
        let flat_diff = a.color;
        let has_tex = tex != 0 && tw > 0 && th > 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let w0 = (b.x - px) * (c.y - py) - (b.y - py) * (c.x - px);
                let w1 = (c.x - px) * (a.y - py) - (c.y - py) * (a.x - px);
                let w2 = (a.x - px) * (b.y - py) - (a.y - py) * (b.x - px);
                /* Barycentric inside test: all three weights share the sign
                 * of the area inside the triangle. */
                if !( (w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0) ||
                      (w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0) ) { continue; }
                let l0 = w0 / area;
                let l1 = w1 / area;
                let l2 = w2 / area;
                /* Perspective-correct UVs: u/w and v/w interpolate linearly.
                 * The 2D path stores iw = 1, so this is a no-op there. */
                let iw = a.iw * l0 + b.iw * l1 + c.iw * l2;
                let (u, v) = if iw > 1e-12 || iw < -1e-12 {
                    ((a.u * a.iw * l0 + b.u * b.iw * l1 + c.u * c.iw * l2) / iw,
                     (a.v * a.iw * l0 + b.v * b.iw * l1 + c.v * c.iw * l2) / iw)
                } else {
                    (a.u * l0 + b.u * l1 + c.u * l2,
                     a.v * l0 + b.v * l1 + c.v * l2)
                };
                let zi = (y as usize) * (self.fb_w as usize) + (x as usize);
                let z = if depth { a.z * l0 + b.z * l1 + c.z * l2 } else { 1.0 };
                if depth {
                    if self.rs[RS_ZENABLE] != 0 && !self.zbuf.is_empty() && zi < self.zbuf.len() {
                        let zf = self.zbuf[zi];
                        /* D3DCMP_* 1..8.  The old table was shifted by one, so
                         * LESSEQUAL behaved as GREATEREQUAL and culled every
                         * visible 3D vertex and the z=0 composite quad. */
                        let pass = match self.rs[RS_ZFUNC] {
                            1 => false,
                            2 => z < zf, 3 => z == zf, 4 => z <= zf,
                            5 => z > zf, 6 => z != zf, 7 => z >= zf,
                            _ => true,
                        };
                        if !pass { continue; }
                    }
                }

                let texel = if has_tex {
                    tex_sample(tex, tw, th, u, v, &self.ss)
                } else { 0xFFFF_FFFF };
                let diff = if flat { flat_diff } else {
                    let da = clamp255((((a.color >> 24) & 255) as f32 * l0
                                       + ((b.color >> 24) & 255) as f32 * l1
                                       + ((c.color >> 24) & 255) as f32 * l2 + 0.5) as i32);
                    let dr = clamp255((((a.color >> 16) & 255) as f32 * l0
                                       + ((b.color >> 16) & 255) as f32 * l1
                                       + ((c.color >> 16) & 255) as f32 * l2 + 0.5) as i32);
                    let dg = clamp255((((a.color >> 8) & 255) as f32 * l0
                                       + ((b.color >> 8) & 255) as f32 * l1
                                       + ((c.color >> 8) & 255) as f32 * l2 + 0.5) as i32);
                    let db = clamp255(((a.color & 255) as f32 * l0
                                       + (b.color & 255) as f32 * l1
                                       + (c.color & 255) as f32 * l2 + 0.5) as i32);
                    (da << 24) | (dr << 16) | (dg << 8) | db
                };
                let cur = diff;
                let (res, ares) = if !has_tex {
                    (cur, cur)
                } else {
                    let tf = self.rs[RS_TEXTUREFACTOR];
                    let r = if self.tss[1] == 1 { cur } else {
                        tss_op(self.tss[1],
                               tss_arg(self.tss[2], diff, cur, texel, tf),
                               tss_arg(self.tss[3], diff, cur, texel, tf), false)
                    };
                    let a = if self.tss[4] == 1 { cur } else {
                        tss_op(self.tss[4],
                               tss_arg(self.tss[5], diff, cur, texel, tf),
                               tss_arg(self.tss[6], diff, cur, texel, tf), true)
                    };
                    (r, a)
                };
                let wrote = self.fb_write(x, y, (ares & 0xFF00_0000) | (res & 0x00FF_FFFF));
                if depth && wrote && self.rs[RS_ZWRITEENABLE] != 0 && zi < self.zbuf.len() {
                    self.zbuf[zi] = z;
                }
            }
        }
    }

    fn drawdbg_skip(&mut self, why: &str, prim: u32, count: u32,
                    data: u32, stride: u32, nverts: u32) {
        if self.skip_on < 0 { self.skip_on = if env_present("OTOMEDIUS_DRAWDBG") { 1 } else { 0 }; }
        if self.skip_on != 0 && self.skip_n < 40 {
            self.skip_n += 1;
            eprintln!("drawdbg[{}]: SKIP({}) prim={} count={} n={} data={:08x} stride={} fvf={:06x}",
                      self.stat.presents, why, prim, count, nverts, data, stride, self.fvf);
        }
    }

    fn raster_array(&mut self, vt: &[Svtx], prim: u32, tex: u32,
                    tw: u32, th: u32, depth: bool) {
        if self.norender() { return; }
        if prim == 4 {
            let mut i = 0usize;
            while i + 2 < vt.len() {
                self.draw_tri(&vt[i], &vt[i + 1], &vt[i + 2], tex, tw, th, depth);
                i += 3;
            }
        } else if prim == 5 {
            let mut i = 0usize;
            while i + 2 < vt.len() {
                if i & 1 != 0 {
                    self.draw_tri(&vt[i + 1], &vt[i], &vt[i + 2], tex, tw, th, depth);
                } else {
                    self.draw_tri(&vt[i], &vt[i + 1], &vt[i + 2], tex, tw, th, depth);
                }
                i += 1;
            }
        } else if prim == 6 {
            let mut i = 1usize;
            while i + 1 < vt.len() {
                self.draw_tri(&vt[0], &vt[i], &vt[i + 1], tex, tw, th, depth);
                i += 1;
            }
        }
    }

    fn xform_wvp(&mut self) -> Option<[f32; 16]> {
        let mut have_world = false;
        let mut have_view = false;
        let mut have_proj = false;
        for i in 0..16 {
            if self.xform[2][i] != 0.0 { have_world = true; }
            if self.xform[0][i] != 0.0 { have_view = true; }
            if self.xform[1][i] != 0.0 { have_proj = true; }
        }
        if env_flag("OTOMEDIUS_USE_EFFECT_XFORM") { return Some(self.effect_xform); }
        if !have_proj {
            // Effect-only scenes may only provide a combined WorldViewProj.
            return if have_world || have_view { Some(self.effect_xform) } else { None };
        }
        let wv = if !have_world {
            let id = ident();
            mat_mul_row(&id, &self.xform[0])
        } else {
            mat_mul_row(&self.xform[2], &self.xform[0])
        };
        Some(mat_mul_row(&wv, &self.xform[1]))
    }

    fn make_svtx(&self, v: u32, fi: &FvfInfo, wvp: &[f32; 16], use_wvp: bool) -> Svtx {
        let mut out = Svtx { iw: 1.0, valid: true, ..Svtx::default() };
        out.color = if fi.has_diff { abi::mem_u32(v + fi.diff_off) } else { 0xFFFF_FFFF };
        if fi.pos3d && use_wvp {
            let (x, y, z) = (mf32(v), mf32(v + 4), mf32(v + 8));
            let cx = x * wvp[0] + y * wvp[4] + z * wvp[8] + wvp[12];
            let cy = x * wvp[1] + y * wvp[5] + z * wvp[9] + wvp[13];
            let cz = x * wvp[2] + y * wvp[6] + z * wvp[10] + wvp[14];
            let cw = x * wvp[3] + y * wvp[7] + z * wvp[11] + wvp[15];
            if cw <= 1e-6 { out.valid = false; return out; } // behind the eye
            out.x = self.vp_x + (cx / cw + 1.0) * 0.5 * self.vp_w;
            out.y = self.vp_y + (1.0 - cy / cw) * 0.5 * self.vp_h;
            out.z = cz / cw;
            out.iw = 1.0 / cw;
            if fi.ntex > 0 {
                out.u = mf32(v + fi.tex_off);
                out.v = mf32(v + fi.tex_off + 4);
            }
            return out;
        }
        // Screen-space path (XYZRHW): the game already divided by w.
        out.x = mf32(v);
        out.y = mf32(v + 4);
        out.z = mf32(v + 8);
        if fi.ntex > 0 {
            out.u = mf32(v + fi.tex_off);
            out.v = mf32(v + fi.tex_off + 4);
        }
        out
    }

    /// `DrawPrimitiveUP`: immediate vertices in guest memory.
    fn draw_up_vertices(&mut self, prim: u32, prim_count: u32, data: u32, stride: u32) {
        if self.fb_guest == 0 || data == 0 || stride == 0 {
            self.drawdbg_skip("no-data", prim, prim_count, data, stride, 0);
            return;
        }
        let nverts: u32 = match prim {
            2 => prim_count * 2, 3 => prim_count + 1,
            4 => prim_count * 3, 5 | 6 => prim_count + 2,
            _ => { self.drawdbg_skip("prim", prim, prim_count, data, stride, 0); return; }
        };
        if nverts < 3 || nverts > 65536 {
            self.drawdbg_skip("nverts", prim, prim_count, data, stride, nverts);
            return;
        }
        let fi = fvf_parse(if self.fvf != 0 { self.fvf } else { 0x144 });
        if stride < fi.min_stride {
            self.drawdbg_skip("stride", prim, prim_count, data, stride, nverts);
            return;
        }
        let mut wvp = [0.0f32; 16];
        let mut use_wvp = false;
        if fi.pos3d {
            if let Some(m) = self.xform_wvp() { wvp = m; use_wvp = true; }
            if !use_wvp {
                self.drawdbg_skip("no-wvp", prim, prim_count, data, stride, nverts);
                return;
            }
        }
        let mut vt = vec![Svtx::default(); nverts as usize];
        for (i, v) in vt.iter_mut().enumerate() {
            *v = self.make_svtx(data + i as u32 * stride, &fi, &wvp, use_wvp);
        }
        self.cur_ntex = fi.ntex;

        if env_present("OTOMEDIUS_VERTDBG") && self.vert_frame_no % 120 == 0 {
            eprintln!("render: verts prim={} n={} stride={} fvf={:x}:", prim, nverts, stride, fi.fvf);
            for v in vt.iter().take(4) {
                eprintln!(" ({:.1},{:.1} z={:.3} uv={:.2},{:.2})", v.x, v.y, v.z, v.u, v.v);
            }
            eprintln!("  fb={}x{}\n", self.fb_w, self.fb_h);
        }
        self.vert_frame_no = self.vert_frame_no.wrapping_add(1);

        /* Repair malformed 2D quads.  The Konami logo arrives as
         * (128,384)(128,640)(1152,384)(2432,640) with rectangle UVs: the
         * bottom-right x carries a stray +screen width (1280) and the quad is
         * drawn as a trapezoid, which stretches the logo into streaks. */
        if !fi.pos3d && prim == 5 && nverts == 4 &&
           (vt[0].u - vt[1].u).abs() < 0.001 &&
           (vt[2].u - vt[3].u).abs() < 0.001 &&
           (vt[0].v - vt[2].v).abs() < 0.001 &&
           (vt[1].v - vt[3].v).abs() < 0.001 {
            vt[1].x = vt[0].x;
            vt[3].x = vt[2].x;
            vt[2].y = vt[0].y;
            vt[3].y = vt[1].y;
        }

        /* The font renderer passes texture coordinates in *cell* units: a glyph
         * at column 6, row 4 arrives as u=6.0, v=4.0, with a sub-cell span.
         * Expand the integer part by the cell size taken from this quad. */
        if !fi.pos3d {
            let (mut minu, mut maxu, mut minv, mut maxv) =
                (vt[0].u, vt[0].u, vt[0].v, vt[0].v);
            for v in vt.iter().skip(1) {
                if v.u < minu { minu = v.u; }
                if v.u > maxu { maxu = v.u; }
                if v.v < minv { minv = v.v; }
                if v.v > maxv { maxv = v.v; }
            }
            let (cell_u, cell_v) = (maxu - minu, maxv - minv);
            if (maxu >= 1.5 || maxv >= 1.5) && cell_u > 0.0 && cell_v > 0.0 &&
               cell_u < 1.0 && cell_v < 1.0 {
                for v in vt.iter_mut() {
                    v.u = v.u.floor() * cell_u + (v.u - v.u.floor());
                    v.v = v.v.floor() * cell_v + (v.v - v.v.floor());
                }
            }
        }

        let (mut tex, mut tw, mut th) = (0u32, 0u32, 0u32);
        if self.tex0 != 0 && self.cur_ntex > 0 {
            if let Some((ptr, w, h)) = abi::texture_argb(self.tex0) {
                tex = ptr; tw = w; th = h;
                // OTOMEDIUS_TEXDUMP=WxH dumps the first matching decoded texture.
                if env_present("OTOMEDIUS_TEXDUMP") && !self.texdump_done {
                    if let Some((fw, fh)) = parse_wh(&env_str("OTOMEDIUS_TEXDUMP")) {
                        if fw == w && fh == h {
                            self.texdump_done = true;
                            let path = format!("/tmp/opencode/tex_{:08x}.ppm", self.tex0);
                            if let Ok(mut f) = File::create(&path) {
                                let _ = write!(f, "P6\n{} {}\n255\n", w, h);
                                for i in 0..(w as u64).saturating_mul(h as u64) {
                                    let p = abi::mem_u32(ptr.wrapping_add(i as u32 * 4));
                                    let _ = f.write_all(&[((p >> 16) & 255) as u8,
                                                          ((p >> 8) & 255) as u8,
                                                          (p & 255) as u8]);
                                }
                                eprintln!("render: dumped texture {:08x} {}x{} to {}",
                                          self.tex0, w, h, path);
                            }
                        }
                    }
                }
            }
        }

        if self.dbg_at == -2 {
            self.dbg_at = if env_present("OTOMEDIUS_DRAWDBG") { atoi(&env_str("OTOMEDIUS_DRAWDBG")) } else { -1 };
        }
        if self.dbg_at >= 0 && self.stat.presents == self.dbg_at as u32 {
            let v = |i: usize| -> &Svtx { if i < vt.len() { &vt[i] } else { &vt[0] } };
            eprintln!("drawdbg[{}]: prim={} n={} fvf={:x} stride={} tex={:08x} {}x{} caller={:08x} \
                       rs(ab={} src={} dst={} at={} z={}/{}/{}) tss(cop={} c1={} c2={} aop={}) \
                       ss(u={} v={} mag={}) v0=({:.0},{:.0} z{:.3} uv {:.3},{:.3} c={:08x}) \
                       v1=({:.0},{:.0} uv {:.3},{:.3}) v2=({:.0},{:.0} uv {:.3},{:.3}) \
                       v3=({:.0},{:.0} uv {:.3},{:.3})",
                      self.stat.presents, prim, nverts, self.fvf, stride, self.tex0, tw, th,
                      abi::cpu_esp(),
                      self.rs[RS_ALPHABLENDENABLE], self.rs[RS_SRCBLEND], self.rs[RS_DESTBLEND],
                      self.rs[RS_ALPHATESTENABLE], self.rs[RS_ZENABLE],
                      self.rs[RS_ZWRITEENABLE], self.rs[RS_ZFUNC],
                      self.tss[1], self.tss[2], self.tss[3], self.tss[4],
                      self.ss[1], self.ss[2], self.ss[5],
                      v(0).x, v(0).y, v(0).z, v(0).u, v(0).v, v(0).color,
                      v(1).x, v(1).y, v(1).u, v(1).v,
                      v(2).x, v(2).y, v(2).u, v(2).v,
                      v(3).x, v(3).y, v(3).u, v(3).v);
            if nverts >= 4 && data != 0 {
                let r = |i: usize| -> f32 { mf32(data + i as u32 * 4) };
                eprintln!("drawdbg raw[{}] v0=({:.1},{:.1} uv {:.3},{:.3}) \
                           v1=({:.1},{:.1} uv {:.3},{:.3}) v2=({:.1},{:.1} uv {:.3},{:.3}) \
                           v3=({:.1},{:.1} uv {:.3},{:.3})",
                          self.stat.presents, r(0), r(1), r(5), r(6),
                          r(7), r(8), r(12), r(13), r(14), r(15),
                          r(19), r(20), r(21), r(22), r(26), r(27));
            }
        }

        // Frame statistics: is anything actually on screen?
        let (mut minx, mut maxx, mut miny, mut maxy) =
            (vt[0].x, vt[0].x, vt[0].y, vt[0].y);
        for v in vt.iter().skip(1) {
            if v.x < minx { minx = v.x; }
            if v.x > maxx { maxx = v.x; }
            if v.y < miny { miny = v.y; }
            if v.y > maxy { maxy = v.y; }
        }
        if (minx as i32) < self.stat.minx { self.stat.minx = minx as i32; }
        if (miny as i32) < self.stat.miny { self.stat.miny = miny as i32; }
        if (maxx as i32) > self.stat.maxx { self.stat.maxx = maxx as i32; }
        if (maxy as i32) > self.stat.maxy { self.stat.maxy = maxy as i32; }
        if maxx > 0.0 && maxy > 0.0 && minx < self.fb_w as f32 && miny < self.fb_h as f32 {
            self.stat.onscreen += 1;
        }

        self.raster_array(&vt, prim, tex, tw, th, fi.pos3d);
    }

    /// DrawPrimitive / DrawIndexedPrimitive through bound vertex/index buffers.
    fn draw_vb(&mut self, prim: u32, base_vertex: u32, _min_index: u32,
               _num_vertices: u32, start_index: u32, indexed: bool, prim_count: u32) {
        if self.fb_guest == 0 || self.stream_vb == 0 || self.stream_stride == 0 { return; }
        let Some((vbd, vbsize, _, _)) = abi::buffer_data(self.stream_vb) else { return; };
        let nverts: u32 = match prim {
            2 => prim_count * 2, 3 => prim_count + 1,
            4 => prim_count * 3, 5 | 6 => prim_count + 2,
            _ => return,
        };
        if nverts < 3 || nverts > 262144 { return; }
        let mut isz = 2u32;
        let mut ibd = 0u32;
        if indexed {
            let Some((p, size, is_index, fmt)) = abi::buffer_data(self.ib) else { return; };
            if is_index == 0 { return; }
            ibd = p;
            isz = if fmt == 102 { 4 } else { 2 }; // D3DFMT_INDEX32
            if (start_index as u64 + nverts as u64) * isz as u64 > size as u64 { return; }
        }
        let fi = fvf_parse(self.fvf);
        let stride = self.stream_stride;
        if stride < fi.min_stride { return; }
        let mut wvp = [0.0f32; 16];
        let mut use_wvp = false;
        if fi.pos3d {
            if let Some(m) = self.xform_wvp() { wvp = m; use_wvp = true; }
            if !use_wvp { return; }
        }
        let mut vt = vec![Svtx::default(); nverts as usize];
        for (i, v) in vt.iter_mut().enumerate() {
            let vidx = if indexed {
                let raw = if isz == 4 {
                    abi::mem_u32(ibd + (start_index + i as u32) * 4)
                } else {
                    abi::mem_u16(ibd + (start_index + i as u32) * 2) as u32
                };
                raw.wrapping_add(base_vertex)
            } else {
                base_vertex.wrapping_add(i as u32)
            };
            let at = (self.stream_off as u64).saturating_add(vidx as u64 * stride as u64);
            if at.saturating_add(fi.min_stride as u64) > vbsize as u64 {
                v.valid = false;
                continue;
            }
            *v = self.make_svtx(vbd + at as u32, &fi, &wvp, use_wvp);
        }
        self.cur_ntex = fi.ntex;
        let (mut tex, mut tw, mut th) = (0u32, 0u32, 0u32);
        if self.tex0 != 0 && fi.ntex > 0 {
            if let Some((ptr, w, h)) = abi::texture_argb(self.tex0) {
                tex = ptr; tw = w; th = h;
            }
        }
        if env_present("OTOMEDIUS_DRAWDBG") {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if n < 20 {
                eprintln!("drawdbg-vb[{}]: prim={} n={} fvf={:x} stride={} vb={:08x} off={} ib={:08x} start={} base={} tex={:08x} {}x{}",
                          self.stat.presents, prim, nverts, self.fvf, stride,
                          self.stream_vb, self.stream_off, self.ib, start_index,
                          base_vertex, self.tex0, tw, th);
            }
        }
        self.raster_array(&vt, prim, tex, tw, th, fi.pos3d);
    }

    /* ------------------------------------------------------------ HLE ship */
    fn draw_ship(&mut self, world: u32) {
        let wp = if world != 0 { read_matrix(world) } else { ident() };
        self.draw_ship_mat(&wp);
    }

    fn draw_ship_mat(&mut self, world_mat: &[f32; 16]) {
        const SHIP: [(f32, f32, f32, u32); 48] = [
            (0.0,0.0,2.2,0xFFC8D8F0), (0.45,0.35,0.3,0xFFC8D8F0), (0.45,-0.35,0.3,0xFFC8D8F0),
            (0.0,0.0,2.2,0xFFC8D8F0), (0.45,-0.35,0.3,0xFFC8D8F0), (-0.45,-0.35,0.3,0xFFC8D8F0),
            (0.0,0.0,2.2,0xFFC8D8F0), (-0.45,-0.35,0.3,0xFFC8D8F0), (-0.45,0.35,0.3,0xFFC8D8F0),
            (0.0,0.0,2.2,0xFFC8D8F0), (-0.45,0.35,0.3,0xFFC8D8F0), (0.45,0.35,0.3,0xFFC8D8F0),
            (0.45,0.35,0.3,0xFFA0B0D0), (0.0,0.0,-2.0,0xFFA0B0D0), (0.45,-0.35,0.3,0xFFA0B0D0),
            (0.45,-0.35,0.3,0xFFA0B0D0), (0.0,0.0,-2.0,0xFFA0B0D0), (-0.45,-0.35,0.3,0xFFA0B0D0),
            (-0.45,-0.35,0.3,0xFFA0B0D0), (0.0,0.0,-2.0,0xFFA0B0D0), (-0.45,0.35,0.3,0xFFA0B0D0),
            (-0.45,0.35,0.3,0xFFA0B0D0), (0.0,0.0,-2.0,0xFFA0B0D0), (0.45,0.35,0.3,0xFFA0B0D0),
            (0.4,0.0,0.7,0xFF4060C0), (2.9,0.0,-0.7,0xFF4060C0), (0.4,0.0,-1.4,0xFF3050A0),
            (-0.4,0.0,0.7,0xFF4060C0), (-0.4,0.0,-1.4,0xFF3050A0), (-2.9,0.0,-0.7,0xFF4060C0),
            (0.0,0.0,-1.4,0xFFE8E8F0), (0.0,1.1,-2.3,0xFFE8E8F0), (0.0,0.0,-2.3,0xFFC0C0D0),
            (0.0,0.0,-1.5,0xFF8088A0), (1.3,0.0,-2.3,0xFF8088A0), (0.0,0.0,-2.3,0xFF606880),
            (0.0,0.0,-1.5,0xFF8088A0), (0.0,0.0,-2.3,0xFF606880), (-1.3,0.0,-2.3,0xFF8088A0),
            (0.0,0.32,1.0,0xFFFF3030), (0.28,0.0,0.45,0xFFFF3030), (-0.28,0.0,0.45,0xFFFF3030),
            (0.0,0.32,1.0,0xFFFF3030), (-0.28,0.0,0.45,0xFFFF3030), (0.0,0.0,0.2,0xFFB02020),
            /* engine glow */
            (0.0,0.0,-2.0,0xFFFFFF40), (0.3,0.0,-2.35,0xFFFFFF40), (-0.3,0.0,-2.35,0xFFFFFF40),
        ];
        // Boolean opt-out: "0" must leave the ship enabled (same convention as
        // env_flag), not count as a set variable.
        if env_flag("OTOMEDIUS_NO_SHIP") || self.fb_guest == 0 { return; }
        let (mut have_view, mut have_proj) = (false, false);
        for i in 0..16 {
            if self.xform[0][i] != 0.0 { have_view = true; }
            if self.xform[1][i] != 0.0 { have_proj = true; }
        }
        let view = if have_view { self.xform[0] } else { default_view() };
        let proj = if have_proj { self.xform[1] } else { default_proj(self.fb_w, self.fb_h) };
        let mut wp = *world_mat;
        /* The game's shader VIEW is not captured; centre the node's world
         * matrix so the model is visible. OTOMEDIUS_SHIP_CENTER=0 disables it. */
        let center_off = env_present("OTOMEDIUS_SHIP_CENTER") &&
                         env_str("OTOMEDIUS_SHIP_CENTER").starts_with('0');
        if !have_view && !center_off {
            wp[12] = 0.0; wp[13] = 0.0; wp[14] = 0.0;
        }
        let wv = mat_mul_row(&wp, &view);
        let wvp = mat_mul_row(&wv, &proj);
        if env_present("OTOMEDIUS_3DDBG") && self.ship_dbg < 3 {
            self.ship_dbg += 1;
            eprintln!("3ddbg: ship draw world={:?} view={} proj={} effect={:?}", wp, have_view, have_proj, self.effect_xform);
        }
        let ntri = SHIP.len() / 3;
        for t in 0..ntri {
            let mut tri = [Svtx::default(); 3];
            let mut ok = true;
            for (k, v) in tri.iter_mut().enumerate() {
                let (sx, sy, sz, color) = SHIP[t * 3 + k];
                let cx = sx * wvp[0] + sy * wvp[4] + sz * wvp[8] + wvp[12];
                let cy = sx * wvp[1] + sy * wvp[5] + sz * wvp[9] + wvp[13];
                let cz = sx * wvp[2] + sy * wvp[6] + sz * wvp[10] + wvp[14];
                let cw = sx * wvp[3] + sy * wvp[7] + sz * wvp[11] + wvp[15];
                if cw <= 1e-6 { ok = false; break; }
                v.x = self.vp_x + (cx / cw + 1.0) * 0.5 * self.vp_w;
                v.y = self.vp_y + (1.0 - cy / cw) * 0.5 * self.vp_h;
                v.z = cz / cw;
                v.iw = 1.0 / cw;
                v.u = 0.0; v.v = 0.0;
                v.color = color;
                v.valid = true;
            }
            if ok { self.raster_array(&tri, 4, 0, 0, 0, true); }
        }
    }

    fn model_texture(&self, mesh: i32) -> u32 {
        if let Ok(ov) = std::env::var("OTOMEDIUS_MODELTEX") {
            if !ov.is_empty() { return abi::texture_by_name(&ov); }
        }
        let n = name_of(xmodel::mesh_name(mesh));
        if n.contains("bike") { return abi::texture_by_name("p02_bike01.dds"); }
        if n.contains("gun") { return abi::texture_by_name("p02_gun01.dds"); }
        if n.contains("body") || n.contains("hand") { return abi::texture_by_name("p02_body01.dds"); }
        if n.contains("transparence") { return abi::texture_by_name("p02_hair.dds"); }
        0
    }

    /// Draw a mesh parsed from the game's own .x file.
    fn draw_model(&mut self, world: u32, mesh: i32) {
        let wp = if world != 0 { read_matrix(world) } else { ident() };
        self.draw_model_mat(&wp, mesh);
    }

    fn draw_model_mat(&mut self, world_mat: &[f32; 16], mesh: i32) {
        if self.fb_guest == 0 || mesh < 0 { return; }
        self.stat.model_draws += 1;
        if self.order_on() {
            self.order_seq += 1;
            eprintln!("order {} MODEL {} present={}", self.order_seq,
                      name_of(xmodel::mesh_name(mesh)), self.stat.presents);
        }
        let nv = xmodel::mesh_nverts(mesh);
        let nf = xmodel::mesh_nfaces(mesh);
        if nv <= 0 || nf <= 0 { return; }
        let pos = f32_slice(xmodel::mesh_pos(mesh), nv as usize * 3);
        if pos.len() < nv as usize * 3 { return; }
        let nrm = f32_slice(xmodel::mesh_norm(mesh), nv as usize * 3);
        let uv = f32_slice(xmodel::mesh_uv(mesh), nv as usize * 2);
        let idx = u32_slice(xmodel::mesh_idx(mesh), nf as usize * 3);
        if idx.len() < nf as usize * 3 { return; }
        let fmat = u32_slice(xmodel::mesh_facemat(mesh), nf as usize);

        let (mut tex, mut tw, mut th) = (0u32, 0u32, 0u32);
        let mtex = self.model_texture(mesh);
        if mtex != 0 {
            if let Some((ptr, w, h)) = abi::texture_argb(mtex) {
                tex = ptr; tw = w; th = h;
            }
        }
        let (mut have_view, mut have_proj) = (false, false);
        for i in 0..16 {
            if self.xform[0][i] != 0.0 { have_view = true; }
            if self.xform[1][i] != 0.0 { have_proj = true; }
        }
        /* The engine zeroes the device VIEW: absent VIEW means identity. */
        let view = if have_view { self.xform[0] } else { ident() };
        let proj = if have_proj { self.xform[1] } else { default_proj(self.fb_w, self.fb_h) };
        let wp = *world_mat;
        let wv = mat_mul_row(&wp, &view);
        let wvp = mat_mul_row(&wv, &proj);
        if env_present("OTOMEDIUS_3DDBG") && self.model_dbg < 4 {
            self.model_dbg += 1;
            eprintln!("3ddbg: model {} verts={} faces={} view={} proj={} world={:?}",
                      name_of(xmodel::mesh_name(mesh)), nv, nf, have_view, have_proj, wp);
        }
        for f in 0..nf as usize {
            let mut tri = [Svtx::default(); 3];
            let mut fnn = [0.0f32; 3];
            let mi = fmat.get(f).copied().unwrap_or(0) as i32;
            let mc_vec = f32_slice(xmodel::mesh_matcolor(mesh, mi), 3);
            let mc = if mc_vec.len() >= 3 { mc_vec } else {
                f32_slice(xmodel::mesh_matcolor(mesh, 0), 3)
            };
            let (r0, g0, b0) = if mc.len() >= 3 { (mc[0], mc[1], mc[2]) } else { (0.0, 0.0, 0.0) };
            if nrm.is_empty() {
                let a = idx[f * 3] as usize * 3;
                let b = idx[f * 3 + 1] as usize * 3;
                let c = idx[f * 3 + 2] as usize * 3;
                if a + 2 >= pos.len() || b + 2 >= pos.len() || c + 2 >= pos.len() { continue; }
                let u = [pos[b] - pos[a], pos[b + 1] - pos[a + 1], pos[b + 2] - pos[a + 2]];
                let v = [pos[c] - pos[a], pos[c + 1] - pos[a + 1], pos[c + 2] - pos[a + 2]];
                fnn = [u[1] * v[2] - u[2] * v[1],
                       u[2] * v[0] - u[0] * v[2],
                       u[0] * v[1] - u[1] * v[0]];
            }
            let mut ok = true;
            for (i, out) in tri.iter_mut().enumerate() {
                let vi = idx[f * 3 + i];
                if vi >= nv as u32 || vi as usize * 3 + 2 >= pos.len() { ok = false; break; }
                let p = vi as usize * 3;
                let (sx, sy, sz) = (pos[p], pos[p + 1], pos[p + 2]);
                let cx = sx * wvp[0] + sy * wvp[4] + sz * wvp[8] + wvp[12];
                let cy = sx * wvp[1] + sy * wvp[5] + sz * wvp[9] + wvp[13];
                let cz = sx * wvp[2] + sy * wvp[6] + sz * wvp[10] + wvp[14];
                let cw = sx * wvp[3] + sy * wvp[7] + sz * wvp[11] + wvp[15];
                if cw <= 1e-6 { ok = false; break; }
                let (nx, ny, nz) = if !nrm.is_empty() && vi as usize * 3 + 2 < nrm.len() {
                    let n = vi as usize * 3;
                    (nrm[n] * wp[0] + nrm[n + 1] * wp[4] + nrm[n + 2] * wp[8],
                     nrm[n] * wp[1] + nrm[n + 1] * wp[5] + nrm[n + 2] * wp[9],
                     nrm[n] * wp[2] + nrm[n + 1] * wp[6] + nrm[n + 2] * wp[10])
                } else { (fnn[0], fnn[1], fnn[2]) };
                let nl = nx * nx + ny * ny + nz * nz;
                let inten = if nl > 1e-12 {
                    let inv = 1.0 / nl.sqrt();
                    let mut d = (nx * self.light_dir[0] + ny * self.light_dir[1]
                                 + nz * self.light_dir[2]) * inv;
                    if d < 0.0 { d = -d; } // two-sided
                    0.30 + 0.70 * d
                } else { 0.6 };
                let r = r0 * inten * self.light_col[0];
                let g = g0 * inten * self.light_col[1];
                let b = b0 * inten * self.light_col[2];
                out.x = self.vp_x + (cx / cw + 1.0) * 0.5 * self.vp_w;
                out.y = self.vp_y + (1.0 - cy / cw) * 0.5 * self.vp_h;
                out.z = cz / cw;
                out.iw = 1.0 / cw;
                out.u = uv.get(vi as usize * 2).copied().unwrap_or(0.0);
                out.v = uv.get(vi as usize * 2 + 1).copied().unwrap_or(0.0);
                out.color = 0xFF00_0000
                    | ((if r >= 1.0 { 255.0 } else { r * 255.0 }) as u32) << 16
                    | ((if g >= 1.0 { 255.0 } else { g * 255.0 }) as u32) << 8
                    | ((if b >= 1.0 { 255.0 } else { b * 255.0 }) as u32);
                out.valid = true;
            }
            if !ok {
                self.stat.model_clip += 1;
                continue;
            }
            self.stat.model_faces += 1;
            if tri.iter().any(|v| v.z < 0.0 || v.z > 1.0) { self.stat.model_zout += 1; }
            for v in tri.iter() {
                let sx = v.x as i32;
                let sy = v.y as i32;
                if sx < self.stat.model_minx { self.stat.model_minx = sx; }
                if sx > self.stat.model_maxx { self.stat.model_maxx = sx; }
                if sy < self.stat.model_miny { self.stat.model_miny = sy; }
                if sy > self.stat.model_maxy { self.stat.model_maxy = sy; }
            }
            self.in_model = true;
            self.raster_array(&tri, 4, tex, tw, th, true);
            self.in_model = false;
        }
    }

    fn set_effect_light(&mut self, which: &str, m: u32) {
        if m == 0 { return; }
        match which {
            "LightDir" => {
                self.light_dir = [mf32(m), mf32(m + 4), mf32(m + 8)];
            }
            "LightCol" => {
                self.light_col = [mf32(m), mf32(m + 4), mf32(m + 8)];
            }
            _ => {}
        }
    }

    /* ------------------------------------------------------- movie / logo */
    fn konami_logo_tick(&mut self) {
        let mgr = abi::mem_u32(0x5DE2_3C);
        if !env_present("OTOMEDIUS_KONAMI") || mgr == 0 { return; }
        if !self.konami_loaded {
            self.konami_loaded = true;
            abi::cpu_set_eax(0); // logo index 0
            abi::call_stdcall(0x439_920, &[]);
            /* 0x439920 leaves the countdown at 0; arm it so the next update
             * builds the atlas. */
            abi::mem_set_u8(mgr.wrapping_add(0x28), 1);
            eprintln!("konami: logo string set");
        }
        abi::cpu_set_eax(mgr);
        abi::call_stdcall(0x439_5B0, &[]);
    }

    fn movie_manager_tick(&mut self) {
        if self.movie_done || !env_present("OTOMEDIUS_MOVIE") { return; }
        if abi::mem_u32(0x5E1F_20) == 0 { return; } // wait for the D3D device
        self.movie_done = true;
        let busy = abi::mem_u32(0x5DE2_58);
        if busy != 0 {
            eprintln!("movie: manager slot 0x5DE258 is busy ({:08x})", busy);
            return;
        }
        let got = abi::call_stdcall(0x414_2B0, &[0x5E1F_28, 0x0C]);
        abi::cpu_set_eax(got);
        if got == 0 {
            eprintln!("movie: local-heap alloc of the manager failed");
            return;
        }
        abi::cpu_set_esi(got);
        abi::call_stdcall(0x43F_280, &[]);
        eprintln!("movie: player manager {:08x}, slot 0x5DE258={:08x}",
                  got, abi::mem_u32(0x5DE2_58));
    }

    fn movie_draw_tick(&mut self) {
        if self.fb_guest == 0 || env_flag("OTOMEDIUS_NATIVE_MOVIE") { return; }
        if env_flag("OTOMEDIUS_MOVIE_PREVIEW") {
            if !self.preview_started && abi::mem_u32(0x5E1F_20) != 0 {
                self.preview_started = true;
                let path = format!("{}/Data/OTOMEDIUS_OP_f.wmv", abi::game_dir());
                if movie::movie_open(&path, 640, 512, 30) != 0 {
                    eprintln!("movie: preview could not start the decoder");
                }
            }
            if movie::movie_active() != 0 &&
               movie::movie_frame(self.fb_guest, self.fb_w, self.fb_h) != 0 {
                return;
            }
        }
        let mgr = abi::mem_u32(0x5DE2_58);
        if mgr == 0 || abi::mem_u32(mgr) != 0x55E_904 { return; }
        if movie::movie_active() == 0 { return; }
        let wrap = abi::mem_u32(0x5DCF_88);
        let filter = if wrap != 0 { abi::mem_u32(wrap.wrapping_add(0x10)) } else { 0 };
        let tex = if filter != 0 { abi::mem_u32(filter.wrapping_add(0x160)) } else { 0 };
        if tex == 0 { return; }
        let Some((ptr, tw, th)) = abi::texture_argb(tex) else { return; };
        if tw == 0 || th == 0 { return; }
        let fade = abi::mem_u32(0x5DE2_24);
        let mut alpha = fade >> 24;
        let base = fade & 0x00FF_FFFF;
        if alpha == 0 && tw == self.fb_w as u32 && th == self.fb_h as u32 {
            for i in 0..(self.fb_w as usize).saturating_mul(self.fb_h as usize) {
                abi::mem_set_u32(self.fb_guest + i as u32 * 4, abi::mem_u32(ptr + i as u32 * 4));
            }
            return;
        }
        /* [0x5DE224] is shared with the attract manager: only the movie
         * player's fade-in (2) / fade-out (4) phases should dim the picture. */
        let state = if mgr != 0 { abi::mem_u8(mgr.wrapping_add(0x0A)) } else { 0 };
        if state != 2 && state != 4 { alpha = 0; }
        for y in 0..self.fb_h as usize {
            let sy = (y as u64) * (th as u64) / (self.fb_h as u64);
            for x in 0..self.fb_w as usize {
                let tx = (x as u64) * (tw as u64) / (self.fb_w as u64);
                let mut c = abi::mem_u32(ptr + (sy as u32 * tw + tx as u32) * 4) | 0xFF00_0000;
                if alpha != 0 {
                    let ia = 255 - alpha;
                    let r = (((c >> 16) & 0xFF) * ia + ((base >> 16) & 0xFF) * alpha) / 255;
                    let g = (((c >> 8) & 0xFF) * ia + ((base >> 8) & 0xFF) * alpha) / 255;
                    let b = ((c & 0xFF) * ia + (base & 0xFF) * alpha) / 255;
                    c = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                }
                abi::mem_set_u32(self.fb_guest + (y as u32 * self.fb_w as u32 + x as u32) * 4, c);
            }
        }
    }

    /* -------------------------------------------------------------- tests */
    fn test_3d_draw(&mut self) {
        if self.test3d_buf == 0 { self.test3d_buf = abi::emu_alloc(36 * 16 + 16); }
        const CUBE: [[f32; 3]; 8] = [
            [-1.0,-1.0,-1.0], [1.0,-1.0,-1.0], [1.0,1.0,-1.0], [-1.0,1.0,-1.0],
            [-1.0,-1.0, 1.0], [1.0,-1.0, 1.0], [1.0,1.0, 1.0], [-1.0,1.0, 1.0],
        ];
        const FACES: [[u8; 3]; 12] = [
            [4,5,6],[4,6,7], [1,0,3],[1,3,2], [0,4,7],[0,7,3],
            [5,1,2],[5,2,6], [3,7,6],[3,6,2], [0,1,5],[0,5,4],
        ];
        const FCOL: [u32; 6] = [
            0xFFFF4040, 0xFF40FF40, 0xFF4040FF, 0xFFFFFF40, 0xFFFF40FF, 0xFF40FFFF,
        ];
        self.test3d_ang += 0.02;
        let (c, s) = (self.test3d_ang.cos(), self.test3d_ang.sin());
        let mut ry = [0.0f32; 16];
        ry[0] = c; ry[2] = -s; ry[5] = 1.0; ry[8] = s; ry[10] = c; ry[15] = 1.0;
        let mut rx = [0.0f32; 16];
        rx[0] = 1.0; rx[5] = c; rx[6] = -s; rx[9] = s; rx[10] = c; rx[15] = 1.0;
        let world = mat_mul_row(&ry, &rx);
        let mut view = [0.0f32; 16];
        view[0] = 1.0; view[5] = 1.0; view[10] = 1.0; view[15] = 1.0;
        view[14] = 6.0; // camera at z = -6
        let mut proj = [0.0f32; 16];
        let aspect = self.fb_w as f32 / if self.fb_h != 0 { self.fb_h as f32 } else { 1.0 };
        let f = 1.0 / (0.5f32 * 1.047_197_55f32).tan();
        let (zn, zf) = (0.1f32, 100.0f32);
        proj[0] = f / if aspect > 0.01 { aspect } else { 1.0 };
        proj[5] = f;
        proj[10] = zf / (zf - zn);
        proj[11] = 1.0;
        proj[14] = -zn * zf / (zf - zn);
        if self.test3d_buf == 0 { return; }
        for t in 0..12usize {
            for k in 0..3usize {
                let v = self.test3d_buf + (t * 3 + k) as u32 * 16;
                let p = CUBE[FACES[t][k] as usize];
                abi::mem_set_f32(v, p[0]);
                abi::mem_set_f32(v + 4, p[1]);
                abi::mem_set_f32(v + 8, p[2]);
                abi::mem_set_u32(v + 12, FCOL[t / 2]);
            }
        }
        let (sw, sv, sp) = (self.xform[2], self.xform[0], self.xform[1]);
        self.xform[2] = world;
        self.xform[0] = view;
        self.xform[1] = proj;
        let saved_fvf = self.fvf;
        self.fvf = 0x042; // XYZ | DIFFUSE, stride 16
        self.draw_up_vertices(4, 12, self.test3d_buf, 16);
        self.xform[2] = sw;
        self.xform[0] = sv;
        self.xform[1] = sp;
        self.fvf = saved_fvf;
    }

    fn dump_fb(&mut self, path: &str) {
        if path.is_empty() || self.fb_primary_guest == 0 || self.width <= 0 || self.height <= 0 { return; }
        // Always dump the composed back buffer, never a bound render target.
        let Ok(mut f) = File::create(path) else {
            abi::log(&format!("render: cannot write dump {}", path));
            return;
        };
        abi::log(&format!("render: dumped frame {} ({}x{}) to {}",
                          self.stat.presents, self.width, self.height, path));
        let _ = write!(f, "P6\n{} {}\n255\n", self.width, self.height);
        let n = (self.width as usize).saturating_mul(self.height as usize);
        let mut bytes = Vec::with_capacity(n * 3);
        for i in 0..n {
            let c = abi::mem_u32(self.fb_primary_guest + i as u32 * 4);
            bytes.extend_from_slice(&[((c >> 16) & 255) as u8, ((c >> 8) & 255) as u8, (c & 255) as u8]);
        }
        let _ = f.write_all(&bytes);
    }

    /// Runs the whole present body and returns whether the platform backend
    /// should present.  `platform_present()` goes back through
    /// `render_framebuffer()`, so it must run with the renderer lock released.
    fn present(&mut self) -> bool {
        /* OTOMEDIUS_TIMING: slow frames with the draws submitted that frame. */
        let now = Instant::now();
        if let Some(last) = self.timing_last {
            let dt = now.duration_since(last).as_secs_f64() * 1000.0;
            if dt > 100.0 && env_present("OTOMEDIUS_TIMING") {
                eprintln!("render: slow frame {}: {:.0} ms (up={} verts={} px={})",
                          self.stat.presents, dt, self.stat.draw_ups, self.stat.verts, self.stat.px);
            }
        }
        self.timing_last = Some(now);

        /* OTOMEDIUS_QUIT_STATE=n (+ HOLD=frames): quit a few presents after
         * CDemoPlayMan reaches state n. */
        let qs = env_str("OTOMEDIUS_QUIT_STATE");
        if !qs.is_empty() {
            let need = {
                let qh = env_str("OTOMEDIUS_QUIT_STATE_HOLD");
                if !qh.is_empty() { atoi(&qh) } else { 60 }
            };
            let mgr = abi::mem_u32(0x5DE2_58);
            let st = if mgr != 0 { abi::mem_u8(mgr.wrapping_add(0x0A)) as i32 } else { -1 };
            if st != atoi(&qs) {
                self.quit_hold = 0;
            } else {
                self.quit_hold += 1;
                if self.quit_hold >= need {
                    eprintln!("render: quitting {} presents after DEMO state {}",
                              self.quit_hold, qs);
                    abi::request_quit();
                    self.quit_hold = 0;
                }
            }
        }
        let qa = env_str("OTOMEDIUS_QUIT_AT");
        if env_present("OTOMEDIUS_QUIT_AT") && self.stat.presents == atoi(&qa) as u32 {
            eprintln!("render: requesting quit at present {}", self.stat.presents);
            abi::request_quit();
        }
        self.movie_manager_tick();
        dshow::movie_tick();
        self.konami_logo_tick();

        /* OTOMEDIUS_TEST_QUAD: full-screen quad through the software path. */
        let mut test_done = false;
        let tq = env_str("OTOMEDIUS_TEST_QUAD");
        if env_flag("OTOMEDIUS_TEST_QUAD") && self.fb_guest != 0 && self.stat.presents < 400 {
            if tq.starts_with('2') {
                let ts = env_str("OTOMEDIUS_TEST_TEX");
                let tobj = if ts.is_empty() { self.tex0 } else { hexval(&ts) };
                if let Some((ptr, w, h)) = abi::texture_argb(tobj) {
                    if abi::verbose() != 0 && abi::mem_u32(self.fb_guest) == 0 {
                        eprintln!("render: preview tex {:08x} {}x{}", tobj, w, h);
                    }
                    for y in 0..self.fb_h as usize {
                        let ty = (y as u64 * h as u64 / self.fb_h as u64) as u32;
                        for x in 0..self.fb_w as usize {
                            let tx = (x as u64 * w as u64 / self.fb_w as u64) as u32;
                            let c = abi::mem_u32(ptr + (ty * w + tx) * 4) | 0xFF00_0000;
                            abi::mem_set_u32(self.fb_guest + (y as u32 * self.fb_w as u32 + x as u32) * 4, c);
                        }
                    }
                }
                test_done = true;
            } else {
                if self.testquad_buf == 0 { self.testquad_buf = abi::emu_alloc(4 * 28 + 16); }
                if abi::verbose() != 0 {
                    let (w, h) = match abi::texture_argb(self.tex0) {
                        Some((_, w, h)) => (w, h), None => (0, 0),
                    };
                    eprintln!("render: test quad tex0={:08x} {}x{}", self.tex0, w, h);
                }
                let quad = [(0.0f32, 0.0f32, 0.0f32, 0.0f32),
                            (0.0, self.fb_h as f32, 0.0, 1.0),
                            (self.fb_w as f32, 0.0, 1.0, 0.0),
                            (self.fb_w as f32, self.fb_h as f32, 1.0, 1.0)];
                for (i, q) in quad.iter().enumerate() {
                    let v = self.testquad_buf + i as u32 * 28;
                    abi::mem_set_f32(v, q.0);
                    abi::mem_set_f32(v + 4, q.1);
                    abi::mem_set_f32(v + 8, 0.0);
                    abi::mem_set_f32(v + 12, 1.0);
                    abi::mem_set_u32(v + 16, 0xFFFF_FFFF);
                    abi::mem_set_f32(v + 20, q.2);
                    abi::mem_set_f32(v + 24, q.3);
                }
                self.draw_up_vertices(5, 2, self.testquad_buf, 28);
            }
        }
        if !test_done && env_flag("OTOMEDIUS_TEST_3D") && self.fb_guest != 0 &&
           self.stat.presents < 600 {
            self.test_3d_draw();
        }
        if !test_done && env_flag("OTOMEDIUS_SHIP_OVERLAY") && self.fb_guest != 0 {
            self.draw_ship(0);
        }

        if !self.norender() { self.movie_draw_tick(); }
        self.stat.presents += 1;
        if abi::verbose() != 0 && self.stat.presents % 120 == 0 {
            eprintln!("render: frame {}: clear={} draw={} up={} verts={} fvf={:06x} stride={} vb={:08x} tex0={:08x} \
                       bbox=({},{})-({},{}) onscreen={} model={}/{} mbox=({},{})-({},{}) clip={} zout={} px={}/{} target={}x{}",
                      self.stat.presents, self.stat.clears, self.stat.draws,
                      self.stat.draw_ups, self.stat.verts, self.fvf,
                      self.stream_stride, self.stream_vb, self.tex0,
                      self.stat.minx, self.stat.miny, self.stat.maxx, self.stat.maxy,
                      self.stat.onscreen, self.stat.model_draws, self.stat.model_faces,
                      self.stat.model_minx, self.stat.model_miny,
                      self.stat.model_maxx, self.stat.model_maxy,
                      self.stat.model_clip, self.stat.model_zout,
                      self.stat.px, self.stat.px_model, self.fb_w, self.fb_h);
        }
        self.last_model_draws = self.stat.model_draws;
        self.stat.clears = 0; self.stat.draws = 0; self.stat.draw_ups = 0; self.stat.verts = 0;
        self.stat.model_draws = 0; self.stat.model_faces = 0;
        self.stat.model_clip = 0; self.stat.model_zout = 0;
        self.stat.px = 0; self.stat.px_model = 0;
        self.stat.model_minx = i32::MAX; self.stat.model_miny = i32::MAX;
        self.stat.model_maxx = -i32::MAX; self.stat.model_maxy = -i32::MAX;
        self.stat.minx = i32::MAX; self.stat.miny = i32::MAX;
        self.stat.maxx = -i32::MAX; self.stat.maxy = -i32::MAX;
        self.stat.onscreen = 0;

        /* OTOMEDIUS_DUMP_FB=<path.pnm> and friends. */
        let dump_env = env_str("OTOMEDIUS_DUMP_FB");
        let mut dump: Option<String> = if dump_env.is_empty() { None } else { Some(dump_env) };
        let at_s = env_str("OTOMEDIUS_DUMP_AT");
        let at = if at_s.is_empty() { 200 } else { atoi(&at_s) as u32 };
        let ev_s = env_str("OTOMEDIUS_DUMP_EVERY");
        let ev = if ev_s.is_empty() { 0 } else { atoi(&ev_s) as u32 };
        let mut hit = self.stat.presents == at;
        if ev != 0 && self.stat.presents >= at && (self.stat.presents - at) % ev == 0 {
            let prefix = dump.clone().unwrap_or_default();
            dump = Some(format!("{}.{:05}", prefix, self.stat.presents));
            hit = true;
        }
        let mp = env_str("OTOMEDIUS_DUMP_MODEL");
        if !mp.is_empty() && !self.model_dumped && self.last_model_draws != 0 {
            dump = Some(mp.clone());
            hit = true;
            self.model_dumped = true;
            eprintln!("render: dumped model frame {} to {}", self.stat.presents, mp);
        }
        if let Some(path) = dump {
            if !path.is_empty() && hit { self.dump_fb(&path); }
        }
        !self.norender()
    }
}

fn read_matrix(addr: u32) -> [f32; 16] {
    let mut m = [0.0f32; 16];
    for (i, v) in m.iter_mut().enumerate() { *v = mf32(addr + i as u32 * 4); }
    m
}

fn write_matrix(addr: u32, m: &[f32; 16]) {
    for (i, v) in m.iter().enumerate() { abi::mem_set_u32(addr + i as u32 * 4, v.to_bits()); }
}

/* ------------------------------------------------------ public exported API */

pub(crate) fn width() -> i32 { lock().width }
pub(crate) fn height() -> i32 { lock().height }

pub(crate) fn init(w: i32, h: i32) {
    let mut r = lock();
    let odb = std::env::var_os("OTOMEDIUS_ORDERDBG");
    r.orderdbg = odb.is_some();
    r.order_from = odb.map(|v| atoi(&v.to_string_lossy()) as u32).unwrap_or(0);
    r.state_defaults();
    if w > 0 && h > 0 { r.width = w; r.height = h; }
    let bytes = (r.width as usize).saturating_mul(r.height as usize).saturating_mul(4);
    if r.fb_primary_guest != 0 && r.fb_bytes == bytes {
        abi::mem_zero(r.fb_primary_guest, bytes);
    } else {
        r.fb_primary_guest = abi::emu_alloc(bytes as u32);
        r.fb_bytes = bytes;
        abi::mem_zero(r.fb_primary_guest, bytes);
    }
    r.fb_guest = r.fb_primary_guest;
    r.fb_w = r.width;
    r.fb_h = r.height;
    r.zbuf_bind();
    r.vp_x = 0.0; r.vp_y = 0.0;
    r.vp_w = r.fb_w as f32;
    r.vp_h = r.fb_h as f32;
    let clear = r.clear;
    r.fb_fill(clear);
    r.stat.minx = i32::MAX; r.stat.miny = i32::MAX;
    r.stat.maxx = i32::MIN; r.stat.maxy = i32::MIN;
    abi::platform_set_size(r.width, r.height);
}

pub(crate) fn framebuffer_info() -> (i32, i32, u32) {
    let r = lock();
    (r.width, r.height, r.fb_primary_guest)
}

pub(crate) fn framebuffer_guest() -> u32 { lock().fb_primary_guest }

pub(crate) fn set_target(guest: u32, w: i32, h: i32) {
    let mut r = lock();
    let bb = guest == 0 || w <= 0 || h <= 0;
    if bb {
        r.fb_guest = r.fb_primary_guest;
        r.fb_w = r.width;
        r.fb_h = r.height;
    } else {
        r.fb_guest = guest;
        r.fb_w = w;
        r.fb_h = h;
    }
    r.zbuf_bind();
    if env_present("OTOMEDIUS_RTDBG") {
        eprintln!("render: target {} {}x{} guest={:08x} present={}",
                  if bb { "backbuffer" } else { "texture" }, r.fb_w, r.fb_h,
                  if bb { 0 } else { guest }, r.stat.presents);
    }
}

pub(crate) fn dump_fb(path: &str) { lock().dump_fb(path) }

pub(crate) fn set_texture_stage_state(stage: u32, ty: u32, value: u32) {
    if stage == 0 && ty < 32 { lock().tss[ty as usize] = value; }
}

pub(crate) fn has_view() -> i32 {
    let r = lock();
    if r.xform[0].iter().any(|v| *v != 0.0) { 1 } else { 0 }
}

pub(crate) fn draw_ship(world: u32) { lock().draw_ship(world) }
pub(crate) fn draw_ship_mat(world: &[f32; 16]) { lock().draw_ship_mat(world) }
pub(crate) fn set_effect_light(which: &str, m: u32) { lock().set_effect_light(which, m) }
pub(crate) fn draw_model(world: u32, mesh: i32) { lock().draw_model(world, mesh) }
pub(crate) fn draw_model_mat(world: &[f32; 16], mesh: i32) { lock().draw_model_mat(world, mesh) }
pub(crate) fn present() {
    let do_present = lock().present();
    if do_present { abi::platform_present(); }
}

pub(crate) fn clear(count: i32, rects: u32, flags: u32, color: u32) {
    let mut r = lock();
    r.stat.clears += 1;
    if r.order_on() {
        r.order_seq += 1;
        eprintln!("order {} CLEAR flags={:x} color={:08x} count={} present={}",
                  r.order_seq, flags, color, count, r.stat.presents);
    }
    let nr = r.norender();
    if flags & 1 != 0 {
        r.clear = color & 0x00FF_FFFF;
        let clear = r.clear;
        if !nr { r.fb_fill(clear); }
    }
    if flags & 2 != 0 && !r.zbuf.is_empty() && !nr {
        for z in r.zbuf.iter_mut() { *z = 1.0; }
    }
    if !nr { abi::platform_clear(flags, color); }
    let _ = rects;
}

pub(crate) fn set_viewport(x: i32, y: i32, w: i32, h: i32) {
    let mut r = lock();
    if w > 0 && h > 0 {
        r.vp_x = x as f32; r.vp_y = y as f32;
        r.vp_w = w as f32; r.vp_h = h as f32;
    }
    if abi::verbose() > 1 { eprintln!("render: viewport {},{} {}x{}", x, y, w, h); }
    abi::platform_viewport(x, y, w, h);
}

pub(crate) fn set_transform(state: u32, matrix: u32) {
    let mut r = lock();
    let slot = match state { 2 => Some(0), 3 => Some(1), 256 => Some(2), _ => None };
    if let Some(s) = slot {
        if matrix != 0 { r.xform[s] = read_matrix(matrix); }
    }
    if env_present("OTOMEDIUS_VPDBG") && slot.is_some() {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n < 60 {
            let first = if matrix != 0 { mf32(matrix) } else { 0.0 };
            eprintln!("render: SetTransform state={} slot={} [{} {:.3} {:.3} {:.3} {:.3}]",
                      state, slot.unwrap(), if matrix != 0 { "" } else { "(null) " },
                      first, if matrix != 0 { mf32(matrix + 4) } else { 0.0 },
                      if matrix != 0 { mf32(matrix + 8) } else { 0.0 },
                      if matrix != 0 { mf32(matrix + 12) } else { 0.0 });
        }
    }
    abi::platform_transform(state, matrix);
}

pub(crate) fn get_transform(state: u32, out: u32) -> i32 {
    let r = lock();
    let slot = match state { 2 => Some(0), 3 => Some(1), 256 => Some(2), _ => None };
    match (slot, out != 0) {
        (Some(s), true) => { write_matrix(out, &r.xform[s]); 1 }
        _ => 0,
    }
}

pub(crate) fn set_effect_matrix(matrix: u32) {
    if matrix != 0 { lock().effect_xform = read_matrix(matrix); }
}

pub(crate) fn set_state(state: u32, value: u32) {
    if state < 256 { lock().rs[state as usize] = value; }
    abi::platform_state(state, value);
}

pub(crate) fn set_sampler(stage: u32, ty: u32, value: u32) {
    if stage == 0 && ty < 16 { lock().ss[ty as usize] = value; }
    abi::platform_sampler(stage, ty, value);
}

pub(crate) fn set_texture(stage: u32, tex: u32) {
    if stage == 0 {
        let mut r = lock();
        r.tex0 = tex;
        if env_present("OTOMEDIUS_TEXDBG") {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p = r.stat.presents;
            if n < 400 && p >= 4200 && p < 4400 {
                eprintln!("render: SetTexture(0, {:08x}) present={}", tex, p);
            }
        }
    }
    abi::platform_texture(stage, tex);
}

pub(crate) fn set_stream(stream: u32, vb: u32, off: u32, stride: u32) {
    if stream == 0 {
        let mut r = lock();
        r.stream_vb = vb; r.stream_stride = stride; r.stream_off = off;
    }
    abi::platform_stream(stream, vb, off, stride);
}

pub(crate) fn set_fvf(fvf: u32) { lock().fvf = fvf; }

pub(crate) fn set_indices(ib: u32, base: u32) {
    { let mut r = lock(); r.ib = ib; r.ib_base = base; }
    abi::platform_indices(ib, base);
}

pub(crate) fn set_pixel_shader(ps: u32) { abi::platform_pixel_shader(ps); }

pub(crate) fn draw(prim: u32, base: u32, min: u32, num: u32, start: u32,
                   indexed: i32, count: u32) {
    {
        let mut r = lock();
        r.stat.draws += 1;
        r.stat.verts += if indexed != 0 { count } else { num };
        if abi::verbose() > 1 && r.first_draw_logged < 8 {
            r.first_draw_logged += 1;
            eprintln!("render: draw prim={} base={} minv={} nverts={} start={} idx={} prims={} | fvf={:06x} stride={} vb={:08x} tex0={:08x}",
                      prim, base, min, num, start, indexed, count,
                      r.fvf, r.stream_stride, r.stream_vb, r.tex0);
        }
    }
    lock().draw_vb(prim, base, min, num, start, indexed != 0, count);
    abi::platform_draw(prim, base, min, num, start, indexed, count);
}

pub(crate) fn draw_up(prim: u32, count: u32, data: u32, stride: u32, fvf: u32) {
    {
        let mut r = lock();
        r.stat.draw_ups += 1;
        r.stat.verts += count;
        if r.order_on() {
            r.order_seq += 1;
            eprintln!("order {} UP prim={} count={} tex={:08x} fvf={:06x} present={}",
                      r.order_seq, prim, count, r.tex0, fvf, r.stat.presents);
        }
        if abi::verbose() > 1 && r.first_draw_logged < 8 {
            r.first_draw_logged += 1;
            eprintln!("render: draw_up prim={} count={} data={:08x} stride={} fvf={:06x}",
                      prim, count, data, stride, fvf);
        }
    }
    lock().draw_up_vertices(prim, count, data, stride);
    abi::platform_draw_up(prim, count, data, stride, fvf);
}

pub(crate) fn presents() -> u32 { lock().stat.presents }
