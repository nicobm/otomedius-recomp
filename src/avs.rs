//! Konami AVS replacement: Rust translation of the original `avs` module.
//!
//! Implements the cabinet I/O board, touch panel and the offline BMS service.
//! All mutable state is in atomics; guest memory and the host input device are
//! reached only through `crate::abi`.

#![forbid(unsafe_code)]

use crate::abi;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static BOOT_DONE: AtomicBool = AtomicBool::new(false);
static COINS: AtomicU32 = AtomicU32::new(0);
static COIN_PREV: AtomicBool = AtomicBool::new(false);
static FRAME: AtomicU32 = AtomicU32::new(0);
static PANEL_HANDLE: AtomicU32 = AtomicU32::new(0);

const DEMO_MGR: u32 = 0x005d_e258;
const PANEL_W: f32 = 1280.0;
const PANEL_H: f32 = 1024.0;

fn enabled(env: &str) -> bool {
    std::env::var_os(env)
        .map(|v| !v.is_empty() && v != "0")
        .unwrap_or(false)
}

fn autoinput_ready(frame: u32) -> bool {
    if let Some(at) = std::env::var_os("OTOMEDIUS_AUTOINPUT_AT") {
        let text = at.to_string_lossy();
        let text = text.trim();
        let threshold = if let Some(hex) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
            u32::from_str_radix(hex, 16).unwrap_or(0)
        } else {
            text.parse::<u32>().unwrap_or(0)
        };
        return frame >= threshold;
    }
    let mgr = abi::mem_u32(DEMO_MGR);
    mgr != 0 && abi::mem_u8(mgr.wrapping_add(0xa)) == 5
}

pub(crate) fn io_avs_boot() {
    abi::log("avs: ac_io_avs_boot");
    BOOT_DONE.store(true, Ordering::Relaxed);
    abi::ret32(0);
}

pub(crate) fn io_begin() { abi::ret32(1); }
pub(crate) fn io_end() { abi::ret32(0); }
pub(crate) fn io_shutdown() {}
pub(crate) fn io_update() { abi::ret32(0); }
pub(crate) fn io_begin_get_status() { abi::ret32(0); }
pub(crate) fn io_end_get_status() { abi::ret32(0); }

pub(crate) fn io_get_control_status_buffer() {
    let buf = abi::arg32(0);
    if buf != 0 {
        let pad = abi::read_pad();
        let frame = FRAME.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        let ready = autoinput_ready(frame);
        let mut coin = pad.coin != 0;
        let mut start = pad.start != 0;
        if enabled("OTOMEDIUS_AUTOCOIN") && ready && frame % 120 == 60 {
            coin = true;
        }
        if enabled("OTOMEDIUS_AUTOSTART") && ready && frame % 120 == 90 {
            start = true;
        }

        abi::mem_zero(buf, 0x14);
        let mut sw = 0u32;
        if pad.up != 0 { sw |= 0x40; }
        if pad.down != 0 { sw |= 0x20; }
        if pad.left != 0 { sw |= 0x10; }
        if pad.right != 0 { sw |= 0x08; }
        if pad.b1 != 0 { sw |= 0x02; }
        if pad.b2 != 0 { sw |= 0x01; }
        if pad.b3 != 0 { sw |= 0x04; }
        if start { sw |= 0x80; }
        abi::mem_set_u32(buf.wrapping_add(4), sw);

        let mut sys = 0u32;
        if pad.test != 0 { sys |= 0x20; }
        if pad.service != 0 { sys |= 0x10; }
        if pad.coinmech != 0 { sys |= 0x04; }
        abi::mem_set_u8(buf.wrapping_add(0x10), sys as u8);

        // The edge detector must be updated on release too.  With
        // `coin && COIN_PREV.swap(...)` the swap was short-circuited while no
        // coin was inserted, so only the very first press ever counted.
        let prev = COIN_PREV.swap(coin, Ordering::Relaxed);
        if coin && !prev {
            COINS.fetch_add(1, Ordering::Relaxed);
        }
    }
    abi::ret32(0);
}

pub(crate) fn io_update_control_buffer() { abi::ret32(1); }

pub(crate) fn io_is_active2() {
    let p = abi::arg32(1);
    if p != 0 {
        abi::mem_set_u32(p, 0);
    }
    abi::ret32(1);
}

pub(crate) fn io_coinstock() {
    let p = abi::arg32(1);
    if p != 0 {
        abi::mem_set_u32(p, COINS.load(Ordering::Relaxed));
    }
    abi::ret32(1);
}

pub(crate) fn io_consume() {
    let n = abi::arg32(1);
    let coins = COINS.load(Ordering::Relaxed);
    COINS.store(if n >= coins { 0 } else { coins - n }, Ordering::Relaxed);
    abi::ret32(1);
}

pub(crate) fn io_secplug_check() { abi::ret32(1); }
pub(crate) fn io_secplug_check_fin() {
    let p = abi::arg32(0);
    if p != 0 {
        abi::mem_set_u32(p, 0x14);
    }
    abi::ret32(1);
}
pub(crate) fn io_secplug_missing() { abi::ret32(0); }
pub(crate) fn io_secplug_missing_fin() { abi::ret32(0); }
pub(crate) fn io_cardunit_init() { abi::ret32(1); }
pub(crate) fn io_cardunit_init_fin() {
    let p = abi::arg32(1);
    if p != 0 {
        abi::mem_set_u32(p, 4);
    }
    abi::ret32(1);
}
pub(crate) fn io_req_uid() { abi::ret32(1); }
pub(crate) fn io_fw_dev_index() { abi::ret32(0); }
pub(crate) fn io_watchdog() { abi::ret32(0); }
pub(crate) fn io_go_fw_update() { abi::ret32(0); }
pub(crate) fn io_lamp_bright() { abi::ret32(0); }
pub(crate) fn io_coin_blocker_on() { abi::ret32(0); }
pub(crate) fn io_coin_blocker_off() { abi::ret32(0); }
pub(crate) fn io_lamp_mode() { abi::ret32(0); }
pub(crate) fn io_lock_counter() { abi::ret32(0); }
pub(crate) fn io_unlock_counter() { abi::ret32(1); }

fn write_id() {
    let p = abi::arg32(0);
    if p != 0 {
        abi::mem_write(p, b"0123456789ABCDEFGHIJ");
    }
    abi::ret32(1);
}

pub(crate) fn io_systemid() { write_id(); }
pub(crate) fn io_softwareid() { write_id(); }

pub(crate) fn tp_new() {
    let handle = {
        let mut handle = PANEL_HANDLE.load(Ordering::Relaxed);
        if handle == 0 {
            handle = abi::emu_alloc(64);
            PANEL_HANDLE.store(handle, Ordering::Relaxed);
        }
        handle
    };
    abi::ret32(handle);
}
pub(crate) fn tp_delete() { abi::ret32(0); }
pub(crate) fn tp_polling() { abi::ret32(0); }

fn tp_report() {
    let t = abi::read_touch();
    let xp = abi::arg32(1);
    let yp = abi::arg32(2);
    let zp = abi::arg32(3);
    let pressp = abi::arg32(4);
    if xp != 0 { abi::mem_set_u32(xp, (t.x * PANEL_W) as u32); }
    if yp != 0 { abi::mem_set_u32(yp, (t.y * PANEL_H) as u32); }
    if zp != 0 {
        abi::mem_set_u32(zp, if t.pressed != 0 { (t.pressure != 0) as u32 * t.pressure as u32 + (t.pressure == 0) as u32 } else { 0 });
    }
    if pressp != 0 { abi::mem_set_u32(pressp, (t.pressed != 0) as u32); }
}

pub(crate) fn tp_read_on() { tp_report(); abi::ret32(1); }
pub(crate) fn tp_read_on_direct() { tp_report(); abi::ret32(1); }
pub(crate) fn tp_check_recv() { abi::ret32(0); }
pub(crate) fn tp_check_diag() { abi::ret32(1); }
pub(crate) fn tp_recv_diag() {
    let p = abi::arg32(1);
    if p != 0 { abi::mem_set_u8(p, 1); }
    abi::ret32(1);
}
pub(crate) fn tp_keepalive_on() { abi::ret32(0); }
pub(crate) fn tp_keepalive_off() { abi::ret32(0); }
pub(crate) fn tp_keepalive_err() { abi::ret32(0); }
pub(crate) fn tp_calibrate() { abi::ret32(0); }
pub(crate) fn tp_renewal() { abi::ret32(0); }

pub(crate) fn bms_is_active() { abi::ret32(1); }
pub(crate) fn bms_init_error() { abi::ret32(0); }
pub(crate) fn bms_get_last_error() { abi::ret32(0); }
pub(crate) fn bms_init() { abi::ret32(0); }
pub(crate) fn bms_init_wait() { abi::ret32(0); }
pub(crate) fn bms_eventlog_init() { abi::ret32(0); }
pub(crate) fn bms_ok() { abi::ret32(0); }
pub(crate) fn bms_time_clock() {
    // bms_time_get_clock_blocking(int type, uint64_t *out): arg 1 is the
    // pointer.  The boot manager divides a delta by this frequency, so a
    // constant zero used to raise a divide-by-zero exception.
    let p = abi::arg32(1);
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    if p != 0 {
        abi::mem_set_u32(p, ms as u32);
        abi::mem_set_u32(p.wrapping_add(4), (ms >> 32) as u32);
    }
    abi::ret32(0);
}

pub(crate) fn bms_ea3_status_wait() {
    let st = abi::arg32(0);
    let sub = abi::arg32(1);
    if st != 0 { abi::mem_set_u32(st, 3); }
    if sub != 0 { abi::mem_set_u32(sub, 0); }
    if enabled("OTOMEDIUS_NETDBG") {
        abi::log(&format!(
            "netdbg: get_status_wait st={st:08x} sub={sub:08x} ret=0"
        ));
    }
    abi::ret32(0);
}
