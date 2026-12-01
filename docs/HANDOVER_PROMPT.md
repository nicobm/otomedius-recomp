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
- `tests/smoke.sh` (4700 presents, dummy audio): **PASS** (last full run
  before this session's changes; the 4700 smoke after them is still pending).
- **Reaches Stage 01** (§29): with `OTOMEDIUS_EMPTY_ROOT=1` and the cabinet
  auto-input (`AUTOCOIN=1 AUTOSTART=1`) the game leaves the attract at ~present
  6840, loads `Stage01.pak`, `stage1.xwb` and both boss `.xwb`, and draws stage
  models. No heap errors on that path.
- Open: the software rasteriser does ~11 fps with `px≈1.5M` per frame (§29.3);
  two `xof 0303txt` models are still unparsed; the first rendered attempt
  aborted on a NULL function pointer (`0x464F73 -> 0x42F5C0 -> 0x43A054`,
  §29.4) with the old parser; engine material→texture mapping; the replay RNG
  overlay (`REPLAY RAND ERROR` comes from the `0x405F80` verification of
  `rand() & 0xF000`, §4.17); long warning text.
- Fixed and gated this session: `fstp st(i)` (§28.4) — the fast state gate
  passes and the build with it is the current `out/otomedius-recomp`; the 4700
  smoke is still pending. `native/x86rt.c` only, no `rc_*.c` regeneration.
- Built but not exercised: the system switches (§4.17). `F1` should open the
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

1. Look at the stage: render a frame around present 6500-6900 and check what is
   missing or misplaced (the `.x` models now load; two text ones do not).
2. Fix the NULL jump of §29.4 (it is not the renderer: a no-render stage run
   aborts at ~present 9720). Start with `OTOMEDIUS_BADTARGET=skip` to get the
   caller and `OTOMEDIUS_LOG=2` to catch `x86: IMBALANCE ret at …`.
3. Performance: the rasteriser is the wall (~11 fps, `px≈1.5M`). Incremental
   edge functions, one reciprocal per triangle, flat/opaque fast path; measure
   with `OTOMEDIUS_TIMING=1` and the frame stats.
4. Engine material→texture and material alpha (§14.7).
5. Replay RNG overlay: make the CRT `rand()` sequence match the one that
   recorded the attract replay (§4.17).
6. Long warning text.
