---
name: Otomedius build
description: Build, regenerate, link and smoke-test the Otomedius Linux recompilation locally, package it as a Flatpak for players, find the game dump, and diagnose build errors.
---

# Building Otomedius

The repository has no game data. The dump is the user's own
(`otomedius.exe` sha256 `c55796ad…`) and is translated locally. Development and
tests use a **local build** with the host toolchain; the **Flatpak is only the
packaged build for people who play**, not the development loop.

## Find the dump

```sh
python3 tools/find_game.py --sha256-file recomp/exe.sha256 --output out/game.zip
```

It resolves `XDG_DOWNLOAD_DIR` / `XDG_DOCUMENTS_DIR` (localized names on
Fedora, e.g. `~/Documentos`) and verifies the executable hash.

## Development build and test (local)

```sh
python3 tests/build_local.py ["/path/to/dump"]   # -> out/dev/otomedius-recomp
python3 tests/smoke.py                           # runs that binary
```

`tests/build_local.py` resolves or extracts the dump (`out/game`), checks the
host toolchain (`cc`, pkg-config, SDL3/FreeType headers, capstone) and rebuilds
the whole tree with `tools/build_game.py` into `out/dev/`. A full rebuild is
about a minute on 12 cores. It prints the package command if something is
missing.

`tests/smoke.py` runs that local binary by default. It checks clean exit,
`DEMO state=5`, `mask220=00000000`, no `no recompiled code` and the native
thunk table. Use 4700 presents when closing and the cheap no-render gate for
intermediate work:

```sh
OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100 \
  python3 tests/smoke.py
```

Redirect the log to a **tmpfs** path (`/tmp` or `/dev/shm`) and delete it
after; never write logs into the repository. Report `rc`, size and a handful of
grepped lines.

Run the local binary directly:

```sh
./out/dev/otomedius-recomp ./out/game
```

## Packaging (Flatpak, for players)

Only when validating a package or when the user asks; do not use it for
iteration:

```sh
python3 build-flatpak.py ["/path/to/dump"]
flatpak run io.github.nicobm.OtomediusRecomp
```

It checks the dump hash, installs the Freedesktop runtime + SDK 26.08 when
missing, downloads the pinned capstone wheel into `flatpak/wheels/` (the build
sandbox has no network), runs `flatpak-builder` and installs through the local
`otomedius-local` remote. `python3 build-flatpak.py --deps` reports (and on
Fedora installs) the host dependencies and exits; on Fedora Atomic it prints
the toolbox recipe instead. The packaged app can be checked with
`OTOMEDIUS_SMOKE_TARGET=flatpak python3 tests/smoke.py`.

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
desktop/icon/metainfo, `VERSION`, `exe.sha256`). The same builder is what
`tests/build_local.py` calls with `--game/--gen/--obj/--bin`.

`-w` matches the shipping build. A full packaging run takes a few minutes: it
rebuilds SDL3 and the whole translation.

## Run and verify (Flatpak)

```sh
flatpak run io.github.nicobm.OtomediusRecomp

# headless, short
flatpak run --env=SDL_VIDEODRIVER=offscreen --env=SDL_AUDIODRIVER=dummy \
  --env=OTOMEDIUS_QUIT_AT=600 io.github.nicobm.OtomediusRecomp
```

The ~60 s intro movie is wall-clock; `OTOMEDIUS_NOMOVIE=1` skips it cleanly
(it exercises the DirectShow failure path fixed in BOOKLET §33). Its WMV3
decoder comes from the runtime's `codecs-extra` extension (the launcher
prepends it to `LD_LIBRARY_PATH`), so no host `ffmpeg` is involved.

## Known traps

- `oto.ini` vs `otomedius.ini`: the dump may ship only `otomedius.ini`; the
  read-only open of `oto.ini` is aliased in `native/win32_kernel32.c`.
- Rebuild everything when `native/x86rt.h` changes; never mix objects built
  against a different header.
- `OTOMEDIUS_BADTARGET=skip` reports missing functions instead of aborting.
- `OTOMEDIUS_LOADER_GUARD`, `OTOMEDIUS_CHKSUM` and similar switches are
  documented in `README.md`.
