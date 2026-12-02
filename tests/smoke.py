#!/usr/bin/env python3
"""smoke.py - headless, silent end-to-end smoke test of the recompiled game.

Two targets, same checks:

* the **installed Flatpak** (default): `flatpak run io.github.nicobm.OtomediusRecomp`;
* a **local test binary** outside the sandbox, when OTOMEDIUS_BIN and
  OTOMEDIUS_DIR are set (see `tests/build_local.py`).

It boots the game with the software renderer and SDL's dummy audio driver,
stops after a fixed number of presents and checks that:
  * the process exits cleanly (0),
  * no dispatch landed outside the recompiled code,
  * CDemoPlayMan reached state 5 (the attract gameplay scene),
  * CGameMan was constructed without poisoning the manager mask.

The repository does not contain game data: the installed app carries it, and a
local run reads it from OTOMEDIUS_DIR.  The log is the game's own stdout/stderr.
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
BIN = os.environ.get("OTOMEDIUS_BIN")
DIR = os.environ.get("OTOMEDIUS_DIR")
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


def local_target():
    """Command, working directory and environment for a local binary run."""
    if not (BIN and DIR):
        fail("set both OTOMEDIUS_BIN and OTOMEDIUS_DIR for a local run "
             "(or neither, to test the installed Flatpak)")
    binary = Path(BIN).expanduser().resolve()
    directory = Path(DIR).expanduser().resolve()
    if not (binary.is_file() and os.access(binary, os.X_OK)):
        fail("no executable at %s (set OTOMEDIUS_BIN)" % binary)
    if not (directory / "otomedius.exe").is_file():
        fail("no otomedius.exe in %s (set OTOMEDIUS_DIR)" % directory)

    env = dict(os.environ)
    env["SDL_VIDEODRIVER"] = "offscreen"
    env["SDL_AUDIODRIVER"] = "dummy"
    env["OTOMEDIUS_BOOTDBG"] = "1"
    env["OTOMEDIUS_QUIT_AT"] = FRAMES
    return [str(binary), "."], directory, env, str(binary)


def flatpak_target():
    """Command for the installed Flatpak; environment goes through --env."""
    if FLATPAK is None:
        fail("flatpak is not installed (or set OTOMEDIUS_BIN/OTOMEDIUS_DIR "
             "to test a local binary)")
    if not app_installed():
        fail("no installed Flatpak %s (run: python3 build-flatpak.py)" % APP)
    return (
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
        None,
        None,
        "flatpak run " + APP,
    )


def main():
    if BIN or DIR:
        command, directory, env, label = local_target()
    else:
        command, directory, env, label = flatpak_target()

    try:
        TMP.mkdir(parents=True, exist_ok=True)
    except OSError:
        raise SystemExit(1)

    print(
        "smoke: running %s for %s presents (log: %s)" % (label, FRAMES, LOG),
        flush=True,
    )

    try:
        log = open(LOG, "w")
    except OSError as exc:
        fail("cannot write the log %s: %s" % (LOG, exc))

    with log:
        try:
            process = subprocess.Popen(
                command,
                cwd=directory,
                env=env,
                stdout=log,
                stderr=subprocess.STDOUT,
                start_new_session=True,
            )
        except OSError as exc:
            fail("could not start %s: %s" % (label, exc))
        try:
            rc = process.wait(timeout=LIMIT)
        except subprocess.TimeoutExpired:
            # The game has threads and, inside Flatpak, a sandboxed child:
            # kill the whole process group, not just the direct child.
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
