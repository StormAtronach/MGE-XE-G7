# Core mods on the wgpu renderer (WGSL hook files)

With the old Direct3D 9 renderer, a core mod was a file
`Data Files/shaders/core-mods/XE Mod <name>.fx` that replaced the core shader file of that
name, whole. Below, "Direct3D 9" means this old renderer. The wgpu renderer does not read `.fx`
files. It reads `XE Mod <name>.wgsl` files from the same folder. Such a file replaces named
functions of the renderer's shaders (the hooks). The renderer keeps everything else: the
passes, the bindings, the entry points and the code around the hooks.

This page describes interface 2 (`mge-xe-core 2`). The source is
`mgeHost64/src/renderer/core_mods.rs`. Interface 2 has the shadow hooks, the water hooks, the
clouds hook, the particle hook, the grass hooks, the caustics hooks and the lighting hooks.
Interface 2 changed
only the shadow hooks: a file of interface 1 for the other hooks still loads.
[shader-mod-reference.md](shader-mod-reference.md) lists the hooks and what they can call in
short form.

## The rules of a file

- **The folder and the name.** `Data Files/shaders/core-mods/XE Mod <name>.wgsl`, with the
  same name as the `.fx` file of Direct3D 9. A mod can also have the `.fx` file beside it, for
  an older MGE XE on Direct3D 9. This Numidium does not read the `.fx`.
- **The header.** The file starts with the line `//! interface: mge-xe-core 2`. A file with
  `mge-xe-core 1` also loads, except an `XE Mod Shadow.wgsl` (see the shadow hooks). A file
  without this line, or with another number, is not used. All the `//!` lines of a file come
  first. Blank lines before and between them are allowed. A `//!` line after the first line
  that is not a `//!` line or blank drops the file, and the log names that line. A `//`
  comment counts as such a line: `//! interface`, then `// a note`, then `//! values` drops
  the file. A UTF-8 byte order
  mark at the start of a file is removed before the file is read.
- **Hooks only.** A file holds only:
  - hook functions, with the exact signature of the interface;
  - functions, constants and structs of its own, whose names start with `mod_`.

  A file has no binding, no entry point, no override and no variable outside a function.
- **The library.** A hook may call the library functions of its file (see below). Every
  shader that calls the hook (each "home" of the hook) gives these functions in the same form.
  So one hook text works in every home.
- **A file you leave out.** A hook that your file does not define keeps the built-in version.
  A file can define one hook and leave the others.
- **One file fails alone.** When a file breaks a rule, or makes one of its homes fail the
  device's shader check, the renderer drops that file only. Its hooks take the built-in
  versions, and the log names the file and the reason. Exception: `XE Mod Shadow` and
  `XE Mod Shadow Data` are dropped together, so the code of one mod never runs with the values
  of another.
- **The files are read when the renderer's helper starts,** and again at each call of
  `mge.reloadDistantLand()` (for example from the MWSE console). To try a change, save the
  file and make the call: the world, the grass and the water take the new hooks within two
  frames, and the log writes `core mods: read again (mge.reloadDistantLand)` and the lines of
  the start. A file that fails is dropped alone, as at the start. A replay does not read the
  files again.

## The log

At its start the renderer writes one line for each event:

- `core mods: XE Mod Shadow.wgsl (shadow_filter) (interface mge-xe-core 2)`: the
  files in use, with the hooks that each file defines; a values file shows its values line, as
  in `XE Mod Shadow Data.wgsl (shade = 0.5)`;
- `core mods: none used (Data Files/shaders/core-mods, interface mge-xe-core 2)`: no file is
  in use;
- `core mod: XE Mod <name>.wgsl: <reason>; the built-in shadow is used`: a shadow file that
  is dropped, and why (the shader check's error text, or the rule it breaks). When both shadow
  files are installed, the line ends with `; XE Mod <other>.wgsl is dropped with it`;
- `core mod: XE Mod Water.wgsl: <reason>; the built-in water is used`: the water file is
  dropped, and why;
- `core mod: XE Mod Water.wgsl: the plane of the water takes its hooks; the dry spaces keep the
  built-in water`: the water file is in use;
- `core mod: XE Mod Water.wgsl: the standard look of the water volumes takes its water_normal`,
  and the same for `XE Mod Caustics.wgsl` with `caustics_factor`: the file also acts in the water
  volumes (see "Sea mods in the water volumes"). When the line is `the water volumes keep the
  built-in ripples: <reason>` (or `the built-in caustics`), the file acts in the sea only;
- `core mod: XE Mod Water.wgsl: the debug view water shows the terms of the built-in colour on
  the surface of the file`: the water file defines `water_color` or `underwater_color` (see
  "The water debug views");
- `core mod: XE Mod Sky.wgsl: the clouds take its clouds_color where the sky of Numidium is drawn
  (distant land with the scattering, in a place like an exterior)`: the sky file is in use;
- `core mod: XE Mod Sky.wgsl: <reason>; the clouds stay as the game draws them`: the sky file
  is dropped, and why. A sky file without `clouds_color` is listed as `(no hook)` and changes
  nothing;
- `core mod: XE Mod Particles.wgsl: <reason>; the particles stay as the game draws them`: the
  particle file is dropped, and why. A particle file without `particle_color` is listed as
  `(no hook)` and changes nothing;
- `core mod: XE Mod Grass.wgsl: <reason>; the built-in grass is used`: the grass file is
  dropped, and why;
- `core mod: XE Mod Caustics.wgsl: the pass of the sea caustics takes its hooks`: the caustics file is in use;
- `core mod: XE Mod Caustics.wgsl: <reason>; the built-in caustics are used`: the caustics file
  is dropped, and why. A caustics file without a hook is listed as `(no hook)` and changes
  nothing;
- `core mod: XE Mod Lighting.wgsl: <reason>; the built-in lighting is used`: the lighting file
  is dropped, and why;
- `core mod: XE Mod <name>.fx is for Direct3D 9; the wgpu renderer reads XE Mod <name>.wgsl,
  and there is none`: a Direct3D 9 core mod with no `.wgsl` file beside it (Shadow, Shadow
  Data, Water, Caustics, Grass, Sky);
- `core mod: XE Mod <name>.<fx or wgsl> is not read; on wgpu, the core file shaders/core/XE Mod
  <name>.wgsl draws this part`: a core mod file of a part that a core file draws on wgpu (Water
  Standard, Water Volume, Landscape, Statics). No core mod replaces these parts: edit the core
  file;
- `core mods: off (MGE_XE_CORE_MODS=0)`: the switch is set;
- `core mods: read <path>`: a core mod file was read from that place;
- `core mods: only the folder <folder> (MGE_XE_CORE_MODS_DIR)`, or `core mods:
  MGE_XE_CORE_MODS_DIR=<folder> is not a folder: no core mod is read`: see "Read the core mods
  from one folder";
- `core mod: <files>: the water volumes failed with it on the device (<error>); they keep the
  built-in water`: the same fault in the water volumes;
- `core mod: <file>: the <home> failed with it on the device (<error>); the built-in hooks are
  used`: the file passed the check at the start, but a shader of the home failed in the back end
  or the driver. The file is dropped for the rest of the session: the homes built after it take
  the built-in hooks, and the world shader takes a new text at the next frame. `<home>` is the
  world shader, the grass, the water plane, the water volume, the caustics, the distant land or the
  distant statics. The particle
  file's home is the world shader, the grass file's the grass, the caustics file's the caustics. The grass takes the shadow file and the grass
  file: after a fault it builds again without each of the two alone, then without both, and
  only the files of the build that holds are dropped;
- `core mod: <file>: a start before ended in the build of the <home> with it; it is not used
  until it changes`: the helper ended while it built that home with the file (a lost device or
  a crash in the driver). The file is not used until its text changes. The debug overlay shows
  this line and the one above;
- `core mods: the world shader's pipeline failed with the built-in text too (<error>); no core
  mod is dropped`: a pipeline of the world shader failed, and the same pipeline also fails with
  the world shader's text without any core mod. The fault is not a core mod's: no file is
  dropped, and the failed pipeline is kept as it is. For the rest of that session, a later fault
  of the world shader is kept too and drops no file.

A fault that ends the helper in a home's first build leaves a marker file in
`%LOCALAPPDATA%\MGE XE` (`core-mod-build-<home>.txt`): it names the files of that build, and
the next start reads it. The marker is up only during that first build. A game that closes
while it loads leaves no marker.

How long a file stays dropped:

- A file that ended the helper in a home's first build is not used until its text changes,
  over any number of starts.
- A file dropped for an error of the device (the lines "the <home> failed with it on the
  device") is dropped for that session only. The next start uses it again.

In the world shader, a fault can come at a later pipeline than the first one: in that frame,
the draws whose pipelines held keep the file's hooks, and the draws of the failed pipeline are
skipped. Before the next frame, the renderer builds the failed pipeline one time with the text
without any core mod. When that build fails too, nothing is dropped. Else the world shader
tries the text without each file in turn, then without all of them. A text holds only when the
first world pipeline and the failed one build with it.

A limit: the device can give an internal error that is no fault of a file and that does not
come again (for example, the driver runs out of a resource one time). When the build without
any core mod then passes, a file is dropped that is not at fault. That costs the file for one
session; the next start uses it again.

## Turn the core mods off

Set the environment variable `MGE_XE_CORE_MODS=0` to start with the built-in hooks only. No
file is read. The renderer's own test gate sets it, so its accepted pictures do not depend on
the installed mods.

## Read the core mods from one folder

Set `MGE_XE_CORE_MODS_DIR=<folder>` to read the core mods only from that folder, by their file
names (`XE Mod Shadow.wgsl` and the others). The game folder and the mods of Mod Organizer are
not searched. A path that is not a folder reads no core mod; the log says so. With
`MGE_XE_CORE_MODS=0` no file is read, with or without the folder. The build markers stay in
their own folder and are never written into this one. The test gate reads its hook fixtures
this way.

## The contract

- An addition to the library, or a new hook, keeps the interface number. A file that does not define
  a new hook keeps its built-in. The additions so far: the hook `water_vertex`, the struct
  `WaterVertex`, and the water library functions `wave_level_at`, `water_level`,
  `water_near_fog` and `water_dynamic_waves`; the caustics hooks with the struct
  `CausticsPixel` and their library; the file `XE Mod Lighting.wgsl` with its three
  hooks, the struct `MaterialPixel` and their library.
- A change to a hook's signature, a change to an interface struct, or the removal of a library
  function raises the interface number.
- When the number goes up, a file of the older number stops working where its hooks
  changed. Its log line says so, and its hooks take the built-ins. Interface 2 changed
  the shadow hooks and the shadow library: the depth map with a compare replaced the
  exponential shadow map. A Shadow file of interface 1 stops working; the other files of
  interface 1 keep working.

## The shadow hooks: `XE Mod Shadow.wgsl`

The homes of the shadow hooks: the draws of the game (the world shader), the grass, and the
surfaces of the water volumes.

The shadow map is a depth map with four cascades, one array layer for each. Each layer has 16
bits of depth. A shader reads it through a comparison sampler with a bilinear filter. A
pixel takes the cascade of its distance along the view axis; over the last part `shadow_band()` of a cascade's
slice it blends with the next cascade, and the last cascade fades out to the draw distance. Each
home gets this choice from the renderer (the part `cascades` of `shaders/core/XE Mod
Shadow.wgsl`, not a hook). Before the call of the hook, the renderer moves the point along its
normal by `shadow_normal_offset()` texels of the cascade, more where the surface faces away from
the sun, and moves its depth toward the sun by `shadow_receiver_bias()`. Then it calls
`shadow_filter`.

The draws of the game and the grass also take the temporal history of the shadow (the setting
`shadow.temporal`, on at the start): in the post stage of each frame the renderer makes the
shadow again on the world's depth with a Vogel disk of 8 taps that turns with each frame, and
keeps it over the frames (`shadow_temporal.rs`). The next frame reads it at the place where each
point was, and takes it within `shadow.temporal_clamp` of the point's own shadow from
`shadow_filter` (`shadow_history`). So the hook's look stays, and the edges of the shadows
glide when the sun turns in place of pulsing. The renderer's own pass does not call
`shadow_filter`. The surfaces of the water volumes keep their own shadow.

The draws of the game also have the receiver plane (the setting `shadow.receiver_plane`). The
renderer finds the slope of the receiver's depth over the map from the change of the point
between pixels. Their `shadow_map_compare` then compares each tap at the depth of the receiver's
surface at the tap. The renderer also moves the depth toward the sun by that slope over one
texel on each axis. A copy of the built-in `shadow_filter` gets this without a change. The
grass and the surfaces of the water volumes have no receiver plane.

| Hook | Signature | What it gives | Direct3D 9 function |
| --- | --- | --- | --- |
| `shadow_filter` | `fn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32` | The shadow amount, 0 (lit) to 1 (in shadow), of a receiver at `uv` of the cascade (0 to 1) with the depth `depth` (0 at the sun side of the cascade, 1 at its far end). The renderer scales it by the sun's light, and the blend and the fade of the cascades act on it. | the filter of `shadowESM` |

The built-in `shadow_filter` is percentage-closer filtering: a tent filter of 5 x 5 texels,
made from 9 bilinear compares. With `shadow_kernel()` 3 it is a tent of 3 x 3 texels from 4
compares, and with 1 it makes one compare. Its helpers are
`mod_tent_cdf` and `mod_tent_taps`, so a copy of the built-in is a valid file.

The library of the shadow hooks:

| Function | What it gives |
| --- | --- |
| `shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32` | One compare of the map with a bilinear filter of 2 x 2 texels: 1 where `depth` is at or before the depth in the map (lit), 0 behind it. `cascade` is 0 to 3; `uv` is 0 to 1 over the cascade. |
| `shadow_texel() -> f32` | 1 over the resolution of a cascade. |
| `shadow_kernel() -> f32` | The setting `shadow.kernel`: 5 or 3 for the tent of that width in texels, 1 for one compare. |
| `shadow_normal_offset() -> f32` | The setting `shadow.normal_offset`, in texels of the cascade. |
| `shadow_receiver_bias() -> f32` | The setting `shadow.bias`, divided by 16384 world units. |
| `shadow_texel_size(cascade: u32) -> f32` | The size of a texel of the cascade, in world units. |
| `shadow_depth_range(cascade: u32) -> f32` | The cascade's depth range / 16384. |
| `shadow_slice_end(cascade: u32) -> f32` | The far end of the cascade's slice along the view axis, in world units. |
| `shadow_band() -> f32` | The setting `shadow.blend`: the last part of each slice, where a pixel blends its cascade with the next one. |
| `shadow_place(cascade: u32, p: vec4f) -> vec3f` | The home's point `p` in the cascade: x and y -1 to 1 over the cascade, the depth 0 to 1 over its range. |
| `shadow_history(p: vec4f, own: f32) -> f32` | The temporal history of the shadow at the home's point `p` within the clamp of `own`, the point's own shadow of the frame; `own` where it does not serve (the water volumes, a reflection, a view of its own, another surface, a reset). |

An example file that gives the shadows a harder edge (2 x 2 texels, one compare):

```wgsl
//! interface: mge-xe-core 2

fn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32 {
    return 1.0 - shadow_map_compare(cascade, uv, depth);
}
```

An `XE Mod Shadow.wgsl` of interface 1 (`mge-xe-core 1`, the hook `shadow_esm` of the
exponential shadow map) is not used: the log gives the reason, and its `XE Mod Shadow
Data.wgsl` is dropped with it. Interface 1 had no depth map with a compare, so its shadow
hooks have no form in interface 2.

## The shadow values: `XE Mod Shadow Data.wgsl`

This file has no code. It has the interface line and one `values` line:

```wgsl
//! interface: mge-xe-core 2
//! values: shade = 0.4, shade_color = 1.0 0.97 0.81
```

You can leave out any key; a key you leave out keeps its built-in value.

| Key | Numbers | Built-in | What it does |
| --- | --- | --- | --- |
| `shade` | 1 | 0.4 | How much a shadow reduces the light. The Direct3D 9 file recommends 0.25 to 0.5. |
| `shade_color` | 3 | 1.0 0.97 0.81 | How much the shadow affects each colour channel (red, green, blue). |
| `esm_c` | 1 | 60 | Interface 1 only: the ESM exponent. The renderer checks it and does not use it. |
| `esm_bias` | 1 | 0.12 | Interface 1 only: the ESM bias. The renderer checks it and does not use it. |

A file of interface 1 with `esm_c` or `esm_bias` still loads. Its log line ends with `; esm_c
and esm_bias are not used`.

The renderer checks that each key is known, has its count of numbers, that each number is
finite, and that each value is in its range:

| Key | Range |
| --- | --- |
| `shade` | 0.01 or more (the night's shadow estimate divides by it) |
| `shade_color` | 0 to 1 in each number |
| `esm_c` | above 0, at most 88 |
| `esm_bias` | any number |

A value out of its range drops the file, and `XE Mod Shadow.wgsl` with it. The log line names
the key, the value and the range, for example `the value esm_c = 88.5 is out of its range:
above 0, at most 88`. The renderer does not clamp a value.

## The water hooks: `XE Mod Water.wgsl`

The home of the water hooks is the plane of the water: the water of an exterior and the water
of an interior. The standard look of the water volumes takes `water_normal` too (see "Sea mods in
the water volumes"), and no other hook of this file. The dry spaces keep the built-in hooks.

| Hook | Signature | What it gives | Direct3D 9 function |
| --- | --- | --- | --- |
| `water_vertex` | `fn water_vertex(start: vec3f) -> WaterVertex` | A vertex of the plane: where it is drawn, its wave coordinates, and where the reflection is read. `start` is the vertex at the water level. | `WaterVS` |
| `water_normal` | `fn water_normal(texcoords: vec4f, distance: f32, world_xy: vec2f) -> vec3f` | The normal of the water at a pixel, length 1, z up. `texcoords` are the two wave coordinates (far in xy, close in zw), `distance` the distance from the eye, `world_xy` the place in the world. | `getFinalWaterNormal` |
| `water_color` | `fn water_color(p: WaterPixel) -> vec4f` | The colour of the water seen from above. | `WaterPS` |
| `underwater_color` | `fn underwater_color(p: WaterPixel) -> vec4f` | The colour of the plane seen from under the water. | `UnderwaterPS` |

A hook may call the other hooks of its file, also a hook that the file leaves to the built-in.
So a `water_color` of a mod can call `water_normal`, the mod's or the built-in. The built-in
`underwater_color` calls `water_normal` too, so a mod's `water_normal` also changes the colour
of the plane seen from under the water.

The built-in `water_vertex` moves the plane with the dynamic waves, and puts it 0.1 under the
water level without them. Its home is the plane only: the water
volumes and the dry spaces keep the built-in. A mod's `water_vertex` runs in the vertex stage: it may call only
the library functions that are marked "vertex too" below, and the values of the frame. The
rule of the stage: the vertex entry of the plane reads only the values of the view, the values
of the water, the wave texture and its sampler. A
`water_vertex` that calls a function for the pixel only fails the check of the plane: the
file is dropped with the log line `core mod: XE Mod Water.wgsl: the water plane fails with
it: ...; the built-in water is used`.

The struct `WaterVertex` is part of the interface:

| Field | Type | What it holds |
| --- | --- | --- |
| `world` | `vec3f` | The place of the vertex in the world, where the plane is drawn. |
| `texcoords` | `vec4f` | The two wave coordinates: far in xy, close in zw. They reach `WaterPixel.texcoords`. |
| `lowered` | `f32` | How far under `world` the reflection is read (`screenposclamp` of Direct3D 9): with the dynamic waves, the point that is not above the plane. 0 reads it at `world`. |

The struct `WaterPixel` is part of the interface:

| Field | Type | What it holds |
| --- | --- | --- |
| `uv` | `vec2f` | The place of the pixel in the picture, 0 to 1. |
| `clip_w` | `f32` | The view depth of the pixel (the clip w). |
| `texcoords` | `vec4f` | The two wave coordinates: far in xy, close in zw. |
| `world` | `vec3f` | The place of the pixel in the world. |
| `eye_vec` | `vec3f` | The direction from the eye to the pixel, length 1. |
| `distance` | `f32` | The distance from the eye to the pixel. |
| `reflect_uv` | `vec2f` | Where the reflection is read. With the dynamic waves, the point that is not above the plane. |
| `reflect_w` | `f32` | The view depth of that point. |

The library of the water hooks. The functions:

| Function | Stage | What it gives |
| --- | --- | --- |
| `reflection_at(uv: vec2f, w: f32, stretch: f32) -> vec3f` | pixel only | The reflection at a place of the picture, at the view depth `w`, with the blur that is sharp at the waterline. A `stretch` of 1 or more makes the blur taller. |
| `fog_water(direction: vec3f, distance: f32) -> vec4f` | vertex too | The fog over the water: rgb the colour that it adds, a what is left of the colour of the thing. |
| `sun_glint(eye_vec: vec3f, normal: vec3f, fog_a: f32) -> vec3f` | vertex too | The light of the sun that the water mirrors to the eye. |
| `deep_color(fog: vec4f, tint: vec3f) -> vec3f` | vertex too | The colour of deep water with the fog over it. A black `tint` gives the usual colour. |
| `transmission(tint: vec3f, depth: f32) -> vec3f` | vertex too | What is left of light through this much water of a colour. |
| `sky_color(direction: vec3f) -> vec3f` | vertex too | The colour of the sky in a direction. |
| `picture_at(uv: vec2f) -> vec3f` | pixel only | The picture behind the water (the refraction texture of Direct3D 9). |
| `ground_distance_at(uv: vec2f) -> f32` | pixel only | The view depth of the nearest thing at a place of the picture, the distant land too. |
| `wave_at(coords: vec3f) -> vec4f` | pixel only | The volume of the waves: x and y the place, z the time. |
| `ripples_on(normal: vec2f, close: vec2f, world_xy: vec2f) -> vec2f` | pixel only | `normal` with the ripples of the rain (at the close wave coordinates) and of the player (at the place) added. Without the dynamic waves, `normal` is unchanged. |
| `wave_level_at(coords: vec3f) -> vec4f` | vertex too | The volume of the waves read with no derivatives (`tex3Dlod`): for `water_vertex`. |
| `water_level() -> f32` | vertex too | The level of the water (`waterLevel`). The eye is under the water when `water_eye().z < water_level()`. |
| `water_near_fog(distance: f32) -> f32` | vertex too | The linear fog of the game at a distance, 1 for none and 0 for all (`fogMWScalar`). |
| `water_dynamic_waves() -> bool` | vertex too | True with the dynamic waves (`[distant_land.water] dynamic_ripples`; `DYNAMIC_RIPPLES` of Direct3D 9). |

The values of the frame work in both stages. Each one is the Direct3D 9 shader variable that
it stands for:

| Function | Direct3D 9 variable | What it gives |
| --- | --- | --- |
| `water_time() -> f32` | `time` | The time. |
| `water_sun_direction() -> vec3f` | `sunPos` | The direction to the sun. |
| `water_sun_visibility() -> f32` | `sunVis` | The visibility of the sun. |
| `water_sun_color() -> vec3f` | `sunCol` | The colour of the sun, without the sunlight factor of the built-in. |
| `water_wind() -> vec2f` | `windVec` | The wind. |
| `water_sky_color() -> vec3f` | `skyCol` | The colour of the sky. |
| `water_fog_color() -> vec3f` | `fogColFar` | The colour of the far fog. |
| `water_eye() -> vec3f` | `eyePos` | The place of the eye. |
| `water_ambient_color() -> vec3f` | `sunAmb` | The ambient light: the sun's ambient and the scene's together. |
| `water_texel() -> vec2f` | `rcpRes` | 1 over the size of the picture. |
| `water_wave_height() -> f32` | `waveHeight` | The height of the dynamic waves; 0 without them. |
| `water_is_interior() -> bool` | none | True in a plain interior. False in an exterior and in an interior that behaves as an exterior. |

`water_sun_color()` and `water_ambient_color()` are the game's sun and ambient light of the
weather, in each mode of per-pixel lighting.

A value that the built-in derives from these values (the sunlight factor, the wind factor) is
not in the library. Tell an interior by `water_is_interior()`, not by a test of the sun colour
such as `sunCol > 0.003`. The raw `water_sun_color()` stays for a faithful port of a
Direct3D 9 mod.

The built-in `water_normal` reads the wave texture twice with `wave_at` (the far read past 8000
units), adds the ripples with `ripples_on`, and gives the normal. An example file with calmer
waves (half the slope of the built-in):

```wgsl
//! interface: mge-xe-core 2

fn water_normal(texcoords: vec4f, distance: f32, world_xy: vec2f) -> vec3f {
    let t = 0.4 * water_time();
    let far = wave_at(vec3f(texcoords.xy, t)).rg;
    var close = wave_at(vec3f(texcoords.zw, t)).rg;
    close = ripples_on(close, texcoords.zw, world_xy);
    let n = 2.0 * mix(close, far, clamp(distance / 8000.0, 0.0, 1.0)) - 1.0;
    return normalize(vec3f(0.5 * n, 1.0));
}
```

## The clouds hook: `XE Mod Sky.wgsl`

| Hook | Signature | What it gives | Direct3D 9 function |
| --- | --- | --- | --- |
| `clouds_color` | `fn clouds_color(p: CloudPixel) -> vec4f` | The colour and the alpha of a pixel of the clouds. | `CloudsPS` |

- **Where it acts.** On the draws of the clouds of the game's sky, where the sky of Numidium is
  drawn: distant land on with the atmosphere scattering, in an exterior or an interior that
  behaves like one. That is where Direct3D 9 runs `CloudsPS`. In other places, and without a
  file that defines the hook, the clouds stay as the game draws them.
- **The result is final**, as the result of `CloudsPS` is. No light, no tone curve and no fog
  act on it after the hook. The draw keeps its own blend, depth and stencil state, and its
  alpha test acts on the hook's alpha.
- **Only a file changes the clouds.** This hook has no built-in in that path: without
  `clouds_color` in a file, nothing changes.
- **`sky_color` is not a hook yet.** The sky dome (`SkyPS`) keeps the renderer's colour. No
  installed mod changes it.

The struct `CloudPixel` is part of the interface:

| Field | Type | What it holds | Direct3D 9 |
| --- | --- | --- | --- |
| `texcoords` | `vec2f` | The coordinate of the clouds' texture. | `IN.texcoords` |
| `color` | `vec4f` | The colour of the vertex. | `IN.color` |
| `direction` | `vec3f` | The direction from the eye to the pixel, length 1, in the space of the world. | `normalize(IN.skypos.xyz)` |
| `pixel` | `vec2f` | The screen pixel, for a dither. | `vpos` |

The library of the clouds hook. Each value is the Direct3D 9 variable that it stands for:

| Function | What it gives | Direct3D 9 |
| --- | --- | --- |
| `cloud_texture(uv: vec2f) -> vec4f` | The clouds' texture with its sampler, read at level 0. It may be called in a loop or a branch. | `tex2Dlod(sampBaseTex, float4(uv, 0, 0))` |
| `sky_fog_color(direction: vec3f) -> vec4f` | The colour of the fog of the sky in a direction, with the scattering; the alpha is 0. The sky dome has the same colour. | `fogColourSky` |
| `sky_time() -> f32` | The time. | `time` |
| `sky_sun_color() -> vec3f` | The colour of the sun. | `sunCol` |
| `sky_ambient_color() -> vec3f` | The ambient light: the sun's ambient and the scene's together. | `sunAmb` |
| `sky_sun_position() -> vec3f` | The direction to the sun. | `sunPos` |
| `sky_sun_visibility() -> f32` | The visibility of the sun. | `sunVis` |
| `sky_color_value() -> vec3f` | The sky colour. | `skyCol` |
| `sky_fog_far_color() -> vec3f` | The far fog colour. | `fogColFar` |

The sun colour and the ambient light are the game's, as those of the water are.

An example: a file that gives the clouds of Direct3D 9's built-in `CloudsPS`, the colour of
the vertex times the texture. `cloud_texture` reads the texture's largest level, and
`CloudsPS` reads a smaller level where the texture is made smaller on the screen, so the two
are equal only where the texture is not made smaller.

```wgsl
//! interface: mge-xe-core 2
fn clouds_color(p: CloudPixel) -> vec4f {
    return p.color * cloud_texture(p.texcoords);
}
```

## The particle hook: `XE Mod Particles.wgsl`

Direct3D 9 has no core file for the pixels of a particle: this hook is new on wgpu.

| Hook | Signature | What it gives |
| --- | --- | --- |
| `particle_color` | `fn particle_color(p: ParticlePixel) -> vec4f` | The colour and the alpha of a pixel of a particle. |

- **Where it acts.** On each draw of a particle system of the game, in every place and in
  every picture (the main view, a save picture, a view of a mod). A mesh that only looks like a
  particle (a flat quad of a model) is not a particle system and does not take the hook.
- **When it acts.** After the draw's texture stages, and before its alpha test. After the hook,
  as for any draw: the alpha test, the fog, the light of the frame (the tone curve of a
  particle lit for each pixel, the light under water, the sun's shadow), and the draw's own
  blend, depth and stencil state. So a particle with a mod's colour still fades into the fog as
  the built-in particle does.
- **The limit of the stages.** With `per_pixel_particles = false` (the default), or without
  per-pixel lighting, the result of each texture stage is kept between 0 and 1. If the draw
  has a texture stage, the hook's result is kept between 0 and 1 too. With per-pixel lighting
  and `per_pixel_particles = true`, neither has a limit. The particle systems of the sky have
  that light with either value.
- **The built-in** returns `p.color`: without a file, or with a file that only returns
  `p.color`, the particles look as before.

**Scale the colour; do not set it or add a fixed one.** The colour in `p.color` is not of one
kind. With per-pixel lighting and `per_pixel_particles = true`, it is not kept between 0 and 1,
and the tone curve acts on it after the hook. With `per_pixel_particles = false` (the default),
or with per-pixel lighting off, it is between 0 and 1 and gets no tone curve. A factor of at
most 1, such as a mask, multiplies the colour, so it has the same shape in each lighting mode.
A factor above 1 does not: where the colour is kept between 0 and 1 and the draw has a texture
stage, the hook's result is kept between 0 and 1 too, so nothing gets brighter than 1. With
per-pixel lighting and `per_pixel_particles = true`, the same factor has no such limit. A fixed
colour that a mod adds or sets has a different brightness in each mode.

The struct `ParticlePixel` is part of the interface:

| Field | Type | What it holds |
| --- | --- | --- |
| `color` | `vec4f` | The colour and the alpha after the draw's texture stages: its textures with the lit colour or the vertex colour. |
| `vertex_color` | `vec4f` | The particle's own colour and alpha from the game. The fade of a particle over its life is in it. |
| `texcoords` | `vec2f` | The coordinate of the first texture stage. On a particle it runs from 0 to 1 across the particle, unless the draw has a texture transform, so a round mask needs no texture. |
| `pixel` | `vec2f` | The screen pixel. |
| `distance` | `f32` | The depth along the view, in units of the game. A fog by range uses the distance to the eye in place of it. |

The library of the particle hook:

| Function | What it gives |
| --- | --- |
| `particle_texture(uv: vec2f) -> vec4f` | The draw's first texture with its sampler, at the level of the stage's own read. It may be called in a loop or a branch, and at moved coordinates. |
| `particle_adds() -> bool` | True for a draw that adds to the picture (fire, sparks). For such a draw, fade the colour toward black; for any other draw, fade the alpha toward 0. |
| `particle_time() -> f32` | The time in seconds: the same value as `sky_time()`, and Direct3D 9's `time`. It is the time of the simulation of the game, which stops in a menu; before the game sends its first time, it is the renderer's own clock. |

The age, the size and the speed of a particle are not in the library: the game does not send
them.

An example: round particles with a soft edge, and a slow flicker. Each part scales the colour
or the alpha by a factor of at most 1, so it has the same shape in each lighting mode.

```wgsl
//! interface: mge-xe-core 2

// 1 at the centre of the particle, 0 at its edge, with a soft rim.
fn mod_round(texcoords: vec2f) -> f32 {
    let from_centre = 2.0 * length(texcoords - vec2f(0.5));
    return 1.0 - smoothstep(0.6, 1.0, from_centre);
}

fn particle_color(p: ParticlePixel) -> vec4f {
    let flicker = 0.9 + 0.1 * sin(6.0 * particle_time());
    let mask = mod_round(p.texcoords);
    if particle_adds() {
        // A draw that adds: the edge fades to black.
        return vec4f(p.color.rgb * flicker * mask, p.color.a);
    }
    // Any other draw: the edge fades to alpha 0.
    return vec4f(p.color.rgb * flicker, p.color.a * mask);
}
```

## The grass hooks: `XE Mod Grass.wgsl`

Direct3D 9 lets a mod replace its grass core file, `XE Mod Grass.fx`, whole. On wgpu, a grass
file changes three parts of a blade. The rest of the grass stays the renderer's: the wind and the
push of the player, the side of a blade that the camera sees, the shadow, the fog and the alpha.

| Hook | Signature | What it gives |
| --- | --- | --- |
| `grass_sink` | `fn grass_sink(world: vec3f, eye: vec3f, range: f32) -> f32` | How far a vertex sinks into the ground, in world units. `world` is its place before the wind moves it, `eye` the place of the eye, `range` the end of the grass. |
| `grass_sway` | `fn grass_sway(moved: vec2f, red: f32) -> vec2f` | The move of a vertex. `moved` is the move of the wind and the player; `red` is the red of the vertex colour. |
| `grass_light` | `fn grass_light(facing: f32, normal_light: f32, red: f32) -> f32` | The sun light of a blade at a pixel. `facing` is the light of the side that the camera sees; `normal_light` the light of the vertex normal; `red` the red of the vertex colour. |

- **Where they act.** On the grass of the near cells and its picture in the views of a mod. The
  home is the grass shader only.
- **The built-ins** give Numidium's grass: no sink, the move unchanged, and `facing` with 0.3 of
  it on the back (`-0.3 * facing` where `facing` is below 0).
- **The light** goes on to the shadow: the shadow of a blade is scaled by it, as Direct3D 9
  scales it by the sun light of the blade.

The library of the grass hooks:

| Function | What it gives |
| --- | --- |
| `bnoise(x: f32) -> f32` | A smooth noise of one number, -1 to 1 (`bnoise` of Remiros' grass shader). |

The looks of the grass shader of Remiros' Groundcover are a grass file: the pack
`ports/Remiros Groundcover - wgpu shaders`. Its constants `mod_soft_end`,
`mod_vertex_color_sway` and `mod_wrap_lighting` turn each look off.

## The caustics hooks: `XE Mod Caustics.wgsl`

Direct3D 9 lets a mod replace its caustics core file, `XE Mod Caustics.fx`, whole. On wgpu, a
caustics file gives the factor that the pass of the sea caustics multiplies the picture with, at
each pixel near or under the level of the sea. The rest of the pass stays the renderer's: the
place of the pixel from the depth, the fade at the view range of the game, the cut of the dry
spaces, and the blend.

| Hook | Signature | What it gives |
| --- | --- | --- |
| `caustics_factor` | `fn caustics_factor(p: CausticsPixel) -> vec3f` | The factor of each channel that multiplies the colour of the pixel. 1 changes nothing. |
| `caustics_reach` | `fn caustics_reach() -> f32` | How far above the level of the sea the pass covers, in world units. A pixel higher than this keeps its colour, and `caustics_factor` is not called there. |

```wgsl
struct CausticsPixel {
    under: vec3f,    // the place of the pixel in the world less the level of the sea: z is the height above the sea
    distance: f32,   // the depth of the pixel along the view
    caustics: f32,   // the term of the built-in caustics, with their fade in it
    fade: f32,       // the fade alone, 0 to 1: 0 at the view range of the game and past the blend into the distant land
}
```

- **Where they act.** On the picture of the game at the end of its world scene, outside an
  interior, in a cell with water. The plane of the sea draws over the picture after the pass, so
  the factor shows through the sea's refraction. The standard look of the water
  volumes takes `caustics_factor` too (see "Sea mods in the water volumes"), but not
  `caustics_reach`.
- **The built-ins** give the renderer's caustics: the factor `vec3f(1.0 + p.caustics)` and a
  reach of 0.
- **The pass runs** when `distant_land.water.caustics_intensity` is above 0, or when a caustics
  file defines a hook (then also at an intensity of 0, where `p.caustics` is 0).
- **The most factor.** The pass multiplies by at most 2 for each draw. It makes one draw at an
  intensity of 1 or less, two to 3, three to 7: a factor above `2^draws` is cut there. A factor
  under 0 is 0.
- **Read the wave texture with `caustics_wave`.** It reads level 0 of the texture, so a hook can
  call it inside an `if`.

The library of the caustics hooks:

| Function | What it gives |
| --- | --- |
| `caustics_time() -> f32` | The time of the waves, as the water has it. |
| `caustics_sun_direction() -> vec3f` | The direction that the light of the sun goes in. |
| `caustics_sun_visibility() -> f32` | The visibility of the sun, 0 to 1. |
| `caustics_strength() -> f32` | The strength of the built-in caustics for the light of the frame (0 with the intensity 0). |
| `caustics_eye() -> vec3f` | The place of the eye in the world. |
| `caustics_level() -> f32` | The level of the sea. |
| `caustics_wave(coords: vec3f) -> vec4f` | The wave texture of the water at `coords`: x and y repeat, z is the time (the built-in caustics read `vec3f(xy / 1104.0, 0.4 * caustics_time())`). |
| `caustics_sun_color() -> vec3f` | The colour of the sun as the game gives it. Under water it holds the colour of the water. |
| `caustics_underwater_color() -> vec3f` | The colour of the water: Underwater Color of the `[Weather]` section of Morrowind.ini. |
| `caustics_underwater_weight() -> f32` | The weight of that colour in the game's sun in this frame: Underwater Color Weight of Morrowind.ini while the camera is under water, else 0. It is also 0 in a scene with no sun. |

Under water the game mixes its sun with the colour of the water: the sun is
`(1 - weight) * sun + weight * colour`. A hook can take the sun of the weather back with
`(caustics_sun_color() - weight * caustics_underwater_color()) / (1 - weight)`. Test the weight
first: at a weight of 1 nothing of the weather's sun is left.

A sample that makes the water under the sea a little bluer with the depth, and keeps the
built-in caustics:

```wgsl
//! interface: mge-xe-core 2

fn caustics_factor(p: CausticsPixel) -> vec3f {
    let depth = max(-p.under.z, 0.0);
    let blue = exp(-vec3f(0.004, 0.001, 0.0) * depth);
    return (1.0 + p.caustics) * mix(vec3f(1.0), blue, p.fade);
}
```

The pack `ports/zesterer's shader ports - wgpu shaders` has a caustics file: the absorption of the light
under the sea, and the water line on the shore (the froth and the wet band). Its constants
`mod_absorption`, `mod_water_line` and `mod_wet_band` turn each look off.

## Sea mods in the water volumes

A pool, a well or a stream with the standard look takes two hooks of the sea mods, so that it
looks like the sea beside it:

- `water_normal` of `XE Mod Water.wgsl` gives its ripples, from above and from below. The look of
  the surface still has its drift, its speed and its size (`flow`, `speed` and `scale` of the look
  line): the drift and the size are in `texcoords`, and the speed is in `water_time()` while the
  hook runs. The ripples of the rain, which `ripples_on` reads at the coordinates that the hook
  gives it, move with them. `world_xy` is the place in the plane of the ripples, and
  `water_level()` the level of the surface.
- `caustics_factor` of `XE Mod Caustics.wgsl` multiplies the colour of what is under the surface,
  where the surface faces up. `p.under` and `caustics_level()` are from the level of that surface,
  and `p.fade` is 0 in the shadow of the sun and under a steep surface. A factor under 0 is 0. The
  setting `distant_land.water.volume_caustics` turns it off with the built-in caustics.

A pool is an optional home. When a file does not fit there, it stays in the sea, the pool keeps
the built-in, and the log gives the reason. These are the reasons:

- the file does not define the hook;
- its `water_normal` reads the reflection (`reflection_at`), which a pool does not have;
- the shader fails its check, for example because the water file and the caustics file have a
  helper of the same name. The water file goes first.

A surface with a water shader of a mod ([water-shaders.md](water-shaders.md)) takes neither hook.

## The lighting hooks: `XE Mod Lighting.wgsl`

These hooks change how the lamps, the materials and the shadow of the sun light the world. The
code that they replace is in the core file `shaders/core/XE Mod World.wgsl`.

| Hook | Signature | What it gives |
| --- | --- | --- |
| `point_light_falloff` | `fn point_light_falloff(terms: vec3f, distance: f32, end_inverse: f32) -> f32` | How strong a point or spot light is at a distance, before its cone and its colour. `terms` is its constant, its linear and its quadratic term, `end_inverse` 1 over the distance where the light ends (0: no end). |
| `material_color` | `fn material_color(p: MaterialPixel) -> vec4f` | The colour and the alpha of a lit pixel, before its textures. |
| `sun_shadow_color` | `fn sun_shadow_color(color: vec3f, shadow: f32, tint: vec3f) -> vec3f` | The colour of a surface with the shadow of the sun on it. `shadow` is the shadow, 0 to 1; `tint` how much of each channel the full shadow takes. |

`MaterialPixel` has these members:

| Member | What it is |
| --- | --- |
| `diffuse_light: vec3f` | The sum of the diffuse light of the lights at the pixel. |
| `ambient_light: vec3f` | The sum of the ambient light. |
| `diffuse: vec3f`, `ambient: vec3f`, `emissive: vec3f` | The colours of the material. Where the mesh uses its vertex colours, they are in the place that the mesh asks for: the diffuse and the ambient colour, or the emissive colour. |
| `alpha: f32` | The alpha of the material or of the vertex colour. |

Where they act:

- **`point_light_falloff`**: the objects of the game, with and without PBR maps, the distant land,
  the distant statics and the lamps on the water volumes. So a lamp fades in the same way near
  and far. The haze of the lamps in the air keeps the built-in falloff. An object that is lit at
  its vertices (`per_pixel_lighting` off) keeps the light of the game.
- **`material_color`**: the objects of the game without PBR maps that are lit at each pixel. For
  an object with no lights it can run at each vertex.
- **`sun_shadow_color`**: the objects of the game without PBR maps, and the grass. The shadow on
  water volumes and on objects with PBR maps takes the light of the sun away, not the colour.

The built-in `material_color` keeps the light of a pixel at 1 or less, as the original game does. A
hook without `light_within_limit` lets the light go above 1: lamps glow more, and the Light spell can
turn the picture white. The distant land, the distant statics, the grass and the objects with PBR maps
keep the limit.

The renderer takes the alpha of `material_color` to be `p.alpha`, and tests the holes of leaves,
fences and hair with it before it runs the light. If your `material_color` gives another alpha,
say so with the line `//! changes_alpha: material_color` after the interface line.

Without the line, a surface with an alpha test can have holes or edges in the wrong places. With
it, the picture is right and the plants cost more GPU time. A Numidium up to 0.8.5 does not know
the line and does not use a file that has it.

An object with PBR maps and the `BRIGHT` mode has a falloff of its own. It takes the hook's
result divided by the falloff of the game, so a hook changes it in the same proportion.

The library of the lighting hooks:

| Function | What it gives |
| --- | --- |
| `light_falloff(terms: vec3f, distance: f32, distance2: f32) -> f32` | The falloff of the game: 1 over the three terms. `distance2` is the square of the distance. |
| `light_end_fade(distance: f32, end_inverse: f32) -> f32` | The fade of the light to zero over the last quarter of its reach. |
| `light_within_limit(light: vec3f) -> vec3f` | The light with its brightest channel at most 1. The three channels go down together, so the colour stays. |

This file has the built-in hooks, with one change: the shadow of the sun takes a little less of
the blue.

```wgsl
//! interface: mge-xe-core 2

fn point_light_falloff(terms: vec3f, distance: f32, end_inverse: f32) -> f32 {
    return light_falloff(terms, distance, distance * distance) * light_end_fade(distance, end_inverse);
}

fn material_color(p: MaterialPixel) -> vec4f {
    let light = p.diffuse * p.diffuse_light + p.ambient * p.ambient_light + p.emissive;
    return vec4f(light_within_limit(light), p.alpha);
}

fn sun_shadow_color(color: vec3f, shadow: f32, tint: vec3f) -> vec3f {
    return color * (1.0 - shadow * tint * vec3f(1.0, 1.0, 0.9));
}
```

Keep `point_light_falloff` at 0 from the end of the light on: the renderer does not give a lamp
to a surface past its end, so a light that is not 0 there has a hard edge.

## The water debug views

The debug view `water <number>` shows one term of the water shader in place of the
water's colour. The terms are those of the built-in `water_color` and `underwater_color`:

| Number | Seen from above | Seen from under the water |
| --- | --- | --- |
| 1 | the reflection | the reflection |
| 2 | the refraction | the refraction |
| 3 | the depth of the water under the pixel, over 1000 | the colour |
| 4 | the Fresnel factor | the colour |
| 5 | the fog factor | the colour |
| 6 | the distance from the eye, over 10000 | the colour |
| 7 | the normal (each number times 0.5, plus 0.5) | the colour |
| 8 | the view depth, over 10000 | the colour |
| 9 | the waves: red the height that the vertices read, green the same read for the pixel | the colour |
| 10 | the colour | the picture of the game before the fog of the water is mixed into it |

With a `water_color` or `underwater_color` of a mod, the view draws the plane with the
built-in `water_color` and `underwater_color` in place of the mod's, and with the mod's other
hooks, such as its `water_normal`. So the terms are those of the built-in colour on the
surface of the mod. The log says so. Views 1, 2 and 10 also change the surfaces of the water
volumes seen from below, as these share the built-in under-water shading.

## Cautions

- **A hook can hang the GPU,** as an `.fx` core mod can on Direct3D 9: for example a loop that
  never ends. The shader check cannot find this.
- **The shadow layers view** (the debug view `shadow-layers`) colours each pixel by the cascade
  that the renderer chooses (red, green, blue, yellow; a mix in a blend band; black past the
  last).
- **The water debug views** show the terms of the built-in colour only, on the surface of the
  mod (see "The water debug views").
- **A particle hook runs for each pixel of each particle.** Where many particles cover the
  screen, as in a thick smoke, one pixel is drawn many times: each operation of the hook can
  run hundreds of millions of times a frame. Keep the hook short. A slow GPU pays for the hook
  in proportion to the area that the particles cover.
- **A particle with an alpha test cuts hard.** Where the hook's alpha goes under the draw's
  test value, the pixel is not drawn: a soft mask on such a draw has a hard rim. For a draw
  that adds, fade the colour, not the alpha.
- **A bump stage.** For a draw whose first stage is a bump stage, `particle_texture` reads the
  bump map.
