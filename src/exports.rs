//! C ABI surface of the Rust port.
//!
//! This is a thin forwarding layer: no game logic lives here.  It is separate
//! from the safe modules so those modules can declare `#![forbid(unsafe_code)]`.
//! `#[unsafe(no_mangle)]` is the Rust 2024 spelling, accepted by current rustc
//! in edition 2021 as well; it exports the exact symbol names the remaining C
//! callers (`src/legacy_c/avs.c`, `src/legacy_c/patches.c`) expect.

use crate::abi;
use crate::abi::ImportDef;
use crate::avs;
use crate::card;
use crate::config;
use crate::font;
#[cfg(feature = "d3d9-objects")]
use crate::d3d9_objects;
use crate::dshow;
use crate::dsound;
use crate::game_main;
use crate::kernel32;
use crate::imports;
use crate::memory;
use crate::movie;
use crate::patches;
use crate::sandbox;
use crate::user32;
use crate::win32_misc;
use crate::xmodel;
use std::ffi::c_char;

#[unsafe(no_mangle)]
pub extern "C" fn card_icca_req_uid_fin() { card::card_icca_req_uid_fin() }

#[unsafe(no_mangle)]
pub extern "C" fn card_icca_get_uid() { card::card_icca_get_uid() }

#[unsafe(no_mangle)]
pub extern "C" fn card_bms_inquire_wait() { card::card_bms_inquire_wait() }

#[unsafe(no_mangle)]
pub extern "C" fn card_bms_wait_ok() { card::card_bms_wait_ok() }

#[unsafe(no_mangle)]
pub extern "C" fn card_bms_wait_register() { card::card_bms_wait_register() }

#[unsafe(no_mangle)]
pub extern "C" fn card_bms_save() { card::card_bms_save() }

#[unsafe(no_mangle)]
pub extern "C" fn card_bms_load() { card::card_bms_load() }

#[unsafe(no_mangle)]
pub extern "C" fn card_bms_data_wait() { card::card_bms_data_wait() }

#[unsafe(no_mangle)]
pub extern "C" fn card_enabled() -> i32 { card::card_enabled() }

#[unsafe(no_mangle)]
pub extern "C" fn card_skip_pin() -> i32 { card::card_skip_pin() }

#[unsafe(no_mangle)]
pub extern "C" fn x86_mem_init() -> i32 { memory::mem_init() }

#[unsafe(no_mangle)]
pub extern "C" fn x86_load_image(path: *const c_char) -> i32 { memory::load_image(path) }

#[unsafe(no_mangle)]
pub extern "C" fn pe_image_base() -> u32 { memory::pe_image_base() }

#[unsafe(no_mangle)]
pub extern "C" fn pe_image_size() -> u32 { memory::pe_image_size() }

#[unsafe(no_mangle)]
pub extern "C" fn x86_entry_address() -> u32 { memory::x86_entry_address() }

#[unsafe(no_mangle)]
pub extern "C" fn x86_stack_top() -> u32 { memory::x86_stack_top() }

#[unsafe(no_mangle)]
pub extern "C" fn x86_teb_address() -> u32 { memory::x86_teb_address() }

// --- user32 import table -------------------------------------------------
#[unsafe(no_mangle)]
pub extern "C" fn u_SetCursor() { user32::u_set_cursor() }
#[unsafe(no_mangle)]
pub extern "C" fn u_LoadImageA() { user32::u_load_image_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_DefWindowProcA() { user32::u_def_window_proc_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_ClientToScreen() { user32::u_client_to_screen() }
#[unsafe(no_mangle)]
pub extern "C" fn u_PostMessageA() { user32::u_post_message_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_PostQuitMessage() { user32::u_post_quit_message() }
#[unsafe(no_mangle)]
pub extern "C" fn u_LoadIconA() { user32::u_load_icon_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_MsgWaitForMultipleObjects() { user32::u_msg_wait_for_multiple_objects() }
#[unsafe(no_mangle)]
pub extern "C" fn u_RegisterWindowMessageA() { user32::u_register_window_message_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_GetQueueStatus() { user32::u_get_queue_status() }
#[unsafe(no_mangle)]
pub extern "C" fn u_PostThreadMessageA() { user32::u_post_thread_message_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_LoadCursorA() { user32::u_load_cursor_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_ReleaseDC() { user32::u_release_dc() }
#[unsafe(no_mangle)]
pub extern "C" fn u_GetDC() { user32::u_get_dc() }
#[unsafe(no_mangle)]
pub extern "C" fn u_GetActiveWindow() { user32::u_get_active_window() }
#[unsafe(no_mangle)]
pub extern "C" fn u_UnregisterClassA() { user32::u_unregister_class_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_DestroyMenu() { user32::u_destroy_menu() }
#[unsafe(no_mangle)]
pub extern "C" fn u_UpdateWindow() { user32::u_update_window() }
#[unsafe(no_mangle)]
pub extern "C" fn u_ShowWindow() { user32::u_show_window() }
#[unsafe(no_mangle)]
pub extern "C" fn u_CreateWindowExA() { user32::u_create_window_ex_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_LoadMenuA() { user32::u_load_menu_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_AdjustWindowRect() { user32::u_adjust_window_rect() }
#[unsafe(no_mangle)]
pub extern "C" fn u_DispatchMessageA() { user32::u_dispatch_message_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_TranslateMessage() { user32::u_translate_message() }
#[unsafe(no_mangle)]
pub extern "C" fn u_RegisterClassExA() { user32::u_register_class_ex_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_PeekMessageA() { user32::u_peek_message_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_DestroyWindow() { user32::u_destroy_window() }
#[unsafe(no_mangle)]
pub extern "C" fn u_GetMessageA() { user32::u_get_message_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_SendMessageA() { user32::u_send_message_a() }
#[unsafe(no_mangle)]
pub extern "C" fn u_RegisterClassA() { user32::u_register_class_a() }
#[unsafe(no_mangle)]
pub extern "C" fn win_request_quit() { user32::request_quit() }
#[unsafe(no_mangle)]
pub extern "C" fn win_post_key(vk: u32, down: i32) { user32::post_key(vk, down) }
#[unsafe(no_mangle)]
pub extern "C" fn win_main_window() -> u32 { user32::main_window() }

#[unsafe(no_mangle)]
pub static user32_imports: [ImportDef; 31] = [
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"SetCursor\0".as_ptr() as *const c_char, func: Some(u_SetCursor), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"LoadImageA\0".as_ptr() as *const c_char, func: Some(u_LoadImageA), nargs: 6 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"DefWindowProcA\0".as_ptr() as *const c_char, func: Some(u_DefWindowProcA), nargs: 4 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"ClientToScreen\0".as_ptr() as *const c_char, func: Some(u_ClientToScreen), nargs: 2 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"PostMessageA\0".as_ptr() as *const c_char, func: Some(u_PostMessageA), nargs: 4 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"PostQuitMessage\0".as_ptr() as *const c_char, func: Some(u_PostQuitMessage), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"LoadIconA\0".as_ptr() as *const c_char, func: Some(u_LoadIconA), nargs: 2 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"MsgWaitForMultipleObjects\0".as_ptr() as *const c_char, func: Some(u_MsgWaitForMultipleObjects), nargs: 5 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"RegisterWindowMessageA\0".as_ptr() as *const c_char, func: Some(u_RegisterWindowMessageA), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"GetQueueStatus\0".as_ptr() as *const c_char, func: Some(u_GetQueueStatus), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"PostThreadMessageA\0".as_ptr() as *const c_char, func: Some(u_PostThreadMessageA), nargs: 4 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"LoadCursorA\0".as_ptr() as *const c_char, func: Some(u_LoadCursorA), nargs: 2 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"ReleaseDC\0".as_ptr() as *const c_char, func: Some(u_ReleaseDC), nargs: 2 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"GetDC\0".as_ptr() as *const c_char, func: Some(u_GetDC), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"GetActiveWindow\0".as_ptr() as *const c_char, func: Some(u_GetActiveWindow), nargs: 0 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"UnregisterClassA\0".as_ptr() as *const c_char, func: Some(u_UnregisterClassA), nargs: 2 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"DestroyMenu\0".as_ptr() as *const c_char, func: Some(u_DestroyMenu), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"UpdateWindow\0".as_ptr() as *const c_char, func: Some(u_UpdateWindow), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"ShowWindow\0".as_ptr() as *const c_char, func: Some(u_ShowWindow), nargs: 2 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"CreateWindowExA\0".as_ptr() as *const c_char, func: Some(u_CreateWindowExA), nargs: 12 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"LoadMenuA\0".as_ptr() as *const c_char, func: Some(u_LoadMenuA), nargs: 2 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"AdjustWindowRect\0".as_ptr() as *const c_char, func: Some(u_AdjustWindowRect), nargs: 3 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"DispatchMessageA\0".as_ptr() as *const c_char, func: Some(u_DispatchMessageA), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"TranslateMessage\0".as_ptr() as *const c_char, func: Some(u_TranslateMessage), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"RegisterClassExA\0".as_ptr() as *const c_char, func: Some(u_RegisterClassExA), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"PeekMessageA\0".as_ptr() as *const c_char, func: Some(u_PeekMessageA), nargs: 5 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"DestroyWindow\0".as_ptr() as *const c_char, func: Some(u_DestroyWindow), nargs: 1 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"GetMessageA\0".as_ptr() as *const c_char, func: Some(u_GetMessageA), nargs: 4 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"SendMessageA\0".as_ptr() as *const c_char, func: Some(u_SendMessageA), nargs: 4 },
    ImportDef { dll: b"user32.dll\0".as_ptr() as *const c_char, name: b"RegisterClassA\0".as_ptr() as *const c_char, func: Some(u_RegisterClassA), nargs: 1 },
    ImportDef { dll: core::ptr::null(), name: core::ptr::null(), func: None, nargs: 0 },
];

#[unsafe(no_mangle)]
pub extern "C" fn game_config_load() { config::game_config_load() }

#[unsafe(no_mangle)]
pub extern "C" fn game_state_init() { config::game_state_init() }

#[unsafe(no_mangle)]
pub extern "C" fn game_config_after_reset(addr: u32) { config::game_config_after_reset(addr) }

#[unsafe(no_mangle)]
pub extern "C" fn x86_native_register(func: Option<unsafe extern "C" fn()>, nargs: i32) -> u32 {
    imports::native_register(func, nargs, "")
}

#[unsafe(no_mangle)]
pub extern "C" fn x86_is_native_thunk(addr: u32) -> i32 { imports::is_native_thunk(addr) }

#[unsafe(no_mangle)]
pub extern "C" fn x86_native_entry(thunk: u32) -> u32 { imports::native_entry(thunk) }

#[unsafe(no_mangle)]
pub extern "C" fn x86_native_tail(slot: u32) { imports::native_tail(slot) }

#[unsafe(no_mangle)]
pub extern "C" fn x86_native_invoke(thunk: u32) { imports::native_invoke(thunk) }

#[unsafe(no_mangle)]
pub extern "C" fn x86_native_call(slot: u32) { imports::native_call(slot) }

#[unsafe(no_mangle)]
pub extern "C" fn win_last_error() -> u32 { imports::win_last_error() }

#[unsafe(no_mangle)]
pub extern "C" fn win_set_last_error(err: u32) { imports::win_set_last_error(err) }

#[unsafe(no_mangle)]
pub extern "C" fn oto_missing_import() { imports::missing_import() }

#[unsafe(no_mangle)]
pub extern "C" fn bind_imports(base: u32) -> i32 { imports::bind_imports(base) }

// --- AVS import table ----------------------------------------------------#[unsafe(no_mangle)]
pub extern "C" fn avs_bms_ea3_status_wait() { avs::bms_ea3_status_wait() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_bms_eventlog_init() { avs::bms_eventlog_init() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_bms_get_last_error() { avs::bms_get_last_error() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_bms_init() { avs::bms_init() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_bms_init_error() { avs::bms_init_error() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_bms_init_wait() { avs::bms_init_wait() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_bms_is_active() { avs::bms_is_active() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_bms_ok() { avs::bms_ok() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_bms_time_clock() { avs::bms_time_clock() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_avs_boot() { avs::io_avs_boot() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_begin() { avs::io_begin() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_begin_get_status() { avs::io_begin_get_status() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_cardunit_init() { avs::io_cardunit_init() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_cardunit_init_fin() { avs::io_cardunit_init_fin() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_coin_blocker_off() { avs::io_coin_blocker_off() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_coin_blocker_on() { avs::io_coin_blocker_on() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_coinstock() { avs::io_coinstock() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_consume() { avs::io_consume() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_end() { avs::io_end() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_end_get_status() { avs::io_end_get_status() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_fw_dev_index() { avs::io_fw_dev_index() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_get_control_status_buffer() { avs::io_get_control_status_buffer() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_go_fw_update() { avs::io_go_fw_update() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_is_active2() { avs::io_is_active2() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_lamp_bright() { avs::io_lamp_bright() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_lamp_mode() { avs::io_lamp_mode() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_lock_counter() { avs::io_lock_counter() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_req_uid() { avs::io_req_uid() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_secplug_check() { avs::io_secplug_check() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_secplug_check_fin() { avs::io_secplug_check_fin() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_secplug_missing() { avs::io_secplug_missing() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_secplug_missing_fin() { avs::io_secplug_missing_fin() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_shutdown() { avs::io_shutdown() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_softwareid() { avs::io_softwareid() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_systemid() { avs::io_systemid() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_unlock_counter() { avs::io_unlock_counter() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_update() { avs::io_update() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_update_control_buffer() { avs::io_update_control_buffer() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_io_watchdog() { avs::io_watchdog() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_calibrate() { avs::tp_calibrate() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_check_diag() { avs::tp_check_diag() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_check_recv() { avs::tp_check_recv() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_delete() { avs::tp_delete() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_keepalive_err() { avs::tp_keepalive_err() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_keepalive_off() { avs::tp_keepalive_off() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_keepalive_on() { avs::tp_keepalive_on() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_new() { avs::tp_new() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_polling() { avs::tp_polling() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_read_on() { avs::tp_read_on() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_read_on_direct() { avs::tp_read_on_direct() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_recv_diag() { avs::tp_recv_diag() }
#[unsafe(no_mangle)]
pub extern "C" fn avs_tp_renewal() { avs::tp_renewal() }

#[unsafe(no_mangle)]
pub static avs_imports: [ImportDef; 112] = [
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_avs_boot\0".as_ptr() as *const c_char, func: Some(avs_io_avs_boot), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_avs_shutdown\0".as_ptr() as *const c_char, func: Some(avs_io_shutdown), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_begin\0".as_ptr() as *const c_char, func: Some(avs_io_begin), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_end\0".as_ptr() as *const c_char, func: Some(avs_io_end), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_update\0".as_ptr() as *const c_char, func: Some(avs_io_update), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_begin_get_status\0".as_ptr() as *const c_char, func: Some(avs_io_begin_get_status), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_end_get_status\0".as_ptr() as *const c_char, func: Some(avs_io_end_get_status), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_get_control_status_buffer\0".as_ptr() as *const c_char, func: Some(avs_io_get_control_status_buffer), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_update_control_status_buffer\0".as_ptr() as *const c_char, func: Some(avs_io_update_control_buffer), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_is_active2\0".as_ptr() as *const c_char, func: Some(avs_io_is_active2), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_current_coinstock\0".as_ptr() as *const c_char, func: Some(avs_io_coinstock), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_consume_coinstock\0".as_ptr() as *const c_char, func: Some(avs_io_consume), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_req_secplug_check\0".as_ptr() as *const c_char, func: Some(avs_io_secplug_check), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_req_secplug_check_isfinished\0".as_ptr() as *const c_char, func: Some(avs_io_secplug_check_fin), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_req_secplug_missing_check\0".as_ptr() as *const c_char, func: Some(avs_io_secplug_missing), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_req_secplug_missing_check_isfinished\0".as_ptr() as *const c_char, func: Some(avs_io_secplug_missing_fin), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_icca_cardunit_init\0".as_ptr() as *const c_char, func: Some(avs_io_cardunit_init), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_icca_cardunit_init_isfinished\0".as_ptr() as *const c_char, func: Some(avs_io_cardunit_init_fin), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_icca_req_uid\0".as_ptr() as *const c_char, func: Some(avs_io_req_uid), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_icca_req_uid_isfinished\0".as_ptr() as *const c_char, func: Some(card_icca_req_uid_fin), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_icca_get_uid\0".as_ptr() as *const c_char, func: Some(card_icca_get_uid), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_get_firmware_update_device_index\0".as_ptr() as *const c_char, func: Some(avs_io_fw_dev_index), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_get_watchdog_status\0".as_ptr() as *const c_char, func: Some(avs_io_watchdog), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_go_firmware_update\0".as_ptr() as *const c_char, func: Some(avs_io_go_fw_update), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_control_lamp_bright\0".as_ptr() as *const c_char, func: Some(avs_io_lamp_bright), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_control_lamp_mode\0".as_ptr() as *const c_char, func: Some(avs_io_lamp_mode), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_control_coin_blocker_on\0".as_ptr() as *const c_char, func: Some(avs_io_coin_blocker_on), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_control_coin_blocker_off\0".as_ptr() as *const c_char, func: Some(avs_io_coin_blocker_off), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_lock_coincounter\0".as_ptr() as *const c_char, func: Some(avs_io_lock_counter), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_unlock_coincounter\0".as_ptr() as *const c_char, func: Some(avs_io_unlock_counter), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_get_systemid\0".as_ptr() as *const c_char, func: Some(avs_io_systemid), nargs: 0 },
    ImportDef { dll: b"libacio.dll\0".as_ptr() as *const c_char, name: b"ac_io_pjei_get_softwareid\0".as_ptr() as *const c_char, func: Some(avs_io_softwareid), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_new\0".as_ptr() as *const c_char, func: Some(avs_tp_new), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_delete\0".as_ptr() as *const c_char, func: Some(avs_tp_delete), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_polling\0".as_ptr() as *const c_char, func: Some(avs_tp_polling), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_read_on\0".as_ptr() as *const c_char, func: Some(avs_tp_read_on), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_read_on_direct\0".as_ptr() as *const c_char, func: Some(avs_tp_read_on_direct), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_check_wait_receive\0".as_ptr() as *const c_char, func: Some(avs_tp_check_recv), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_send_check_diag\0".as_ptr() as *const c_char, func: Some(avs_tp_check_diag), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_receive_check_diag\0".as_ptr() as *const c_char, func: Some(avs_tp_recv_diag), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_set_keepalive_mode_on\0".as_ptr() as *const c_char, func: Some(avs_tp_keepalive_on), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_set_keepalive_mode_off\0".as_ptr() as *const c_char, func: Some(avs_tp_keepalive_off), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_get_keepalive_error\0".as_ptr() as *const c_char, func: Some(avs_tp_keepalive_err), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_caribrate_set\0".as_ptr() as *const c_char, func: Some(avs_tp_calibrate), nargs: 0 },
    ImportDef { dll: b"libtouchpanel.dll\0".as_ptr() as *const c_char, name: b"ac_touchpanel_renewal\0".as_ptr() as *const c_char, func: Some(avs_tp_renewal), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_is_active\0".as_ptr() as *const c_char, func: Some(avs_bms_is_active), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_init_error\0".as_ptr() as *const c_char, func: Some(avs_bms_init_error), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_get_last_error\0".as_ptr() as *const c_char, func: Some(avs_bms_get_last_error), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_init\0".as_ptr() as *const c_char, func: Some(avs_bms_init), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_init_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_init_wait), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_time_get_clock_blocking\0".as_ptr() as *const c_char, func: Some(avs_bms_time_clock), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_eventlog_request_init\0".as_ptr() as *const c_char, func: Some(avs_bms_eventlog_init), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_eventlog_request_testmode\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_eventlog_request_otdemo\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_eventlog_request_transition\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_eventlog_request_game_start\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_eventlog_request_game_end\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_eventlog_request_eventdata\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_credit_update_option_blocking\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_credit_reset_blocking\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_credit_coin_throw_blocking\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_credit_get_status_blocking\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_credit_confirm_blocking\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_credit_consume_blocking\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_credit_consume_expired\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_credit_service_blocking\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_inquire\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_inquire_wait\0".as_ptr() as *const c_char, func: Some(card_bms_inquire_wait), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_cardactivate\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_cardactivate_wait\0".as_ptr() as *const c_char, func: Some(card_bms_wait_register), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_bindcard\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_bindcard_wait\0".as_ptr() as *const c_char, func: Some(card_bms_wait_register), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_bindmodel\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_bindmodel_wait\0".as_ptr() as *const c_char, func: Some(card_bms_wait_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_playerlogin\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_playerlogin_wait\0".as_ptr() as *const c_char, func: Some(card_bms_wait_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_playerlogout\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_cardmng_playerlogout_wait\0".as_ptr() as *const c_char, func: Some(card_bms_wait_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_playerdata_load\0".as_ptr() as *const c_char, func: Some(card_bms_load), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_playerdata_load_wait\0".as_ptr() as *const c_char, func: Some(card_bms_data_wait), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_playerdata_save\0".as_ptr() as *const c_char, func: Some(card_bms_save), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_playerdata_save_wait\0".as_ptr() as *const c_char, func: Some(card_bms_data_wait), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_ranking_get\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_ranking_get_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_matching_query\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_matching_query_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_matching_request\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_matching_request_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_matching_reset_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_get_server_message\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_get_server_message_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_property_get\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_property_get_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_tcp_initialize\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_tcp_server_accept\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_tcp_server_listen\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_tcp_server_close_dstsocket_all\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_tcp_sendto\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_tcp_recvfrom\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_tcp_client_connect_request\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_tcp_client_connect_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_net_tcp_client_disconnect\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_keepalive_test_request\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_keepalive_test_request_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_ea3_license_agree\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_ea3_license_agree_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_ea3_get_status\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_ea3_get_status_wait\0".as_ptr() as *const c_char, func: Some(avs_bms_ea3_status_wait), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_ea3_get_url_eapass\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_ea3_get_url_konaminetdx\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: b"libbms.dll\0".as_ptr() as *const c_char, name: b"bms_ea3_get_eapass_valid\0".as_ptr() as *const c_char, func: Some(avs_bms_ok), nargs: 0 },
    ImportDef { dll: core::ptr::null(), name: core::ptr::null(), func: None, nargs: 0 },
];

#[unsafe(no_mangle)]
pub extern "C" fn oto_default_game_dir(out: *const std::ffi::c_char, cap: usize) -> i32 {
    match sandbox::prepared_dir() {
        Some(dir) => abi::write_cstr(out as *mut std::ffi::c_char, cap, &dir.to_string_lossy()),
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn movie_open(path: *const std::ffi::c_char, w: i32, h: i32, fps: i32) -> i32 {
    movie::movie_open(&abi::host_cstr(path), w, h, fps)
}

#[unsafe(no_mangle)]
pub extern "C" fn movie_close() { movie::movie_close() }

#[unsafe(no_mangle)]
pub extern "C" fn movie_active() -> i32 { movie::movie_active() }

#[unsafe(no_mangle)]
pub extern "C" fn movie_finished() -> i32 { movie::movie_finished() }

#[unsafe(no_mangle)]
pub extern "C" fn movie_wmv3_available() -> i32 { movie::movie_wmv3_available() }

#[unsafe(no_mangle)]
pub extern "C" fn movie_position() -> f64 { movie::movie_position() }

#[unsafe(no_mangle)]
pub extern "C" fn movie_frame(dst: u32, dst_w: i32, dst_h: i32) -> i32 {
    movie::movie_frame(dst, dst_w, dst_h)
}

// --- win32_misc ---------------------------------------------------------#[unsafe(no_mangle)]
pub extern "C" fn g_CreateFontA() { win32_misc::g_create_font_a() }
#[unsafe(no_mangle)]
pub extern "C" fn g_DeleteObject() { win32_misc::g_delete_object() }
#[unsafe(no_mangle)]
pub extern "C" fn g_SelectObject() { win32_misc::g_select_object() }
#[unsafe(no_mangle)]
pub extern "C" fn g_GetGlyphOutlineA() { win32_misc::g_get_glyph_outline_a() }
#[unsafe(no_mangle)]
pub extern "C" fn g_GetTextMetricsA() { win32_misc::g_get_text_metrics_a() }
#[unsafe(no_mangle)]
pub extern "C" fn g_GetCharABCWidthsA() { win32_misc::g_get_char_abc_widths_a() }
#[unsafe(no_mangle)]
pub extern "C" fn g_AddFontMemResourceEx() { win32_misc::g_add_font_mem_resource_ex() }
#[unsafe(no_mangle)]
pub extern "C" fn o_CoCreateInstance() { win32_misc::o_co_create_instance() }
#[unsafe(no_mangle)]
pub extern "C" fn o_CoTaskMemAlloc() { win32_misc::o_co_task_mem_alloc() }
#[unsafe(no_mangle)]
pub extern "C" fn w_timeGetTime() { win32_misc::w_time_get_time() }
#[unsafe(no_mangle)]
pub extern "C" fn win_capture(argv: *const *const std::ffi::c_char, buf: *mut std::ffi::c_char, cap: usize) -> i32 {
    let args = abi::read_c_argv(argv);
    let bytes = win32_misc::capture(&args);
    abi::write_cstr(buf, cap, &String::from_utf8_lossy(&bytes));
    bytes.len() as i32
}
#[unsafe(no_mangle)]
pub extern "C" fn win_sjis_to_utf8(src: *const std::ffi::c_char, dst: *mut std::ffi::c_char, cap: usize) -> *const std::ffi::c_char {
    let text = win32_misc::sjis_to_utf8(abi::host_cstr(src));
    abi::write_cstr(dst, cap, &text);
    dst
}
#[unsafe(no_mangle)]
pub extern "C" fn o_CoTaskMemFree() {}
#[unsafe(no_mangle)]
pub extern "C" fn o_CoFreeUnusedLibraries() {}
#[unsafe(no_mangle)]
pub extern "C" fn o_CoUninitialize() {}
#[unsafe(no_mangle)]
pub extern "C" fn o_SysFreeString() {}
#[unsafe(no_mangle)]
pub extern "C" fn misc_stub() { abi::ret32(0) }
#[unsafe(no_mangle)]
pub extern "C" fn o_CoInitialize() { abi::ret32(0) }
#[unsafe(no_mangle)]
pub extern "C" fn o_SysAllocString() { abi::ret32(0) }
#[unsafe(no_mangle)]
pub extern "C" fn w_timeKillEvent() { abi::ret32(0) }
#[unsafe(no_mangle)]
pub extern "C" fn w_timeBeginPeriod() { abi::ret32(0) }
#[unsafe(no_mangle)]
pub extern "C" fn w_timeEndPeriod() { abi::ret32(0) }
#[unsafe(no_mangle)]
pub extern "C" fn stub_one() { abi::ret32(1) }
#[unsafe(no_mangle)]
pub extern "C" fn w_timeSetEvent() { abi::ret32(1) }
#[unsafe(no_mangle)]
pub extern "C" fn stub_c100() { abi::ret32(0xc100) }

#[unsafe(no_mangle)]
pub static gdi32_imports: [ImportDef; 8] = [
    ImportDef { dll: b"gdi32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"CreateFontA\0".as_ptr() as *const std::ffi::c_char, func: Some(g_CreateFontA), nargs: 14 },
    ImportDef { dll: b"gdi32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"DeleteObject\0".as_ptr() as *const std::ffi::c_char, func: Some(g_DeleteObject), nargs: 1 },
    ImportDef { dll: b"gdi32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"GetGlyphOutlineA\0".as_ptr() as *const std::ffi::c_char, func: Some(g_GetGlyphOutlineA), nargs: 7 },
    ImportDef { dll: b"gdi32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"GetTextMetricsA\0".as_ptr() as *const std::ffi::c_char, func: Some(g_GetTextMetricsA), nargs: 2 },
    ImportDef { dll: b"gdi32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"GetCharABCWidthsA\0".as_ptr() as *const std::ffi::c_char, func: Some(g_GetCharABCWidthsA), nargs: 4 },
    ImportDef { dll: b"gdi32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"AddFontMemResourceEx\0".as_ptr() as *const std::ffi::c_char, func: Some(g_AddFontMemResourceEx), nargs: 4 },
    ImportDef { dll: b"gdi32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"SelectObject\0".as_ptr() as *const std::ffi::c_char, func: Some(g_SelectObject), nargs: 2 },
    ImportDef { dll: core::ptr::null(), name: core::ptr::null(), func: None, nargs: 0 },
];

#[unsafe(no_mangle)]
pub static ole_imports: [ImportDef; 10] = [
    ImportDef { dll: b"ole32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"CoTaskMemFree\0".as_ptr() as *const std::ffi::c_char, func: Some(o_CoTaskMemFree), nargs: 1 },
    ImportDef { dll: b"ole32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"CoCreateInstance\0".as_ptr() as *const std::ffi::c_char, func: Some(o_CoCreateInstance), nargs: 5 },
    ImportDef { dll: b"ole32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"CoInitialize\0".as_ptr() as *const std::ffi::c_char, func: Some(o_CoInitialize), nargs: 1 },
    ImportDef { dll: b"ole32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"CoFreeUnusedLibraries\0".as_ptr() as *const std::ffi::c_char, func: Some(o_CoFreeUnusedLibraries), nargs: 0 },
    ImportDef { dll: b"ole32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"CoTaskMemAlloc\0".as_ptr() as *const std::ffi::c_char, func: Some(o_CoTaskMemAlloc), nargs: 1 },
    ImportDef { dll: b"ole32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"CoUninitialize\0".as_ptr() as *const std::ffi::c_char, func: Some(o_CoUninitialize), nargs: 0 },
    ImportDef { dll: b"oleaut32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"ordinal:2\0".as_ptr() as *const std::ffi::c_char, func: Some(o_SysAllocString), nargs: 1 },
    ImportDef { dll: b"oleaut32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"ordinal:6\0".as_ptr() as *const std::ffi::c_char, func: Some(o_SysFreeString), nargs: 1 },
    ImportDef { dll: b"shlwapi.dll\0".as_ptr() as *const std::ffi::c_char, name: b"PathRelativePathToA\0".as_ptr() as *const std::ffi::c_char, func: Some(misc_stub), nargs: 6 },
    ImportDef { dll: core::ptr::null(), name: core::ptr::null(), func: None, nargs: 0 },
];

#[unsafe(no_mangle)]
pub static winmm_imports: [ImportDef; 6] = [
    ImportDef { dll: b"winmm.dll\0".as_ptr() as *const std::ffi::c_char, name: b"timeKillEvent\0".as_ptr() as *const std::ffi::c_char, func: Some(w_timeKillEvent), nargs: 1 },
    ImportDef { dll: b"winmm.dll\0".as_ptr() as *const std::ffi::c_char, name: b"timeSetEvent\0".as_ptr() as *const std::ffi::c_char, func: Some(w_timeSetEvent), nargs: 5 },
    ImportDef { dll: b"winmm.dll\0".as_ptr() as *const std::ffi::c_char, name: b"timeBeginPeriod\0".as_ptr() as *const std::ffi::c_char, func: Some(w_timeBeginPeriod), nargs: 1 },
    ImportDef { dll: b"winmm.dll\0".as_ptr() as *const std::ffi::c_char, name: b"timeGetTime\0".as_ptr() as *const std::ffi::c_char, func: Some(w_timeGetTime), nargs: 0 },
    ImportDef { dll: b"winmm.dll\0".as_ptr() as *const std::ffi::c_char, name: b"timeEndPeriod\0".as_ptr() as *const std::ffi::c_char, func: Some(w_timeEndPeriod), nargs: 1 },
    ImportDef { dll: core::ptr::null(), name: core::ptr::null(), func: None, nargs: 0 },
];

#[unsafe(no_mangle)]
pub static imm32_imports: [ImportDef; 2] = [
    ImportDef { dll: b"imm32.dll\0".as_ptr() as *const std::ffi::c_char, name: b"ImmDisableIME\0".as_ptr() as *const std::ffi::c_char, func: Some(misc_stub), nargs: 1 },
    ImportDef { dll: core::ptr::null(), name: core::ptr::null(), func: None, nargs: 0 },
];

#[unsafe(no_mangle)]
pub extern "C" fn x86_patch_call(addr: u32) -> i32 { patches::x86_patch_call(addr) }

#[unsafe(no_mangle)]
pub extern "C" fn oto_model_stub() { patches::model_stub() }

#[unsafe(no_mangle)]
pub extern "C" fn main(argc: i32, argv: *const *const std::ffi::c_char) -> i32 {
    game_main::run(argc, argv)
}

#[unsafe(no_mangle)]
pub extern "C" fn dsound_shutdown() { dsound::shutdown() }

#[unsafe(no_mangle)]
pub extern "C" fn DirectSoundCreate8() { dsound::direct_sound_create8() }

#[unsafe(no_mangle)]
pub static dsound_imports: [ImportDef; 2] = [
    ImportDef { dll: b"dsound.dll\0".as_ptr() as *const std::ffi::c_char, name: b"ordinal:11\0".as_ptr() as *const std::ffi::c_char, func: Some(DirectSoundCreate8), nargs: 3 },
    ImportDef { dll: core::ptr::null(), name: core::ptr::null(), func: None, nargs: 0 },
];

#[unsafe(no_mangle)]
pub extern "C" fn dshow_create_filter_graph(rclsid: u32, riid: u32, ppv: u32) -> i32 {
    dshow::create_filter_graph(rclsid, riid, ppv)
}

#[unsafe(no_mangle)]
pub extern "C" fn dshow_movie_tick() { dshow::movie_tick() }

#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn texture_create(w: u32, h: u32, levels: u32, usage: u32, format: u32, pool: u32) -> u32 {
    d3d9_objects::texture_create(w, h, levels, usage, format, pool)
}
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn texture_upload(obj: u32, data: *const u8, size: u32, fmt: i32) {
    if data.is_null() { return; }
    d3d9_objects::texture_upload(obj, abi::host_slice(data, size as usize), fmt)
}
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn buffer_create(size: u32, usage: u32, fvf: u32, is_index: i32) -> u32 {
    d3d9_objects::buffer_create(size, usage, fvf, is_index)
}
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn buffer_data(obj: u32, size: *mut u32, is_index: *mut i32, format: *mut u32) -> *const u8 {
    match d3d9_objects::buffer_data(obj) {
        Some((addr, sz, idx, fmt)) => {
            abi::write_u32(size, sz);
            abi::write_i32(is_index, idx);
            abi::write_u32(format, fmt);
            abi::guest_ptr(addr)
        }
        None => core::ptr::null(),
    }
}
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn surface_create(w: u32, h: u32, format: u32, renderable: i32) -> u32 {
    d3d9_objects::surface_create(w, h, format, renderable)
}
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn surface_pixels(s: u32) -> u32 { d3d9_objects::surface_pixels(s) }
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn surface_width(s: u32) -> i32 { d3d9_objects::surface_width(s) }
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn surface_height(s: u32) -> i32 { d3d9_objects::surface_height(s) }
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn surface_copy(dst: u32, src: u32) -> i32 { d3d9_objects::surface_copy(dst, src) }
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn surface_alias_backbuffer(s: u32) { d3d9_objects::surface_alias_backbuffer(s) }
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn shader_create(code: u32, pixel: i32) -> u32 { d3d9_objects::shader_create(code, pixel) }
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn texture_data_of(obj: u32) -> u32 { d3d9_objects::texture_data_of(obj) }
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn texture_width(obj: u32) -> u32 { d3d9_objects::texture_width(obj) }
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn texture_height(obj: u32) -> u32 { d3d9_objects::texture_height(obj) }
#[cfg(feature = "d3d9-objects")]
#[unsafe(no_mangle)]
pub extern "C" fn texture_argb(obj: u32, w: *mut u32, h: *mut u32) -> *const u32 {
    match crate::d3d9_objects::texture_argb(obj) {
        Some((addr, width, height)) => {
            abi::write_u32(w, width);
            abi::write_u32(h, height);
            abi::guest_ptr(addr) as *const u32
        }
        None => core::ptr::null(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn xmodel_parse(data: *const u8, size: u32, is_player: i32) -> i32 {
    if data.is_null() { return -1; }
    xmodel::parse(abi::host_slice(data, size as usize), size, is_player)
}
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_model() -> i32 { xmodel::model() }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_global(local: i32) -> i32 { xmodel::mesh_global(local) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_frame_count() -> i32 { xmodel::frame_count() }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_frame_name(i: i32) -> *const std::ffi::c_char { xmodel::frame_name(i) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_frame_parent(i: i32) -> i32 { xmodel::frame_parent(i) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_frame_matrix(i: i32) -> *const f32 { xmodel::frame_matrix(i) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_frame_mesh(i: i32) -> i32 { xmodel::frame_mesh(i) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_count() -> i32 { xmodel::mesh_count() }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_name(m: i32) -> *const std::ffi::c_char { xmodel::mesh_name(m) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_nverts(m: i32) -> i32 { xmodel::mesh_nverts(m) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_nfaces(m: i32) -> i32 { xmodel::mesh_nfaces(m) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_nmats(m: i32) -> i32 { xmodel::mesh_nmats(m) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_pos(m: i32) -> *const f32 { xmodel::mesh_pos(m) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_norm(m: i32) -> *const f32 { xmodel::mesh_norm(m) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_uv(m: i32) -> *const f32 { xmodel::mesh_uv(m) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_idx(m: i32) -> *const u32 { xmodel::mesh_idx(m) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_facemat(m: i32) -> *const u32 { xmodel::mesh_facemat(m) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_mesh_matcolor(m: i32, mat: i32) -> *const f32 { xmodel::mesh_matcolor(m, mat) }
#[unsafe(no_mangle)]
pub extern "C" fn xmodel_dump() {}

/* ------------------------------------------------------- FreeType backend */
fn font_lock() -> std::sync::MutexGuard<'static, ()> {
    font::LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[unsafe(no_mangle)]
pub extern "C" fn font_init() { let _g = font_lock(); font::init() }
#[unsafe(no_mangle)]
pub extern "C" fn font_shutdown() { let _g = font_lock(); font::shutdown() }
#[unsafe(no_mangle)]
pub extern "C" fn font_available() -> i32 { let _g = font_lock(); font::available() }
#[unsafe(no_mangle)]
pub extern "C" fn font_add_memory(data: *const u8, size: u64) -> i32 {
    let _g = font_lock();
    if data.is_null() { return 0; }
    font::add_memory(abi::host_slice(data, size as usize))
}
#[unsafe(no_mangle)]
pub extern "C" fn font_create(height: i32, face: *const std::ffi::c_char) -> u32 {
    let _g = font_lock();
    let name = if face.is_null() { String::new() }
        else { unsafe { std::ffi::CStr::from_ptr(face) }.to_string_lossy().into_owned() };
    font::create(height, &name)
}
#[unsafe(no_mangle)]
pub extern "C" fn font_select(handle: u32) { let _g = font_lock(); font::select(handle) }
#[unsafe(no_mangle)]
pub extern "C" fn font_destroy(handle: u32) { let _g = font_lock(); font::destroy(handle) }
#[unsafe(no_mangle)]
pub extern "C" fn font_text_metrics(handle: u32, tm: u32) -> i32 { let _g = font_lock(); font::text_metrics(handle, tm) }
#[unsafe(no_mangle)]
pub extern "C" fn font_abc_widths(handle: u32, first: u32, last: u32, abc: u32) -> i32 {
    let _g = font_lock();
    font::abc_widths(handle, first, last, abc)
}
#[unsafe(no_mangle)]
pub extern "C" fn font_glyph_outline(handle: u32, ch: u32, format: u32, gm: u32,
                                     cb: u32, buf: u32, size: *mut u32) -> i32 {
    let _g = font_lock();
    let mut out = 0u32;
    let result = font::glyph_outline(handle, ch, format, gm, cb, buf, &mut out);
    abi::write_u32(size, out);
    result
}
#[unsafe(no_mangle)]
pub extern "C" fn font_glyph_bitmap(handle: u32, ch: u32, format: u32, gm: u32,
                                    cb: u32, buf: u32, size: *mut u32) -> i32 {
    let _g = font_lock();
    let mut out = 0u32;
    let result = font::glyph_bitmap(handle, ch, format, gm, cb, buf, &mut out);
    abi::write_u32(size, out);
    result
}
#[unsafe(no_mangle)]
pub extern "C" fn font_dump() {}

/* -------------------------------------------------------------- kernel32 */
#[unsafe(no_mangle)]
pub extern "C" fn win_game_dir() -> *const std::ffi::c_char { kernel32::game_dir_ptr() }
#[unsafe(no_mangle)]
pub extern "C" fn win_set_game_dir(path: *const std::ffi::c_char) {
    if path.is_null() { return; }
    kernel32::set_game_dir_c(abi::host_cstr(path));
}

#[unsafe(no_mangle)]
pub extern "C" fn win_host_path(path: *const std::ffi::c_char) -> *mut std::ffi::c_char {
    if path.is_null() { return std::ptr::null_mut(); }
    let translated = kernel32::host_path(abi::host_cstr(path)).unwrap_or_default();
    let Ok(text) = std::ffi::CString::new(translated) else {
        return std::ptr::null_mut();
    };
    abi::strdup_c(&text)
}

/* -------------------------------------------------------------- D3D9 façade */
#[unsafe(no_mangle)]
pub extern "C" fn emu_alloc(size: u32) -> u32 { crate::d3d9::emu_alloc(size) }
#[unsafe(no_mangle)]
pub extern "C" fn com_create_named(name: *const std::ffi::c_char, methods: *const crate::abi::Method,
                                   count: i32, extra: u32) -> u32 {
    let name = if name.is_null() { "COM" } else { abi::host_cstr(name) };
    crate::d3d9::com_create_named(name, methods, count, extra)
}
#[unsafe(no_mangle)]
pub extern "C" fn com_create(methods: *const crate::abi::Method, count: i32, extra: u32) -> u32 {
    crate::d3d9::com_create(methods, count, extra)
}
#[unsafe(no_mangle)]
pub extern "C" fn com_create_unused(methods: *const crate::abi::Method, count: i32, extra: u32) -> u32 {
    crate::d3d9::com_create_unused(methods, count, extra)
}
#[unsafe(no_mangle)]
pub extern "C" fn com_vtable(obj: u32) -> u32 { crate::d3d9::com_vtable(obj) }
#[unsafe(no_mangle)]
pub extern "C" fn com_refcount(obj: u32) -> u32 { crate::d3d9::com_refcount(obj) }
#[unsafe(no_mangle)]
pub extern "C" fn com_method_name(thunk: u32) -> *const std::ffi::c_char {
    thread_local! {
        static BUF: std::cell::RefCell<[u8; 96]> = const { std::cell::RefCell::new([0; 96]) };
    }
    let Some(name) = crate::d3d9::com_method_name(thunk) else { return std::ptr::null(); };
    BUF.with(|buf| {
        let mut buf = buf.borrow_mut();
        let bytes = name.as_bytes();
        let n = bytes.len().min(95);
        buf[..n].copy_from_slice(&bytes[..n]);
        buf[n] = 0;
        buf.as_ptr() as *const std::ffi::c_char
    })
}

/* ------------------------------------------------------------ platform/SDL */
#[unsafe(no_mangle)]
pub extern "C" fn platform_init() -> i32 { crate::platform_sdl::init() }
#[unsafe(no_mangle)]
pub extern "C" fn platform_shutdown() { crate::platform_sdl::shutdown() }
#[unsafe(no_mangle)]
pub extern "C" fn platform_set_size(w: i32, h: i32) { crate::platform_sdl::set_size(w, h) }
#[unsafe(no_mangle)]
pub extern "C" fn platform_clear(flags: u32, color: u32) { crate::platform_sdl::clear(flags, color) }
#[unsafe(no_mangle)]
pub extern "C" fn platform_present() { crate::platform_sdl::present() }
#[unsafe(no_mangle)]
pub extern "C" fn platform_wait() { crate::platform_sdl::wait() }
#[unsafe(no_mangle)]
pub extern "C" fn platform_audio_open(rate: i32, channels: i32) -> i32 { crate::platform_sdl::audio_open(rate, channels) }
#[unsafe(no_mangle)]
pub extern "C" fn platform_audio_write(data: *const u8, len: i32) {
    if data.is_null() || len <= 0 { return; }
    crate::platform_sdl::audio_write(abi::host_slice(data, len as usize));
}
#[unsafe(no_mangle)]
pub extern "C" fn platform_audio_close() { crate::platform_sdl::audio_close() }
#[unsafe(no_mangle)]
pub extern "C" fn platform_read_pad(out: *mut abi::PadState) {
    if out.is_null() { return; }
    crate::platform_sdl::read_pad(unsafe { &mut *out });
}
#[unsafe(no_mangle)]
pub extern "C" fn platform_read_touch(out: *mut abi::TouchState) {
    if out.is_null() { return; }
    crate::platform_sdl::read_touch(unsafe { &mut *out });
}

#[unsafe(no_mangle)]
pub extern "C" fn platform_viewport(_x: i32, _y: i32, _w: i32, _h: i32) {}
#[unsafe(no_mangle)]
pub extern "C" fn platform_transform(_state: u32, _matrix: *const std::ffi::c_void) {}
#[unsafe(no_mangle)]
pub extern "C" fn platform_state(_state: u32, _value: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn platform_sampler(_stage: u32, _ty: u32, _value: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn platform_texture(_stage: u32, _tex: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn platform_stream(_stream: u32, _vb: u32, _offset: u32, _stride: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn platform_indices(_ib: u32, _base: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn platform_pixel_shader(_ps: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn platform_draw(_prim: u32, _base: u32, _min: u32, _num: u32,
                                _start: u32, _indexed: i32, _count: u32) {}
#[unsafe(no_mangle)]
pub extern "C" fn platform_draw_up(_prim: u32, _count: u32, _data: u32,
                                   _stride: u32, _fvf: u32) {}

/* ---------------------------------------------------------------- render
 * Software rasteriser (translated from `src/legacy_c/render.c`).  The safe
 * logic lives in `render.rs`; this is only the C ABI forwarding layer.
 */
fn render_guest_addr(p: *const std::ffi::c_void) -> u32 {
    if p.is_null() { 0 } else { abi::guest_addr(p as *const u8) }
}

#[unsafe(no_mangle)]
pub extern "C" fn render_width() -> i32 { crate::render::width() }
#[unsafe(no_mangle)]
pub extern "C" fn render_height() -> i32 { crate::render::height() }
#[unsafe(no_mangle)]
pub extern "C" fn render_init(w: i32, h: i32) { crate::render::init(w, h) }
#[unsafe(no_mangle)]
pub extern "C" fn render_framebuffer(w: *mut i32, h: *mut i32) -> *const u8 {
    let (rw, rh, guest) = crate::render::framebuffer_info();
    abi::write_i32(w, rw);
    abi::write_i32(h, rh);
    if guest == 0 { core::ptr::null() } else { abi::guest_ptr(guest) }
}
#[unsafe(no_mangle)]
pub extern "C" fn render_framebuffer_guest() -> u32 { crate::render::framebuffer_guest() }
#[unsafe(no_mangle)]
pub extern "C" fn render_set_target(guest: u32, w: i32, h: i32) { crate::render::set_target(guest, w, h) }
#[unsafe(no_mangle)]
pub extern "C" fn render_dump_fb(path: *const c_char) {
    if path.is_null() { return; }
    crate::render::dump_fb(&abi::host_cstr(path));
}
#[unsafe(no_mangle)]
pub extern "C" fn render_set_texture_stage_state(stage: u32, ty: u32, value: u32) {
    crate::render::set_texture_stage_state(stage, ty, value)
}
#[unsafe(no_mangle)]
pub extern "C" fn render_has_view() -> i32 { crate::render::has_view() }
#[unsafe(no_mangle)]
pub extern "C" fn render_draw_ship(world: *const f32) {
    crate::render::draw_ship(render_guest_addr(world as *const std::ffi::c_void))
}
#[unsafe(no_mangle)]
pub extern "C" fn render_set_effect_light(which: *const c_char, m: *const f32) {
    if which.is_null() { return; }
    crate::render::set_effect_light(&abi::host_cstr(which), render_guest_addr(m as *const std::ffi::c_void))
}
#[unsafe(no_mangle)]
pub extern "C" fn render_draw_model(world: *const f32, mesh: i32) {
    crate::render::draw_model(render_guest_addr(world as *const std::ffi::c_void), mesh)
}
#[unsafe(no_mangle)]
pub extern "C" fn render_present() { crate::render::present() }
#[unsafe(no_mangle)]
pub extern "C" fn render_clear(count: i32, rects: u32, flags: u32, color: u32) {
    crate::render::clear(count, rects, flags, color)
}
#[unsafe(no_mangle)]
pub extern "C" fn render_set_viewport(x: i32, y: i32, w: i32, h: i32) {
    crate::render::set_viewport(x, y, w, h)
}
#[unsafe(no_mangle)]
pub extern "C" fn render_set_transform(state: u32, matrix: *const std::ffi::c_void) {
    crate::render::set_transform(state, render_guest_addr(matrix))
}
#[unsafe(no_mangle)]
pub extern "C" fn render_get_transform(state: u32, out: *mut std::ffi::c_void) -> i32 {
    crate::render::get_transform(state, render_guest_addr(out as *const std::ffi::c_void))
}
#[unsafe(no_mangle)]
pub extern "C" fn render_set_effect_matrix(matrix: *const std::ffi::c_void) {
    crate::render::set_effect_matrix(render_guest_addr(matrix))
}
#[unsafe(no_mangle)]
pub extern "C" fn render_set_state(state: u32, value: u32) { crate::render::set_state(state, value) }
#[unsafe(no_mangle)]
pub extern "C" fn render_set_sampler(stage: u32, ty: u32, value: u32) {
    crate::render::set_sampler(stage, ty, value)
}
#[unsafe(no_mangle)]
pub extern "C" fn render_set_texture(stage: u32, tex: u32) { crate::render::set_texture(stage, tex) }
#[unsafe(no_mangle)]
pub extern "C" fn render_set_stream(stream: u32, vb: u32, offset: u32, stride: u32) {
    crate::render::set_stream(stream, vb, offset, stride)
}
#[unsafe(no_mangle)]
pub extern "C" fn render_set_fvf(fvf: u32) { crate::render::set_fvf(fvf) }
#[unsafe(no_mangle)]
pub extern "C" fn render_set_indices(ib: u32, base: u32) { crate::render::set_indices(ib, base) }
#[unsafe(no_mangle)]
pub extern "C" fn render_set_pixel_shader(ps: u32) { crate::render::set_pixel_shader(ps) }
#[unsafe(no_mangle)]
pub extern "C" fn render_draw(prim: u32, base_vertex: u32, min_index: u32,
                              num_vertices: u32, start_index: u32,
                              indexed: i32, prim_count: u32) {
    crate::render::draw(prim, base_vertex, min_index, num_vertices, start_index, indexed, prim_count)
}
#[unsafe(no_mangle)]
pub extern "C" fn render_draw_up(prim: u32, count: u32, data: u32, stride: u32, fvf: u32) {
    crate::render::draw_up(prim, count, data, stride, fvf)
}
#[unsafe(no_mangle)]
pub extern "C" fn render_presents() -> u32 { crate::render::presents() }

/* ---------------------------------------------------------- entry helpers */
#[unsafe(no_mangle)]
pub extern "C" fn oto_find_game_dir(out: *mut std::ffi::c_char, cap: usize) -> i32 {
    crate::entry_helpers::find_game_dir(out, cap)
}
#[unsafe(no_mangle)]
pub extern "C" fn x86_tls_set(idx: u32, value: u32) { crate::entry_helpers::tls_set(idx, value) }
#[unsafe(no_mangle)]
pub extern "C" fn x86_tls_get(idx: u32) -> u32 { crate::entry_helpers::tls_get(idx) }
#[unsafe(no_mangle)]
pub extern "C" fn win_tick(out: *mut u32) { crate::entry_helpers::tick(out) }
#[unsafe(no_mangle)]
pub extern "C" fn win_hinstance() -> u32 { crate::entry_helpers::hinstance() }
