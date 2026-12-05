//! Game ini loader and async-loader ring setup: Rust translation of
//! the original `config` module.
//!
//! The key/type/target table lives in the guest image at 0x5BE328, so the keys
//! and widths always match the executable being translated.

#![forbid(unsafe_code)]

use crate::abi;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const INI_TABLE: u32 = 0x005b_e328;
const INI_ENTRY: u32 = 12;
const ASYNC_RING: u32 = 0x005d_cf98;
const ASYNC_SLOT_SIZE: u32 = 0x10c;
const ASYNC_SLOTS: u32 = 16;

static AFTER_RESET_DONE: AtomicBool = AtomicBool::new(false);

/// Defaults shipped in `otomedius.ini`, used only when no ini can be read.
const DEFAULTS: &[(&str, u32)] = &[
    ("dwLocalHeapSizeGameMan", 32768),
    ("dwLocalHeapSizeStageMan", 9216),
    ("dwLocalHeapSizeEnemyMan", 131072),
    ("dwLocalHeapSizeEShotMan", 131072),
    ("dwLocalHeapSizePlayerMan", 4096),
    ("dwLocalHeapSizePShotMan", 65536),
    ("dwLocalHeapSizeEffectMan", 262144),
    ("dwLocalHeapSizeHitUtl", 393216),
    ("wSortDrawCmn2DMax", 256),
    ("wSortDrawCmn3DMax", 512),
    ("wSortDrawEShotMax", 512),
    ("wSortDrawEffMuzzleMax", 256),
    ("wSortDrawEffEnemyMax", 2048),
    ("wSortDrawEffPlayerMax", 512),
    ("wSortDrawEffPShotMax", 128),
    ("wSortDrawPowCapMax", 256),
    ("wSortDrawElementMax", 512),
    ("wSortDrawPShotMax", 512),
    ("wSortDrawPOptionMax", 32),
];

/// `strtoul(value, NULL, 0)` semantics: hex, octal or decimal.
fn parse_u32(value: &str) -> u32 {
    let text = value.trim();
    if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).unwrap_or(0);
    }
    if text.len() > 1 && text.starts_with('0') {
        return u32::from_str_radix(&text[1..], 8).unwrap_or(0);
    }
    text.parse::<u32>().unwrap_or(0)
}

fn ini_store(target: u32, kind: u32, value: &str) {
    if target == 0 {
        return;
    }
    match kind {
        3 => abi::mem_set_u16(target, parse_u32(value) as u16),
        7 => abi::mem_set_f32(target, value.parse::<f32>().unwrap_or(0.0)),
        _ => abi::mem_set_u32(target, parse_u32(value)),
    }
}

/// Returns true when `name` was found in the game's table and stored.
fn ini_apply(name: &str, value: &str) -> bool {
    let mut entry = INI_TABLE;
    loop {
        let key = abi::mem_u32(entry);
        if key == 0 {
            return false;
        }
        if abi::guest_cstr(key) == name {
            ini_store(abi::mem_u32(entry + 4), abi::mem_u32(entry + 8), value);
            return true;
        }
        entry += INI_ENTRY;
    }
}

fn ini_apply_text(text: &str, applied: &mut i32, unknown: &mut i32) {
    for line in text.lines() {
        let line = line.trim_start();
        if line.is_empty() || line.starts_with(':') || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let after = match line.strip_prefix("set") {
            Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
            _ => continue,
        };
        let (name, rest) = match after.find(char::is_whitespace) {
            Some(at) => (&after[..at], after[at..].trim_start()),
            None => continue,
        };
        if rest.is_empty() {
            continue;
        }
        let value = if (rest.starts_with('"') || rest.starts_with('\'')) && rest.len() > 1 {
            let quote = rest.as_bytes()[0] as char;
            let inner = &rest[1..];
            match inner.find(quote) {
                Some(at) => &inner[..at],
                None => inner,
            }
        } else {
            rest
        };
        if ini_apply(name, value) {
            *applied += 1;
        } else {
            *unknown += 1;
        }
    }
}

fn ini_read(name: &str) -> Option<String> {
    let path = Path::new(abi::game_dir()).join(name);
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > (1 << 20) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn game_config_load() {
    let mut applied = 0;
    let mut unknown = 0;
    let mut found = false;
    for name in ["oto.ini", "otomedius.ini", "./oto.ini", "./otomedius.ini"] {
        let Some(text) = ini_read(name) else { continue };
        found = true;
        ini_apply_text(&text, &mut applied, &mut unknown);
        abi::log(&format!(
            "config: {name}: {applied} values applied, {unknown} unknown"
        ));
        break;
    }
    if !found {
        for (name, value) in DEFAULTS {
            if ini_apply(name, &value.to_string()) {
                applied += 1;
            }
        }
        abi::log(&format!("config: no ini found, {applied} built-in defaults applied"));
    }
}

pub(crate) fn game_state_init() {
    for i in 0..ASYNC_SLOTS {
        abi::mem_set_u32(ASYNC_RING + i * ASYNC_SLOT_SIZE + 4, 0xffff_ffff);
    }
    abi::log(&format!(
        "config: async loader ring initialised ({ASYNC_SLOTS} free slots)"
    ));
}

pub(crate) fn game_config_after_reset(addr: u32) {
    if addr != 0x0040_1ed8 || AFTER_RESET_DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    game_config_load();
    abi::log("config: re-applied after the game's defaults reset");
}
