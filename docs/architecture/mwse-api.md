# MWSE API contract

The versioned C++ vtable and script opcodes MGE XE exposes to MWSE. This is a cross-repo,
cross-binary interface: MWSE ships on its own schedule against a compiled copy of it, so none of
the hazards below are caught at MGE build time. MGE XE is at API version 4. MWSE master's copy of
the interface is at version 3, without `MGEAPIv4`. Our MWSE test branches (`test/abi-fixes-14`
and later) have `MGEAPIv4` and call its two slots when `apiVersion >= 4`; their
`supported_api_version` stays 3. Treat `api.h` as frozen-by-slot (see
[Append-only](#append-only)). MWSE-side paths refer to the `MWSE/MWSE` repository. This page
cites functions and types, not line numbers, so that it does not drift.

## Direction

MGE XE is the provider of the API *object* but the consumer of MWSE's *exports*. MWSE
exports `MGEInterface`, `MWSEGetVM`, `MWSEAddInstruction` (the `extern "C"` block of
`MWSE/main.cpp`, cdecl). MGE XE `GetProcAddress`es all three off MWSE.dll, allocates
`new api::MGEAPI_ExportVersion()` and pushes it in through `MGEInterface`, if MWSE exports it
(`MWSE_MGEPlugin::init` in `mwse/mgebridge.cpp`).

MGE XE loads MWSE.dll itself in `DllMain` (`main.cpp`), before distant land exists. It calls
`MWSE_MGEPlugin::init` only when the wgpu renderer starts (`startWgpu`). So a session that is
the plain game from its start gives MWSE no API object; the wgpu renderer does (see
[On the wgpu renderer](#on-the-wgpu-renderer)). If a session changes to the plain game after
that, MWSE already has the object, and `MWSE_MGEPlugin::toPlainGame` withdraws it.

## File map

- `mge/api.h`: the live interface, namespace `api`, `supported_api_version = 4`
- `mge/api.cpp`: implementations, for example `MGEAPIv1::getAPIVersion` and `getMGEVersion`
- `mwse/mgebridge.cpp`: export resolution, opcode registration, 0.9.4a fallback
- `mwse/mwseinstruction.h`: instruction base; hardcoded TES3MACHINE vtable offsets
- MWSE `MWSE/MGEApi.h`: MWSE's copy of the interface, namespace `mge`
- MWSE `MWSE/main.cpp`: `MGEInterface`, the version gate
- MWSE `MWSE/MGEApiLua.cpp`: `CoreInterface::getVersion`, the only vtable consumer of
  `getMGEVersion`
- MWSE `MWSE/MGEIdleApi.cpp` (our test line, `test/abi-fixes-23`): `mge::IdleAPI`, the API
  that does nothing, used when MGE XE's API is not in use (see
  [When MGE XE's renderer is not in use](#when-mge-xes-renderer-is-not-in-use))
- `mwse/mwsenative.cpp`: `MwseNative::hasMgeApiRequest`, the start's question whether MWSE has
  the request (`inUse` 1), and `MwseNative::withdrawMgeApi`, the withdrawal (`inUse` 0)

## Version negotiation

Two version numbers exist and they do different jobs.

`getAPIVersion()` returns `api::supported_api_version` (3). This is the gate of the vtable.
MWSE accepts anything `>= 1` and stores it as `mge::apiVersion`, then feature-gates on it
(`bindMGEUtil` in `MGEUtilLua.cpp`: the v2 and v3 parts).

`getMGEVersion()` returns `MGE_MWSE_VERSION`. MWSE shows it in `mge.getVersion()` for Lua,
and MWSE's dependency manager compares it: `checkDependency` in
`misc/package/Data Files/MWSE/core/lib/dependencyManagement/types/mge-xe.lua` formats
`mge.getVersion()` as `major.minor.patch` and compares it with the
`[dependencies.mge-xe] version` of a mod. A mod that needs a newer MGE XE is refused with
"out of date".

MWSE computes the version table as:

```cpp
int ver = api->getMGEVersion() - 0x40000;   // MGEApiLua.cpp, CoreInterface::getVersion
```

The `0x40000` hardcodes `MGE_MAJOR_VERSION == 4` in MWSE's source. The legacy path
(`lua_mge["getVersion"]` in MWSE `ScriptUtilLua.cpp`) reads the same number through opcode
0x3703 and subtracts the same constant. Bumping `MGE_MAJOR_VERSION` in `mgeversion.h` does not
break the vtable, but it shifts the version that MWSE reports by one major, and so it changes
the result of every mod's MGE XE version check. That is the reason to leave
`MGE_MAJOR_VERSION` alone. The current version is 4.21.0, which Lua sees as 0.21.0.

There is no hard failure keyed to the vtable API. MWSE's only hard gate is a file check
on `MGEXEgui.exe`'s version resource (`DllMain` in MWSE `main.cpp`, with
`loadMGEGUIVersion` in `MGEApi.cpp`): missing or below 0.10.0.0 -> message box and
`exit(0)`.

## Append-only

`MGEAPI` (2 methods) <- `MGEAPIv1` <- `MGEAPIv2` <- `MGEAPIv3` <- `MGEAPIv4`, with
`typedef MGEAPIv4 MGEAPI_ExportVersion` (`api.h`). Each version subclasses the last
and adds only tail slots, so layout is append-only by construction:

- v2 adds `saveScreenshot`, `weatherScatteringSkylightGet/Set`
- v3 adds `nearRenderDistanceGet/Set` and six `shaderGet/Set{Int,Bool,Vector}Array`
- v4 adds `viewOptionsSet`, `viewOptionsGet`

Inserting, reordering, or changing the signature of any existing virtual shifts vtable
slots against MWSE's already-compiled copy. Nothing catches it at MGE build time; it
fails as a wrong-function call in a user's game.

## One live declaration

`mge/api.h`, namespace `api`, is the only interface declaration in this tree. A declaration in
namespace `mge` is MWSE's own copy or a stale duplicate of an older ABI, never the live interface.

## Opcodes

102 registrations in `MWSE_MGEPlugin::init` (`mwse/mgebridge.cpp`). The range is not
contiguous and is wider than the `0x3Axx` block: `0x3700-0x3777`, `0x3A00-0x3A8D`,
`0x3AB0-0x3AB4`, `0x3AC0-0x3AC2`, `0x3AE0-0x3AEB`, plus a single outlier `0x3f11`
(`mwseSetOwner`).

By handler unit: gmst `0x3A00-01`; entity `0x3A02-09` + `0x3f11`; mwui `0x3A10-11`;
weather `0x3A80-8D`; general `0x3700-05,07`; hud `0x370A-1E` + `0x3AC0-C2`; input
`0x3733-3B`; camera `0x3756-5A`, `0x3768-77`; shader `0x3AB0-B4`; physics `0x3AE0-EB`.

Opcode numbers are a hard compatibility surface. They are the integers baked into
compiled Morrowind script bytecode and, through the save system, into savegames.
Renumbering breaks installed mods and existing saves. Nothing checks this.

## MWSE 0.9.4a fallback is live code

If `MWSEGetVM` and `MWSEAddInstruction` are absent, MGE XE assumes MWSE 0.9.4a and
steals the VM global at `dll+0x595cc` and `AddInstruction` at `dll+0x38950`
(`MWSE_MGEPlugin::init`), substitutes a thiscall shim, then runs `fixMWSE94Problems`,
which reinterprets a breakpoint array at `dll+0x56900` and re-protects nine patch pages
(`mwse/mgebridge.cpp`).

This is reachable in current builds. It triggers on which MWSE is installed, not on a
build flag. `mwseinstruction.h` additionally carries hardcoded TES3MACHINE vtable offsets
(0x34, 0x38, 0x3C, 0x6C) and reads the target-ref global `TES3::Address::scriptTargetRef`
(`0x7CEBEC`, defined in `tes3/tes3addresses.h`).

## What breaks silently

Every hazard here is an MGE-XE edit read by MWSE's precompiled header, so none of it can
be caught at MGE build time:

- Insert/reorder/re-sign any virtual in v1 to v4 -> vtable slot drift.
- Change `DistantLandRenderConfig` layout -> MWSE reads wrong offsets (the
  `mgeDistantLandRenderConfig` usertype in `bindMGEUtil`, `MGEUtilLua.cpp`, binds by
  member). MGE's own `static_assert` in `api.cpp` checks parity with `Configuration.DL`
  only, not with MWSE.
- Insert into the middle of `RenderFeature` -> the enum indexes `featureToFlagMap`
  (`api.cpp`) positionally; every later feature toggle changes meaning.
- Reorder/remove `MacroFunctions` members -> MWSE binds them by offset.
- Renumber a `ViewKeyKind` value or a `ViewPart` bit, or reorder the fields of `ViewOptions`
  -> MWSE's copy names another view or another part. A new kind or a new part bit is safe:
  `viewOptionsSet` refuses a kind it does not know, and masks the parts with `VIEW_PARTS_ALL`,
  so an older MGE XE drops a newer part bit without an error (the call still returns true).
  A field added at the tail of `ViewOptions` is safe: `viewOptionsSet` and `viewOptionsGet`
  refuse a caller's `size` below `sizeof(ViewOptions)`.
- MWSE's `ShaderHandleLua::setVariable` (`MGEPostShaders.cpp`) static_casts the API to
  `MGEAPIv3` with no `apiVersion` check. Safe today only because MGE always constructs a
  full v3 (the v4 export is a superset). An MWSE that calls the v4 slots must gate on
  `apiVersion >= 4`: an older MGE XE reports 3 and does not have them.

The reverse direction, MGE newer than MWSE, is safe because v4 is a superset and older
MWSE never touches the new slots. There is no cross-binary layout test anywhere.

## Fields read only at load

`getDistantLandRenderConfig()` hands out a raw pointer to the whole `Configuration.DL`
struct. MWSE binds most fields as writable properties; `wind`, `fogDistance` and
`fogOffsetPercent` are read-only, and `ShadowResolution` is not bound. Some writable fields
are read only when distant land loads and ignore later writes: `farStaticMinSize` and
`veryFarStaticMinSize` decide which statics the loaded data has.

A write through the raw C++ pointer has no check at all: `ShadowResolution`, `wind` and the fog
fields can be written there.

Narrowing the exposed struct would fix the whole class, but it is an ABI change MWSE
reads by member offset, so it is not a local edit.

## On the wgpu renderer

MGE XE makes no Direct3D device. The `nirender` MWSE
plugin gives the game its Direct3D 8, and `numidium.exe` draws the picture (see
[RENDERER.md](../../RENDERER.md)). The API object is still pushed to MWSE, and MWSE binds the
whole `mge` table. The calls work on the state in `d3d8.dll`; the namespace `Deviceless`
(`mge/mged3d8device.cpp`) sends that state to the helper as records each frame:

- record 1, the environment (fog, sun, weather, scattering, flags of the camera);
- record 2, the shader state (the chain, the enabled flags, the variables), on a change;
- record 3, a picture request (`saveScreenshot`, the screenshot macro);
- record 4, the settings (`MGEFlags`, the distances, water, the lighting mode, the shadow
  casters), on a change;
- record 9, the status text, after a new text.

`d3d8.dll` loads no distant land. The helper loads and draws the distant land.

| Call (Lua `mge.*`) | On the wgpu renderer |
| --- | --- |
| `getVersion`, the API version | as on Direct3D 9 |
| `loadConfig`, `saveConfig` | work; the next settings record carries the values. `saveConfig` does not write `[distant_land.weather.*]`, because mods change the live values |
| `reloadDistantLand` | returns true. The helper reads the core-mod files again ([core-mods.md](../core-mods.md)) before its next frame: record 14 (`RELOAD_ID`, a count of the calls), sent by the next frame of the game; a replay ignores it. The helper takes the settings on each frame |
| `render.*` features: shaders, shadows, grass, distantStatics, updateHDR, blurReflections, dynamicRipples, reflectiveWater, reflectNearStatics, reflectSky, reflectInterior | followed (settings record) |
| `render.*` features: exponentialFog, atmosphericScattering | followed (environment flags) |
| `render.distantLand` | "on" is refused until the helper says that the land of the session is loaded (`distantLandReady`, reason loaded), with the log line "-- Ignoring runtime distant-land enable"; after a start with distant land off it is never loaded, so "on" stays refused. "Off" is always followed |
| `render.*` features: fpsCounter, displayMessages | followed: the helper draws the status text and the frame rate on the window (not in screenshots, as on Direct3D 9) |
| `render.pauseRenderingInMenus` | followed: the helper keeps the picture of the first menu frame and does no distant land or post work until a click (`renderer/menu_keep.rs`) |
| `render.distantWater` | followed: the water draws with distant land on or with only distant water on, as on Direct3D 9 (`distantWater` of `mged3d8device.cpp`). One parity gap is open: after a start with distant land off the exterior water does not draw (Direct3D 9 draws it). The water-only picture equals that of Direct3D 9 (mean difference 0.73 of 255 against 1.0 to 1.7 in the other cases of the matrix; run 20261103-211741-d82s3d-water-wgpu against 20261103-190215-d82w4-d3d9) |
| `render.*` features: transparencyAA, noMWMGEBlending, noMWSunglare | the flag is stored, the helper does not use it (sun glare: each post shader's own `disable_sunglare`) |
| crosshairAutoHide, UI scale, lighting mode | work |
| `distantLandRenderConfig`: draw distance, static ends, caustics, wave height, interior fog end | followed (settings record) |
| `distantLandRenderConfig`: fog and wind; `weather` fog, per-pixel lighting, wind, scattering, skylight scattering | followed (environment record) |
| `distantLandRenderConfig`: farStaticMinSize, veryFarStaticMinSize | read when the land loads only, as on Direct3D 9 |
| `camera`: fov, zoom (all calls), shake, thirdPersonOffset, nearRenderDistance | work (`Deviceless::transform`, `updateFrameLogic`) |
| `shaders.hdrReactionSpeed` | followed |
| `shaders.find`, `list`, `load` | placeholders parsed from the `//!` header of the `.wgsl`; the helper runs the WGSL; nil if there is no `.wgsl` file, or if its header is not right (the log says why) |
| shader `enabled`, `orderPriority`, number variables (bool, int, float, vector, arrays), `reload()` | work (shader record; `reload()` makes the helper reload its WGSL) |
| shader string and matrix variables | none: no WGSL header gives one, so `shaderGetVariableInfo` never names one, and `shaderGetString`, `shaderSetString`, `shaderGetMatrix` and `shaderSetMatrix` give false. The 4 entries stay in the vtable of MWSE's `MGEApi.h` |
| old calls `enableShader`, `disableShader`, `setShaderFloat`, `setShaderLong` (opcodes 0x3AB0-0x3AB4) | write to the placeholder store |
| `saveScreenshot` | the helper writes the picture; a request before the first frame waits for it. The extension of the path picks the format: `.bmp`, `.tga`, `.dds`, `.jpg` or `.jpeg`; any other extension gives PNG data (run 20261112-183552-w423-d397) |
| `macros.takeScreenshot` (and PrintScreen) | the helper writes the picture, with the name, folder and format of the settings |
| `macros.toggleDistantLand` (and its key) | changes `mge.render.distantLand` by the same rule: "on" only after the helper says that the land is loaded, "off" always |
| `macros.toggleStatusText`, `toggleFpsCounter`, `showLastMessage` | work (record 9 and the settings record) |
| `macros.toggleShaders`, `toggleShadows`, `toggleGrass`, `toggleZoom`, `increaseFOV`, `decreaseFOV`, `increaseZoom`, `decreaseZoom` | work: each changes its `mge.render` or `mge.camera` value, and the opposite call or a second toggle sets it back (run 20261112-183552-w423-d397, as for the four rows below) |
| `macros.toggleBlending`, `toggleTransparencyAA` | change their flag (`noMWMGEBlending`, `transparencyAA`); the helper does not use these flags (the row of those features above) |
| `macros.toggleLightingMode`, `resetEnableZoom` | work: the lighting mode steps 1, 2, 0; `resetEnableZoom` sets `zoomEnable` |
| `macros.increaseViewRange`, `decreaseViewRange`, `nextTrack`, `disableMusic`, `haggleMore*`, `haggleLess*` | run without a fault; their effect is not tested (the haggle macros with no barter menu open) |
| `macros.toggleCrosshair` | runs without a fault; a screenshot with the UI shows the crosshair before and after it (open) |
| the camera macros of the third person view | work (tested 2026-10-15) |
| HUD calls | do nothing (no device). MWSE master does not bind them (nil). Our MWSE test line (`test/abi-fixes-23`, W475) binds the 15 HUD names in the new table: each does nothing, and the first call writes one warning with a stack trace (`LegacyInterface::warnHUDOnce`, `MGEApiLua.cpp`) |
| legacy `mge.*` opcode wrappers (`mge.log`, the HUD calls, `stopZoom`, the camera shake and screen rotation calls) | in our MWSE test line (`test/abi-fixes-23`, W471, W473, W474): `mge.log` is in the new table and runs MGE XE's script function `MGEOutputDebugString`; the renamed old names (`stopZoom`, the camera shake calls, `setShaderVector4`) call the new forms; the five screen-rotation names run MGE XE's script functions, and `startScreenRotation()` with no rate is a stop (`MGEUtilLua.cpp`, `bindMGEUtil`). In MWSE master they are not bound when the MGE API is present: `LuaManager.cpp` calls `bindLegacyMGEScriptUtil` only when `isMGEAPIAvailable()` is false, so each is nil. `tes3.runLegacyScript` does not run MGE's function names either (run 20261112-183552-w423-d397). A plugin's compiled script still reaches MGE's functions through MWSE's script machine; this path is not tested on the new renderer (`XE Sky Variations.esp` of Morrowind Refreshed calls `XSetWeatherScattering` and `XSetWeatherFog` that way) |
| `viewOptionsSet`, `viewOptionsGet` (v4) | the plugin keeps the options (the exports `nirender_view_options` and `nirender_view_options_get`, which `main.cpp` finds) and drops them when the key's object is freed. A call before the renderer starts (the plugin is not loaded) keeps nothing and gives false. MWSE master does not call them. Our MWSE test branches call both from `MGEApiLua.cpp` and bind `mge.camera.setViewOptions` and `getViewOptions` only when `apiVersion >= 4` (`MGEUtilLua.cpp`) |

These FFI exports are outside the vtable: `MGE_WaterVolumesSet`,
`MGE_WaterLookSet`, `MGE_WaterMasksSet`, `MGE_WaterDrySet`, `MGE_DistantLandReadyNext`,
`MGE_DistantLandLayerSet` and `MGE_DistantLandSwitchesSet` (`mge/apiffi.cpp` and `exports.def`). The
water ones reach the helper as records 6 and 7, and the last two as records 18 and 19.
`MGE_ShaderChainSet` (`mge/apiffi.cpp`) puts a post shader into `[shaders] chain` or takes it out;
the game menu calls it before `mge.saveConfig`, which writes the file.
`MGE_WeatherSettingKeep` (`mge/apiffi.cpp`) does the same for one weather setting that the player
changed in the game menu.
`MGE_AutoDistances` (`d3d8/src/lib.rs`, the Rust name `mge_config_auto_distances`) returns the
automatic distances of mge-config's rule (`mge-config/src/auto_distances.rs`) and sets nothing;
MGEXEgui applies the same rule. `MGE_AutoDistanceState` (`mge/apiffi.cpp`) gives the setup
program's switch and mode of that rule (`gui.auto_distances`, `gui.auto_distance_mode`) from the
loaded mgeXE.toml; the game menu shows them and does not change them. `MGE_MenuSettingGet/Set`
read and set the settings of the game menu that the `mge` API does not have:
`runtime.custom_camera` (id 0), `distant_land.grass.interior_wind` (id 1, clamped to its schema
range by mge-config's `ffi::menu_setting_value`), and `distant_land.shadows.cast_characters`,
`cast_objects` and `cast_terrain` (ids 2 to 4, 0 or 1), and
`distant_land.shadows.actor_distance` (id 5, clamped to its schema range). The ids 6 to 14 are the
look: `distant_land.per_pixel_light_fade` and its `_radius`, `render.tone_curve` (0 to 3, the order
of mge-config's `ToneCurve`), and `dynamic_ripples`, `blur_contact_hardening`,
`volume_reflection_cells`, `volume_shadows`, `volume_point_lights` and `volume_caustics` of
`distant_land.water`. The id 15 is `distant_land.grass.distance` 18 is `distant_land.grass.clearance` and 19 is `distant_land.grass.clearance_variation`, all clamped to their schema ranges. The game menu's `autodistances.lua` and
`bindings.lua` call them.

## When MGE XE's renderer is not in use

This section describes our MWSE test line (`test/abi-fixes-23` from b343305464, W489), not MWSE
master. A game can run without MGE XE's renderer: with no MGE XE, or in the plain game, where
`d3d8.dll` gives the game the engine's own Direct3D 8 (see [RENDERER.md](../../RENDERER.md)).
Then a mod sees one `mge` table in every case:

- `mge.enabled()` gives false (`CoreInterface::enabled` asks `IdleAPI::isRealAPIInUse`).
- Every other name of the new table exists. Each acting call does nothing; `loadConfig` and
  `saveConfig` answer "done"; a shader `load` gives a shader object with no variables (one
  object for each name), `find` gives nil, and `list` is empty. The first call writes one line to
  MWSE.log: "MGE XE's renderer is not in use: the mge calls do nothing."
- `mge.getVersion()` gives the version of the MGE XE that is installed, so that a mod's
  dependency check passes as with MGE XE's API (`IdleAPI::getMGEVersion`, `MGEIdleApi.cpp`), in
  this order: the version that MGE XE's API gave in this session before its withdrawal; else the
  version of `MGEXEgui.exe`; else nil (no MGE XE). With nil, MWSE's dependency check
  says that MGE XE is not installed, a mod whose metadata names an MGE XE version is not loaded
  (MWSE core `startLuaMods.lua`), and the player gets a "Failed Dependencies" menu, as before.

MWSE binds the idle API in two cases (`LuaManager.cpp`, the binding of the mge tables):

1. MGE XE gave no API (no MGE XE, or its renderer is not in use). The old table stays only for
   an MGE XE that gives MWSE its script functions and no API.
2. MGE XE gave its API and then withdrew it, at the switch to the plain game after the link.
   `d3d8.dll` sends the native request `MWSE_NATIVE_REQUEST_MGE_API` (7) with `inUse` 0
   (`MWSENativeApi.h`); MWSE puts the idle API in the place of MGE XE's API
   (`IdleAPI::takeOver`) and writes to MWSE.log "The idle mge API keeps the version of MGE XE's
   API: x.y.z" and "[NativeApi] MGE XE withdraws MGE XE's API: the mge calls do nothing from now
   on." (MWSE `NativeApi.cpp`). The withdrawal comes before `d3d8.dll` ends its event subscriptions
   (`MwseNative::giveBack`, called by `Session::toPlainGame` in `session.cpp`), and it is final.

At its start `d3d8.dll` sends the same request with `inUse` 1, which changes nothing, to learn
that this MWSE has it (MWSE.log: "[NativeApi] MGE XE keeps MGE XE's API in use."). An MWSE without
the request is too old: `d3d8.dll` takes the plain game at once (`main.cpp`, the native ABI
check), so a wgpu run with such an MWSE fails at the fall-back guard. Deploy an MWSE with the
request before the `d3d8.dll` that asks for it, or with it.

The merge step and `deploy_rest.py` refuse that pair before they write (nirender
`check_mwse_sites.py --mge`, W495): a `d3d8.dll` whose source sends the request needs an
MWSE.dll that holds MWSE's two answer texts of the request, the two log lines above
(`MGE_API_ANSWERS` in nirender `src/mwse_sites.rs`). A change of either log line in MWSE needs
the same change in `MGE_API_ANSWERS` first, else the probe finds no request and the round
deploys nothing.

`api::MGEAPI_Plain`, the API that `d3d8.dll` gave in the plain game before, is gone. The idle API
overrides all 89 distinct methods of `MGEApi.h` (it declares 91 virtuals:
`getAPIVersion` and `getMGEVersion` twice).

## The event distantLandReady

MGE XE triggers the MWSE event `distantLandReady` (since 2026-10-15):

```lua
event.register("distantLandReady", function(e)
    -- e.reason == "loaded": the distant land of the session is loaded (once).
    -- e.reason == "arrived": after a game load or a jump of the camera of more than 2 cells,
    -- the distant statics around the camera are there and the helper made its list of pipelines,
    -- or the wait ended after 10 s.
end)
```

The renderer queues the reasons in `d3d8.dll` (`mge/distantlandready.h`) through message 1 of
its helper ([wgpu-renderer.md](wgpu-renderer.md), "Messages").
`MGE XE Options/events.lua` polls `MGE_DistantLandReadyNext` at `enterFrame` and triggers the
event, so it needs that mod. A "loaded" before a mod registers its handler is not given
again. The event is not an MWSE event: it has no entry in the MWSE documentation.

## Changes of the distant land by a mod (distantLand)

The Lua module `distantLand` (`mwse/lib/distantLand.lua`) lets a mod change single objects of the
distant land in the exterior while the game runs. There are two ways:

| | Layer | Switch |
| --- | --- | --- |
| For | objects that a player or a mod makes or removes during the game | objects that show one of several things, all known before the game starts |
| Kept in the save | yes | no, the mod sets the state again |
| Works in cells that the player never visited | only if the mod has the reference | yes |

`include("distantLand")` gives nil with a renderer that does not have the module.

No function raises an error for a wrong value. It returns false and writes one line to `MWSE.log`, with the
place in the mod. Only `distantLand.layer` raises one, when it gets no name.

### The layer of a mod

```lua
local distantLand = include("distantLand")
local layer = distantLand and distantLand.layer("My Mod")

-- Later, while a game is loaded:
layer.hide(reference)
layer.show(reference)

local handle = layer.add({
    position = reference.position,
    orientation = reference.orientation,       -- no turn without it
    scale = reference.scale,                   -- 1 without it
    mesh = "ashfall\\tent\\tent_base.nif",
    light = { radius = 512, color = { 255, 150, 40 } },
    smoke = true,                              -- or a strength from 0 to 1
    clearGrass = reference.object.boundingBox, -- no grass under the object and close around it
    grassClearance = 96,                       -- how far around it; the player's setting without it
    grassClearanceVariation = 0.2,             -- 0 to 1, how uneven the edge is; the player's setting without it
})
layer.has(handle)
layer.remove(handle)
layer.clear()                                  -- takes away all changes of this mod
```

Call each function once for each change, and only while a game is loaded. Every field of `add` except
`position` is optional, so a light without a mesh is allowed. `position` is a place in the exterior.

**The name of the layer.** Each mod has a layer of its own, and the save keeps it under its name. Use the name of
the mod and do not change it later. Get the layer at the start of the mod in each session, because a layer shows
only when its mod asked for it. If the player removes the mod, its changes no longer show. They come back with
the mod. If two mods hide the same object, it stays hidden until both show it again.

**The mesh.** The files of the distant land must have the mesh already. A mod names its meshes with
`addable_meshes` in its metadata file ([mod-metadata-guide.md](../mod-metadata-guide.md)), and the
distant land is made again at the next start. `add` writes a line to `MWSE.log` for a mesh that is not there,
and still adds the light, the smoke and the cleared grass.

**The grass.** `clearGrass` takes the bounding box of the object, which turns and leans with `orientation` and
has the size of `scale`. No grass is left under the box, and no tuft reaches into it. Around it the grass looks
worn. It gets thinner and smaller towards the object, in a band of uneven width. The player's setting
"Grass clearance" is the mean width (`distant_land.grass.clearance`, 64 units by default). The height counts too,
so the meadow far below a bridge keeps its grass. If an object needs another
distance, give it with `grassClearance`, in game units. `grassClearanceVariation` says how much the width changes
from place to place, from 0 for an even edge to 1 for a width between nothing and two times the distance. Without it,
the player's setting "Uneven clearance edge" counts (`distant_land.grass.clearance_variation`, 0.5 by default). The
save keeps both numbers, and the player's settings do not change them. Leave them out for all other objects. Without
an object, give `clearGrass` a number. It is the radius of a circle, and neither the settings nor these two fields
change it.

**The save.** The module keeps the changes in `tes3.player.data.distantLand` and sends all of them
to the renderer after each change and each load. The files of the distant land never change. So each
save has its own changes, and a save without any shows the distant land as it is in the files.

**The name of a reference** is the file name of the plugin that made it and its number there, so a
new load order does not break a save. `hide` returns false for a reference that no plugin has and for one in an
interior, because the distant land does not have them.

**How it is drawn.** Lua sends the changes of a frame together at the start of the next frame
(`MGE_DistantLandLayerSet`). The renderer's own program applies them. For an added object it makes
the new buffers on a thread of its own and draws the old state until they are there. An entry that it cannot
read is left out, and the others count.

Limits:

- Only the exterior has changes. Interiors with distant statics do not.
- Water in an added mesh is not drawn.
- An object that the generator left out (too small, or buried) cannot be hidden or shown.
- The changes of all mods in one save must stay under 1 MiB of text. That is enough for more than 100,000 hidden
  objects or a few thousand added ones. Above that the distant land stays as it was, and `MWSE.log` says so.

The port [Ashfall - distant land](../../ports/Ashfall%20-%20distant%20land) is an example.

### Objects with a switch

Some objects can show one of several things that are all in the files of the distant land. A mod sets
which one, also in cells that the player has never visited:

```lua
event.register("distantLandReady", function(e)
    if e.reason ~= "loaded" then return end
    for _, switch in ipairs(distantLand.switches({ mesh = "foo\\old_house.nif" })) do
        if inMyTown(switch.x, switch.y) then
            distantLand.setSwitch(switch, "foo\\new_house.nif")
        end
    end
end)
```

There are two ways for an object to have a switch:

| | The states | The names of the states |
| --- | --- | --- |
| A mod names other meshes for it, as `switch_meshes` in its metadata file ([mod-metadata-guide.md](../mod-metadata-guide.md)) | 0 is the mesh of the plugin, and from 1 on there is one for each other mesh | the meshes |
| Its mesh has a `NiSwitchNode` that a mod named, as `switch_nodes` in its metadata file | the children of the node, in the order that the mod gave | the names of the children |

`distantLand.switches(filter)` gives a new list with one table for each switch of the exterior. Without a
filter it has the switches of all mods. The filter can have one or more of these fields:

- `mesh` finds the objects that have this mesh in their plugin, and the switch nodes in this mesh.
- `name` finds the switch nodes with this name.
- `reference` finds the switches of this reference.

Each table is there to read. A change of it does nothing.

| Field | |
| --- | --- |
| `state` | the number of the state. Every switch starts in state 0 |
| `states` | the name of each state, from `states[0]` on |
| `mesh` | the mesh of state 0, or the mesh that has the switch node. Meshes are in lower case, without `meshes\` at the start |
| `name` | the name of the switch node. It is nil for a switch of meshes |
| `source`, `index` | the plugin of the reference, in lower case, and the number of the reference there |
| `x`, `y`, `z` | the place of the reference |

`distantLand.setSwitch(switch, state)` takes the number of a state or its name. The name is safer, because the
numbers change when another mod names a mesh for the same object. Upper and lower case do not matter.

An object can have several switches, and they do not disturb each other. A house with another mesh still has the
switch node of that mesh. An object has no switch if a mesh of its pair is not in the distant land, because the
file is not there, has nothing to draw, or is grass. `MWSE.log` and the log of the generator name such a mesh.

The states of a frame go to the renderer together (`MGE_DistantLandSwitchesSet`, record 19). A switch
makes nothing new, so a mod can set thousands in one frame.

**The save does not keep the states.** They stay until the game ends, also when the player loads
another save. A mod whose choice depends on the save sets them again after each load. The list is empty before
the event `distantLandReady` with the reason "loaded", because the generator can still write other files.

`hide` is stronger. An object that the save hides shows nothing. A switch changes the distant land
only. Near the player, the mod changes the object itself.

Numidium does not know what a state means. The mod decides it, and the time of each change too.

The node must be a child of the mesh's root, and if a mesh has several nodes that mods named, only the first
one has a switch. The state 0 looks like the rest of the mesh. The shapes of
the other states have one texture in the distant land as all others have, so the generator puts the
colours of their base, dark, detail and glow maps into the vertices, and leaves out the blended shapes. That
suits a window and not a wall, for which another mesh is better.
It reads such a mesh in the place of its `_dist` mesh, which mostly has one state alone. An object that a mod
adds always shows the state 0.

The port [Glow in the Dahrk - distant land](../../ports/Glow%20in%20the%20Dahrk%20-%20distant%20land)
is an example. It names the node of the windows and sets them by the hours of that mod.
