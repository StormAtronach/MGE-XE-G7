# The wgpu renderer of MGE XE G7 (test build)

This file is the reference for developers and mod authors: the checks at the start, the
`mgeXE.toml` keys, the mod API, the debug tools and the switches. The player's install,
settings and help are in the nirender docs: `nirender docs\README.md` in the archive, or
<https://github.com/StormAtronach/nirender-plugin/blob/master/README.md>.

This build of MGE XE G7 has a new renderer. With it, the game draws nothing with
Direct3D: the `nirender` MWSE plugin gives the game a Direct3D 8 of its own, turns each
draw of the game into a record, and the program `numidium.exe` draws the records with
wgpu (Vulkan or Direct3D 12) into the window of the game, together with the distant land,
the water, the shadows and the post shaders of MGE XE.

The names (2026-10-17): Numidium is the helper (`numidium.exe`, `mgeHost64.exe` before) and
Akulakhan the plugin (`akulakhan.dll`, `nirender.dll` before). The Lua module of the plugin is
`akulakhan`; `nirender` stays an alias of it once the plugin's mod has loaded.

It is a test build. Read the known issues before you report one.

## Requirements

The player's list is in the nirender docs (`nirender docs\README.md`, "Before you install").
The message boxes of the start, and what a player does, are in
`nirender docs\docs\TROUBLESHOOTING.md`, "Message boxes at the start":
<https://github.com/StormAtronach/nirender-plugin/blob/master/docs/TROUBLESHOOTING.md#message-boxes-at-the-start>.
This section gives the checks behind them.

- The hardware and Windows needs: `nirender docs\README.md`, "Before you install" (the URL
  is at the top of this file).
- MWSE 2.1 with the native ABI for DLL modules. Public MWSE does not have it yet, so this
  test build ships an `MWSE.dll` in its Morrowind folder. With an MWSE.dll without the ABI
  the renderer is not used for the session: the game runs as without MGE XE, on its own
  Direct3D 8, a box says why, and `mgeXE.log` says "MWSE has no native ABI of version 1". An
  MWSE.dll with the ABI but without its request of MGE XE's API (request 7; our MWSE builds
  before `test/abi-fixes-23` b343305464) is too old in the same way: `mgeXE.log` says "MWSE
  has no native ABI of version 1 with the request of MGE XE's API". The plugin loads as an
  MWSE plugin (`Data Files/MWSE/lib/akulakhan.dll`, `Data Files/MWSE/mods/nirender/main.lua`).
- The Morrowind Code Patch 2.5 beta 19. The plugin replaces the renderer functions of the
  game with its own code and follows the changes that the Code Patch 2.4 and 2.5 beta 19
  make in them, with each option on or off. At the start it compares the code of each
  function with its database; a change that it does not know turns the renderer off. The
  plugin has changed the game's code by then, so a box says so and the game closes with the
  exit code 12. The reasons are in `mgeXE.log`, with the Code Patch option when the change is
  in one of its records.
- Another mod that changes the renderer code of the game (not its Lua) has the same effect.
- A graphics card without the binding arrays of textures draws with texture tier C: each
  draw binds its own textures. The log names the tier (`texture tier: a` or `c`).
- A graphics card or a driver that lacks what the renderer needs (the BC texture
  compression, 32 sampled textures in a shader stage, or an adapter at all on Vulkan and
  Direct3D 12): the wgpu renderer refuses it at its start, and the game closes after the box.
  When the graphics driver gives no answer for 30 s at the start, the game closes in the same
  way. `nirender-host.log` has the details.
- When the renderer cannot be used in a session, the game runs as it does without MGE XE:
  its own renderer on its own Direct3D 8, with MWSE and its mods, and no distant land and no
  graphics of MGE XE. One box at the start says why, and `mgeXE.log` has the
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
  MGE XE still loads (the MWSE.dll of this build).
- The MGEXEgui checkbox "Disable MGE in-game" (the key `disabled` under `[runtime]`) gives the same game without
  MGE XE, with no box. Change the key only with the checkbox, while the game is closed.

## What you get

- The picture of the game as the game draws it, with MGE XE's distant land, statics,
  grass, water, shadows and sky, and the post shader chain of `mgeXE.toml`.
- Every post shader runs from its `.wgsl` file in `Data Files/shaders/XEshaders` (see
  `MGE XE Post Shaders Readme.md`); a name of the chain with no `.wgsl` file is skipped, and
  the log names it. Three shaders of this build are new: `Bloom S_A`, `SSAO S_A` and
  `Depth of Field S_A`; name them in the chain like the others.
- Shader packs: a small mod `<Mod> - wgpu shaders` (the folders of `ports/` in this repo,
  and of `MGE XE docs/ports` in the archive) holds the `.wgsl` files that port a mod's
  shaders. The player's install of the packs is in
  `nirender docs\docs\INSTALL.md`, "Shader packs":
  <https://github.com/StormAtronach/nirender-plugin/blob/master/docs/INSTALL.md#shader-packs>.
- Multisampling as MGE XE on Direct3D 9 had it: the "Anti-aliasing" level of the MGE XE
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
- The size of the reflection in the water (`reflection_resolution`): full (the default, as on
  Direct3D 9) or half. A change acts at the next start of the game.
- Parameters of a shader: the shader list of the MGE XE options has a Parameters button on
  each row. It opens an editor for each number of that shader, a slider where a mod gives
  the range in `Data Files/shaders/XEshaders/<name>.toml` (see
  `MGE XE Post Shaders Readme.md`). The row
  "water (renderer)" has the numbers of the blur of the reflection. A change lasts until the
  game ends.
- Reload of a shader when its file changes (an option of the MGE XE options, off at the
  start): for an author who edits a `.wgsl` beside the game. The result, with the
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
  lights from the clusters of the view, with the mask of the lights of its draw, so it
  takes the same lights. It can pay with many lights for each object, and costs CPU time
  otherwise.
- The GPU chooses the distant statics in view. The CPU of the renderer does less work for
  them. With a GPU without the features for this (`nirender-host.log`: `the places are
  chosen on the CPU`), the CPU chooses them.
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
  `Remiros Groundcover - wgpu shaders` of the shader packs
  (`shaders/core-mods/XE Mod Grass.wgsl`): the
  grass sinks into the ground near the end of its range, so it ends without a line; the
  red of the vertex colour of a grass mesh weights its sway; the sun light wraps past the
  side of a blade, and some comes through from the back. The core grass is MGE XE's. The
  file's constants turn each look off. The Distant Land page of the GUI shows whether the
  last start loaded the file.
- "Pause world rendering in menus" (`menu_caching` under `[runtime]`, off at the start)
  works as on Direct3D 9: in a menu the picture of the world stays still, and the renderer
  does less work, until a click.
- For mod authors: the event `distantLandReady` tells when the distant land is loaded and
  when it is there around the camera after a load or a teleport. `e.reason` is "loaded" once,
  when the distant land of the session is loaded, and "arrived" after a game load or a jump of
  the camera of more than 2 cells, when the distant statics around the camera are there, or
  after a wait of 10 s. The mod `MGE XE Options`, which comes with MGE XE, triggers the event.
  A "loaded" before a mod registers its handler is not given again. The event is MGE XE's: the
  MWSE documentation has no entry for it.
- For mod authors: a view that a mod draws itself (a camera into a `niRenderedTexture`, as a
  mirror, or a second camera into the screen) can get parts of MGE XE with
  `mge.camera.setViewOptions(key, options, flags)` (MGE XE API version 4, in the `MWSE.dll` of
  this build): `distantLand`, `distantStatics`, `grass`, `distantWater`, `shaders` and `glows`.
  With `{ intoTextures = true }` as the flags, the options of a camera are its default for
  each texture it draws into. `full_tier_max` under `[views]` in `mgeXE.toml` (default 1,
  0 to 8) limits how many such views of a frame get the parts; 0 refuses every request.
- MGE XE's menu background video (`Data Files\video\menu_background.bik`) plays on the wgpu
  renderer too, drawn as the game draws its films.
- With the MWSE.dll of this build, the game takes the mouse only on a click in the game
  area. Until that click, and again after a drag of the title bar or a maximize, the window
  can be dragged by its title bar or moved with the keyboard. While the game holds the mouse,
  a drag does not move the window.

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
  on Direct3D 9. MGE XE on Direct3D 9 made that shadow deeper with the scale of the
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

Press F10 in the game. The player's view of the panel is in
`nirender docs\docs\TROUBLESHOOTING.md`, "The frame rate drops after hours of play":
<https://github.com/StormAtronach/nirender-plugin/blob/master/docs/TROUBLESHOOTING.md#the-frame-rate-drops-after-hours-of-play>.

For a developer, the line `picture` splits the age of the picture into the frame of the game,
the wait between the game and the renderer, and the renderer. The numbers are those of a
usual frame (the median of the last half second). The time that the GPU and Windows use after
that is not in the number.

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

- In a game, from the entry "MGE XE" of the mod config menu: the page `Developer`, on wgpu
  only, chooses the view, the terms of `water` and `post`, and the line sources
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

## Switches for a developer's test

Never for a game. Each is an environment variable of the game process or of a replay, read
by `numidium.exe`: by MGE XE's part, and by the nirender host crate for the two land blend
switches. The helper's other switches are in `DEVELOPERS.md` of
the `nirender` plugin: <https://github.com/StormAtronach/nirender-plugin/blob/master/DEVELOPERS.md>.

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
- `MGE_XE_LAND_BLEND=0` or `1`: the 4-texture ground blend of W811 off or on, over the setting
  `distant_land.land_blend`; `0` is the null arm of its tests. `MGE_XE_LAND_BLEND_LINEAR=1`: the
  blend adds the 4 textures in linear light, not in the values of the scene, for the owner's pick
  by eye; it goes when the owner has picked.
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
- `MGE_XE_CHECK_CORE_FOLDER=<folder>` (W766, a test only): the ignored test
  `the_core_files_of_a_folder_wrap` of `core_files.rs` reads the core files of this folder and
  checks that each entry that draws the scene wraps with the store of "mge". The helper does
  not read it.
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
- `MGE_XE_GPU_TIME=1` (the helper): GPU time stamps of the parts of the frame, live and in a
  replay. The plugin's `DEVELOPERS.md` tells where the numbers come and what they cost. In a
  replay only, MGE XE also times its work before the frame, in the line `gpu of the parts before
  the frame: shadow map ..., reflection ...` (`mgeHost64/src/renderer/gpu_time.rs`). Off by default.
- `MGE_XE_LOAD_WATCH=1` (the helper; W640): the log gets the `load watch:` lines of a wait after
  a game load or a teleport (`mgeHost64/src/renderer/load_watch.rs`). `load watch: arrived at frame
  N` gives the time and the frame of each condition of ARRIVED from the wait's start (the data
  loaded, the second frame, the statics settled, the list made). From the wait's start to 20 s after ARRIVED,
  `load watch: statics at frame N` counts the subsets of distant statics that arrived in a part of
  a frame (the grass among them), and `load watch: the lamp grid of <block> at frame N` names a new
  grid of the distant lamps. The frame numbers are those of the plugin's `load watch: frame N`
  lines (its `DEVELOPERS.md`). Off by default.
- `MGE_XE_STALL_LOG=1` (d3d8.dll): a line in mgeXE.log for each scan of the vis groups with
  the time the cell worker stalled for it; without it, a line only when a scan or its waits
  take 2 ms or more.
- `NIRENDER_HOST_EXE`: not a switch of a player. d3d8.dll sets it to `numidium.exe` of the
  game folder before it loads the plugin, which starts the program it names as the helper
  (the plugin's `DEVELOPERS.md` has the other `NIRENDER_*` variables).
- `MGE_XE_STATICS_CAP_MB=<n>`: a fixed cap of the merged subsets of the distant statics, in
  place of `distant_land.statics_fallback_cap_mb`.
- `MGE_XE_GPU_BUDGET_MB=<n>`: the cap of the merged subsets and the room of the views of their
  own take n MiB as the GPU's memory budget, in place of the driver's Vulkan budget, for the
  check of a small card on a large one (W719). It does nothing without a Vulkan budget. The
  plugin's `DEVELOPERS.md` has it, with `MGE_XE_MEMORY_HINTS`.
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
