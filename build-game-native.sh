#!/bin/sh
# build-native.sh - build the native Linux binary from your own game dump.
#
#   ./build-native.sh ["/path/to/dump"]     # .zip/.rar/.7z or a folder
#   OTOMEDIUS_DIR=/path/to/game ./build-native.sh
#
# With no argument it reuses out/game, then searches the XDG Downloads and
# Documents folders through tools/find_game.py.  The game data always stays
# local: the recompiler translates your otomedius.exe on this machine.
#
# Requirements (one of):
#   Fedora   sudo dnf install gcc pkgconf-pkg-config SDL3-devel freetype-devel python3-capstone
#   Debian   sudo apt install build-essential pkg-config libsdl3-dev libfreetype-dev python3-capstone
#   Arch     sudo pacman -S gcc pkgconf sdl3 freetype2 python-capstone
#   openSUSE sudo zypper install gcc pkg-config sdl3-devel freetype2-devel python3-capstone
# The script prints the matching command if something is missing.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cd "$ROOT"

OUT="$ROOT/out"
OBJ="$OUT/obj"
GEN="$ROOT/recomp/gen"
BIN="$OUT/otomedius-recomp"

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

# Root operations.  In a graphical session use pkexec so GNOME's polkit dialog
# asks for the password; otherwise fall back to sudo in the terminal.
# OTOMEDIUS_TERMINAL_SUDO=1 forces the terminal prompt.
graphical_session() {
    [ -n "${WAYLAND_DISPLAY:-}" ] || [ -n "${DISPLAY:-}" ]
}
as_root() {
    if [ -z "${OTOMEDIUS_TERMINAL_SUDO:-}" ] && graphical_session &&
       command -v pkexec >/dev/null 2>&1; then
        pkexec "$@"
    else
        sudo "$@"
    fi
}

# Dependency report: what is present (with versions) and what is missing.
dep_summary() {
    printf 'Dependencies:\n'
    if command -v cc >/dev/null 2>&1; then
        printf '  %-12s %s\n' gcc "$(cc --version 2>/dev/null | head -1)"
    else
        printf '  %-12s MISSING\n' gcc
    fi
    if command -v pkg-config >/dev/null 2>&1; then
        printf '  %-12s %s\n' pkg-config "$(pkg-config --version 2>/dev/null)"
        if pkg-config --exists sdl3 2>/dev/null; then
            printf '  %-12s %s\n' SDL3 "$(pkg-config --modversion sdl3 2>/dev/null)"
        else
            printf '  %-12s MISSING (SDL3-devel)\n' SDL3
        fi
        if pkg-config --exists freetype2 2>/dev/null; then
            printf '  %-12s %s\n' FreeType "$(pkg-config --modversion freetype2 2>/dev/null)"
        else
            printf '  %-12s MISSING (freetype-devel)\n' FreeType
        fi
    else
        printf '  %-12s MISSING\n' pkg-config
        printf '  %-12s UNKNOWN (needs pkg-config)\n' SDL3
        printf '  %-12s UNKNOWN (needs pkg-config)\n' FreeType
    fi
    if command -v python3 >/dev/null 2>&1; then
        printf '  %-12s %s\n' python3 "$(python3 --version 2>&1 | head -1)"
        if python3 -c 'import capstone' 2>/dev/null; then
            printf '  %-12s %s\n' capstone "$(python3 -c 'import capstone;print(capstone.__version__)' 2>/dev/null)"
        else
            printf '  %-12s MISSING (python3-capstone)\n' capstone
        fi
    else
        printf '  %-12s MISSING\n' python3
        printf '  %-12s UNKNOWN (needs python3)\n' capstone
    fi
    command -v xargs >/dev/null 2>&1 &&
        printf '  %-12s %s\n' xargs found ||
        printf '  %-12s MISSING (findutils)\n' xargs
    command -v sha256sum >/dev/null 2>&1 &&
        printf '  %-12s %s\n' sha256sum found ||
        printf '  %-12s MISSING (coreutils)\n' sha256sum
    if command -v ffmpeg >/dev/null 2>&1; then
        if ffmpeg -hide_banner -decoders 2>/dev/null | grep -q 'wmv3'; then
            printf '  %-12s %s (WMV3: yes, intro plays)\n' ffmpeg \
                "$(ffmpeg -version 2>/dev/null | head -1)"
        else
            printf '  %-12s %s (WMV3: no, intro skipped)\n' ffmpeg \
                "$(ffmpeg -version 2>/dev/null | head -1)"
        fi
    else
        printf '  %-12s MISSING (intro skipped)\n' ffmpeg
    fi
}

dep_summary

# Print the native build packages for the detected distribution.
print_install_hint() {
    if command -v dnf >/dev/null 2>&1; then
        say "  sudo dnf install gcc pkgconf-pkg-config SDL3-devel freetype-devel python3-capstone"
    elif command -v apt >/dev/null 2>&1 || command -v apt-get >/dev/null 2>&1; then
        say "  sudo apt install build-essential pkg-config libsdl3-dev libfreetype-dev python3-capstone"
    elif command -v pacman >/dev/null 2>&1; then
        say "  sudo pacman -S gcc pkgconf sdl3 freetype2 python-capstone"
    elif command -v zypper >/dev/null 2>&1; then
        say "  sudo zypper install gcc pkg-config sdl3-devel freetype2-devel python3-capstone"
    elif command -v apk >/dev/null 2>&1; then
        say "  sudo apk add build-base pkgconf sdl3-dev freetype-dev py3-capstone"
    elif command -v xbps-install >/dev/null 2>&1; then
        say "  sudo xbps-install -S base-devel pkg-config SDL3-devel freetype-devel python3-capstone"
    elif command -v emerge >/dev/null 2>&1; then
        say "  sudo emerge --ask sys-devel/gcc dev-util/pkgconf media-libs/libsdl3 media-libs/freetype dev-python/capstone"
    else
        say "  install a C compiler, pkg-config, SDL3 + FreeType development"
        say "  packages and the capstone Python module with your package manager"
    fi
    say "  (if your release does not package SDL3 3.4, build it from libsdl-org/SDL"
    say "   or use the optional Flatpak)"
}

tool_missing() {
    printf 'error: %s\n' "$1" >&2
    print_install_hint >&2
    exit 1
}

# 1. Toolchain.  On Fedora, install the missing build packages directly:
#    sudo asks for the password.  Only in an interactive terminal; a
#    script/agent run gets the printed hint instead.
deps=""
command -v cc >/dev/null 2>&1 || deps="$deps gcc"
command -v pkg-config >/dev/null 2>&1 || deps="$deps pkgconf-pkg-config"
command -v python3 >/dev/null 2>&1 || deps="$deps python3"
if command -v pkg-config >/dev/null 2>&1; then
    pkg-config --exists sdl3 || deps="$deps SDL3-devel"
    pkg-config --exists freetype2 || deps="$deps freetype-devel"
else
    deps="$deps SDL3-devel freetype-devel"
fi
python3 -c 'import capstone' 2>/dev/null || deps="$deps python3-capstone"
if [ -n "$deps" ] && command -v dnf >/dev/null 2>&1 && [ -t 0 ]; then
    echo "Missing build packages:$deps"
    echo "Running: dnf install -y$deps"
    if as_root dnf install -y $deps; then
        deps=""
    fi
fi
command -v cc >/dev/null 2>&1 || tool_missing "no C compiler"
command -v pkg-config >/dev/null 2>&1 || tool_missing "no pkg-config"
command -v python3 >/dev/null 2>&1 || tool_missing "no python3"
command -v xargs >/dev/null 2>&1 || die "xargs (findutils) is required"
command -v sha256sum >/dev/null 2>&1 || die "sha256sum (coreutils) is required"
pkg-config --exists sdl3 || tool_missing "SDL3 development files not found"
pkg-config --exists freetype2 || tool_missing "FreeType development files not found"
python3 -c 'import capstone' 2>/dev/null || tool_missing "the capstone Python module is missing"

# The intro movie is WMV3.  Some distros ship an ffmpeg without that decoder
# (Fedora's ffmpeg-free omits it for patent reasons; some openSUSE repos too),
# so the game skips the ~60 s intro automatically when it is missing (no black
# screen).  The script detects the decoder, not the distro.  A full ffmpeg
# plays it: the code is open source, but WMV3/VC-1 carries patent terms in some
# countries, which is why some distros exclude it.  Installing is optional.
wmv3=0
if command -v ffmpeg >/dev/null 2>&1 &&
   ffmpeg -hide_banner -decoders 2>/dev/null | grep -q 'wmv3'; then
    wmv3=1
fi
if [ "$wmv3" = 0 ]; then
    echo ""
    echo "Intro video: WMV3.  Without its decoder the port skips the ~60 s intro."
    echo "The code is open source, but WMV3/VC-1 may carry patent terms."
    if [ -t 0 ]; then
        if command -v dnf >/dev/null 2>&1; then
            echo "  1) ffmpeg-free (Fedora)      intro skipped            [default]"
            echo "  2) full ffmpeg (RPM Fusion)  intro plays"
            printf 'Install an ffmpeg now? [1/2/N] '
            read -r ffchoice || ffchoice=""
            case "$ffchoice" in
                1)
                    command -v ffmpeg >/dev/null 2>&1 ||
                    as_root dnf install -y ffmpeg-free
                    ;;
                2)
                    as_root dnf install -y \
                        "https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm" ||
                        true
                    as_root dnf swap -y ffmpeg-free ffmpeg --allowerasing || true
                    ;;
                *)  echo "Keeping the intro skipped." ;;
            esac
        elif command -v apt >/dev/null 2>&1 || command -v apt-get >/dev/null 2>&1; then
            printf 'Install ffmpeg (includes WMV3)? [y/N] '
            read -r ffchoice || ffchoice=""
            case "$ffchoice" in
                y|Y) as_root apt install -y ffmpeg ;;
                *)  echo "Keeping the intro skipped." ;;
            esac
        elif command -v pacman >/dev/null 2>&1; then
            printf 'Install ffmpeg (includes WMV3)? [y/N] '
            read -r ffchoice || ffchoice=""
            case "$ffchoice" in
                y|Y) as_root pacman -S --noconfirm ffmpeg ;;
                *)  echo "Keeping the intro skipped." ;;
            esac
        elif command -v zypper >/dev/null 2>&1; then
            printf 'Install ffmpeg? (the Packman repo has the full one) [y/N] '
            read -r ffchoice || ffchoice=""
            case "$ffchoice" in
                y|Y) as_root zypper --non-interactive install ffmpeg ;;
                *)  echo "Keeping the intro skipped." ;;
            esac
        elif command -v apk >/dev/null 2>&1; then
            printf 'Install ffmpeg (includes WMV3)? [y/N] '
            read -r ffchoice || ffchoice=""
            case "$ffchoice" in
                y|Y) as_root apk add ffmpeg ;;
                *)  echo "Keeping the intro skipped." ;;
            esac
        else
            echo "  install a full ffmpeg with the WMV3 decoder to play it"
            echo "  (otherwise the intro is skipped)"
        fi
    else
        echo "  (non-interactive: the intro stays skipped; install a full ffmpeg to play it)"
    fi
fi

# 2. Game data: an extracted folder, or an archive normalized to out/game.zip
#    and extracted to out/game.
INPUT=${1:-${OTOMEDIUS_DIR:-}}
GAME_DIR=""
if [ -n "$INPUT" ] && [ -d "$INPUT" ] && [ -f "$INPUT/otomedius.exe" ]; then
    GAME_DIR=$(CDPATH= cd -- "$INPUT" && pwd)
elif [ -n "$INPUT" ] && [ -f "$INPUT" ] && [ "$(basename -- "$INPUT")" = "otomedius.exe" ]; then
    GAME_DIR=$(CDPATH= cd -- "$(dirname -- "$INPUT")" && pwd)
else
    mkdir -p "$OUT"
    if [ -n "$INPUT" ]; then
        python3 tools/find_game.py --sha256-file recomp/exe.sha256 \
            --output "$OUT/game.zip" --input "$INPUT"
    else
        python3 tools/find_game.py --sha256-file recomp/exe.sha256 \
            --output "$OUT/game.zip"
    fi
    GAME_DIR="$OUT/game"
    if [ ! -f "$GAME_DIR/otomedius.exe" ] ||
       [ "$OUT/game.zip" -nt "$GAME_DIR/otomedius.exe" ]; then
        say "Extracting $OUT/game.zip -> $GAME_DIR ..."
        rm -rf "$GAME_DIR"
        mkdir -p "$GAME_DIR"
        python3 -m zipfile -e "$OUT/game.zip" "$GAME_DIR"
    fi
fi
[ -f "$GAME_DIR/otomedius.exe" ] || die "no otomedius.exe in $GAME_DIR"
[ -d "$GAME_DIR/Data" ] || die "no Data/ next to otomedius.exe in $GAME_DIR"

EXPECTED=$(head -n 1 recomp/exe.sha256 | cut -d' ' -f1)
ACTUAL=$(sha256sum "$GAME_DIR/otomedius.exe" | cut -d' ' -f1)
[ "$ACTUAL" = "$EXPECTED" ] ||
    die "unsupported otomedius.exe (sha256 $ACTUAL, expected $EXPECTED)"

# 3. Translate the executable to C (recomp/gen, ignored by git).
say "Recompiling otomedius.exe -> recomp/gen ..."
python3 tools/recomp/recomp.py --exe "$GAME_DIR/otomedius.exe" --out "$GEN" \
    --expect-sha256 "$EXPECTED"

# 4. Compile the native layer and the generated game, then link.
JOBS=$(nproc 2>/dev/null || echo 4)
rm -rf "$OBJ"
mkdir -p "$OBJ"
CFLAGS="-O2 -std=c11 -w -Inative $(pkg-config --cflags sdl3 freetype2)"
export CFLAGS OBJ

say "Compiling native/ ..."
find native -name '*.c' -print0 |
    xargs -0 -P "$JOBS" -I{} sh -c \
        'f="$1"; cc $CFLAGS -c "$f" -o "$OBJ/$(basename "$f" .c).o"' _ {}

say "Compiling the recompiled game ($(find "$GEN" -name 'rc_*.c' | wc -l) files) ..."
find "$GEN" -name 'rc_*.c' -print0 |
    xargs -0 -P "$JOBS" -I{} sh -c \
        'f="$1"; cc $CFLAGS -c "$f" -o "$OBJ/$(basename "$f" .c).o"' _ {}

say "Linking $BIN ..."
cc -O2 -o "$BIN" "$OBJ"/*.o -lm -lpthread $(pkg-config --libs sdl3 freetype2)

say ""
say "Built $BIN"
say "Run it with:"
say "  \"$BIN\" \"$GAME_DIR\""
say "Headless test:"
say "  OTOMEDIUS_BIN=\"$BIN\" OTOMEDIUS_DIR=\"$GAME_DIR\" sh tests/smoke.sh"
