#!/usr/bin/env python3
"""Launcher inside the Flatpak sandbox.

The game data lives read-only inside the Flatpak; the game wants to write its
bookkeeping files next to it, so work on a private copy in the sandbox's
writable data directory.
"""

import os
import shutil
import sys
from pathlib import Path

GAME_SRC = Path("/app/share/otomedius-recomp/game")
DATA_HOME = Path(
    os.environ.get(
        "XDG_DATA_HOME",
        Path.home() / ".var/app/io.github.nicobm.OtomediusRecomp/data",
    )
)
GAME_DIR = DATA_HOME / "otomedius"


def main():
    if not GAME_DIR.is_dir():
        GAME_DIR.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(GAME_SRC, GAME_DIR, symlinks=True)

    # The game opens "oto.ini"; the arcade dump ships the same file as
    # "otomedius.ini", so provide the name the game expects.
    if not (GAME_DIR / "oto.ini").is_file() and (GAME_DIR / "otomedius.ini").is_file():
        shutil.copyfile(GAME_DIR / "otomedius.ini", GAME_DIR / "oto.ini")

    # The cabinet artwork (bezel.png) arrived with a later dump revision.
    # Older installs already have GAME_DIR, so copy the art in when it is
    # missing; an existing file is left alone because the user may have
    # replaced it.
    if (GAME_SRC / "bezel.png").is_file() and not (GAME_DIR / "bezel.png").is_file():
        shutil.copyfile(GAME_SRC / "bezel.png", GAME_DIR / "bezel.png")

    # The intro movie is WMV3.  Its decoder lives in the runtime's
    # codecs-extra extension (mounted under /usr/lib/<arch>/codecs-extra).
    # The runtime puts that directory in the loader configuration, but the
    # base libavcodec comes first, so put it ahead explicitly.  Without the
    # extension the game still runs; the video simply never produces frames.
    codecs = Path("/usr/lib/x86_64-linux-gnu/codecs-extra/lib")
    if codecs.is_dir():
        current = os.environ.get("LD_LIBRARY_PATH")
        os.environ["LD_LIBRARY_PATH"] = str(codecs) + (":" + current if current else "")

    # Wayland only: the sandbox has no X11 socket, and this makes SDL fail
    # loudly instead of silently trying another video backend.
    os.environ.setdefault("SDL_VIDEODRIVER", "wayland")

    try:
        os.execv("/app/bin/otomedius-recomp", ["otomedius-recomp", str(GAME_DIR)])
    except OSError as exc:
        print("error: cannot start otomedius-recomp: %s" % exc, file=sys.stderr)
        raise SystemExit(1)


if __name__ == "__main__":
    main()
