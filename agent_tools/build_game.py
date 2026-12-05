#!/usr/bin/env python3
"""Build the recompiled game from the dump with a C toolchain.

The Flatpak manifest calls this with the sandbox defaults (`data/`, `out/gen`,
`out/`).  `agent_tools/build_local.py` calls it with `--game/--gen/--obj/--bin` to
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

import memguard

ROOT = Path(__file__).resolve().parent.parent
GAME = ROOT / "data"
GEN = ROOT / "out" / "gen"
OBJ = ROOT / "out" / "obj"
BIN = ROOT / "out" / "otomedius-recomp"
SHA256_FILE = ROOT / "agent_tools" / "exe.sha256"
RECOMP = ROOT / "agent_tools" / "recomp.py"
RUST_MANIFEST = ROOT / "src" / "Cargo.toml"
# C files excluded from the C compile because a Rust module replaces them.
# Entries are removed together with the C file once the verification gate passes.
RUST_PORTED_C = {"memory.c", "win32_user32.c", "config.c", "imports.c", "avs.c", "movie.c", "win32_misc.c", "patches.c", "main.c", "dsound.c", "dshow.c", "xmodel.c", "font.c", "win32_kernel32.c", "d3d9.c", "platform_sdl.c", "render.c", "entry_helpers.c", "d3dx9.c"}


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
    cmd = [cargo, "build", "--release", "--manifest-path", str(RUST_MANIFEST)]
    features = []
    if os.environ.get("OTOMEDIUS_D3D9_OBJECTS") == "1":
        features.append("d3d9-objects")
    if features:
        cmd += ["--features", ",".join(features)]
    run(cmd, env=env)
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
    memguard.start_monitor("build_game")
    rust_game = os.environ.get("OTOMEDIUS_RUST_GAME") == "1"
    rust_objects = os.environ.get("OTOMEDIUS_D3D9_OBJECTS") == "1"
    # Cap parallel C compilers: more jobs push this VM into swap and memguard
    # (correctly) aborts. Four jobs is still fast and keeps RSS predictable.
    jobs = min(os.cpu_count() or 4, 4)
    shutil.rmtree(obj, ignore_errors=True)
    obj.mkdir(parents=True)
    cflags = [
        "-O2",
        "-std=c11",
        "-w",
        "-Isrc/legacy_c",
        *pkg_config_flags("--cflags", ["sdl3", "freetype2"]),
    ]
    libs = pkg_config_flags("--libs", ["sdl3", "freetype2"])

    excluded = set(RUST_PORTED_C)
    if rust_objects:
        excluded.add("d3d9_objects.c")
    legacy_sources = [
        path for path in sorted((ROOT / "src" / "legacy_c").rglob("*.c"))
        if path.name not in excluded
    ]
    compile_sources(legacy_sources, "src/legacy_c/", cflags, jobs, obj)

    extra_libs = []
    if rust_game:
        # Transitional mode: the generated functions come from Rust instead of
        # rc_*.c.  Both static libraries and the C objects are in one link
        # group so their cross-references resolve in any order.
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
        extra_libs.append(str(target / "release" / "libotomedius_gen.a"))
    else:
        compile_sources(sorted(gen.rglob("rc_*.c")), "the recompiled game", cflags, jobs, obj)
    rust_lib = build_rust(obj)

    binary.parent.mkdir(parents=True, exist_ok=True)
    say("Linking %s ..." % binary)
    objects = sorted(str(path) for path in obj.glob("*.o"))
    archives = [*objects, str(rust_lib), *extra_libs]
    run(["cc", "-O2", "-o", str(binary), "-Wl,--start-group", *archives,
         "-Wl,--end-group", "-lm", "-lpthread", "-ldl", *libs])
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
    # In Rust-game mode the emitter generates its own crate directly from the
    # PE; the C pass would only waste a minute and a lot of RAM.
    if os.environ.get("OTOMEDIUS_RUST_GAME") != "1":
        recompile(game, gen)
    build(game, gen, obj, binary)
    say("Built %s" % binary)


if __name__ == "__main__":
    main(sys.argv[1:])
