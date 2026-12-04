//! Rust half of the Otomedius recompilation.
//!
//! The end state is 100 % Rust.  Today the generated game functions are still
//! C (`recomp/gen/rc_*.c`), so this crate exposes a small C ABI and the native
//! C code keeps compiling untouched.  `abi.rs` is the only unsafe boundary.
//!
//! Modules are ported one at a time; a module is "done" when its C counterpart
//! is deleted from the build and `tests/smoke.py` still passes.

#![deny(unsafe_op_in_unsafe_fn)]

mod abi;
mod avs;
mod card;
mod config;
mod exports;
mod game_main;
mod imports;
mod memory;
mod movie;
mod patches;
mod sandbox;
mod user32;
mod win32_misc;
