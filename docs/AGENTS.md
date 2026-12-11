# Agent Guidelines (`otomedius-recomp`)

## Core Architecture & Constraints

- **100% Pure Rust + Wayland.** Zero Python scripts (`no build.py`, no `agent_tools/`), zero C source files, and zero C library dependencies (`no SDL3`, `no FreeType2`, `no pkg-config`).
- **Crate Layout:**
  - `src/` (`otomedius-rust`): Staticlib runtime — Win32 HLE (`kernel32`, `user32`, `win32_misc`), `x86rt`/`x87`, D3D9/D3DX9 software renderer + `render`, AVS (`avs`), card/config (`card`, `config`), fonts (`font` using `fontdue` + `ttf-parser`), audio (`dsound` -> `oxisound-pulse`), movie/DirectShow (`movie`, `dshow`), and Wayland platform (`platform` using `winit` + `wgpu` + `png` + `/dev/input/js*`).
  - `tools/` (`otomedius-tools`): Native Rust build, static recompiler, and verification binaries:
    - `recomp` (`src/bin/recomp.rs`): PE parser (`pe.rs`), x86 disassembler (`xdis.rs` using `iced-x86`), IR lifter (`x86_ir.rs`), Rust code generator (`rust_emit.rs`), `seeds.txt`, `exe.sha256`.
    - `test-build` (`src/bin/test_build.rs`): Native build driver staging the dump, regenerating `out/gen`, building `otomedius-gen` + `otomedius-rust`, and linking `out/dev/otomedius-recomp`.
    - `verify-binary` (`src/bin/verify_binary.rs`): Automated verification gate (`OTOMEDIUS_NORENDER=1` state-5 check and rendered frame check).
    - `memguard.rs`: Background free-RAM watchdog for agent builds (`OTOMEDIUS_AGENT_BUILD=1`).
  - `flatpak/`: Packaging manifest (`io.github.nicobm.OtomediusRecomp.yml`), desktop entry, metainfo, and icon. **Agents must never run `flatpak`, `flatpak-builder`, `git commit`, or `git push`.**

## Safety & Build Rules

1. **Always set `OTOMEDIUS_AGENT_BUILD=1`** when running native builds:
   ```bash
   OTOMEDIUS_AGENT_BUILD=1 cargo run -p otomedius-tools --bin test-build -- "/path/to/Otomedius"
   ```
   If `MEMGUARD: ABORT` fires (low free RAM), stop immediately and investigate before rebuilding.
2. **Keep `#![forbid(unsafe_code)]`** on every runtime module outside `src/abi.rs`, `src/x87.rs`, `src/exports.rs`, and `*_wrappers.rs`.
3. **Never weaken or bypass** `tools/src/bin/verify_binary.rs` or `tools/src/memguard.rs` to force a check to pass.
4. **Language:** Keep all source code, comments, logs, and documentation in English.
5. **Verification Gates:**
   - Toolchain unit tests & workspace check:
     `cargo test -p otomedius-tools` and `cargo check --workspace`
   - Gate 1 (state 5 no-render):
     `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100 OTOMEDIUS_NOMOVIE=1 cargo run -p otomedius-tools --bin verify-binary`
   - Gate 2 (rendered attract frames):
     `OTOMEDIUS_VERIFY_FRAMES=1200 OTOMEDIUS_NOMOVIE=1 cargo run -p otomedius-tools --bin verify-binary`
