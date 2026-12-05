//! Otomedius recompilation, entirely in Rust.
//!
//! The generated game crate exposes a small exported ABI with one function per
//! recompiled entry point; this crate provides the runtime, the Win32/COM
//! replacements and the platform layer behind that ABI.  `abi.rs` and
//! `x87.rs` are the unsafe boundaries; every other module forbids unsafe code.
//!
//! `agent_tools/verify_binary.py` is the acceptance gate.

#![deny(unsafe_op_in_unsafe_fn)]
// Compatibility stubs and Win32 export names are kept intentionally.
#![allow(dead_code, non_snake_case)]

mod abi;
mod avs;
mod card;
mod config;
mod d3d9;
mod d3d9_wrappers;
mod d3dx9;
mod d3dx9_wrappers;
mod d3d9_objects;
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
mod x86rt;
mod x86rt_wrappers;
mod x87;
