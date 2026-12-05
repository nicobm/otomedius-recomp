# Handover — Otomedius recompilation

## Current state

The project is **100 % Rust**. All game, runtime and system-layer code lives
under `src/`; there is no other native source tree and no second build path.
The generated game code (4 884 functions plus the 73 756-entry dispatch table)
is Rust and is the only build path.

Both gates pass on the default build:

- standard: `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100 OTOMEDIUS_NOMOVIE=1 python3 agent_tools/verify_binary.py`
- full rendered: `OTOMEDIUS_NOMOVIE=1 python3 agent_tools/verify_binary.py`
  (4700 presents, reaches `state 5`).

## Architecture

- `src/` — Rust game runtime: guest memory and PE loader (`memory.rs`),
  Win32/user32/kernel32 surface, D3D9 and D3DX9 objects, software renderer,
  SDL3 window/input/audio, movie and DirectShow layers, AVS board emulation,
  x86 dispatcher and x87/SSE2 support.
- `src/abi.rs` — the general FFI boundary: guest-memory helpers, raw
  libc/SDL3/FreeType declarations, signals, thread trampoline and mirrored
  event/context layouts.
- `src/x87.rs` — 80-bit x87 operations via inline assembly, with libm
  80-bit calls where the hardware instruction is not equivalent.
- `src/d3d9.rs`, `src/d3dx9.rs`, `src/render.rs`, `src/platform_sdl.rs`,
  `src/kernel32.rs`, `src/x86rt.rs`, `src/entry_helpers.rs` — the functional
  modules behind `src/exports.rs`.
- `agent_tools/` — the project toolchain: recompiler (`recomp.py`), PE reader,
  x86 decoder (`pe.py`, `xdis.py`), shared IR (`x86_ir.py`), Rust emitter
  (`rust_emit.py`), dump finder, compile/install orchestration, plus the
  `test_build.py` (local and production builds; the default mode avoids
  flatpak-builder), `verify_binary.py` (gate) and `memguard.py`.
- `build.py` — Flatpak packaging for players; a wrapper around
  flatpak-builder inside toolbox/distrobox.

## Safety and architecture rules

Conservative, safe Rust by default: an operation is safe unless it is marked
`unsafe`, so the rule is "no `unsafe` without a concrete, verifiable need".

- **Layers.** Keep game/domain logic separate from I/O (files, SDL, sockets)
  and from the emulated-machine runtime. Dependencies point inward.
- **Types express invariants.** Prefer `Option<T>`/`Result<T, E>` over
  sentinel values and avoid `unwrap()` on normal paths. Use newtypes for data
  with its own rules instead of passing raw integers everywhere.
- **Ownership before complexity.** Borrowing and references first; `Arc`,
  `Mutex` and channels only where emulated threads actually share state.
- **`unsafe` concentrated.** `src/abi.rs` and `src/x87.rs` are the only
  modules that contain it, plus thin `*_wrappers.rs` modules that cast the
  pointers their exports receive. Every block documents the invariant it
  relies on and exposes a safe wrapper. Modules without it declare
  `#![forbid(unsafe_code)]`.
- **Validate at the boundary.** Environment variables, card files and guest
  addresses are parsed and checked on entry.

`unsafe` is not automatically wrong, but it moves the burden of proof onto us;
keep the proof surface small.

## Recompiler

`python3 agent_tools/recomp.py --lang rust --out <dir>` emits a complete Rust crate
for the 4 884 functions and the 73 756-entry dispatch table. It is the default
and only build path: `agent_tools/test_build.py --production` always generates Rust. `cargo check`
on the generated crate passes with 0 errors and the local gate passes with the
whole game running from Rust, including the full rendered gate. The generated
crate builds at `opt-level=1` with `codegen-units=256` and `panic="abort"` to
keep peak RAM low. The IR cache (`out/ir-cache.pkl`) makes emitter iterations
take ~28 s instead of ~95 s.

Do **not** hand-transcribe the generated functions. The recompiler has a
language-independent IR (`xdis.Program`, `x86_ir.Func`/`Block`):

- a function becomes a `loop { match block { n => { ...; block = m; continue; } } }`;
  a branch is a block assignment, a native return goes through the dispatcher;
- `agent_tools/rust_emit.py` renders the IR with Rust expressions (`cpu.eax`,
  `mem_u32(addr)`, `x as u32`, `x86_add(cpu, ...)`);
- the address table is a Rust `static` array of `(addr, fn, continuation)`.

## Build

```sh
python3 agent_tools/test_build.py "/path/to/otomedius.zip"
python3 agent_tools/verify_binary.py
```

Production/package build (Flatpak):

```sh
python3 build.py
```

Rules, memory guard and subagent policy are in `docs/AGENTS.md`. The user
commits and pushes manually.

## Verification

`agent_tools/verify_binary.py` plus the frame counters are the only oracle.
Never weaken or edit the gate or `agent_tools/memguard.py` to make a change
pass; ask the user instead.

## Known constraints

- x87 values are 80-bit and are kept in 16-byte slots; do not replace them with
  `f64`.
- Emulated-thread exit uses a `setjmp`/`longjmp` trampoline in `src/abi.rs`;
  it must stay on the thread that armed it.
- The signal handler reads the per-thread CPU index from thread-local state and
  must remain signal-safe.
- The renderer and the generated crate are the memory peak during a build;
  never bypass `agent_tools/memguard.py` for agent builds.
