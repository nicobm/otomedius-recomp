# Rust migration plan

Target: **100 % Rust, memory-safe**. Final tree has no C source; Python remains
only for the internal agent tooling (`agent_tools/`) and packaging (`build.py`).
A ported C file is deleted from `src/legacy_c/` in the same change once its Rust
replacement passes `agent_tools/verify_binary.py`.

## Safety and architecture rules

Conservative, safe Rust by default: in Rust code is safe *unless* it says
`unsafe`, so the rule is "no `unsafe` without a concrete, verifiable need",
not "write the word safe everywhere". Concretely:

- **Layers.** Keep game/domain logic separate from I/O (files, SDL, sockets) and
  from the emulated-machine runtime. Dependencies point inward: domain modules
  must not reach for globals in the system layer.
- **Types express invariants.** Prefer `Option<T>`/`Result<T, E>` over sentinel
  values and over `unwrap()` on normal paths. Use newtypes (`GuestAddr`, card
  ids, record indexes) for data with its own rules instead of passing raw
  integers everywhere.
- **Ownership before complexity.** Borrowing and references first; `Arc`,
  `Mutex` and channels only where the emulated threads actually need shared
  state.
- **`unsafe` concentrated.** `src/abi.rs` is the main module that
  may contain it; thin `src/*_wrappers.rs` modules may cast the C ABI pointers
  their own exports receive. Every block documents the invariant it relies on
  (the 4 GiB guest mapping is resident, the native import frame is live, etc.)
  and exposes a safe wrapper. Modules that need no `unsafe` declare
  `#![forbid(unsafe_code)]` at the top; do not put that attribute on the whole
  crate while the bridge exists.
- **Validate at the boundary.** Environment variables, card files and guest
  addresses are parsed/checked on entry so the rest of the logic handles already
  valid types.

`unsafe` is not automatically wrong, but it moves the burden of proof onto us;
keep the proof surface small.

## Phase 0 — toolchain and C ABI (done)

- Host (native testing): `sudo dnf install -y gcc pkgconf-pkg-config SDL3-devel freetype-devel python3-capstone rust cargo`.
- Flatpak packaging (`build.py`) installs `org.freedesktop.Sdk.Extension.rust-stable//26.08`
  from flathub in the **system** installation, via a GNOME polkit dialog
  (`pkexec`) if the remote is disabled; never from the user installation.
- `src/Cargo.toml` declares the Rust `staticlib` built by
  `agent_tools/build_game.py`. `src/` contains all Rust modules plus the
  temporary `src/legacy_c/` C sources; the old `native/` and root `recomp/`
  directories are gone. Ported C files are deleted from `src/legacy_c/`.
- `src/legacy_c/rust_abi.c` is now the minimal C shim: the sigaction
  handlers (`SIGSEGV`/`SIGBUS`/`SIGFPE`/`SIGILL`, `SIGUSR1`, `SIGTERM`), the
  watchdog pthread, the emulated-thread `setjmp`/`longjmp` trampoline, the
  `SDL_Event` poll and the x87 80-bit entry points.  `MEM`, the logger switch,
  the import-name array, the CPU field accessors, `arg32`/`ret32`, mmap,
  clocks, iconv and the SDL/FreeType calls are Rust now (`src/abi.rs`).
  All Rust `unsafe` lives in `src/abi.rs` plus the thin `*_wrappers.rs`
  C-ABI files.
- First ported module: `src/legacy_c/card.c` → `src/card.rs` (deleted afterwards), same
  status codes and 0x6B8-byte record layout).

## Phase 1 — port the system layer, one file at a time

Order: smallest/least entangled first, always delete the C file after verify.

1. `card.c` ✅, `memory.c` ✅, `win32_user32.c` ✅, `config.c` ✅,
   `imports.c` ✅, `avs.c` ✅, `movie.c` ✅, `win32_misc.c` ✅, `patches.c` ✅,
   `main.c` ✅, `dsound.c` ✅, `dshow.c` ✅, `xmodel.c` ✅, `font.c` ✅,
   `win32_kernel32.c` ✅, `d3d9.c` ✅, `platform_sdl.c` ✅, `render.c` ✅,
   `entry_helpers.c` ✅, `d3dx9.c` ✅, `x86rt.c` ✅, `d3d9_objects.c` ✅
   (22 C files deleted; verify
   still passes, 300 imports bound).
    `main()` now lives in `src/game_main.rs`; `entry_helpers.c` is now
   `src/entry_helpers.rs` for TLS bounds checks, game-directory lookup, tick
   and hinstance, while the signal/setjmp/ucontext shims stay in
   `src/legacy_c/rust_abi.c`.
   `font.c` is now `src/font.rs`; FreeType itself is called through Rust
   `extern "C"` declarations in `src/abi.rs` (the public `FT_FaceRec`/
   `FT_GlyphSlotRec` prefixes are mirrored there with compile-time offset
   assertions).
   `win32_kernel32.c` is now `src/kernel32.rs` + `src/kernel32_wrappers.rs`;
   all 107 import thunks and the `k32_imports` table are exported from Rust.
   TLS, the directory lookup and the clock/iconv/`strdup` wrappers are Rust
   libc declarations; only the emulated-thread `setjmp` trampoline and the
   signal handlers remain in C.
   `d3d9.c` is now `src/d3d9.rs` + `src/d3d9_wrappers.rs`; its 136 COM method
   thunks, `d3d9_imports` table and COM helpers (`emu_alloc`, `com_create*`,
   `com_method_name`) are exported from Rust.
   `platform_sdl.c` is now `src/platform_sdl.rs`; window layout, bezel hole
   detection, event/input mapping and audio queue policy are Rust, and the
   SDL3 API calls are direct Rust `extern "C"` declarations in `src/abi.rs`.
   Only `SDL_PollEvent` stays in C, because `SDL_Event` is a union whose
   member offsets are not stable across SDL releases.
   `render.c` is now `src/render.rs` plus the `render_*` C ABI exports in
   `src/exports.rs`: the software framebuffer lives in emulated memory and the
   rasteriser (signed triangle area, barycentric inside test,
   perspective-correct UVs, D3DCMP 1..8 z-test, texture stage ops and blending)
   keeps the fixes already made in C. `buffer_data`, `g_verbose` and
   `texture_by_name` are now exported by Rust; `src/abi.rs` only forwards.
   `d3dx9.c` is now `src/d3dx9.rs` + `src/d3dx9_wrappers.rs`: all 35 import
   thunks, the `d3dx9_imports` table, the 79-method ID3DXEffect vtable, the
   DDS/TGA image path, the pak texture-name harvest and the HLE `.x` frame
   hierarchy are Rust, behind safe helpers in `src/abi.rs`.
   `x86rt.c` is now `src/x86rt.rs` + `src/x86rt_wrappers.rs`: CPU registry and
   TLS dispatch, the dispatcher, ALU/flags helpers, mul/div, string ops,
   cpuid/rdtsc, fs/gs, SSE2 and all trace/watch diagnostics are Rust. The 30
   former header-inline ALU helpers are exported from `x86rt_wrappers.rs` as
   the `oto_x86_*` symbols the generated crate calls (plus
   `x86_pinsrw_raw`). The x87 register file is C `long double`, so those entry
   points stay in `src/legacy_c/rust_abi.c`; `MEM`, `g_verbose`,
   `x86_import_name` and `x86_cpu_dead` are Rust statics, and the per-thread
   index stays in C because the signal handler reads it directly. `x86rt.h`
   is now only needed by the remaining C shim and by the emitter's signature
   parser.
   `d3d9_objects.c` is now `src/d3d9_objects.rs`: texture/surface/buffer/shader
   objects in guest memory, DXT decode, LockRect and surface alias/copy. The
   surface vtable keeps `GetContainer` in slot 11 and the exact 17-entry order,
   and the texture cache tracks buffer capacity when recycling a slot.

Only `src/legacy_c/rust_abi.c` and the project headers remain. Every game,
runtime and system-layer module is Rust. The C file is 563 lines: 34 x87
80-bit entry points, the signal handlers/backtrace, the watchdog pthread, the
emulated-thread trampoline and the `SDL_Event` poll.

Each module gets a Rust file with the same exported symbol names while C
callers remain. `RUST_PORTED_C` in `agent_tools/build_game.py` lists files excluded
from the C compile; remove an entry when the C file is deleted.

## Phase 2 — Rust backend for the generated functions (done)

`python3 agent_tools/recomp.py --lang rust --out <dir>` emits a complete Rust crate
for the 4 884 functions and the 73 756-entry dispatch table, and it is now the
**default build path**: `agent_tools/build_game.py` always generates Rust and no
longer runs the C emitter. `cargo check` on that crate passes with **0 errors**
and the plain `python3 agent_tools/build_local.py` + `agent_tools/verify_binary.py`
gate passes with the whole game running from Rust, including the full rendered
4700-present gate. The generated crate builds at `opt-level=1` with
`codegen-units=256` and `panic="abort"` to keep peak RAM below the memguard
limit. The IR cache (`out/ir-cache.pkl`) makes emitter iterations take ~28 s
instead of ~95 s.

Do **not** hand-transcribe 4 884 functions. The recompiler already has a
language-independent IR (`xdis.Program`, `emit.Func`/`Block`). Add
`agent_tools/rust_emit.py`:

- Same blocks and continuation ids as the C emitter.
- A function becomes a `loop { match block { n => { ...; block = m; continue; } } }`;
  `goto L_x` becomes a block assignment, `cpu->eip = ...; return;` stays a native
  return through the dispatcher.
- Expressions need a Rust dialect: `cpu.eax`, `mem_u32(addr)`, `x as u32`,
  `x86_add(cpu, ...)`. Implement it as a second implementation of
  `Emitter.translate` (or a shared IR plus two renderers), not as regex over C.
- The address table becomes a Rust `static` array of `(addr, fn, cont)`.

Status: the generated Rust crate is the only build path. The C emitter remains
in `agent_tools/` as a debugging tool but is not used by the build.

## Phase 3 — runtime and final switch

- `src/legacy_c/x86rt.c` is ported (`src/x86rt.rs`); `GuestMem` can now replace
  the raw `MEM` bridge and bounds-check guest addresses where the original game
  is known to be safe.
- Removing the last C file needs a sound 80-bit soft-float for the x87 entry
  points (do not approximate with `f64`), a way to express
  `setjmp`/`longjmp` + `sigaction`/`ucontext` without UB, and a stable
  `SDL_Event` layout; until then `rust_abi.c` stays. Everything else is ported.
  When those land, delete `src/legacy_c/rust_abi.c`, clear `RUST_PORTED_C`, and
  link only the Rust crate.
- Keep `agent_tools/verify_binary.py` and the frame counters as the only oracle. No verify
  weakening, ever.
