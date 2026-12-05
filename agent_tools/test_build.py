#!/usr/bin/env python3
"""Build the recompiled game, for local tests or for the Flatpak manifest.

Two modes share the same compiler pipeline:

* default (AI/local): stage the dump in RAM, check the host toolchain, monitor
  memory with memguard and write a fast test binary to `out/dev/`.
* `--production`: the Flatpak manifest uses the sandbox defaults
  (`data/`, `out/gen`, `out/obj`, `out/otomedius-recomp`), with no staging,
  no toolchain probing and no memory guard.

    python3 agent_tools/test_build.py ["/path/to/dump"]
    python3 agent_tools/test_build.py --production
"""

import argparse
import os
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "out"
DEV = OUT / "dev"

GAME = ROOT / "data"
GEN = ROOT / "out" / "gen"
OBJ = ROOT / "out" / "obj"
BIN = ROOT / "out" / "otomedius-recomp"
DEV_GEN = DEV / "gen"
DEV_OBJ = DEV / "obj"
DEV_BIN = DEV / "otomedius-recomp"

SHA256_FILE = ROOT / "agent_tools" / "exe.sha256"
FIND_GAME = ROOT / "agent_tools" / "find_game.py"
RECOMP = ROOT / "agent_tools" / "recomp.py"
RUST_MANIFEST = ROOT / "src" / "Cargo.toml"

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


def run(command, *, check=True, quiet=False, env=None):
    result = subprocess.run(command, text=True, capture_output=quiet, env=env)
    if check and result.returncode != 0:
        if quiet and result.stderr:
            print(result.stderr.rstrip(), file=sys.stderr)
        die("command failed: %s" % " ".join(str(word) for word in command))
    return result


def pkg_config_flags(option, packages):
    output = subprocess.run(
        ["pkg-config", option, *packages], text=True, capture_output=True
    )
    if output.returncode != 0:
        die("pkg-config %s %s failed: %s" % (option, " ".join(packages), output.stderr.strip()))
    return output.stdout.split()


def expected_sha256():
    return SHA256_FILE.read_text().split()[0]


def verify_dump(game):
    exe = game / "otomedius.exe"
    if not exe.is_file():
        die("no otomedius.exe in %s (the manifest extracts the dump there)" % game)
    if not (game / "Data").is_dir():
        die("no Data/ next to otomedius.exe in %s" % game)


# ---------------------------------------------------------------- local mode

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


# ------------------------------------------------------------ shared build

def build_rust(obj):
    """Build the Rust runtime staticlib and return its path."""
    cargo = shutil.which("cargo")
    env = os.environ.copy()
    if not cargo:
        sdk_cargo = Path("/usr/lib/sdk/rust-stable/bin/cargo")
        if not sdk_cargo.is_file():
            die("cargo not found (install rust/cargo or use the Flatpak SDK)")
        cargo = str(sdk_cargo)
        env["PATH"] = str(sdk_cargo.parent) + os.pathsep + env.get("PATH", "")
    target = obj / "rust-target"
    env["CARGO_TARGET_DIR"] = str(target)
    say("Building Rust modules (%s) ..." % RUST_MANIFEST)
    run([cargo, "build", "--release", "--manifest-path", str(RUST_MANIFEST)], env=env)
    lib = target / "release" / "libotomedius_rust.a"
    if not lib.is_file():
        die("cargo did not produce %s" % lib)
    return lib


def build(game, gen, obj, binary):
    shutil.rmtree(obj, ignore_errors=True)
    obj.mkdir(parents=True)
    libs = pkg_config_flags("--libs", ["sdl3", "freetype2"])

    gen_rs = gen.parent / "gen-rs"
    say("Generating Rust game code -> %s ..." % gen_rs)
    run([sys.executable, str(RECOMP), "--exe", str(game / "otomedius.exe"),
         "--out", str(gen_rs), "--lang", "rust",
         "--expect-sha256", expected_sha256()])
    target = obj / "rust-gen-target"
    # One cargo job keeps peak RSS low on small build machines.
    cargo_env = {
        **os.environ,
        "CARGO_TARGET_DIR": str(target),
        "CARGO_BUILD_JOBS": "1",
    }
    run(["cargo", "build", "--release", "--manifest-path", str(gen_rs / "Cargo.toml")],
        env=cargo_env)
    gen_lib = target / "release" / "libotomedius_gen.a"
    if not gen_lib.is_file():
        die("cargo did not produce %s" % gen_lib)

    rust_lib = build_rust(obj)

    binary.parent.mkdir(parents=True, exist_ok=True)
    say("Linking %s ..." % binary)
    # Both static libraries are in one link group so their cross-references
    # resolve in any order.  The system linker driver only links.
    run(["cc", "-O2", "-o", str(binary), "-Wl,--start-group",
         str(gen_lib), str(rust_lib), "-Wl,--end-group",
         "-lm", "-lpthread", "-ldl", *libs])


def main(argv):
    parser = argparse.ArgumentParser(
        description="Build the recompiled Otomedius game (test or production)."
    )
    parser.add_argument(
        "dump",
        nargs="*",
        help="local mode: path to the dump (.zip/.rar/.7z or an extracted folder)",
    )
    parser.add_argument(
        "--production",
        action="store_true",
        help="Flatpak manifest mode: data/, out/gen, out/obj, out/otomedius-recomp",
    )
    parser.add_argument("--game", type=Path, help="dump directory with otomedius.exe")
    parser.add_argument("--gen", type=Path, help="generated code directory")
    parser.add_argument("--obj", type=Path, help="object directory")
    parser.add_argument("--bin", type=Path, help="output binary")
    args = parser.parse_args(argv)

    os.chdir(ROOT)

    if args.production:
        game = (args.game or GAME).resolve()
        gen = (args.gen or GEN).resolve()
        obj = (args.obj or OBJ).resolve()
        binary = (args.bin or BIN).resolve()
        verify_dump(game)
        build(game, gen, obj, binary)
        say("Built %s" % binary)
        return

    import memguard

    memguard.start_monitor("test_build")
    try:
        input_path = " ".join(args.dump) if args.dump else os.environ.get("OTOMEDIUS_DIR", "")
        check_toolchain()
        game = locate_game(input_path)
        if not (game / "otomedius.exe").is_file() or not (game / "Data").is_dir():
            die("no otomedius.exe + Data/ in %s" % game)

        gen = (args.gen or DEV_GEN).resolve()
        obj = (args.obj or DEV_OBJ).resolve()
        binary = (args.bin or DEV_BIN).resolve()
        build(game, gen, obj, binary)
    finally:
        memguard.stop_monitor()

    say("")
    say("Run it directly:")
    say('  "%s" "%s"' % (binary, game))
    say("Test it outside the Flatpak:")
    say(
        '  OTOMEDIUS_BIN="%s" OTOMEDIUS_DIR="%s" python3 agent_tools/verify_binary.py'
        % (binary, game)
    )


if __name__ == "__main__":
    main(sys.argv[1:])
