#!/usr/bin/env python3
"""Build the recompiled game from the dump with a C toolchain.

The Flatpak manifest calls this with the sandbox defaults (`data/`, `recomp/`,
`out/`).  `tools/build_local.py` calls it with `--game/--gen/--obj/--bin` to
produce the fast test binary outside the sandbox; that is the only other user,
and it never writes into the Flatpak build tree.
"""

import argparse
import os
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GAME = ROOT / "data"
GEN = ROOT / "recomp" / "gen"
OBJ = ROOT / "out" / "obj"
BIN = ROOT / "out" / "otomedius-recomp"
SHA256_FILE = ROOT / "recomp" / "exe.sha256"
RECOMP = ROOT / "tools" / "recomp.py"
RUST_MANIFEST = ROOT / "Cargo.toml"
# C files excluded from the C compile because a Rust module replaces them.
# Entries are removed together with the C file once the smoke gate passes.
RUST_PORTED_C = set()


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


def recompile(game, gen):
    say("Recompiling otomedius.exe -> %s ..." % gen)
    # Regeneration starts from scratch: a stale rc_*.c from a different chunk
    # count would otherwise be compiled and linked.
    shutil.rmtree(gen, ignore_errors=True)
    gen.mkdir(parents=True, exist_ok=True)
    run(
        [
            sys.executable,
            str(RECOMP),
            "--exe",
            str(game / "otomedius.exe"),
            "--out",
            str(gen),
            "--expect-sha256",
            expected_sha256(),
        ]
    )


def build_rust(obj):
    """Build the Rust staticlib and return its path.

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


def compile_sources(sources, what, cflags, jobs, obj):
    say("Compiling %s (%d files) ..." % (what, len(sources)))
    failures = []

    def compile_one(source):
        result = subprocess.run(
            ["cc", *cflags, "-c", str(source), "-o", str(obj / (source.stem + ".o"))],
            text=True,
            capture_output=True,
        )
        return source, result

    with ThreadPoolExecutor(max_workers=jobs) as pool:
        for source, result in pool.map(compile_one, sources):
            if result.returncode != 0:
                failures.append((source, result.stderr))

    if failures:
        for source, stderr in failures:
            print("%s:" % source, file=sys.stderr)
            print("\n".join(stderr.splitlines()[:60]), file=sys.stderr)
        die("cc failed for %d file(s)" % len(failures))


def build(game, gen, obj, binary):
    jobs = os.cpu_count() or 4
    shutil.rmtree(obj, ignore_errors=True)
    obj.mkdir(parents=True)
    cflags = [
        "-O2",
        "-std=c11",
        "-w",
        "-Itools/legacy_c",
        *pkg_config_flags("--cflags", ["sdl3", "freetype2"]),
    ]
    libs = pkg_config_flags("--libs", ["sdl3", "freetype2"])

    legacy_sources = [
        path for path in sorted((ROOT / "tools" / "legacy_c").rglob("*.c"))
        if path.name not in RUST_PORTED_C
    ]
    compile_sources(legacy_sources, "tools/legacy_c/", cflags, jobs, obj)
    compile_sources(sorted(gen.rglob("rc_*.c")), "the recompiled game", cflags, jobs, obj)
    rust_lib = build_rust(obj)

    binary.parent.mkdir(parents=True, exist_ok=True)
    say("Linking %s ..." % binary)
    objects = sorted(str(path) for path in obj.glob("*.o"))
    run(["cc", "-O2", "-o", str(binary), *objects, str(rust_lib),
         "-lm", "-lpthread", "-ldl", *libs])


def main(argv):
    parser = argparse.ArgumentParser(description="Build the recompiled Otomedius game.")
    parser.add_argument("--game", type=Path, default=GAME, help="dump directory with otomedius.exe (default: data/)")
    parser.add_argument("--gen", type=Path, default=GEN, help="generated C directory (default: recomp/gen)")
    parser.add_argument("--obj", type=Path, default=OBJ, help="object directory (default: out/obj)")
    parser.add_argument("--bin", type=Path, default=BIN, help="output binary (default: out/otomedius-recomp)")
    args = parser.parse_args(argv)

    os.chdir(ROOT)
    game = args.game.resolve()
    gen = args.gen.resolve()
    obj = args.obj.resolve()
    binary = args.bin.resolve()

    verify_dump(game)
    recompile(game, gen)
    build(game, gen, obj, binary)
    say("Built %s" % binary)


if __name__ == "__main__":
    main(sys.argv[1:])
