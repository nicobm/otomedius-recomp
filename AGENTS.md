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

- Host: Fedora Workstation 45, GNOME VM. Use the **native** toolchain; ask the
  user to `sudo dnf install` anything missing (never toolbox/containers).
- Flatpak is **optional packaging only**: never build or test it in this
  environment; the native build is the development and test loop.
- Regenerate `rc_*.c` only if `native/x86rt.h` changes. Recompile only the
  touched files, then relink; the full tree is ~5k functions / 42 `rc_*.c`.
- `tests/smoke.sh` always with `SDL_AUDIODRIVER=dummy`; one hypothesis per run.
- Detailed recipes: load the `otomedius-build` skill.

## Context budget

- Build/test output goes to a **tmpfs** file (`/tmp` or `/dev/shm`), never the
  repository or another disk path, and is deleted after use. Report exit code,
  size and at most ~5 grepped lines; never paste full logs or images.
- Intermediate runs: `OTOMEDIUS_SMOKE_FRAMES=1200`, `OTOMEDIUS_QUIT_AT=600`, or
  the fast state gate `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5
  OTOMEDIUS_QUIT_STATE_HOLD=400`. The full 4700 rendered smoke only when
  closing.
- Read code with `grep -n` + ranges; jump through the BOOKLET index.

## Rules

- Original semantics first: REA/Ghidra, then the recompiled `rc_*.c`. Load the
  `otomedius-re` skill for the workflow and known addresses.
- The deterministic oracle is `tests/smoke.sh` plus the frame counters. Never
  weaken it or edit it to make a change pass; ask the user. Background and
  sources: `docs/AGENTIC.md`.
- Surgical, self-explanatory diffs; no broad rebuilds without a reason.
- No game data in the repo.
- No commit/push without `TERMINAR` (or explicit user permission). The GitHub
  token is passed only through the environment + `GIT_ASKPASS`, never a file.
