# Building the Flatpak

`build-flatpak.py` is **the** build: it compiles the game inside the
Freedesktop SDK and installs it as a Flatpak, so the artifact is never built on
the host (only the optional `tests/build_local.py` test helper compiles there).
See the main [`README.md`](README.md) for the project tour. It needs `flatpak`,
`flatpak-builder` and `python3` (which also downloads the build wheel), plus
your own copy of the Otomedius dump. The build never installs packages on the
host (only `--deps` can, on Fedora with dnf) and never uses Toolbx.

## Prerequisites

- `flatpak` and `flatpak-builder` installed on the host. If they are missing,
  the script prints the package-manager command for the detected distribution
  and exits.

  On Fedora Atomic (Silverblue, Bazzite, ...) `flatpak-builder` cannot be
  layered with dnf. Prepare a toolbox yourself and run the script inside it:

  ```sh
  toolbox create --assumeyes --container otomedius-recomp
  toolbox enter --container otomedius-recomp
  sudo dnf install flatpak flatpak-builder
  ```

- The Freedesktop runtime and SDK 26.08. `build-flatpak.py` installs them
  automatically with `flatpak install -y` if they are missing. To install them
  manually instead:

  ```sh
  flatpak install -y flathub \
      org.freedesktop.Platform//26.08 org.freedesktop.Sdk//26.08
  ```

  If you prefer a per-user install, add Flathub to your user installation
  first and use `flatpak install -y --user flathub ...`.

- Your own game dump: a `.zip`, `.rar` or `.7z` archive, or the extracted
  folder with `otomedius.exe` and `Data/`. With no argument,
  `build-flatpak.py` searches the XDG Downloads and Documents folders.
  Reading RAR/7z needs `bsdtar`, `unrar` or `7z`; ZIP needs nothing extra.
- `python3` for the first build: the script downloads the capstone wheel into
  `flatpak/wheels/` with the standard library. No source snapshot is needed.

## Packages per distribution

| Distribution | Command |
|---|---|
| Fedora Workstation | `sudo dnf install flatpak flatpak-builder python3` |
| Debian / Ubuntu / Mint / Pop!_OS | `sudo apt update && sudo apt install flatpak flatpak-builder python3` |
| Arch / Manjaro / EndeavourOS | `sudo pacman -S flatpak flatpak-builder python` |
| openSUSE | `sudo zypper install flatpak flatpak-builder python3` |
| Alpine | `sudo apk add flatpak flatpak-builder python3` |
| Void | `sudo xbps-install -S flatpak flatpak-builder python3` |

## Build

From the repository root:

```sh
python3 build-flatpak.py
```

To check (and, on Fedora, install) the host dependencies without building,
run:

```sh
python3 build-flatpak.py --deps
```

It prints the versions it found and exits. Root installs use `pkexec` (GNOME
password dialog) when a graphical session is available, otherwise sudo.

With no argument the script searches the XDG Downloads and Documents folders
for a `.zip`, `.rar` or `.7z`, looks inside for `otomedius.exe`, checks its
SHA-256 against [`recomp/exe.sha256`](recomp/exe.sha256) and writes the
normalized `game.zip` the manifest expects. You can also pass the dump
explicitly. Spaces are fine without quotes (the script joins the words again),
but quote or escape shell metacharacters such as the parentheses and brackets
in dump names:

```sh
python3 build-flatpak.py "/path/to/your/otomedius.zip"
python3 build-flatpak.py /path/to/Otomedius.rar
python3 build-flatpak.py "Otomedius (2008-04-18)(JPN)[Konami PC][TP].zip"
```

An existing `game.zip` is reused while its executable hash matches, so the
dump is not copied again on every build. Pass another dump or delete
`game.zip` to make the script search from scratch.

A cold build takes a few minutes on a modern machine (the recompiler produces
roughly 45 MB of C, which the SDK compiles with `-O2`).

The result is exported to the persistent `repo/` directory (ignored by git) and
installed for the current user through a single local remote called
`otomedius-local`. The remote is left **disabled**: the app is built locally,
so `flatpak update` has nothing to fetch and stays quiet, even if you later
move or delete the checkout. **To update the app, run
`python3 build-flatpak.py` again**; it rebuilds and reinstalls from the local
repository.

`flatpak-builder` splits the debug symbols of the binary into a separate
`io.github.nicobm.OtomediusRecomp.Debug` runtime. It is **not** needed to play:
the script does not install it and removes one left by an older build, so it
does not appear as a pinned runtime in `flatpak uninstall --unused`. If you
want the symbols for `gdb`, run `python3 build-flatpak.py --debug`.

If you prefer to run `flatpak-builder` by hand, make sure `flatpak/wheels/`
contains the capstone wheel first (run `python3 build-flatpak.py` once, or
download it from the URL in the script), then:

```sh
python3 tools/find_game.py --sha256-file recomp/exe.sha256 \
    --output game.zip "/path/to/your/otomedius.zip"
flatpak-builder --user --force-clean --disable-rofiles-fuse --repo=repo \
    build-dir io.github.nicobm.OtomediusRecomp.json
flatpak remote-add --user --if-not-exists --no-gpg-verify --no-use-for-deps \
    otomedius-local "file://$PWD/repo"
flatpak install --user --reinstall otomedius-local \
    io.github.nicobm.OtomediusRecomp//master
flatpak remote-modify --user --disable otomedius-local
```

## Testing

The smoke test runs two targets with the same checks. The **final gate** is the
installed app, because that is exactly what a user runs:

```sh
python3 tests/smoke.py                     # 4700 presents, ~5 min
OTOMEDIUS_SMOKE_FRAMES=1200 python3 tests/smoke.py
```

It runs `flatpak run` with `--env=SDL_AUDIODRIVER=dummy
--env=SDL_VIDEODRIVER=offscreen --env=OTOMEDIUS_BOOTDBG=1
--env=OTOMEDIUS_QUIT_AT=<frames>`, writes the app log to
`/tmp/opencode/otomedius-smoke.log` and checks a clean exit, `DEMO state=5`,
`mask220=00000000`, no `no recompiled code` and an unexhausted native-thunk
table.

For a fast loop outside the sandbox, `tests/build_local.py` compiles the same
sources with the host toolchain into `out/dev/` (it needs `cc`, `pkg-config`,
the SDL3/FreeType development files and capstone) and the smoke test takes the
binary and the dump by path:

```sh
python3 tests/build_local.py
OTOMEDIUS_BIN=out/dev/otomedius-recomp OTOMEDIUS_DIR=out/game \
  python3 tests/smoke.py
```

The local build is a test helper only; `build-flatpak.py` remains the release
build.

## Troubleshooting

* `flatpak update` reports `No se encontró la ref.
  «app/io.github.nicobm.OtomediusRecomp/x86_64/master» en el remoto
  otomediusrecomp-origin` (or `debug-origin`), or `Unable to update ...:
  Remote "..." not found`: this comes from an install made by an older
  `build-flatpak.py`, which used `flatpak-builder --install`. That command
  creates throw-away `*-origin` remotes pointing at the repository of one
  particular build, so they break as soon as the checkout moves or the
  repository is rebuilt elsewhere. Run `python3 build-flatpak.py` again: it
  reinstalls the app from `otomedius-local` and only then deletes the old
  `*-origin` remotes (in that order, so nothing is left pointing at a deleted
  remote). Deleting the old remotes by hand without reinstalling first makes
  `flatpak update` fail with `Remote ... not found` for the installed refs.

  If you only want to clean up without rebuilding, reinstall from the existing
  `repo/` first, then remove the remotes:

  ```sh
  flatpak remote-add --user --if-not-exists --no-gpg-verify \
      --no-use-for-deps otomedius-local "file://$PWD/repo"
  flatpak install --user --reinstall otomedius-local \
      io.github.nicobm.OtomediusRecomp//master
  flatpak remote-modify --user --disable otomedius-local
  flatpak remote-delete --user --force otomediusrecomp-origin
  flatpak remote-delete --user --force debug-origin
  ```

  `flatpak remotes` hides disabled remotes, so `otomedius-local` only shows up
  there with `flatpak remotes --show-disabled`.

## What the sandbox can and cannot do

The manifest uses only these permissions:

```json
"finish-args": [
    "--socket=wayland",
    "--socket=pulseaudio",
    "--device=dri",
    "--device=input",
    "--nofilesystem=home",
    "--nofilesystem=host",
    "--unshare=network"
]
```

* **Display**: **Wayland only**. There is no X11 socket and no XWayland
  fallback; the launcher sets `SDL_VIDEODRIVER=wayland`.
* **Presentation backend**: Vulkan on bare metal, OpenGL (virgl) inside a
  GNOME Boxes/QEMU VM; `OTOMEDIUS_RENDERER` overrides it.
* **GPU**: the DRM device only.
* **Input**: `/dev/input` (gamepads, keyboards).
* **Audio**: the PulseAudio socket.
* **No access** to your home directory, to the host filesystem or to the
  network.

On first start the launcher copies the game data into the application's own
writable directory
(`~/.var/app/io.github.nicobm.OtomediusRecomp/data/otomedius`) because the
game writes its bookkeeping files next to the data. That directory is the only
thing the application can write.

## The build itself has no network

`flatpak-builder` runs the build in a sandbox without network access. The only
downloaded items are:

* SDL3 3.4.20, pinned by SHA-256 in the manifest;
* the `capstone` wheel, downloaded by `build-flatpak.py` into
  `flatpak/wheels/` (ignored by git).

## Uninstall

```sh
flatpak uninstall io.github.nicobm.OtomediusRecomp
flatpak remote-delete --user --force otomedius-local
rm -rf ~/.var/app/io.github.nicobm.OtomediusRecomp
rm -rf repo/
```

The `otomedius-local` remote and the `repo/` directory are only used by
`python3 build-flatpak.py`; the remote is disabled, so `flatpak update` does not
need them.
