//! C ABI surface of the Rust port.
//!
//! This is a thin forwarding layer: no game logic lives here.  It is separate
//! from the safe modules so those modules can declare `#![forbid(unsafe_code)]`.
//! `#[unsafe(no_mangle)]` is the Rust 2024 spelling, accepted by current rustc
//! in edition 2021 as well; it exports the exact symbol names the remaining C
//! callers (`native/avs.c`, `native/patches.c`) expect.

use crate::card;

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
