# Otomedius (Arcade) — next-session prompt

Paste this file as the first message. Canonical log: `docs/BOOKLET.md` (read
the index, then §0, §16 and the latest session §28). Repo:
`~/Proyectos/otomedius-recomp`, branch `master`.

## State (verified 2026-12-01)

- Static AOT recompilation of `otomedius.exe` (sha256 `c55796ad…`) to native
  Linux x86-64. No game data in the repo.
- Boots end to end: Konami logo → eAMUSE logo → warning → intro → title →
  attract with `CGameMan` state 5. Player model drawn and textured; 2D HUD works.
- Logos render straight (2D quad repair, §26). The intro plays when the host
  `ffmpeg` has WMV3 and is skipped automatically when it has not (§27); its
  audio reaches SDL (verified from a PCM dump of the final stream).
- `tests/smoke.sh` (4700 presents, dummy audio): **PASS**.
- Open: the post-attract scene is rasteriser-bound (~99 `DrawPrimitiveUP` per
  frame with huge bounds → `OTOMEDIUS_TIMING=1`), gameplay start has not been
  reached, the scene walk still draws only the player's containers (the store
  keeps 12 models), the engine material→texture mapping, the replay RNG overlay
  (`0x42F6A0` draws `"REPLAY RAND ERROR %d/%d"`) and the long warning text.
- Just fixed, **not yet gated**: `fstp st(i)` copied to the wrong x87 slot
  (§28.4). `native/x86rt.c` changed; recompile `x86rt.o`, relink, then run the
  fast state gate and the 4700 smoke on an idle machine. While gating, print
  the logo quad (`OTOMEDIUS_DRAWDBG=1`): if its bottom-right x is now 1152
  instead of 2432 the quad is correct by itself and the §26 repair can be
  narrowed (it is a broad rectangle-UV heuristic today).
- Also **not yet built**: the system switches (§4.17). `F1` should open the
  game's test mode (INPUT CHECK), `F2` should grant a service credit, `F3`
  reports the coin mech. `pad_state_t` gained `test/service/coinmech`, filled
  in `platform_sdl.c` and written to status buffer `+0x10` in `avs.c`.
- `OTOMEDIUS_EMPTY_ROOT=1` fixes the count=0 model hierarchy (0 heap errors,
  `mask220` stays 0) but exposes the post-attract stall, so it is still opt-in.

## Build (local; the game is small, keep builds cheap)

The default build is native and one-shot:

```sh
./build-game-native.sh ["/path/to/dump"]
```

It prints every dependency with its version (and whether `ffmpeg` has WMV3),
checks the dump hash, regenerates `recomp/gen`, compiles `native/` + `rc_*.c`
and links `out/otomedius-recomp`. Never build or test the Flatpak here; it is
optional packaging (`./build-game-flatpak.sh --deps` only reports its host
dependencies). The dump is found automatically by `python3 tools/find_game.py`
(XDG Downloads/Documents, localized names included). Missing packages are
installed through `as_root`: `pkexec` (GNOME password dialog) in a graphical
session, sudo in the terminal, `OTOMEDIUS_TERMINAL_SUDO=1` to force the latter.
Do not use toolbox or containers.

Generate (`recomp/gen`) and compile with the three `build-commands` of
`io.github.nicobm.OtomediusRecomp.json`. Full tree: ~5k functions, 42
`rc_*.c`; a clean build is a couple of minutes on 12 cores. **For a one-file
change, recompile only that object and relink**. Regenerate `rc_*.c` only if
`native/x86rt.h` changes.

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
  every later turn. The fast state gate is `OTOMEDIUS_NORENDER=1
  OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=400`.
- No commit/push without `TERMINAR` or explicit user permission.

## Next steps

1. Reduce the post-attract raster cost (find which primitives need full-screen
   bounds; `OTOMEDIUS_TIMING=1` names the slow presents), then try
   `OTOMEDIUS_EMPTY_ROOT=1` again and reach gameplay start.
2. Make the scene walk draw the stage/enemy containers (they are parsed and
   mapped now; the attract still reports only the player's 6 meshes).
3. Engine material→texture and material alpha (§14.7).
4. Replay RNG overlay (compare the CRT `rand` sequence; draw path above).
5. Long warning text.
