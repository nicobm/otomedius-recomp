#!/usr/bin/env python3
"""Build the recompiled game inside the Flatpak sandbox.

The manifest calls this from `build-commands`; it is not meant to run on the
host.  It recompiles data/otomedius.exe into recomp/gen, compiles native/ and
the generated rc_*.c (one `cc` per file, in parallel) and links
out/otomedius-recomp.  The Freedesktop SDK provides cc, pkg-config, SDL3 and
FreeType, and the manifest installs the capstone wheel, so there is nothing to
look up, prompt for or install here.
"""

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
RECOMP = ROOT / "tools" / "recomp" / "recomp.py"


def say(*parts):
    print(*parts, flush=True)


def die(message):
    print("error: %s" % message, file=sys.stderr)
    raise SystemExit(1)


def run(command, *, check=True, quiet=False):
    result = subprocess.run(command, text=True, capture_output=quiet)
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


def verify_dump():
    exe = GAME / "otomedius.exe"
    if not exe.is_file():
        die("no otomedius.exe in %s (the manifest extracts the dump there)" % GAME)
    if not (GAME / "Data").is_dir():
        die("no Data/ next to otomedius.exe in %s" % GAME)


def recompile():
    say("Recompiling otomedius.exe -> recomp/gen ...")
    run(
        [
            sys.executable,
            str(RECOMP),
            "--exe",
            str(GAME / "otomedius.exe"),
            "--out",
            str(GEN),
            "--expect-sha256",
            expected_sha256(),
        ]
    )


def compile_sources(sources, what, cflags, jobs):
    say("Compiling %s (%d files) ..." % (what, len(sources)))
    failures = []

    def compile_one(source):
        result = subprocess.run(
            ["cc", *cflags, "-c", str(source), "-o", str(OBJ / (source.stem + ".o"))],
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


def build():
    jobs = os.cpu_count() or 4
    shutil.rmtree(OBJ, ignore_errors=True)
    OBJ.mkdir(parents=True)
    cflags = [
        "-O2",
        "-std=c11",
        "-w",
        "-Inative",
        *pkg_config_flags("--cflags", ["sdl3", "freetype2"]),
    ]
    libs = pkg_config_flags("--libs", ["sdl3", "freetype2"])

    compile_sources(sorted((ROOT / "native").rglob("*.c")), "native/", cflags, jobs)
    compile_sources(sorted(GEN.rglob("rc_*.c")), "the recompiled game", cflags, jobs)

    say("Linking %s ..." % BIN)
    objects = sorted(str(path) for path in OBJ.glob("*.o"))
    run(["cc", "-O2", "-o", str(BIN), *objects, "-lm", "-lpthread", *libs])


def main():
    verify_dump()
    recompile()
    build()
    say("Built %s" % BIN)


if __name__ == "__main__":
    main()
