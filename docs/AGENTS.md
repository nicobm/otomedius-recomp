# Otomedius recompilation — project rules

Static AOT recompilation of the 2008 Konami arcade shooter **Otomedius** to
native Linux x86-64 (Flatpak). This repository contains **no game data**: the
original `otomedius.exe` is translated on the user's machine from their own
dump.

**Strategic target: the whole recompilation will be 100 % Rust and memory-safe.**
The end state has **no C source in the tree**: all game, runtime and system-layer
code is Rust; Python is only for the recompiler/build tooling and the test
scripts. The current C translation (`rc_*.c` + `tools/legacy_c/*.c`) is the temporary
source of truth for original semantics and stays runnable until each module has
a verified Rust replacement. **A ported C file is deleted**, not left beside its
Rust version. Migration is incremental and conservative: keep `tools/smoke.py`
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

- Host: Fedora Workstation 45, GNOME VM. Development and tests are **local**:
  `python3 tools/build_local.py` compiles `out/dev/otomedius-recomp` with the
  host toolchain (`cc`, SDL3/FreeType headers, capstone) and
  `python3 tools/smoke.py` runs it. Do not use `flatpak-builder` for iteration.
- Host dependencies, in one line (Fedora):
  `sudo dnf install -y gcc pkgconf-pkg-config SDL3-devel freetype-devel python3-capstone rust cargo`.
  `rust`/`cargo` are needed for the Rust migration; the Flatpak SDK also ships
  them at `/usr/lib/sdk/rust-stable/bin` as a fallback.
- Flatpak is **packaging for players only**: `python3 build.py` when
  validating a package or when the user asks; it compiles inside the SDK and
  installs the runtime, SDK and `org.freedesktop.Sdk.Extension.rust-stable`
  from **flathub in the system installation** (pkexec/GNOME dialog if the remote
  is missing or disabled; never the user installation). Testing uses only
  `python3 tools/build_local.py`.
- The whole tree (~5k functions / 42 `rc_*.c`) is rebuilt on every local build;
  it takes about a minute.
- All program code is Rust in the root-level `src/` directory (`src/lib.rs`,
  `src/abi.rs`, …), declared by the root `Cargo.toml` as a `staticlib` and linked
  by `tools/build_game.py`. **There is no `native/` directory** and `src/`
  never contains C. C sources still awaiting translation live temporarily in
  `tools/legacy_c/` and are deleted as their Rust replacements land in `src/`.
  Export only `#[unsafe(no_mangle)] extern "C"` entry points from
  `src/exports.rs` while legacy C callers remain. The Flatpak SDK ships
  Rust in `/usr/lib/sdk/rust-stable/bin`; add it to `PATH` for local builds when
  the host has no `rustc`. Do not install compilers/emulators on the host.
- The closing gate is `python3 tools/smoke.py` against the local binary. The
  packaged app can be checked with
  `OTOMEDIUS_SMOKE_TARGET=flatpak python3 tools/smoke.py`.
- Detailed recipes: load the `otomedius-build` skill.

## Context budget

- Build/test output goes to a **tmpfs** file (`/tmp` or `/dev/shm`), never the
  repository or another disk path, and is deleted after use. Report exit code,
  size and at most ~5 grepped lines; never paste full logs or images.
- Intermediate runs: `OTOMEDIUS_SMOKE_FRAMES=1200` or the no-render state gate
  `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100
  python3 tools/smoke.py` (the smoke forwards `OTOMEDIUS_*` into the Flatpak).
  The full 4700 rendered smoke only when closing.
- Read code with `grep -n` + ranges; jump through the BOOKLET index.

## Rules

- Original semantics first: REA/Ghidra, then the recompiled `rc_*.c`. Do not
  guess behaviour from logs; confirm it in the binary or the generated code.
- Rust migration: translate one self-contained module at a time, behind a C ABI
  while C callers remain, and **delete the old C file** as soon as the smoke gate
  passes without it (remove it from `RUST_PORTED_C` too). Final tree: Rust code
  only; Python stays solely for the build/recompiler/test tooling in `tools/`
  and `build.py` by design. New code is safe Rust by default;
  justify every `unsafe` block in a comment. Never weaken or edit the smoke to
  make a migration pass. Prefer conservative, explicit code over clever pointer
  tricks, even at the cost of a few extra lines.
- The deterministic oracle is `tools/smoke.py` plus the frame counters. Never
  weaken it or edit it to make a change pass; ask the user. Background and
  sources: `docs/AGENTIC.md`.
- Surgical, self-explanatory diffs; no broad rebuilds without a reason.
- No game data in the repo.
- No commit/push without `TERMINAR` (or explicit user permission). The GitHub
  token is passed only through the environment + `GIT_ASKPASS`, never a file.
