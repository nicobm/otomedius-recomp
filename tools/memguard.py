"""Fail-fast memory guard for the VM builds.

Heavy steps (PE discovery, C compilation, cargo builds) are monitored in the
background.  When either RAM or /dev/shm drops to 10% free it prints a WARNING;
at 5% it prints an ABORT line and terminates the process immediately with
status 3, so an agent reading the log notices and stops the whole task.  Any
*new* swap usage during a build is also warned, and more than
OTOMEDIUS_SWAP_ABORT_MB (default 128 MB) aborts; any swap is warned.

Thresholds: OTOMEDIUS_MEM_WARN_PCT / OTOMEDIUS_MEM_ABORT_PCT (defaults 10/5).
OTOMEDIUS_MEMGUARD=0 disables the guard entirely.
"""

import os
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

SHM = Path("/dev/shm")
_stop = threading.Event()
_thread = None
_warned = set()
_swap_baseline = None


def _notify(title, message, urgency):
    """Best-effort GNOME notification; never blocks or fails the build."""
    if os.environ.get("OTOMEDIUS_MEMGUARD_NOTIFY") == "0":
        return
    try:
        subprocess.Popen(
            ["notify-send", "-a", "MEMGUARD", "-u", urgency, title, message],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
    except OSError:
        pass


def _pct_config(name, default):
    try:
        return float(os.environ.get(name, default))
    except ValueError:
        return default


def _swap_used_mb():
    try:
        fields = {}
        for line in Path("/proc/meminfo").read_text().splitlines():
            key, value = line.split(":", 1)
            fields[key] = int(value.split()[0]) // 1024
        return max(0, fields.get("SwapTotal", 0) - fields.get("SwapFree", 0))
    except (OSError, ValueError):
        return 0


def _percentages():
    """Return (ram_free_pct, shm_free_pct); None means unknown."""
    ram = None
    try:
        fields = {}
        for line in Path("/proc/meminfo").read_text().splitlines():
            key, value = line.split(":", 1)
            fields[key] = int(value.split()[0])
        if fields.get("MemTotal"):
            ram = 100.0 * fields.get("MemAvailable", 0) / fields["MemTotal"]
    except (OSError, ValueError):
        pass
    shm = None
    if SHM.is_dir():
        usage = shutil.disk_usage(SHM)
        if usage.total:
            shm = 100.0 * usage.free / usage.total
    return ram, shm


def _evaluate(label):
    warn = _pct_config("OTOMEDIUS_MEM_WARN_PCT", 10.0)
    abort = _pct_config("OTOMEDIUS_MEM_ABORT_PCT", 5.0)
    ram, shm = _percentages()
    global _swap_baseline
    if _swap_baseline is None:
        _swap_baseline = _swap_used_mb()
    swap_delta = _swap_used_mb() - _swap_baseline
    swap_abort_mb = _pct_config("OTOMEDIUS_SWAP_ABORT_MB", 128.0)
    if swap_delta > 0 and ("swap",) not in _warned:
        _warned.add(("swap",))
        message = "swap grew by %d MB since start (no swap during builds)" % swap_delta
        _notify("MEMGUARD: WARNING", message, "normal")
        print("MEMGUARD: WARNING: " + message, file=sys.stderr, flush=True)
    if swap_delta > swap_abort_mb:
        message = "swap grew by %d MB (limit %d MB)" % (swap_delta, swap_abort_mb)
        _notify("MEMGUARD: ABORT", message, "critical")
        print("MEMGUARD: ABORT: " + message, file=sys.stderr, flush=True)
        os._exit(3)

    for kind, value in (("RAM", ram), ("/dev/shm", shm)):
        if value is None:
            continue
        if value <= abort:
            message = "%s - only %.1f%% free %s (limit %.1f%%)" % (
                label, value, kind, abort)
            _notify("MEMGUARD: ABORT", message, "critical")
            print("MEMGUARD: ABORT: " + message, file=sys.stderr, flush=True)
            os._exit(3)
        if value <= warn and (label, kind) not in _warned:
            _warned.add((label, kind))
            message = "%s - %.1f%% free %s (warning at %.1f%%)" % (
                label, value, kind, warn)
            _notify("MEMGUARD: WARNING", message, "normal")
            print("MEMGUARD: WARNING: " + message, file=sys.stderr, flush=True)


def check(label):
    """One-shot check; also used before starting a monitored step."""
    if os.environ.get("OTOMEDIUS_MEMGUARD") == "0":
        return
    _evaluate(label)


def start_monitor(label):
    """Poll every 2 s while a heavy step runs; abort immediately at 5%."""
    global _thread
    if os.environ.get("OTOMEDIUS_MEMGUARD") == "0" or _thread is not None:
        return
    global _swap_baseline
    _swap_baseline = _swap_used_mb()
    _stop.clear()

    def run():
        while not _stop.wait(2.0):
            _evaluate(label)

    _thread = threading.Thread(target=run, name="memguard", daemon=True)
    _thread.start()


def stop_monitor():
    global _thread
    _stop.set()
    if _thread is not None:
        _thread.join(timeout=3.0)
        _thread = None
