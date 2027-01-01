# Numidium Architecture

Numidium, which is based on MGE XE, is a graphics extension for The Elder Scrolls III:
Morrowind. It has no source-level access to the game; everything it does is achieved by
**replacing `d3d8.dll`** in the Morrowind directory, intercepting the game's Direct3D 8 and
DirectInput 8 calls, and reading/writing the game process's memory directly. On top of that
interception layer it adds distant land rendering, distant statics, animated grass, dynamic
water, shadow maps, atmospheric scattering, post-process shaders, and an in-process scripting
API for MWSE/Lua.

This document is the architecture reference. Subsystem deep-dives live in
[`docs/architecture/`](docs/architecture/):

- [`wgpu-renderer.md`](docs/architecture/wgpu-renderer.md) - the wgpu renderer (the default):
  processes, stream records, device, the frame, every pipeline with its bind groups, and the
  conventions for a change.
- [`engine-facts.md`](docs/architecture/engine-facts.md) - what Morrowind's engine does that a
  change must respect: the scenes of a frame, the stencil buffer, lights, cameras, skinned meshes.
- [`mwbridge.md`](docs/architecture/mwbridge.md) - the engine's memory and the patches.
- [`mwse-api.md`](docs/architecture/mwse-api.md) - the contract with MWSE.
- [`distantland-data.md`](docs/architecture/distantland-data.md) - generated data files,
  formats, and the generation pipeline.
- [`static-lod.md`](docs/architecture/static-lod.md) - the levels of detail inside merged
  distant-static batches.
- [`terrain-bin.md`](docs/architecture/terrain-bin.md) - byte-level terrain
  geometry format.

The pages about the old Direct3D 9 path and its 64-bit IPC host are deleted. The git history has
them, up to the commit before the one that added `engine-facts.md`.

---

## 1. System overview

A configured installation runs up to three processes:

```
+--------------------------------------+   starts    +---------------------------------+
| Morrowind.exe (32-bit)               | ----------> | numidium.exe --live (64-bit)    |
|  d3d8.dll   (Numidium runtime)       |             |  wgpu renderer: the game's      |
|   - MWBridge (memory access)         |   shared    |  draws, distant land, water,    |
|   - MGEAPI -> MWSE.dll (Lua)         |   memory    |  shadows, post shaders          |
|   - input wrapper, macros            | ----------> |  generation of distant land     |
|  akulakhan.dll (nirender plugin)     |   records   |  at the start (distantland)     |
|   - the game's Direct3D 8            | <---------- |                                 |
|  dinput8.dll (shim -> d3d8.dll)      |   messages  |                                 |
+--------------------------------------+             +---------------------------------+

+--------------------------------------+
| MGEXEgui.exe (Rust/egui, 64-bit)     |   Runs apart from the game. It meets the helper
|  writes game-root mgeXE.toml with    |   only on the disk, through mgeXE.toml and the
|  the [generation] job table, and     |   generated Data Files\distantland\.
|  generates distant land              |
+--------------------------------------+
```

| Binary | Project | Arch | Role |
| --- | --- | --- | --- |
| `d3d8.dll` | `d3d8` — empty `cdylib` shim; `build.rs` compiles the C++ in crate-local `cpp/` via `cc` | Win32 | The runtime. Loaded by Morrowind in place of the system d3d8.dll. All rendering, game-memory patching, input, and scripting support. |
| `dinput8.dll` | `dinput8` — same pattern, one C++ file | Win32 | Tiny shim: forwards `DirectInput8Create` to `d3d8.dll`, which hosts the real input wrapper. |
| `numidium.exe` | `mgeHost64` cargo crate (Rust) | x64 | Helper process. With `--live`: the wgpu renderer, drawing into the game's window; it can also run the startup distant-land generation. With `--replay`: draws a capture file into a picture, for tests. Links the `distantland` crate for generation. |
| `MGEXEgui.exe` | `MGEXEgui` cargo crate (Rust/egui) | x64 | Configuration GUI. Edits game-root `mgeXE.toml`, structured input macros, and the shader chain through `mge-config`; uses targeted native profile calls for selected `Morrowind.ini` preferences; and owns distant-land configuration and generation in-process via `distantland`. |

`d3d8.dll` makes no Direct3D device (namespace `Deviceless`). The MWSE plugin `akulakhan.dll`
gives the game its Direct3D 8 and streams each frame through shared memory, and
`numidium.exe --live` draws the frame with wgpu. See
[`docs/architecture/wgpu-renderer.md`](docs/architecture/wgpu-renderer.md) and, for developers
and mod authors, [`RENDERER.md`](RENDERER.md). The player's docs are in the nirender plugin:
<https://github.com/StormAtronach/nirender-plugin/blob/master/README.md>.

`d3d8.dll` and `dinput8.dll` must stay 32-bit because Morrowind is a 32-bit process.
`numidium.exe` and `MGEXEgui.exe` are deliberately 64-bit; only code loaded into the game
process must remain Win32.

### Files in a Morrowind install

| Path | Written by | Read by | Purpose |
| --- | --- | --- | --- |
| `mgeXE.toml` | MGEXEgui (and `MGEAPI::saveConfig`) | d3d8.dll and mgeHost64 through `mge-config`; distantland loader for the owned job table | Versioned Numidium settings plus the independently versioned `[generation]` job. Parseable documents load known values tolerantly and normalize on save; malformed TOML remains read-only. Every existing save also completes the owned schema: entries the file omits are inserted from the embedded template with its comments, existing entries keep their comments, values, and order, and `[generation]` plus unknown root tables are untouched. Opening a document never writes. Restore Defaults preserves the raw generation table; exported copies omit it. The old `MGE3\MGE.ini` is ignored and never migrated, overwritten, or deleted. |
| `MGE3\MGE XE Default Statics Classifiers.toml` | shipped assets | generator | Default global distant-land overrides, enabled in new generation jobs and written as a commented example of the mod-metadata schema. External GUI localization files are intentionally not supported in this schema revision. |
| `Data Files\distantland\…` | MGEXEgui, or mgeHost64 startup generation (committed in place, one exclusive writer) | d3d8.dll + mgeHost64 host | Generated distant-land data set. See [distantland-data.md](docs/architecture/distantland-data.md). |
| `Data Files\shaders\core` / `core-mods` / `XEshaders` | shipped assets / users | `numidium.exe --live`; d3d8.dll also reads the `//!` lines and the values files in `XEshaders` | WGSL shaders: the renderer's core files (also built into `numidium.exe`), the hook files of core mods, and post-process shaders. |
| `mgeXE.log` (and `mgeXE.log.1`, the run before), `nirender-host.log` | runtime / host | users, MGEXEgui log viewer | Diagnostics. |

---

## 2. Repository map

| Path | Contents |
| --- | --- |
| `d3d8/cpp/main.cpp`, `d3d8/cpp/exports.def` | DLL entry point and exports (`Direct3DCreate8` → `FakeDirect3DCreate`, `DirectInput8Create` → `FakeDirectInputCreate`). |
| `d3d8/cpp/proxydx/` | The DirectInput8 proxy (`dinput8.cpp`), and headers with Direct3D 8 and Direct3D 9 interfaces and types. The proxy from Direct3D 8 to Direct3D 9 is gone. |
| `d3d8/cpp/mge/` | The runtime proper: device hooks, DistantLand renderer, MWBridge, configuration, post shaders, input macros, HUD. |
| `d3d8/cpp/ipc/` | `dlshare.h` only: distant-land file helpers. The IPC wire types, the shared-vector views and the RPC client are gone, as is the 64-bit server. |
| `d3d8/cpp/mwse/` | MWSE integration: script-function opcodes (`func*.cpp`) and the bridge that hands `MGEAPI` to MWSE (`mgebridge.cpp`). |
| `d3d8/cpp/support/` | Logging, crash logger, PNG screenshot writer, high-resolution timer. |
| `d3d8/crates/` | Private format contract test crates (`dl-contract-test`, `config-contract-test`). |
| `dinput8/cpp/` | The standalone `dinput8.dll` shim. |
| `mgeHost64/` | Rust crate for `numidium.exe`. |
| `distantland/` | Distant-land generator. A subtree, not a nested workspace — it and the crates under `distantland/crates/` are all root-workspace members. Has its own `ARCHITECTURE.md`. |
| `MGEXEgui/` | Rust/egui GUI crate. |
| `mge-config/` | Shared config schema and TOML document layer crate. |
| `xtask/` | Build orchestration: cross-target builds, release packaging, deployment. Replaced `RELEASE.vcxproj` and the per-project post-build copies. |
| `assets/` | Shipped data: HLSL shaders, MWSE Lua mod (`MGE XE Options` MCM), meshes/textures, and `mge3` (the default distant-land classifiers TOML). `cargo xtask build` mirrors this tree into `bin\MSVC-<Configuration>\`. |

---

## 3. Build system

The product build is one Cargo workspace. There is no Visual Studio solution and no MSBuild
step — the C++ compiles from `build.rs` via the `cc` crate. VS *Build Tools* remain required
(`cl.exe`, and the MSVC `LIB`/`INCLUDE` that `rustc` resolves to link); the IDE does not.

```powershell
cargo xtask build --release      # all four binaries + assets\ into bin\MSVC-Release\
cargo xtask deploy --release     # install into a live Morrowind directory
cargo xtask build --max-perf     # maximum-performance build into bin\MSVC-MaxPerf\
```

- Outputs land in `bin\MSVC-<Configuration>\`.
- **`d3d8`** is a `cdylib` named `d3d8` targeting `i686-pc-windows-msvc`, so the output
  file is `d3d8.dll`. `lib.rs` is empty; `build.rs` globs `cpp\**\*.cpp`, applies the historical flags (`/std:c++17 /arch:SSE2 /fp:fast /GR- /EHsc
  /Z7`), and passes `d3d8\cpp\exports.def` as `/DEF:` so the `Direct3DCreate8=FakeDirect3DCreate`
  aliases resolve against the `_stdcall`-decorated symbols.
- **`dinput8`** is the same pattern over the single `dinput8\cpp\dinput.cpp`.
- **`mgeHost64`** and **`MGEXEgui`** build as ordinary x64 Rust binaries; both also build and
  test standalone with plain `cargo build` / `cargo test` from their own directories.
- **`xtask`** drives the two target triples (a single `cargo build` cannot span i686 and x64),
  collects artifacts, mirrors `assets\` alongside them, and deploys. The Morrowind directory
  comes from `--morrowind-dir`, `MGE_XE_MORROWIND_DIR`, or a gitignored `mge-xe-local.toml`
  at the repo root — this replaced `MGE-XE.User.props`.
- `default-members` excludes the 32-bit crates so a bare `cargo build` stays sane. Release
  DLLs use the `release-dll` profile (`release` plus `debug = true`, `strip = false`) so
  `d3d8.pdb` is still produced.
- `--max-perf` swaps in the `max-perf`/`max-perf-dll` profiles (`codegen-units = 1`, fat LTO),
  enables the `d3d8/max-perf` feature for the C++ side, and uses a separate
  `bin\MSVC-MaxPerf\` output tree. All profiles live in the workspace-root `Cargo.toml`;
  member and path-dependency `[profile.*]` sections are ignored by Cargo.
- `cc` does not supply `/EHsc` (its absence silently disables unwind semantics — C4530).
- MSVC whole-program optimization (`/GL` + `/LTCG`) is available under `--max-perf`, gated by
  the `d3d8/max-perf` feature. It requires `link.exe` (pinned in `.cargo/config.toml`), which
  in turn requires that `d3d8\cpp\main.cpp` reach the linker as a standalone object rather than an
  archive member — `build.rs` uses `compile_intermediates()` for exactly this. Folding it back
  into the archive reproduces `LNK2005: _DllMain@12 already defined in
  msvcrt.lib(dll_dllmain_stub.obj)`.
- Dependencies: DirectX SDK June 2010 (d3dx9/effects) and a Rust toolchain.
  Runtime dependency: d3dx9 runtime (DirectX 9 redist).

Version constants that must stay in sync are described in [§10](#10-versioning--compatibility-contracts).

---

## 4. The d3d8.dll runtime

### 4.1 Startup

`DllMain` (`d3d8/cpp/main.cpp`) runs when Morrowind or the Construction Set loads the DLL. For the
Construction Set it only loads `CSSE.dll`. For `Morrowind.exe`:

1. It opens `mgeXE.log`, installs the crash logger and sets the DPI awareness.
2. `Configuration.LoadSettings()` opens `mgeXE.toml` through the Rust FFI. `mge-config` owns the
   schema, the defaults and the validation; `inidata.h` only maps the TOML paths into a staging
   `ConfigurationStruct`. A missing file gives the defaults in memory. An invalid file gives the
   defaults, with writes disabled.
3. `startWgpu` tests that the parts are there, loads `MWSE.dll`, tests its native ABI
   (`MwseNative::init`) and takes the events that the renderer needs. Then
   `MWInitPatch::patchWgpuStart()` and `patchWgpu()` run, and MWSE gets the `MGEAPI` (section 4.8).

When a test fails, or with `runtime.disabled`, the session is the **plain game**
(`Session::toPlainGame`, `mge/session.h`): the game's own renderer on the system's Direct3D 8, with
nothing of Numidium in the game's code.

When the game calls `Direct3DCreate8`, the export `FakeDirect3DCreate` loads `akulakhan.dll` and
returns the Direct3D 8 that the plugin gives (`createStreamedD3D`). The plugin starts
`numidium.exe`. In the plain game the export returns the system's object.

### 4.2 The frame

`d3d8.dll` draws nothing. The plugin calls it at fixed points of a frame, and the namespace
`Deviceless` (`d3d8/cpp/mge/mged3d8device.cpp`) does the work:

| Export | Function | What it does |
| --- | --- | --- |
| `MGE_StreamSceneBegin` | `sceneBegin` | The start of a camera's Click: the field of view (`CameraFov`), the main view, the eye; sends the environment before the first world draw. |
| `MGE_StreamTransform` | `transform` | Puts the camera effects on the view and the zoom on the projection of the main view. |
| `MGE_StreamPresent` | `present` | The end of a frame. At the first one with the game's data: `MWBridge::Load`, the light limit, the light attach radius, the UI scale. At each one: the controllers (zoom, shake, crosshair), the menu video, the groups of the distant statics that quests show or hide, and the records that changed. |
| `MGE_StreamMessage` | `message` | The messages of the helper. |

The records and the messages are listed in
[`wgpu-renderer.md`](docs/architecture/wgpu-renderer.md), section 1. A walk through one frame is in
[`a-frame.md`](docs/guide/a-frame.md).

### 4.3 Input

`d3d8/cpp/proxydx/dinput8.cpp` wraps the game's DirectInput 8 (`FakeDirectInputCreate`), and
`mgedinput.cpp` has the logic of Numidium. The plain game's input is not wrapped.

### 4.4 Morrowind memory and executable patches

`d3d8/cpp/mge/mwbridge.h/.cpp` is a singleton that accesses Morrowind's memory at **hardcoded
addresses** (tied to one specific Morrowind executable layout). It reads the state of the game
(weather, fog, sun, water level, cell, player, menus, GMSTs, globals, journal, references) and
writes some of it (field of view, UI scale, crosshair).

`d3d8.dll` has no patch of the executable. Every change of the engine's code is MWSE's, and
`d3d8/cpp/mwse/mwsenative.h/.cpp` asks for it through MWSE's native ABI: the sun glare, the intro
movies, the menu background, the frame timer, the light attach radius, the UI scale and the DDS
reader. A new hook goes into MWSE first (`MWSENativeApi.h`).

`d3d8/cpp/mge/mwtextureloader.h/.cpp` adds BC7 to the game's DDS reader, through two
overrides of MWSE. A BC7 texture loads only
while the wgpu renderer is in use; without it, the loader refuses the texture with a log line.

There is no symbol derivation: the addresses are constants in `d3d8/cpp/tes3/tes3addresses.h`. See
[`mwbridge.md`](docs/architecture/mwbridge.md) and
[`engine-facts.md`](docs/architecture/engine-facts.md).

### 4.5 Distant land

The helper loads and draws the distant land. `d3d8.dll` reads only the groups of distant statics
that quests show or hide from `usage.data` (`Deviceless::loadVisGroups`), scans them when the
player's cell changes, and sends their state. `DistantLand` (`d3d8/cpp/mge/distantland.h`) keeps
these groups, the scattering colours and the dry spaces of mods. `DistantLandReady` tells Lua when
the land of the session is loaded.

### 4.6 Render stages

They are gone with the Direct3D 9 path. The order of a frame is in
[`wgpu-renderer.md`](docs/architecture/wgpu-renderer.md), section 3.2.

### 4.7 Shaders

`d3d8.dll` compiles no shader. The wgpu renderer (`numidium.exe`) has the shaders, in WGSL:

- **Core files** (`assets/Data Files/shaders/core/*.wgsl`,
  `mgeHost64/src/renderer/core_files.rs`): the renderer's own shaders. They are built into
  `numidium.exe`, and the package has the same files. Core mods (`shaders/core-mods/`) replace
  named functions of them: see [`core-mods.md`](docs/core-mods.md).
- **Post-process chain** (`mgeHost64/src/renderer/post.rs`, shaders in
  `Data Files/shaders/XEshaders/`): see [`POST_SHADERS.md`](mgeHost64/POST_SHADERS.md). In
  `d3d8.dll`, `postshaders.cpp` keeps the names, the order and the variables of the shaders
  for the API, and sends their state to the renderer.

`d3d8/cpp/mge/ffeshader.cpp` makes no shaders any more. The functions at its start decide how
far the engine attaches a light (`lightAttachRadius`).

### 4.8 MWSE integration and the public API

- `d3d8/cpp/mwse/mgebridge.cpp` runs when `MWSE.dll` is loaded: it registers ~120 script-function
  opcodes (`d3d8/cpp/mwse/func*.cpp` — HUD, weather, camera/zoom/shake, shaders, raycasts,
  entity/GMST access) against MWSE's VM, supporting both modern MWSE (exported
  `MWSEAddInstruction`) and the legacy bundled 0.9.4a via hardcoded offsets.
- Modern MWSE additionally receives `api::MGEAPI` (`d3d8/cpp/mge/api.h/.cpp`), a versioned
  C++ vtable interface (currently v3) exposing feature toggles, distant-land render config,
  camera/zoom/shake, HUD management, post-shader variable access, weather scattering, and
  screenshots. This is what `mwse.mge`/Lua uses, including the shipped
  `assets/Data Files/mwse/mods/MGE XE Options` MCM menu.
- `d3d8/cpp/mge/macrofunctions.cpp` + `mgedinput.cpp` implement hotkey macros (screenshot,
  toggles, view-range/zoom/FOV adjust, haggle, 3rd-person camera nudge) and input shaping
  (tap/push/hammer/disallow), configured from structured `input.macros`, `input.triggers`, and
  `input.remap` TOML values. `mge-config` renders those into the existing runtime multi-string
  buffers.

### 4.9 Auxiliary modules

- `statusoverlay.cpp` — versioned status/FPS overlay text (also error display).
- `userhud.cpp` — up to 256 scriptable HUD elements (texture + optional effect).
- `videobackground.cpp` — Bink-video main-menu background replacement.
- `support/crashlog.cpp` — vectored exception handler writing crash dumps/logs.
- `mgeversion.h` — the C++ copy of the distant land version.
  Build its Win32 harness with `cargo build -p dl-contract-test --target i686-pc-windows-msvc
  --release`. Run it with no arguments to check the C++ `MGE_DL_VERSION` against the generator's,
  or pass
  the root of a generated tree (the `Data Files` directory of a Morrowind install) to validate
  `distantland/version`, every `static_meshes_N` shard header, the shard-count sum against
  `distantland/statics/usage.data`, and the `terrain.bin` magic and version.
  Note: `run_mge_xe_descriptor_vectors.py`, which drove a 16-case descriptor corpus against this
  harness, no longer exists — it was removed in a `distantland` cleanup.

---

## 5. mgeHost64 (the 64-bit host)

Rust crate `mgeHost64/`. One binary, three modes (`main` in `mgeHost64/src/main.rs`):

| Invocation | Behaviour |
| --- | --- |
| `--live <name>` | **wgpu renderer**: launched by the `nirender` MWSE plugin; draws the stream of the shared memory with that name into the game's window until the stream ends. Logs to `nirender-host.log`. See [`wgpu-renderer.md`](docs/architecture/wgpu-renderer.md). |
| `--replay <capture> <picture.png> [--frame N]` | Draws a capture file into a picture with the distant land of the current folder: the same picture each time, for tests. |
| `--distant-land-key --config <mgeXE.toml>` | Prints the key of a distant land and ends: no window, no log. |
| anything else, including no arguments | A line on standard error naming the three modes; exits 2. The IPC host mode, which took four hex handles, went in the simplification audit (C1, 2026-12-21). |

The native Win32 configuration wizard that used to live here behind `--configure` was deleted
along with `src/config_ui/`; `MGEXEgui.exe` hosts those settings and calls `distantland`
in-process (§8).

The `--live` helper reads the distant land files itself
([distantland-data.md](docs/architecture/distantland-data.md), section 1).

Generation itself lives in the **`distantland/` subtree** — a set of root-workspace
member crates, documented by `distantland/ARCHITECTURE.md`: ESM/ESP parsing, terrain
mesh/atlas building, static mesh reduction, and the output-contract types that both the
GUI's Distant land page and the host's startup generation drive.

---

## 6. The stream between the game and the helper

The game and the helper share a ring of records in shared memory. The plugin `akulakhan.dll` owns
it, and `d3d8.dll` puts its own data into it as extension records (`sendToRenderer`). See
[`wgpu-renderer.md`](docs/architecture/wgpu-renderer.md), section 1. The old RPC protocol between
`d3d8.dll` and a 64-bit IPC host is gone (W327 and C1, 2026-12-21).

---

## 7. Distant land data and generation

Full inventory and flow: [docs/architecture/distantland-data.md](docs/architecture/distantland-data.md).
Key contracts:

- `Data Files\distantland\version` — one byte. Production generation and all current readers require `MGE_DL_VERSION`.
- `terrain.bin` (`XELAND02`) + five DDS textures (atlas, material, material flags, patch
  albedo, blend patterns) — terrain geometry and the texture-atlas scheme. Byte-level spec:
  [`terrain-bin.md`](docs/architecture/terrain-bin.md).
- all 128 fixed `statics\static_meshes_000..127` files (`XESTAT07` v7) — static mesh geometry/subsets plus
  merged-component provenance used for the static LOD tiers. The helper reads them.
- `statics\usage.data` — per-worldspace placements, dynamic-vis groups, and trailing
  metadata. `d3d8.dll` reads the dynamic-vis groups, and the helper reads the placements.
- Mod authors influence generation via per-plugin `-metadata.toml` files
  ([guide](docs/mod-metadata-guide.md)) and legacy `.ovr` classifier files.
- `lights.data` (`XELIGHT1` v3) - the placed lights and the smoke sources by block (the
  exterior, and each interior that behaves like an exterior), for the distant lights of the wgpu
  renderer only. An optional entry of the `generation_state.bin` inventory.
- The helper reads `version`, `terrain.bin` and its textures, the shards, `usage.data` and
  `lights.data` itself.

Generation runs through `distantland::ensure_generated`, called in-process by
`MGEXEgui.exe`'s Distant land page or by `numidium.exe`'s startup-generation worker. Output commits
in place through the exclusive writer lock and sole `generation_state.bin`
publication authority; journal/index, staging, quarantine, and directory promotion are retired.

---

## 8. MGEXEgui

Native Rust/egui configuration tool. Responsibilities:

- Edits game-root `mgeXE.toml` through the shared `mge-config` typed schema and
  `toml_edit` document layer. Unknown keys, comments, whitespace, and relative item order
  survive targeted saves; revisions and atomic replacement guard concurrent edits.
- Manages the graphics and distant-land settings that cost speed. The look settings (fog, weathers,
  water, what casts shadows, tone curve) are in the in-game menu only. Also manages
  structured macros/triggers/key remaps, shader-chain/source/flags, Morrowind preferences
  through native `Get/WritePrivateProfile* A` calls, and the 32-bit registry view.
- Enumerates display modes with Win32. It intentionally has no DirectX device, shader
  compiler, or preview renderer; the game runtime owns shader errors and live preview.
- Owns **distant-land configuration and generation**. The Distant land page, the
  first of the four pages, edits the `[generation]` table in `mgeXE.toml` and runs
  `distantland::ensure_generated` on a worker thread with per-stage progress. An
  existing incompatible tree is classified when that page opens: consent is asked
  before a run replaces it, and a tree from a newer format is refused outright. After a
  successful run the generated set is re-inspected and activated in the render settings.
- Embeds English, French, Polish, and Russian `rust-i18n` catalogs. `gui.language`
  stores `auto` or an embedded locale code; the system locale is reduced to the
  best available language and English is the fallback. See
  [localization.md](docs/gui/localization.md).

---

## 9. Assets

`assets/` ships verbatim into the release package (and to `$(MorrowindDir)` when configured):

- `Data Files/shaders/core` — core pipeline effects (must match the runtime's pass/variable
  expectations).
- `Data Files/shaders/core-mods` — optional user/community overlays composed into the core
  effects at load (`XE Mod *.fx`).
- `Data Files/shaders/XEshaders` — default post-process shaders (SSAO, bloom, DoF, etc.).
- `Data Files/mwse/mods/MGE XE Options` — Lua MCM menu driving the in-game settings UI via
  the MGE API.
- `Data Files/meshes`, `textures` — replacement meshes/textures used by features.
- `mge3/` — the default global statics-classifier TOML (`MGE XE Default Statics Classifiers.toml`)
  that new generation jobs enable. Legacy `.lng` assets were removed; GUI translations are
  embedded from `MGEXEgui/locales/`.

---

## 10. Versioning & compatibility contracts

These constants gate interop and must move together:

| Constant | Where | Pair(s) |
| --- | --- | --- |
| `XE_VERSION_STRING` / `MGE_*_VERSION` | `d3d8/cpp/mge/mgeversion.h` | `VERSION_NUMBER` / `VERSION_STRING` and package version in `MGEXEgui` |
| `mge_config::SCHEMA_VERSION` (3) | `mge-config/src/schema.rs` | root `schema_version` in `mgeXE.toml`; mismatches warn, known fields load, and the current version is written on save |
| `MGE_SAVE_VERSION` (47) | `mgeversion.h` | Legacy constant only; no longer governs persistent configuration |
| `MGE_DL_VERSION` (23) | `mgeversion.h` (distantland data compat) | Generator output `version` file plus the C++ runtime copy. `MGEXEgui` keeps no copy — it uses `distantland::MGE_DL_VERSION`. Tests in `mgeHost64/src/abi/constants.rs` pin it to the generator, and `dl-contract-test` independently compares its linked C++ value with the generator constant at runtime |
| `terrain.bin` layout | `distantland` writer | its reader in the same crate; no C++ reads it (W840), [`terrain-bin.md`](docs/architecture/terrain-bin.md) |
| Fixed `static_meshes_000..127` v7 layout/order | `distantland` writer (`distant_statics.rs`) | `mgeHost64/src/renderer/statics.rs` reads the shards itself |
| UV-bound palette cap (128) | `distantland` `UV_BOUND_PALETTE_CAP` | the writer and the reader of the same crate check it; the WGSL shaders read the palettes from a storage buffer without a fixed size |
| Subset flag mask (`0x1F`) | `distantland` `static_mesh_writer.rs` | the reader of the same crate (`distant_statics.rs`), which the helper uses; a new bit needs an `MGE_DL_VERSION` bump |
| `lights.data` (`XELIGHT1` v3) | `distantland/crates/formats/src/lights.rs` (`LIGHTS_VERSION`, `Lights::to_bytes`), filled by `distantland/src/generation/lights.rs` | `parse_lights` of the same module, called by `read` in `mgeHost64/src/renderer/distant_lights.rs`: one layout with its writer, its reader and their tests, [`distantland-data.md`](docs/architecture/distantland-data.md) section 4a |
| Stream extension record ids (1-13) | `Deviceless` in `d3d8/cpp/mge/mged3d8device.cpp` | the `*_ID` constants of `mgeHost64/src/renderer.rs`, [`wgpu-renderer.md`](docs/architecture/wgpu-renderer.md) |

Also sticky: Morrowind memory offsets (`mwbridge.cpp`), the D3D8 interface layout
(`proxydx/d3d8header.h`), and MWSE opcode numbers (`d3d8/cpp/mwse/mgebridge.cpp`).

---

## 11. Document index

Every doc in the repository. The runtime deep-dives are also linked from the top of this file.

### Root

| Doc | What it is |
| --- | --- |
| [`README.md`](README.md) | User-facing overview and install instructions. |
| [`BUILD.md`](BUILD.md) | Prerequisites, targets, profiles, packaging, deployment. Source of truth for building. |
| [`CHANGELOG.md`](CHANGELOG.md) | Release notes. |
| [`RENDERER.md`](RENDERER.md) | The wgpu renderer for developers and mod authors: the checks at the start, the `mgeXE.toml` keys, the mod API, known issues, the debug tools and the switches. |
| `ARCHITECTURE.md` | This reference. |

### Runtime deep-dives ([`docs/architecture/`](docs/architecture/))

| Doc | What it is |
| --- | --- |
| [`wgpu-renderer.md`](docs/architecture/wgpu-renderer.md) | The wgpu renderer: processes, stream records, device, frame order, every pipeline and its bind groups, conventions, the open layout review. |
| [`engine-facts.md`](docs/architecture/engine-facts.md) | What Morrowind's engine does that a change must respect: the scenes of a frame, the stencil buffer, lights, cameras, precision, skinned meshes. |
| [`distantland-data.md`](docs/architecture/distantland-data.md) | Generated data set under `Data Files\distantland`: inventory, producers, consumers, formats. |
| [`static-lod.md`](docs/architecture/static-lod.md) | Implemented cumulative visibility LOD for merged static batches. |
| [`terrain-bin.md`](docs/architecture/terrain-bin.md) | Byte-level `terrain.bin` contract. |
| [`mwse-api.md`](docs/architecture/mwse-api.md) | Cross-binary MWSE contract: versioned vtable, opcode surface, 0.9.4a fallback, silent-breakage list. |
| [`mwbridge.md`](docs/architecture/mwbridge.md) | Engine memory map and patches: the 20 static anchors verified against Morrowind 1.6.1820, and the two-phase install. |

### Configuration and GUI

| Doc | What it is |
| --- | --- |
| [`mge-toml.md`](docs/configuration/mge-toml.md) | Persistent configuration schema, ownership, load/write behavior, and legacy-key inventory. |
| [`localization.md`](docs/gui/localization.md) | Embedded GUI catalogs, locale resolution, key contract, and contributor workflow. |

### Mod authors

| Doc | What it is |
| --- | --- |
| [`mod-metadata-guide.md`](docs/mod-metadata-guide.md) | Per-plugin `-metadata.toml` files that steer distant-land generation. |
| [`shader-mod-reference.md`](docs/shader-mod-reference.md) | A short reference for shader mods: what post shaders, water shaders and core mods can use, and the names that are taken. |
| [`water-shaders.md`](docs/water-shaders.md) | The WGSL interface of mod water shaders for the wgpu renderer. |
| [`POST_SHADERS.md`](mgeHost64/POST_SHADERS.md) | Post shaders on the wgpu renderer: the `.wgsl` files, the packs and the interface for mod shaders. |

### Distant-land generator ([`distantland/`](distantland/))

A subtree of root-workspace members, with a separate document set.

| Doc | What it is |
| --- | --- |
| [`distantland/ARCHITECTURE.md`](distantland/ARCHITECTURE.md) | Primary generator reference: module map, pipeline walkthrough, output contract, settings. |
| [`vfs.md`](distantland/docs/architecture/vfs.md) | Data-directory + BSA stack, case-insensitive resolution. |
| [`statics.md`](distantland/docs/architecture/statics.md) | Plugin references and NIF meshes to `static_meshes_*` shards, `usage.data`, and atlases. |
| [`terrain.md`](distantland/docs/architecture/terrain.md) | `terrain.bin` plus the five terrain DDS outputs. |
| [`binary-formats.md`](distantland/docs/architecture/binary-formats.md) | On-disk structures for the four custom binary outputs — contracts with the runtime. |
| [`storage-foundation.md`](distantland/docs/architecture/storage-foundation.md) | Normative complete-or-absent store contract. |
| [`caching-and-startup.md`](distantland/docs/architecture/caching-and-startup.md) | Fingerprints, domain gates, startup handoff. |
| [`incremental-generation.md`](distantland/docs/incremental-generation.md) | Making generation proportional to changed inputs. |
| [`grass-plugin-list.md`](distantland/docs/development/grass-plugin-list.md) | The optional ordered `grass_plugins` job field. |
