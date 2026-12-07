# Otomedius — native Linux port

Play the 2008 Konami arcade shooter **Otomedius** on Linux, natively — no
emulator, no Wine, no JIT.

## Play it

You need your own copy of the game (the `otomedius.exe` dump). The game data is
not included in this repository.

With Flatpak installed, building and installing is one command:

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

The first build takes a few minutes. The first available build tool is used:

- If **`flatpak-builder`** is already installed, the script uses that binary
  directly.
- Otherwise, if **`toolbox`** is available (Fedora Workstation and Silverblue),
  it creates a dedicated toolbox container and installs flatpak-builder inside
  it. Nothing is installed on the host with dnf.
- Otherwise, if **`distrobox`** is available, it creates a Fedora container and
  builds there, again without changing your host packages.
- If none of them is available, the script stops and explains two ways to get
  flatpak-builder: install it natively with your package manager, or install
  distrobox (the script then creates the container for you).

The Flatpak runtimes, the Rust SDK extension and the app itself are installed
through `flatpak --user`, so they live in your home and the host can run the
installed app. Under the hood the original executable is recompiled to native
Rust (static recompilation, no emulation) and linked with the Linux system
layer (SDL3, Vulkan or OpenGL).

## Controls

| Action | Keyboard | Gamepad |
|---|---|---|
| Move | Arrow keys or WASD | D-pad or left stick |
| Shot | Z or J | South face button |
| Bomb | X or K | East face button |
| Power-up | C or L | West face button |
| Special | V or I | North face button |
| Start | Enter | Start |
| Coin | 5 or 6 | Back |
| Test mode | F1 | — |
| Service credit | F2 | — |
| Coin mech line | F3 | — |
| Fullscreen | F11 | — |
| Quit | Esc | — |

The cabinet has four directions and the three arcade action switches; the
touch panel is mapped from pen or mouse input.

## Testing

The verification gate runs the built binary until the attract gameplay scene
and checks that the manager state is clean:

```sh
OTOMEDIUS_NORENDER=1 OTOMEDIUS_QUIT_STATE=5 OTOMEDIUS_QUIT_STATE_HOLD=100 \
  OTOMEDIUS_NOMOVIE=1 python3 agent_tools/verify_binary.py
```

The full rendered gate drops `OTOMEDIUS_NORENDER` and runs 4700 presents.

Local development builds compile on the host and stage the dump in RAM:

```sh
python3 agent_tools/test_build.py "/path/to/otomedius.zip"
```

The optional memory guard (`agent_tools/memguard.py`) is for unattended AI
builds only: agents set `OTOMEDIUS_AGENT_BUILD=1`, which watches RAM and
`/dev/shm`, warns at 20% free, aborts at 5%, and aborts on more than 128 MB of
new swap. A user running `test_build.py` directly builds without it. An agent
seeing `MEMGUARD: ABORT` must stop immediately.

Local builds stage the dump and all extracted game files in RAM
(`/dev/shm/otomedius-recomp`), exposed to the verification test as the
`out/game` symlink. Only a full `/dev/shm` falls back to disk. Override with
`OTOMEDIUS_STAGE=<path>` or `OTOMEDIUS_STAGE=0` when explicitly requested.

## How it works

```
 otomedius.exe ──recompiler──▶ generated Rust crate (4 884 functions)
       │                              │
       └── src/ (Rust runtime: Win32, D3D9, D3DX9,
           renderer, SDL3, audio, x86 dispatcher) ──▶ out/otomedius-recomp
```

- Every instruction of the game is decoded once, at build time, and becomes
  native Rust. At run time there is **no instruction decoder and no interpreter
  loop**.
- The original image is mapped at its original base address inside a reserved
  4 GiB region, so every 32-bit pointer the game stored in its own memory keeps
  working.
- Registers and flags live in a plain `Cpu` struct; each emulated thread gets
  its own. Branches inside a generated function are local block transitions and
  calls go through a native dispatcher.
- Imports are bound to native thunks: `call dword ptr [IAT]` reaches the Rust
  implementation directly.
- x87 uses inline assembly and libm for 80-bit operations; SSE2 is modelled per
  thread.

## Layout

| Path | Content |
|---|---|
| `src/` | Rust game runtime, Win32/D3D9/D3DX9 layer, renderer, SDL3 backend, x86 dispatcher |
| `src/Cargo.toml` | Rust `staticlib` manifest |
| `agent_tools/` | native-only build and test tooling: dump finder, PE reader, x86 decoder, Rust emitter, native compiler, gate and memory guard |
| `build.py` | the only Flatpak build (root of the repo): dump check, runtime/SDK, capstone wheel, `flatpak-builder`, install and the in-sandbox build step |
| `flatpak/` | only the manifest (`io.github.nicobm.OtomediusRecomp.yml`), desktop, metainfo and icon |
| `docs/` | this file, agent rules and the current handover |
| `LICENSE.md` | MIT license |

## License

MIT for the code in this repository (see [`LICENSE.md`](../LICENSE.md), © 2026
nicobm). Otomedius is © Konami Digital Entertainment. This project is not
affiliated with, endorsed by or supported by Konami. Do not open issues asking
where to find the game.
