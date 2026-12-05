#!/usr/bin/env python3
"""Build the recompiled game from the dump with the Rust toolchain.

The Flatpak manifest calls this with the sandbox defaults (`data/`, `out/gen`,
`out/`).  `agent_tools/build_local.py` calls it with `--game/--gen/--obj/--bin` to
produce the fast test binary outside the sandbox; that is the only other user,
and it never writes into the Flatpak build tree.

Both halves of the program are Rust static libraries: the generated game crate
and the hand-written runtime crate (`src/Cargo.toml`).  the system linker driver is used only as the
system linker driver, never to compile a source file.
"""

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

import memguard

ROOT = Path(__file__).resolve().parent.parent
GAME = ROOT / "data"
GEN = ROOT / "out" / "gen"
OBJ = ROOT / "out" / "obj"
BIN = ROOT / "out" / "otomedius-recomp"
SHA256_FILE = ROOT / "agent_tools" / "exe.sha256"
RECOMP = ROOT / "agent_tools" / "recomp.py"
RUST_MANIFEST = ROOT / "src" / "Cargo.toml"


def say(*parts):
    print(*parts, flush=True)


def die(message):
    print("error: %s" % message, file=sys.stderr)
    raise SystemExit(1)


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


def build_rust(obj):
    """Build the Rust runtime staticlib and return its path.

    Cargo needs no network (no dependencies).  On hosts without cargo we fall
    back to the Rust extension shipped with the Flatpak SDK; no host compiler
    is installed by the build itself.
    """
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
    memguard.start_monitor("build_game")
    shutil.rmtree(obj, ignore_errors=True)
    obj.mkdir(parents=True)
    libs = pkg_config_flags("--libs", ["sdl3", "freetype2"])

    gen_rs = gen.parent / "gen-rs"
    say("Generating Rust game code -> %s ..." % gen_rs)
    run([sys.executable, str(RECOMP), "--exe", str(game / "otomedius.exe"),
         "--out", str(gen_rs), "--lang", "rust",
         "--expect-sha256", expected_sha256()])
    target = obj / "rust-gen-target"
    # One cargo job keeps the peak RSS low; memguard warns on any swap.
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
    # resolve in any order.  the system linker driver only.
    run(["cc", "-O2", "-o", str(binary), "-Wl,--start-group",
         str(gen_lib), str(rust_lib), "-Wl,--end-group",
         "-lm", "-lpthread", "-ldl", *libs])
    memguard.stop_monitor()


def main(argv):
    parser = argparse.ArgumentParser(description="Build the recompiled Otomedius game.")
    parser.add_argument("--game", type=Path, default=GAME, help="dump directory with otomedius.exe (default: data/)")
    parser.add_argument("--gen", type=Path, default=GEN, help="generated code directory (default: out/gen)")
    parser.add_argument("--obj", type=Path, default=OBJ, help="object directory (default: out/obj)")
    parser.add_argument("--bin", type=Path, default=BIN, help="output binary (default: out/otomedius-recomp)")
    args = parser.parse_args(argv)

    os.chdir(ROOT)
    game = args.game.resolve()
    gen = args.gen.resolve()
    obj = args.obj.resolve()
    binary = args.bin.resolve()

    verify_dump(game)
    build(game, gen, obj, binary)
    say("Built %s" % binary)


if __name__ == "__main__":
    main(sys.argv[1:])
