# Agentic recompilation — working notes

What the published agentic decompilation/recompilation projects converge on,
and how it maps to this repository.

## The rule that matters

**The agent never certifies its own work.** A deterministic oracle decides
pass/fail; the model only proposes changes and reads the verdict.

- Matching decompilation: compare the rebuilt object byte-for-byte with the
  original (SM64, momo5502's recompilation, demcstify bytecode diff).
- Playable recompilation (this repo): a fixed smoke/regression run that checks
  invariants, not "looks right".

Corollaries from those projects:

- **Decompiler output is priming, not truth.** Treat REA/Ghidra pseudocode and
  the recompiled `rc_*.c` as a plausible reading, then confirm against the
  binary or runtime state.
- **Tools over prompts.** The progress came from differ/verifier tooling
  (objdiff, asm-differ, permuter, a byte-compare script), not from longer
  prompts.
- **Fixed protocol + explicit baseline.** Same run, same checks, compared with
  the previous numbers.
- **Tiny feedback.** Compile errors truncated to ~500 chars; return only the
  corrected code; logs go to files and only grepped lines enter context.
- **Similarity first.** Spend effort on functions/models similar to ones
  already solved; reuse existing patterns instead of re-deriving them.
- **Author ≠ verifier.** Keep verification independent; an agent must not be
  able to weaken the checker to make a change pass.
- **Iteration latency is throughput.** Recompile only what changed; a fast loop
  tests more hypotheses per hour.

## The oracle for this repo

`tests/smoke.py` (4700 presents, dummy audio) is the gate. It runs the **local
test build** by default (`tests/build_local.py`, host toolchain); the packaged
app is checked only when validating the Flatpak
(`OTOMEDIUS_SMOKE_TARGET=flatpak`):

- exit 0, no `no recompiled code`, no exhausted native-thunk table;
- `DEMO state=5`, `CGameMan ctor ... mask220=00000000`;
- frame counters in the log (`model=meshes/faces`, `px`, `zout`) are the
  baseline to compare after a change.

Never edit the smoke test or its thresholds to make a change pass; that is a
user decision. Intermediate checks may use `OTOMEDIUS_SMOKE_FRAMES=1200` or the
no-render gate `OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5
OTOMEDIUS_QUIT_STATE_HOLD=100 python3 tests/smoke.py`, but the closing gate is
the full rendered run.

Baseline recorded 2026-12-01 (GCC in the Freedesktop SDK, SDL3 3.4.20):

| Check | Value |
|---|---|
| smoke | PASS |
| attract | `DEMO state=5`, `mask220=00000000` |
| player model | 6 meshes / 7979 faces submitted |
| extra models | 11 parsed and stored (2–8 frames, 250–724 verts) |

## Sources

- The Long Tail of LLM-Assisted Decompilation — function similarity, tools
  (gfxdis, permuter), skill scoping.
  <https://blog.chrislewis.au/the-long-tail-of-llm-assisted-decompilation/>
- 500+ Billion Tokens Later: Letting AI Agents Decompile a Shooter — the
  byte-match oracle, forbidding inline asm, hashing the verifier in CI.
  <https://momo5502.com/posts/2026-10-09-game-decompilation/>
- demcstify — role separation, strict evaluator contract, bytecode diff.
  <https://github.com/stevefan1999-personal/demcstify>
- Agent4Decompile / DecLLM — iterative repair from syntax to compile to
  re-execution, short structured feedback.
  <https://arxiv.org/html/2604.23940> · <https://dl.acm.org/doi/10.1145/3728958>
- awesome-rea — catalogue of AI-assisted RE projects and how each verifies.
  <https://github.com/yibie/awesome-rea>
