# Otomedius — native Linux port

Play the 2008 Konami arcade shooter **Otomedius** on Linux, natively — no
emulator, no Wine, no JIT.

## Play it

You need your own copy of the game (the `otomedius.exe` dump). The game data is
not included in this repository.

With Flatpak and `flatpak-builder` installed, building and installing is one
command:

```sh
python3 build.py
```

The script looks for the game in your XDG **Downloads** and **Documents**
folders (usually `~/Downloads` and `~/Documents`, localized on non-English
systems), builds it and installs it. If your game is somewhere else, pass the
path to the `.zip` (or to the extracted folder that contains `otomedius.exe`):

```sh
python3 build.py "/path/to/otomedius.zip"
```

Then open **Otomedius** from your application menu, or run:

```sh
flatpak run io.github.nicobm.OtomediusRecomp
```

The first build takes a few minutes. Under the hood the original executable is
recompiled to native Rust (static recompilation, no emulation) and linked with
the Linux system layer (SDL3, Vulkan or OpenGL).

## For developers

Building locally on the host (no Flatpak) uses
`python3 agent_tools/build_local.py` and
`python3 agent_tools/verify_binary.py`; see
[`docs/RUST_MIGRATION.md`](RUST_MIGRATION.md) for the Rust port status and
[Testing](#testing-headless-silent) for the verification gate.

A build-time memory guard (`agent_tools/memguard.py`) watches RAM and `/dev/shm`:
it warns (plus a GNOME notification) at 20% free and aborts at 5%, and it also
warns on any new swap and aborts above 128 MB. An agent seeing
`MEMGUARD: ABORT` must stop immediately.

Local builds stage the dump and all extracted game files in RAM:
`/dev/shm/otomedius-recomp`, exposed to the verification test as the `out/game`
symlink. Only a full `/dev/shm` falls back to disk. Override with
`OTOMEDIUS_STAGE=<path>` or `OTOMEDIUS_STAGE=0` when explicitly requested.

On Fedora the host toolchain is one command:

```sh
sudo dnf install -y gcc pkgconf-pkg-config SDL3-devel freetype-devel python3-capstone rust cargo
```

`rust`/`cargo` are required for the Rust migration; the Flatpak SDK provides a
fallback at `/usr/lib/sdk/rust-stable/bin`.

Repository layout: all program code is Rust under root-level `src/`; Python is
limited to `agent_tools/` and `build.py`; `flatpak/` holds packaging;
**all Markdown documentation lives in root-level `docs/`**, including
`docs/AGENTS.md`, `docs/BOOKLET.md` and this file.

> **Direction: the recompilation will be 100 % Rust and memory-safe.** The
> final tree contains **no C source**: game, runtime and system layer are Rust;
> Python is only for the recompiler/build tooling and the test scripts. The
> generated game code and system layer are Rust; only `src/legacy_c/rust_abi.c`
> remains (signals, watchdog, thread `setjmp`, `SDL_Event`, x87 80-bit) because
> those cannot be expressed safely yet. All Rust code goes into `src/`, declared by
> `src/Cargo.toml` as a `staticlib` crate with
> `extern "C"` entry points while C callers remain, safe Rust by default, and
> `unsafe` confined to a thin, documented compatibility layer. Every step must
> leave `agent_tools/verify_binary.py` green, and **the ported C file is deleted** once its
> Rust replacement passes. The Flatpak SDK provides Rust at
> `/usr/lib/sdk/rust-stable/bin` when the host has no `rustc`. The step-by-step
> plan is in [`docs/RUST_MIGRATION.md`](RUST_MIGRATION.md).

What "static" means here, precisely:

* Every instruction of the game is decoded once, at build time, and becomes
  native Rust code. At run time there is **no instruction decoder and no
  interpreter loop**: the CPU executes native x86-64 code produced by the
  compiler.
* There is no emulated guest CPU state machine stepping through opcodes: the
  game's registers live in a plain struct (`Cpu`), its branches are local
  block transitions (a `match`/`loop` in Rust) and its calls are native calls
  plus a small dispatcher for computed targets.
* The only "emulated" thing that survives is the **32-bit address space**:
  the game keeps its original pointers, so its memory is mapped inside a
  reserved 4 GiB window of the 64-bit process.
* The result is a normal 64-bit Linux ELF binary: no 32-bit multilib, no
  i386 SDK, no compatibility layer.

> **Legal notice.** This repository contains **no part of the game**: no
> executable, no `.pak`/audio/video data, no DLLs, no code generated from the
> game. You need your own copy of the arcade dump. The build translates *your*
> executable on *your* machine and the result stays on your machine.
> Otomedius is © Konami Digital Entertainment. This project is not affiliated
> with, endorsed by or supported by Konami. Do not open issues asking where to
> find the game.

## Working on this repo

The rules live in [`docs/AGENTS.md`](AGENTS.md), the cumulative engineering log
in [`docs/BOOKLET.md`](BOOKLET.md) (read its index, not the whole file) and the
short current plan in [`docs/HANDOVER_PROMPT.md`](HANDOVER_PROMPT.md).

The user commits and pushes manually. Agents do not run `git commit` or
`git push`, and no GitHub token is handled by the build or test scripts.

## Progress

> Only the **translation** number is measured. The runtime and per-area bars
> are a **milestone checklist turned into a rough percentage**: the weights are
> subjective and move when a milestone is added, split or re-scoped. Read them
> as direction, not precision.

Translation (measured; the Flatpak build prints the `[recomp]` line and leaves
`out/gen/rc_report.txt` inside the sandbox build tree):

```
translation   [███████████████████░]  95.2%   4879 functions · 379 363 instructions
```
`= 1 291 777 / 1 357 495 bytes` of `.text` decoded.

Rust migration (in progress; target 100 % of the translation and the system
layer, memory-safe):

```
rust migration [███████████████████░]  99%*   generated functions, entry point, D3D9, SDL, fonts, kernel32, .x parser, renderer, runtime helpers and native modules ported
```
The generated game code itself is 100% Rust and the verification gate passes with it;
every game, runtime and system-layer module is Rust. The remaining 1% is
`src/legacy_c/rust_abi.c` (563 lines): the x87 80-bit entry points, the signal
handlers/backtrace, the watchdog pthread, the emulated-thread `setjmp`
trampoline, the `SDL_Event` poll and two CPU-index accessors. The 30
`oto_x86_*` ALU helpers generated code calls are Rust exports.
*Tracked by module, not by instruction count: a module counts when its C file is
gone and the verification gate still passes. The 4 884 generated `fn_*` and their
73 756-entry table compile as Rust (`agent_tools/recomp.py --lang rust`); the
full rendered 4700-present gate also passes.

Runtime (estimate: 16 of 22 checklist items):

```
runtime       [███████████████░░░░░]  73%*    16 / 22 milestones
```

Breakdown (same rough estimate, subjective weights):

```
core          [████████████████████] 100%   PE loader, recompiler, CPU runtime
win32         [████████████████████] 100%   kernel32, user32, threads/TLS
arcade I/O    [██████████████████░░]  90%   libacio/libbms/touchpanel, coins, card
graphics 2D   [██████████████████░░]  90%   D3D9 device, DDS/DXT decode, HUD
3D models     [██████████████░░░░░░]  70%   player textured; stage/enemies pending
audio/video   [████████████████████] 100%   dsound mixer, WMV3 + WMAv2
boot/attract  [████████████████████] 100%   logo -> title -> attract (state 5)
gameplay      [██████████░░░░░░░░░░]  50%   heap + Title.bin fixed; post-attract scene is raster-bound
performance   [████████░░░░░░░░░░░░]  40%   ~25 fps software rasteriser
packaging     [████████████████████] 100%   Flatpak build + local install
```

<details>
<summary>Milestones</summary>

- [x] PE loader + emulated 4 GiB address space
- [x] x86-to-C recompiler (95.2 % of `.text`)
- [x] CPU runtime (dispatcher, x87, SSE2, string ops)
- [x] `kernel32` (files, heap, threads, TLS, time, mappings)
- [x] Konami AVS HLE (`libacio`, `libbms`, `libtouchpanel`)
- [x] `user32` window + message loop
- [x] `d3d9` device, caps, objects, transforms
- [x] `d3dx9` textures, DDS/DXT decode, effect stub
- [x] `dsound` voices mixed to SDL3
- [x] DirectShow movie (WMV3 video + WMAv2 audio)
- [x] FreeType fonts and the game's own atlases
- [x] 2D renderer and HUD
- [x] 3D XYZ pipeline and the textured player model
- [x] Boot/attract state machine
- [x] Cabinet inputs and coins
- [x] Virtual e-Amusement card
- [ ] 100 % Rust, memory-safe recompilation (module-by-module migration from C)
- [ ] Draw the stage/enemy containers in the scene (parsed and stored today)
- [ ] Start gameplay after the attract (heap fixed and `Title.bin` loads; the post-attract scene is rasteriser-bound at ~4200)
- [ ] Engine material-to-texture mapping (by-name heuristic today)
- [ ] Replay RNG overlay (`REPLAY RAND ERROR`)
- [ ] Long warning text (the Konami/eAMUSE boot logos are fixed, §26)
- [ ] Performance (software rasteriser runs at ~25 fps)

</details>

Only the translation number comes from a tool (the build log's `[recomp] ...
covered 95.16 %` line; the full report is `out/gen/rc_report.txt` in the
sandbox build tree: 1 291 777 / 1 357 495 bytes); everything else is a
hand-maintained checklist. A milestone can move inside without changing the
count: the `count=0` heap overflow and `Title.bin` are fixed, but "Start
gameplay" stays unchecked until the 4200 transition loop is solved. A local
build (`agent_tools/build_local.py`) takes about a minute; the Flatpak packages the
same tree inside the SDK. The remaining ~4 % of translation is mostly unhandled
mnemonics in CRT/debug code, so the remaining work is runtime/HLE, not more
decoding.

## Status

**Work in progress — not playable yet.** What exists today:

| Component | State |
|---|---|
| PE loader + 4 GiB emulated address space | working |
| x86 → C recompiler (`tools`) | working: ~5 000 functions, ~380 000 instructions, **95 %** of the code section translated |
| Native runtime (CPU state, dispatcher, x87, SSE2, string ops) | working |
| `kernel32` (files, heap, threads, TLS, code pages, time, file mappings) | working |
| Konami AVS layer (`libacio`, `libbms`, `libtouchpanel`) | offline/free-play cabinet emulation |
| `user32` window + message loop | minimal |
| `d3d9`/`d3dx9` objects, math, DDS textures | interfaces verified against `d3d9.h`; textures decode by pixel format (DXT1/3/5, RGB24, R5G6B5, A1R5G5B5, A4R4G4B4) and upload works; `ID3DXEffect` is a working stub (packages that compile HLSL effects now finish loading) |
| `dsound` (device, buffers, lock/play) | working; voices are mixed to SDL3 (volume/pan/rate/loop) |
| `dshow` (opening movie: graph, filter, pin) | interfaces working; the WMV3 intro is decoded with the runtime's ffmpeg and uploaded into the game's own video texture |
| Fonts / text | working: `GGO_GRAY8_BITMAP`/`GGO_BITMAP` implemented; the backend is now Rust (`src/font.rs`); `AddFontMemResourceEx` registers the game's own fonts (DFGothic/DFMincho/DFPOP…) and `SysFont.dds`/`gradius_font.dds` load through a real `D3DXCreateTextureFromFileExA` |
| Renderer (2D, sprites, playfield) | 2D path working (signed-area fix in `draw_tri`); the game runs its main loop, creates a 1280×1024 device and draws every frame (`BeginScene`/`EndScene`/`Present`); the attract HUD is visible; the 3D XYZ pipeline (`W*V*P`, `/w`, viewport, z-buffer, perspective-correct UVs, `DrawPrimitive`/`DrawIndexedPrimitive`) works; the **real `.x` parser** (`src/xmodel.rs`) builds the player's 58-frame hierarchy and the renderer draws all six textured meshes (7 998 faces) with the scene's own camera and light. DXT1/3/5 colour-block interpolation was fixed (per-channel, no more colour speckles) |
| Audio | `dsound` voices are mixed to SDL3 (volume/pan/rate/loop); the intro movie track (WMAv2) plays cleanly through the same stream |

Today the recompiled game boots completely: the MSVC CRT runs, the window is
created, a Direct3D 9 device is created with valid caps at **1280×1024**,
DirectSound 8 comes up, the opening movie's filter graph is driven, the Konami
I/O board answers its boot handshake and the game enters its main loop.  The
x87 emulation was corrected (`fxch`/pop arithmetic), the software rasteriser
draws the 2D console overlay, and the real font atlas is generated with
FreeType and uploaded.  When the dump ships the cabinet art (`bezel.png`), the
game opens fullscreen with the arcade bezel on the sides and the frame fitted
into its transparent screen hole (`F11` goes to the configured window,
1366×768 by default; `OTOMEDIUS_WINDOW_SIZE=800x450` for a small 16:9 test
window).  The
opening WMV3 movie is decoded by the runtime's `ffmpeg` (the `codecs-extra`
runtime extension supplies the WMV3 decoder) and uploaded into the video
texture the game's own DirectShow renderer creates, with its WMAv2 audio
played through SDL3, so the intro can be shown (video + sound) with
`OTOMEDIUS_MOVIE=1` even while the boot sequence is still stuck.
`Esc` or the window button quits cleanly, also in the middle of the movie.

The boot/attract state machine now reaches every pre-game scene by itself
(`KonamiLogo` → `eAMUSELogo` → `Warning` → intro movie → `Title` → attract),
the intro movie advances on wall-clock time (~60 s), and the text uses the
game's real font atlases (`SysFont.dds`, `gradius_font.dds`) — the 180°
rotation that affected every textured quad was a rasteriser bug
(`fabs(area)` in `draw_tri`), now fixed.

Dumps that ship the cabinet tuning file as `otomedius.ini` (not the hard-coded
`oto.ini`) now boot from a clean build: a read-only open of `oto.ini` falls
back to `otomedius.ini` instead of taking the game's error 1086 path, which
suspends every manager.

The Konami logo is now visible: the loader no longer races (a thread
completion flag was uninitialised, which started two loader workers at once),
the attract loader gets through `Player02.pak` up to `Stage01.pak` without an
exception, and the native-thunk table is a fixed array (a `realloc` raced with
the audio mixer thread and crashed the attract).  The software rasteriser now
honours the real FVF, render states (alpha blend/test), stage-0 texture-stage
operations and the sampler's address/filter modes.

The `Title` background is now continuous: `main_visual.dds` is 24 bpp RGB
(not 32 bpp ARGB), so `decode_dds` now classifies by pixel format and
`texture_argb` understands `R8G8B8`, `X8R8G8B8`, `R5G6B5`, `A1R5G5B5` and
`X1R5G5B5`.  The same fix makes the attract tutorial (`catch_demo02`, also
RGB24) visible.  The `dsound` engine is no longer silent: each voice buffer is
mixed into one 48 kHz stereo stream with volume/pan/rate/loop, and the intro
audio no longer stutters (the audio ffmpeg decodes ahead instead of running
with `-re`).

The attract now runs: once the eye-catch ends, `CDemoPlayMan` builds
`CGameMan` and enters state 5, and the 2D HUD (player portrait, bars, buttons)
is drawn. The blocker was not the fade: `D3DXCreateEffect` returned `E_FAIL`,
which aborted the build of `Stage01.pak` (so the package never became ready and
`0x403DB0` suspended every manager with `mask220 = 0xFFFFFFFF`). A functional
`ID3DXEffect` stub lets the package finish loading. The port now also
registers the game's own font files through a real `AddFontMemResourceEx`,
keeps the file-mapping arena out of the heap (it used to overwrite live job
lists), shares one COM vtable per class (a per-object vtable exhausted the
fixed native-thunk table after a few thousand frames), and implements
`GetBackBuffer`/`GetDesc`.

The player model is now **drawn and visible**: the cause of the "drawn and
erased" behaviour was a broken depth-compare table (the D3D `D3DCMP_*` values
were shifted by one, so the default `LESSEQUAL` acted as `GREATEREQUAL` and
every 3D pixel was rejected). On top of that, `GetTransform` did not return the
device transforms (D3D9 defaults to identity), the container draw's matrix is
the engine's camera-to-world matrix, so the model is composed as
`frameWorld × inverse(camera)`, and the depth buffer now follows the bound
render target. The engine's camera and light come from the scene itself
(`GetTransform(PROJECTION)` and the effect's `LightDir`/`LightCol`, which now
have distinct parameter handles).

The model is **textured** too: the engine keeps every decompressed pak image in
emulated memory, so the port scans it once for `DDS` chunks (the chunk stores
`<file>.dds` right before the header), decodes the player's atlases
(`p02_body01`, `p02_bike01`, `p02_gun01`, `p02_hair`, …) and binds them to the
meshes by name. A long-standing bug in the DXT1/3/5 decoder was fixed at the
same time: the 1/3 and 2/3 blend colours were computed on the packed 24-bit
value, so the channels carried into each other and every DXT texture had
coloured speckles.

The network-status banner is gone: the `libbms` HLE now answers
`bms_ea3_get_status_wait` with the "check finished" state, so the game's network
state machine reaches `[0x5de160]=5` and stops drawing the red
`ネットワーク接続状況確認中` overlay.

The port reaches **Stage 01**: with the cabinet auto-input the game leaves the
attract, loads `Stage01.pak`, the stage music and the boss banks, and draws the
stage models. Still open: the software rasteriser is the wall (~11 fps, 1.5M
pixels per frame), the stage hits a NULL function pointer about 1.5 minutes in
(with or without rendering), two `xof 0303txt` models are still unparsed, plus
the `REPLAY RAND ERROR` overlay (the game's replay verification of `rand()`), the
long warning text and the game's own material/texture mapping instead of the
by-name heuristic. The boot logos and the intro (played when the runtime's
`codecs-extra` extension provides WMV3, skipped otherwise) are fixed. Detailed
state in
[`docs/BOOKLET.md`](BOOKLET.md) (§28–§32); the ready-to-paste next-session
prompt is [`docs/HANDOVER_PROMPT.md`](HANDOVER_PROMPT.md).

## Requirements

To **play** (packaged build):

- Linux x86-64 with **Wayland**.
- `flatpak` and `flatpak-builder`: Fedora
  `sudo dnf install flatpak flatpak-builder`. The packaging script installs
  the Freedesktop Platform, SDK 26.08 and the Rust SDK extension on first use;
  no local compiler is needed on the host.
- `python3` (standard library only) to run the packaging script.
- Your own copy of the Otomedius dump: a `.zip`, `.rar` or `.7z` archive, or
  the extracted folder with `otomedius.exe` and `Data/`. Reading RAR/7z needs
  `bsdtar`, `unrar` or `7z`; ZIP needs nothing extra.

To **develop and test** (local build):

- `cc`, `pkg-config`, the SDL3 and FreeType development files and the capstone
  Python module. `python3 agent_tools/build_local.py` prints the package command for
  your distribution when something is missing.
- The same dump; the local build finds it or extracts it to `out/game`.

The SDL3 3.4.20 tarball and the pinned `capstone` wheel are downloaded by the
packaging script on the first run (the sandboxed build itself has no network),
and the intro movie plays through the runtime's `codecs-extra` extension, so no
host `ffmpeg` is involved.

Nothing from the game is downloaded or shipped: the recompiler translates
*your* executable on *your* machine.

## Play (Flatpak)

This is the packaged path for players; development and tests use the local
build in [Testing](#testing-headless-silent).

```sh
git clone https://github.com/nicobm/otomedius-recomp
cd otomedius-recomp
python3 build.py
flatpak run io.github.nicobm.OtomediusRecomp
```

`python3 build.py --deps` checks (and on Fedora installs) the host dependencies
and exits; the build itself never installs packages and never uses Toolbx.

| Distribution | Prerequisites |
|---|---|
| Fedora Workstation | `sudo dnf install flatpak flatpak-builder python3` |
| Debian / Ubuntu / Mint / Pop!_OS | `sudo apt update && sudo apt install flatpak flatpak-builder python3` |
| Arch / Manjaro | `sudo pacman -S flatpak flatpak-builder python` |
| openSUSE / Alpine / Void | `zypper` / `apk` / `xbps-install` equivalents |

On Fedora Atomic, create a toolbox yourself and run the script inside it.
`build.py` installs the Freedesktop platform, SDK and Rust SDK extension only
from **flathub in the system installation**; if the remote is missing or
disabled it asks for the admin password through a GNOME `pkexec` dialog. The
per-user installation is never used for runtimes or SDKs. Manual equivalent:

```sh
flatpak install -y --system flathub \
    org.freedesktop.Platform//26.08 org.freedesktop.Sdk//26.08 \
    org.freedesktop.Sdk.Extension.rust-stable//26.08
```

With no argument the script searches the XDG Downloads and Documents folders
for a dump, checks `otomedius.exe` against
[`agent_tools/exe.sha256`](../agent_tools/exe.sha256) and writes the normalized `game.zip`
the manifest expects. You can also pass the dump explicitly (archive or
extracted folder); spaces are fine without quotes because the script joins the
words again, but quote shell metacharacters such as the parentheses and
brackets in dump names:

```sh
python3 build.py "/path/to/your/otomedius.zip"
python3 build.py /path/to/extracted-game
```

It downloads the pinned `capstone` wheel into `flatpak/wheels/` and rebuilds
everything inside the SDK (SDL3, the recompiled game and the native layer).
The result is installed through one disabled local remote (`otomedius-local`);
run `python3 build.py` again to update it. Debug symbols are split into a
separate runtime and are not installed unless you use `python3 build.py --debug`.
The build sandbox has no network; only SDL3 and the capstone wheel are fetched
by the wrapper.

Sandbox permissions: Wayland only (no X11), PulseAudio, `/dev/dri`,
`/dev/input`, and no access to the home directory, host filesystem or network.
The game binary copies the data to its writable directory on first start via
`src/sandbox.rs`; the manifest sets `SDL_VIDEODRIVER` and `LD_LIBRARY_PATH`.

To validate the packaged artifact instead of the local binary:

```sh
OTOMEDIUS_VERIFY_TARGET=flatpak python3 agent_tools/verify_binary.py
```

If an older install left `flatpak update` complaining about an
`*-origin` remote, run `python3 build.py` again: it reinstalls from
`otomedius-local` before removing those stale remotes. To uninstall:

```sh
flatpak uninstall io.github.nicobm.OtomediusRecomp
flatpak remote-delete --user --force otomedius-local
rm -rf ~/.var/app/io.github.nicobm.OtomediusRecomp repo/
```

## Testing (headless, silent)

The development loop builds and tests **locally**, with the host toolchain:

```sh
python3 agent_tools/build_local.py     # compile -> out/dev/otomedius-recomp
python3 agent_tools/verify_binary.py           # run that binary with the dump in out/game
```

`agent_tools/build_local.py` finds or extracts the dump (same `agent_tools/find_game.py`
path as the Flatpak), checks `cc`/pkg-config/SDL3/FreeType/capstone and builds
`out/dev/`. [`agent_tools/verify_binary.py`](../agent_tools/verify_binary.py) boots the local binary with the
software renderer and SDL's **dummy audio driver**, stops after a fixed number
of presents and checks: clean exit, no dispatch outside the recompiled code,
`CDemoPlayMan` reaching state 5, `CGameMan` leaving `mask220 = 0`, and the
native-thunk table not being exhausted.

The same test can check the packaged app (only when validating the Flatpak):

```sh
OTOMEDIUS_VERIFY_TARGET=flatpak python3 agent_tools/verify_binary.py
```

`OTOMEDIUS_VERIFY_LOG` moves the log, `OTOMEDIUS_VERIFY_FRAMES` shortens the run,
`OTOMEDIUS_BIN`/`OTOMEDIUS_DIR` point at another local binary/dump, and
`OTOMEDIUS_FLATPAK_APP` selects another app id for the Flatpak target.
`OTOMEDIUS_*` variables are forwarded (environment locally, `flatpak run --env`
for the Flatpak), so the cheap no-render state gate is one command:

```sh
OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100 \
  python3 agent_tools/verify_binary.py
```

The script always sets `SDL_AUDIODRIVER=dummy`, so tests are quiet (including
the intro movie's audio).

Run it with a declared hypothesis and read only the relevant lines (for example
`grep "DEMO state"`). Do not attach frame dumps or paste whole logs into the
session: report exit code, sizes and hashes as text.

## Controls

| Action | Keyboard | Gamepad |
|---|---|---|
| Move | Arrows or W A S D | D-pad / left stick |
| Shot (B) | Z or J | A (south) |
| Bomb (C) | X or K | B (east) |
| Power-up (A) | C or L | X (west) |
| Special | touch panel (mouse, pen or touchscreen) | — |
| Start | Enter | Start |
| Coin | 5 or 6 | Back |
| Test mode | F1 | — |
| Service credit | F2 | — |
| Coin mech | F3 | — |
| Fullscreen | F11 | — |
| Quit | Esc | — |

The cabinet has four directions, three action switches (A/B/C, labelled by the
game's own INPUT CHECK screen) and start; the fourth pad button is unused
because the game has no switch for it. The "special" attack is the touch
panel. `F1` opens the game's test mode, `F2` asks for the service credit and
`F3` reports the coin mech line; all three are the cabinet system switches the
game remaps through its own table (BOOKLET §4.17).

Letter keys are read by physical position, so they stay in the same place on
AZERTY, QWERTZ and other layouts.

## How it works

```
 otomedius.exe ──recomp.py --lang rust──▶ out/gen-rs/  (one Rust function
       │                                              │   per x86 function,
       │                                              │   73 756-entry table)
       │                                              │
       └── src/ (Rust: kernel32, d3d9, d3dx9, AVS, renderer, SDL, …) ──cargo──▶ libotomedius_rust.a
             src/legacy_c/rust_abi.c (signals, threads, SDL_Event, x87) ──cc──▶ out/otomedius-recomp
                SDL3 presentation: Vulkan on bare metal, OpenGL/virgl in a Boxes VM
                 └─ build.py ──▶ installed Flatpak (sandbox)
```

- The original image is mapped at its original base address inside a reserved
  4 GiB region, so every 32-bit pointer the game stored in its own memory keeps
  working.
- Every discovered x86 function becomes a Rust function. Registers and flags
  live in a per-thread `cpu_t`; branches inside a function are block
  assignments in a `loop`/`match`.
- `call`, `ret`, indirect jumps and tail jumps leave the generated function and
  come back through a dispatcher that maps a 32-bit address to a
  (function, continuation) pair, so return addresses are first-class entry
  points.
- `fs:` is intercepted for the Windows TEB/SEH chain; x87 uses `long double`
  (80-bit) and the SSE2 registers are modelled per thread.
- Imports are bound to native thunks: `call dword ptr [IAT]` becomes a direct
  call into the Linux implementation, with the Win32 stdcall cleanup applied by
  the wrapper table.

## Layout

| Path | Content |
|---|---|
| `src/` | all Rust game/runtime modules (`lib.rs`, `abi.rs`, `exports.rs`, …) |
| `src/Cargo.toml` | Rust `staticlib` manifest, linked by `build_game.py` |
| `src/legacy_c/` | minimal C shim (`rust_abi.c`: signals, watchdog, thread `setjmp`, `SDL_Event`, x87 `long double`) + shared headers |
| `agent_tools/` | internal agent tooling: PE reader, x86 discovery/decoder, C/Rust emitters, driver |
| `agent_tools/exe.sha256` | hash of the executable the port is validated against |
| `build.py` | packaging for players: dump check, runtime/SDK, capstone wheel, `flatpak-builder`, install |
| `agent_tools/build_game.py`, `agent_tools/install_app.py` | sandbox build (recompile, compile, link) and `/app` staging, all Python |
| `flatpak/` | Flatpak manifest (`io.github.nicobm.OtomediusRecomp.yml`), desktop/metainfo/icon |
| `agent_tools/build_local.py`, `agent_tools/verify_binary.py` | local test build and the verification gate |
| `LICENSE.md` | MIT license |

## Environment variables

The game runs inside the Flatpak sandbox: pass the variables through
`flatpak run --env=NAME=value io.github.nicobm.OtomediusRecomp` (the verify
test does exactly that).

| Variable | Effect |
|---|---|
| `OTOMEDIUS_LOG=1` | loader/import tracing |
| `OTOMEDIUS_LOG=2` | also log every Win32 call |
| `OTOMEDIUS_LOG=3` | also log every dispatcher transfer |
| `OTOMEDIUS_DIR=path` | game directory (default: the current directory) |
| `OTOMEDIUS_WATCH="addr[:n],…"` | trace entries to code addresses (hex) |
| `OTOMEDIUS_WATCHMEM="addr,…"` | dump those globals on every watch hit |
| `OTOMEDIUS_PEEKARGS=1` | also dump the stack arguments at watch hits |
| `OTOMEDIUS_DUMP_FB=frame.ppm` | write one software frame (headless verification); Esc/window close also writes `frame.ppm.quit` |
| `OTOMEDIUS_QUIT_AT=n` | request a clean quit at present `n` (test harness) |
| `OTOMEDIUS_QUIT_STATE=n` | quit `OTOMEDIUS_QUIT_STATE_HOLD` presents (default 60) after `CDemoPlayMan` reaches state `n` |
| `OTOMEDIUS_EMPTY_ROOT=1` | return an empty root for unparsed models (fixes the count=0 heap overflow; exposes the attract transition hang) |
| `OTOMEDIUS_DUMP_AT=n` | which frame to dump (default 200) |
| `OTOMEDIUS_TEST_QUAD=1\|2` | renderer self-test / texture preview |
| `OTOMEDIUS_TEXTURES=1` | real `LockRect`/surface uploads (see HANDOVER §7.6) |
| `OTOMEDIUS_CHKSUM=1` | keep the original `ChkSum.bin` integrity gate |
| `OTOMEDIUS_AUTOCOIN=1` | pulse the coin line every 2 s (input testing) |
| `OTOMEDIUS_AUTOSTART=1` | also pulse Start, once the attract gameplay scene is running |
| `OTOMEDIUS_AUTOINPUT_AT=n` | override that wait: only pulse from input frame `n` |
| `OTOMEDIUS_CARD=1\|<16 hex>` | virtual e-Amusement card, data in `<game dir>/card/<id>/` (BOOKLET §18) |
| `OTOMEDIUS_CARD_PIN=1` | with the virtual card, keep the PIN entry (skipped by default) |
| `OTOMEDIUS_BADTARGET=skip` | report missing functions instead of aborting |
| `OTOMEDIUS_BEZEL=path` | cabinet artwork (default: `bezel.png` next to the game) |
| `OTOMEDIUS_BEZEL=0` | disable the cabinet artwork |
| `OTOMEDIUS_WINDOWED=1` | start in a window instead of fullscreen |
| `OTOMEDIUS_WINDOW_SIZE=WxH` | windowed size (default 1366x768; tests use e.g. `800x450`) |
| `OTOMEDIUS_RENDERER=vulkan\|opengl` | force the SDL presentation backend (default: Vulkan on bare metal, OpenGL/virgl in a GNOME Boxes/QEMU VM) |
| `OTOMEDIUS_NORENDER=1` | skip rasterisation and presentation for fast state tests (no pixels) |
| `OTOMEDIUS_TIMING=1` | log every frame slower than 100 ms with its draw counts |
| `OTOMEDIUS_FULLSCREEN=1` | force fullscreen when there is no bezel |
| `OTOMEDIUS_MOVIE=1` | create the game's movie-player manager and show the intro video |
| `OTOMEDIUS_MOVIE_PREVIEW=1` | play the intro video on top of the frame, without the game's manager |
| `OTOMEDIUS_MOVIE_FILE=path` | override the movie file (path inside the sandbox) |
| `OTOMEDIUS_MOVIE_SIZE=WxH` | override the movie size used by the decoder (default 640x512) |
| `OTOMEDIUS_NATIVE_MOVIE=1` | leave the movie to the game's own `0x43F540` draw instead of compositing the texture (diagnostic) |
| `OTOMEDIUS_LOADER_GUARD=1` | force the async loader to report "done" after ~7 s (old workaround, off by default) |
| `OTOMEDIUS_BOOTDBG=1` | trace the boot/attract state machine, the loader (`LOADER` lines), the `CGameMan` constructor, `0x403DB0` log ids and corrupted job lists |
| `OTOMEDIUS_MALLOCDBG=1` | with `OTOMEDIUS_BOOTDBG`, also print the first 400 `MallocLocal` calls |
| `OTOMEDIUS_EFFECTDBG=1` | print the first `D3DXCreateEffect` shader blobs (size and ASCII preview) |
| `OTOMEDIUS_TRIPWIRE=addr[,addr…]` | abort with a dispatch trace when one of those dwords stops looking like code (wild-write detector) |
| `OTOMEDIUS_TEXDBG=1` | print every texture object creation and upload |
| `OTOMEDIUS_TEXDUMP=WxH` | dump the first decoded texture of that size to `/tmp/opencode/tex_<obj>.ppm` |
| `OTOMEDIUS_SYSFONT=1` | ignore the game's embedded fonts and use the system font |
| `OTOMEDIUS_WATCHDOG=1` | dump every emulated thread's state every 2 s (deadlock diagnosis) |
| `OTOMEDIUS_DUMP_EVERY=n` | with `OTOMEDIUS_DUMP_FB`, dump a frame every `n` presents starting at `OTOMEDIUS_DUMP_AT` (files get a `.NNNNN` suffix) |
| `OTOMEDIUS_DRAWDBG=n` | print every 2D draw (FVF, texture, render/sampler state, first vertices) of present `n`; also prints `SKIP`/`DISCARD` draws and the WORLD/VIEW/PROJ matrices |
| `OTOMEDIUS_TEXFMT=1` | print the DDS format/size of textures created from memory |
| `OTOMEDIUS_DSDBG=1` | log DirectSound buffer creation, Play/Stop, volume, frequency and Lock calls |
| `OTOMEDIUS_AUDIO_DUMP=file.raw` | dump the mixed dsound output (S16LE 48 kHz stereo) for analysis |
| `OTOMEDIUS_AUDIO_STREAM_DUMP=file.raw` | dump the final SDL audio stream (movie + dsound) |
| `OTOMEDIUS_3DDBG=1` | trace the container draw (mesh, engine matrix), effect `SetMatrix`/`GetParameterByName`, `D3DXMatrixPerspectiveFovLH` and the model's composed world matrix |
| `OTOMEDIUS_ORDERDBG=1` | submission order per frame; `OTOMEDIUS_ORDERDBG=<present>` only from that present on (keeps the attract log small) |
| `OTOMEDIUS_RTDBG=1` | log every render-target bind, including back-buffer restores, with the present number |
| `OTOMEDIUS_VPDBG=1` | log `SetViewport`, `SetTransform` and `D3DXMatrixPerspectiveFovLH` |
| `OTOMEDIUS_EFFECTDUMP=dir` | write every effect blob the game compiles to `dir/effect_NN.hlsl` |
| `OTOMEDIUS_PAKDBG=path` | at the player `.x` load, scan around it for `TXGP`/`MESH`/`DDS` tags and dump the `.x` image |
| `OTOMEDIUS_PAKDUMP=path` | also dump the whole scanned image (~70 MB) for offline analysis |
| `OTOMEDIUS_PAKSCAN=<present>` | at that present, list every `TXGP` chunk (texture file name) in emulated memory |
| `OTOMEDIUS_HARVESTDUMP=1` | write every harvested/decoded texture to `/tmp/opencode/htex_<name>.ppm` |
| `OTOMEDIUS_MODELTEX=file.dds` | force the texture bound to every model mesh (mapping experiments) |

## License

MIT for the code in this repository (see [`LICENSE.md`](../LICENSE.md), © 2026 nicobm).
The game itself is not covered and not distributed.

## How this port is being written

The static recompilation, the reverse engineering and the native Linux layer in
this repository are being developed with several LLMs.

Everything runs against a local dump of the arcade build: the agent reads the
verified recompiled C and its Rust translation in `src/`, instruments the
emulated Win32/D3D9 layer, and iterates with the local test build
(`agent_tools/build_local.py` + `agent_tools/verify_binary.py`); the Flatpak is
only the packaged build for players. If you want to attempt the
same kind of port (Konami PC arcade titles share the `libacio`/`libbms`/
`libtouchpanel` stack, Direct3D 9 and a statically linked MSVC 2005 runtime),
that combination is a practical starting point - the tooling and the notes in
[`docs/BOOKLET.md`](BOOKLET.md) are what made it tractable here.
