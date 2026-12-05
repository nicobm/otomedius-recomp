#!/usr/bin/env python3
"""Build and install the Otomedius Flatpak locally.

This is the only build: the game is compiled inside the Freedesktop SDK, never
on the host.  Paths are resolved against the repository, so the script can run
from anywhere.  On Fedora it creates a dedicated toolbox container; on other
distributions it installs distrobox with the host package manager and creates a
Fedora container.  `flatpak-builder` runs inside that container, so the host is
never polluted with build packages.  Flatpak runtimes, the Rust SDK extension
and the app itself are installed through flatpak in the user installation,
which the host also sees. The `flatpak/` directory holds only the manifest and
its desktop/metainfo/icon assets; every generated file, including the capstone
wheel, goes under `out/`.

    python3 build.py [--debug] "/path/to/your/game/dump.zip"
    python3 build.py [--debug] /path/to/dump.rar
    python3 build.py [--debug]

With no path it searches the XDG Downloads and Documents folders.  The dump
may be a .zip, .rar, .7z or an extracted folder: the script looks inside it
for otomedius.exe, checks its SHA-256 against agent_tools/exe.sha256 and writes a
normalized game.zip for the manifest.  A path with spaces may be passed
unquoted: the words are joined again.

--debug also installs the <app-id>.Debug runtime (the debug symbols that
flatpak-builder splits out of the build); it is only useful with gdb and is
not needed to play, so it is not installed by default.

The manifest uses this directory as its source tree and a generic game.zip
for the game data: the repository never hardcodes the name of a particular
dump, and no source snapshot is needed.  agent_tools/find_game.py does the
searching, hash check and zip normalization.  `build.py --inside-sandbox` does
the translation, compile/link and /app install inside the sandbox, reusing the
native pipeline in agent_tools/test_build.py.  The Freedesktop Platform
and SDK 26.08 are installed automatically if they are missing, and the Python
build dependency is downloaded into out/wheels/ on the first run; the
Flatpak build itself has no network access.

The result is exported to the persistent repo/ directory and installed
through one local remote, "otomedius-local", which is left disabled: the app
is built locally, so `flatpak update` has nothing to fetch.  To update it,
run this script again.
"""

import argparse
import hashlib
import os
import platform
import shlex
import shutil
import subprocess
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent
APP_ID = "io.github.nicobm.OtomediusRecomp"
DEBUG_ID = APP_ID + ".Debug"
LOCAL_REMOTE = "otomedius-local"
TOOLBOX_NAME = "otomedius-recomp"
IN_TOOLBOX_ENV = "OTOMEDIUS_IN_TOOLBOX"
DISTROBOX_NAME = "otomedius-recomp"
IN_DISTROBOX_ENV = "OTOMEDIUS_IN_DISTROBOX"
IN_SANDBOX_ENV = "OTOMEDIUS_IN_SANDBOX"
MANIFEST = "flatpak/" + APP_ID + ".yml"
RUNTIME_REF = "org.freedesktop.Platform//26.08"
SDK_REF = "org.freedesktop.Sdk//26.08"
RUST_SDK_REF = "org.freedesktop.Sdk.Extension.rust-stable//26.08"
# The WMV3 decoder used by the intro lives in the codecs-extra extension.
# Its branch is the runtime version plus "-extra" (Freedesktop SDK 25.08+).
CODECS_REF = "org.freedesktop.Platform.codecs-extra//26.08-extra"
WHEELS = ROOT / "out" / "wheels"
CAPSTONE = "capstone-5.0.9-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl"
CAPSTONE_SHA256 = "273fd8d747d2e35c88f91450be51a603ecfaafb00d96d9f315dcb8689c86193e"
CAPSTONE_URL = (
    "https://files.pythonhosted.org/packages/d1/39/17747862222bb062e86b501f1f148d5ff589b77908b080d30f7f085cbfb7/"
    + CAPSTONE
)
FLATPAK_REMOTES = ("flathub", "flathub-verified_floss", "flathub-floss", "fedora")


def say(*parts):
    print(*parts, flush=True)


def die(message):
    print("error: %s" % message, file=sys.stderr)
    raise SystemExit(1)


def have(command):
    return shutil.which(command) is not None


def run(command, *, check=True, quiet=False):
    result = subprocess.run(command, text=True, capture_output=quiet)
    if check and result.returncode != 0:
        if quiet and result.stderr:
            print(result.stderr.rstrip(), file=sys.stderr)
        die("command failed: %s" % " ".join(str(word) for word in command))
    return result


def capture(command):
    result = subprocess.run(command, text=True, capture_output=True)
    if result.returncode != 0:
        return None
    return result.stdout


def first_line(text):
    lines = [line for line in text.splitlines() if line.strip()]
    return lines[0] if lines else ""


def os_name():
    release = Path("/etc/os-release")
    if release.is_file():
        for line in release.read_text(errors="replace").splitlines():
            if line.startswith(("PRETTY_NAME=", "NAME=")):
                return line.split("=", 1)[1].strip().strip('"')
    return "your distribution"


def is_fedora():
    release = Path("/etc/os-release")
    if not release.is_file():
        return False
    for line in release.read_text(errors="replace").splitlines():
        if line == "ID=fedora":
            return True
    return False


def in_toolbox():
    if os.environ.get(IN_TOOLBOX_ENV) == "1":
        return True
    return Path("/run/.toolboxenv").exists() or Path("/.toolboxenv").exists()


def graphical_session():
    return bool(os.environ.get("WAYLAND_DISPLAY") or os.environ.get("DISPLAY"))


def as_root(command):
    """Run a host package-manager command, asking for the password."""
    if graphical_session() and have("pkexec"):
        return ["pkexec", *command]
    if have("sudo"):
        return ["sudo", *command]
    die("this step needs administrator rights; run it as root or install the package manually")


def in_distrobox():
    if os.environ.get(IN_DISTROBOX_ENV) == "1":
        return True
    return bool(os.environ.get("DISTROBOX_ENTER_PATH"))


def in_build_container():
    return in_toolbox() or in_distrobox()


def package_install_command(package):
    """Return the host package-manager command that installs `package`."""
    managers = (
        ("apt", ["apt", "install", "-y", package]),
        ("apt-get", ["apt-get", "install", "-y", package]),
        ("dnf", ["dnf", "install", "-y", package]),
        ("yum", ["yum", "install", "-y", package]),
        ("pacman", ["pacman", "-S", "--noconfirm", package]),
        ("zypper", ["zypper", "install", "-y", package]),
        ("apk", ["apk", "add", package]),
        ("xbps-install", ["xbps-install", "-y", package]),
        ("eopkg", ["eopkg", "install", "-y", package]),
        ("emerge", ["emerge", "--ask=n", "app-containers/" + package]),
        ("nix-env", ["nix-env", "-iA", "nixpkgs." + package]),
        ("guix", ["guix", "install", package]),
    )
    for manager, command in managers:
        if have(manager):
            return manager, command
    return None, None


def ensure_distrobox():
    """Install distrobox if needed and create the build container."""
    if not have("distrobox"):
        manager, command = package_install_command("distrobox")
        if command is None:
            print("error: distrobox is not installed and no package manager was detected", file=sys.stderr)
            print("  install distrobox (and podman or docker) with your system's package manager", file=sys.stderr)
            raise SystemExit(1)
        say("Installing distrobox with %s (administrator password may be requested)..." % manager)
        needs_root = command[0] not in ("nix-env", "guix")
        result = run(as_root(command) if needs_root else command, check=False)
        if result.returncode != 0:
            die("could not install distrobox with %s" % manager)
    if not have("distrobox"):
        die("distrobox is still unavailable after installation")

    # distrobox needs a container engine; the package usually pulls one in.
    if not (have("podman") or have("docker")):
        die("distrobox needs podman or docker; install one and run this again")

    output = capture(["distrobox", "list"]) or ""
    if DISTROBOX_NAME not in output:
        say("Creating distrobox container %s (one time)..." % DISTROBOX_NAME)
        created = run(["distrobox", "create", "--name", DISTROBOX_NAME,
                       "--image", "fedora:latest", "--yes"], check=False)
        if created.returncode != 0:
            created = run(["distrobox", "create", "--name", DISTROBOX_NAME,
                           "--image", "fedora:latest"], check=False)
        if created.returncode != 0:
            die("could not create the distrobox container")

    check = run(["distrobox", "enter", DISTROBOX_NAME, "--", "sh", "-c",
                 "command -v flatpak-builder"], check=False, quiet=True)
    if check.returncode != 0:
        say("Installing flatpak-builder inside the distrobox (one time)...")
        install = run(["distrobox", "enter", DISTROBOX_NAME, "--", "sudo", "dnf", "install", "-y",
                       "flatpak", "flatpak-builder", "python3"], check=False, quiet=True)
        if install.returncode != 0:
            if install.stderr:
                print(install.stderr.rstrip(), file=sys.stderr)
            die("could not install flatpak-builder inside the distrobox")
        check = run(["distrobox", "enter", DISTROBOX_NAME, "--", "sh", "-c",
                     "command -v flatpak-builder"], check=False, quiet=True)
        if check.returncode != 0:
            die("flatpak-builder is not available in the distrobox")


def reexec_in_distrobox(argv):
    script = str(Path(__file__).resolve())
    inner = "cd %s && %s=1 python3 %s %s" % (
        shlex.quote(str(ROOT)), IN_DISTROBOX_ENV, shlex.quote(script),
        " ".join(shlex.quote(arg) for arg in argv),
    )
    result = run(["distrobox", "enter", DISTROBOX_NAME, "--", "bash", "-lc", inner], check=False)
    raise SystemExit(result.returncode)


def toolbox_has_container():
    output = capture(["toolbox", "list", "--containers"])
    if output is None:
        return False
    for line in output.splitlines():
        if TOOLBOX_NAME in line.split():
            return True
    return False


def ensure_toolbox():
    """Create the build toolbox and install flatpak-builder inside it.

    The host is never modified: package installation happens only inside the
    container.  Flatpak runtimes and the app itself still go through flatpak.
    """
    if not have("toolbox"):
        say("  Fedora needs the 'toolbox' command for the build container.")
        say("  Install it with your system's package manager, then run this again.")
        raise SystemExit(1)
    if not toolbox_has_container():
        say("Creating toolbox container %s (one time)..." % TOOLBOX_NAME)
        result = run(["toolbox", "create", "--container", TOOLBOX_NAME], check=False)
        if result.returncode != 0:
            die("could not create toolbox container %s" % TOOLBOX_NAME)
    check = run(["toolbox", "run", "--container", TOOLBOX_NAME, "sh", "-c",
                 "command -v flatpak-builder"], check=False, quiet=True)
    if check.returncode != 0:
        say("Installing flatpak-builder inside the toolbox (one time)...")
        install = run(["toolbox", "run", "--container", TOOLBOX_NAME, "sudo", "dnf", "install", "-y",
                       "flatpak", "flatpak-builder", "python3"], check=False, quiet=True)
        if install.returncode != 0:
            if install.stderr:
                print(install.stderr.rstrip(), file=sys.stderr)
            die("could not install flatpak-builder inside the toolbox")
        check = run(["toolbox", "run", "--container", TOOLBOX_NAME, "sh", "-c",
                     "command -v flatpak-builder"], check=False, quiet=True)
        if check.returncode != 0:
            die("flatpak-builder is not available in the toolbox")


def reexec_in_toolbox(argv):
    script = str(Path(__file__).resolve())
    inner = "cd %s && %s=1 python3 %s %s" % (
        shlex.quote(str(ROOT)), IN_TOOLBOX_ENV, shlex.quote(script),
        " ".join(shlex.quote(arg) for arg in argv),
    )
    result = run(["toolbox", "run", "--container", TOOLBOX_NAME, "bash", "-lc", inner], check=False)
    raise SystemExit(result.returncode)


def print_install_hint():
    say("  Detected: %s" % os_name())
    if is_fedora():
        say("  This script prepares its own toolbox container and never runs dnf on the host.")
        say("  Run it again once 'toolbox' is available.")
        return
    say("  This script prepares its own distrobox container and installs the")
    say("  build tools there, without changing your host packages beyond distrobox.")
    hints = (
        ("apt", "sudo apt install flatpak flatpak-builder"),
        ("apt-get", "sudo apt-get install flatpak flatpak-builder"),
        ("dnf", "sudo dnf install flatpak flatpak-builder"),
        ("yum", "sudo yum install flatpak flatpak-builder"),
        ("pacman", "sudo pacman -S flatpak flatpak-builder"),
        ("zypper", "sudo zypper install flatpak flatpak-builder"),
        ("apk", "sudo apk add flatpak flatpak-builder"),
        ("xbps-install", "sudo xbps-install -S flatpak flatpak-builder"),
        ("eopkg", "sudo eopkg install flatpak flatpak-builder"),
        ("emerge", "sudo emerge --ask sys-apps/flatpak dev-util/flatpak-builder"),
        ("nix-env", "nix-env -iA nixpkgs.flatpak nixpkgs.flatpak-builder"),
        ("guix", "guix install flatpak flatpak-builder"),
    )
    for manager, command in hints:
        if have(manager):
            say("  Install them with:")
            say("    " + command)
            say("  Then run this script again.")
            return
    say("  Install the packages 'flatpak' and 'flatpak-builder' with your")
    say("  distribution's package manager.")
    say("  Then run this script again.")


# --deps: report the host dependencies and install the missing ones.  The
# Flatpak build itself runs in the SDK, so the host needs only flatpak,
# flatpak-builder and python3.
def flatpak_deps():
    missing = []
    say("Host dependencies for the Flatpak build:")
    say("  %-16s %s" % ("python3", "Python " + platform.python_version()))
    for command, label in (("flatpak", "flatpak"), ("flatpak-builder", "flatpak-builder")):
        if have(command):
            version = first_line(capture([command, "--version"]) or "")
            say("  %-16s %s" % (label, version or "?"))
        else:
            say("  %-16s %s" % (label, "MISSING"))
            missing.append(command)

    if missing:
        say("Missing: %s" % " ".join(missing))
        print_install_hint()
    else:
        say("All host dependencies found.")


def flatpak_ref_installed(ref):
    return subprocess.run(["flatpak", "info", ref], capture_output=True).returncode == 0


def flatpak_has_remote(scope, name):
    # `flatpak remotes` hides disabled remotes unless --show-disabled is given,
    # and otomedius-local is disabled between builds; without it, a second run
    # would not find the remote and `remote-add` would fail with
    # "Remote otomedius-local already exists".  Older flatpak has no
    # --show-disabled, so fall back to the plain listing.
    output = capture(["flatpak", "remotes", scope, "--show-disabled", "--columns=name"])
    if output is None:
        output = capture(["flatpak", "remotes", scope, "--columns=name"])
    if output is None:
        return False
    return name in (line.strip() for line in output.splitlines())


def flathub_enabled(scope):
    """True when flathub exists in the given installation and is enabled."""
    output = capture(["flatpak", "remotes", scope, "--columns=name,options"])
    if output is None:
        return False
    for line in output.splitlines():
        fields = line.split()
        if fields and fields[0] == "flathub":
            return "disabled" not in fields[1:]
    return False


def ensure_flathub(scope):
    """Make the Flathub remote usable in the selected installation."""
    if flathub_enabled(scope):
        return True

    if not flatpak_has_remote(scope, "flathub"):
        say("Adding flathub to the %s installation..." % scope.strip("-"))
        added = run(
            ["flatpak", "remote-add", scope, "--if-not-exists", "flathub",
             "https://flathub.org/repo/flathub.flatpakrepo"],
            check=False,
        ).returncode == 0
        if not added:
            print("error: could not add the %s flathub remote" % scope.strip("-"), file=sys.stderr)
            return False
    else:
        say("Enabling the disabled %s flathub remote..." % scope.strip("-"))
        enabled = run(
            ["flatpak", "remote-modify", scope, "--enable", "flathub"],
            check=False,
        ).returncode == 0
        if not enabled:
            print("error: could not enable the %s flathub remote" % scope.strip("-"), file=sys.stderr)
            return False

    if not flathub_enabled(scope):
        print("error: the %s flathub remote is still unavailable" % scope.strip("-"), file=sys.stderr)
        return False
    return True


def install_flatpak_ref(ref):
    if flatpak_ref_installed(ref):
        return True

    # Inside the toolbox everything stays in the user installation, which is
    # shared with the host through $HOME.  Outside it, keep the system scope.
    scope = "--user" if in_build_container() else "--system"
    if not ensure_flathub(scope):
        return False
    say("Installing %s from flathub (%s)..." % (ref, scope.strip("-")))
    if run(["flatpak", "install", "-y", scope, "flathub", ref], check=False).returncode == 0:
        if flatpak_ref_installed(ref):
            return True

    print("error: could not install %s" % ref, file=sys.stderr)
    print("  install it manually with:", file=sys.stderr)
    print("    flatpak install -y flathub %s %s %s %s"
          % (RUNTIME_REF, SDK_REF, RUST_SDK_REF, CODECS_REF), file=sys.stderr)
    return False


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def check_sha256(path, expected):
    return path.is_file() and sha256_of(path) == expected


def fetch_wheel(url, path, expected):
    if check_sha256(path, expected):
        return
    part = path.with_name(path.name + ".part")
    part.unlink(missing_ok=True)
    say("Downloading %s..." % path.name)
    request = urllib.request.Request(url, headers={"User-Agent": "otomedius-recomp"})
    for attempt in range(3):
        try:
            with urllib.request.urlopen(request, timeout=60) as response, open(part, "wb") as stream:
                shutil.copyfileobj(response, stream)
            break
        except OSError as exc:
            part.unlink(missing_ok=True)
            if attempt == 2:
                die("could not download %s: %s" % (path.name, exc))
    if not check_sha256(part, expected):
        part.unlink(missing_ok=True)
        print("error: wrong sha256 for %s" % path, file=sys.stderr)
        print("  expected: %s" % expected, file=sys.stderr)
        raise SystemExit(1)
    os.replace(part, path)


def list_refs(*command):
    output = capture(list(command))
    return [line.strip() for line in output.splitlines() if line.strip()] if output else []


def flatpak_origin_of(ref):
    return (capture(["flatpak", "info", "--user", "--show-origin", ref]) or "").strip()


def stale_origins():
    """Origin remotes left by an older `flatpak-builder --install` run."""
    origins = []
    for ref in list_refs("flatpak", "list", "--user", "--all", "--columns=ref"):
        if not (
            ref.startswith("app/" + APP_ID + "/")
            or ref.startswith(APP_ID + "/")
            or ref.startswith("runtime/" + DEBUG_ID + "/")
            or ref.startswith(DEBUG_ID + "/")
        ):
            continue
        origin = flatpak_origin_of(ref)
        if origin in ("", "-", LOCAL_REMOTE) or not origin.endswith("-origin"):
            continue
        if origin not in origins:
            origins.append(origin)
    return origins


def game_zip(dump):
    command = [
        sys.executable,
        str(ROOT / "agent_tools" / "find_game.py"),
        "--sha256-file",
        str(ROOT / "agent_tools" / "exe.sha256"),
        "--output",
        str(ROOT / "game.zip"),
    ]
    if dump:
        command += ["--input", dump]
    run(command)


def build_and_install(with_debug, origins):
    say("Building %s (this takes a few minutes)..." % APP_ID)
    run(
        [
            "flatpak-builder",
            "--user",
            "--force-clean",
            "--disable-rofiles-fuse",
            "--repo=" + str(ROOT / "repo"),
            str(ROOT / "build-dir"),
            str(ROOT / MANIFEST),
        ]
    )

    # The remote URL is a file:// URI; the checkout path may contain spaces.
    repo_uri = (ROOT / "repo").as_uri()

    # Do not add --no-enumerate: flatpak hides the refs of a no-enumerate
    # remote from `flatpak remote-ls` unless it has an xa.main-ref set (see
    # flatpak_dir_list_remote_refs), and `flatpak remote-add` does not set one,
    # so the remote would be listed but appear empty.  The remote is disabled
    # after the install instead, which also keeps it out of app stores and
    # updates.
    if flatpak_has_remote("--user", LOCAL_REMOTE):
        run(
            [
                "flatpak",
                "remote-modify",
                "--user",
                "--no-gpg-verify",
                "--no-use-for-deps",
                "--enumerate",
                "--enable",
                "--url=" + repo_uri,
                LOCAL_REMOTE,
            ]
        )
    else:
        run(
            [
                "flatpak",
                "remote-add",
                "--user",
                "--no-gpg-verify",
                "--no-use-for-deps",
                LOCAL_REMOTE,
                repo_uri,
            ]
        )

    # Install the app, plus the debug runtime only with --debug: installing
    # the app does not pull its debug extension.
    # `flatpak remote-ls` prints full refs, `flatpak list` prints them without
    # the kind prefix; both spellings are accepted here.
    refs = []
    for ref in list_refs("flatpak", "remote-ls", "--user", "--all", "--columns=ref", LOCAL_REMOTE):
        if ref.startswith("app/" + APP_ID + "/"):
            refs.append(ref)
        elif ref.startswith(APP_ID + "/"):
            refs.append("app/" + ref)
        elif ref.startswith("runtime/" + DEBUG_ID + "/"):
            if with_debug:
                refs.append(ref)
        elif ref.startswith(DEBUG_ID + "/"):
            if with_debug:
                refs.append("runtime/" + ref)

    if not refs:
        # The remote could not be listed: use the refs the export just wrote
        # (repo/refs/heads/<kind>/<id>/<arch>/<branch>).
        heads = ROOT / "repo" / "refs" / "heads"
        patterns = ["app/" + APP_ID]
        if with_debug:
            patterns.append("runtime/" + DEBUG_ID)
        for pattern in patterns:
            for ref in sorted(heads.glob(pattern + "/*/*")):
                if ref.is_file():
                    refs.append(str(ref.relative_to(heads)))

    if not refs:
        print("error: %s (%s) does not provide %s" % (LOCAL_REMOTE, repo_uri, APP_ID), file=sys.stderr)
        print("  check it with: flatpak remote-ls --user %s" % LOCAL_REMOTE, file=sys.stderr)
        raise SystemExit(1)

    run(["flatpak", "install", "--user", "--reinstall", "--noninteractive", LOCAL_REMOTE, *refs])

    # The debug runtime is opt-in: remove one left installed by an older build
    # (or installed by hand) so it stops showing up as a pinned runtime in
    # `flatpak uninstall --unused`.  Run the script with --debug to keep it.
    if not with_debug:
        for ref in list_refs("flatpak", "list", "--user", "--all", "--columns=ref"):
            if not (ref.startswith("runtime/" + DEBUG_ID + "/") or ref.startswith(DEBUG_ID + "/")):
                continue
            say("Removing the debug runtime %s (use --debug to keep it)..." % ref)
            run(
                ["flatpak", "uninstall", "--user", "-y", "--noninteractive", ref],
                check=False,
                quiet=True,
            )

    # Local builds are updated by running this script, not by `flatpak update`.
    if run(["flatpak", "remote-modify", "--user", "--disable", LOCAL_REMOTE], check=False).returncode != 0:
        print("warning: could not disable the %s remote" % LOCAL_REMOTE, file=sys.stderr)

    # Now the old origin remotes have no installed refs left.  --force is what
    # makes the deletion work: without it flatpak refuses (and prompts to
    # remove the refs) when a remote still has installed refs.
    for remote in origins:
        if not flatpak_has_remote("--user", remote):
            continue
        installed_origins = list_refs("flatpak", "list", "--user", "--all", "--columns=origin")
        if remote in installed_origins:
            print("warning: %s is still the origin of an installed ref; keeping it" % remote, file=sys.stderr)
            continue
        say("Removing the old Flatpak remote %s..." % remote)
        if run(
            ["flatpak", "remote-delete", "--user", "--force", "--noninteractive", remote],
            check=False,
            quiet=True,
        ).returncode != 0:
            print("warning: could not remove the Flatpak remote %s" % remote, file=sys.stderr)

    say("Installed %s. Run it with: flatpak run %s" % (APP_ID, APP_ID))


# --inside-sandbox: the only Flatpak build entry point. The manifest runs this
# in the SDK sandbox; every command here is native. Agent builds use
# agent_tools/test_build.py instead and never touch build.py.

def sandbox_build():
    """Translate and compile the game with the shared native pipeline."""
    sys.path.insert(0, str(ROOT / "agent_tools"))
    import test_build as native

    game = ROOT / "data"
    if not (game / "otomedius.exe").is_file():
        die("no otomedius.exe in %s (the manifest extracts the dump there)" % game)
    if not (game / "Data").is_dir():
        die("no Data/ next to otomedius.exe in %s" % game)
    native.build(game, ROOT / "out" / "gen", ROOT / "out" / "obj",
                 ROOT / "out" / "otomedius-recomp")
    say("Built %s" % (ROOT / "out" / "otomedius-recomp"))


def sandbox_install():
    """Install the built app into /app inside the Flatpak build sandbox."""
    app = Path("/app")
    share = app / "share"
    data = share / "otomedius-recomp"
    files = (
        (ROOT / "out" / "otomedius-recomp", app / "bin" / "otomedius-recomp", 0o755),
        (ROOT / "agent_tools" / "exe.sha256", data / "exe.sha256", 0o644),
        (ROOT / "flatpak" / (APP_ID + ".desktop"),
         share / "applications" / (APP_ID + ".desktop"), 0o644),
        (ROOT / "flatpak" / (APP_ID + ".svg"),
         share / "icons" / "hicolor" / "scalable" / "apps" / (APP_ID + ".svg"), 0o644),
        (ROOT / "flatpak" / (APP_ID + ".metainfo.xml"),
         share / "metainfo" / (APP_ID + ".metainfo.xml"), 0o644),
    )
    for source, target, mode in files:
        if not source.is_file():
            die("missing %s" % source)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        os.chmod(target, mode)

    game = ROOT / "data"
    if not game.is_dir():
        die("missing %s (the manifest extracts the dump there)" % game)
    data.mkdir(parents=True, exist_ok=True)
    shutil.copytree(game, data / "game", dirs_exist_ok=True, symlinks=True)
    say("Installed %s into %s" % (APP_ID, app))


def main(argv):
    parser = argparse.ArgumentParser(description="Build and install the Otomedius Flatpak locally.")
    parser.add_argument(
        "dump",
        nargs="*",
        help="path to the dump (.zip/.rar/.7z or an extracted folder)",
    )
    parser.add_argument(
        "--debug",
        action="store_true",
        help="also install the Debug runtime (gdb symbols)",
    )
    parser.add_argument(
        "--deps",
        action="store_true",
        help="report (and on Fedora install) host dependencies, then exit",
    )
    parser.add_argument(
        "--inside-sandbox",
        action="store_true",
        help="Flatpak manifest mode: build and install into /app, then exit",
    )
    args = parser.parse_args(argv)

    os.chdir(ROOT)

    if args.inside_sandbox:
        os.environ[IN_SANDBOX_ENV] = "1"
        sandbox_build()
        sandbox_install()
        return

    if not in_build_container():
        if is_fedora():
            ensure_toolbox()
            reexec_in_toolbox(argv)
        else:
            ensure_distrobox()
            reexec_in_distrobox(argv)

    if args.deps:
        flatpak_deps()
        return

    # 1. Flatpak tooling.  Nothing is installed on the host: be explicit when
    #    a required command is missing.
    for command in ("flatpak", "flatpak-builder"):
        if not have(command):
            print("error: %s is not installed." % command, file=sys.stderr)
            print_install_hint()
            raise SystemExit(1)

    # 2. The user's game data, under the generic name the manifest expects.
    #    find_game.py resolves the XDG Downloads and Documents folders, checks
    #    the executable hash inside zip/rar/7z dumps and writes game.zip.
    game_zip(" ".join(args.dump) if args.dump else "")

    # 3. The Freedesktop runtime, SDK and Rust extension required by the
    #    manifest.  Always from flathub in the system installation.
    for ref in (RUNTIME_REF, SDK_REF, RUST_SDK_REF, CODECS_REF):
        if not install_flatpak_ref(ref):
            raise SystemExit(1)

    # 4. Python build dependencies.  flatpak-builder needs them before it
    #    starts the build, and the build sandbox has no network: fetch the
    #    exact wheel once and keep it in out/wheels/ (ignored by git).
    WHEELS.mkdir(parents=True, exist_ok=True)
    fetch_wheel(CAPSTONE_URL, WHEELS / CAPSTONE, CAPSTONE_SHA256)

    # 5. Build, export and install for the current user.
    #    `flatpak-builder --install` installs the app through throw-away
    #    "<last-id-component>-origin" remotes (otomediusrecomp-origin,
    #    debug-origin, and otomediusrecomp1-origin/... when those names are
    #    taken).  Those remotes point at the repository of one particular
    #    build, so as soon as the checkout moves, or the repository is rebuilt
    #    elsewhere, every `flatpak update` complains that it cannot find the
    #    ref in that origin remote.  Deleting the remote alone is not enough
    #    either: flatpak then cannot resolve the origin of the installed refs
    #    and reports "Remote ... not found".
    #
    #    Instead, export into the persistent repo/ directory and install from
    #    one stable local remote, "otomedius-local".  The remote is left
    #    disabled: the app is built locally, so `flatpak update` has nothing
    #    to fetch, and a disabled remote cannot fail later (for example if
    #    repo/ is deleted).  To update the app, run this script again.
    origins = stale_origins()
    build_and_install(args.debug, origins)


if __name__ == "__main__":
    main(sys.argv[1:])
