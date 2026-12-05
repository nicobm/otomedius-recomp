//! Rust half of the Otomedius recompilation.
//!
//! The end state is 100 % Rust.  Today the generated game functions are still
//! C (`recomp/gen/rc_*.c`), so this crate exposes a small C ABI and the native
//! C code keeps compiling untouched.  `abi.rs` is the only unsafe boundary.
//!
//! Modules are ported one at a time; a module is "done" when its C counterpart
//! is deleted from the build and `agent_tools/verify_binary.py` still passes.

#![deny(unsafe_op_in_unsafe_fn)]

mod abi;
mod avs;
mod card;
mod config;
mod d3d9;
mod d3d9_wrappers;
mod d3dx9;
mod d3dx9_wrappers;
#[cfg(feature = "d3d9-objects")]
mod d3d9_objects;
#[cfg(feature = "d3d9-objects")]
mod d3d9_objects_wrappers;
mod entry_helpers;
mod dshow;
mod dshow_wrappers;
mod dsound;
mod dsound_wrappers;
mod font;
mod font_wrappers;
mod exports;
mod game_main;
mod kernel32;
mod kernel32_wrappers;
mod imports;
mod memory;
mod movie;
mod platform_sdl;
mod render;
mod patches;
mod sandbox;
mod user32;
mod win32_misc;
mod xmodel;
