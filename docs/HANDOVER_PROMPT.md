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
- Last work: per-model `.x` store + dynamic containers. The attract now parses
  and keeps **12 models** (player + 11 extras, 2–8 frames each) without
  crashing; drawing the extras in the scene is the next step (BOOKLET §20).
- Open: scene walk for stage/enemy containers, engine material→texture mapping,
  replay RNG overlay (`0x42F6A0` draws `"REPLAY RAND ERROR %d/%d"`), long
  warning text.

## Build (local; the game is small, keep builds cheap)

The default build is native and one-shot:

```sh
./build-game-native.sh ["/path/to/dump"]
```

It checks the dump hash, regenerates `recomp/gen`, compiles `native/` +
`rc_*.c` and links `out/otomedius-recomp`. Never build or test the Flatpak
here; it is optional packaging. The dump is found automatically by
`python3 tools/find_game.py` (XDG Downloads/Documents, localized names
included). The host is Fedora Workstation with the native toolchain: ask the
user to install anything missing with `sudo dnf install` (gcc,
pkgconf-pkg-config, SDL3-devel, freetype-devel, python3-capstone). Do not use
toolbox or containers.

Generate (`recomp/gen`) and compile with the three `build-commands` of
`io.github.nicobm.OtomediusRecomp.json`. Full tree: ~5k functions, 42
`rc_*.c`; a clean build is a couple of minutes on 12 cores. **For a one-file
change, recompile only that object and relink** (or let the Flatpak build do
the full tree). Regenerate `rc_*.c` only if `native/x86rt.h` changes.

Smoke test:

```sh
OTOMEDIUS_BIN=../.work/obj/otomedius-recomp OTOMEDIUS_DIR=../.work/oto \
  OTOMEDIUS_SMOKE_LOG=/tmp/opencode/smoke.log sh tests/smoke.sh
```

Always `SDL_AUDIODRIVER=dummy`; one short hypothesis per run; grep the log.

## Rules

- Use REA/Ghidra first for original semantics; otherwise `grep` the recompiled
  `rc_*.c`. No guessing from logs.
- English for code, comments, docs and commits; Spanish with the user.
- Surgical diffs, no full rebuilds or smoke runs without a hypothesis.
- No images or full logs in context. Build/test output goes to a **tmpfs**
  path (`/tmp` or `/dev/shm`) and is deleted after use; never write logs into
  the repository. Report exit code, size and at most ~5 grepped lines.
  Intermediate runs use `OTOMEDIUS_SMOKE_FRAMES=1200` / `OTOMEDIUS_QUIT_AT`;
  the full 4700 only when closing. Every huge log printed once is re-sent on
  every later turn.
- No commit/push without `TERMINAR`.

## Next steps

1. Make the scene walk draw the stage/enemy containers (they are parsed and
   mapped now; the attract still reports only the player's 6 meshes).
2. Engine material→texture and material alpha (§14.7).
3. Replay RNG overlay (compare the CRT `rand` sequence; draw path above).
4. Long warning text and boot logos.
