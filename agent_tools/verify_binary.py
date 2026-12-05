#!/usr/bin/env python3
"""verify_binary.py - headless, silent end-to-end verification test of the recompiled game.

Runs the **local test build** by default (`agent_tools/build_local.py` ->
`out/dev/otomedius-recomp` with the dump in `out/game`).  Set
`OTOMEDIUS_VERIFY_TARGET=flatpak` to test the installed app instead; that is
only for validating the packaged artifact, not the development loop.

It boots the game with the software renderer and SDL's dummy audio driver,
stops after a fixed number of presents and checks that:
  * the process exits cleanly (0),
  * no dispatch landed outside the recompiled code,
  * CDemoPlayMan reached state 5 (the attract gameplay scene),
  * CGameMan was constructed without poisoning the manager mask.

The repository does not contain game data: a local run reads it from
OTOMEDIUS_DIR (default `out/game`) and the installed app carries it.
"""

import os
import re
import shutil
import signal
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP = os.environ.get("OTOMEDIUS_FLATPAK_APP", "io.github.nicobm.OtomediusRecomp")
TARGET = os.environ.get("OTOMEDIUS_VERIFY_TARGET", "local").strip().lower()
FLATPAK = shutil.which("flatpak")
BIN = os.environ.get("OTOMEDIUS_BIN")
DIR = os.environ.get("OTOMEDIUS_DIR")
TMP = Path(os.environ.get("OTOMEDIUS_VERIFY_TMP", "/tmp/opencode"))
LOG = Path(os.environ.get("OTOMEDIUS_VERIFY_LOG", TMP / "otomedius-verify.log"))
FRAMES = os.environ.get("OTOMEDIUS_VERIFY_FRAMES", "4700")
LIMIT = int(os.environ.get("OTOMEDIUS_VERIFY_TIMEOUT", "900"))
# A state-based run (OTOMEDIUS_QUIT_STATE) must not also stop at a frame count.
STATE_STOP = bool(os.environ.get("OTOMEDIUS_QUIT_STATE"))
VERIFY_ONLY = {
    "OTOMEDIUS_BIN",
    "OTOMEDIUS_DIR",
    "OTOMEDIUS_FLATPAK_APP",
    "OTOMEDIUS_VERIFY_FRAMES",
    "OTOMEDIUS_VERIFY_LOG",
    "OTOMEDIUS_VERIFY_TARGET",
    "OTOMEDIUS_VERIFY_TMP",
    "OTOMEDIUS_VERIFY_TIMEOUT",
}


def fail(message):
    print("verify-binary: FAIL: %s" % message, file=sys.stderr)
    raise SystemExit(1)


def grep(pattern, text):
    return re.search(pattern, text) is not None


def app_installed():
    return subprocess.run(
        [FLATPAK, "info", APP], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    ).returncode == 0


def local_target():
    """Command, working directory and environment for the local test build."""
    binary = Path(BIN).expanduser().resolve() if BIN else ROOT / "out" / "dev" / "otomedius-recomp"
    directory = Path(DIR).expanduser().resolve() if DIR else ROOT / "out" / "game"
    if not (binary.is_file() and os.access(binary, os.X_OK)):
        fail("no executable at %s (run: python3 agent_tools/build_local.py, or set OTOMEDIUS_BIN)" % binary)
    if not (directory / "otomedius.exe").is_file():
        fail("no otomedius.exe in %s (set OTOMEDIUS_DIR, or pass a dump to agent_tools/build_local.py)" % directory)

    env = dict(os.environ)
    env["SDL_VIDEODRIVER"] = "offscreen"
    env["SDL_AUDIODRIVER"] = "dummy"
    env["OTOMEDIUS_BOOTDBG"] = "1"
    if not STATE_STOP:
        env["OTOMEDIUS_QUIT_AT"] = FRAMES
    return [str(binary), "."], directory, env, str(binary)


def passthrough_env():
    """OTOMEDIUS_* switches from the caller, for `flatpak run --env`."""
    return [
        "--env=%s=%s" % (name, value)
        for name, value in sorted(os.environ.items())
        if name.startswith("OTOMEDIUS_") and name not in VERIFY_ONLY
    ]


def flatpak_target():
    """Command for the installed Flatpak; environment goes through --env."""
    if FLATPAK is None:
        fail("flatpak is not installed")
    if not app_installed():
        fail("no installed Flatpak %s (run: python3 build.py)" % APP)
    command = [
        FLATPAK,
        "run",
        "--die-with-parent",
        *passthrough_env(),
        "--env=SDL_VIDEODRIVER=offscreen",
        "--env=SDL_AUDIODRIVER=dummy",
        "--env=OTOMEDIUS_BOOTDBG=1",
    ]
    if not STATE_STOP:
        command.append("--env=OTOMEDIUS_QUIT_AT=%s" % FRAMES)
    command.append(APP)
    return command, None, None, "flatpak run " + APP


def main():
    if TARGET == "local":
        command, directory, env, label = local_target()
    elif TARGET == "flatpak":
        command, directory, env, label = flatpak_target()
    else:
        fail("OTOMEDIUS_VERIFY_TARGET must be 'local' or 'flatpak', not %r" % TARGET)

    try:
        TMP.mkdir(parents=True, exist_ok=True)
    except OSError:
        raise SystemExit(1)

    print(
        "verify-binary: running %s %s (log: %s)"
        % (
            label,
            "until game state %s" % os.environ["OTOMEDIUS_QUIT_STATE"]
            if STATE_STOP
            else "for %s presents" % FRAMES,
            LOG,
        ),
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

    print("verify-binary: PASS (state 5 reached, clean exit)")


if __name__ == "__main__":
    main()
