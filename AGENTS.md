# Otomedius recompilation — project rules

Static AOT recompilation of the 2008 Konami arcade shooter **Otomedius** to
native Linux x86-64 (Flatpak). This repository contains **no game data**: the
original `otomedius.exe` is translated on the user's machine from their own
dump.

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
  `python3 tests/build_local.py` compiles `out/dev/otomedius-recomp` with the
  host toolchain (`cc`, SDL3/FreeType headers, capstone) and
  `python3 tests/smoke.py` runs it. Do not use `flatpak-builder` for iteration.
- Flatpak is **packaging for players only**: `python3 build-flatpak.py` when
  validating a package or when the user asks; it compiles inside the SDK.
- The whole tree (~5k functions / 42 `rc_*.c`) is rebuilt on every local build;
  it takes about a minute.
- The closing gate is `python3 tests/smoke.py` against the local binary. The
  packaged app can be checked with
  `OTOMEDIUS_SMOKE_TARGET=flatpak python3 tests/smoke.py`.
- Detailed recipes: load the `otomedius-build` skill.

## Context budget

- Build/test output goes to a **tmpfs** file (`/tmp` or `/dev/shm`), never the
  repository or another disk path, and is deleted after use. Report exit code,
  size and at most ~5 grepped lines; never paste full logs or images.
- Intermediate runs: `OTOMEDIUS_SMOKE_FRAMES=1200` or the no-render state gate
  `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100
  python3 tests/smoke.py` (the smoke forwards `OTOMEDIUS_*` into the Flatpak).
  The full 4700 rendered smoke only when closing.
- Read code with `grep -n` + ranges; jump through the BOOKLET index.

## Rules

- Original semantics first: REA/Ghidra, then the recompiled `rc_*.c`. Load the
  `otomedius-re` skill for the workflow and known addresses.
- The deterministic oracle is `tests/smoke.py` plus the frame counters. Never
  weaken it or edit it to make a change pass; ask the user. Background and
  sources: `docs/AGENTIC.md`.
- Surgical, self-explanatory diffs; no broad rebuilds without a reason.
- No game data in the repo.
- No commit/push without `TERMINAR` (or explicit user permission). The GitHub
  token is passed only through the environment + `GIT_ASKPASS`, never a file.
