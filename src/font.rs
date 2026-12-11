//! Pure-Rust GDI font/glyph backend using `fontdue` (rasterization) and
//! `ttf-parser` (metrics and `GGO_NATIVE` glyph outlines), with zero C/FreeType
//! dependencies.

#![forbid(unsafe_code)]

use crate::abi;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const MAX_FONTS: usize = 16;
const FONT_HANDLE_BASE: u32 = 0x0f01_0000;

#[derive(Clone, Default)]
struct Slot {
    handle: u32,
    height: i32,
    px: f32,
    used: bool,
    backing: Arc<Vec<u8>>,
    raster: Option<Arc<fontdue::Font>>,
}

static SLOTS: OnceLock<Mutex<Vec<Slot>>> = OnceLock::new();
static LIB_OK: AtomicBool = AtomicBool::new(false);
static INIT_DONE: AtomicBool = AtomicBool::new(false);
static CURRENT: AtomicI32 = AtomicI32::new(-1);
pub(crate) static LOCK: Mutex<()> = Mutex::new(());
static PATH: OnceLock<Mutex<String>> = OnceLock::new();
static FILE_FONT: OnceLock<Mutex<Arc<Vec<u8>>>> = OnceLock::new();
static MEM_FONT: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();

fn slots() -> &'static Mutex<Vec<Slot>> {
    SLOTS.get_or_init(|| Mutex::new((0..MAX_FONTS).map(|_| Slot::default()).collect()))
}
fn path() -> &'static Mutex<String> {
    PATH.get_or_init(|| Mutex::new(String::new()))
}
fn file_font() -> &'static Mutex<Arc<Vec<u8>>> {
    FILE_FONT.get_or_init(|| Mutex::new(Arc::new(Vec::new())))
}
fn mem_font() -> &'static Mutex<Vec<u8>> {
    MEM_FONT.get_or_init(|| Mutex::new(Vec::new()))
}

const CANDIDATES: &[&str] = &[
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/gnu-free/FreeSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
    "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
    "/usr/share/fonts/truetype/ipafont-gothic/ipag.ttf",
    "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/run/host/fonts/google-noto-sans-cjk-vf-fonts/NotoSansCJK-VF.ttc",
];

fn file_exists(p: &str) -> bool {
    !p.is_empty() && Path::new(p).is_file()
}

/// Switch-style variable: unset or `0` means disabled.
fn flag(name: &str) -> bool {
    std::env::var(name)
        .map(|v| !v.is_empty() && v != "0")
        .unwrap_or(false)
}

fn is_usable_font_bytes(bytes: &[u8]) -> bool {
    let Ok(font) = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()) else {
        return false;
    };
    if ttf_parser::Face::parse(bytes, 0).is_err() {
        return false;
    }
    font.lookup_glyph_index('A') != 0 && font.lookup_glyph_index('0') != 0
}

fn scan_dir_for_font(dir: &Path, depth: usize, out: &mut Vec<String>) {
    if depth == 0 || out.len() >= 64 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            dirs.push(p);
        } else if p.is_file() {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(ext.as_str(), "ttf" | "otf" | "ttc") {
                if let Some(s) = p.to_str() {
                    out.push(s.to_owned());
                    if out.len() >= 64 {
                        return;
                    }
                }
            }
        }
    }
    for sub in dirs {
        scan_dir_for_font(&sub, depth - 1, out);
        if out.len() >= 64 {
            return;
        }
    }
}

fn try_load_font_file(p: &str) -> Option<Arc<Vec<u8>>> {
    if !file_exists(p) {
        return None;
    }
    let bytes = std::fs::read(p).ok()?;
    if is_usable_font_bytes(&bytes) {
        Some(Arc::new(bytes))
    } else {
        None
    }
}

fn pick_font() -> Option<(String, Arc<Vec<u8>>)> {
    if let Some(env) = std::env::var_os("OTOMEDIUS_FONT") {
        let text = env.to_string_lossy().into_owned();
        if let Some(bytes) = try_load_font_file(&text) {
            return Some((text, bytes));
        }
    }
    for &cand in CANDIDATES {
        if let Some(bytes) = try_load_font_file(cand) {
            return Some((cand.to_owned(), bytes));
        }
    }
    let mut roots = vec![
        std::path::PathBuf::from("/usr/share/fonts"),
        std::path::PathBuf::from("/usr/local/share/fonts"),
        std::path::PathBuf::from("/run/host/fonts"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(std::path::PathBuf::from(home).join(".local/share/fonts"));
    }
    let mut scanned = Vec::new();
    for root in &roots {
        scan_dir_for_font(root, 4, &mut scanned);
    }
    // Prefer Japanese/Sans fonts if present in the scanned list.
    scanned.sort_by_key(|p| {
        let lower = p.to_ascii_lowercase();
        let score = if lower.contains("notosanscjk") || lower.contains("ipag") {
            0
        } else if lower.contains("sans") && !lower.contains("mono") {
            1
        } else if lower.contains("regular") {
            2
        } else {
            3
        };
        (score, p.len())
    });
    for cand in scanned {
        if let Some(bytes) = try_load_font_file(&cand) {
            return Some((cand, bytes));
        }
    }
    None
}

pub(crate) fn init() {
    if INIT_DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    if flag("OTOMEDIUS_NO_FREETYPE") || flag("OTOMEDIUS_NO_FONT") {
        return;
    }
    let Some((picked, bytes)) = pick_font() else {
        eprintln!("font: no usable TTF/OTF found (set OTOMEDIUS_FONT=/path/to/font.ttf)");
        return;
    };
    *path().lock().unwrap_or_else(|e| e.into_inner()) = picked.clone();
    *file_font().lock().unwrap_or_else(|e| e.into_inner()) = bytes;
    LIB_OK.store(true, Ordering::Relaxed);
    if abi::verbose() != 0 {
        eprintln!("font: pure-Rust font engine initialized ({picked})");
    }
}

pub(crate) fn shutdown() {
    let mut list = slots().lock().unwrap_or_else(|e| e.into_inner());
    for slot in list.iter_mut() {
        slot.used = false;
        slot.handle = 0;
        slot.height = 0;
        slot.px = 0.0;
        slot.backing = Arc::new(Vec::new());
        slot.raster = None;
    }
    CURRENT.store(-1, Ordering::Relaxed);
    LIB_OK.store(false, Ordering::Relaxed);
    INIT_DONE.store(false, Ordering::Relaxed);
}

pub(crate) fn available() -> i32 {
    init();
    if LIB_OK.load(Ordering::Relaxed) {
        1
    } else {
        0
    }
}

pub(crate) fn add_memory(data: &[u8]) -> i32 {
    if data.is_empty() {
        return 0;
    }
    init();
    if !is_usable_font_bytes(data) {
        return 0;
    }
    let mut mem = mem_font().lock().unwrap_or_else(|e| e.into_inner());
    if mem.is_empty() {
        *mem = data.to_vec();
    }
    1
}

/// CTexFont passes big LOGFONT heights (up to ~192 px) while Otomedius draws
/// at a fraction of that em size; preserve the original pixel scaling curve.
fn pixel_size(height: i32) -> f32 {
    let px = (height + 3) / 4;
    px.max(4) as f32
}

fn open_font_bytes() -> Arc<Vec<u8>> {
    let use_mem = !mem_font().lock().unwrap_or_else(|e| e.into_inner()).is_empty()
        && !flag("OTOMEDIUS_SYSFONT");
    if use_mem {
        let bytes = mem_font().lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !bytes.is_empty() {
            return Arc::new(bytes);
        }
    }
    file_font().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn create(height: i32, _face: &str) -> u32 {
    init();
    if !LIB_OK.load(Ordering::Relaxed) {
        return 0;
    }
    let height = height.abs().clamp(6, 256);
    let mut list = slots().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = list.iter().find(|s| s.used && s.height == height) {
        return slot.handle;
    }
    let backing = open_font_bytes();
    if backing.is_empty() {
        eprintln!("font: could not open a font for h={height}");
        return 0;
    }
    let Ok(raster) = fontdue::Font::from_bytes(backing.as_slice(), fontdue::FontSettings::default())
    else {
        eprintln!("font: fontdue failed to parse font for h={height}");
        return 0;
    };
    let raster = Arc::new(raster);
    let px = pixel_size(height);
    for (i, slot) in list.iter_mut().enumerate() {
        if slot.used {
            continue;
        }
        slot.used = true;
        slot.height = height;
        slot.px = px;
        slot.backing = backing;
        slot.raster = Some(raster);
        slot.handle = FONT_HANDLE_BASE + i as u32;
        return slot.handle;
    }
    0
}

fn slot_for(handle: u32) -> Option<usize> {
    slots()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .position(|s| s.used && s.handle == handle)
}

pub(crate) fn select(handle: u32) {
    if let Some(i) = slot_for(handle) {
        CURRENT.store(i as i32, Ordering::Relaxed);
    }
}

pub(crate) fn destroy(handle: u32) {
    let Some(i) = slot_for(handle) else {
        return;
    };
    let mut list = slots().lock().unwrap_or_else(|e| e.into_inner());
    list[i].raster = None;
    list[i].backing = Arc::new(Vec::new());
    list[i].used = false;
    list[i].handle = 0;
    if CURRENT.load(Ordering::Relaxed) == i as i32 {
        CURRENT.store(-1, Ordering::Relaxed);
    }
}

fn current_slot(handle: u32) -> Option<(f32, Arc<Vec<u8>>, Arc<fontdue::Font>)> {
    let mut index = if handle != 0 { slot_for(handle) } else { None };
    if index.is_none() {
        let current = CURRENT.load(Ordering::Relaxed);
        if current >= 0 {
            index = Some(current as usize);
        }
    }
    if index.is_none() {
        let h = create(24, "");
        index = slot_for(h);
    }
    let idx = index?;
    let list = slots().lock().unwrap_or_else(|e| e.into_inner());
    let s = list.get(idx)?;
    if !s.used {
        return None;
    }
    let raster = s.raster.clone()?;
    Some((s.px, s.backing.clone(), raster))
}

fn codepoint_char(ch: u32) -> char {
    char::from_u32(ch).unwrap_or('?')
}

/// Write standard Win32 `GLYPHMETRICS` (20 bytes):
/// `+0 u32 gmBlackBoxX`, `+4 u32 gmBlackBoxY`,
/// `+8 i32 gmptGlyphOrigin.x`, `+12 i32 gmptGlyphOrigin.y`,
/// `+16 i16 gmCellIncX`, `+18 i16 gmCellIncY`.
fn write_glyph_metrics(gm: u32, w: u32, h: u32, origin_x: i32, origin_y: i32, adv_x: i16) {
    if gm == 0 {
        return;
    }
    abi::mem_set_u32(gm, w);
    abi::mem_set_u32(gm + 4, h);
    abi::mem_set_u32(gm + 8, origin_x as u32);
    abi::mem_set_u32(gm + 12, origin_y as u32);
    abi::mem_set_u16(gm + 16, adv_x as u16);
    abi::mem_set_u16(gm + 18, 0);
}

pub(crate) fn text_metrics(handle: u32, tm: u32) -> i32 {
    if tm == 0 {
        return 0;
    }
    let Some((px, backing, font)) = current_slot(handle) else {
        return 0;
    };
    let (h, asc, desc, lead, maxw) = if let Some(lm) = font.horizontal_line_metrics(px) {
        let asc = lm.ascent.ceil().max(1.0) as i32;
        let desc = (-lm.descent).ceil().max(0.0) as i32;
        let lead = lm.line_gap.max(0.0).ceil() as i32;
        let h = (asc + desc + lead).max(px.ceil() as i32);
        let maxw = font.metrics('M', px).advance_width.ceil().max(1.0) as i32;
        (h, asc, desc, lead, maxw)
    } else if let Ok(face) = ttf_parser::Face::parse(backing.as_slice(), 0) {
        let upem = face.units_per_em().max(1) as f32;
        let scale = px / upem;
        let asc = (face.ascender() as f32 * scale).ceil().max(1.0) as i32;
        let desc = ((-face.descender()) as f32 * scale).ceil().max(0.0) as i32;
        let lead = (face.line_gap() as f32 * scale).ceil().max(0.0) as i32;
        let h = (asc + desc + lead).max(px.ceil() as i32);
        let maxw = (px * 1.1).ceil() as i32;
        (h, asc, desc, lead, maxw)
    } else {
        let h = px.ceil() as i32;
        (h, (h * 4) / 5, h / 5, 0, h)
    };
    let ave = font.metrics('x', px).advance_width.round().max(1.0) as i32;
    abi::mem_zero(tm, 56);
    for (offset, value) in [
        (0, h),
        (4, asc),
        (8, desc),
        (12, lead),
        (20, ave),
        (24, maxw),
        (28, 400),
        (36, 96),
        (40, 96),
    ] {
        abi::mem_set_u32(tm + offset, value as u32);
    }
    for (offset, value) in [(44, 0x20u8), (45, 0xff), (46, 0x3f), (47, 0x20)] {
        abi::mem_set_u8(tm + offset, value);
    }
    1
}

pub(crate) fn abc_widths(handle: u32, first: u32, last: u32, abc: u32) -> i32 {
    if abc == 0 || last < first || last - first > 0xffff {
        return 0;
    }
    let Some((px, _backing, font)) = current_slot(handle) else {
        return 0;
    };
    for ch in first..=last {
        let m = font.metrics(codepoint_char(ch), px);
        let adv = m.advance_width.round() as i32;
        let a = m.xmin;
        let b = m.width as i32;
        let c = adv - a - b;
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
    sx: i64,
    sy: i64,
    px: i64,
    py: i64,
    lx: [i64; 8],
    ly: [i64; 8],
    ln: usize,
    open: bool,
}

impl<'a> Contour<'a> {
    pub(crate) fn new(out: &'a mut Vec<u8>) -> Self {
        Self {
            out,
            start: 0,
            sx: 0,
            sy: 0,
            px: 0,
            py: 0,
            lx: [0; 8],
            ly: [0; 8],
            ln: 0,
            open: false,
        }
    }
    pub(crate) fn u16(&mut self, value: u16) {
        self.out.push((value & 0xff) as u8);
        self.out.push((value >> 8) as u8);
    }
    pub(crate) fn u32(&mut self, value: u32) {
        self.out.extend_from_slice(&value.to_le_bytes());
    }
    /// Convert 26.6 fixed point coordinates into Win32 16.16 `FIXED` (`POINTFX`).
    pub(crate) fn point(&mut self, x: i64, y: i64) {
        self.u32(((x * 1024) as i32) as u32);
        self.u32(((y * 1024) as i32) as u32);
    }
    pub(crate) fn flush(&mut self) {
        if !self.open || self.ln == 0 {
            self.ln = 0;
            return;
        }
        self.u16(1);
        self.u16(self.ln as u16);
        for i in 0..self.ln {
            self.point(self.lx[i], self.ly[i]);
        }
        self.px = self.lx[self.ln - 1];
        self.py = self.ly[self.ln - 1];
        self.ln = 0;
    }
    pub(crate) fn add_line(&mut self, x: i64, y: i64) {
        if self.ln >= 8 {
            self.flush();
        }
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
        self.sx = x;
        self.sy = y;
        self.px = x;
        self.py = y;
        self.ln = 0;
        self.open = true;
    }
    pub(crate) fn finish(&mut self) {
        if !self.open {
            return;
        }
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
    pub(crate) fn move_to(&mut self, x: i64, y: i64) {
        self.begin(x, y);
    }
    pub(crate) fn line_to(&mut self, x: i64, y: i64) {
        if !self.open {
            self.begin(x, y);
        } else {
            self.add_line(x, y);
        }
    }
    pub(crate) fn conic_to(&mut self, cx: i64, cy: i64, x: i64, y: i64) {
        if !self.open {
            self.begin(x, y);
        }
        let (x0, y0) = (self.px, self.py);
        for i in 1..=8 {
            let t = i as f64 / 8.0;
            let u = 1.0 - t;
            let px = u * u * x0 as f64 + 2.0 * u * t * cx as f64 + t * t * x as f64;
            let py = u * u * y0 as f64 + 2.0 * u * t * cy as f64 + t * t * y as f64;
            self.add_line(round(px), round(py));
        }
        self.px = x;
        self.py = y;
    }
    pub(crate) fn cubic_to(&mut self, c1x: i64, c1y: i64, c2x: i64, c2y: i64, x: i64, y: i64) {
        if !self.open {
            self.begin(x, y);
        }
        let (x0, y0) = (self.px, self.py);
        for i in 1..=12 {
            let t = i as f64 / 12.0;
            let u = 1.0 - t;
            let px = u * u * u * x0 as f64
                + 3.0 * u * u * t * c1x as f64
                + 3.0 * u * t * t * c2x as f64
                + t * t * t * x as f64;
            let py = u * u * u * y0 as f64
                + 3.0 * u * u * t * c1y as f64
                + 3.0 * u * t * t * c2y as f64
                + t * t * t * y as f64;
            self.add_line(round(px), round(py));
        }
        self.px = x;
        self.py = y;
    }
}

struct OutlineSink<'a, 'b> {
    contour: &'a mut Contour<'b>,
    scale_26_6: f64,
}

impl OutlineSink<'_, '_> {
    fn to_26_6(&self, v: f32) -> i64 {
        round(v as f64 * self.scale_26_6)
    }
}

impl ttf_parser::OutlineBuilder for OutlineSink<'_, '_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (sx, sy) = (self.to_26_6(x), self.to_26_6(y));
        self.contour.move_to(sx, sy);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (sx, sy) = (self.to_26_6(x), self.to_26_6(y));
        self.contour.line_to(sx, sy);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (cx, cy, sx, sy) = (
            self.to_26_6(x1),
            self.to_26_6(y1),
            self.to_26_6(x),
            self.to_26_6(y),
        );
        self.contour.conic_to(cx, cy, sx, sy);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c1x, c1y, c2x, c2y, sx, sy) = (
            self.to_26_6(x1),
            self.to_26_6(y1),
            self.to_26_6(x2),
            self.to_26_6(y2),
            self.to_26_6(x),
            self.to_26_6(y),
        );
        self.contour.cubic_to(c1x, c1y, c2x, c2y, sx, sy);
    }
    fn close(&mut self) {
        self.contour.finish();
    }
}

fn round(value: f64) -> i64 {
    (value + if value >= 0.0 { 0.5 } else { -0.5 }) as i64
}

pub(crate) fn glyph_outline(
    handle: u32,
    ch: u32,
    format: u32,
    gm: u32,
    cb: u32,
    buf: u32,
    out_size: &mut u32,
) -> i32 {
    if format != 2 {
        return 0;
    }
    let Some((px, backing, font)) = current_slot(handle) else {
        return 0;
    };
    let Ok(face) = ttf_parser::Face::parse(backing.as_slice(), 0) else {
        return 0;
    };
    let c = codepoint_char(ch);
    let m = font.metrics(c, px);
    write_glyph_metrics(
        gm,
        m.width as u32,
        m.height as u32,
        m.xmin,
        m.ymin + m.height as i32,
        m.advance_width.round() as i16,
    );
    let gid = face.glyph_index(c).unwrap_or(ttf_parser::GlyphId(0));
    let upem = face.units_per_em().max(1) as f64;
    let mut output = Vec::new();
    {
        let mut contour = Contour::new(&mut output);
        let mut sink = OutlineSink {
            contour: &mut contour,
            scale_26_6: (px as f64) * 64.0 / upem,
        };
        let _ = face.outline_glyph(gid, &mut sink);
        contour.finish();
    }
    let size = output.len() as u32;
    *out_size = size;
    if cb != 0 && buf != 0 {
        if cb < size {
            return 2;
        }
        abi::mem_write(buf, &output);
    }
    1
}

pub(crate) fn glyph_bitmap(
    handle: u32,
    ch: u32,
    format: u32,
    gm: u32,
    cb: u32,
    buf: u32,
    out_size: &mut u32,
) -> i32 {
    if format != 1 && format != 6 {
        return 0;
    }
    let Some((px, _backing, font)) = current_slot(handle) else {
        return 0;
    };
    let c = codepoint_char(ch);
    let (m, coverage) = font.rasterize(c, px);
    let w = m.width as i32;
    let h = m.height as i32;
    let stride = if format == 6 {
        (w + 3) & !3
    } else {
        ((w + 31) / 32) * 4
    };
    let size = (stride * h).max(0) as u32;
    write_glyph_metrics(
        gm,
        w.max(0) as u32,
        h.max(0) as u32,
        m.xmin,
        m.ymin + h,
        m.advance_width.round() as i16,
    );
    *out_size = size;
    if cb != 0 && buf != 0 {
        if cb < size {
            return 2;
        }
        abi::mem_zero(buf, size as usize);
        if coverage.is_empty() || w <= 0 || h <= 0 {
            return 1;
        }
        let wu = w as usize;
        let hu = h as usize;
        let su = stride as usize;
        for y in 0..hu {
            let row = &coverage[y * wu..];
            for x in 0..wu {
                let cov = row[x] as u32;
                if format == 6 {
                    let val = ((cov * 64 + 127) / 255) as u8;
                    abi::mem_set_u8(buf + (y * su + x) as u32, val);
                } else if cov >= 128 {
                    let byte_at = buf + (y * su + (x >> 3)) as u32;
                    let prev = abi::mem_u8(byte_at);
                    abi::mem_set_u8(byte_at, prev | (0x80 >> (x & 7)));
                }
            }
        }
    }
    1
}

pub(crate) fn dump() {}
