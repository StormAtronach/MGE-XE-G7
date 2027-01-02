# Numidium TOML configuration reference

Numidium stores its settings in `mgeXE.toml` at the Morrowind root. The active
schema is `schema_version = 3`. The executable components never read, migrate,
overwrite, or delete the obsolete `MGE3\MGE.ini`.

The machine-readable authority is `mge-config`: typed structures live in
`src/schema.rs`, validation in `src/validation.rs`, and the commented
defaults in `src/default.toml`. Targeted saves preserve comments and valid
values; mge-config retains unknown root tables for other components.

## Load and write rules

- Missing known keys resolve to their schema defaults without a warning.
- Unknown keys, wrong types, unknown enum spellings, out-of-range values, and
  schema-version mismatches produce warnings. Valid sibling values still load;
  invalid values use defaults, and the loader discards malformed collection
  elements individually where it can.
- Saving a parseable document writes current version numbers, removes unknown
  keys inside owned tables, and removes or defaults values reported during load.
  Saves preserve completely unknown root tables.
- Malformed UTF-8 or TOML syntax uses embedded defaults and disables TOML writes
  until a successful explicit reload. Independent `Morrowind.ini` and registry
  writes remain available.
- Saves compare an exact-byte revision and use a unique adjacent temporary file
  plus an atomic Windows move.
- The GUI refuses revision conflicts. The runtime reloads the latest valid
  document and replays only its owned non-`DONT_SAVE` scalar values.
- First-run creation never replaces a file that appeared after the process
  loaded its defaults.

## Component ownership

`mge-config` owns the persistent schema, defaults, validation,
diagnostics, parsing, and document mutation. Each executable consumes it
directly:

- `MGEXEgui.exe` uses the typed Rust API and targeted document saves.
- `numidium.exe` reads the document itself through the same crate. As the wgpu renderer
  it reads the settings of startup generation, and the distant land, water, fog, shadow,
  lighting and shader settings, when it starts. In the game, changes reach it as records of the
  stream from `d3d8.dll` (settings and shader state), not from the file.
- `d3d8.dll` calls a narrow Rust C ABI, then applies scalar values to
  the live C++ `Configuration` object through the binding table in
  `d3d8/cpp/mge/inidata.h`.

The C++ object remains the runtime authority because render code and the MWSE
API read or mutate it directly. `inidata.h` maps TOML paths to C++
storage; it is not a second schema or default table. Structured macros,
triggers, remaps, and the shader chain live in their Rust models, which render
them into the runtime's legacy buffers only at the boundary.

The DLL performs its read-only load during process initialization. It never
creates or saves a file from `DllMain`; first-run creation and later writes use
explicit save paths. The host is not a configuration service. The
wgpu renderer needs it, because it draws the picture.

## Enum spellings

| Path | Accepted values |
| --- | --- |
| `graphics.anti_aliasing` | `none`, `x2`, `x4`, `x8` |
| `graphics.vsync` | `immediate`, `one`, `two`, `three`, `four` |
| `graphics.anisotropy` | `off`, `x2`, `x4`, `x8`, `x16` |
| `render.screenshot_format` | `bmp`, `jpeg`, `dds`, `png`, `tga` |
| `render.screenshot_suffix` | `timestamp`, `ordinal`, `character_ordinal`, `character_game_time_ordinal` |
| `render.window_align_x`, `render.window_align_y` | `left`, `center`, `right` |
| `render.table_order` | `grouped`, `engine` |
| `render.tone_curve` | `mge`, `khronos_pbr_neutral`, `none`, `agx` |
| `render.pbr_green` | `roughness`, `smoothness` |
| `distant_land.per_pixel_mode` | `always`, `interiors_only` |
| `input.macros[].type` | `unused`, `console1`, `console2`, `hammer1`, `hammer2`, `unhammer`, `alternate_hammer1`, `alternate_hammer2`, `alternate_unhammer`, `press1`, `press2`, `unpress`, `begin_timer`, `end_timer`, `graphics` |
| `graphics.sky_map_filter` | `engine`, `area` |
| `runtime.renderer_backend` | `auto`, `vulkan`, `dx12` |
| `distant_land.statics_residency` | `auto`, `near`, `all` |
| `distant_land.pbr_lights` | `game`, `bright` |
| `distant_land.water.reflection_resolution` | `full`, `half` |

## Complete cutover inventory

The following inventory is deliberately expressed as old section/key to new
TOML path. An explicit name set plus a field pattern covers the repeated
weather rows, so all 30 generated bindings remain reviewable without copying
the same mapping ten times.

### Runtime and graphics

| Obsolete INI entry | TOML path |
| --- | --- |
| `[Misc] MGE Disabled` | `runtime.disabled` |
| `[Misc] Internal MWSE Disabled` | `runtime.mwse_disabled` |
| (new, no INI key) | `runtime.renderer_backend` |
| (new, no INI key) | `runtime.renderer_texture_slots` |
| (new, no INI key) | `runtime.renderer_frame_latency` |
| (new, no INI key) | `graphics.sky_map_filter` |
| `[Misc] Skip Intro Movies` | `runtime.skip_intro` |
| `[Misc] Use Menu Background Caching` | `runtime.menu_caching` |
| `[Misc] Customize 3rd Person Camera` | `runtime.custom_camera` |
| `[Misc] Initial 3rd Person Camera X` | `runtime.camera_x` |
| `[Misc] Initial 3rd Person Camera Y` | `runtime.camera_y` |
| `[Misc] Initial 3rd Person Camera Z` | `runtime.camera_z` |
| `[Misc] Crosshair Autohide` | `runtime.crosshair_autohide` |
| `[Global Graphics] Antialiasing Level` | `graphics.anti_aliasing` |
| `[Global Graphics] VWait` | `graphics.vsync` |
| `[Global Graphics] Borderless Window` | `graphics.borderless` |
| (new, no INI key) | `graphics.minimize_on_alt_tab` |
| `[Render State] Anisotropic Filtering Level` | `graphics.anisotropy` |
| `[Render State] Transparency Antialiasing` | `graphics.transparency_antialiasing` |
| `[Render State] Horizontal Screen FOV` | `render.fov` |
| `[Render State] Hardware Shader` | `render.enable_shaders` |
| `[Render State] HDR Reaction Time` | `render.hdr_reaction_time` |
| `[Render State] MGE FPS Counter` | `render.fps_counter` |
| `[Render State] MGE Messages` | `render.messages` |
| `[Render State] MGE Messages Timeout` | `render.message_timeout_ms` |
| `[Render State] Screenshot Format` | `render.screenshot_format` |
| `[Render State] Screenshot Output Directory` | `render.screenshot_directory` |
| `[Render State] Screenshot Name Prefix` | `render.screenshot_name` |
| `[Render State] Screenshot Name Suffix` | `render.screenshot_suffix` |
| `[Render State] UI Scaling` | `render.ui_scale` |
| `[Render State] Window Align X` | `render.window_align_x` |
| `[Render State] Window Align Y` | `render.window_align_y` |
| (new, no INI key) | `render.table_order` |
| (new, no INI key) | `render.tone_curve` |
| (new, no INI key) | `render.mip_budget_ms` |
| (new, no INI key) | `render.pbr_materials` |
| (new, no INI key) | `render.pbr_green` |
| (new, no INI key) | `render.soft_particles` |
| (new, no INI key) | `render.bloom_ignores_weather` |

`render.pbr_materials` (default `false`) lights the textures that have PBR maps with them, on the
wgpu renderer. `render.pbr_green` (default `roughness`) is the layout of the installed set.
[PBR texture sets](../pbr-texture-sets.md) says how to install one. Read when the game starts.

`render.soft_particles` (default `true`) fades the particles of the wgpu renderer where they come
near a solid surface, so that smoke, steam, fire and magic show no straight edge at the ground, a
wall or a person. The length of the fade is a part of the size of each particle. The live tunable
`lights.particles.soft` changes it in play: 0 is off, 1 is the half size of the particle. It starts
at 0.7, or at 0 with the setting `false`. The particles of the first person view, of a mirror and of
a picture in the interface do not fade, nor do rain, snow and effects that are not particle systems.
Read by numidium.exe when it starts.

`render.bloom_ignores_weather` (default `true`) keeps rain, snow and the ash and blight storms out of
the bloom. With `false` they glow as lamps and flames do. It works on each post shader that reads
`glowframe`, such as Bloom, and on the debug view `glow`. The in-game menu and MGEXEgui set it, and
the game uses a change from the next frame.

`render.table_order` (default `grouped`) is the order of the wgpu renderer's draws that the
engine does not sort. Both values are the engine's order. `grouped` draws together the draws
whose order cannot show, so that fewer calls draw them; `engine` draws each at its place, with
no group. A value that is not known reads as `grouped`, with a warning. Read by numidium.exe
when it starts; a replay reads the `mgeXE.toml` beside numidium.exe, as for the samples and
the anisotropy. For a test, `MGE_XE_TABLE_ORDER` overrides it. The helper's log names the
order in use (`table order:`) and its source (`table order from:`).

`render.tone_curve` (default `mge`) is the tone curve of the wgpu renderer. The in-game menu sets it
too, from the next frame. A change to or from `mge` makes the shaders of the world again, so the
picture can stop for a moment.

`mge` is the curve of MGE XE: 0 stays 0, 1 becomes 0.84, and 2.2 and more become 1. It acts on
the draws that the light for each pixel shades: statics, actors, the first person view and the
near terrain. It does not act on the distant land, the sky, the particles with the engine's
light, the water's own colour or the interface, which have no curve. The curve comes before the
frame cuts each colour at 1.

The other three values are global modes. The scene keeps its light above 1, and one tone step
at the end of the frame, before the post shaders, tones the whole picture. The step takes the
colour to linear values (the power 2.2), applies the curve, and goes back (the power 1 / 2.2).
The interface draws after the step and has no curve. A post shader reads the scene before the
step as `hdrframe`.

- `khronos_pbr_neutral`: Khronos PBR Neutral (the Khronos Group's ToneMapping repository,
  Apache-2.0). A colour whose largest linear value is below 0.8 only loses at most 0.04
  (linear) from each value; a brighter colour is compressed toward 1.
- `none`: no curve. The colour is cut at 0 and 1.
- `agx`: AgX, the tone mapper of Blender with Rec. 2020 primaries, in the analytic form of
  three.js (MIT) and Filament (Apache-2.0). It compresses the whole range: a linear value of 1
  gives about 0.78 after the step, and the brightest light gives about 0.98. Very bright
  colours fade toward white.

A value that is not known reads as `mge`, with a warning. Read by numidium.exe when it starts;
a change of the in-game menu reaches it at once.

`render.mip_budget_ms` (default `0.5`, the range `0.1` to `4.0`, or `0`): the GPU time in milliseconds
that each frame can use to make the mip levels of textures that have only one level. A higher value
makes the levels of a new area sooner and costs more GPU time in the frames after a load. `0` uses a
fixed amount of work in each frame instead of a time. Read by numidium.exe when it starts; a time
outside the range reads as the default, `0.5`, with a warning. For a test, `MGE_XE_MADE_LEVELS_MS` overrides it.

### Distant land

| Obsolete `[Distant Land]` key | TOML path |
| --- | --- |
| `Distant Land` | `distant_land.enabled` |
| `Automatic Distant Land Rebuild` | `distant_land.automatic_rebuild` |
| `Distant Statics` | `distant_land.statics` |
| `Use Distant Water Without Distant Land` | `distant_land.water_without_land` |
| `Render Grass` | `distant_land.render_grass` |
| `Draw Distance` | `distant_land.draw_distance` |
| `Near Statics End` | `distant_land.near_static_end` |
| `Far Statics End` | `distant_land.far_static_end` |
| `Very Far Statics End` | `distant_land.very_far_static_end` |
| `Far Static Min Size` | `distant_land.far_static_min_size` |
| `Very Far Static Min Size` | `distant_land.very_far_static_min_size` |
| `Water Reflects Land` | `distant_land.water.reflect_land` |
| `Water Reflects Near Statics` | `distant_land.water.reflect_near_statics` |
| `Water Reflects Interiors` | `distant_land.water.reflect_interiors` |
| `Enable Sky Reflections` | `distant_land.water.reflect_sky` |
| `Dynamic Ripples` | `distant_land.water.dynamic_ripples` |
| `Blur Water Reflections` | `distant_land.water.blur_reflections` |
| `Water Wave Height` | `distant_land.water.wave_height` |
| `Water Caustics Intensity` | `distant_land.water.caustics_intensity` |
| `Use Exponential Fog` | `distant_land.fog.exponential` |
| `Use Atmosphere Scattering` | `distant_land.fog.atmosphere_scattering` |
| `Above Water Fog Start` | `distant_land.fog.above_water_start` |
| `Above Water Fog End` | `distant_land.fog.above_water_end` |
| `Below Water Fog Start` | `distant_land.fog.below_water_start` |
| `Below Water Fog End` | `distant_land.fog.below_water_end` |
| `Interior Fog Start` | `distant_land.fog.interior_start` |
| `Interior Fog End` | `distant_land.fog.interior_end` |
| `Sun Shadows` | `distant_land.shadows.enabled` |
| `Sun Shadow Map Resolution` | `distant_land.shadows.map_resolution` |
| `Per Pixel Shader` | `distant_land.per_pixel_lighting` |
| `Per Pixel Shader Flags` | `distant_land.per_pixel_mode` |
| (new, no INI key) | `distant_land.expanded_light_limit` |
| (new, no INI key) | `distant_land.per_pixel_light_fade` (default `true`) |
| (new, no INI key) | `distant_land.per_pixel_light_fade_radius` (default `1.75`, the radius multiplier of OpenMW) |
| (new, no INI key) | `distant_land.wait_on_load` (default `true`) |
| (new, no INI key) | `distant_land.land_blend` (default `false`) |
| (new, no INI key) | `views.full_tier_max` (default `1`, range 0 to 8: how many views of a frame get the parts of Numidium that a mod asks for with `mge.camera.setViewOptions`; 0 refuses every request; only the wgpu renderer reads it) |

`src/default.toml` describes each of these new keys.

These keys have no obsolete INI predecessor and no C++ binding: only the wgpu renderer
reads them.

The three keys `distant_land.grass.soft_end`, `distant_land.grass.vertex_color_sway` and
`distant_land.grass.wrap_lighting` are gone: the looks of the grass of Remiros'
Groundcover are the core mod `XE Mod Grass.wgsl` of the pack
`ports/Remiros Groundcover - wgpu shaders` (docs/core-mods.md). A file that still has them
loads, and they are ignored; the GUI's "clear unknown entries" removes them.

- `graphics.minimize_on_alt_tab` (default `true`): a fullscreen or borderless game goes to the
  taskbar when another program becomes active. When it is off, the game stays visible behind the
  other program. A window with a frame never minimizes by itself. The game reads this setting at
  its start.

- `graphics.sky_map_filter` (default `"area"`): how the wgpu renderer reads the sky's maps
  that the game gives a bilinear filter with no filter between levels: the maps of the
  moons, their shadow shapes and the sun's glare. `"engine"` reads level 0, as the engine
  does: sharp, but a large texture drawn small, such as a 2048 moon, changes at each small
  move of the camera. `"area"` gives each pixel the mean of the texels under it, from a level
  that is still sharper than the pixel: steady. The stars and the clouds come
  from NIF files whose maps filter between levels already, and they do not change. The draws
  of the sky are known by the object of the draw (the weather's sky nodes), not by the
  texture's name. Read by numidium.exe when it starts, and by a replay from the mgeXE.toml of
  its `--config-root`.

- `runtime.renderer_frame_latency` (default `2`, the range `1` to `3`): the frames of the wgpu
  renderer that may wait for the graphics card before the window shows them. With `1` the
  mouse has the least lag when the graphics card is the slow part (the mouse is read when the
  game's frame starts, so each frame that waits adds a frame of lag), but the renderer and the
  card take turns: in a test with an RTX 5070 the frame rate fell by a third (237.7 against
  343.4 frames a second in Balmora). `2` keeps both busy. Read by numidium.exe when it starts. The F10 panel
  shows how long the renderer waits for a picture of the window: a long wait means the card
  is behind. For a test, `MGE_XE_FRAME_LATENCY` overrides it.

- `graphics.vsync` on the wgpu renderer: with `immediate` (the default) the window shows a
  frame when the game gives one, and the frame rate is not capped (the present mode
  `AutoNoVsync`: immediate, mailbox or FIFO, the first that the graphics card has). With
  `one`, `two`, `three` or `four` the window waits for the next refresh of the screen (the
  present mode `Fifo`), so the frame rate is capped at the refresh rate; the wgpu renderer has
  no interval of 2 or more refreshes, so the four values are the same. Read by numidium.exe
  when it starts; the in-game menu of Numidium does not change it. For a test, `MGE_XE_PRESENT`
  (`immediate`, `mailbox`, `fifo`, `auto`) sets the present mode over the key;
  nirender-host.log names the present mode in use.

- `runtime.renderer_texture_slots` (default `0`): the room for the textures of a frame of
  the wgpu renderer (its texture arrays). `0` lets the renderer choose: the room of the
  graphics card, at most 16320. A number from 256 to 1048576 is the most slots (at most the
  card's room); another value counts as `0`. The textures of the objects the renderer keeps
  and the textures of the frame's other draws share the room; 256 slots stay for the latter.
  A slot is freed when no object uses its texture, and free slots at the end of the room
  go. A texture past a full room draws white, and `nirender-host.log` says so. The
  environment variable `MGE_XE_ARRAY_CAP` overrides it, for tests. Read when numidium.exe
  starts.
- `distant_land.per_pixel_original_lights` (default `false`): the wgpu renderer lights each
  pixel with each light of the game in its own colour and with its whole falloff. `true`
  decodes the lights as MGE XE on Direct3D 9 does.
- `distant_land.pbr_lights` (default `"game"`): the light of the PBR path of the wgpu
  renderer. The key acts only with `render.pbr_materials`. `"game"` lights
  each PBR draw with the strength and the falloff of the game. `"bright"` lights it as
  OpenMW's PBR shaders do: the lights and the sun 2.4 times as strong, a falloff of
  1 / ((d^2 + 16) * linear^2), half the specular light on a surface that is not metal, and
  the diffuse and the specular light divided by pi. A light with no linear part of its
  falloff keeps the falloff of the game. Read when numidium.exe starts. With PBR materials, a
  shadow removes the sun's light; the shadow colour of a shadow shader mod acts only on draws
  without PBR maps.
- `distant_land.per_pixel_particles` (default `false`): how the wgpu renderer lights the
  particle systems of the game where `per_pixel_lighting` acts.
  - `false` follows the rules of the original engine. A lit particle takes its lights at its
    four corners, and its colour there is kept between 0 and 1. So is the result of each
    texture stage, and there is no tone curve. A particle that takes no light has the same
    limit of its stages and no tone curve. A lit particle takes only the lights that the game
    gives its draw: none of the world's other lights, and without `per_pixel_light_fade`. The
    particle systems of the sky do not change.
  - `true` lights each pixel of a particle as Numidium does, with the tone curve. This can make
    fire brighter, but a light very close to a particle can leave a hard edge across it and a
    white centre.

  A file without the key reads `false`. The live tunable `lights.particles` (1 each pixel, 0
  the rules of the original engine) starts from this key and changes it in play. The debug
  view of the lights shows the normal colour of a particle with the engine's rules.
- `distant_land.clustered_lights` (default `false`): a pixel takes its lights from the
  clusters of the view (tiles of the picture by slices of depth), with the mask of the
  lights of its draw. The picture is the same either way; `false` lights each pixel from
  the list of its draw. The environment variable `MGE_XE_CLUSTERS` (`0` or `1`) overrides
  it, for tests.
- `distant_land.land_blend` (default `false`): the wgpu renderer blends 4 land textures for
  each pixel of the distant land: the texture of the pixel's own square of 512 units and of
  the 3 squares toward the pixel, with soft edges (the blend of the prototype
  grass_expirements), added in linear light. `false` draws the land's own texture and one neighbour, as the
  original engine does. A file without the key reads `false`. Read by numidium.exe when it
  starts. For tests, the environment variable `MGE_XE_LAND_BLEND` (`0` or `1`) overrides it,
  and `MGE_XE_LAND_BLEND_LINEAR=0` adds the values of the scene, not linear light.
- `distant_land.water.blur_contact_hardening` (default `true`): with
  `distant_land.water.blur_reflections`, a reflection is sharp where the thing meets the
  water and its blur grows with distance from the water. `false` gives the even blur of
  Direct3D 9.
- `distant_land.water.reflection_resolution` (default `"full"`): the size of the reflection
  in the water. `"full"` is 1024 x 1024 pixels, as on Direct3D 9, and `"half"` is
  512 x 512. A smaller reflection is softer. A change acts at the next start
  of the game. A file without the key reads `"full"`. A build that does not know the key
  removes it when it saves the file. The last level of the reflection for
  `blur_contact_hardening` is in `water.projection.w` of `XE Mod Water.wgsl`. With an edited
  file that has the fixed level 5.0 in its place, `"half"` reads its last level at most.

No drawing code reads the keys of `distant_land.horizon`. The file can still have them, and the
old Lua calls still give their values.

`distant_land.statics_fallback_cap_mb` has no obsolete INI predecessor, and only the wgpu
renderer reads it. The wgpu renderer keeps the merged distant statics on the GPU under a
limit: what the memory budget of the GPU leaves after the memory in use and a margin (as
MGE XE on Direct3D 9 does with the DXVK of the fork), lowered when other programs take
memory. It reads the budget from `VK_EXT_memory_budget` on Vulkan (also under Wine and
Proton) and from Windows on Direct3D 12. Without a budget, for example a Vulkan driver
without the extension, this setting is the limit in
megabytes: `1024` by default, the range `0` to `65536`, and `0` is no limit. When the limit
is full, a merged static farther from the camera goes from the GPU for a nearer one, and a
far one can show late.

`distant_land.statics_residency` and `distant_land.statics_resident_mb` have no obsolete INI
predecessor, and only the wgpu renderer reads them. They say which merged distant statics
stay on the GPU under that limit:

- `"auto"` (the default): a merged static comes to the GPU when the camera is within the
  draw distance and a margin of two cells (the renderer parameter `statics.margin`), and
  stays. When the merged statics pass the high mark
  (`statics_resident_mb`), the ones the camera wanted least recently go, down to 85 % of the
  mark; a static wanted in the last minute or near the camera stays. A return to a place
  seen before finds its statics there.
- `"near"`: a merged static goes when the camera is farther than the draw distance, the
  margin and one more cell. It
  uses the least memory and loads the most.
- `"all"`: all merged statics of the world space go to the GPU at the start, when they fit
  under the high mark; else as `"auto"`.

`statics_resident_mb` is the high mark in megabytes: `0` (the default) is half of the limit
above as it is at the start of the session, the range `0` to `65536`. The mark never goes over
the limit as it is now: when other programs take memory, the limit and then the mark go down.
The limit moves only for a change of more than 64 MB or 1 % of the budget, whichever is
larger. An interior cell with distant statics is a world space of its
own: the statics of another world space count as the farthest, so a visit to an interior
takes none off the GPU unless the high mark is passed.

`distant_land.water.volume_reflection_cells` has no obsolete INI predecessor. It is how far
from the camera, in cells, a water volume among the distant statics reflects what is on screen;
farther away it reflects the sky only. A water volume that the game draws itself, near the
camera, reflects what is on screen for every value but `0`. The default is `8.0`, the range
`0` to `64`, and `0` turns the screen reflection of all water volumes off, near ones too:
they reflect the sky only.

Three settings put light on water volumes. They have no obsolete INI predecessor. Each is
`true` by default. The water shading has no code for one that is off, so an option that is
off costs nothing. A change in the in-game menu takes effect in the next frame.

- `distant_land.water.volume_shadows`: the shadows of distant land fall on the surface. In a
  shadow the water has no glint of the sun and its depth is a little darker. It needs
  `distant_land.shadows.enabled` and a cell with weather.
- `distant_land.water.volume_point_lights`: the lamps and fires of the game glint in the
  surface of a water volume near the player, in the hue of the light. A surface takes up to
  four lights, those that the game lights its mesh with, and the glint falls off with
  distance as the light of the game does: a lamp must be near the water to show.
- `distant_land.water.volume_caustics`: the light pattern of ripples on what is under the
  surface, with the strength of `distant_land.water.caustics_intensity`, in a cell with
  weather, on surfaces that face up. As for the water of the cell, the pattern fades with
  the distance of the camera.

Three settings choose what casts sun shadows. They have no obsolete INI predecessor. Each is
`true` by default. The in-game menu sets them. A change in the in-game menu takes effect
in the next frame. When all three are `false`, the renderer makes no sun shadow map, as with
`distant_land.shadows.enabled = false`.

- `distant_land.shadows.cast_characters`: the characters and the loose objects cast shadows.
- `distant_land.shadows.cast_objects`: the other objects of the game and the distant statics
  cast shadows.
- `distant_land.shadows.cast_terrain`: the distant terrain casts shadows. Its meshes cover the
  loaded cells too; the game's own land shapes do not cast.

`distant_land.shadows.actor_distance` (4000 by default, 0 to 8192 game units) is how far from the
camera the characters and the loose objects cast. Characters out of the view stay animated in it
while their shadow can be in the view. Less is faster. At 0 they cast no sun shadow. It has no
obsolete INI predecessor; only the wgpu renderer reads it, and the in-game menu changes it at once.

`distant_land.grass.distance` (default 3, from 1 to 4) is how far the grass goes, in view ranges of
the game. The view range is the game's own Render Distance setting, at most 7168 units. 1 ends the
grass with the near cells. Past them the grass gets sparser with the distance, and it never goes past
the draw distance. It has no obsolete INI predecessor, and the in-game menu changes it at once.

`distant_land.grass.clearance` (default 64, from 0 to 512 game units) is how far the grass goes away around an
object that a mod adds, for example a tent of Ashfall. The ground under the object is bare. Around it the tufts get
larger and denser, in a band of uneven width with this mean. With 0 there is no band, and only the tufts that would
reach into the object get smaller or go. The object's mod must use `clearGrass` with a bounding box. It
can also give an object a distance of its own, which this setting does not change. The setting
has no obsolete INI predecessor, and the in-game menu changes it at once.

`distant_land.grass.clearance_variation` (default 0.5, from 0 to 1) is how much that distance changes from place to
place, so that the edge looks like worn ground. At 0 it is the same everywhere. At 1 it is between nothing and two
times `clearance`. The object's mod can give it a value of its own here too. It has no obsolete INI predecessor, and
the in-game menu changes it at once.

`distant_land.grass.interior_wind` has no obsolete INI predecessor either. It
is the constant wind applied to grass placed in interior cells, which have no
weather to drive the per-weather wind factors. It uses the same units as those
factors and is clamped to `0.0..1.0`; `0.0` leaves interior grass with only the
shader's faint idle shimmer. It reaches only cells without weather: an
interior flagged to behave like an exterior, such as a Mournhold district, has
weather and keeps the per-weather wind factors, sun shadows and fog like any
exterior cell. The in-game menu sets it, on the page with the weathers. Interior grass comes from the generator's
`grass_plugins` list, whose interior placements are baked into `usage.data`
like exterior ones.

### Weather and lighting patterns

For each weather name in `clear`, `cloudy`, `foggy`, `overcast`, `rain`,
`thunderstorm`, `ashstorm`, `blight`, `snow`, and `blizzard`:

| Obsolete entry pattern | TOML path pattern |
| --- | --- |
| `[Distant Land Weather] <Weather> Wind Ratio` | `distant_land.weather.<weather>.wind` |
| `[Distant Land Weather] <Weather> Fog Ratio` | `distant_land.weather.<weather>.fog_ratio` |
| `[Distant Land Weather] <Weather> Fog Offset` | `distant_land.weather.<weather>.fog_offset` |
| `[Per Pixel Lighting] <Weather> Sun Brightness` | none: removed |
| `[Per Pixel Lighting] <Weather> Ambient Brightness` | none: removed |

The `[lighting.weather.<weather>]` tables held the per-pixel sun and ambient multipliers of each
weather. They are removed: the sun and ambient colours of each weather (Morrowind.ini, or
`tes3weather` from a mod) set the light. A file that still has the `lighting` table loads with
the warning "retired, removed at the next save", and the next save writes the file without it.

### Structured and GUI-owned data

`gui.save_on_exit` (default `false`) has no INI key. With `true`, `MGEXEgui.exe` saves the changes
when its window closes and asks nothing.

| Obsolete INI representation | TOML representation |
| --- | --- |
| Bare `[Shader Chain]` lines | `shaders.chain = ["Shader A", "Shader B"]` |
| `[Macros] M<index>=...` plus `[MacrosDesc]` | `[[input.macros]]` with `index`, `type`, and type-specific fields |
| `[InputTriggers] T<index>=...` | `[[input.triggers]]` with `index`, `active`, `interval_ms`, and `keys` |
| `[InputRemap] R<source>=<target>` | `[input.remap]` |
| `[Render State] Match FOV To Aspect Ratio` | `gui.match_fov_to_aspect_ratio` |
| `[Distant Land] Auto Distances` | `gui.auto_distances` |
| `[Distant Land] Auto Distances Choice` | `gui.auto_distance_mode` |
| `[Distant Land] Exponential Distance Multiplier` | `gui.exponential_distance_multiplier` |
| `[Main] GUI Language` + `[Main] Language Autodetection` | `gui.language = "auto"` or an embedded locale code; see [GUI localization](../gui/localization.md) |

Trigger intervals are milliseconds in both TOML and the runtime. This removes
the old GUI/runtime factor-of-1000 mismatch.

## Runtime ownership

The following bound values retain the legacy `DONT_SAVE` policy because the GUI,
registry, or structured Rust model owns them:

- startup gates: `runtime.disabled` and `runtime.mwse_disabled`;
- graphics/display selection fields;
- screenshot format/path/name/suffix;
- `distant_land.water_without_land`;
- shader chain and all structured input collections.

`d3d8/crates/config-contract-test` exports the real C++ binding table and verifies all
rows against the Rust schema on the i686 target, including uniqueness,
storage widths, buffer capacities, `DONT_SAVE`, and default values.

## `Morrowind.ini`

`Morrowind.ini` remains game-owned and is not part of this TOML schema.
`MGEXEgui/src/morrowind_profile.rs` uses `GetPrivateProfileStringA` and
`WritePrivateProfileStringA` against the engine's exact
`.\\Morrowind.ini` path for the following scalar entries:

- `[General]`: `Max FPS`, `Screen Shot Enable`, `DontThreadLoad`,
  `AllowYesToAll`, `High Detail Shadows`, `Show FPS`, `Disable Audio`,
  `Subtitles`, and `ShowHitFader`.
- `[LightAttenuation]`: `UseConstant`, `ConstantValue`, `UseLinear`,
  `LinearValue`, `UseQuadratic`, and `QuadraticValue`.

`DontThreadLoad` remains the inverse of the GUI's thread-loading option. Reads
honor attenuation enable defaults false/true/false; saves intentionally preserve
the established behavior of enabling all three attenuation terms.
