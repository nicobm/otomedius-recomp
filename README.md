# otomedius-recomp

Play the 2008 Konami arcade shooter **Otomedius** natively on Linux — no emulator, no Wine, and no JIT. The original Windows executable (`otomedius.exe`) is statically recompiled into a native Rust crate (4,884 functions) and linked with a pure-Rust Linux runtime (Win32, D3D9, D3DX9, SDL3, audio, and x86 dispatcher).

> **Important:** This repository contains **no game data or copyrighted assets**. You must supply your own legally obtained copy of *Otomedius* (`otomedius.exe` and game data).

## How to build

With Flatpak installed, place your `otomedius.zip` (or extracted folder) in `~/Downloads` or `~/Documents` and build:

```bash
python3 build.py
flatpak run io.github.nicobm.OtomediusRecomp
```

Or pass the path to your game dump explicitly:

```bash
python3 build.py "/path/to/otomedius.zip"
```

*(Note: `build.py` and the `tools/` static recompiler currently remain Python because `tools/xdis.py` depends on `capstone`; they are ready to migrate to Rust using `iced-x86` or `capstone-rs`.)*

## Index

1. [Overview](#1-overview)
2. [Technologies Used](#2-technologies-used)
3. [Project Layout](#3-project-layout)
4. [Required Game Assets](#4-required-game-assets)
5. [System Dependencies](#5-system-dependencies)
6. [Controls](#6-controls)
7. [Testing & Verification](#7-testing--verification)
8. [Troubleshooting](#8-troubleshooting)
9. [License](#9-license)
10. [Credits and Acknowledgments](#10-credits-and-acknowledgments)

---

## 1. Overview

```text
 otomedius.exe ──recompiler──▶ generated Rust crate (4,884 functions)
       │                              │
       └── src/ (Rust runtime: Win32, D3D9, D3DX9,
           renderer, SDL3, audio, x86 dispatcher) ──▶ out/otomedius-recomp
```

- **Static recompilation:** Every instruction of the game is decoded once at build time and emitted as native Rust. At runtime there is **no instruction decoder and no interpreter loop**.
- **Original address space:** The original PE image is mapped at its original base address inside a reserved 4 GiB region, so every 32-bit pointer stored by the game keeps working.
- **CPU & ABI modeling:** Registers and flags live in a plain `Cpu` struct (one per emulated thread). Branches inside a generated function are local block transitions, and calls go through a native dispatcher. Imports bind directly to native Rust thunks (`call dword ptr [IAT]`).
- **x87 & SSE2:** x87 uses inline assembly and `libm` for 80-bit operations; SSE2 is modeled per thread.

---

## 2. Technologies Used

- **Runtime & System Layer:** Rust (Edition 2021, `staticlib` crate `otomedius_rust`), Win32/D3D9/D3DX9/DirectSound/DirectShow compatibility layer, SDL3 (3.4.20) with Vulkan/OpenGL rendering.
- **Static Recompiler (`tools/`):** Python + Capstone (`pe.py`, `xdis.py`, `x86_ir.py`, `rust_emit.py`, `recomp.py`), plus `find_game.py`, `memguard.py`, `test_build.py`, and `verify_binary.py`.
- **Packaging:** Flatpak (`org.freedesktop.Platform//26.08`, `org.freedesktop.Sdk//26.08`, `org.freedesktop.Sdk.Extension.rust-stable`, and `org.freedesktop.Platform.codecs-extra//26.08-extra` for WMV3 intro video).

---

## 3. Project Layout

```text
otomedius-recomp/
├── Cargo.toml                         # Rust `staticlib` manifest
├── LICENSE.md                         # MIT license
├── README.md                          # Project documentation
├── build.py                           # Flatpak build entry point
├── docs/
│   ├── AGENTS.md                      # Agent rules
│   └── HANDOVER_PROMPT.md             # Current handover notes
├── flatpak/
│   ├── io.github.nicobm.OtomediusRecomp.yml
│   ├── io.github.nicobm.OtomediusRecomp.desktop
│   ├── io.github.nicobm.OtomediusRecomp.metainfo.xml
│   └── io.github.nicobm.OtomediusRecomp.svg
├── tools/                             # Static recompiler, dump finder, build & verification tools
│   ├── exe.sha256                     # Expected otomedius.exe SHA-256
│   ├── seeds.txt                      # Extra entry point addresses
│   ├── pe.py, xdis.py, x86_ir.py, rust_emit.py, recomp.py
│   ├── find_game.py, memguard.py, test_build.py, verify_binary.py
└── src/                               # Pure-Rust runtime (Win32, D3D9, D3DX9, SDL3, x86rt, x87)
```

---

## 4. Required Game Assets

You must provide your own copy of **Otomedius** (`otomedius.exe` and its data files, either as a `.zip` or an extracted folder). `build.py` searches XDG `Downloads` and `Documents` automatically unless a path is passed, verifies `otomedius.exe` against `tools/exe.sha256`, and bundles the game data into the user-local Flatpak build (never committed to Git).

---

## 5. System Dependencies

- **Flatpak build:** `flatpak`, `flatpak-builder` (or `toolbox` / `distrobox`), `org.freedesktop.Platform//26.08`, `org.freedesktop.Sdk//26.08`, `org.freedesktop.Sdk.Extension.rust-stable//26.08`, and `org.freedesktop.Platform.codecs-extra//26.08-extra`.
- **Runtime:** Wayland (`--socket=wayland`, `SDL_VIDEODRIVER=wayland`), PulseAudio/PipeWire (`--socket=pulseaudio`), GPU (`--device=dri`), input (`--device=input`). No network or home/host filesystem access.

---

## 6. Controls

The cabinet has four directions and arcade action switches; the touch panel is mapped from pen or mouse input.

| Action | Keyboard | Gamepad |
| :--- | :--- | :--- |
| Move | Arrow keys or `W` `A` `S` `D` | D-pad or left stick |
| Shot | `Z` or `J` | South face button |
| Bomb | `X` or `K` | East face button |
| Power-up | `C` or `L` | West face button |
| Special | `V` or `I` | North face button |
| Start | `Enter` | Start |
| Coin | `5` or `6` | Back |
| Test mode | `F1` | — |
| Service credit | `F2` | — |
| Coin mech line | `F3` | — |
| Fullscreen | `F11` | — |
| Quit | `Esc` | — |

---

## 7. Testing & Verification

Local development builds compile on the host and stage the dump in RAM (`/dev/shm/otomedius-recomp`, exposed as `out/game`):

```bash
python3 tools/test_build.py "/path/to/otomedius.zip"
```

Verification gate (runs until attract gameplay scene and checks manager state):

```bash
OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100 \
  OTOMEDIUS_NOMOVIE=1 python3 tools/verify_binary.py
```

Drop `OTOMEDIUS_NORENDER=1` for the full rendered gate (4,700 presents). Unattended AI builds set `OTOMEDIUS_AGENT_BUILD=1` to enable `tools/memguard.py` (warns at 20% free RAM, aborts at 5% free or >128 MB new swap).

---

## 8. Troubleshooting

- **Dump not found:** Pass the `.zip` or folder path explicitly to `build.py` or `tools/test_build.py`.
- **`/dev/shm` full during local staging:** Override staging directory with `OTOMEDIUS_STAGE=<path>` or `OTOMEDIUS_STAGE=0`.
- **Missing intro video:** Ensure `org.freedesktop.Platform.codecs-extra//26.08-extra` is installed for WMV3 decoding.

---

## 9. License

**MIT License** for the code in this repository ([`LICENSE.md`](LICENSE.md), © 2026 nicobm). *Otomedius* is © Konami Digital Entertainment. This project is not affiliated with, endorsed by, or supported by Konami.

---

## 10. Credits and Acknowledgments

- **Konami Digital Entertainment** for *Otomedius* (2008).
- **SDL3**, **Capstone**, and the **Freedesktop SDK** contributors.
