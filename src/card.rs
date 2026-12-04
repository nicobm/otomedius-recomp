//! Virtual e-Amusement card: Rust translation of `native/card.c`.
//!
//! Semantics are kept line for line where they matter to the game (status codes
//! 9/10 of the ICCA reader, the cardmng status/info pairs and the 0x6B8-byte
//! player-data records).  Configuration and state use safe Rust types, and all
//! guest-memory access goes through `crate::abi`.

#![forbid(unsafe_code)]

use crate::abi;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const REC: usize = 0x6b8;
const DATA_SIZE: usize = 0x1ae0;
const CUR_CHAR: u32 = 0x005d_b878;

struct Card {
    on: bool,
    pin: bool,
    uid: [u8; 8],
    dir: PathBuf,
}

static CARD: OnceLock<Card> = OnceLock::new();

fn card() -> &'static Card {
    CARD.get_or_init(|| {
        let setting = std::env::var("OTOMEDIUS_CARD").unwrap_or_default();
        let pin = std::env::var("OTOMEDIUS_CARD_PIN")
            .map(|v| !v.is_empty() && v != "0")
            .unwrap_or(false);
        if setting.is_empty() || setting == "0" {
            return Card {
                on: false,
                pin,
                uid: [0; 8],
                dir: PathBuf::new(),
            };
        }

        let id = if setting.len() == 16 {
            setting
        } else {
            "E004010000000001".to_owned()
        };
        let mut uid = [0u8; 8];
        for (i, byte) in uid.iter_mut().enumerate() {
            let pair = id.get(i * 2..i * 2 + 2).unwrap_or("00");
            *byte = u8::from_str_radix(pair, 16).unwrap_or(0);
        }

        let base = Path::new(abi::game_dir()).join("card");
        let _ = fs::create_dir_all(&base);
        let dir = base.join(&id);
        let _ = fs::create_dir_all(&dir);
        abi::log(&format!(
            "card: virtual card {}, data in {}{}",
            id,
            dir.display(),
            if pin { "" } else { " (PIN entry skipped)" }
        ));
        Card {
            on: true,
            pin,
            uid,
            dir,
        }
    })
}

fn enabled() -> bool {
    card().on
}

fn registered() -> bool {
    let text = match fs::read_to_string(card().dir.join("card.ini")) {
        Ok(text) => text,
        Err(_) => return false,
    };
    text.lines().any(|line| line.starts_with("registered=1"))
}

fn set_registered() {
    if !enabled() || registered() {
        return;
    }
    let path = card().dir.join("card.ini");
    if fs::write(&path, "[card]\nregistered=1\n").is_ok() {
        abi::log(&format!("card: registered in {}", path.display()));
    }
}

fn rec_path(ch: i32) -> PathBuf {
    let name = if ch < 0 {
        "profile.bin".to_owned()
    } else {
        format!("char{ch}.bin")
    };
    card().dir.join(name)
}

fn rec_write(ch: i32, src: u32) {
    let path = rec_path(ch);
    let bytes = abi::mem_slice(src, REC);
    let written = fs::write(&path, bytes).is_ok();
    abi::log(&format!(
        "card:   {} -> {}",
        if ch < 0 { "profile" } else { "character" },
        if written {
            path.to_string_lossy().into_owned()
        } else {
            "WRITE FAILED".to_owned()
        }
    ));
}

fn rec_read(ch: i32, dst: u32) -> bool {
    abi::mem_zero(dst, REC);
    match fs::read(rec_path(ch)) {
        Ok(bytes) if bytes.len() >= REC => {
            abi::mem_write(dst, &bytes[..REC]);
            true
        }
        _ => false,
    }
}

/* ------------------------------------------------------------ ICCA reader */

/// `ac_io_icca_req_uid_isfinished(unit, int *status)`
pub(crate) fn card_icca_req_uid_fin() {
    let st = abi::arg32(1);
    if st != 0 {
        abi::mem_set_u32(st, if enabled() { 9 } else { 10 });
    }
    abi::ret32(1);
}

/// `ac_io_icca_get_uid(unit, uint8_t uid[8])`
pub(crate) fn card_icca_get_uid() {
    let p = abi::arg32(1);
    if !enabled() || p == 0 {
        abi::ret32(0);
        return;
    }
    abi::mem_write(p, &card().uid);
    abi::log("card: uid read");
    abi::ret32(1);
}

/* --------------------------------------------------------- libbms cardmng */

/// `bms_cardmng_inquire_wait(?, int *status, int info[2])`
pub(crate) fn card_bms_inquire_wait() {
    let st = abi::arg32(1);
    let info = abi::arg32(2);
    let reg = enabled() && registered();
    if st != 0 {
        abi::mem_set_u32(st, if reg { 0 } else { 3 });
    }
    if info != 0 {
        abi::mem_set_u32(info, if reg { 1 } else { 0 });
        abi::mem_set_u32(info + 4, 0);
    }
    abi::log(&format!(
        "card: inquire -> {}",
        if reg { "registered" } else { "new card" }
    ));
    abi::ret32(0);
}

/// The other `*_wait(?, int *status)` steps: done.
pub(crate) fn card_bms_wait_ok() {
    let st = abi::arg32(1);
    if st != 0 {
        abi::mem_set_u32(st, 0);
    }
    abi::ret32(0);
}

/// cardactivate / bindcard: the card now has an account.
pub(crate) fn card_bms_wait_register() {
    set_registered();
    card_bms_wait_ok();
}

/// `bms_playerdata_save(?, buf, size)`
pub(crate) fn card_bms_save() {
    let buf = abi::arg32(1);
    if enabled() && buf != 0 {
        let obj = buf.wrapping_sub(0x30);
        let phase = abi::mem_u32(obj + 0x20) as i32;
        let count = abi::mem_u32(obj + 0x24) as i32;
        let mask = abi::mem_u8(obj + 0x28);
        let ch = abi::mem_u8(CUR_CHAR);
        abi::log(&format!(
            "card: save phase {phase}, {count} record(s), mask {mask:02x}, character {ch}"
        ));
        if phase == 0 {
            if abi::mem_u8(buf) != 0 {
                rec_write(-1, buf);
            }
            if count >= 2 && abi::mem_u8(buf + REC as u32) != 0 && ch < 8 {
                rec_write(ch as i32, buf + REC as u32);
            }
        } else {
            let mut k = 0i32;
            for bit in 0..8u8 {
                if k >= count || k >= 4 {
                    break;
                }
                if mask & (1u8 << bit) != 0 {
                    let at = buf + (k as u32) * REC as u32;
                    if abi::mem_u8(at) != 0 {
                        rec_write(bit as i32, at);
                    }
                    k += 1;
                }
            }
        }
        set_registered();
    }
    abi::ret32(0);
}

/// `bms_playerdata_load(?, buf, size)`
pub(crate) fn card_bms_load() {
    let buf = abi::arg32(1);
    if buf != 0 {
        let obj = buf.wrapping_sub(0x30);
        let phase = abi::mem_u32(obj + 0x20) as i32;
        let count = abi::mem_u32(obj + 0x24) as i32;
        let mask = abi::mem_u8(obj + 0x28);
        abi::mem_zero(buf, DATA_SIZE);
        let mut got = 0i32;
        if enabled() {
            if phase == 0 {
                got = i32::from(rec_read(-1, buf));
            } else {
                let mut k = 0i32;
                for bit in 0..8u8 {
                    if k >= count || k >= 4 {
                        break;
                    }
                    if mask & (1u8 << bit) != 0 {
                        got += i32::from(rec_read(bit as i32, buf + (k as u32) * REC as u32));
                        k += 1;
                    }
                }
            }
            abi::log(&format!(
                "card: load phase {phase}, {count} record(s), mask {mask:02x} -> {got} found"
            ));
        }
    }
    abi::ret32(0);
}

/// `bms_playerdata_{save,load}_wait(int *result)`
pub(crate) fn card_bms_data_wait() {
    let r = abi::arg32(0);
    if r != 0 {
        abi::mem_set_u32(r, 0);
    }
    abi::ret32(0);
}

pub(crate) fn card_enabled() -> i32 {
    i32::from(enabled())
}

pub(crate) fn card_skip_pin() -> i32 {
    i32::from(enabled() && !card().pin)
}
