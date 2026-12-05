//! GDI32, OLE, WINMM and IMM32 stubs: Rust translation of
//! the original `win32_misc` module.
//!
//! The font backend is `crate::font` and is reached through `crate::abi`;
//! every other decision and all guest-memory writes are safe Rust here.

#![forbid(unsafe_code)]

use crate::abi;
use std::process::Command;
use std::sync::atomic::{AtomicI32, Ordering};

const GGO_BITMAP: u32 = 1;
const GGO_NATIVE: u32 = 2;
const GGO_GRAY8_BITMAP: u32 = 6;
const GLYPH_NATIVE_SIZE: i32 = 16 + 4 + 4 * 8;

static FONT_H: AtomicI32 = AtomicI32::new(24);

fn font_h() -> i32 { FONT_H.load(Ordering::Relaxed) }

pub(crate) fn g_create_font_a() {
    let h = abi::arg32(0) as i32;
    let mut height = h.abs();
    if height == 0 { height = 16; }
    height = height.clamp(6, 128);
    FONT_H.store(height, Ordering::Relaxed);
    let face = abi::guest_cstr(abi::arg32(13));
    abi::log(&format!("gdi32: CreateFontA(h={h} face={face})"));
    let handle = abi::font_create(height, face);
    abi::ret32(if handle != 0 { handle } else { 0x0f00_0001 });
}

pub(crate) fn g_delete_object() {
    abi::font_destroy(abi::arg32(0));
    abi::ret32(1);
}

pub(crate) fn g_select_object() {
    abi::font_select(abi::arg32(1));
    abi::ret32(0x0f00_0002);
}

fn put_fixed(addr: u32, value: f32) {
    abi::mem_set_u32(addr, ((value * 65536.0) as i32) as u32);
}

fn glyph_native_outline(addr: u32, w: i32, h: i32) {
    abi::mem_set_u32(addr, GLYPH_NATIVE_SIZE as u32);
    abi::mem_set_u32(addr + 4, 24);
    put_fixed(addr + 8, 1.0);
    put_fixed(addr + 12, h as f32);
    abi::mem_set_u16(addr + 16, 1);
    abi::mem_set_u16(addr + 18, 4);
    put_fixed(addr + 20, w as f32); put_fixed(addr + 24, h as f32);
    put_fixed(addr + 28, w as f32); put_fixed(addr + 32, 0.0);
    put_fixed(addr + 36, 1.0);     put_fixed(addr + 40, 0.0);
    put_fixed(addr + 44, 1.0);     put_fixed(addr + 48, h as f32);
}

pub(crate) fn g_get_glyph_outline_a() {
    let ch = abi::arg32(1);
    let format = abi::arg32(2);
    let gm = abi::arg32(3);
    let cb = abi::arg32(4);
    let buf = abi::arg32(5);
    let h = font_h();
    let mut w = (h * 2) / 3;
    if w < 2 { w = 2; }
    let mut size_out = 0u32;

    if format == GGO_NATIVE {
        let result = abi::font_glyph_outline(0, ch, format, gm, cb, buf, &mut size_out);
        if result == 1 { abi::ret32(size_out); return; }
        if result == 2 { abi::ret32(u32::MAX); return; }
        if gm != 0 {
            abi::mem_set_u16(gm, w as u16);
            abi::mem_set_u16(gm + 2, h as u16);
            abi::mem_set_u32(gm + 4, 1);
            abi::mem_set_u32(gm + 8, 0);
            abi::mem_set_u16(gm + 12, (w + 1) as u16);
            abi::mem_set_u16(gm + 14, 0); // gmCellIncY
            abi::mem_set_u16(gm + 16, (w + 1) as u16);
            abi::mem_set_u16(gm + 18, 0); // CTexFont advance high half
        }
        if cb == 0 || buf == 0 { abi::ret32(GLYPH_NATIVE_SIZE as u32); return; }
        if cb < GLYPH_NATIVE_SIZE as u32 { abi::ret32(u32::MAX); return; }
        glyph_native_outline(buf, w, h);
        abi::ret32(GLYPH_NATIVE_SIZE as u32);
        return;
    }

    if format == GGO_BITMAP || format == GGO_GRAY8_BITMAP {
        let result = abi::font_glyph_bitmap(0, ch, format, gm, cb, buf, &mut size_out);
        if result == 1 { abi::ret32(size_out); return; }
        if result == 2 { abi::ret32(u32::MAX); return; }
    }

    let stride = if format == GGO_GRAY8_BITMAP {
        (w + 3) & !3
    } else {
        ((w + 31) / 32) * 4
    };
    let size = (stride * h) as usize;
    if gm != 0 {
        abi::mem_set_u16(gm, w as u16);
        abi::mem_set_u16(gm + 2, h as u16);
        abi::mem_set_u32(gm + 4, 1);
        abi::mem_set_u32(gm + 8, (h - 2) as u32);
        abi::mem_set_u16(gm + 12, (w + 1) as u16);
        abi::mem_set_u16(gm + 14, 0); // gmCellIncY
        abi::mem_set_u16(gm + 16, (w + 1) as u16);
        abi::mem_set_u16(gm + 18, 0); // CTexFont advance high half
    }
    if format != GGO_BITMAP && format != GGO_GRAY8_BITMAP {
        abi::ret32(u32::MAX);
        return;
    }
    if cb == 0 || buf == 0 { abi::ret32(size as u32); return; }
    if cb < size as u32 { abi::ret32(u32::MAX); return; }

    let mut bitmap = vec![0u8; size];
    if format == GGO_GRAY8_BITMAP {
        for y in 0..h as usize {
            for x in 0..w as usize {
                bitmap[y * stride as usize + x] = 64;
            }
        }
    } else {
        for y in 0..h as usize {
            let row = y * stride as usize;
            bitmap[row] |= 0x80;
            bitmap[row + ((w as usize - 1) >> 3)] |= 0x80 >> ((w as usize - 1) & 7);
        }
        for x in 0..w as usize {
            bitmap[x >> 3] |= 0x80 >> (x & 7);
            let row = (h as usize - 1) * stride as usize;
            bitmap[row + (x >> 3)] |= 0x80 >> (x & 7);
        }
    }
    abi::mem_write(buf, &bitmap);
    abi::ret32(size as u32);
}

pub(crate) fn g_get_text_metrics_a() {
    let tm = abi::arg32(0 + 1);
    let h = font_h();
    if tm != 0 && abi::font_text_metrics(0, tm) {
        abi::ret32(1);
        return;
    }
    if tm != 0 {
        // TEXTMETRICA is 56 bytes; the game passes a 0x3C-byte local.
        abi::mem_zero(tm, 56);
        abi::mem_set_u32(tm, h as u32);
        abi::mem_set_u32(tm + 4, (h - h / 4) as u32);
        abi::mem_set_u32(tm + 8, (h / 4) as u32);
        abi::mem_set_u32(tm + 12, (h / 8) as u32);
        abi::mem_set_u32(tm + 20, ((h * 2) / 3) as u32);
        abi::mem_set_u32(tm + 24, h as u32);
        abi::mem_set_u32(tm + 28, 400);
        abi::mem_set_u8(tm + 44, 0x20);
        abi::mem_set_u8(tm + 45, 0xff);
        abi::mem_set_u8(tm + 46, 0x3f);
        abi::mem_set_u8(tm + 47, 0x20);
        abi::mem_set_u8(tm + 52, 0);
    }
    abi::ret32(1);
}

pub(crate) fn g_get_char_abc_widths_a() {
    let first = abi::arg32(1);
    let last = abi::arg32(2);
    let abc = abi::arg32(3);
    if abi::font_abc_widths(0, first, last, abc) {
        abi::ret32(1);
        return;
    }
    if abc != 0 && last >= first && last - first < 0x10000 {
        let advance = ((font_h() * 2) / 3 + 1) as u32;
        for ch in first..=last {
            let p = abc + (ch - first) * 12;
            abi::mem_set_u32(p, 0);
            abi::mem_set_u32(p + 4, advance);
            abi::mem_set_u32(p + 8, 0);
        }
    }
    abi::ret32(1);
}

pub(crate) fn g_add_font_mem_resource_ex() {
    let data = abi::arg32(0);
    let size = abi::arg32(1);
    let out = abi::arg32(3);
    let ok = data != 0 && size != 0 && abi::font_add_memory(abi::mem_slice(data, size as usize));
    if out != 0 { abi::mem_set_u32(out, 1); }
    if !ok {
        abi::log(&format!("gdi32: AddFontMemResourceEx({size} bytes) accepted as a stub"));
    }
    abi::ret32(if data != 0 && size != 0 { 0x0f02_0001 } else { 0 });
}

pub(crate) fn o_co_create_instance() {
    let clsid = abi::arg32(0);
    let iid = abi::arg32(3);
    let ppv = abi::arg32(4);
    match crate::dshow::create_filter_graph(clsid, iid, ppv) {
        1 => abi::ret32(0),
        2 => abi::ret32(0x8000_4002),
        _ => {
            abi::log(&format!(
                "ole32: CoCreateInstance {{{clsid:08x}-{:04x}-{:04x}}} riid {iid:08x} -> not implemented",
                abi::mem_u16(clsid.wrapping_add(4)), abi::mem_u16(clsid.wrapping_add(6))
            ));
            if ppv != 0 { abi::mem_set_u32(ppv, 0); }
            abi::ret32(0x8004_0154);
        }
    }
}

pub(crate) fn o_co_task_mem_alloc() {
    let size = abi::arg32(0).max(1);
    abi::ret32(abi::emu_alloc(size));
}

pub(crate) fn w_time_get_time() { abi::ret32(abi::win_tick()); }

pub(crate) fn misc_stub() { abi::ret32(0); }
pub(crate) fn stub_one() { abi::ret32(1); }
pub(crate) fn stub_c100() { abi::ret32(0xc100); }
pub(crate) fn stub_c200() { abi::ret32(0xc200); }

/// `win_capture`: run a program without a shell and capture stdout as text.
pub(crate) fn capture(args: &[String]) -> Vec<u8> {
    if args.is_empty() { return Vec::new(); }
    Command::new(&args[0])
        .args(&args[1..])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .output()
        .map(|out| out.stdout)
        .unwrap_or_default()
}

pub(crate) fn sjis_to_utf8(src: &str) -> String { src.to_owned() }
