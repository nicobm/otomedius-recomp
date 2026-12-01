---
name: Otomedius build
description: Build, regenerate, link and smoke-test the Otomedius Linux recompilation (native toolchain or Flatpak), find the game dump, and diagnose build errors.
---

# Building Otomedius

The repository has no game data. The dump is the user's own
(`otomedius.exe` sha256 `c55796ad…`) and is translated locally.

## Find the dump

```sh
python3 tools/find_game.py --sha256-file recomp/exe.sha256 --output /tmp/opencode/game.zip
```

It resolves `XDG_DOWNLOAD_DIR` / `XDG_DOCUMENTS_DIR` (localized names on
Fedora, e.g. `~/Documentos`) and verifies the executable hash.

## Generate the recompiled C

Only needed the first time or after `native/x86rt.h` changes:

```sh
python3 tools/recomp/recomp.py --exe <dump>/otomedius.exe \
    --out ../.work/gen --expect-sha256 "$(cat recomp/exe.sha256)"
```

Produces ~5k functions in 42 `rc_*.c` (capstone 5.x). Set
`PYTHONPATH=../.work/pylib` only if capstone is not installed system-wide.

The intro movie is WMV3. Whether the installed ffmpeg has the WMV3 decoder
depends on the distribution's build (Fedora's ffmpeg-free omits it for patent
reasons; Debian/Arch usually include it). If it is missing the port skips the
intro automatically. The build script detects the decoder and offers the
distro's ffmpeg install; on Fedora it offers ffmpeg-free (skip) or the full
RPM Fusion one (play). WMV3/VC-1 may carry patent terms.

## One-shot native build (default)

```sh
./build-game-native.sh ["/path/to/dump"]
```

It checks the dump hash, regenerates `recomp/gen`, compiles `native/` and
`rc_*.c`, and links `out/otomedius-recomp`. On Fedora, when the build packages
are missing and the script runs in a terminal, it installs them. In a graphical
session it uses `pkexec`, so the password is entered in GNOME's polkit dialog;
otherwise sudo prompts in the terminal (`OTOMEDIUS_TERMINAL_SUDO=1` forces
that). A non-interactive run prints the command instead. Use the manual steps
below only when iterating on a single file.

## Compile and link (native, fast path)

The three `build-commands` of
`io.github.nicobm.OtomediusRecomp.json` are the contract:

```sh
cc -O2 -std=c11 -w -Inative $(pkg-config --cflags sdl3 freetype2) -c native/x.c -o ../.work/obj/x.o
cc -O2 -std=c11 -w -Inative -c ../.work/gen/rc_000.c -o ../.work/obj/rc_000.o
cc -O2 -o ../.work/obj/otomedius-recomp ../.work/obj/*.o -lm -lpthread $(pkg-config --libs sdl3 freetype2)
```

Recompile only the touched native objects and relink. `-w` matches the
shipping build; use `-Wall` on a single file only when hunting a defect.

## Run and verify

```sh
cd ../.work/oto
SDL_VIDEODRIVER=offscreen SDL_AUDIODRIVER=dummy \
  OTOMEDIUS_QUIT_AT=600 ../.work/obj/otomedius-recomp .
```

Smoke test (checks clean exit, `DEMO state=5`, `mask220=00000000`, no
`no recompiled code`, thunk table not exhausted):

```sh
OTOMEDIUS_SMOKE_FRAMES=1200 SDL_AUDIODRIVER=dummy sh tests/smoke.sh
```

Use 1200 for intermediate checks and 4700 only when closing. Redirect the log
to a **tmpfs** path (`/tmp` or `/dev/shm`) and delete it after; never write
logs into the repository. Report `rc`, size and a handful of grepped lines.
`OTOMEDIUS_NORENDER=1` skips rasterisation/presentation for fast state checks;
the closing smoke must render. A fast state run stops by game state, not by
present count:

```sh
OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=400 \
  SDL_VIDEODRIVER=offscreen SDL_AUDIODRIVER=dummy ../.work/obj/otomedius-recomp .
```

The ~60 s intro movie still runs (it is wall-clock); `OTOMEDIUS_NOMOVIE=1`
crashes the boot, so do not use it.

## Optional Flatpak (packaging)

Packaging only: do not build or test the Flatpak on Fedora Workstation; the
native build is the development and test loop.

```sh
./build-game-flatpak.sh            # finds the dump, builds and installs the app
flatpak run io.github.nicobm.OtomediusRecomp
```

## Known traps

- `oto.ini` vs `otomedius.ini`: the dump may ship only `otomedius.ini`; the
  read-only open of `oto.ini` is aliased in `native/win32_kernel32.c`.
- Mixed objects: never link objects built against a different `x86rt.h`.
- `OTOMEDIUS_BADTARGET=skip` reports missing functions instead of aborting.
- `OTOMEDIUS_LOADER_GUARD`, `OTOMEDIUS_CHKSUM` and similar switches are
  documented in `README.md`.
