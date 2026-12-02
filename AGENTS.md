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

- Host: Fedora Workstation 45, GNOME VM. The release build is **Flatpak-only**:
  `python3 build-flatpak.py` runs `flatpak-builder`; the C compiler, SDL3,
  FreeType and capstone live in the Freedesktop SDK, so nothing is compiled on
  the host for the artifact (never toolbox/containers). The only host compile is
  the local test helper below.
- The whole tree (~5k functions / 42 `rc_*.c`) is regenerated and compiled
  inside the sandbox on every build; a full build takes a few minutes.
- Fast loop: `python3 tests/build_local.py` compiles `out/dev/otomedius-recomp`
  with the host toolchain (`cc`, SDL3/FreeType headers, capstone; a test helper,
  not the release build) and `OTOMEDIUS_BIN=out/dev/otomedius-recomp
  OTOMEDIUS_DIR=out/game python3 tests/smoke.py` runs it outside the sandbox.
- The closing gate is `tests/smoke.py` against the **installed Flatpak**, always
  with `SDL_AUDIODRIVER=dummy`; one hypothesis per run.
- Detailed recipes: load the `otomedius-build` skill.

## Context budget

- Build/test output goes to a **tmpfs** file (`/tmp` or `/dev/shm`), never the
  repository or another disk path, and is deleted after use. Report exit code,
  size and at most ~5 grepped lines; never paste full logs or images.
- Intermediate runs: `OTOMEDIUS_SMOKE_FRAMES=1200` or a no-render run (local:
  `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=400`;
  Flatpak: `flatpak run --env=...`). The full 4700 rendered smoke only when
  closing.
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
