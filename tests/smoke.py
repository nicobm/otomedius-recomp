#!/usr/bin/env python3
"""smoke.py - headless, silent end-to-end smoke test of the installed Flatpak.

Runs `flatpak run io.github.nicobm.OtomediusRecomp` with the software renderer
and SDL's dummy audio driver, stops after a fixed number of presents and
checks that:
  * the process exits cleanly (0),
  * no dispatch landed outside the recompiled code,
  * CDemoPlayMan reached state 5 (the attract gameplay scene),
  * CGameMan was constructed without poisoning the manager mask.

The repository does not contain game data: the installed app carries it, so
the test only needs the app to be installed (run `python3 build-flatpak.py`
first).  The log is the app's own stdout/stderr, forwarded by `flatpak run`.
"""

import os
import re
import shutil
import signal
import subprocess
import sys
from pathlib import Path

APP = os.environ.get("OTOMEDIUS_FLATPAK_APP", "io.github.nicobm.OtomediusRecomp")
FLATPAK = shutil.which("flatpak")
TMP = Path(os.environ.get("OTOMEDIUS_SMOKE_TMP", "/tmp/opencode"))
LOG = Path(os.environ.get("OTOMEDIUS_SMOKE_LOG", TMP / "otomedius-smoke.log"))
FRAMES = os.environ.get("OTOMEDIUS_SMOKE_FRAMES", "4700")
LIMIT = int(os.environ.get("OTOMEDIUS_SMOKE_TIMEOUT", "900"))


def fail(message):
    print("smoke: FAIL: %s" % message, file=sys.stderr)
    raise SystemExit(1)


def grep(pattern, text):
    return re.search(pattern, text) is not None


def app_installed():
    return subprocess.run(
        [FLATPAK, "info", APP], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    ).returncode == 0


def main():
    if FLATPAK is None:
        fail("flatpak is not installed; the port runs as a Flatpak")
    if not app_installed():
        fail("no installed Flatpak %s (run: python3 build-flatpak.py)" % APP)

    try:
        TMP.mkdir(parents=True, exist_ok=True)
    except OSError:
        raise SystemExit(1)

    print(
        "smoke: running %s for %s presents (log: %s)"
        % ("flatpak run " + APP, FRAMES, LOG),
        flush=True,
    )

    try:
        log = open(LOG, "w")
    except OSError as exc:
        fail("cannot write the log %s: %s" % (LOG, exc))

    with log:
        try:
            process = subprocess.Popen(
                [
                    FLATPAK,
                    "run",
                    "--die-with-parent",
                    "--env=SDL_VIDEODRIVER=offscreen",
                    "--env=SDL_AUDIODRIVER=dummy",
                    "--env=OTOMEDIUS_BOOTDBG=1",
                    "--env=OTOMEDIUS_QUIT_AT=%s" % FRAMES,
                    APP,
                ],
                stdout=log,
                stderr=subprocess.STDOUT,
                start_new_session=True,
            )
        except OSError as exc:
            fail("could not start flatpak run: %s" % exc)
        try:
            rc = process.wait(timeout=LIMIT)
        except subprocess.TimeoutExpired:
            # flatpak run forwards to the sandboxed app through a process
            # group: kill the group, not just the flatpak client.
            try:
                os.killpg(os.getpgid(process.pid), signal.SIGKILL)
            except OSError:
                pass
            process.wait()
            rc = 124

    if rc != 0:
        fail("process exited with %s (124 = timed out); see %s" % (rc, LOG))

    text = LOG.read_text(errors="replace")

    if grep("no recompiled code", text):
        for line in [l for l in text.splitlines() if "no recompiled code" in l][:3]:
            print(line, file=sys.stderr)
        fail("a call left the recompiled code; see %s" % LOG)
    if not grep("DEMO state=5", text):
        fail("CDemoPlayMan never reached state 5")
    if not grep("CGameMan ctor returned.*mask220=00000000", text):
        fail("CGameMan constructor poisoned mask220")
    if grep("imports: too many native thunks", text):
        fail("native thunk table exhausted")

    print("smoke: PASS (state 5 reached, clean exit)")


if __name__ == "__main__":
    main()
