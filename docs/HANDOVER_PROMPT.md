# Otomedius (Arcade) — next-session prompt

Paste this file as the first message. Project rules: `docs/AGENTS.md` (it is no
longer at the repository root). Canonical log: `docs/BOOKLET.md` (read
the index, then §16 and the latest session §32). Repo:
`~/Proyectos/otomedius-recomp`, branch `master`.

## State (verified 2026-12-05)

- Static AOT recompilation of `otomedius.exe` (sha256 `c55796ad…`) to native
  Linux x86-64. No game data in the repo.
- Boots end to end: Konami logo → eAMUSE logo → warning → intro → title →
  attract with `CGameMan` state 5. Player model drawn and textured; 2D HUD works.
- Logos render straight (2D quad repair, §26). The intro plays through the
  runtime's `codecs-extra` extension and is skipped automatically when the
  decoder is absent (§27); its audio reaches SDL (verified from a PCM dump of
  the final stream).
- `OTOMEDIUS_NOMOVIE=1` now boots cleanly (§33): the recompiler no longer
  invents a function at `0x41756E` from an ASCII dword in `.rdata`. Use it to
  skip the ~60 s intro in short runs. Translation is 4 879 functions /
  379 363 instructions / 95.16 %.
- `agent_tools/verify_binary.py` (dummy audio) on the local build and on the installed
  Flatpak: **PASS** 4700 presents (`DEMO state=5`, `mask220=00000000`); the
  no-render gate also passes after the §33 recompiler change.
- **Reaches Stage 01** (§29): with `OTOMEDIUS_EMPTY_ROOT=1` and the cabinet
  auto-input (`AUTOCOIN=1 AUTOSTART=1`) the game leaves the attract at ~present
  6840, loads `Stage01.pak`, `stage1.xwb` and both boss `.xwb`, and draws stage
  models. No heap errors on that path.
- Open: the software rasteriser does ~11 fps with `px≈1.5M` per frame (§29.3);
  two `xof 0303txt` models are still unparsed; the first rendered attempt
  aborted on a NULL function pointer (`0x464F73 -> 0x42F5C0 -> 0x43A054`,
  §29.4) with the old parser; engine material→texture mapping; the replay RNG
  overlay (`REPLAY RAND ERROR` comes from the `0x405F80` verification of
  `rand() & 0xF000`, §4.17); long warning text.
- Fixed and gated this session: `fstp st(i)` (§28.4) — the fast state gate
  passes and the build with it is the installed Flatpak.
  `src/x86rt.rs` (originally `src/legacy_c/x86rt.c`) only, no `rc_*.c` regeneration.
- **New strategic target (user decision): recompile 100 % to Rust, memory-safe.**
  Migrate one self-contained module at a time behind `extern "C"`, keep
  `agent_tools/verify_binary.py` green, **delete the ported C file** once its Rust replacement
  passes. Final tree: no C source; Python only for build/tooling/tests
  (`agent_tools/build_game.py` stays Python). `README.md` and `AGENTS.md` state this;
  Rust lives in root-level `src/` with a `src/Cargo.toml`, linked as a
  `staticlib` by `agent_tools/build_game.py`.
- Current session added `0x41E790` to `agent_tools/seeds.txt`: the start → card-entry
  path used to abort with "no recompiled code at 0041e790" before `CEntranceMan`
  (the mode-select menu) could be created. Verify whether the menu now opens.
- Root `recomp/` is gone: `exe.sha256` and `seeds.txt` now live in `agent_tools/`;
  generated code goes to `out/gen`. The Flatpak manifest now runs the game
  binary directly; sandbox setup moved to `src/sandbox.rs` and no launcher
  exists (`flatpak/otomedius-recomp-launch.py` and `src/bin/launcher.rs` deleted).
  The remaining C sources live in `src/legacy_c/` beside the Rust modules (not in
  `agent_tools/`); the Rust manifest is `src/Cargo.toml`, the Flatpak manifest is
  `flatpak/io.github.nicobm.OtomediusRecomp.yml`, the license is `LICENSE.md`, and
  the unused `VERSION` file was removed.
- Ported and deleted: `native/card.c` -> `src/card.rs`, and
  `src/legacy_c/memory.c` -> `src/memory.rs` (guest address space + PE loader),
  and `src/legacy_c/win32_user32.c` -> `src/user32.rs` (window/message queue
  and the user32 import table), and `src/legacy_c/config.c` -> `src/config.rs`
  (ini table + async loader ring), and `src/legacy_c/imports.c` -> `src/imports.rs`
  (IAT binding + native thunks; 300 imports bound, 0 missing), and
  `src/legacy_c/avs.c` -> `src/avs.rs` (I/O board, touch panel, coins, BMS),
  and `src/legacy_c/movie.c` -> `src/movie.rs` (ffmpeg reader threads),
  and `src/legacy_c/win32_misc.c` -> `src/win32_misc.rs` (gdi32/ole/winmm/imm32),
  and `src/legacy_c/patches.c` -> `src/patches.rs` (call-site patches and boot
  debug traces), and `src/legacy_c/main.c` -> `src/game_main.rs` (entry point;
  `main` is exported from the Rust staticlib). C helpers that need setjmp /
  ucontext / signals remain as C shims in `src/legacy_c/rust_abi.c`;
  the portable helpers (TLS, directory lookup, tick, hinstance) are in
  `src/entry_helpers.rs` (`entry_helpers.c` deleted).
  Also ported: `src/legacy_c/dsound.c` -> `src/dsound.rs` (DirectSound COM
  objects and the 48 kHz mixer thread), `src/legacy_c/dshow.c` ->
  `src/dshow.rs` (DirectShow COM filter graph and movie texture tick), and
  `src/legacy_c/xmodel.c` -> `src/xmodel.rs` (binary `.x` frame-tree parser), and
  `src/legacy_c/font.c` -> `src/font.rs` (FreeType GDI font/glyph backend;
  FreeType is called through Rust `extern "C"` declarations in `src/abi.rs`),
  and `src/legacy_c/win32_kernel32.c` -> `src/kernel32.rs` +
  `src/kernel32_wrappers.rs` (all 107 kernel32 imports; TLS/iconv/clocks are
  Rust libc calls, only the emulated-thread trampoline is C), and
  `src/legacy_c/d3d9.c` -> `src/d3d9.rs` +
  `src/d3d9_wrappers.rs` (136 COM device methods, `d3d9_imports`, COM helpers),
  and `src/legacy_c/platform_sdl.c` -> `src/platform_sdl.rs` (SDL3 window/input/
  audio logic; SDL3 is called directly from Rust, only `SDL_PollEvent` stays C
  because `SDL_Event` is a union), and
  `src/legacy_c/render.c` -> `src/render.rs` (software rasteriser: framebuffer in
  emulated memory, fixed-function state, FVF/XYZ vertex paths, z-buffer, texture
  stages and all diagnostics; guest-memory access stays in `abi.rs`), and
  `src/legacy_c/d3dx9.c` -> `src/d3dx9.rs` + `src/d3dx9_wrappers.rs` (35 import
  thunks, `d3dx9_imports`, math/DDS helpers, texture-name harvest, the
  79-method ID3DXEffect vtable and the HLE `.x` frame hierarchy), and
  `src/legacy_c/x86rt.c` -> `src/x86rt.rs` + `src/x86rt_wrappers.rs` (CPU
  registry/TLS dispatch, dispatcher, ALU/flags, mul/div, strings, cpuid/rdtsc,
  fs/gs, SSE2, trace/watch diagnostics; the 30 `oto_x86_*` inline helpers are
  now Rust exports, and x87 stays in C because it is `long double`).
  `rust_abi.c` is down to the signal handlers/backtrace, the watchdog pthread,
  the emulated-thread `setjmp` trampoline, the `SDL_Event` poll, two CPU-index
  accessors and the 34 x87 entry points. Ported C files are deleted in the
  same change; old commits are the reference.
- Verified after the layout changes: plain `python3 agent_tools/build_local.py ...`
  plus `agent_tools/verify_binary.py` PASS (state 5, clean exit).
- Verified: the plain `python3 agent_tools/build_local.py ...` plus
  `agent_tools/verify_binary.py` passes with all 4 884 functions running from
  Rust; this is now the only build path (the C emitter is not used). The
  generated crate uses `opt-level = 1`, `codegen-units = 256` and
  `panic = "abort"` to stay under the memguard threshold; do not weaken the
  guard. The full rendered 4700-present gate also passes.
- Rust migration: `agent_tools/recomp.py --lang rust` emits a full Rust crate for the
  4 884 generated functions + 73 756-entry table and `cargo check` passes with
  0 errors. The dispatcher/runtime (`x86rt.c`), D3D9, D3DX9, SDL, FreeType,
  kernel32 and renderer are Rust. All twenty-two C modules are deleted; the
  only C left is the minimal `src/legacy_c/rust_abi.c` shim (signals, watchdog,
  thread `setjmp`, `SDL_Event` poll, x87 `long double`).
- Built but not exercised: the system switches (§4.17). `F1` should open the
  game's test mode (INPUT CHECK), `F2` should grant a service credit, `F3`
  reports the coin mech. `pad_state_t` gained `test/service/coinmech`, filled
  in `platform_sdl.c` and written to status buffer `+0x10` in `avs.c`.
- `OTOMEDIUS_EMPTY_ROOT=1` fixes the count=0 model hierarchy (0 heap errors,
  `mask220` stays 0) but exposes the post-attract stall, so it is still opt-in.

## Build and test (local; the Flatpak is packaging)

Development loop, outside the sandbox:

```sh
python3 agent_tools/build_local.py ["/path/to/dump"]   # -> out/dev/otomedius-recomp
python3 agent_tools/verify_binary.py                           # runs that binary
```

`agent_tools/build_local.py` stages the dump and extracted files in RAM
(`/dev/shm/otomedius-recomp`, symlinked as `out/game`) and only falls back to
disk if tmpfs is full; do not change this. It finds the dump, checks the
host `cc`/pkg-config/SDL3/FreeType/capstone and rebuilds the whole tree (~5k
functions, about a minute). Do not use `flatpak-builder` for iteration.

Packaging for players (only when validating a package or when the user asks):

```sh
python3 build.py ["/path/to/dump"]
flatpak run io.github.nicobm.OtomediusRecomp
```

It checks the dump hash, installs the runtime/SDK when missing, downloads the
pinned capstone wheel into `flatpak/wheels/`, compiles inside the SDK (the
manifest calls `agent_tools/build_game.py` + `agent_tools/install_app.py`) and installs
through the local `otomedius-local` remote. `python3 build.py --deps`
reports the host packages. The optional package check is
`OTOMEDIUS_VERIFY_TARGET=flatpak python3 agent_tools/verify_binary.py`.

Always `SDL_AUDIODRIVER=dummy` (the verify sets it), one short hypothesis per
run; grep the log.

## Rules

- Use REA/Ghidra first for original semantics; otherwise `grep` the recompiled
  `rc_*.c`. No guessing from logs.
- English for code, comments, docs and commits; Spanish with the user.
- Surgical diffs, no full rebuilds or verify runs without a hypothesis.
- No images or full logs in context. Build/test output goes to a **tmpfs**
  path (`/tmp` or `/dev/shm`) and is deleted after use; never write logs into
  the repository. Report exit code, size and at most ~5 grepped lines.
  Intermediate runs use `OTOMEDIUS_VERIFY_FRAMES=1200` or the no-render state
  gate `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5
  OTOMEDIUS_QUIT_STATE_HOLD=100 python3 agent_tools/verify_binary.py`; the full 4700 only
  when closing. Every huge log printed once is re-sent on every later turn.
- The user commits and pushes manually; agents do not.

## Next steps

1. Look at the stage: render a frame around present 6500-6900 and check what is
   missing or misplaced (the `.x` models now load; two text ones do not).
2. Fix the NULL jump of §29.4 (it is not the renderer: a no-render stage run
   aborts at ~present 9720). Start with `OTOMEDIUS_BADTARGET=skip` to get the
   caller and `OTOMEDIUS_LOG=2` to catch `x86: IMBALANCE ret at …`.
3. Performance: the rasteriser is the wall (~11 fps, `px≈1.5M`). Incremental
   edge functions, one reciprocal per triangle, flat/opaque fast path; measure
   with `OTOMEDIUS_TIMING=1` and the frame stats.
4. Engine material→texture and material alpha (§14.7).
5. Replay RNG overlay: make the CRT `rand()` sequence match the one that
   recorded the attract replay (§4.17).
6. Long warning text.
