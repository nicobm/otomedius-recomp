#!/usr/bin/env python3
"""Install the built app into the Flatpak build root (/app) inside the sandbox.

The manifest calls this after tools/build_game.py.  It replaces the `mkdir -p`
/ `install -D` / `cp -a` commands the manifest used to run, so the Flatpak
`build-commands` contain no shell any more.
"""

import os
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP = Path("/app")
BIN = APP / "bin"
SHARE = APP / "share"
GAME_SHARE = SHARE / "otomedius-recomp"
APP_ID = "io.github.nicobm.OtomediusRecomp"

EXECUTABLES = (
    (ROOT / "out" / "otomedius-recomp", BIN / "otomedius-recomp", 0o755),
    (ROOT / "flatpak" / "otomedius-recomp-launch.py", BIN / "otomedius-recomp-launch.py", 0o755),
)

DATA_FILES = (
    (ROOT / "VERSION", GAME_SHARE / "VERSION", 0o644),
    (ROOT / "recomp" / "exe.sha256", GAME_SHARE / "exe.sha256", 0o644),
    (
        ROOT / "flatpak" / (APP_ID + ".desktop"),
        SHARE / "applications" / (APP_ID + ".desktop"),
        0o644,
    ),
    (
        ROOT / "flatpak" / (APP_ID + ".svg"),
        SHARE / "icons" / "hicolor" / "scalable" / "apps" / (APP_ID + ".svg"),
        0o644,
    ),
    (
        ROOT / "flatpak" / (APP_ID + ".metainfo.xml"),
        SHARE / "metainfo" / (APP_ID + ".metainfo.xml"),
        0o644,
    ),
)


def die(message):
    print("error: %s" % message, file=sys.stderr)
    raise SystemExit(1)


def install_file(source, target, mode):
    if not source.is_file():
        die("missing %s" % source)
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)
    os.chmod(target, mode)


def main():
    for source, target, mode in EXECUTABLES:
        install_file(source, target, mode)

    game = ROOT / "data"
    if not game.is_dir():
        die("missing %s (the manifest extracts the dump there)" % game)
    GAME_SHARE.mkdir(parents=True, exist_ok=True)
    shutil.copytree(game, GAME_SHARE / "game", dirs_exist_ok=True, symlinks=True)

    for source, target, mode in DATA_FILES:
        install_file(source, target, mode)

    print("Installed %s into %s" % (APP_ID, APP))


if __name__ == "__main__":
    main()
