# Otomedius recompilation — project rules

Static AOT recompilation of the 2008 Konami arcade shooter **Otomedius** to
native Linux x86-64 (Flatpak). This repository contains **no game data**: the
original `otomedius.exe` is translated on the user's machine from their own
dump.

**The project is 100 % Rust.** Every game, runtime and system-layer module is
Rust source under `src/`; the generated game code is also Rust and is the only
build path. All tooling lives in `agent_tools/`: the recompiler, PE/x86 decoder, Rust
emitter, dump finder, compile/install orchestration, and the AI-only local
build. `build.py` is the player-facing wrapper around flatpak-builder (inside
toolbox/distrobox) and may use `agent_tools/`; the tools never call `build.py`.
For agent iteration use `agent_tools/build_local.py`, which compiles on the
host and deliberately avoids flatpak-builder.

## Repository layout

Exact locations and what belongs in each one:

| Path | What goes here |
|---|---|
| `build.py` | The only player-facing packaging entry point. Runs `flatpak-builder` (inside toolbox/distrobox), prepares the dump and installs the app. It may call `agent_tools/`; no tool calls it back. |
| `flatpak/` | Flatpak packaging assets only: `io.github.nicobm.OtomediusRecomp.yml`, `.desktop`, `.metainfo.xml`, `.svg`, and the generated `wheels/` directory (ignored by git). |
| `src/` | All game, runtime and system-layer Rust: `Cargo.toml`, `lib.rs`, `abi.rs`, `x87.rs`, `exports.rs`, `game_main.rs`, the functional modules and their `*_wrappers.rs` files. No C files and no `legacy_c/`. |
| `agent_tools/` | Internal toolchain. Recompiler and code generation: `recomp.py`, `pe.py`, `xdis.py`, `x86_ir.py`, `rust_emit.py`, `seeds.txt`, `exe.sha256`. Production build helpers: `find_game.py`, `build_game.py`, `install_app.py`. AI-only: `build_local.py`, `verify_binary.py`, `memguard.py`. |
| `docs/` | `README.md` (public description and build guide), `AGENTS.md` (this file: rules and layout), `HANDOVER_PROMPT.md` (current state, architecture, constraints). |
| `LICENSE.md` | MIT license text. |

Generated and ignored, never committed: `out/`, `build-dir/`, `repo/`,
`game.zip`, `data/`, `.flatpak-builder/`, `flatpak/wheels/`, `src/target/`,
`__pycache__/` and Python bytecode.

There is no `build/`, `native/` or root `recomp/` directory. `agent_tools/` is
the single toolchain location; a new build script belongs there, while a new
player-facing command belongs in `build.py`.

## Source of truth

- `docs/README.md` is the public description and build guide.
- `docs/HANDOVER_PROMPT.md` is the current state and what to do next.
- The code under `src/` is the implementation; `src/abi.rs` and `src/x87.rs`
  are the only modules allowed to contain `unsafe` or inline assembly.

## Language

Code, comments, docs, logs and commit messages in **English**. Talk to the
user in **Spanish**.

## Build and test

- Host: Fedora Workstation, GNOME Boxes VM. **Python orchestrates every local
  native build**: `python3 agent_tools/build_local.py` compiles
  `out/dev/otomedius-recomp` and `python3 agent_tools/verify_binary.py` runs
  it. `python3 build.py` is only the Flatpak **production/package build for
  players**; it is a wrapper around flatpak-builder inside toolbox/distrobox.
  Do not use `build.py` or flatpak-builder for agent iteration: use
  `agent_tools/build_local.py`, which never invokes flatpak-builder.
  On Fedora it creates a toolbox container for `flatpak-builder`; on other
  distributions it installs distrobox with the host package manager and creates
  a Fedora container. Runtimes, the Rust SDK extension and the app are
  installed through `flatpak --user` in `$HOME`. The host is not modified
  beyond toolbox/distrobox.
- **Memory guard is mandatory for agent builds:** `agent_tools/memguard.py`
  monitors every heavy local build step (`build_local.py`), not the
  player-facing `build.py` Flatpak flow. At 20% free RAM or `/dev/shm` it prints `MEMGUARD: WARNING` and
  raises a GNOME notification; at 5% it prints `MEMGUARD: ABORT`, notifies, and
  kills the process. New swap usage warns; more than 128 MB aborts.
  If you see `MEMGUARD: ABORT`, stop the whole task immediately and tell the
  user; never restart the build or weaken the guard.
- **Always stage the dump in RAM for local builds.** `agent_tools/build_local.py`
  uses `/dev/shm/otomedius-recomp` by default and exposes it as the `out/game`
  symlink; the zip and extracted files must not be written to disk. It falls
  back to `out/` only when `/dev/shm` has less than ~1.5 GB free. Override with
  `OTOMEDIUS_STAGE=<path>` or `OTOMEDIUS_STAGE=0` only if the user asks.
- Host dependencies, in one line (Fedora):
  a Rust toolchain, Python 3, `pkgconf-pkg-config`, the SDL3 and FreeType
  development files, and `python3-capstone`. The Flatpak SDK ships Rust at
  `/usr/lib/sdk/rust-stable/bin` as a fallback.
- The generated game crate is rebuilt on every local build; it takes a few
  minutes and is the memory peak. Do not weaken the guard to make it fit.
- The closing gate is `python3 agent_tools/verify_binary.py` against the local
  binary. The packaged app can be checked with
  `OTOMEDIUS_VERIFY_TARGET=flatpak python3 agent_tools/verify_binary.py`.
  The full rendered gate is the same command without `OTOMEDIUS_NORENDER`.

## Build cadence

- Do **not** build after every edit. Use `cargo check` and `py_compile` for
  small iterations: they catch most errors in seconds.
- Run a full local build plus the standard gate only after a meaningful batch
  of changes (a module, a risky refactor, a milestone), not continuously.
- Run the long rendered gate (4700 presents) only when closing a large chunk
  of work or before handing off.
- Never run builds in parallel and avoid back-to-back builds: they saturate the
  CPU and RAM, make every iteration slower, and can trip `MEMGUARD: ABORT`.
  Batch changes and test in meaningful steps.

## Context budget

- Build/test output goes to a **tmpfs** file (`/tmp/opencode` or `/dev/shm`),
  never the repository or another disk path, and is deleted after use. Report
  exit code, size and at most ~5 grepped lines; never paste full logs or
  images.
- Intermediate runs: `OTOMEDIUS_VERIFY_FRAMES=1200` or the no-render state gate
  `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100
  python3 agent_tools/verify_binary.py`. The full 4700 rendered gate only when
  closing.
- Read code with `grep -n` plus ranges; do not dump whole files.

## Rules

- Original semantics first: REA/Ghidra and the current recompiled code. Do not
  guess behaviour from logs; confirm it in the binary or the generated code.
- New code is safe Rust by default; justify every `unsafe` block in a comment.
  Keep `unsafe` confined to `src/abi.rs`, `src/x87.rs` and thin wrappers.
- **Never weaken or edit the verification gate** (`agent_tools/verify_binary.py`)
  or `agent_tools/memguard.py` to make a change pass. Ask the user instead.
- Prefer conservative, explicit code over clever pointer tricks, even at the
  cost of a few extra lines.
- Surgical, self-explanatory diffs; no broad rebuilds without a reason.
- File naming is strict: every Markdown document ends in `.md` and every Python
  script ends in `.py`.
- No game data in the repo.
- The user commits and pushes manually. Agents do not run `git commit` or
  `git push`; no GitHub token is handled here.

## Subagents

Subagents run in the background with a fresh context and share the same
working tree. Delegate conservatively:

- Parallelise only read-only groundwork and implementations that own disjoint
  files (one module per subagent, with its own `src/<module>.rs` and
  `src/<module>_wrappers.rs`).
- Serialise every edit to shared files: `agent_tools/build_game.py`,
  `src/Cargo.toml`, `src/abi.rs`, `src/exports.rs`, `src/lib.rs` and the docs.
  The main agent reviews and integrates one report before another subagent
  touches those files.
- Serialise native builds and verification: one build at a time. Concurrent
  builds compete for RAM and can trip `MEMGUARD: ABORT`.
- Brief each subagent completely — it has no conversation context. Give exact
  paths, the local build/test commands, the verification gate, and the rule
  that `verify_binary.py` and `memguard.py` are never weakened.
- Use fast checks (`cargo check`, `py_compile`) between batches; run the full
  build and gate at milestones, not after every edit.
- Never duplicate another subagent's work. If a task overlaps, send a follow-up
  to that same session instead of starting a second one.
- Subagents never commit or push; the user does that manually.
