---
name: Otomedius build
description: Build, regenerate, link and smoke-test the Otomedius Linux recompilation (Flatpak only), find the game dump, and diagnose build errors.
---

# Building Otomedius

The repository has no game data. The dump is the user's own
(`otomedius.exe` sha256 `c55796ad…`) and is translated locally. The port builds
**only as a Flatpak**: the C compiler, SDL3, FreeType and capstone live in the
Freedesktop SDK, so the host needs no development packages.

## Find the dump

```sh
python3 tools/find_game.py --sha256-file recomp/exe.sha256 --output /tmp/opencode/game.zip
```

It resolves `XDG_DOWNLOAD_DIR` / `XDG_DOCUMENTS_DIR` (localized names on
Fedora, e.g. `~/Documentos`) and verifies the executable hash.

## One-shot build (the only build)

```sh
python3 build-flatpak.py ["/path/to/dump"]     # finds the dump, builds and installs the app
flatpak run io.github.nicobm.OtomediusRecomp
```

It checks the dump hash, installs the Freedesktop runtime + SDK 26.08 when
missing, downloads the pinned capstone wheel into `flatpak/wheels/` (the build
sandbox has no network), runs `flatpak-builder` and installs through the local
`otomedius-local` remote. `python3 build-flatpak.py --deps` reports (and on
Fedora installs) the host dependencies and exits; on Fedora Atomic it prints
the toolbox recipe instead.

The sandbox build below runs inside the SDK; the only host compile is the
optional fast test build further down.

## What the sandbox build does

The manifest runs two Python programs. `tools/build_game.py`:

1. recompiles `data/otomedius.exe` into `recomp/gen` with
   `tools/recomp/recomp.py` (~5k functions in 42 `rc_*.c`, capstone 5.x),
2. compiles `native/` and the generated `rc_*.c`, one `cc` per file in
   parallel (equivalent to these commands, with the pkg-config output
   expanded), and
3. links `out/otomedius-recomp`:

```sh
cc -O2 -std=c11 -w -Inative $(pkg-config --cflags sdl3 freetype2) -c native/x.c -o out/obj/x.o
cc -O2 -std=c11 -w -Inative -c recomp/gen/rc_000.c -o out/obj/rc_000.o
cc -O2 -o out/otomedius-recomp out/obj/*.o -lm -lpthread $(pkg-config --libs sdl3 freetype2)
```

Then `tools/install_app.py` stages `/app` (binary, launcher, game data,
desktop/icon/metainfo, `VERSION`, `exe.sha256`).

`-w` matches the shipping build. A full build takes a few minutes: it rebuilds
SDL3 and the whole translation each time.

## Fast local test build (outside the sandbox)

For iteration without reinstalling the Flatpak, compile a test binary with the
host toolchain into `out/dev/` (this is the only host compile; it needs `cc`,
pkg-config, SDL3/FreeType headers and capstone and is not the release build):

```sh
python3 tests/build_local.py
OTOMEDIUS_BIN=out/dev/otomedius-recomp OTOMEDIUS_DIR=out/game \
  python3 tests/smoke.py
```

`tests/smoke.py` runs the installed Flatpak when OTOMEDIUS_BIN/OTOMEDIUS_DIR
are not set, and the local binary when they are. The closing gate is always the
installed Flatpak.

## Run and verify

```sh
flatpak run io.github.nicobm.OtomediusRecomp

# headless, short
flatpak run --env=SDL_VIDEODRIVER=offscreen --env=SDL_AUDIODRIVER=dummy \
  --env=OTOMEDIUS_QUIT_AT=600 io.github.nicobm.OtomediusRecomp
```

Smoke test (installed app, or a local binary via OTOMEDIUS_BIN/OTOMEDIUS_DIR;
checks clean exit, `DEMO state=5`, `mask220=00000000`, no `no recompiled code`,
thunk table not exhausted):

```sh
OTOMEDIUS_SMOKE_FRAMES=1200 python3 tests/smoke.py
```

Use 1200 for intermediate checks and 4700 only when closing. Redirect the log
to a **tmpfs** path (`/tmp` or `/dev/shm`) and delete it after; never write
logs into the repository. Report `rc`, size and a handful of grepped lines.

`OTOMEDIUS_NORENDER=1` skips rasterisation/presentation for fast state checks;
the closing smoke must render. A fast state run stops by game state, not by
present count:

```sh
flatpak run --env=SDL_VIDEODRIVER=offscreen --env=SDL_AUDIODRIVER=dummy \
  --env=OTOMEDIUS_NORENDER=1 --env=OTOMEDIUS_QUIT_STATE=5 \
  --env=OTOMEDIUS_QUIT_STATE_HOLD=400 io.github.nicobm.OtomediusRecomp
```

The ~60 s intro movie still runs (it is wall-clock); `OTOMEDIUS_NOMOVIE=1`
crashes the boot, so do not use it. Its WMV3 decoder comes from the runtime's
`codecs-extra` extension (the launcher prepends it to `LD_LIBRARY_PATH`), so no
host `ffmpeg` is involved.

## Known traps

- `oto.ini` vs `otomedius.ini`: the dump may ship only `otomedius.ini`; the
  read-only open of `oto.ini` is aliased in `native/win32_kernel32.c`.
- The sandbox build always starts from scratch, so stale objects are never
  mixed; do not hand-link objects built against a different `x86rt.h`.
- `OTOMEDIUS_BADTARGET=skip` reports missing functions instead of aborting.
- `OTOMEDIUS_LOADER_GUARD`, `OTOMEDIUS_CHKSUM` and similar switches are
  documented in `README.md`.
