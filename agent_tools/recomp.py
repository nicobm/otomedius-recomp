#!/usr/bin/env python3
"""Otomedius static recompiler driver.

    python3 agent_tools/recomp.py --exe /path/to/otomedius.exe --out build/gen

Reads the original PE, discovers every function, translates the x86 code and
writes the files the runtime links against.  `--lang c` (default) emits C for
the currently shipped build; `--lang rust` emits the Rust translation that is
replacing it.  Both backends share the same discovery pass and instruction
IR, so the semantics are identical.  Generated code is never stored in this
repository: it is produced on the machine of whoever builds the game, from
their own copy of the game.
"""

import argparse
import glob
import hashlib
import json
import os
import pickle
import sys
import time
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import memguard  # noqa: E402

import emit            # noqa: E402
import pe              # noqa: E402
import xdis            # noqa: E402

GENERATOR_VERSION = "1.0.0"
ROOT = Path(__file__).resolve().parent.parent
IR_CACHE = ROOT / "out" / "ir-cache.pkl"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--exe", required=True, help="original otomedius.exe")
    ap.add_argument("--out", required=True, help="output directory")
    ap.add_argument("--chunk", type=int, default=120,
                    help="functions per generated C file (default 120)")
    ap.add_argument("--expect-sha256", default=None,
                    help="refuse to run if the executable hash differs")
    ap.add_argument("--seed", action="append", default=[], metavar="ADDR",
                    help="extra entry point (hex), repeatable; needed for "
                         "functions only reached through a computed pointer")
    ap.add_argument("--seeds-file", default="agent_tools/seeds.txt",
                    help="file with one extra entry point per line "
                         "(default: agent_tools/seeds.txt, '#' comments allowed)")
    ap.add_argument("--lang", choices=("c", "rust"), default="c",
                    help="target language for the generated functions "
                         "(default: c; rust is the phase-2 backend)")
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
    # resulting Program so iterating on the Rust/C renderer takes seconds.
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
    # a previous run may have produced more (or fewer) chunks
    for old in glob.glob(os.path.join(args.out, "rc_*.c")):
        os.remove(old)
    em = emit.Emitter(prog)

    memguard.check("recomp: emit")
    funcs = [emit.Func(entry, prog) for entry in sorted(prog.funcs)]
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
    # The address table is produced by the emitter itself so that the
    # (address -> function, continuation) pairs can never disagree with the
    # generated switch statements.
    if args.lang == "rust":
        import rust_emit
        nfiles, ntable = rust_emit.write_all(prog, funcs, args.out, args.chunk)
        covered, total = prog.coverage()
        print("[recomp] %d functions, %d Rust files, %d table entries, covered %.1f%%"
              % (len(funcs), nfiles, ntable, 100.0 * covered / total))
        print("[recomp] done in %.1fs" % (time.time() - t0))
        memguard.stop_monitor()
        return

    table = {}
    for f in funcs:
        table[f.entry] = (f.entry, 0)

    # ---------------------------------------------------------------- headers
    with open(os.path.join(args.out, "rc_funcs.h"), "w") as fh:
        fh.write("/* generated by recomp.py %s - do not edit */\n" % GENERATOR_VERSION)
        fh.write("#pragma once\n\n")
        for f in funcs:
            fh.write("void %s(void);\n" % f.name)

    # -------------------------------------------------------------- functions
    files = []
    for i in range(0, len(funcs), args.chunk):
        part = funcs[i:i + args.chunk]
        path = os.path.join(args.out, "rc_%03d.c" % (i // args.chunk))
        em.out = []
        em.w('#include "x86rt.h"')
        em.w("")
        for f in part:
            em.emit_function(f)
            for addr, cid in em.last_conts:
                if addr not in table:
                    table[addr] = (f.entry, cid)
        with open(path, "w") as fh:
            fh.write("\n".join(em.out))
        files.append(os.path.basename(path))

    with open(os.path.join(args.out, "rc_table.c"), "w") as fh:
        fh.write("/* generated by recomp.py %s - do not edit */\n" % GENERATOR_VERSION)
        fh.write('#include "x86rt.h"\n\n')
        fh.write("#include \"rc_funcs.h\"\n\n")
        fh.write("const x86_entry_t x86_entries[] = {\n")
        for addr in sorted(table):
            owner, cont = table[addr]
            fh.write("  {0x%08xu, %5d, fn_%08x},\n" % (addr, cont, owner))
        fh.write("};\n\n")
        fh.write("const unsigned x86_entry_count =\n"
                 "    (unsigned)(sizeof(x86_entries) / sizeof(x86_entries[0]));\n")

    # ----------------------------------------------------------------- report
    covered, total = prog.coverage()
    unknown = sorted(em.unhandled.items(), key=lambda kv: -kv[1])
    with open(os.path.join(args.out, "rc_report.txt"), "w") as fh:
        fh.write("Otomedius recompiler %s\n" % GENERATOR_VERSION)
        fh.write("exe sha256 : %s\n" % sha)
        fh.write("entry      : %08x\n" % (image.image_base + image.entry))
        fh.write("functions  : %d\n" % len(funcs))
        fh.write("instructions: %d\n" % len(prog.insns))
        fh.write("code covered: %.2f%% (%d/%d bytes)\n" % (100.0 * covered / total, covered, total))
        fh.write("indirect jump tables: %d\n" % len(prog.jt_targets))
        fh.write("\nunhandled mnemonics (reachable code would abort):\n")
        for k, v in unknown:
            fh.write("  %-12s %d\n" % (k, v))
        if not unknown:
            fh.write("  none\n")
        fh.write("\naddresses that could not be decoded: %d\n" % len(prog.bad))
    print("[recomp] %d functions, %d C files, %d table entries, covered %.1f%%"
          % (len(funcs), len(files), len(table), 100.0 * covered / total))
    if unknown:
        print("[recomp] unhandled mnemonics: %s"
              % ", ".join("%s(%d)" % kv for kv in unknown[:12]))
    print("[recomp] done in %.1fs" % (time.time() - t0))
    memguard.stop_monitor()


if __name__ == "__main__":
    main()
