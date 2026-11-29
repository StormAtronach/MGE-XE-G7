# The wgpu renderer of MGE XE G7 (test build)

This build of MGE XE G7 carries a second renderer. With it on, the game draws nothing with
Direct3D: the `nirender` MWSE plugin gives the game a Direct3D 8 of its own, turns each
draw of the game into a record, and the program `numidium.exe` draws the records with
wgpu (Vulkan or Direct3D 12) into the window of the game, together with the distant land,
the water, the shadows and the post shaders of MGE XE.

The names (2026-10-17): Numidium is the helper (`numidium.exe`, `mgeHost64.exe` before) and
Akulakhan the plugin (`akulakhan.dll`, `nirender.dll` before). The Lua module of the plugin is
`akulakhan`; `nirender` stays an alias of it once the plugin's mod has loaded.

It is a test build. Read the known issues before you report one.

## The switch

The new renderer is on by default. With a new settings file, you do not have to set
anything.

MGE XE does not change a settings file that you have. If you used an earlier test build,
your `mgeXE.toml` has the line `renderer_wgpu = false`, because those builds wrote it. Then
the new renderer is off, and a message in the game tells you. To turn it on, change the
line below `[runtime]` in `mgeXE.toml`:

```toml
[runtime]
renderer_wgpu = true
```

The line must be below `[runtime]`. Below `[render]` it has no effect, and `mgeXE.log` has
a warning about an unknown key.

To go back to MGE XE on Direct3D 9, set the line to `false`. The plugin is then idle.

This archive does not have the `d3d9.dll` (DXVK) of MGE XE G7, and the new renderer does
not use it. MGE XE on Direct3D 9 (`renderer_wgpu = false`) runs with the `d3d9.dll` of
Windows; for MGE XE G7's own DXVK build, take `d3d9.dll` from the MGE XE G7 archive. Do
not use an official DXVK release: it runs out of memory.

How to know that the new renderer is in use:

- `mgeXE.log` has the line `>> Using the wgpu renderer: no Direct3D device`.
- `MWSE.log` has a line `[nirender] ... mode live`.
- The file `nirender-host.log` is in the Morrowind folder.

The renderer draws with Vulkan or with Direct3D 12. It takes the first choice for the
machine; to name one, add a line under `[runtime]`:

```toml
renderer_backend = "dx12"
```

The values are `auto`, `vulkan` and `dx12`. The first lines of `nirender-host.log` name the
adapter and the one in use.

The renderer keeps the textures of a frame in one list on the graphics card. Its room is
`renderer_texture_slots` under `[runtime]`: `0` (the default) lets the renderer choose, what
the card allows and at most 16384. If some textures of a place draw white and
`nirender-host.log` has the line `texture slots: the room of ... is full`, raise it:

```toml
renderer_texture_slots = 32768
```

The F10 panel shows the slots in use in the line `textures`.

## Install, upgrade and uninstall

Written for a player who installs mods with Mod Organizer 2 and has not seen this project
before. The archive is a whole MGE XE G7 with the renderer; `MGE XE Readme.md` has the
requirements of MGE XE G7 itself.

### What is in the archive

The files go into two places:

- The Morrowind folder, the one with `Morrowind.exe`: `d3d8.dll`, `dinput8.dll`,
  `MGEXEgui.exe`, `numidium.exe`, `MWSE.dll`, the folder `mge3`, and the readme and
  license files.
- `Data Files`: the shaders of MGE XE (`shaders\core`, `shaders\XEshaders`,
  `shaders\core-mods`), its textures (`textures\MGE`) and meshes (the `_dist.nif` files
  in `meshes\x`, `meshes\f` and `meshes\i`), `XE Sky Variations.esp`, the plugin
  (`MWSE\lib\akulakhan.dll` and `MWSE\mods\nirender`), the options mod of MGE XE
  (`MWSE\mods\MGE XE Options`), and True Water (`MWSE\lib\watervolumes.dll`,
  `MWSE\mods\waterVolumes`, `meshes\wv`, `meshes\wvs`, `meshes\wvm`, `meshes\wvb` and
  `Water Volumes Kit.esm`; its own readme is in the archive).

Install the whole archive: the plugin and `numidium.exe` must come from the same one.

### Before you install

- You need MWSE 2.1 and the Morrowind Code Patch (see "Requirements" below).
- Make a copy of your `MWSE.dll`. The archive has its own `MWSE.dll`, which replaces yours:
  the renderer needs a part of MWSE that the public MWSE does not have yet. Do not run
  `MWSE-Update.exe` while you use this build: it puts the public `MWSE.dll` back, and the
  renderer turns off.
- MSOC (the occlusion culling mod for MWSE): switch it off.

### Install into the Morrowind folder (no mod manager)

1. Extract the whole archive into the Morrowind folder, overwriting when asked.
2. Run `MGEXEgui.exe` from the Morrowind folder: set the resolution and the graphics
   options on the Graphics tab, and generate the distant land on the Distant Land tab
   (once; see "A new settings file" for the automatic generation after that).
3. Start the game. "The switch" above says how to see that the renderer is in use.

### Install with Mod Organizer 2

Mod Organizer 2 gives the game only `Data Files` through its virtual folder. The files of
the Morrowind folder must be in the Morrowind folder itself, in one of two ways:

- With the Root Builder plugin of Mod Organizer 2 (its copy mode, which is the default):
  make one mod from the archive. In the mod, put the files of the Morrowind folder into a
  folder named `Root` (`Root\d3d8.dll`, `Root\dinput8.dll`, `Root\MGEXEgui.exe`,
  `Root\numidium.exe`, `Root\MWSE.dll`, `Root\mge3`), and the content of `Data Files` at
  the top of the mod (`shaders`, `textures`, `meshes`, `MWSE`, the esm and the esp). Root
  Builder copies `Root` into the Morrowind folder each time you start the game, and takes
  it out again after. Files that the game or the GUI write into the Morrowind folder
  (`mgeXE.toml`, the logs, a capture, a crash dump) are then in `overwrite\Root` of the
  instance after the game has ended.
- Without Root Builder: extract the files of the Morrowind folder into the Morrowind
  folder by hand (your copy of `MWSE.dll` first), and make a mod of `Data Files` only.

In both ways, add `MGEXEgui.exe` as an executable of Mod Organizer 2 and run it from
there, so that the distant land generator sees your mods. Check that the mod has the
`.dll` files (`MWSE\lib\akulakhan.dll`, `MWSE\lib\watervolumes.dll`): a mod manager that
leaves them out gives you the game without MGE XE's renderer (a box says so), and `MWSE.log`
has the line `[nirender] akulakhan.dll not loaded. If you use a mod manager, check that it
did not leave .dll files out.`

### The settings you may need

`mgeXE.toml` in the Morrowind folder. A new file has the right values; a file you have keeps
yours. Each key goes below its section line.

| Key | Section | Set it to | When |
| --- | --- | --- | --- |
| `renderer_wgpu` | `[runtime]` | `true` | a file from an earlier test build has `false`; `false` goes back to Direct3D 9 |
| `renderer_backend` | `[runtime]` | `"auto"`, `"vulkan"` or `"dx12"` | to name the backend; a window capture of the game (OBS) needs `"dx12"` |
| `renderer_texture_slots` | `[runtime]` | `0` (automatic); a larger number only if `nirender-host.log` says the room is full | some textures draw white; see "The switch" above |
| `automatic_rebuild` | `[distant_land]` | `true` | the distant land is made again at the start when your mods or the data version change; a new file has it |

### Upgrade from an earlier test build

- From v0.2.11 or later: extract the whole archive over the old files, overwriting. Every
  file name of an archive since v0.2.11 is in the later archives too (True Water came in
  with v0.2.15), so there is nothing to delete. With Mod
  Organizer 2, replace the content of the mod. Read the release notes of the new build:
  they say when the distant land must be generated again, when a setting changed, and
  whether `MWSE.dll` changed.
- From a build before v0.2.11: the plugin and the renderer had other names. Delete
  `Data Files\MWSE\lib\nirender.dll` and `mgeHost64.exe` from the Morrowind folder (or
  from the mod), then install as above.
- Your `mgeXE.toml` keeps its values. "The switch" above says what an older file needs.

### Uninstall

To use MGE XE on Direct3D 9 and keep the files: set `renderer_wgpu = false`.

To remove the archive:

1. From the Morrowind folder: `d3d8.dll`, `dinput8.dll`, `MGEXEgui.exe`, `numidium.exe`,
   `mgeXE.toml`, `mge3\MGE XE Default Statics Classifiers.toml`, the readme and license
   files of the archive, and the files the renderer wrote: `mgeXE.log` and
   `nirender-host.log` (each with its `.1`, the log of the run before), `nirender.log` (from
   an older build),
   `mgeXE-shaders.txt` and the folder `nirender-captures` (the captures of the F11 key).
2. `MWSE.dll`: put your copy back, or run `MWSE-Update.exe` to get the public MWSE back.
3. From `Data Files`: `MWSE\lib\akulakhan.dll`, `MWSE\mods\nirender`,
   `MWSE\config\nirender.json` (if it exists), `MWSE\mods\MGE XE Options`,
   `shaders\core`, `shaders\XEshaders` and `shaders\core-mods` (the files of the archive;
   keep shader mods of your own), `textures\MGE`, the `_dist.nif` meshes of `meshes\x`,
   `meshes\f` and `meshes\i`, `XE Sky Variations.esp`, the generated `distantland` folder,
   and True Water: `MWSE\lib\watervolumes.dll`, `MWSE\mods\waterVolumes`, `meshes\wv`,
   `meshes\wvs`, `meshes\wvm`, `meshes\wvb` and `Water Volumes Kit.esm`.
4. With Mod Organizer 2: remove the mod; the `Root` files go with it. `overwrite\Root` may
   still hold `mgeXE.toml`, the logs and captures.

## A new settings file

A new `mgeXE.toml` (MGE XE writes one when there is none) starts with the settings that we
test with: the distant land and the distant statics on, the draw distance 7 cells,
per-pixel lighting on, and the post shaders SSAO Fast, Sunshafts and Bloom Fine. A file that
you have keeps your values.

Generate the distant land once in the MGE XE GUI (`MGEXEgui.exe`, the Distant Land page).
After that, `automatic_rebuild = true` (on in a new file) generates it again at the start
of the game when the load order, the generation settings or the version of the data
change. That start can take some minutes. With an older file, set it below
`[distant_land]`, or generate again in the GUI after you change your mods.

## Requirements

- Everything that MGE XE G7 needs (see `MGE XE Readme.md`): a GPU with Vulkan 1.3, 64-bit
  Windows 10 or 11.
- MWSE 2.1 with the native ABI for DLL modules. Public MWSE does not have it yet, so this
  test build ships an `MWSE.dll` in its Morrowind folder: install it over yours. With an
  MWSE.dll without the ABI the renderer is not used for the session: the game runs as
  without MGE XE, on its own Direct3D 8, a box says why, and `mgeXE.log` says "MWSE has no
  native ABI of version 1". An MWSE.dll with the ABI but without its request of MGE XE's API
  (request 7; our MWSE builds before `test/abi-fixes-23` b343305464) is too old in the same
  way: `mgeXE.log` says "MWSE has no native ABI of version 1 with the request of MGE XE's
  API". Install the MWSE.dll of this build before or with its `d3d8.dll`. Do not
  run `MWSE-Update.exe` while you test this build: it puts the public MWSE.dll back. The
  plugin loads as an MWSE plugin (`Data Files/MWSE/lib/akulakhan.dll`,
  `Data Files/MWSE/mods/nirender/main.lua`); with a mod manager, check that it does not leave
  `.dll` files out.
- The Morrowind Code Patch, 2.5 beta 19 or later as shipped with recent MWSE. The plugin
  replaces 301 functions of the game's renderer with its own code and follows the changes
  that the Code Patch makes in them. At the start it compares the code of each function
  with its database; a change that it does not know turns the renderer off. The plugin has
  changed the game's code by then, so a box says so and the game closes with the exit code
  12; the reasons are in `mgeXE.log`. Set `renderer_wgpu = false` to play with MGE XE on
  Direct3D 9 until the cause is known.
- Another mod that changes the renderer code of the game (not its Lua) has the same effect.
- A graphics card without the binding arrays of textures draws with texture tier C: each
  draw binds its own textures. The log names the tier (`texture tier: a` or `c`).
- A graphics card or a driver that lacks what the renderer needs (the BC texture
  compression, 32 sampled textures in a shader stage, or an adapter at all on Vulkan and
  Direct3D 12): the wgpu renderer refuses it at its start. A box names, for each backend,
  the card and what it lacks; when you close the box, the game closes. When a backend did
  not load or names no card, the box says so and tells you to update the graphics driver;
  for Direct3D 12 it names each card with its reason, for example "without shader model 6".
  When the graphics driver gives no answer for 30 s at the start, a box names the backend and
  the step, and the game closes when you close it.
  `nirender-host.log` has the details. Set `renderer_wgpu = false` under `[runtime]` to play
  with MGE XE on Direct3D 9.
- When the renderer cannot be used in a session, the game runs as it does without MGE XE:
  its own renderer on its own Direct3D 8, with MWSE and its mods, and no distant land and no
  graphics of MGE XE. One box at the start says why and what to do, and `mgeXE.log` has the
  line `!! wgpu renderer: not in use, ...`. The cases:
  - `numidium.exe` or `MWSE.dll` is not in the Morrowind folder, or MWSE is turned off
    (`mwse_disabled`). A virus scanner can take a program away, and an archive can be
    extracted in part;
  - MWSE has no native ABI (above);
  - MWSE refuses one of the two events that the renderer needs; `MWSE.log` says why;
  - the plugin `Data Files/MWSE/lib/akulakhan.dll` is missing or does not load, or its Lua
    side did not run (the Lua of MWSE failed to start, or
    `Data Files/MWSE/mods/nirender/main.lua` is missing).
  In such a game a mod sees `mge.enabled()` false; every other `mge` call exists and does
  nothing, and `mge.getVersion()` gives the version of the installed MGE XE, so a mod that needs
  MGE XE still loads (the MWSE.dll of this build; see
  [docs/architecture/mwse-api.md](docs/architecture/mwse-api.md)).
- `disabled = true` under `[runtime]` gives the same game without MGE XE, with no box.

## What you get

- The picture of the game as the game draws it, with MGE XE's distant land, statics,
  grass, water, shadows and sky, and the post shader chain of `mgeXE.toml`.
- Every post shader runs from its `.wgsl` file in `Data Files/shaders/XEshaders` (see
  `MGE XE Post Shaders Readme.md`); a name of the chain with no `.wgsl` file is skipped, and
  the log names it. The nine stock shaders are `.wgsl` files of this package. Three shaders
  of this build are new: `Bloom S_A`, `SSAO S_A` and `Depth of Field S_A`; name them in the
  chain like the others.
- Shader packs: a small mod `<Mod> - wgpu shaders` (the folders of `ports/` in this repo)
  holds the `.wgsl` files that port a mod's shaders. Install it after the mod that it ports,
  and after MGE XE: a mod without its pack runs no post shader on wgpu.
  Eternal Shine runs on wgpu only from its pack, "Eternal Shine - wgpu shaders": a player who
  has the mod Eternal Shine and not the pack gets no glow on wgpu (the log names the shader as
  skipped). Enhanced Water Shader 2.2 has the pack "Enhanced Water Shader - wgpu shaders"; without
  it, the water is the built-in water.
- The frame rate of the game thread goes up where the Direct3D 9 driver was the limit.
- Multisampling as the Direct3D 9 path has it: the "Anti-aliasing" level of the MGE XE
  settings (`graphics.anti_aliasing`) gives the samples of each pixel of the world, and
  "Transparency anti-aliasing" (`graphics.transparency_antialiasing`) gives the grass and the
  distant statics alpha to coverage. The post shaders read the resolved picture and the
  nearest depth of each pixel. With "none", every pixel has one sample. On a card without the
  adapter's own format features, 8 samples run as 4 and 2 as 1 (the log line
  `samples: asked 8, using 4`).
- A setting that a mod or the MGE XE options change while the game runs (the draw distance,
  the ends of the static tiers, the water options, the caustics, the lighting mode, the speed
  of the HDR) reaches the renderer at once.
- The dynamic waves of the water (`dynamic_ripples`): the rings of rain and of the player,
  and the height of the waves. The blur of the reflection of Direct3D 9 (`blur_reflections`);
  with it, a new blur that stays sharp where an object meets the water
  (`blur_contact_hardening`, on by default).
- Parameters of a shader: the shader list of the MGE XE options has a Parameters button on
  each row. It opens an editor for each number of that shader, a slider where a mod gives
  the range in `Data Files/shaders/XEshaders/<name>.toml` (see
  `MGE XE Post Shaders Readme.md`). The row
  "water (renderer)" has the numbers of the blur of the reflection. A change lasts until the
  game ends.
- Reload of a shader when its file changes (an option of the MGE XE options, off at the
  start): for an author who edits a `.fx` or a `.wgsl` beside the game. The result, with the
  error of a shader that does not compile, is in the Parameters window and in
  `mgeXE-shaders.txt` in the Morrowind folder.
- The post shaders run also when the distant land is off. Outside the distant land they get
  the fog of the game, as on Direct3D 9.
- Water volumes: the water surfaces that mods add (lakes, ponds, wells, the water in a
  boat's hold) are drawn as water, near the camera and among the distant statics. The dry
  spaces that a mod reports (the inside of a boat's hold) have no water. A mod can give a
  surface a water shader of its own (`Data Files/shaders/water/<name>.wgsl`).
- More light on water volumes: three options under `[distant_land.water]`, each on by
  default. `volume_shadows`: the shadows of distant land fall on the surface.
  `volume_point_lights`: the lamps and fires of the game glint in it. `volume_caustics`: the
  light pattern of ripples on what is under it.
- The vis groups of the distant statics: a group of distant statics that the game hides is
  hidden, for example the Ghostfence after the end of the main quest.
- Distant lights at night: a lamp far away is still a lamp, with its glass lit (the generator
  keeps a lamp's mesh with a glowing part whatever its size). Where that glass is too small to
  see, each placed light of the exterior with a model shows as a small point in the colour of
  its light (the tunables `lights.point.*`), at the place of its light in the model (its glass
  or its flame). The point fades in over the last 512 units of the game's view range, where the
  game's lamp goes into the distant land, and is whole past it. The land and the distant statics get the light of the lamps near
  them when the sky is dark, as a near light of the same record lights an object. The light of a
  lamp whose record flickers or pulses moves as the game's does (the tunable
  `lights.lamps.flicker`); the points are steady. Grey smoke rises over the distant fires and
  smoke effects, at day and at night: six puffs a column, which rise, drift with the wind and
  fade, lit by the sun and the ambient light (the tunables `lights.smoke.*`). A smoke source is
  a placed object whose model's path has "smoke" and not "nosmoke", or a lit fire light with a
  radius of 256 or more whose model can smoke. The smoke fades in over the same 512 units, where
  the game's own smoke ends, and is not drawn with the camera under the water. An interior
  that is like an exterior has the lamps and the smoke of its own cell. They come from the file `distantland\lights.data`, which the generator of this build
  writes; distant land made by an earlier build is refused (see below), so generate it again.
  Without the file, `nirender-host.log` has the line `distant lights: none`. The MGE XE GUI
  has no option for them yet; to turn them off, set `distant_lights = false` under
  `[generation.settings]` in `mgeXE.toml`, and generate again.
- The light of each pixel uses the lights of the game: each light keeps its colour and its
  whole falloff. To get the lights as MGE XE on Direct3D 9 decodes them, set
  `per_pixel_original_lights = true` under `[distant_land]`. With it on, an install whose
  light constant is 0.000 and whose lights use a linear falloff turns every object light
  grey (with a quadratic falloff only, the colour is kept): that is MGE XE's own rule, on
  Direct3D 9 too.
- With `per_pixel_light_fade = true` under `[distant_land]` (off by default), each per-pixel
  point light fades to zero before 1.75 times its radius (`per_pixel_light_fade_radius`).
  A `mgeXE.toml` that has the key keeps its value; a file without the key takes the default.
- `clustered_lights = true` under `[distant_land]` (off by default): each pixel takes its
  lights from the clusters of the view. The picture is the same; it can pay with many lights
  for each object, and costs CPU time otherwise.
- The GPU chooses the distant statics in view. The CPU of the renderer does less work for
  them. A GPU without the features for this (`nirender-host.log`: `the places are chosen
  on the CPU`) gets the same picture from the CPU.
- The merged distant statics stay under a limit of GPU memory. The limit comes from the
  memory budget of the GPU on Vulkan. Without a budget (Direct3D 12, or a driver without
  the extension) the limit is `statics_fallback_cap_mb` under `[distant_land]`: 1024 MB at
  the start, `0` for no limit. When the limit is full, a far static can show late.
- The merged distant statics stay on the GPU after the camera leaves them, up to a high mark
  (`statics_residency = "auto"` and `statics_resident_mb` under `[distant_land]`; `0` is half
  of the limit), so a return to a place seen before does not load them again. `"all"` loads
  all of them at the start when they fit; `"near"` keeps only those near the camera.
- With `automatic_rebuild = true` under `[distant_land]`, the distant land is made again at
  the start when the load order or the generation settings changed, as with Direct3D 9.
- Distant land data that this build cannot read (made by an older or newer MGE XE) is not
  drawn. The distant land is off for the session, and the F10 panel and `nirender-host.log`
  tell you to generate the distant land again in the MGE XE GUI.
- While the game sends no picture for more than half a second (at its start, when it loads),
  a small line turns in the lower right corner of the window. The game is not stopped.
- Alt+F4 closes the game, with either renderer. The game does not ask and does not save.
- The screenshot key (PrintScreen, or the macro) writes the picture as on Direct3D 9: the
  folder, the name and the format of the screenshot settings. The status text of MGE XE and
  its frame rate counter show in the upper left corner, as on Direct3D 9.
- The distant statics and the grass come from the disk while you play: a merged static is
  asked for when the camera comes within the draw distance and two more cells (the parameter
  "Distant statics: request margin" of the renderer's parameters window), and it shows as
  soon as it is on the GPU, as on Direct3D 9.
- The distant land is complete when a loaded game starts, as MGE XE on Direct3D 9 does at
  the first load: "Wait on the loading
  screen for the distant land" in the Distant Land page of the MGE XE GUI
  (`wait_on_load` under `[distant_land]`, on for a new mgeXE.toml since 2026-11-17; a file
  that has the key keeps its value). The loading screen then stays until the distant statics
  around you are there and the helper has made the pipelines of its list (W640 part 3), at most
  5 s, as in MGE XE G7. The wait is in the game's own load, in the engine's loading bar, when the
  game has read the save (MWSE's native event 3). Without it the world shows at once, and the
  distant statics appear as they arrive. A move in play (a door, a travel, Recall, coc) does not
  wait, as in MGE XE G7: its distant statics appear as they arrive (W648). In the main menu, the
  helper already puts the distant terrain on the GPU and starts to read the distant statics.
- The three looks of the grass shader of Remiros' Groundcover are a core mod, the pack
  `ports/Remiros Groundcover - wgpu shaders` (`shaders/core-mods/XE Mod Grass.wgsl`): the
  grass sinks into the ground near the end of its range, so it ends without a line; the
  red of the vertex colour of a grass mesh weights its sway; the sun light wraps past the
  side of a blade, and some comes through from the back. The core grass is MGE XE's. The
  file's constants turn each look off. The Distant Land page of the GUI shows whether the
  last start loaded the file.
- "Pause world rendering in menus" (`menu_caching` under `[runtime]`, off at the start)
  works as on Direct3D 9: in a menu the picture of the world stays still, and the renderer
  does less work, until a click.
- For mod authors: the event `distantLandReady` tells when the distant land is loaded and
  when it is there around the camera after a load or a teleport (see
  `docs/architecture/mwse-api.md`). It works on Direct3D 9 too.
- For mod authors: a view that a mod draws itself (a camera into a `niRenderedTexture`, as a
  mirror, or a second camera into the screen) can get parts of MGE XE with
  `mge.camera.setViewOptions(key, options, flags)` (MGE XE API version 4, in the `MWSE.dll` of
  this build): `distantLand`, `distantStatics`, `grass`, `distantWater`, `shaders` and `glows`.
  With `{ intoTextures = true }` as the flags, the options of a camera are its default for
  each texture it draws into. `full_tier_max` under `[views]` in `mgeXE.toml` (default 1,
  0 to 8) limits how many such views of a frame get the parts; 0 refuses every request. With
  the Direct3D 9 renderer the call stores the options and draws nothing more.
- MGE XE's menu background video (`Data Files\video\menu_background.bik`) plays on the wgpu
  renderer too, drawn as the game draws its films.
- The window can be resized, and the game's own menu changes the resolution during play: the
  picture scales into the window. A fullscreen game is a borderless window on its own monitor;
  Alt-Tab leaves it and comes back. A game resolution below the monitor's does not yet fill the
  fullscreen monitor (open). With the MWSE.dll of this build the window of a game that is not
  active can be dragged by its title bar or moved with the keyboard; while the game is active
  it holds the mouse, so a drag does not move the window.
- If the renderer program stops (`numidium.exe` crashed or was ended), the game saves as
  "MGE XE autosave <date>", and a message box says so and closes the game. Start again, load
  that save, and send `nirender-host.log`, `mgeXE.log`, and `numidium.dmp` if it is there.

## Licenses

Each part of the archive, with its license. The texts are in the archive:
`COPYING-GPL-2.0.txt` (the GNU General Public License, version 2), `LICENSE-nirender.txt`
(MIT), `THIRD-PARTY-NOTICES.txt` (the crates inside the programs), and True Water's own two
files. `SOURCES.txt` names the source repository and the commit of each part: the complete
source of every program here is public at those commits.

| Part | License |
| --- | --- |
| MGE XE G7: `d3d8.dll`, `dinput8.dll`, `MGEXEgui.exe`, the MGE XE part of `numidium.exe`, the shaders, the textures, the meshes, `XE Sky Variations.esp`, the MGE XE Options mod | GNU General Public License, version 2 |
| `MWSE.dll` (a build of our fork of MWSE, with the part the renderer needs) | GNU General Public License, version 2 |
| nirender: `Data Files\MWSE\lib\akulakhan.dll`, `Data Files\MWSE\mods\nirender`, and the host crate inside `numidium.exe` | MIT. `numidium.exe` as a whole is distributed under the GNU General Public License, version 2, since it contains the code of MGE XE G7 |
| True Water: `Data Files\MWSE\lib\watervolumes.dll`, `Data Files\MWSE\mods\waterVolumes`, the `meshes\wv*` folders, `Water Volumes Kit.esm` | MIT for the mod's files; `watervolumes.dll` under the GNU General Public License, version 2, since it is built with the code of MWSE (its readme and license files say so) |
| The Rust crates inside `numidium.exe`, `MGEXEgui.exe`, `d3d8.dll` and `dinput8.dll` | each under its own license, named in `THIRD-PARTY-NOTICES.txt` with its text |

## Known issues

The open issues of each build are in its release notes on GitHub:
<https://github.com/StormAtronach/nirender-plugin/releases>. Read the notes of your build
before you report one. This file does not repeat them, so that the two cannot disagree.

Differences from MGE XE on Direct3D 9 that are by design, not issues:

- The shadow on an object that has a scale (a tree at two times its size) is lighter than
  on Direct3D 9. The Direct3D 9 path makes that shadow deeper with the scale of the
  object, and the wgpu renderer does not.
- An interior that behaves as an exterior (the Mournhold plazas and some mod cells) is
  drawn with its distant statics, shadows and sky. A plain interior cell that has distant
  statics in the generated data gets its statics and grass, with the fog of the game.
- The grass receives the shadows of the distant land and the distant statics, as on
  Direct3D 9, from the same cascades as the ground. In the fog its shadow fades as the shadow
  on the ground under it does; Direct3D 9 does not fade it. The parameter "Grass: shadow" of
  the renderer's parameters window chooses: 2 (as the ground), 1 (as Direct3D 9), 0 (no
  shadow on the grass).
- The shadow map has four cascades to the game's view range (W437), in place of the two
  layers of Direct3D 9 (1000 and 4000 units). Only the game's own draws, the grass and the
  water volumes take the shadow, and they end at the game's view range: 7168 units with
  distant land on. The distant land and the distant statics take none. The cascades never go
  past the draw distance. Each covers the sphere of its slice of the view, so a
  texel has the same size in every view direction, and it is snapped to whole texels of the
  sun's view from the world's origin, so the shadow's edges stay in place when the camera
  moves. A pixel takes the cascade of its distance along the view axis and blends with the
  next one over the last 10 % of the slice; the last cascade fades out to the game's view
  range.
  The distant statics cast in the last cascade at the level of detail of their distance, as
  in the other cascades. The parameter "Shadow: far casters' detail" (`shadow.far_level`) of
  the renderer's parameters window can give them a coarser one: 0 (the level of the distance,
  the start), 1, or 2 (the coarsest). A static with no triangles at that level takes the next
  finer one, never finer than the level of its distance.
- A skinned shape takes every authored influence. On Direct3D 9 a vertex has at most 4, so a
  picture differs on a triangle with over 4 bones across its vertices.
- The character in the inventory is lighter than on Direct3D 9. The light is the one that
  `Morrowind.ini` names under `[Inventory]`; Direct3D 9 draws it wrong.

## The debug overlay

Press F10 in the game (the key is `overlayKey` in `Data Files/MWSE/config/nirender.json`;
`"none"` turns it off). A panel shows the frame rate, the time of each of the last 600
frames as a graph with the long frames in red, the memory of the renderer and of the GPU,
and the memory of the game with its address space and the largest free block of it. The
game is a 32-bit program: when the address space is near 4096 MB, or the largest free block
is small, the game is near a crash for lack of memory. The panel is not in screenshots.

The line `picture` tells how old the picture is when the renderer gives it to the window,
in ms, and where the time goes: the frame of the game, the wait between the game and the
renderer, and the renderer. The numbers are those of a usual frame (the median of the last
half second). The time that the GPU and Windows use after that is not in the number. If the
mouse pointer of the menus follows your hand late, send us this line.

## Debug views

A debug view shows one value of the renderer in the picture, for a developer's test. At most
one shader view is on at a time. The line sources are a set beside it: each source that is on
adds lines to one line pass, which draws them on the picture.

The views `lights`, `shadow-layers`, `fog` and `water` add no work to normal play. Their code is only
in the pipelines that the view makes when it goes on, and the view drops them when it goes
off. So the frame in which a view goes on makes its first pipelines and takes longer. While
the `water` view is on, each frame draws the reflection, also with the plane out of
view.

| Shader view | What it shows |
| --- | --- |
| `lights` | a draw lit for each pixel shows only the light it takes, without its material, its textures and the fog |
| `shadow-layers` | each pixel coloured by the cascade of the shadow map that serves it: red, green, blue and yellow from the near one, a mix of two in a blend band, black past the last, grey a draw without the shadow test; darker where the map shadows it. Where the frame draws no shadow map, the view shows the normal picture: a plain interior, the night, the shadows off or distant land off. An interior that behaves like an exterior has the map |
| `shadow-map` | the atlas of the four cascades of the shadow map in the lower left of the picture |
| `water <term>` | one term of the built-in water shader, 1 to 10: the table and the rule for a core mod's `water_color` are in `docs/core-mods.md`, "The water debug views" |
| `post <term>` | 1 tints the result of the post chain, 2 shows its linear depth over 10000 units as grey |
| `fog` | each draw writes the part of the fog that it applied, as grey: black no fog, white all fog. It is the draw's own fog: that of the game's scene or of the shape's own fog property for a draw of the game, none for a material without fog, the curve of the distant land for the land, the statics and the grass, and that of the water for the water, from above or below. Each draw of the sky (the dome, the clouds, the stars, the sun, the moons) is blue; a draw that adds to the picture writes black, the sun glare too. The dark overlay of the actors' stencil shadows writes nothing, so the fog under a shadow shows. The glows of the distant lights, the caustics of the sea, the blend and the post chain are left out while it is on (they add to the grey or change it), and the overlay names them |

The line sources: `lights`, `shadow-boxes`, `bounds`, `lua`.

| Line source | What it draws |
| --- | --- |
| `shadow-boxes` | the box of each cascade of the shadow map in this frame, from the matrix that the shadow pass used (with its snap to whole texels): red, green, blue and yellow from the near one, over everything. A frame with no shadow pass draws none, and the overlay says so |
| `lights` | a sphere for each light of the world that is on, at its place, with the reach that the draws use: a light with an end (the extension's fade) in yellow, with its reach in the clusters; a light with no end in cyan, with the radius by which it reaches the bound of a draw. The overlay gives the number of each kind |
| `lua` | the lines, boxes and spheres that a mod sends from Lua (below), each in its colour, tested against the frame's depth or over everything. The overlay gives the shapes, their segments and the shapes refused past the limit |
| `bounds` | the cull sphere of each instance that the main view of the frame drew (the engine's bound, which decides whether the shape is cut), the nearest to the camera first, at most 2,048: a plain draw magenta, a blend that the engine sorts orange, a skinned draw blue. Tested against the frame's depth. The overlay gives the spheres drawn and the instances drawn. The particle systems and the distant statics have no sphere here |

The line pass draws after the post chain and before the interface of the game. A picture file
then shows the lines, and the post chain does not blur or tint them. A line is hidden where the frame drew something nearer, by the depth
of the game and of the distant land, unless its source draws it over everything. While a line
source is on, the overlay gives the number of segments. With no line source on, the pass makes
nothing and costs nothing.

- In a game, from the MGE XE window (the mod config menu, then "Open settings window"): the page
  `Debug`, on wgpu only, chooses the view, the terms of `water` and `post`, and the line sources
  (`MGE XE Options/debugviews.lua`). The page saves nothing: after a restart of the game each
  view and each line source is off.
- In a game, from Lua: `nirender.debug.view(name, term)` (`nirender.debug.view("off")` for
  none) and `nirender.debug.lines(name, on)`. Each sends a tune.
- The tunes: `debug view <name> [term]`, `debug view off`, `debug lines <name> on|off`.
- The shapes of the source `lua`, from a mod:
  - `nirender.debug.line(a, b [, options])`: a line from `a` to `b`.
  - `nirender.debug.box(min, max [, options])`: a box with its sides along the world's axes.
  - `nirender.debug.sphere(centre, radius [, options])`: a sphere as three circles.
  - `nirender.debug.clear([tag])`: removes the shapes with the tag; with no tag, every shape.
  - A place is a value with the numbers `x`, `y` and `z` (a `tes3vector3`, or a table), in
    world units.
  - The options, all optional: `color = { r, g, b }` from 0 to 1 (white by default);
    `seconds`, how long the shape stays in game time (0 or none: this frame only; a pause or a
    menu stops the time); `onTop = true`, drawn over everything (else hidden where the frame
    is nearer); `tag`, a string for `clear(tag)`. The record carries a 32-bit hash of the tag,
    so two tags can share a hash.
  - A wrong argument raises a Lua error that names the call and the argument. A call returns
    false when the limit dropped its shape, else true.
  - At most 65,536 segments in a frame: a line is 1, a box 12, a sphere 48. A shape that would
    pass the limit is dropped whole. A call of a later frame writes the count of the dropped
    shapes to the log of the plugin, at most one line a second. The renderer keeps the same
    limit over the shapes that it holds: while the shapes with seconds already hold 65,536
    segments, it refuses a new shape. That call has returned true; only the overlay shows the
    refusal.
  - The shapes are kept while the source is off; they show when it goes on. In a replay, the
    captured shapes show only with `--debug-lines lua`. A capture has the shapes of the calls
    after its start only: a shape with seconds from before the start is not in it.
  - Without the renderer (the game on Direct3D 8), the calls do nothing and raise no error.
- `mge.render.lightDebug = true` turns the `lights` view on, and `false` turns it off. A
  Settings record that does not change the value leaves another view as it is.
- In a replay: `--debug-view <name> [term]` and `--debug-lines <name,name>` of `numidium.exe
  --replay` (and of the plugin's `tools/replay.py`). A replay takes its view only from these
  arguments: a tune or a Settings record in the capture does not change it, so one capture
  serves every view.

Retired: the start-time switches `MGE_XE_SHADOW_LAYERS`, `MGE_XE_SHADOW_DEBUG`,
`MGE_XE_WATER_DEBUG` and `MGE_XE_POST_DEBUG`. The helper does not read them. When one is
set, the log gets one line that names it.

## The statics report

For a developer's test. In a game, `include("nirender").tune("statics report <label>")` makes
the helper write the work of the distant statics since the last report into its log
(`nirender-host.log`, or `host.txt` of a run of the plugin's runner), and then count again
from zero. Each line starts with `statics report <label>:`. A line comes only when its part
did work in the span.

- `<set>:` one line for each set that drew (`view`, `mirror`, `shadow 1`, `shadow 2`, a view
  of its own, and `grass`): its calls, the ms of a call, and for each call the places visited,
  out of their band, out of the view, not on the GPU and drawn (with the runs of one subset),
  and the triangles.
- `grass parts:` and `grass kept:`: the work of the grass for each call, and the cells and
  bytes of its kept records.
- `prepare:` the calls of the work of the frame and of the GPU cull of its sets, and the ms of
  a call. The line ends with `frames with a cull, by set: view: N, mirror: M, shadow 1: S,
  shadow 2: S`: the frames in which the cull ran for each set. The four fixed sets always print, so
  `mirror: 0` shows that no frame of the span culled the mirror's set. A frame culls it only
  when the frame has its water (water in the cell, its state and its GPU objects), its
  reflection is the mirror, and the reflection draws the statics. The reflection is not the
  mirror when the plane is out of view, under a menu, or in a cell that takes the one-colour
  fill (a cell without the distant land, an interior without `reflect_interiors`). So
  `mirror: 0` says "out of view" only when the pass report of the same frames shows the water
  drawn and the reflection not run with "the water plane is out of view". A view of its own
  prints only when its set was culled.
- `<set> (GPU):` with the GPU cull, the counts of the cull for each call of each set, and the
  size of the pools in MB.
- `arrivals:` when subsets came onto the GPU: the subsets in play, those inside the draw
  distance, those shown late, the nearest of them, and those during a wait.

## When something is wrong

Report it at <https://github.com/StormAtronach/nirender-plugin/issues>. The form there
asks for the files below. There is no other address.

1. Press F11 in the game (the key is `captureKey` in `Data Files/MWSE/config/nirender.json`;
   `"none"` turns it off). The plugin writes the next 3 frames into
   `nirender-captures\nirender-<date>.nircap` in the Morrowind folder. We can draw that file without your
   game and your mods, and see what you saw. The file holds the pictures and the textures
   of that place, so it can be large (a few MB to some hundred MB). Zip it; if it is still
   too large to attach, put it on a file host and paste the link. Some pictures of the
   menus are not in the file (the game cannot give them a second time), so a menu can
   have blank parts in it.
2. Attach that file with `mgeXE.log`, `MWSE.log` and `nirender-host.log`
   from the Morrowind folder, your `mgeXE.toml`, and a screenshot. Name the archive you
   installed. The logs and the dump attach as they are; zip `mgeXE.toml` and a save
   (`.ess`) before you attach them, since GitHub does not take those file types. The line of `mgeXE.log` that starts with `nirender: nirender v` and the first line
   of `nirender-host.log` name the versions,
   and the line `adapter:` of `nirender-host.log` names the graphics card, the backend and
   the driver. With Mod Organizer 2 and Root Builder, these files are in `overwrite\Root`
   of the instance after the game has ended.
3. After a crash, attach `MWSE_MiniDump.dmp` from the Morrowind folder too, and `numidium.dmp`
   if it is there. MWSE writes it
   when the game crashes, and the next start of the game deletes it: copy it first.
4. If the game does not start or shows nothing: set `renderer_wgpu = false`, start again,
   and send the same logs.
5. If an object is missing, comes late, or stays in an old pose: press F11 there, tell
   us the place, and send the capture with the logs. The console function `engineWalk`
   of the build v0.2.11 is gone: the game finds the objects itself in every build now.
6. If a message box says that the graphics device was lost (the driver was reset, or it
   stopped), the renderer cannot draw any more. Quit the game and start it again, and send
   `nirender-host.log`. A fault of the GPU that is not a loss does not stop the game: a
   part of the picture can be missing, and `nirender-host.log` has lines `gpu error`.

## Switches for a developer's test

Never for a game. Each is an environment variable of the game process or of a replay, read
by MGE XE's part of `numidium.exe`. The helper's other switches are in the README of the
`nirender` plugin.

- `MGE_XE_SKIP=water,terrain,statics,grass,blend,glows,lamps,smoke`: the parts named are not
  drawn, for a replay that tests one suspect at a time. `glows` leaves out the glows of the
  distant lights; `lamps` leaves out the light of the distant lamps on the land and the
  distant statics; `smoke` leaves out the distant smoke. While the game runs, `nirender.tune("skip water,grass")` changes the set,
  `nirender.tune("skip none")` leaves nothing out, and `nirender.tune("reset skip")` gives
  back the switch's set. `nirender.tune("a2c off")` (or `on`) turns the alpha to coverage of
  the grass and the distant statics off or on; `nirender.tune("reset a2c")` gives back the
  setting "transparency antialiasing". A change comes in at the end of the frame;
  `reset all` resets both. Nothing is saved, and the debug overlay (F10) shows a set or a
  value that differs from its start.
- `nirender.tune("nocull bands,view")`, while the game runs: the distant statics of the main
  view are drawn without those tests of their cull, to see whether a missing static is a
  fault of the cull. `bands`: the end of the band of its tier and of the fog; `view`: the
  planes of the view; `handoff`: the handoff to the game's near scene (the distant static
  then draws over the game's own). `nocull none` and `reset nocull` run every test again. A
  static whose subset is not loaded, or whose group a quest hides, stays out. The mirror and
  the shadow map keep their cull. The statics report counts what was cut and why.
- `MGE_XE_LAMP_VIEW=1`: the land and the distant statics show the light of the distant lamps
  alone, without their colour, their texture, the sun and the fog; `2`: the light times the
  colour and the texture, without the sun and the fog. For the test of the lamps' light.
- `MGE_XE_LAMP_HAZE=<k>`: the start of the tunable `lights.lamps.haze`, the strength of the
  lamps' haze in the fog (0 turns it off), for a replay. With the camera under the water
  plane there is no haze at any k.
- `MGE_XE_LAMP_FLICKER=<depth>` (0 to 1): the start of the tunable `lights.lamps.flicker`, how
  far the light of a distant lamp that flickers or pulses goes down (0.4 by default: to 0.6 of
  itself; 0 turns the motion off), for a replay.
- `MGE_XE_FULL_TIER_MAX=<n>` (0 to 32, the view slots of the plugin; the setting of the file takes 0 to 8): how many views of a frame get the parts of MGE XE that a mod asks for with `mge.camera.setViewOptions`, in place of `views.full_tier_max` of `mgeXE.toml` (default 1; 0 refuses every request).
- `MGE_XE_CORE_FILES=0`: no core file of the package (`Data Files/shaders/core/<name>.wgsl`,
  `mgeHost64/src/renderer/core_files.rs`) is read: the built-in copies only. Without it, the
  helper uses a core file that has the build line of its own build, and an edited one only after
  the check of every shader that it is part of. The log has one `core file` line for each file:
  the file, or the built-in and why.
- `MGE_XE_CORE_MODS=0`: no core mod (`Data Files/shaders/core-mods/XE Mod <name>.wgsl`, the
  WGSL hook files of `mgeHost64/src/renderer/core_mods.rs`) joins the shaders: the built-in
  hooks only. The baseline gate of the plugin sets it for its replays. The log names the files
  in use, or each file that is dropped and why, in its `core mods:` and `core mod:` lines.
- `MGE_XE_CORE_MODS_DIR=<folder>` (W528): the core mods come only from this folder, by their
  file names (`XE Mod <name>.wgsl`), and never from `Data Files`. A path that is not a folder
  reads no core mod. `MGE_XE_CORE_MODS=0` still turns them off. No build marker goes into the
  folder. The log names the folder, and `core mods: read <path>` names each file read, with or
  without the switch.
- `MGE_XE_CORE_MOD_FAULT=<file>[@<home>][:keep|:exit]` (W317's test): `<file>` is `Shadow`,
  `Water` or `Sky`, `<home>` one of `world shader`, `grass`, `water plane`, `water volume`
  (without it, every home of the file). Each pipeline of that home with the file's hooks names
  a fragment entry point that the module lacks, so the device refuses it after naga, as it
  refuses a core mod that fails in the back end or the driver. Without an end, the fallback
  runs as for a real fault; `:keep` keeps the failed build (the null test); `:exit` ends the
  helper in the build after its build marker is written (the test of the markers).
  `MGE_XE_CORE_MOD_FAULT=world key` fails the pipeline of the first world key whatever the text:
  a fault that is no core mod's, so the build with the built-in text fails too and no file is
  dropped (the null of that probe).
- `MGE_XE_CORE_MOD_MARKERS=<folder>`: the folder of the build markers of the core mods, in
  place of `%LOCALAPPDATA%\MGE XE`. A marker is up around the first build of each home with a
  mod's hooks; a start that finds one does not use the files it names until they change.
- `MGE_XE_BOX_SECONDS=<n>`: a message box of d3d8.dll, of the helper or of the plugin
  closes itself after n seconds, and its text is in that part's log as `box:` lines
  (always); unset or 0, the box waits for the click. The test runner sets 5.
- `MGE_XE_NATIVE_ABI_VERSION=<n>` (d3d8.dll): MWSE's native ABI is asked at version n, so
  an MWSE that is too old is made for a test of the game without MGE XE's renderer. Only a
  version above d3d8.dll's own is taken; mgeXE.log has the line of its use.
- `MGE_XE_NATIVE_REFUSE_EVENT=<id>` (d3d8.dll; 3 the resolve of the game's ids, 5 the
  player's change of cell): that needed event counts as refused after MWSE took it, for a
  test of the switch to the game without MGE XE's renderer and of the give-back to MWSE
  (MWSE.log). It can only turn the renderer off; mgeXE.log has the line of its use.
- `MGE_XE_SLOW_STEP=<seconds>`: one step of the helper's frame thread sleeps that long inside a
  long-step guard, then 600 ms more outside it in the same step, 300 frames after the loads ended,
  for a test of the long limits: 12 goes on, and 40 ends at the watchdog's 30 s with the exit code
  30. The log has its `step time:` line.
- `MGE_XE_LOAD_WATCH=1` (the helper; W640): the log gets the `load watch:` lines of a wait after
  a game load or a teleport (`mgeHost64/src/renderer/load_watch.rs`). `load watch: arrived at frame
  N` gives the time and the frame of each condition of ARRIVED from the wait's start (the data
  loaded, the second frame, the statics settled, the list made). From the wait's start to 20 s after ARRIVED,
  `load watch: statics at frame N` counts the subsets of distant statics that arrived in a part of
  a frame (the grass among them), and `load watch: the lamp grid of <block> at frame N` names a new
  grid of the distant lamps. The frame numbers are those of the plugin's `load watch: frame N`
  lines (its README). Off by default.
- `MGE_XE_STALL_LOG=1` (d3d8.dll): a line in mgeXE.log for each scan of the vis groups with
  the time the cell worker stalled for it; without it, a line only when a scan or its waits
  take 2 ms or more.
- `MGE_XE_DRAW_STATE_LOG=<n>` (d3d8.dll, Direct3D 9 only; 1 to 600): a window of n frames
  starts at a press of the Pause key while the game has the focus, or when the file
  `mge-draw-state.trigger` is in the game folder (d3d8.dll deletes it; it looks at each 30th
  frame; if the delete fails, it logs this once, and the file starts no more windows). Each draw of the game in the window writes a `draw-state frame <f> scene <s> draw <d>:`
  line to mgeXE.log: the primitives, the vertex format, whether a shader is bound, the depth,
  cull, stencil, blend, alpha test, colour mask, fog and lighting states, the lights that are
  on (bits), the normalize, specular and ambient states, the material, and the texture, colour,
  alpha, coordinate index and transform states of stages 0 to 3. Lines at the start and the end
  of the window count its frames and draws. Unset or 0, nothing is logged.
- `NIRENDER_HOST_EXE`: not a switch of a player. d3d8.dll sets it to `numidium.exe` of the
  game folder before it loads the plugin, which starts the program it names as the helper
  (the plugin's README has the other `NIRENDER_*` variables).
- `MGE_XE_STATICS_CAP_MB=<n>`: a fixed cap of the merged subsets of the distant statics, in
  place of `distant_land.statics_fallback_cap_mb`.
- `MGE_XE_LIST_WORLDS=1`: the report lists every interior world space of the distant
  statics, not the first 12.
- `MGE_XE_GRASS_HASH=1`: each grass call prints a line with the hash of its record list, in two
  forms: `ordered` (the records in the order of the draw) and `unordered` (the sum of the hashes
  of the records, which does not see the order). Two builds that draw the same grass give the
  same lines for the same capture. A picture does not show the order of the draws; this line does.
  The line is `grass hash frame <n> main|view: <r> records, cut <c>, ordered <h>, unordered <h>`.
  Without the switch the call does no hashing.
- `MGE_XE_DISTANT_LAND_DIR=<folder>`: the distant land of another folder, for a replay or a
  test.
- `MGE_XE_GAME_DIR=<folder>`: the folder of the game (its Data Files and archives), for a
  replay where the distant land is elsewhere.
- `numidium.exe --distant-land-key --config <mgeXE.toml>`: prints the key of a distant land
  and ends, with no window and no log. Two lines: `format <8 hex> <text>` (the numbers that
  decide whether a build reads another build's distant land) and `settings <8 hex>` (the
  identity of the generation settings of that file). The test tools keep one distant land for
  each key (W521). A command or a file that gives no key: one line and exit code 2.
