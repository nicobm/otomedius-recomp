#!/usr/bin/env python3
"""Build a local copy of the game for tests, outside the Flatpak.

This is a development helper, not the project build: the release artifact is
still the Flatpak (`python3 build.py`).  It builds the same Rust crates with
the host toolchain into `out/dev/`, so `agent_tools/verify_binary.py` can run
the binary directly without reinstalling the app.

    python3 agent_tools/build_local.py ["/path/to/dump"]
    OTOMEDIUS_BIN=out/dev/otomedius-recomp OTOMEDIUS_DIR=out/game \
        python3 agent_tools/verify_binary.py

The host needs a system linker, used only to link the Rust static
libraries), `pkg-config`, the SDL3 and FreeType libraries and the capstone
Python module; the script prints the package-manager command when something is
missing.  The dump is the same one the Flatpak build uses.
"""

import argparse
import os
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

import memguard

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "out"
DEV = OUT / "dev"
GEN = DEV / "gen"
OBJ = DEV / "obj"
BIN = DEV / "otomedius-recomp"
SHA256_FILE = ROOT / "agent_tools" / "exe.sha256"
FIND_GAME = ROOT / "agent_tools" / "find_game.py"
BUILD = ROOT / "agent_tools" / "build_game.py"

HINTS = (
    ("dnf", "sudo dnf group install \"Development Tools\" && sudo dnf install pkgconf-pkg-config SDL3-devel freetype-devel python3-capstone"),
    ("apt", "sudo apt install build-essential pkg-config libsdl3-dev libfreetype-dev python3-capstone"),
    ("pacman", "sudo pacman -S base-devel pkgconf sdl3 freetype2 python-capstone"),
    ("zypper", "sudo zypper install -t pattern devel_basis && sudo zypper install pkg-config sdl3-devel freetype2-devel python3-capstone"),
)


def say(*parts):
    print(*parts, flush=True)


def die(message):
    print("error: %s" % message, file=sys.stderr)
    raise SystemExit(1)


def have(command):
    return shutil.which(command) is not None


def first_line(text):
    lines = [line for line in text.splitlines() if line.strip()]
    return lines[0] if lines else ""


def query(command):
    result = subprocess.run(command, text=True, capture_output=True)
    return result.stdout.strip() if result.returncode == 0 else None


def capstone_version():
    try:
        import capstone
    except Exception:
        return None
    return str(getattr(capstone, "__version__", "unknown"))


def dependency_report():
    say("Host test toolchain:")
    say("  %-10s %s" % ("linker", first_line(query(["cc", "--version"]) or "") if have("cc") else "MISSING"))
    for label, package in (("SDL3", "sdl3"), ("FreeType", "freetype2")):
        version = query(["pkg-config", "--modversion", package]) if have("pkg-config") else None
        say("  %-10s %s" % (label, version or "MISSING"))
    version = capstone_version()
    say("  %-10s %s" % ("capstone", version or "MISSING"))


def missing_packages():
    missing = []
    if not have("cc"):
        missing.append("a system linker")
    if not have("pkg-config"):
        missing.append("pkg-config")
    if have("pkg-config"):
        if query(["pkg-config", "--modversion", "sdl3"]) is None:
            missing.append("SDL3 development files")
        if query(["pkg-config", "--modversion", "freetype2"]) is None:
            missing.append("FreeType development files")
    if capstone_version() is None:
        missing.append("the capstone Python module")
    return missing


def print_install_hint():
    for manager, command in HINTS:
        if have(manager):
            say("  " + command)
            return
    say("  install a system linker, pkg-config, SDL3 + FreeType")
    say("  packages and the capstone Python module with your package manager")


def check_toolchain():
    dependency_report()
    missing = missing_packages()
    if missing:
        print("error: missing %s" % ", ".join(missing), file=sys.stderr)
        print_install_hint()
        raise SystemExit(1)


def link_game_dir(target):
    """Expose the tmpfs-staged game as out/game for verify_binary.py and the app."""
    OUT.mkdir(parents=True, exist_ok=True)
    link = OUT / "game"
    if link.is_symlink() and link.resolve() == target:
        return
    if link.is_symlink():
        link.unlink()
    elif link.exists():
        shutil.rmtree(link)
    link.symlink_to(target, target_is_directory=True)


def locate_game(input_path):
    if input_path and Path(input_path).is_dir() and (Path(input_path) / "otomedius.exe").is_file():
        return Path(input_path).resolve()
    if input_path and Path(input_path).is_file() and Path(input_path).name == "otomedius.exe":
        return Path(input_path).resolve().parent

    # Stage the dump and its extracted files in tmpfs so builds do not write
    # ~1 GB to disk.  Fall back to out/ when /dev/shm is too small; the user can
    # override the location with OTOMEDIUS_STAGE=0 (disk) or a custom path.
    stage_env = os.environ.get("OTOMEDIUS_STAGE")
    staged = stage_env != "0"
    if staged:
        stage_root = Path(stage_env) if stage_env else Path("/dev/shm/otomedius-recomp")
        try:
            stage_root.mkdir(parents=True, exist_ok=True)
            staged = shutil.disk_usage(stage_root).free > 1_500_000_000
        except OSError:
            staged = False
    else:
        stage_root = OUT
    root = stage_root if staged else OUT

    reusable = root / "game"
    game_zip = root / "game.zip"
    exe = reusable / "otomedius.exe"
    if not input_path and exe.is_file() and (reusable / "Data").is_dir():
        if not game_zip.is_file() or exe.stat().st_mtime >= game_zip.stat().st_mtime:
            if staged:
                link_game_dir(reusable)
            return reusable

    OUT.mkdir(parents=True, exist_ok=True)
    command = [sys.executable, str(FIND_GAME), "--sha256-file", str(SHA256_FILE), "--output", str(game_zip)]
    if input_path:
        command += ["--input", input_path]
    result = subprocess.run(command, text=True)
    if result.returncode != 0:
        raise SystemExit(1)

    game_dir = root / "game"
    exe = game_dir / "otomedius.exe"
    if not exe.is_file() or game_zip.stat().st_mtime > exe.stat().st_mtime:
        say("Extracting %s -> %s ..." % (game_zip, game_dir))
        shutil.rmtree(game_dir, ignore_errors=True)
        game_dir.mkdir(parents=True)
        with zipfile.ZipFile(game_zip) as archive:
            archive.extractall(game_dir)
    if staged:
        link_game_dir(game_dir)
    return game_dir


def main(argv):
    parser = argparse.ArgumentParser(
        description="Build a local copy of the game for tests, outside the Flatpak."
    )
    parser.add_argument(
        "dump",
        nargs="*",
        help="path to the dump (.zip/.rar/.7z or an extracted folder)",
    )
    args = parser.parse_args(argv)

    os.chdir(ROOT)
    memguard.start_monitor("build_local")
    input_path = " ".join(args.dump) if args.dump else os.environ.get("OTOMEDIUS_DIR", "")

    check_toolchain()
    game = locate_game(input_path)
    if not (game / "otomedius.exe").is_file() or not (game / "Data").is_dir():
        die("no otomedius.exe + Data/ in %s" % game)

    result = subprocess.run(
        [
            sys.executable,
            str(BUILD),
            "--game",
            str(game),
            "--gen",
            str(GEN),
            "--obj",
            str(OBJ),
            "--bin",
            str(BIN),
        ],
        text=True,
    )
    if result.returncode != 0:
        raise SystemExit(result.returncode)

    say("")
    say("Run it directly:")
    memguard.stop_monitor()
    say('  "%s" "%s"' % (BIN, game))
    say("Test it outside the Flatpak:")
    say(
        '  OTOMEDIUS_BIN="%s" OTOMEDIUS_DIR="%s" python3 agent_tools/verify_binary.py'
        % (BIN, game)
    )


if __name__ == "__main__":
    main(sys.argv[1:])
