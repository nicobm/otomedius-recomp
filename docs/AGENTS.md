# Otomedius recompilation — project rules

Static AOT recompilation of the 2008 Konami arcade shooter **Otomedius** to
native Linux x86-64 (Flatpak). This repository contains **no game data**: the
original `otomedius.exe` is translated on the user's machine from their own
dump.

**The project is 100 % Rust.** Every game, runtime and system-layer module is
Rust source under `src/`; the generated game code is also Rust and is the only
build path. All native build and test tooling lives in `agent_tools/`: the
recompiler, PE/x86 decoder, Rust emitter, dump finder, native build and the
AI-only verification/memory guard. `build.py` at the repository root is the
**only** Flatpak build, for the player who wants to play; it uses
flatpak-builder directly when the host has it, or inside toolbox/distrobox
otherwise, and calls `--inside-sandbox` from the manifest. Agent work never
uses it and never invokes Flatpak, flatpak-builder
or `/app` install steps. For agent iteration use `agent_tools/test_build.py`,
which compiles natively on the host.

## Repository layout

Exact locations and what belongs in each one:

| Path | What goes here |
|---|---|
| `build.py` | The **only Flatpak build script**, at the repository root and for the final player. Runs `flatpak-builder` (the host binary, or inside toolbox/distrobox when it is missing), prepares the dump, installs the app, and implements `--inside-sandbox` for the manifest. It may use the native tooling in `agent_tools/`; no tool calls it back. |
| `flatpak/` | Nothing but the manifest `.yml`, `.desktop`, `.metainfo.xml` and `.svg`. No Python scripts and no generated files: `build.py` stages generated data under `out/`. |
| `src/` | All game, runtime and system-layer Rust: `Cargo.toml`, `lib.rs`, `abi.rs`, `x87.rs`, `exports.rs`, `game_main.rs`, the functional modules and their `*_wrappers.rs` files. No C files and no `legacy_c/`. |
| `agent_tools/` | All native build and test tooling, nothing Flatpak. Recompiler and code generation: `recomp.py`, `pe.py`, `xdis.py`, `x86_ir.py`, `rust_emit.py`, `seeds.txt`, `exe.sha256`. Native build: `find_game.py`, `test_build.py`. AI-only: `verify_binary.py`, `memguard.py`. |
| `docs/` | `README.md` (public description and build guide), `AGENTS.md` (this file: rules and layout), `HANDOVER_PROMPT.md` (current state, architecture, constraints). |
| `LICENSE.md` | MIT license text. |

Generated and ignored, never committed: `out/`, `build-dir/`, `repo/`,
`game.zip`, `data/`, `.flatpak-builder/`, `out/wheels/`, `src/target/`,
`__pycache__/` and Python bytecode.

There is no `build/`, `native/` or root `recomp/` directory. `agent_tools/` is
the single native toolchain location; a new native build/test script belongs
there. Anything Flatpak-related belongs in `build.py` or `flatpak/`, and
`flatpak/` holds only the four packaging assets listed above.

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
  native build**: `python3 agent_tools/test_build.py` compiles
  `out/dev/otomedius-recomp` and `python3 agent_tools/verify_binary.py` runs
  it. `python3 build.py` is only the Flatpak **production/package build for
  the final player**; it is a wrapper around flatpak-builder (the host
  binary, or inside toolbox/distrobox when it is missing), and the manifest
  calls it as `python3 build.py
  --inside-sandbox`. Agents must never use `build.py`, flatpak-builder,
  `flatpak` commands, `/app` install steps or any Flatpak switch. All native
  build and test scripts live in `agent_tools/`.
  If the host already has `flatpak-builder`, it is used directly. Otherwise an
  available `toolbox` (or `distrobox`) container is created and flatpak-builder
  is installed inside it; when neither exists, the script prints the two
  supported install paths (native package manager or distrobox) and exits.
  Runtimes, the Rust SDK extension and the app are installed through
  `flatpak --user` in `$HOME`. The host is not modified by the container path
  beyond toolbox/distrobox.
- **Memory guard is mandatory for agent builds only.** Agents run
  `OTOMEDIUS_AGENT_BUILD=1 python3 agent_tools/test_build.py ...`; that env
  variable is what starts `agent_tools/memguard.py`. A user invoking
  `test_build.py` directly builds without the guard and manages their own
  memory. The guard never runs in the `build.py` Flatpak flow. At 20% free RAM
  or `/dev/shm` it prints `MEMGUARD: WARNING` and raises a GNOME notification;
  at 5% it prints `MEMGUARD: ABORT`, notifies, and kills the process. New swap
  usage warns; more than 128 MB aborts. If you see `MEMGUARD: ABORT`, stop the
  whole task immediately and tell the user; never restart the build or weaken
  the guard. Agents must always set `OTOMEDIUS_AGENT_BUILD=1`.
- **Always stage the dump in RAM for local builds.** `agent_tools/test_build.py`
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

## Fix first, build last (user directive)

- Recompilation is **static, pattern-driven work**: inspect the original
  executable, the generated code and the Rust runtime, find incorrect or
  missing patterns, and fix them **blindly** — that is, without executing the
  game to find out what is wrong. No build, gate or playtest is used as a
  discovery tool while implementing.
- Do **not** run builds, verification gates or playtests while investigating or
  fixing. Apply the fixes in a batch first. Builds happen **only at the very
  end**, when we want to test that batch.
- The closing test is a build followed by a **windowed, real-time playtest run
  by the user**, who watches the game and judges whether the fixes worked. The
  headless verification gate can accompany it, but the visible playtest is the
  real acceptance step; it never replaces the static investigation.
- Discover the problems with every available tool: use REA and all the other
  MCPs available in the session, plus static analysis and the history of the
  port, and confirm behaviour from evidence rather than guessing from logs.
- This overrides the "build cadence" section above for agent work: no builds
  during discovery or implementation, not even for small edits.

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
- Serialise every edit to shared files: `agent_tools/test_build.py`,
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
