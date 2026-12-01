# Otomedius (Arcade) — next-session prompt

Paste this file as the first message. Canonical log: `docs/BOOKLET.md` (read
the index, then §0, §16 and the latest session §19). Repo:
`~/Proyectos/otomedius-recomp`, branch `master`.

## State (verified 2026-12-01)

- Static AOT recompilation of `otomedius.exe` (sha256 `c55796ad…`) to native
  Linux x86-64. No game data in the repo.
- Boots end to end: Konami logo → eAMUSE → warning → intro → title → attract
  with `CGameMan` state 5. Player model drawn and textured; 2D HUD works.
- `tests/smoke.sh` (4700 presents, dummy audio): **PASS**.
- Last fix: dumps that ship `otomedius.ini` and no `oto.ini` now boot (read-only
  alias in `win32_kernel32.c`, BOOKLET §19).
- Open: engine material→texture mapping, per-model `.x` for stage/enemies,
  replay RNG overlay (`0x42F6A0` draws `"REPLAY RAND ERROR %d/%d"`), long
  warning text.

## Build (local; the game is small, keep builds cheap)

The dump is found automatically by `python3 tools/find_game.py` (XDG
Downloads/Documents, localized names included). If the host has no compiler,
use a container: `toolbox create --assumeyes --container otomedius-build` and
`toolbox run --container otomedius-build -- sudo dnf install -y gcc
pkgconf-pkg-config SDL3-devel freetype-devel python3-capstone`.

Generate (`recomp/gen`) and compile with the three `build-commands` of
`io.github.nicobm.OtomediusRecomp.json`. Full tree: ~5k functions, 42
`rc_*.c`; a clean build is a couple of minutes on 12 cores. **For a one-file
change, recompile only that object and relink** (or let the Flatpak build do
the full tree). Regenerate `rc_*.c` only if `native/x86rt.h` changes.

Smoke test:

```sh
toolbox run --container otomedius-build -- env \
  OTOMEDIUS_BIN=../.work/obj/otomedius-recomp OTOMEDIUS_DIR=../.work/oto \
  OTOMEDIUS_SMOKE_LOG=/tmp/opencode/smoke.log sh tests/smoke.sh
```

Always `SDL_AUDIODRIVER=dummy`; one short hypothesis per run; grep the log.

## Rules

- Use REA/Ghidra first for original semantics; otherwise `grep` the recompiled
  `rc_*.c`. No guessing from logs.
- English for code, comments, docs and commits; Spanish with the user.
- Surgical diffs, no full rebuilds or smoke runs without a hypothesis.
- No images or full logs in context; report exit codes, hashes and sizes.
- No commit/push without `TERMINAR`.

## Next steps

1. Engine material→texture and material alpha (§14.7).
2. Per-model `.x` store + dynamic container table for stage/enemies.
3. Replay RNG overlay (compare the CRT `rand` sequence; draw path above).
4. Long warning text and boot logos.
