# Otomedius recompilation — project rules

Static AOT recompilation of the 2008 Konami arcade shooter **Otomedius** to
native Linux x86-64 (Flatpak). This repository contains **no game data**: the
original `otomedius.exe` is translated on the user's machine from their own
dump.

**Strategic target: the whole recompilation will be 100 % Rust and memory-safe.**
The end state has **no C source in the tree**: all game, runtime and system-layer
code is Rust; Python is only for the recompiler/build tooling and the test
scripts. The C translation (`src/legacy_c/*.c`) is the temporary source of
truth for original semantics; `agent_tools/recomp.py --lang rust` already emits the
whole game as a Rust crate that type-checks. Each C module stays runnable until
it has a verified Rust replacement. **A ported C file is deleted**, not left beside its
Rust version. Migration is incremental and conservative: keep `agent_tools/verify_binary.py`
green after every step, prefer safe Rust abstractions, and confine `unsafe` to a
thin, documented compatibility layer (raw emulated memory, C ABI boundaries and
the generated dispatcher). Do not hand-rewrite game logic from guessed behaviour:
REA/Ghidra first, then translate the verified recompiled code.

## Source of truth

- `docs/BOOKLET.md` is the canonical engineering log. It starts with a
  navigation index: **do not read it end to end**.
- `docs/HANDOVER_PROMPT.md` is the current session plan and is intentionally
  short.

## Language

Code, comments, docs, logs and commit messages in **English**. Talk to the
user in **Spanish**.

## Build and test

- Host: Fedora Workstation, GNOME Boxes VM. **Python orchestrates every local
  native build**: `python3 agent_tools/build_local.py` compiles
  `out/dev/otomedius-recomp` with the host toolchain (`cc`, SDL3/FreeType
  headers, capstone) and `python3 agent_tools/verify_binary.py` runs it.
  `python3 build.py` is only the Flatpak **production/package build for
  players**; do not use `flatpak-builder` or `build.py` for iteration.
- **Memory guard is mandatory:** `agent_tools/memguard.py` monitors every heavy
  build step. At 20% free RAM or `/dev/shm` it prints `MEMGUARD: WARNING` and
  raises a GNOME notification; at 5% it prints `MEMGUARD: ABORT`, notifies, and
  kills the process. Any *new* swap usage during a build warns with a GNOME notification; more than 128 MB aborts.
  If you see `MEMGUARD: ABORT`, stop the whole task immediately and tell the
  user; never restart the build or weaken the guard.
- **Always stage the dump in RAM for local builds.** `agent_tools/build_local.py`
  uses `/dev/shm/otomedius-recomp` by default and exposes it as the `out/game`
  symlink; the zip and extracted files must not be written to disk. It falls
  back to `out/` only when `/dev/shm` has less than ~1.5 GB free. Override with
  `OTOMEDIUS_STAGE=<path>` or `OTOMEDIUS_STAGE=0` only if the user asks.
- Host dependencies, in one line (Fedora):
  `sudo dnf install -y gcc pkgconf-pkg-config SDL3-devel freetype-devel python3-capstone rust cargo`.
  `rust`/`cargo` are needed for the Rust migration; the Flatpak SDK also ships
  them at `/usr/lib/sdk/rust-stable/bin` as a fallback.
- Flatpak is **packaging for players only**: `python3 build.py` when
  validating a package or when the user asks; it compiles inside the SDK and
  installs the runtime, SDK and `org.freedesktop.Sdk.Extension.rust-stable`
  from **flathub in the system installation** (pkexec/GNOME dialog if the remote
  is missing or disabled; never the user installation). Testing uses only
  `python3 agent_tools/build_local.py`.
- The whole tree (~5k functions / 42 `rc_*.c`) is rebuilt on every local build;
  it takes about a minute.
- All program code is Rust in `src/` (`src/lib.rs`, `src/abi.rs`, …), declared
  by `src/Cargo.toml` as a `staticlib` and linked by `agent_tools/build_game.py`.
  **There is no `native/` directory.** C sources still awaiting translation live
  temporarily in `src/legacy_c/` beside the Rust modules and are deleted as their
  Rust replacements land. `agent_tools/` is internal agent tooling, not a set of
  user commands; the Flatpak manifest lives in `flatpak/` and the license is
  `LICENSE.md`. There is no `VERSION` file.
  Export only `#[unsafe(no_mangle)] extern "C"` entry points from
  `src/exports.rs` while legacy C callers remain. The Flatpak SDK ships
  Rust in `/usr/lib/sdk/rust-stable/bin`; add it to `PATH` for local builds when
  the host has no `rustc`. Do not install compilers/emulators on the host.
- The closing gate is `python3 agent_tools/verify_binary.py` against the local binary. The
  packaged app can be checked with
  `OTOMEDIUS_VERIFY_TARGET=flatpak python3 agent_tools/verify_binary.py`.
- Detailed recipes: `docs/RUST_MIGRATION.md`, `docs/BOOKLET.md` and the
  `README.md` build section. There is no `.opencode/` skills directory.

## Context budget

- Build/test output goes to a **tmpfs** file (`/tmp` or `/dev/shm`), never the
  repository or another disk path, and is deleted after use. Report exit code,
  size and at most ~5 grepped lines; never paste full logs or images.
- Intermediate runs: `OTOMEDIUS_VERIFY_FRAMES=1200` or the no-render state gate
  `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100
  python3 agent_tools/verify_binary.py` (the verifier forwards `OTOMEDIUS_*` into the Flatpak).
  The full 4700 rendered verify only when closing.
- Read code with `grep -n` + ranges; jump through the BOOKLET index.

## Rules

- Original semantics first: REA/Ghidra, then the recompiled `rc_*.c`. Do not
  guess behaviour from logs; confirm it in the binary or the generated code.
- Rust migration: translate one self-contained module at a time, behind a C ABI
  while C callers remain, and **delete the old C file in the same change** once
  the verification gate passes without it (remove it from `RUST_PORTED_C` too). Do not
  keep C files "for reference": old commits are the reference. Final tree: Rust code
  only; Python stays solely for the build/recompiler/test tooling in `agent_tools/`
  and `build.py` by design. The Flatpak `command` is the game binary itself;
  sandbox data setup lives in `src/sandbox.rs` (Rust). There is no launcher and
  no Python at runtime. New code is safe Rust by default;
  justify every `unsafe` block in a comment. Never weaken or edit the verify to
  make a migration pass. Prefer conservative, explicit code over clever pointer
  tricks, even at the cost of a few extra lines.
- The agent never certifies its own work: `agent_tools/verify_binary.py` plus the frame
  counters are the independent oracle. Never weaken the oracle or edit it to
  make a change pass; ask the user. REA/Ghidra pseudocode and `rc_*.c` are
  priming, not truth — confirm against the binary or runtime state. Prefer
  tools and short feedback (grepped log lines) over longer prompts.
- File naming is strict: every Markdown document ends in `.md` and every
  Python script ends in `.py`. Do not create extension-less docs or scripts.
- Surgical, self-explanatory diffs; no broad rebuilds without a reason.
- No game data in the repo.
- The user commits and pushes manually. Agents do not run `git commit` or
  `git push`; no GitHub token is handled here.

## Subagents

Subagents run in the background with a fresh context and share the same
working tree. Delegate conservatively:

- Parallelise only read-only groundwork and implementations that own disjoint
  files (one C module per subagent, with its own `src/<module>.rs` and
  `src/<module>_wrappers.rs`).
- Serialise every edit to shared files: `agent_tools/build_game.py`,
  `src/Cargo.toml`, `src/abi.rs`, `src/exports.rs`, `src/lib.rs`,
  `RUST_PORTED_C` and the docs. The main agent reviews and integrates one
  report before another subagent touches those files.
- Serialise native builds and verification: one build at a time. Concurrent
  builds compete for RAM and can trip `MEMGUARD: ABORT`.
- Brief each subagent completely — it has no conversation context. Give exact
  paths, the local build/test commands, the feature/env gate pattern, the
  verification gate, and the rule that `verify_binary.py` and `memguard.py`
  are never weakened.
- A subagent may stage a port behind a disabled feature, but it must not
  promote it, delete the C file or edit docs until its feature build passes
  `verify_binary.py`. The main agent reviews that step before integration.
- Never duplicate another subagent's work. If a task overlaps, send a
  follow-up to that same session instead of starting a second one.
- Subagents never commit or push; the user does that manually.
