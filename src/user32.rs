//! Minimal window manager: Rust translation of the original `win32_user32` module.
//!
//! One window, one message queue, and the user32 import table.  All mutable
//! state lives in safe atomics/mutexes; guest CPU manipulation goes through
//! `crate::abi`.

#![forbid(unsafe_code)]

use crate::abi;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

const HWND_MAIN: u32 = 0x0001_0001;

type QueuedMsg = [u32; 4]; // hwnd, msg, wparam, lparam

fn queue() -> &'static Mutex<[QueuedMsg; 64]> {
    static Q: OnceLock<Mutex<[QueuedMsg; 64]>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new([[0; 4]; 64]))
}

static HEAD: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);
static WNDPROC: AtomicU32 = AtomicU32::new(0);
static QUIT: AtomicBool = AtomicBool::new(false);

fn push_msg(hwnd: u32, msg: u32, wp: u32, lp: u32) {
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    let head = HEAD.load(Ordering::Relaxed);
    let tail = TAIL.load(Ordering::Relaxed);
    let next = (tail + 1) & 63;
    if next == head {
        return;
    }
    q[tail] = [hwnd, msg, wp, lp];
    TAIL.store(next, Ordering::Relaxed);
}

fn copy_msg(pmsg: u32, msg: QueuedMsg) {
    if pmsg == 0 {
        return;
    }
    for (i, value) in msg.into_iter().enumerate() {
        abi::mem_set_u32(pmsg + (i * 4) as u32, value);
    }
    abi::mem_set_u32(pmsg + 16, 0);
    abi::mem_set_u32(pmsg + 20, 0);
}

fn call_wndproc(hwnd: u32, msg: u32, wp: u32, lp: u32) -> u32 {
    let wndproc = WNDPROC.load(Ordering::Relaxed);
    if wndproc == 0 {
        return 0;
    }
    let saved_esp = abi::cpu_esp();
    abi::guest_push(lp);
    abi::guest_push(wp);
    abi::guest_push(msg);
    abi::guest_push(hwnd);
    abi::guest_push(abi::X86_RET_SENTINEL);
    abi::dispatch(wndproc);
    abi::run_cpu();
    abi::cpu_set_esp(saved_esp);
    abi::cpu_eax()
}

pub(crate) fn request_quit() {
    QUIT.store(true, Ordering::Relaxed);
    abi::log("user32: WM_QUIT requested");
    push_msg(HWND_MAIN, 0x0012, 0, 0);
}

pub(crate) fn post_key(vk: u32, down: i32) {
    push_msg(HWND_MAIN, if down != 0 { 0x0100 } else { 0x0101 }, vk, 1);
}

pub(crate) fn main_window() -> u32 { HWND_MAIN }

pub(crate) fn u_register_class_ex_a() {
    let p = abi::arg32(0);
    if p != 0 {
        WNDPROC.store(abi::mem_u32(p + 8), Ordering::Relaxed);
    }
    abi::ret32(0xc000);
}

pub(crate) fn u_register_class_a() {
    let p = abi::arg32(0);
    if p != 0 {
        WNDPROC.store(abi::mem_u32(p + 4), Ordering::Relaxed);
    }
    abi::ret32(0xc000);
}

pub(crate) fn u_unregister_class_a() { abi::ret32(1); }

pub(crate) fn u_create_window_ex_a() {
    let w = abi::arg32(6) as i32;
    let h = abi::arg32(7) as i32;
    abi::log(&format!(
        "user32: CreateWindowExA({w}x{h}) wndproc={:08x}",
        WNDPROC.load(Ordering::Relaxed)
    ));
    call_wndproc(HWND_MAIN, 0x0001, 0, 0); // WM_CREATE
    call_wndproc(HWND_MAIN, 0x0005, 0, ((h as u32) << 16) | (w as u32)); // WM_SIZE
    call_wndproc(HWND_MAIN, 0x0006, 1, 0); // WM_ACTIVATE
    call_wndproc(HWND_MAIN, 0x0007, 0, 0); // WM_SETFOCUS
    abi::ret32(HWND_MAIN);
}

pub(crate) fn u_destroy_window() {
    abi::log(&format!("user32: DestroyWindow(hwnd {:08x}) from the game", abi::arg32(0)));
    abi::ret32(1);
}

pub(crate) fn u_show_window() { abi::ret32(0); }
pub(crate) fn u_update_window() { abi::ret32(1); }
pub(crate) fn u_def_window_proc_a() { abi::ret32(0); }

pub(crate) fn u_peek_message_a() {
    let pmsg = abi::arg32(0);
    let remove = abi::arg32(4);
    let head = HEAD.load(Ordering::Relaxed);
    let tail = TAIL.load(Ordering::Relaxed);
    if head == tail {
        abi::ret32(0);
        return;
    }
    let msg = queue().lock().unwrap_or_else(|e| e.into_inner())[head];
    if remove & 1 != 0 {
        HEAD.store((head + 1) & 63, Ordering::Relaxed);
    }
    copy_msg(pmsg, msg);
    abi::ret32(1);
}

pub(crate) fn u_get_message_a() {
    let pmsg = abi::arg32(0);
    let head = HEAD.load(Ordering::Relaxed);
    if head == TAIL.load(Ordering::Relaxed) {
        abi::ret32(0);
        return;
    }
    let msg = queue().lock().unwrap_or_else(|e| e.into_inner())[head];
    copy_msg(pmsg, msg);
    HEAD.store((head + 1) & 63, Ordering::Relaxed);
    abi::ret32(if msg[1] == 0x0012 { 0 } else { 1 });
}

pub(crate) fn u_translate_message() { abi::ret32(0); }

pub(crate) fn u_dispatch_message_a() {
    let pmsg = abi::arg32(0);
    if pmsg != 0 {
        let result = call_wndproc(
            abi::mem_u32(pmsg),
            abi::mem_u32(pmsg + 4),
            abi::mem_u32(pmsg + 8),
            abi::mem_u32(pmsg + 12),
        );
        abi::ret32(result);
    } else {
        abi::ret32(0);
    }
}

pub(crate) fn u_post_quit_message() { request_quit(); }

pub(crate) fn u_post_message_a() {
    push_msg(abi::arg32(0), abi::arg32(1), abi::arg32(2), abi::arg32(3));
    abi::ret32(1);
}

pub(crate) fn u_post_thread_message_a() { abi::ret32(1); }
pub(crate) fn u_send_message_a() { abi::ret32(0); }

pub(crate) fn u_msg_wait_for_multiple_objects() {
    abi::wait_platform();
    abi::ret32(0x0102); // WAIT_TIMEOUT
}

pub(crate) fn u_get_queue_status() { abi::ret32(0); }
pub(crate) fn u_register_window_message_a() { abi::ret32(0xc100); }
pub(crate) fn u_load_cursor_a() { abi::ret32(0xc200); }
pub(crate) fn u_load_icon_a() { abi::ret32(0xc201); }
pub(crate) fn u_load_image_a() { abi::ret32(0xc202); }
pub(crate) fn u_set_cursor() { abi::ret32(1); }
pub(crate) fn u_get_dc() { abi::ret32(0x0dc0_0001); }
pub(crate) fn u_release_dc() { abi::ret32(1); }
pub(crate) fn u_get_active_window() { abi::ret32(HWND_MAIN); }
pub(crate) fn u_client_to_screen() { abi::ret32(1); }
pub(crate) fn u_adjust_window_rect() { abi::ret32(1); }
pub(crate) fn u_destroy_menu() { abi::ret32(1); }
pub(crate) fn u_load_menu_a() { abi::ret32(0); }
