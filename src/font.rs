//! FreeType-backed GDI font/glyph backend: Rust translation of
//! the original `font` module. FreeType is reached through `crate::abi`;
//! face management, metrics, outline flattening and bitmap conversion are Rust.

#![forbid(unsafe_code)]

use crate::abi::{self, FtMetrics};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};

const MAX_FONTS: usize = 16;
const FONT_HANDLE_BASE: u32 = 0x0f01_0000;
const FT_LOAD_NO_BITMAP: i32 = 0x0008;
const FT_LOAD_NO_HINTING: i32 = 0x0002;
const FT_LOAD_RENDER: i32 = 0x0004;
const FT_LOAD_TARGET_NORMAL: i32 = 0 << 16;

#[derive(Clone, Default)]
struct Slot {
    handle: u32,
    face: u64,
    height: i32,
    used: bool,
    /// FT_New_Memory_Face borrows its input, so keep the blob alive as long
    /// as the face is open.
    backing: Vec<u8>,
}

static SLOTS: OnceLock<Mutex<Vec<Slot>>> = OnceLock::new();
static LIB_OK: AtomicBool = AtomicBool::new(false);
static INIT_DONE: AtomicBool = AtomicBool::new(false);
static CURRENT: AtomicI32 = AtomicI32::new(-1);
pub(crate) static LOCK: Mutex<()> = Mutex::new(());
static PATH: OnceLock<Mutex<String>> = OnceLock::new();
static MEM_FONT: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();

fn slots() -> &'static Mutex<Vec<Slot>> {
    SLOTS.get_or_init(|| Mutex::new((0..MAX_FONTS).map(|_| Slot::default()).collect()))
}
fn path() -> &'static Mutex<String> { PATH.get_or_init(|| Mutex::new(String::new())) }
fn mem_font() -> &'static Mutex<Vec<u8>> { MEM_FONT.get_or_init(|| Mutex::new(Vec::new())) }

const CANDIDATES: &[&str] = &[
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/gnu-free/FreeSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
    "/usr/share/fonts/truetype/ipafont-gothic/ipag.ttf",
    "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    "/run/host/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc",
];

fn file_exists(p: &str) -> bool { !p.is_empty() && std::path::Path::new(p).is_file() }

/// Switch-style variable: unset or `0` means disabled.
fn flag(name: &str) -> bool {
    std::env::var(name)
        .map(|v| !v.is_empty() && v != "0")
        .unwrap_or(false)
}

fn fc_match(pattern: &str) -> Option<String> {
    let out = Command::new("fc-match")
        .args(["-f", "%{file}", pattern])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let candidate = text.lines().next()?.trim().to_owned();
    if file_exists(&candidate) { Some(candidate) } else { None }
}

fn pick_font() -> Option<String> {
    if let Some(env) = std::env::var_os("OTOMEDIUS_FONT") {
        let text = env.to_string_lossy().into_owned();
        if file_exists(&text) { return Some(text); }
    }
    if let Some(found) = fc_match("sans") { return Some(found); }
    CANDIDATES.iter().find(|p| file_exists(p)).map(|p| (*p).to_owned())
}

pub(crate) fn init() {
    if INIT_DONE.swap(true, Ordering::Relaxed) { return; }
    if flag("OTOMEDIUS_NO_FREETYPE") { return; }
    if !abi::ft_init() {
        eprintln!("font: FT_Init_FreeType failed");
        return;
    }
    let Some(picked) = pick_font() else {
        eprintln!("font: no usable TTF/OTF found (set OTOMEDIUS_FONT=/path/to/font.ttf)");
        abi::ft_done();
        return;
    };
    *path().lock().unwrap_or_else(|e| e.into_inner()) = picked.clone();
    LIB_OK.store(true, Ordering::Relaxed);
    if std::env::var_os("OTOMEDIUS_LOG").is_some() {
        eprintln!("font: using {picked}");
    }
}

pub(crate) fn shutdown() {
    let mut list = slots().lock().unwrap_or_else(|e| e.into_inner());
    for slot in list.iter_mut() {
        if slot.used && slot.face != 0 { abi::ft_done_face(slot.face); }
        slot.face = 0;
        slot.backing.clear();
        slot.used = false;
    }
    drop(list);
    abi::ft_done();
    LIB_OK.store(false, Ordering::Relaxed);
    INIT_DONE.store(false, Ordering::Relaxed);
    CURRENT.store(-1, Ordering::Relaxed);
}

pub(crate) fn available() -> i32 {
    init();
    i32::from(LIB_OK.load(Ordering::Relaxed))
}

pub(crate) fn add_memory(data: &[u8]) -> i32 {
    if data.len() < 12 { return 0; }
    init();
    if !LIB_OK.load(Ordering::Relaxed) { return 0; }
    let face = abi::ft_face_mem(data);
    if face == 0 { return 0; }
    if std::env::var_os("OTOMEDIUS_LOG").is_some() {
        eprintln!("font: registered memory font ({} bytes)", data.len());
    }
    abi::ft_done_face(face);
    *mem_font().lock().unwrap_or_else(|e| e.into_inner()) = data.to_vec();
    1
}

fn pixel_size(height: i32) -> u32 {
    let px = (height + 3) / 4;
    px.max(4) as u32
}

fn open_face(height: i32) -> (u64, Vec<u8>) {
    let use_mem = !mem_font().lock().unwrap_or_else(|e| e.into_inner()).is_empty()
        && !flag("OTOMEDIUS_SYSFONT");
    let px = pixel_size(height);
    if use_mem {
        let bytes = mem_font().lock().unwrap_or_else(|e| e.into_inner()).clone();
        let face = abi::ft_face_mem(&bytes);
        if face != 0 && abi::ft_set_px(face, px) { return (face, bytes); }
        if face != 0 { abi::ft_done_face(face); }
    }
    let mut candidates = Vec::new();
    let chosen = path().lock().unwrap_or_else(|e| e.into_inner()).clone();
    if !chosen.is_empty() { candidates.push(chosen); }
    if let Some(found) = fc_match("sans") { candidates.push(found); }
    candidates.extend(CANDIDATES.iter().map(|s| (*s).to_owned()));
    for candidate in candidates {
        if !file_exists(&candidate) { continue; }
        let face = abi::ft_face_file(&candidate);
        if face == 0 { continue; }
        if !abi::ft_set_px(face, px) { abi::ft_done_face(face); continue; }
        *path().lock().unwrap_or_else(|e| e.into_inner()) = candidate;
        return (face, Vec::new());
    }
    (0, Vec::new())
}

pub(crate) fn create(height: i32, _face: &str) -> u32 {
    init();
    if !LIB_OK.load(Ordering::Relaxed) { return 0; }
    let height = height.abs().clamp(6, 256);
    let mut list = slots().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = list.iter().find(|s| s.used && s.height == height) {
        return slot.handle;
    }
    let (face, backing) = open_face(height);
    if face == 0 {
        eprintln!("font: could not open a font for h={height}");
        return 0;
    }
    for (i, slot) in list.iter_mut().enumerate() {
        if slot.used { continue; }
        slot.used = true;
        slot.face = face;
        slot.height = height;
        slot.backing = backing;
        slot.handle = FONT_HANDLE_BASE + i as u32;
        return slot.handle;
    }
    abi::ft_done_face(face);
    0
}

fn slot_for(handle: u32) -> Option<usize> {
    slots().lock().unwrap_or_else(|e| e.into_inner())
        .iter().position(|s| s.used && s.handle == handle)
}

pub(crate) fn select(handle: u32) {
    if let Some(i) = slot_for(handle) { CURRENT.store(i as i32, Ordering::Relaxed); }
}

pub(crate) fn destroy(handle: u32) {
    let Some(i) = slot_for(handle) else { return };
    let mut list = slots().lock().unwrap_or_else(|e| e.into_inner());
    if list[i].face != 0 { abi::ft_done_face(list[i].face); }
    list[i].face = 0;
    list[i].backing.clear();
    list[i].used = false;
    if CURRENT.load(Ordering::Relaxed) == i as i32 { CURRENT.store(-1, Ordering::Relaxed); }
}

fn current_face(handle: u32) -> u64 {
    let mut index = if handle != 0 { slot_for(handle) } else { None };
    if index.is_none() {
        let current = CURRENT.load(Ordering::Relaxed);
        if current >= 0 { index = Some(current as usize); }
    }
    if index.is_none() {
        let h = create(24, "");
        index = slot_for(h);
    }
    index.and_then(|i| {
        let face = slots().lock().unwrap_or_else(|e| e.into_inner())[i].face;
        if face == 0 { None } else { Some(face) }
    }).unwrap_or(0)
}

pub(crate) fn text_metrics(handle: u32, tm: u32) -> i32 {
    let face = current_face(handle);
    if face == 0 || tm == 0 { return 0; }
    let m: FtMetrics = abi::ft_metrics(face);
    let h = ((m.height + 63) >> 6) as i32;
    let asc = ((m.ascender + 63) >> 6) as i32;
    let desc = ((-m.descender + 63) >> 6) as i32;
    let lead = (h - asc - desc).max(0);
    let maxw = ((m.max_advance + 63) >> 6) as i32;
    let ave = if abi::ft_load_char(face, b'x' as u32, FT_LOAD_NO_BITMAP | FT_LOAD_NO_HINTING) {
        ((abi::ft_metrics(face).adv_x + 32) >> 6) as i32
    } else { maxw };
    abi::mem_zero(tm, 56);
    for (offset, value) in [(0, h), (4, asc), (8, desc), (12, lead), (20, ave),
                            (24, maxw), (28, 400), (36, 96), (40, 96)] {
        abi::mem_set_u32(tm + offset, value as u32);
    }
    for (offset, value) in [(44, 0x20u8), (45, 0xff), (46, 0x3f), (47, 0x20)] {
        abi::mem_set_u8(tm + offset, value);
    }
    1
}

pub(crate) fn abc_widths(handle: u32, first: u32, last: u32, abc: u32) -> i32 {
    let face = current_face(handle);
    if face == 0 || abc == 0 || last < first || last - first > 0xffff { return 0; }
    for ch in first..=last {
        let gi = abi::ft_char_index(face, ch);
        let (mut a, mut b, mut c) = (0i32, 0i32, 0i32);
        if abi::ft_load(face, gi, FT_LOAD_NO_BITMAP | FT_LOAD_NO_HINTING) {
            let m = abi::ft_metrics(face);
            let adv = (m.adv_x >> 6) as i32;
            a = (m.bearing_x >> 6) as i32;
            b = (m.width >> 6) as i32;
            c = adv - a - b;
        }
        let p = abc + (ch - first) * 12;
        abi::mem_set_u32(p, a as u32);
        abi::mem_set_u32(p + 4, b as u32);
        abi::mem_set_u32(p + 8, c as u32);
    }
    1
}

pub(crate) struct Contour<'a> {
    out: &'a mut Vec<u8>,
    start: usize,
    sx: i64, sy: i64,
    px: i64, py: i64,
    lx: [i64; 8], ly: [i64; 8],
    ln: usize,
    open: bool,
}

impl<'a> Contour<'a> {
    pub(crate) fn new(out: &'a mut Vec<u8>) -> Self {
        Self { out, start: 0, sx: 0, sy: 0, px: 0, py: 0,
               lx: [0; 8], ly: [0; 8], ln: 0, open: false }
    }
    pub(crate) fn u16(&mut self, value: u16) {
        self.out.push((value & 0xff) as u8);
        self.out.push((value >> 8) as u8);
    }
    pub(crate) fn u32(&mut self, value: u32) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }
    pub(crate) fn point(&mut self, x: i64, y: i64) {
        self.u32(((x * 1024) as i32) as u32);
        self.u32(((y * 1024) as i32) as u32);
    }
    pub(crate) fn flush(&mut self) {
        if !self.open || self.ln == 0 { self.ln = 0; return; }
        self.u16(1);
        self.u16(self.ln as u16);
        for i in 0..self.ln { self.point(self.lx[i], self.ly[i]); }
        self.px = self.lx[self.ln - 1];
        self.py = self.ly[self.ln - 1];
        self.ln = 0;
    }
    pub(crate) fn add_line(&mut self, x: i64, y: i64) {
        if self.ln >= 8 { self.flush(); }
        self.lx[self.ln] = x;
        self.ly[self.ln] = y;
        self.ln += 1;
    }
    pub(crate) fn begin(&mut self, x: i64, y: i64) {
        self.finish();
        self.start = self.out.len();
        self.u32(0);
        self.u32(24);
        self.point(x, y);
        self.sx = x; self.sy = y;
        self.px = x; self.py = y;
        self.ln = 0;
        self.open = true;
    }
    pub(crate) fn finish(&mut self) {
        if !self.open { return; }
        self.flush();
        if self.px != self.sx || self.py != self.sy {
            let (x, y) = (self.sx, self.sy);
            self.add_line(x, y);
            self.flush();
        }
        let cb = (self.out.len() - self.start) as u32;
        if self.out.len() >= self.start + 4 {
            let bytes = cb.to_le_bytes();
            self.out[self.start..self.start + 4].copy_from_slice(&bytes);
        }
        self.open = false;
    }
    pub(crate) fn move_to(&mut self, x: i64, y: i64) { self.begin(x, y); }
    pub(crate) fn line_to(&mut self, x: i64, y: i64) {
        if !self.open { self.begin(x, y); } else { self.add_line(x, y); }
    }
    pub(crate) fn conic_to(&mut self, cx: i64, cy: i64, x: i64, y: i64) {
        if !self.open { self.begin(x, y); }
        let (x0, y0) = (self.px, self.py);
        for i in 1..=8 {
            let t = i as f64 / 8.0;
            let u = 1.0 - t;
            let px = u * u * x0 as f64 + 2.0 * u * t * cx as f64 + t * t * x as f64;
            let py = u * u * y0 as f64 + 2.0 * u * t * cy as f64 + t * t * y as f64;
            self.add_line(round(px), round(py));
        }
        self.px = x; self.py = y;
    }
    pub(crate) fn cubic_to(&mut self, c1x: i64, c1y: i64, c2x: i64, c2y: i64, x: i64, y: i64) {
        if !self.open { self.begin(x, y); }
        let (x0, y0) = (self.px, self.py);
        for i in 1..=12 {
            let t = i as f64 / 12.0;
            let u = 1.0 - t;
            let px = u*u*u*x0 as f64 + 3.0*u*u*t*c1x as f64
                   + 3.0*u*t*t*c2x as f64 + t*t*t*x as f64;
            let py = u*u*u*y0 as f64 + 3.0*u*u*t*c1y as f64
                   + 3.0*u*t*t*c2y as f64 + t*t*t*y as f64;
            self.add_line(round(px), round(py));
        }
        self.px = x; self.py = y;
    }
}

fn round(value: f64) -> i64 {
    (value + if value >= 0.0 { 0.5 } else { -0.5 }) as i64
}

pub(crate) fn glyph_outline(handle: u32, ch: u32, format: u32, gm: u32,
                            cb: u32, buf: u32, out_size: &mut u32) -> i32 {
    let face = current_face(handle);
    if face == 0 || format != 2 { return 0; }
    let gi = abi::ft_char_index(face, ch);
    if !abi::ft_load(face, gi, FT_LOAD_NO_BITMAP | FT_LOAD_NO_HINTING) { return 0; }
    let m = abi::ft_metrics(face);
    if gm != 0 {
        abi::mem_set_u16(gm, ((m.width + 63) >> 6) as u16);
        abi::mem_set_u16(gm + 2, ((m.glyph_height + 63) >> 6) as u16);
        abi::mem_set_u32(gm + 4, ((m.bearing_x >> 6) as i32) as u32);
        abi::mem_set_u32(gm + 8, ((m.bearing_y >> 6) as i32) as u32);
        let advance = ((m.adv_x + 32) >> 6) as u16;
        abi::mem_set_u16(gm + 12, advance);
        abi::mem_set_u16(gm + 16, advance);
    }
    let mut output = Vec::new();
    let mut contour = Contour::new(&mut output);
    let ok = crate::font_wrappers::decompose(face, &mut contour);
    if !ok { return 0; }
    contour.finish();
    drop(contour);
    let size = output.len() as u32;
    *out_size = size;
    if cb != 0 && buf != 0 {
        if cb < size { return 2; }
        abi::mem_write(buf, &output);
    }
    1
}

pub(crate) fn glyph_bitmap(handle: u32, ch: u32, format: u32, gm: u32,
                           cb: u32, buf: u32, out_size: &mut u32) -> i32 {
    let face = current_face(handle);
    if face == 0 || (format != 1 && format != 6) { return 0; }
    let gi = abi::ft_char_index(face, ch);
    if !abi::ft_load(face, gi, FT_LOAD_RENDER | FT_LOAD_NO_BITMAP | FT_LOAD_TARGET_NORMAL) { return 0; }
    let bm = abi::ft_bitmap(face);
    let w = bm.width as i32;
    let h = bm.rows as i32;
    let stride = if format == 6 { (w + 3) & !3 } else { ((w + 31) / 32) * 4 };
    let size = (stride * h).max(0) as u32;
    let m = abi::ft_metrics(face);
    let adv = ((m.adv_x + 32) >> 6) as u16;
    if gm != 0 {
        abi::mem_set_u16(gm, w as u16);
        abi::mem_set_u16(gm + 2, h as u16);
        abi::mem_set_u32(gm + 4, m.bitmap_left as u32);
        abi::mem_set_u32(gm + 8, m.bitmap_top as u32);
        abi::mem_set_u16(gm + 12, adv);
        abi::mem_set_u16(gm + 16, adv);
    }
    *out_size = size;
    if cb != 0 && buf != 0 {
        if cb < size { return 2; }
        abi::mem_zero(buf, size as usize);
        if bm.buffer.is_null() { return 1; }
        let pitch = bm.pitch as usize;
        let source_all = if bm.buffer.is_null() { &[][..] }
            else { abi::host_slice(bm.buffer, pitch * h.max(0) as usize) };
        for y in 0..h.max(0) as usize {
            let source = &source_all[y * pitch..];
            for x in 0..w.max(0) as usize {
                let cov = match bm.pixel_mode {
                    1 => if source[x >> 3] & (0x80 >> (x & 7)) != 0 { 255u32 } else { 0 },
                    2 => (((source[x >> 2] >> (6 - 2 * (x & 3))) & 3) * 85) as u32,
                    4 => (((source[x >> 1] >> (4 - 4 * (x & 1))) & 15) * 17) as u32,
                    5 => (source[x * 4 + 3] as u32 + source[x * 4 + 2] as u32
                          + source[x * 4 + 1] as u32) / 3,
                    _ => source[x] as u32,
                };
                let at = buf + (y * stride as usize + x) as u32;
                let value = if format == 6 {
                    ((cov * 64 + 127) / 255) as u8
                } else if cov >= 128 { 0x80 >> (x & 7) } else { 0 };
                if format == 6 { abi::mem_set_u8(at, value); }
                else if value != 0 {
                    let byte_at = buf + (y * stride as usize + (x >> 3)) as u32;
                    let previous = abi::mem_u8(byte_at);
                    abi::mem_set_u8(byte_at, previous | value);
                }
            }
        }
    }
    1
}

pub(crate) fn dump() {}
