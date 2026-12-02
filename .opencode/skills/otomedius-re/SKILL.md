---
name: Otomedius reverse engineering
description: Reverse-engineer Otomedius game code with REA/Ghidra or the recompiled rc_*.c files, find addresses and globals, trace an import, and apply surgical patches.
---

# Reverse engineering Otomedius

The original binary is the `otomedius.exe` from the user's dump (sha256
`c55796ad…`, PE32, image base `0x400000`). The recompiler emits one C
function per x86 function: `recomp/gen/rc_NNN.c`, `fn_XXXXXXXX`.
`rc_table.c` maps addresses to `(function, continuation)`.

The build is Flatpak-only, so `recomp/gen` exists inside the sandbox build
tree, not in the checkout. To read the C on the host, re-run the recompiler
(it only needs the capstone module; the build and the game do not):

```sh
python3 tools/recomp/recomp.py --exe <dump>/otomedius.exe --out recomp/gen
```

Add `--expect-sha256 <hash>` to make the recompiler refuse a different dump.

## Workflow

1. **Static first.** Use REA if available; otherwise `grep -n` the generated
   `fn_XXXX` and read only that function.
2. Confirm the ABI: cdecl/stdcall/thiscall change where arguments live.
   Imports are bound by name in `native/imports.c`.
3. Patch surgically in `native/`, rebuild locally
   (`python3 tests/build_local.py`) and run `python3 tests/smoke.py`; the
   Flatpak is packaging for players only (`python3 build-flatpak.py`).
4. Document the finding in `docs/BOOKLET.md` (new numbered section) and in the
   code comment. Do not guess from logs.

## REA (MCP) quick use

- `open_binary({path})` once; it stays open.
- `search_strings({pattern})` then `xrefs({address})` to find a message site.
- `procedure_pseudo_code({procedure:"0xADDR"})` needs a real function entry;
  Ghidra often leaves mid-function addresses without one. For arbitrary ranges
  disassemble with capstone instead (the repo's `tools/recomp` PE reader).
- Ghidra error output is very verbose: prefer the recompiled C when you only
  need one function.

## Address and globals cheat sheet

| Item | Value |
|---|---|
| Image base / entry | `0x400000` / `0x530e2b` |
| `CDemoPlayMan::Update`, state | `0x429340`, `this+0xA` |
| `CGameMan` ctor / slot / mask | `0x42E1F0` / `0x5DE260` / `0x5DE220` |
| `CDemoPlayMan` slot / eye-catch | `0x5DE258` / `0x5DE25C` |
| Player vtable / Init | `0x56CAFC` / `0x4ECBE0` |
| `CModel` | 0x48 bytes; `+0` root, `+8` nodes, `+0x14` anim |
| `D3DXFRAME` | Name +0, matrix +4, mesh +0x44, sibling +0x48, child +0x4c |
| `.x` loader / CreateFrame / CreateMeshContainer | `0x414960` / `0x4167A0` / `0x416810` |
| Container init / texture-bone table / draw | `0x4163e0` / `0x416580` / `0x416220` |
| Projection | `0x5e26f0` (fovy 1.7921, aspect 1.25, zn 30, zf 3000) |
| Device | `[0x5E1F20]`; transforms in `render.c` `g_xform` |
| Job list runner | `0x4095A0` (`{prio, fn, arg}`) |
| Replay RNG check / message | `0x405F80` / `"REPLAY RAND ERROR %d/%d"` `0x55BEB0` |
| Replay buffer | `[0x5E1F98]` (`+0x74` count, `+0x78` words) |
| Cabinet ini loader | `0x40477A` (`fopen_s`), error 1086 `0x55654C` |

## Native HLE map

- `native/x86rt.*` — emulated CPU, dispatcher, memory. Changing it forces a
  full `rc_*.c` regeneration.
- `native/d3d9*.c`, `d3dx9.c`, `render.c` — D3D9/D3DX HLE and software
  rasteriser; `.x` hierarchy/containers live in `d3dx9.c`.
- `native/xmodel.c` — real binary `.x` parser and the per-model mesh store.
- `native/avs.c`, `card.c` — Konami `libacio`/`libbms`/ICCA.
- `native/patches.c` — call-site patches (`x86_patch_call`), each documented.

## Debug switches

`OTOMEDIUS_BOOTDBG`, `NETDBG`, `WATCH=addr`, `WATCHMEM`, `DRAWDBG=<present>`,
`3DDBG`, `ORDERDBG=<present>`, `RTDBG`, `VPDBG`, `TEXDBG`, `TEXFMT`,
`PAKDBG/PAKSCAN`, `XMODEL_DBG`, `EFFECTDUMP`, `TRIPWIRE`, `WATCHDOG`.
Full list in `README.md`.
