# Handover — Otomedius recompilation

## Current state

The project is **100 % Rust**. All game, runtime and system-layer code lives
under `src/`; there is no other native build path. The generated game code (4 884 functions plus the
73 756-entry dispatch table) is Rust and is the only build path.

Both gates pass on the default build:

- standard: `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100 OTOMEDIUS_NOMOVIE=1 python3 agent_tools/verify_binary.py`
- full rendered: `OTOMEDIUS_NOMOVIE=1 python3 agent_tools/verify_binary.py`
  (4700 presents, reaches `state 5`).

## Architecture

- `src/` — Rust game runtime: guest memory and PE loader (`memory.rs`),
  Win32/user32/kernel32 surface, D3D9 and D3DX9 objects, software renderer,
  SDL3 window/input/audio, movie and DirectShow layers, AVS board emulation,
  x86 dispatcher and x87/SSE2 support.
- `src/abi.rs` — the only general unsafe bridge: guest-memory helpers, raw
  libc/SDL3/FreeType declarations, signals, thread trampoline and mirrored
  event/context layouts.
- `src/x87.rs` — 80-bit x87 operations via inline assembly, with libm
  long-double calls where the hardware instruction is not equivalent.
- `src/d3d9.rs`, `src/d3dx9.rs`, `src/render.rs`, `src/platform_sdl.rs`,
  `src/kernel32.rs`, `src/x86rt.rs`, `src/entry_helpers.rs` — the functional
  modules behind `src/exports.rs`.
- `build/` — production build pipeline used by `build.py`: dump finder, PE
  reader, x86 decoder, Rust emitter, compiler and `/app` installer.
  `build/x86_ir.py` holds the shared instruction IR; `build/rust_emit.py`
  renders it as Rust.
- `agent_tools/` — AI-only tooling: `build_local.py` (host test build),
  `verify_binary.py` (gate) and `memguard.py`.
- `build.py` — Flatpak packaging for players.

## Build

```sh
python3 agent_tools/build_local.py "/path/to/otomedius.zip"
python3 agent_tools/verify_binary.py
```

Production/package build (Flatpak):

```sh
python3 build.py
```

Rules, memory guard and subagent policy are in `docs/AGENTS.md`. The user
commits and pushes manually.

## Known constraints

- x87 values are 80-bit and are kept in 16-byte slots; do not replace them with
  `f64`.
- Emulated-thread exit uses a `setjmp`/`longjmp` trampoline in `src/abi.rs`;
  it must stay on the thread that armed it.
- The signal handler reads the per-thread CPU index from thread-local state and
  must remain signal-safe.
- The renderer and the generated crate are the memory peak during a build;
  never bypass `agent_tools/memguard.py`.
