# Handover & Architecture Reference

## Verification Commands

- Unit tests: `cargo test -p otomedius-tools`
- Native build (with memory guard):
  `OTOMEDIUS_AGENT_BUILD=1 cargo run -p otomedius-tools --bin test-build -- "/path/to/Otomedius"`
- Standard state-5 gate:
  `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100 OTOMEDIUS_NOMOVIE=1 cargo run -p otomedius-tools --bin verify-binary`
- Rendered gate:
  `OTOMEDIUS_VERIFY_FRAMES=1200 OTOMEDIUS_NOMOVIE=1 cargo run -p otomedius-tools --bin verify-binary`

## Runtime & Tooling Layout

- `src/abi.rs`: Guest-memory accessors, signal/fault handler, thread trampoline, and FFI/ABI helpers (`libc`/`libm` only).
- `src/x86rt.rs`, `src/x86rt_wrappers.rs`, `src/x87.rs`: Recompiled x86 CPU/SSE2/x87 runtime helpers.
- `src/kernel32.rs`, `src/user32.rs`, `src/win32_misc.rs`: Win32 API HLE layer.
- `src/d3d9.rs`, `src/d3d9_objects.rs`, `src/d3dx9.rs`, `src/xmodel.rs`, `src/render.rs`: Direct3D9 / D3DX9 COM objects, `.x` mesh parser, and software rasterizer.
- `src/platform.rs`: Pure-Rust Wayland backend using `winit` (window/events), `wgpu` (framebuffer presentation + bezel compositing), `oxisound-pulse` (audio playback), `png` (bezel/screenshot), and Linux `/dev/input/js*` joystick polling, with automatic headless offscreen fallback when `OTOMEDIUS_NORENDER=1` or no display is available.
- `src/font.rs`: Pure-Rust GDI font/glyph backend using `fontdue` and `ttf-parser`.
- `src/dsound.rs`, `src/movie.rs`, `src/dshow.rs`, `src/avs.rs`, `src/card.rs`, `src/config.rs`, `src/patches.rs`: Audio mixer, FMV/DirectShow glue, konami AVS/e-amusement emulation, and boot/heap guards.
- `tools/`: Pure-Rust `iced-x86` static recompiler, native build runner (`test-build`), and verification runner (`verify-binary`).

## Operational Notes

- Clean incremental workflow: fix bugs across `tools/` and `src/` first, then run `cargo test -p otomedius-tools`, `cargo check --workspace`, `test-build`, and both `verify-binary` gates.
- Do not run `flatpak`, `flatpak-builder`, `git commit`, or `git push`.
- Keep all agent native builds guarded with `OTOMEDIUS_AGENT_BUILD=1`.
