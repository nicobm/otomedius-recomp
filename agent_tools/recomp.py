#!/usr/bin/env python3
"""Otomedius static recompiler driver.

    python3 agent_tools/recomp.py --exe /path/to/otomedius.exe --out build/gen

Reads the original PE, discovers every function, translates the x86 code and
writes the Rust crate the runtime links against.  The discovery pass and the
instruction IR are shared with the rest of the tooling; there is a single Rust
backend.  Generated code is never stored in this repository: it is produced on
the machine of whoever builds the game, from their own copy of the game.
"""

import argparse
import hashlib
import os
import pickle
import sys
import time
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import memguard  # noqa: E402

import pe              # noqa: E402
import x86_ir          # noqa: E402
import xdis            # noqa: E402

GENERATOR_VERSION = "1.0.0"
ROOT = Path(__file__).resolve().parent.parent
IR_CACHE = ROOT / "out" / "ir-cache.pkl"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--exe", required=True, help="original otomedius.exe")
    ap.add_argument("--out", required=True, help="output directory")
    ap.add_argument("--chunk", type=int, default=120,
                    help="functions per generated Rust module (default 120)")
    ap.add_argument("--expect-sha256", default=None,
                    help="refuse to run if the executable hash differs")
    ap.add_argument("--seed", action="append", default=[], metavar="ADDR",
                    help="extra entry point (hex), repeatable; needed for "
                         "functions only reached through a computed pointer")
    ap.add_argument("--seeds-file", default="agent_tools/seeds.txt",
                    help="file with one extra entry point per line "
                         "(default: agent_tools/seeds.txt, '#' comments allowed)")
    ap.add_argument("--lang", choices=("rust",), default="rust",
                    help="target language for the generated functions (rust)")
    args = ap.parse_args(argv)
    memguard.start_monitor("recomp")

    t0 = time.time()
    with open(args.exe, "rb") as f:
        sha = hashlib.sha256(f.read()).hexdigest()
    if args.expect_sha256 and sha != args.expect_sha256.lower():
        sys.exit("error: %s has sha256 %s, expected %s"
                 % (args.exe, sha, args.expect_sha256))

    image = pe.PE(args.exe)
    print("[recomp] %s: %d bytes, entry %08x, sha256 %s"
          % (os.path.basename(args.exe), len(image.data),
             image.image_base + image.entry, sha[:16]))

    prog = xdis.Program(image)
    seeds = list(args.seed)
    try:
        with open(args.seeds_file) as fh:
            for line in fh:
                line = line.split("#", 1)[0].strip()
                if line:
                    seeds.append(line)
    except OSError:
        pass
    memguard.check("recomp: discovery")
    t = time.time()
    # Discovery costs ~50 s and does not depend on the emitter.  Cache the
    # resulting Program so iterating on the Rust renderer takes seconds.
    # The key includes the exe hash, every seed and the generator version.
    cache_key = (sha, tuple(seeds), GENERATOR_VERSION)
    cached = None
    try:
        with open(IR_CACHE, "rb") as fh:
            cached = pickle.load(fh)
    except (OSError, ValueError, pickle.UnpicklingError):
        pass
    if cached is not None and cached.get("key") == cache_key:
        prog = cached["prog"]
        excluded = cached["excluded"]
        print("[recomp] IR cache hit: %s" % IR_CACHE)
    else:
        # Explicit seeds override the mid-instruction heuristic: a real
        # function can start exactly at a call's return address (e.g.
        # 0x41E790, the card login callback), which otherwise looks like a
        # data pointer into the `call rel32` bytes and gets dropped by
        # overlapping_weak().
        manual = {int(s, 16) for s in seeds}
        excluded = set()
        for _attempt in range(6):
            prog = xdis.Program(image, exclude=excluded)
            prog.seed_all()
            for s in seeds:
                prog.seeds[int(s, 16)] = "manual seed"
            prog.discover()
            bad = prog.overlapping_weak() - manual
            if not bad:
                break
            excluded |= bad
        try:
            IR_CACHE.parent.mkdir(parents=True, exist_ok=True)
            with open(IR_CACHE, "wb") as fh:
                pickle.dump({"key": cache_key, "prog": prog, "excluded": excluded}, fh)
        except (OSError, pickle.PicklingError) as exc:
            print("[recomp] IR cache not saved: %s" % exc)
    if seeds:
        print("[recomp] manual seeds: %d" % len(seeds))
    if excluded:
        print("[recomp] dropped %d mid-instruction data pointer(s)"
              % len(excluded))
    print("[recomp] discovery: %d functions, %d instructions, %.1fs"
          % (len(prog.funcs), len(prog.insns), time.time() - t))

    os.makedirs(args.out, exist_ok=True)
    import rust_emit

    memguard.check("recomp: emit")
    funcs = [x86_ir.Func(entry, prog) for entry in sorted(prog.funcs)]
    funcs = [f for f in funcs if f.addrs]
    # A body that ends without a terminator continues in the next function's
    # code: that address needs to be an entry point too.
    for f in funcs:
        f.split(prog)
        if not f.blocks:
            continue
        last = f.blocks[-1].insns[-1][1]
        if last.mnemonic not in ("call", "jmp", "ret", "retf", "iret", "iretd",
                                 "hlt", "ud2") and last.mnemonic not in xdis.COND_JUMPS:
            prog.extra_leaders = set(getattr(prog, "extra_leaders", set()))
            prog.extra_leaders.add(last.addr + last.size)
    # The address table is produced by the renderer itself so that the
    # (address -> function, continuation) pairs can never disagree with the
    # generated switch statements.
    nfiles, ntable = rust_emit.write_all(prog, funcs, args.out, args.chunk)
    covered, total = prog.coverage()
    print("[recomp] %d functions, %d Rust files, %d table entries, covered %.1f%%"
          % (len(funcs), nfiles, ntable, 100.0 * covered / total))
    print("[recomp] done in %.1fs" % (time.time() - t0))
    memguard.stop_monitor()

if __name__ == "__main__":
    main()
