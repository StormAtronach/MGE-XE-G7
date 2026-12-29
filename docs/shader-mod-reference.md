# Shader mod reference

This page lists the names that a shader mod can use on the wgpu renderer. It has one section
for each kind of mod:

| Kind | Files of the mod | Guide |
| --- | --- | --- |
| [Post shader](#post-shaders) | `Data Files/shaders/XEshaders/<name>.wgsl` | [POST_SHADERS.md](../mgeHost64/POST_SHADERS.md) |
| [Water shader](#water-shaders) | `Data Files/shaders/water/<name>.wgsl` | [water-shaders.md](water-shaders.md) |
| [Core mod](#core-mods) | `Data Files/shaders/core-mods/XE Mod <name>.wgsl` | [core-mods.md](core-mods.md) |

The guides explain how to write each kind. This page has short descriptions, and it links to
the guide where the guide says more. Each section names its source files. If this page and a
source file differ, the source file is right.

Some words in the tables:

- "World" is the space of the game's world. Its unit is the game unit.
- "The picture" is the image that the renderer draws. A place in the picture is 0 to 1, with
  (0, 0) at the top left.
- "The view axis" is the direction in which the camera looks.
- A "plain interior" is an interior cell that does not behave like an exterior.
- "Can change" means that the name is not part of the interface. An update can change or
  remove it.
- "Not known" means that the code does not say what the value is.

Read [Names that are taken](#names-that-are-taken) before you name your own functions.

## Post shaders

Sources: `mge-config/src/post_header.rs` (the header), `COMMON` in
`mgeHost64/src/renderer/post.rs` and `variables_wgsl` in `mgeHost64/src/renderer/post/definition.rs` (the WGSL), and `post_inputs` in `mgeHost64/src/renderer.rs`
(the values). The guide is [POST_SHADERS.md](../mgeHost64/POST_SHADERS.md).

### Header keys

The header is the lines at the start of the file that start with `//!`. It ends at the first
other line. Each line is `//! key: value`. A key that is not in this table, or a wrong value,
makes the renderer refuse the file. The guide has more under "The file" and "Settings".

| Key | Value | Description |
| --- | --- | --- |
| `interface` | `mge-xe-wgsl 1` | Needed. |
| `title` | text | The name that the setup program and the options in the game show. Without the key, they show the file name. A Numidium older than this key refuses a file that has it. |
| `passes` | names with commas | Needed. The fragment functions in their order. After a name, `/N` makes the target N times smaller on each side (N is 1 or more), and `f16` gives it 16-bit floats. They can be in any order. |
| `category` | `scene`, `atmosphere`, `lens`, `sensor`, `tone`, `none` or `final` | The place in the chain. It gives a priority: 1000000, 2000000, 3000000, 4000000, 5000000, 6000000 or 9000000 in this order. Without the key, it is `none`. |
| `priority_adjust` | whole number | It is added to the priority. Without the key, it is 0. A shader with exactly 6000000 stays where the chain has it: it takes the priority of the last shader before it that has another number. With none before it, it takes the first such number in the chain. So `none` with a number other than 0 here is sorted by its own priority. |
| `mgeflags` | whole number, 0 or more | The shader does not run in a frame that has one of these bits. See the next table. Without the key, it is 0. |
| `requires_hdr` | `true` or `false` | `true` turns on the measure that `u.hdr` shows. |
| `disable_sunglare` | `true` or `false` | `true` turns off the game's sun glare. It counts only for a shader that is in the chain at the start. |
| `before_blends` | `true` or `false` | `true` is for a shader that only darkens or tints the solid world, such as ambient occlusion. It then runs before the water, the steam and the flames, and they cover its result. It must give `lastshader` times a factor from 0 to 1. It has no effect with `requires_hdr`, `hdrframe`, `glowframe` or `surface_normal`. |
| `texture` | paths with commas | At most 10 files under `Data Files/textures`, for `tex1` to `tex10`. |
| `variables` | `name type = numbers`, with commas | The values that Lua can set. The types are `f32`, `vec2`, `vec3` and `vec4`, and an array is `type[N]`. Numbers that you leave out are 0. A name can be used once. See [Variables in WGSL](#variables-in-wgsl). |
| `settings` | names with commas | The variables that a player adjusts, in the game and in MGEXEgui. Numidium saves their values between sessions. This key also declares that the shader is for the player, so the game menu lists the shader even if it is not in the chain. A file `<name>.toml` beside the shader can give the settings labels and ranges (mgeHost64/POST_SHADERS.md, "Settings"). Each setting is one `f32` from `variables`. It cannot be an array, and its name can be used once. |

The bits of `mgeflags`:

| Bit | The frame has it when |
| --- | --- |
| 1 | The place is a plain interior. |
| 2 | The place is an exterior. |
| 4 | The place is an interior that behaves like an exterior. |
| 8 | The camera is under water. |
| 16 | The camera is not under water. |
| 32 | The visibility of the sun is 0.001 or more. |
| 64 | The visibility of the sun is less than 0.001. |

### Frame values

These values are in the uniform `u`, which has the type `Variables`. The chain does not run
until the game has sent its environment record, because `u` has no values before that. The
guide has the names of the same values in HLSL.

| Name | Type | Description |
| --- | --- | --- |
| `u.mview` | `mat4x4f` | The view matrix of Direct3D. Each column here is a row of the Direct3D matrix. `mview(row, col)` reads one number. |
| `u.mproj` | `mat4x4f` | The projection matrix of Direct3D, in the same form. `mproj(row, col)` reads one number. |
| `u.eyevec.xyz` | `vec3f` | The view axis, in the world. |
| `u.eyevec.w` | `f32` | The sun's visibility, which is also raised in good weather: `v + (1 - v) * 0.333 * g`. `v` is the visibility of the sun, and `g` is the good weather value. Both are 0 in a plain interior. |
| `u.eyepos.xyz` | `vec3f` | The place of the camera, in the world. |
| `u.eyepos.w` | `f32` | The angle of view in degrees: `2 * atan(1 / P)`, where `P` is the first number of the projection. |
| `u.sunvec.xyz` | `vec3f` | The direction in which the sun's light goes, in the world. When the scene gives none, it comes from the direction to the sun. |
| `u.sunvec.w` | `f32` | The time of the game's simulation, in seconds. |
| `u.suncol.xyz` | `vec3f` | The colour of the sunlight. |
| `u.suncol.w` | `f32` | The water level, in world units. In a water volume, it is the top of that volume. It is -1e9 in a cell without water. |
| `u.sunamb.xyz` | `vec3f` | The sun's ambient light plus the ambient light of the scene. |
| `u.sunamb.w` | `f32` | 1 in a plain interior, else 0. |
| `u.sunpos.xyz` | `vec3f` | The direction to the sun, in the world. When the sun is not visible, its z is turned over at the horizon. It is 0 in a plain interior. |
| `u.sunpos.w` | `f32` | 1 when the camera is under water, else 0. |
| `u.hdr` | `vec4f` | The brightness of the picture. See the next table. |
| `u.fogcol.xyz` | `vec3f` | The far fog colour of the weather, before the scattering changes it. It is 0 in a plain interior. |
| `u.fogcol.w` | `f32` | The start of the far fog, in world units. With `use_expfog()`, it is the start of the exponential fog. |
| `u.fognearcol.xyz` | `vec3f` | The game's fog colour. Numidium changes it for the scattering. |
| `u.fognearcol.w` | `f32` | The end of the far fog, in world units. With `use_expfog()`, it is the divisor of the exponential fog: the fog leaves `exp(-(distance - start) / divisor)` of the colour. |
| `u.fog_near.x`, `u.fog_near.y` | `f32` | The start and the end of the near fog, in world units. |
| `u.fog_near.zw` | `vec2f` | 1 over the size of the picture in pixels. `rcpres()` gives the same. |
| `u.switches.x` | `f32` | 1 with the exponential fog, else 0. `use_expfog()` tests it. |
| `u.switches.y` | `f32` | The night: 0 in the day and 1 at night. It is always 1 in a plain interior. |
| `u.switches.z` | `f32` | The precipitation: 1 for rain, snow or a blizzard, 1.5 for a thunderstorm, and -1.5 for other weather. It changes with the weather change. It is 0 in a plain interior. |
| `u.switches.w` | `f32` | Always 0, with no use. Can change. |
| `u.weather` | `vec4f` | The weather now (x), the next weather (y), the ratio of the change (z), and 1 in w when the game has sent its weather. Read it with the `weather_` functions. |

The fog distances come from Numidium when distant land is on and the cell has distant land.
Otherwise, they come from the game's fog. When that fog is off, they are so far away
(1e9 and 2e9) that no pixel has fog.

The parts of `u.hdr`. The brightness of a pixel is `0.27 * R + 0.67 * G + 0.06 * B`.

| Name | Description |
| --- | --- |
| `u.hdr.w` | The last measured brightness of the main picture, 0 to 1. It is 0.5 before the first measure. |
| `u.hdr.y` | It follows `w` with the HDR reaction time. |
| `u.hdr.z` | It follows `w` times a scale in the same way. The scale is 1 in a plain interior, else 2.5. |
| `u.hdr.x` | `z` divided by the scale. |

All four parts are 1 when no loaded shader has `requires_hdr`. While the HDR measure is off,
they keep their last values. They follow the game's clock, so they do not change in a menu. A
view of its own, such as a mod's view, reads the values of the main view. The reaction time is
at least 0.01 and at most 30 seconds.

### Lights of the frame

These are the point and spot lights that are on in the active cells and whose reach meets the
view: the nearest first, at most 64. The directional lights of the frame (the sun or the moon)
are in the list too. A lamp behind a wall is in the list. With an MWSE that does not send light
events, the list has only the lights of the lit things in view. The renderer gives the lights
when the text of a shader that is on has `frame_lights`. With no lights, `count` is 0. Read only
the first `count` lights, because the buffer can be longer. `frame_light_info` has the type
`FrameLightInfo`.

| Name | Type | Description |
| --- | --- | --- |
| `frame_lights` | `array<FrameLight>` | The lights (storage, read only). |
| `frame_light_info.offset.xyz` | `vec3f` | Add it to `position.xyz` to get the place of a light relative to the camera. The `w` is 0. |
| `frame_light_info.count` | `u32` | The number of lights. |
| `FrameLight.diffuse`, `FrameLight.ambient` | `vec4f` | The light's diffuse and ambient colours. The meaning of their `w` is not known. |
| `FrameLight.position` | `vec4f` | xyz: the place relative to a point near the scene. Use it only with `offset`. w: 1 for a point light, 2 for a spot light, and 3 for a directional light. |
| `FrameLight.direction` | `vec4f` | xyz: the direction, not of length 1. w: the range. |
| `FrameLight.attenuation` | `vec4f` | xyz: the constant, linear and quadratic falloff. w: the falloff of a spot light. |
| `FrameLight.cone` | `vec4f` | x and y: the cosines of a spot light's inner and outer half angles. z: the radius of the game's light, or 0 without one. w: 1 over the distance where the renderer cuts off the light, or 0 without one. |

### Textures and samplers

A shader does not declare these. Read a texture with `textureSampleLevel`, or with
`textureLoad` for one pixel.

| Name | Type | Description |
| --- | --- | --- |
| `depthframe` | `texture_2d<f32>` | The distance along the view axis, in its red part and in world units. It is 1e38 where nothing was drawn. The renderer makes it when the text of a shader that runs in the frame has `depthframe`. It has the distant land only while distant land is on and the camera is not under water. Use a point sampler. |
| `watertexture` | `texture_3d<f32>` | The wave texture, from `textures/MGE/water_NRM.dds` (its first level only). The water uses red and green as the slope of the waves in x and y (0.5 is flat), blue as the light of the caustics, and alpha as the height. The water reads the third coordinate as `0.4 * time`. Without the file, every pixel is (0.5, 0.5, 1, 1), to within 8-bit precision. |
| `tex1` to `tex10` | `texture_2d<f32>` | The files of the key `texture`. They are white when the header names no file, and black when the renderer cannot read the file. A `.tga` file has one mip level. |
| `lastshader` | `texture_2d<f32>` | The picture before this shader. |
| `hdrframe` | `texture_2d<f32>` | The scene before the tone step. In the main view it is in 16-bit floats. In a global tone mode it keeps the light above 1, and `lastshader` holds the toned picture. In `mge` both hold values in 0 to 1. The values are display (gamma) values, not linear light: `pow(c, 2.2)` gives linear light. A view of its own (a place) gives its own picture, in 0 to 1. Use it for an effect that needs the real highlights, such as a bloom. It is the same in every shader of the chain. |
| `glowframe` | `texture_2d<f32>` | The part of the picture before the chain that is light of its own: lamps, flames, lava, magic, glow maps. All else is black, and so are the sky and the sun. Rain, snow and storms are in it only when `render.bloom_ignores_weather` is off. The renderer makes it when the text of a shader that runs in the frame has `glowframe`. It is black in a view of its own (a place). Use it for a bloom that leaves lit walls alone. It is the same in every shader of the chain. |
| `lastpass` | `texture_2d<f32>` | The result of the pass before. In the first pass, it is the picture. |
| `pass0` to `pass7` | `texture_2d<f32>` | The results of the shader's first eight passes. They are white until they are drawn. |
| `point_clamp`, `point_wrap`, `point_mirror` | `sampler` | These read the nearest pixel. Outside 0 to 1, they repeat the edge, repeat the texture, or mirror it. |
| `linear_clamp`, `linear_wrap`, `linear_mirror` | `sampler` | These mix the nearest pixels. Outside 0 to 1, they work in the same three ways. They cannot read `depthframe`. |

### Functions and structs

| Name | Description |
| --- | --- |
| `struct Quad { position: vec4f, tex: vec2f }` | The input of a pass. `position` is the pixel (`@builtin(position)`), and `tex` is the place in the picture. |
| `mview(row: u32, col: u32) -> f32` | A number of the Direct3D view matrix. |
| `mproj(row: u32, col: u32) -> f32` | A number of the Direct3D projection matrix. |
| `use_expfog() -> bool` | True when distant land and the exponential fog setting are on. This also counts under water. |
| `weather_known() -> bool` | False until the game has sent its weather. The other `weather_` functions then give weather 0. |
| `weather_now() -> u32` | The weather now, 0 to 9. The guide lists the numbers. A custom weather (id 10 to 254) gives 0, as clear. |
| `weather_next() -> u32` | The weather that it changes to, 0 to 9. A custom weather gives 0. |
| `weather_ratio() -> f32` | How far the change is, 0 to 1. |
| `weather_mix(by_weather: array<f32, 10>) -> f32` | Takes one value for each weather. It mixes the values of the weather now and the next one by the ratio. A custom weather takes the value of clear. |
| `weather_other() -> f32` | How much of the weather is a custom weather, 0 to 1. It is 1 while the weather is one, and the ratio during a change into or out of one. |
| `sun_shadow(p: vec3f) -> f32` | The sun's light at a point: 1 in the light, 0 in a shadow. `p` is the point minus `u.eyepos.xyz`, and it must be in the view. It gives 1 past the end of the shadow map and in a frame without one. A view that a mod draws itself has no shadow map. |
| `sun_shadow_end() -> f32` | The end of the shadow map along the view axis, in world units. It is 0 without a shadow map. |
| `land_height(at: vec2f) -> vec2f` | The land at a place in the world. x: its height, smooth over about 500 units. y: the mean height some 4500 units around. The sea counts as 0. |
| `land_height_known() -> bool` | False in an interior and without distant land. `land_height` then gives 0. |
| `surface_normal(pixel: vec2i) -> vec4f` | The normal of the model at a pixel, in the world and of length 1. It is smooth over the faces, as the model has it, and w is 1. All parts are 0 where the game has none: the sky, the water, the distant land, the grass, blended things, the first-person arms. The game's solid things are drawn one more time for it, only in a frame with a shader that calls it. Such a shader needs its own answer for the pixels without a normal, for example from `depthframe`. |
| `rcpres() -> vec2f` | 1 over the size of the picture in pixels. |
| `target_size() -> vec2f` | The size of this pass's target in pixels. |
| `target_rcpres() -> vec2f` | 1 over the size of this pass's target. |
| `saturate(x: f32) -> f32`, `saturate3(x: vec3f) -> vec3f` | Limit the value, or each part of it, to 0 to 1. |
| `pass_info: vec4f` | The uniform behind `target_size()` (xy) and `target_rcpres()` (zw). Can change, so use the functions. |
| `modv: ModValues` | The uniform behind the variables of your header. Can change, so use their functions. |
| `vs` | The renderer's vertex function. A mod does not call it. |

### Variables in WGSL

The renderer makes one function for each variable of the header. An array of N is `type[N]`.

| In the header | In WGSL |
| --- | --- |
| `name f32` | `name() -> f32` |
| `name vec2`, `name vec3`, `name vec4` | `name() -> vec2f`, `vec3f` or `vec4f` |
| `name type[N]`, with N 2 or more | `name(i: i32)`, with the type of one item. `i` is limited to 0 to N - 1. |
| `name type[1]` | `name()`, with no index. Lua still has a list with one item. |

- All the variables of a shader share 256 places. A variable uses one place, and an array
  uses one for each item. A shader with a variable past place 256 does not compile. An array
  that crosses the end compiles, but the renderer does not write its last items.
- For some names, the function has `_` at its end, as in `distance_()`. These are
  the words and the functions that WGSL reserves or has, such as `distance` and `saturate`, and
  `u`, `vs`, `modv`, `rcpres`, `mview`, `mproj`, `sample` and `texture`. Other shared names, such as
  `tex1` or `weather_now`, get no `_`. Do not use them for a variable.

### Lua

Sources: `d3d8/cpp/mge/api.cpp`, `macrofunctions.cpp`, `postshaders.cpp` and
`shadervalues.cpp` here. In MWSE, the sources are `MGEPostShaders.cpp`,
`MGEPostShadersLua.cpp`, `MGEUtilLua.cpp` and `MGEApiLua.cpp`. The MWSE documentation has the pages
[mge.shaders](https://mwse.github.io/MWSE/apis/mge.shaders/) and
[mgeShaderHandle](https://mwse.github.io/MWSE/types/mgeShaderHandle/).

This section describes the `MWSE.dll` of this build. The public MWSE can have fewer of these
calls, and its documentation can differ. The nirender docs say how to install the one of this
build: `nirender docs\docs\INSTALL.md` in the archive, or
<https://github.com/StormAtronach/nirender-plugin/blob/master/docs/INSTALL.md>.

| Name | Description |
| --- | --- |
| `mge.shaders.load({ name = "..." })` | Loads a shader and returns its handle, or nil. A shader that a mod loads starts on. Without `name`, it raises an error. |
| `mge.shaders.find({ name = "..." })` | Returns the handle of a loaded shader, or nil. Without `name`, it raises an error. |
| `mge.shaders.list` | The loaded shaders. Read only. |
| `mge.shaders.debug` | A text with one line for each loaded shader: its address and its name. Read only. |
| `mge.shaders.hdrReactionSpeed` | The HDR reaction time, in seconds. |
| `mge.render.shaders` | True while the chain of post shaders is on. Lua can set it. |
| `mge.macros.toggleShaders()` | Changes `mge.render.shaders` to its other value, and sets a status text. |
| `mge.camera.setViewOptions(key, { shaders = true }, flags)` | Turns on the post shaders for a view that a mod draws itself. `key` is its `niRenderedTexture` or its `niCamera`, but not the world camera. The table names all the parts of Numidium that the view gets, and each call for the same view replaces the whole table. With nil in its place, the view has no options. `mge.render.shaders` must be true too, and `full_tier_max` under `[views]` in `mgeXE.toml` limits how many of these views a frame can have. It returns false if MGE XE refuses the key. [RENDERER.md](../RENDERER.md) has the other parts and `flags`. |
| `mge.camera.getViewOptions(key, flags)` | Returns a table with the options that were set for the key, or nil if it has none. |
| `mge.render.updateHDR` | True while the HDR measure is on (see `u.hdr`). Lua can set it. |
| `handle.enabled` | True while the shader is on. Lua can set it. |
| `handle.name` | The name of the shader. Read only. |
| `handle.orderPriority` | The priority of the shader (see `category`). Lua can set it. |
| `handle.variables` | A table from each variable name to its type letter. Read only. |
| `handle:reload()` | Reads the file and its textures again. The variables go back to the values of the file. See the notes below. |
| `handle.<variable>` | A variable of the header. An unknown name gives nil, and setting it does nothing. |
| `mge.enableShader({ shader = "..." })`, `mge.disableShader({ shader = "..." })` | Old calls that turn a shader on or off. |
| `mge.setShaderFloat({ shader = "...", variable = "...", value = 1.0 })` | An old call that sets a variable to a number. |
| `mge.setShaderLong({ shader = "...", variable = "...", value = 1 })` | An old call that sets a whole number. In the header of a WGSL file, only `mgeflags` is a whole number. See the notes below. |
| `mge.setShaderVector4({ shader = "...", variable = "...", value = { 1.0, 1.0, 1.0, 1.0 } })` | An old call that sets a variable from a list of exactly 4 numbers. Numbers that have no place in the variable are not used. It returns false if it does not find the shader or the variable, or if the list does not have exactly 4 items. |

The type letters, and the Lua values that set them:

| Letter | In the header | Lua value |
| --- | --- | --- |
| `f` | `f32` | A number. |
| `F` | `f32[N]` | A list of numbers. |
| `2`, `3`, `4` | `vec2`, `vec3`, `vec4` | A vector object of MWSE with that size, or a list of its numbers. Reading it gives the vector object. |
| `V` | `vec2[N]`, `vec3[N]`, `vec4[N]` | A list of vector objects with 4 numbers, also for `vec2` and `vec3`. Reading it gives a list of the same kind. When Lua sets it, MWSE skips items of any other type. The shader can then get old numbers in their places, so use only these vector objects. |
| `i` | `mgeflags`, if the header has it | A whole number. |

- Setting `mgeflags` from Lua does not change when the shader runs. The renderer uses the
  number in the header. Its log has one line for each shader:
  `post: <name>: a mod sets variables that the shader does not have here: ...`.
- `reload()` gives true on this renderer, also when the new file is missing, has a wrong header
  or does not compile. `mgeXE-shaders.txt` in the game folder has the result. After a missing
  file or a wrong header, the handle has no variables until a reload finds a correct file.
- Numidium cuts the names of shaders and variables to 63 characters when it sends them to the
  renderer.
- Do not name a variable `enabled`, `name`, `orderPriority`, `variables` or `reload`, because
  the handle has its own members with these names.

## Water shaders

Sources: `assets/Data Files/shaders/core/XE Mod Water Volume.wgsl` (the interface),
`XE Mod Water.wgsl` and `XE Common.wgsl` in the same folder (the shared code), and
`water_shader_source` and `shader_with` in `mgeHost64/src/renderer/water/volume.rs` (the rules
and how the parts are joined). The guide is [water-shaders.md](water-shaders.md), under "The
shader file".

### The file

| Part | Value | Description |
| --- | --- | --- |
| The first line | `//! interface: mge-xe-water-wgsl 1` | Needed. The first lines that start with `//!` can have only this key. Any other key makes the renderer refuse the file. |
| The function of the mod | `fn water_shader(surface: WaterSurface) -> vec4f` | Needed. It gives the colour of a pixel. The standard one gives 1 as its alpha. |
| The name | `shader=<name>` in the look of the surface | It is not case sensitive, and the renderer uses at most its first 31 bytes. |

The renderer does not call `water_shader` in these cases:

- The camera is under water. Each surface then has the built-in look from below.
- The debug view `fog` is on.
- The surface is far water (`look.distant` is true), and the pixel is behind something else, or
  it is where the game draws the mesh itself. The renderer does not draw that pixel.

### `WaterSurface`

This is the input of `water_shader`.

| Field | Type | Description |
| --- | --- | --- |
| `world` | `vec3f` | The place in the world. |
| `facing` | `vec3f` | The direction in which the mesh faces, of length 1. A mesh without normals faces up. |
| `tint` | `vec3f` | The colour of the water, from the emissive colour of the material. Black means the usual colour. |
| `color` | `vec4f` | The vertex colour, or white without one. Far water has white and the alpha of the mesh if the look has `opacity=vertex`. Otherwise, its alpha is 1. |
| `uv` | `vec4f` | The texture coordinates. xy has the first set and zw the second. With one set, and for far water, zw is the same as xy. A mesh without coordinates has 0. |
| `flat` | `vec3f` | The place in the plane of the ripples, in world units. On a level surface, it is the place in the world. |
| `screen` | `vec2f` | The place in the picture, 0 to 1. |
| `pixel` | `vec2f` | The place in the picture, in pixels. |
| `view_depth` | `f32` | The distance along the view axis, in world units. |

### `WaterLook`

`surface_look` gives this. A look line in the mesh or `MGE_WaterLookSet` sets the look. The
last column has the standard value.

| Field | Type | Description | Standard |
| --- | --- | --- | --- |
| `drift` | `vec2f` | How the ripples move in the world, in units for each second. | 0, 0 |
| `speed` | `f32` | The speed of the ripples. | 1 |
| `scale` | `f32` | The size of the ripples. | 1 |
| `glow` | `f32` | The light of the surface itself, 0 to 1. | 0 |
| `opacity` | `f32` | 1 is all water. A lower value shows what is behind it. With `opacity=vertex`, it is multiplied by the vertex alpha. | 1 |
| `clarity` | `f32` | Over how many units of water the things below fade into the colour of deep water. It is at least 1. | 800 |
| `tint` | `vec3f` | The vertex colour if the look uses it, else white. | 1, 1, 1 |
| `reflects_scene` | `bool` | True if the surface can reflect the picture. Otherwise, it reflects only the sky. | true |
| `distant` | `bool` | True for far water, which is a part of distant land. It has no second texture. | not set by the look |
| `no_depth_test` | `bool` | True if the mesh is drawn without the depth test. | not set by the look |
| `p0` to `p3` | `vec4f` | Free values, from the keys `p0` to `p3` of the look. Your shader decides what they mean. | 0 |

### `WaterShade`

`shade_water` and `shade_water_rippled` give this. It does not have the glow and the opacity
yet.

| Field | Type | Description |
| --- | --- | --- |
| `colour` | `vec3f` | The colour of the water, with the fog. |
| `eye_vec` | `vec3f` | The direction from the camera to the place, of length 1. |
| `dist` | `f32` | The distance from the camera, in world units. |
| `fog` | `vec4f` | rgb is the colour that the fog adds. a is how much of the colour behind the fog is left. |
| `ripple` | `vec3f` | The normal of the ripples as on a level surface, with z up. |
| `face` | `vec3f` | The direction in which the surface faces, on the side of the camera. |
| `ray_depth` | `f32` | How far the view ray goes through the water, in world units. The value is 4000 or more where the water is deep. |
| `water_depth` | `f32` | How deep that point is under the surface, in world units. |
| `sun` | `f32` | How much sunlight reaches the place, 0 to 1. It is 1 without shadows on water volumes. |

### Functions, textures and samplers of the interface

| Name | Description |
| --- | --- |
| `surface_look(surface: WaterSurface) -> WaterLook` | The look of the surface. |
| `standard_ripple(surface: WaterSurface, look: WaterLook) -> vec3f` | The normal of the standard ripples as on a level surface, with z up. |
| `shade_water(surface: WaterSurface, look: WaterLook) -> WaterShade` | The standard shading with the standard ripples. |
| `shade_water_rippled(surface: WaterSurface, look: WaterLook, ripple: vec3f) -> WaterShade` | The standard shading with your ripples. `ripple` has length 1, with z up. |
| `finish_water(surface: WaterSurface, shade: WaterShade, look: WaterLook) -> vec4f` | Adds the glow and the opacity. Its alpha is 1. |
| `fog_apply(colour: vec3f, fog: vec4f) -> vec3f` | Puts the fog of a `WaterShade` on a colour. |
| `water_time() -> f32` | The time of the water, in seconds. |
| `mesh0: texture_2d<f32>` | The base texture of the mesh, or white without one. |
| `mesh1: texture_2d<f32>` | The second texture of the mesh: a dark, detail or decal map. Without one, and for far water, it is transparent black. |
| `mesh_sampler: sampler` | Mixes the nearest pixels and mip levels, and repeats the texture. |

### Other shared functions

A water shader can also call these functions, but they can change. In the tables below,
"uniform flow" means that the function uses `textureSample` or `fwidth`. WGSL needs uniform
control flow for them, as the guide explains. `standard_ripple`, `shade_water` and
`shade_water_rippled` need it too.

If the file has one of the words `reflection`, `mirror_depth`, `mirror_way`,
`reflection_soft`, `reflection_at` or `underwater` outside a comment, the renderer draws the
reflection in every frame that has water. This can cost time, also when no surface uses the
shader.

From `XE Mod Water.wgsl`:

| Function | Description |
| --- | --- |
| `fog_water(direction: vec3f, distance: f32) -> vec4f` | The fog over the water for a direction from the camera and a distance. Its parts are those of `WaterShade.fog`. |
| `wave_at(coords: vec3f) -> vec4f` | Reads the wave texture: x and y are the place, and z is the time. Uniform flow. |
| `ripples_on(normal: vec2f, close: vec2f, world_xy: vec2f) -> vec2f` | Adds the ripples of the rain and the player to `normal`. `close` is the close wave coordinate. Without the dynamic waves, `normal` does not change. |
| `distance_at(uv: vec2f) -> f32` | The distance along the view axis of what the game drew at a place in the picture. It is 1e30 where the game drew nothing. |
| `land_distance_at(uv: vec2f) -> f32` | The same for the distant land. |
| `ground_at(uv: vec2f, with_land: bool) -> f32` | The same for the nearer of the two. With `with_land` false, it is only what the game drew. |
| `mirror_way(uv: vec2f, w: f32) -> f32` | The distance along the view axis from the water to what the reflection shows. `w` is the view depth of the water. |
| `reflection_soft(uv: vec2f, w: f32, stretch: f32) -> vec3f` | The reflection with a blur that is sharp at the waterline. |
| `reflection_at(uv: vec2f, w: f32, stretch: f32) -> vec3f` | The reflection at a place in the picture, with the blur of the settings. `w` is the view depth. `stretch` makes only the blur of `reflection_soft` taller. |
| `depth_base(tint: vec3f) -> vec3f` | The colour of deep water without fog. Black for `tint` gives the usual colour. |
| `depth_base_sun(tint: vec3f, sun: f32) -> vec3f` | The same. `sun` is how much sunlight reaches the place, 0 to 1. |
| `deep_color(fog: vec4f, tint: vec3f) -> vec3f` | The colour of deep water with the fog. |
| `transmission(tint: vec3f, depth: f32) -> vec3f` | How much light is left after `depth` units of water of a colour. It is all of the light for a black `tint`. |
| `sky_color(direction: vec3f) -> vec3f` | The colour of the sky in a direction, with the scattering when it is on. |
| `tilt_to(up: vec3f, v: vec3f) -> vec3f` | Turns `v` in the same way that turns straight up to `up`. |
| `reflection_sample(origin: vec4f, direction: vec4f, travelled: f32, with_land: bool) -> vec3f` | One step of `reflect_scene`, in clip space. xy is the place in the picture, and z is how far the ray is behind what was drawn there. |
| `reflect_scene(origin: vec3f, direction: vec3f, with_land: bool) -> vec4f` | Follows a reflected ray through the picture, from a place in the world. rgb is the colour that it meets. a is how much to trust it, 0 to 1, with 0 for nothing. |
| `refraction(uv: vec2f, w: f32, reffactor: vec2f, eye_vec: vec3f, normal: vec3f, deep: vec3f, tint: vec3f, clarity: f32, look_tint: vec3f, with_land: bool, light: f32) -> Refraction` | What the water shows of the things under it. `uv` and `w` are the place and its view depth, `reffactor` is the shift of the waves, `deep` is the colour of deep water, and `light` multiplies the colour of the bottom. Uniform flow. |
| `sun_glint(eye_vec: vec3f, normal: vec3f, fog_a: f32) -> vec3f` | The sunlight that the water mirrors to the camera. `fog_a` is the a of the fog. |
| `underwater(uv: vec2f, w: f32, texcoords: vec4f, world_xy: vec2f, eye_vec: vec3f, dist: f32) -> vec4f` | The built-in look of the water from below. Uniform flow. |
| `underwater_clear(dist: f32) -> f32` | How much of the picture behind the water is left from below: `exp(-dist / 500)`. |
| `water_fog_view(eye_vec: vec3f, dist: f32) -> vec4f` | The fog as grey, for the debug view `fog`, or black for `glow`. |
| `water_normal(texcoords: vec4f, distance: f32, world_xy: vec2f) -> vec3f` | The built-in normal of the waves. A core mod changes it only for the standard look. Uniform flow. |
| `caustic_light(under: vec3f, sun: vec3f, time: f32, distance: f32, strength: f32) -> f32` | What the caustics add to 1 for a point under the water. `under` has the point's x and y, and its height above the surface as z (below 0 under the water). `sun` is the direction in which the sunlight goes. `time` is the time of the water, and `distance` is the distance from the camera. Uniform flow. |

`Refraction` has these fields: `color: vec3f`, `shore: f32` (1 where very shallow water shows
the bottom as it is) and `depth_first: f32`. The last one is the difference in view depth
between the water and what is under it.

From `XE Mod Water Volume.wgsl`:

| Function | Description |
| --- | --- |
| `bed_factor(under: vec3f, distance: f32, caustics: f32, fade: f32) -> vec3f` | The factor of the caustics on what is under the surface: `1 + caustics`. |
| `pool_level: f32` | A private variable: the height of the surface at the pixel, in world units. |
| `sunlight_at(place: vec3f) -> f32` | How much sunlight reaches a place in the world, 0 to 1. It is 1 without shadows on water volumes, and past the last cascade of the shadow map. |
| `light_strength(light: Light, distance: f32, direction: vec3f) -> f32` | The strength of a point or spot light at a distance. `direction` goes from the place to the light. |
| `point_lights(place: vec3f, eye_vec: vec3f, normal: vec3f, face: vec3f, pixel: vec2f, view_z: f32) -> Lit` | The light of the lamps and fires at a place. `pixel` and `view_z` are the pixel and its view depth. It is 0 when the lights on water volumes are off. |
| `glow_colour(tint: vec3f) -> vec3f` | The `tint`, or a water blue when it is black. |
| `shadow_map_compare`, `shadow_texel`, `shadow_kernel`, `shadow_normal_offset`, `shadow_receiver_bias`, `shadow_texel_size`, `shadow_depth_range`, `shadow_slice_end`, `shadow_band`, `shadow_place`, `shadow_history` | The shadow library. See [Shadow](#shadow). For `shadow_place` here, `p.xyz` is the place in the world less the place of the camera, and `p.w` is 1. `shadow_history` gives its `own` here: the water volumes keep their own shadow. |

`Lit` has these fields: `glint: vec3f` (the lights in the ripples) and `glow: vec3f` (their
light in the water).

From `XE Mod Shadow.wgsl`, `XE Common.wgsl`, and `host/src/depth.rs` and `host/src/spot.rs` of
nirender:

| Function | Description |
| --- | --- |
| `shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32` | The shadow hook: the built-in one, or the one of a [core mod](#shadow). |
| `shadow_cascade_of(z: f32) -> vec2f` | For a distance along the view axis: the cascade (x, or 4 past the last one), and the weight of the next cascade (y, 0 to 1). |
| `shadow_cascade_amount(cascade: u32, p: vec4f, n: vec4f) -> f32` | The shadow in one cascade, 0 to 1. `p` is the point for `shadow_place`. `n` is the normal offset in the space of `p` (w 0): the unit normal times 1 less its light from the sun, or 0 where there is no normal. |
| `shadow_of_cascades(z: f32, p: vec4f, n: vec4f) -> f32` | The shadow, 0 to 1, at a distance `z` along the view axis. |
| `shadow_of_cascades_temporal(z: f32, p: vec4f, n: vec4f) -> f32` | The same with the temporal history of the frame before, where the home has it (`shadow_history`). |
| `shadow_history_place(clip: vec4f) -> vec3f` | The place in the history of a point at the clip place `clip` on the screen of the history's frame: xy its uv (0 to 1, y down), z its distance along the view axis then; all 0 behind that camera or outside its picture. |
| `shadow_history_take(h: vec2f, distance: f32, own: f32, temporal: vec4f) -> f32` | The shadow of a point from the history `h` at its place (r the shadow, g the distance of that pixel): `own` where the pixel is at another distance (another surface), else the history within `temporal.y` of `own`. |
| `fog_view_on() -> bool` | True while the debug view `fog` or `glow` is on. |
| `fog_view_color(amount: f32) -> vec3f` | The colour to give then: grey by the part `amount` that the fog took, or black in the view `glow`. |
| `air_scattering(direction: vec3f, depth: f32, sun: vec3f, sky: vec3f, outscatter: vec3f, inscatter: vec3f, altitude: vec3f) -> vec3f` | The light that the air adds in a direction. `depth` is the depth of the air, 0 to 1, with 1 for the sky. Test first that the scattering is on (`u.sky.w > 0.5`). |
| `clip_with(relative: mat4x4f, world: vec3f) -> vec4f` | The clip position of a place in the world. The matrix must be relative to the camera. |
| `clip_of(world: vec3f) -> vec4f` | The same with `u.relative`. |
| `depth_empty(d: f32) -> bool` | True if a value from a depth texture means that nothing was drawn. |
| `depth_nearer(a: f32, b: f32) -> f32` | The nearer of two depth values. |
| `view_distance(d: f32, t: vec2f) -> f32` | The distance along the view axis of a depth value. `t` has the two depth numbers of the projection. |
| `depth_at_distance(z: f32, t: vec2f) -> f32` | The depth value of a distance along the view axis. |
| `spot_cone(light: Light, direction: vec3f) -> f32` | How much light the cone of a spot light gives, 0 to 1. It is 1 for other lights. `direction` goes from the place to the light. |

`DEPTH_REVERSED: bool` is true when near things have the depth value 1 and far things have 0.
`LIGHT_REACH_MAX` is the largest reach of a light. Before the check, the renderer replaces
this text by `8192.0` everywhere, also in your file. So no name in your file can contain it.

### Other shared values

A water shader can also read these values, but they can change.

`u: View` has the values of the camera's view (`mgeHost64/src/renderer/view.rs`):

| Field | Type | Description |
| --- | --- | --- |
| `view_projection` | `mat4x4f` | The view and the projection, for a place in the world. Far from the origin of the world, it is not exact. Use `clip_of`. |
| `relative` | `mat4x4f` | The same for a place less the place of the camera. |
| `eye` | `vec4f` | xyz is the place of the camera in the world. w is 0. |
| `fog_color` | `vec4f` | The far fog colour of the weather. In a plain interior, it is the game's fog colour. |
| `fog` | `vec4f` | The start (x) and divisor (y) of the exponential fog, and the start (z) and end (w) of the linear fog, in world units. |
| `flags` | `vec4f` | x is 1 for the exponential fog past the game's view range. w is the height of the engine's water plane. A view of a reflection uses y and z. |
| `sun_direction` | `vec4f` | xyz is the direction in which the sunlight goes. Without one, it is straight down. |
| `sun_color` | `vec4f` | The colour of the sun, or 0 without a sun direction. |
| `ambient` | `vec4f` | The sun's ambient light plus that of the scene. |
| `sun_pos` | `vec4f` | xyz is the direction to the sun, and w is the good weather value. All of it is 0 while the scattering is off. |
| `sky` | `vec4f` | rgb is the sky colour with the far scatter colour. w is 1 while the scattering is on. All of it is 0 while it is off. |
| `outscatter`, `inscatter` | `vec4f` | The two scatter colours, or 0 while the scattering is off. |
| `sun_altitude` | `vec4f` | xyz has the three values of the sun's height for the scattering, or 0 while the scattering is off. |
| `debug` | `vec4f` | x is 1 while the debug view `fog` or `glow` is on. y is 1 with `glow`. |

In the fields from `sun_direction` to `sun_altitude`, a `w` that has no description is 0.

`water: Water` has the values of the water (`mgeHost64/src/renderer/water/shading.rs`). In a
plain interior, the direction to the sun is straight down, and the sun's visibility and the
good weather value are 0. The sky colour is then the game's fog colour.

| Field | Type | Description |
| --- | --- | --- |
| `view` | `mat4x4f` | The view matrix. `vec3f(water.view[0].z, water.view[1].z, water.view[2].z)` is the view axis. |
| `world` | `vec4f` | The camera's x and y, and the water level (z). |
| `time` | `vec4f` | x is the time of the simulation, in seconds. |
| `sun_pos` | `vec4f` | xyz is the direction to the sun, and w is the sun's visibility. |
| `sun_col` | `vec4f` | rgb is `sun_color` times the sunlight factor, `1 - (1 - visibility)^2`. w is the wind factor, `(length(wind) + 1.5) / 140`. |
| `sky_col` | `vec4f` | rgb is the sky colour, and w is the good weather value. |
| `modes` | `vec4f` | x is the term of the debug view `water`. y is 1 when the camera is under water. z is 1 in a plain interior. |
| `projection` | `vec4f` | xy has the two depth numbers of the game's projection, for `view_distance`. z is the most that the blur can be taller than it is wide. w is the last mip level of the reflection. |
| `size` | `vec4f` | xy is the size of the picture in pixels. z is the view depth where the sea plane ends, or 0 for no end. w is the blur of the reflection: 0 for none, 1 for six reads, and 2 for a blur that is sharp at the waterline. |
| `wave` | `vec4f` | xy is the place in the world of the corner of `player_waves`. z is the height of the dynamic waves. w is 1 while they are on. All of it is 0 while they are off. |
| `mirror` | `vec4f` | xy has the two depth numbers of the reflection's projection. z is the first number of the game's projection. w is the widest angle of the blur, in radians. |
| `land` | `vec4f` | xy has the two depth numbers of the distant land's projection. zw has the two numbers for the clip depth of the sea plane. |
| `sun_color` | `vec4f` | rgb is the colour of the sun without the sunlight factor. |
| `wind` | `vec4f` | xy is the wind of the weather. |

`s: Surface` has the values of this surface. Use `surface_look` where you can.

| Field | Type | Description |
| --- | --- | --- |
| `world` | `mat4x4f` | The world matrix of the mesh. |
| `tint` | `vec4f` | rgb is the colour of the water, but it is 0 for far water. Use `surface.tint`. w is 1 if the surface reflects the picture. |
| `anchor` | `vec4f` | xyz is the place of the mesh. The ripples of a sloped surface turn about it. |
| `sky` | `vec4f` | rgb is a colour in place of the sky, and a is how much of it to use. |
| `flow` | `vec4f` | The drift (xy), speed (z) and size (w) of the ripples. |
| `look` | `vec3f` | The glow, the opacity and the clarity. |
| `flags` | `u32` | Bits: 1 for normals, 2 for vertex colours, 4 for a tint from the vertex colour, 8 for an opacity from the vertex alpha, and 16 for no depth test. |
| `clip` | `mat4x4f` | The view and the projection of this surface, for `clip_with`. |
| `far` | `vec4f` | x is 1 for far water. y is the view depth before which far water is not drawn. z is how far away it reflects the picture. Near the player, all of it is 0. |
| `params` | `array<vec4f, 4>` | The free values `p0` to `p3`. |

The light on the surface. `lighting` has the type `Lighting`:

| Name | Type | Description |
| --- | --- | --- |
| `lighting.sun` | `vec4f` | xyz is the direction in which the sunlight goes. w is the strength of the caustics, or 0 for none. |
| `lighting.origin` | `vec4f` | xyz is the point that the lights' places are relative to. w has bits: 1 for the shadow, 2 for the lights, and 4 for the caustics on what is under the surface. |
| `lighting.underwater` | `vec4f` | rgb is the colour of the water, and w its weight in the sun of the game. |
| `shadow_receiver.cascades` | `array<mat4x4f, 4>` | For each cascade, a matrix for a place less the place of the camera. `shadow_receiver` has the type `ShadowReceiver` of `XE Mod Shadow.wgsl`. |
| `shadow_receiver.ends`, `shadow_receiver.ranges` | `vec4f` | The far ends of the cascades along the view axis, and the depth range of each cascade divided by 16384. |
| `shadow_receiver.axis` | `vec4f` | xyz is the view axis. w is the part of a cascade that blends with the next one. |
| `shadow_receiver.filter_values` | `vec4f` | The receiver bias, the normal offset, the kernel, and 1 over the resolution of a cascade. |
| `shadow_receiver.texels` | `vec4f` | The size of a texel of each cascade, in world units. |
| `lights` | `array<Light>` | The lights. `Light` has the fields `diffuse`, `ambient`, `position`, `direction`, `attenuation` and `cone`. They are those of `FrameLight` in [Lights of the frame](#lights-of-the-frame). Add `lighting.origin.xyz` to `position.xyz` to get the place in the world. |
| `clusters`, `cluster_table`, `cluster_indexes` | `Clusters`, `array<vec2u>`, `array<u32>` | These show which lights reach a part of the picture. `point_lights` shows how to read them. `clusters.grid` is a `vec4u`, with the sizes of the grid in xyz and 0 in w without clusters. `clusters.screen.xy` changes a pixel into a place in the grid. `clusters.depth.xyz` has two numbers that change the logarithm of a view depth into a part of the grid, and the smallest view depth. `screen` and `depth` are `vec4f`, and their other numbers are not known. |

The distant lamps are in the view group that each water shader gets. The standard water
shader does not read them. Sources: `mgeHost64/src/renderer/lamp_grid.rs`.

| Name | Type | Description |
| --- | --- | --- |
| `lamp_values` | `LampValues` | The values of the lamps and their grid: `grid` (`vec4i`), `counts` (`vec4u`), and the `vec4f` fields `values`, `camera_z`, `haze`, `haze_end` and `motion`. The comments in the source describe them. |
| `lamps` | `array<Lamp>` | The lamps: `position: vec3f`, `end: f32`, `color: vec3f`, `flags: u32`, `terms: vec3f`, `wrap: f32`, `bias: f32`, `phase: f32`, `pad1: f32` and `pad2: f32`. See `GpuLamp` in the source. |
| `lamp_grid` | `array<u32>` | The grid that finds the lamps of a place. |

The textures and samplers:

| Name | Type | Description |
| --- | --- | --- |
| `picture` | `texture_2d<f32>` | The picture behind the water. |
| `reflection` | `texture_2d<f32>` | The reflection of the sea plane. |
| `waves` | `texture_3d<f32>` | The wave texture. See `watertexture` in [Textures and samplers](#textures-and-samplers). |
| `rain`, `player_waves` | `texture_2d<f32>` | The ripples of the rain and of the player. The water adds their blue to the x of the ripples and their alpha to the y. They are flat without the dynamic waves. `player_waves` covers 1280 by 1280 units from `water.wave.xy`. |
| `depth` | `texture_depth_2d` | The depth of what the game drew. Use `distance_at`. |
| `land_depth` | `texture_depth_2d` | The depth of the distant land. Use `land_distance_at`. |
| `mirror_depth` | `texture_depth_2d` | The depth of the reflection. Use `mirror_way`. |
| `shadow_map` | `texture_depth_2d_array` | The shadow map, one layer for each cascade. Use the shadow functions. |
| `shadow_sampler` | `sampler_comparison` | The compare of the shadow map (bilinear, LessEqual). |
| `clamp_sampler` | `sampler` | Mixes the nearest pixels and mip levels, and repeats the edge. |
| `wave_sampler` | `sampler` | Mixes the nearest pixels, and repeats the texture. |

The shared code also has the debug constant `WATER_DEBUG`, the struct `Out`, and the entry
points `vs`, `vs_far`, `fs` and `fs_depth`. A mod does not use them, but their names are taken.

### When a water shader fails

The renderer checks a file when a look first names it. It does not read the file again in the
same session. If the file is missing or fails, the
surface gets the standard look. The log has the line
`water shader <name>: the standard look in its place: <reason>`. A correct file gives
`water shader <name>: loaded`. The guide says which log it is.

## Core mods

Sources: `mgeHost64/src/renderer/core_mods.rs` (the rules, the hooks and the libraries), and
the parts of the shared shaders that each section names. The guide is
[core-mods.md](core-mods.md). It has longer descriptions, examples and limits.

### The files

A mod can give these files in `Data Files/shaders/core-mods`. Each starts with the line
`//! interface: mge-xe-core 2`. A file with `mge-xe-core 1` also loads, except
`XE Mod Shadow.wgsl`.

| File | What it can have |
| --- | --- |
| `XE Mod Shadow.wgsl` | The hook `shadow_filter`. A file of interface 1 is dropped. |
| `XE Mod Shadow Data.wgsl` | No code, only the line `//! values: ...`. |
| `XE Mod Water.wgsl` | The hooks `water_vertex`, `water_normal`, `water_color` and `underwater_color`. |
| `XE Mod Sky.wgsl` | The hook `clouds_color`. |
| `XE Mod Particles.wgsl` | The hook `particle_color`. |
| `XE Mod Grass.wgsl` | The hooks `grass_sink`, `grass_sway` and `grass_light`. |
| `XE Mod Caustics.wgsl` | The hooks `caustics_factor` and `caustics_reach`. |
| `XE Mod Lighting.wgsl` | The hooks `point_light_falloff`, `material_color` and `sun_shadow_color`. |

- A hook that a file does not define keeps its built-in version.
- A hook can call the other hooks of its file, and the library of its file. Nothing else of the
  shared code is part of the interface.
- If a file breaks a rule or fails its check, only that file is dropped, but the two shadow files
  are dropped together. The guide lists the log lines under "The log".
- The renderer reads the files at the start, and again when a mod calls
  `mge.reloadDistantLand()`.
- The renderer runs no `.fx` file. The files in `Data Files/shaders/core` are its own, so do
  not replace them.

### The sun and the ambient light

The sun colour and the ambient light that the hooks get are the game's: the colours of the
weather (Morrowind.ini, or `tes3weather` from a mod), in each mode of per-pixel lighting.

### Shadow

The hook runs in three shaders: the one for the game's draws (the world shader), the grass,
and the water volumes. The built-in hook is the part `shadow_filter` of
`shaders/core/XE Mod Shadow.wgsl`: a tent filter of 5 x 5 texels from 9 bilinear compares
(3 x 3 texels from 4 compares with the setting `shadow.kernel` 3).

| Hook | Description |
| --- | --- |
| `shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32` | The shadow, 0 (lit) to 1. `uv` is the place in the cascade, 0 to 1. `depth` is the depth of the place in the cascade, 0 at the sun side and 1 at the far end, with the receiver bias in it. The hook runs in the pixel stage for each cascade that the pixel uses, at most two. |

| Library | Description |
| --- | --- |
| `shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32` | One compare of a cascade (0 to 3) with a bilinear filter of 2 x 2 texels: 1 where `depth` is at or before the depth in the map, 0 behind it. `uv` is 0 to 1 over the cascade. |
| `shadow_texel() -> f32` | 1 over the resolution of a cascade. |
| `shadow_kernel() -> f32` | 5 or 3 for the tent filter of that width in texels, 1 for one compare (the setting `shadow.kernel`). |
| `shadow_normal_offset() -> f32` | The normal offset, in texels (the setting `shadow.normal_offset`). |
| `shadow_receiver_bias() -> f32` | The receiver bias, divided by 16384 world units (the setting `shadow.bias`). |
| `shadow_texel_size(cascade: u32) -> f32` | The size of a texel of a cascade, in world units. |
| `shadow_depth_range(cascade: u32) -> f32` | The depth range of a cascade, divided by 16384. |
| `shadow_slice_end(cascade: u32) -> f32` | The far end of a cascade along the view axis, in world units. |
| `shadow_band() -> f32` | The last part of each cascade's slice, where a pixel blends with the next cascade (the setting `shadow.blend`). |
| `shadow_place(cascade: u32, p: vec4f) -> vec3f` | The place of a point in a cascade. x and y are -1 to 1, and z is the depth, 0 to 1. Each shader has its own kind of point, and the hook does not get it. |
| `shadow_history(p: vec4f, own: f32) -> f32` | The temporal history of the shadow (the setting `shadow.temporal`) at the home's point `p`: the shadow of the frame before at the place where the point was then, within the setting `shadow.temporal_clamp` of `own`, the point's own shadow of this frame. `own` where the history does not serve: a home without it (the water volumes), a reflection, a view of its own, another surface there, and a frame after a reset. The hook does not call it; the renderer does, after the cascades (`shadow_of_cascades_temporal`). |

The keys in the `values` line of `XE Mod Shadow Data.wgsl`. You can leave out any key. A key
that is not here, a wrong number of values, or a value out of range drops both shadow files.

| Key | Values | Built-in | Range | Description |
| --- | --- | --- | --- | --- |
| `shade` | 1 | 0.4 | 0.01 or more | How much a shadow reduces the light. |
| `shade_color` | 3 | 1.0 0.97 0.81 | 0 to 1 each | How much the shadow changes red, green and blue. |
| `esm_c` | 1 | 60 | more than 0, at most 88 | Interface 1 only. It is checked and not used. |
| `esm_bias` | 1 | 0.12 | any number | Interface 1 only. It is checked and not used. |

### Water

The hooks run in the shader for the sea plane, which is also the water of an interior. The
standard look of the water volumes takes `water_normal` too, when the file fits there
([core-mods.md](core-mods.md), "Sea mods in the water volumes"). The built-in hooks and the
library are in `shaders/core/XE Mod Water.wgsl`.

| Hook | Where it runs | Description |
| --- | --- | --- |
| `water_vertex(start: vec3f) -> WaterVertex` | vertex | Moves a vertex. `start` is its place in the world, at the water level. |
| `water_normal(texcoords: vec4f, distance: f32, world_xy: vec2f) -> vec3f` | pixel | The normal of the water, of length 1 and with z up. Both built-in colour hooks call it. `texcoords` has the wave coordinates, `distance` is the distance from the camera, and `world_xy` is the place in the world. |
| `water_color(p: WaterPixel) -> vec4f` | pixel | The colour of the water from above. |
| `underwater_color(p: WaterPixel) -> vec4f` | pixel | The colour of the water from below. |

| `WaterVertex` | Type | Description |
| --- | --- | --- |
| `world` | `vec3f` | The place in the world where the vertex is drawn. |
| `texcoords` | `vec4f` | The far (xy) and close (zw) wave coordinates. |
| `lowered` | `f32` | How far under `world` the reflection is read, in world units. |

| `WaterPixel` | Type | Description |
| --- | --- | --- |
| `uv` | `vec2f` | The place in the picture, 0 to 1. |
| `clip_w` | `f32` | The distance along the view axis, in world units. |
| `texcoords` | `vec4f` | The far (xy) and close (zw) wave coordinates. |
| `world` | `vec3f` | The place in the world. |
| `eye_vec` | `vec3f` | The direction from the camera to the place, of length 1. |
| `distance` | `f32` | The distance from the camera, in world units. |
| `reflect_uv` | `vec2f` | Where to read the reflection in the picture. |
| `reflect_w` | `f32` | The distance along the view axis of that point, in world units. |

`water_vertex` can call only the functions with "both" in the second column. If it calls
another one, the file is dropped.

| Library | Where it works | Description |
| --- | --- | --- |
| `reflection_at(uv: vec2f, w: f32, stretch: f32) -> vec3f` | pixel | The reflection at a place in the picture, with the blur of the settings. `w` is the view depth. `stretch` (1 or more) makes the blur that is sharp at the waterline taller. |
| `fog_water(direction: vec3f, distance: f32) -> vec4f` | both | The fog over the water. rgb is the colour that it adds, and a is how much of the other colour is left. |
| `sun_glint(eye_vec: vec3f, normal: vec3f, fog_a: f32) -> vec3f` | both | The sunlight that the water mirrors to the camera. |
| `deep_color(fog: vec4f, tint: vec3f) -> vec3f` | both | The colour of deep water with the fog. Black for `tint` gives the usual colour. |
| `transmission(tint: vec3f, depth: f32) -> vec3f` | both | How much light is left after `depth` units of water of a colour. |
| `sky_color(direction: vec3f) -> vec3f` | both | The colour of the sky in a direction. |
| `picture_at(uv: vec2f) -> vec3f` | pixel | The picture behind the water. |
| `ground_distance_at(uv: vec2f) -> f32` | pixel | The distance along the view axis of the nearest thing at a place in the picture, also in the distant land. |
| `wave_at(coords: vec3f) -> vec4f` | pixel | The wave texture: x and y are the place, and z is the time. |
| `ripples_on(normal: vec2f, close: vec2f, world_xy: vec2f) -> vec2f` | pixel | Adds the ripples of the rain and the player. Without the dynamic waves, `normal` does not change. |
| `wave_level_at(coords: vec3f) -> vec4f` | both | The wave texture at level 0. |
| `water_level() -> f32` | both | The water level, in world units. |
| `water_near_fog(distance: f32) -> f32` | both | The game's linear fog: 1 for none, and 0 for all. |
| `water_dynamic_waves() -> bool` | both | True while the dynamic waves are on. |
| `water_time() -> f32` | both | The time of the simulation, in seconds. |
| `water_sun_direction() -> vec3f` | both | The direction to the sun. When the sun is not visible, its z is turned over at the horizon. In a plain interior, it is straight down. |
| `water_sun_visibility() -> f32` | both | The visibility of the sun, 0 to 1. It is 0 in a plain interior. |
| `water_sun_color() -> vec3f` | both | The colour of the sun without the sunlight factor. |
| `water_wind() -> vec2f` | both | The wind of the weather. Its unit is not known. |
| `water_sky_color() -> vec3f` | both | The colour of the sky. In a plain interior, it is the game's fog colour. |
| `water_fog_color() -> vec3f` | both | The far fog colour. In a plain interior, it is the game's fog colour. |
| `water_eye() -> vec3f` | both | The place of the camera in the world. |
| `water_ambient_color() -> vec3f` | both | The sun's ambient light plus that of the scene. |
| `water_texel() -> vec2f` | both | 1 over the size of the picture in pixels. |
| `water_wave_height() -> f32` | both | The height of the dynamic waves, or 0 without them. |
| `water_is_interior() -> bool` | both | True in a plain interior. |

### Sky

The hook runs in the world shader. It colours each pixel of the clouds where Numidium draws its
own sky. The guide says when that is, under "The clouds hook". Without a file that defines
the hook, the game draws the clouds. `CloudPixel` and `cloud_texture` are in
`host/src/shader.wgsl` of nirender, `sky_fog_color` is in `shaders/core/XE Mod Sky.wgsl`, and
the other functions are in `SKY_LIBRARY_BODIES` of `mgeHost64/src/renderer.rs`.

| Hook | Description |
| --- | --- |
| `clouds_color(p: CloudPixel) -> vec4f` | The final colour and alpha. No light, tone curve or fog comes after it. The draw keeps its alpha test and its blend, depth and stencil states. It runs in the pixel stage. |

| `CloudPixel` | Type | Description |
| --- | --- | --- |
| `texcoords` | `vec2f` | The coordinate of the clouds' texture. |
| `color` | `vec4f` | The vertex colour. |
| `direction` | `vec3f` | The direction from the camera in the world, of length 1. |
| `pixel` | `vec2f` | The place in the picture, in pixels. |

| Library | Description |
| --- | --- |
| `cloud_texture(uv: vec2f) -> vec4f` | The clouds' texture at level 0. It also works in a branch. |
| `sky_fog_color(direction: vec3f) -> vec4f` | The colour of the sky's fog in a direction, with the scattering. Its alpha is 0. |
| `sky_time() -> f32` | The time of the simulation, in seconds. |
| `sky_sun_color() -> vec3f` | The colour of the sun, or 0 without a sun direction. |
| `sky_ambient_color() -> vec3f` | The sun's ambient light plus that of the scene. |
| `sky_sun_position() -> vec3f` | The direction to the sun. When the sun is not visible, its z is turned over at the horizon. |
| `sky_sun_visibility() -> f32` | The visibility of the sun, 0 to 1. |
| `sky_color_value() -> vec3f` | The colour of the sky. |
| `sky_fog_far_color() -> vec3f` | The far fog colour of the weather. |

### Particles

The hook runs in the world shader, for each pixel of the game's particle systems. It runs
after the texture stages and before the alpha test, the fog and the tone curve, which only
particles lit for each pixel have.
`ParticlePixel`, `particle_texture` and `particle_adds` are in `host/src/shader.wgsl` of
nirender. `particle_time` is in `PARTICLE_LIBRARY_BODIES` of `mgeHost64/src/renderer.rs`.

| Hook | Description |
| --- | --- |
| `particle_color(p: ParticlePixel) -> vec4f` | The new colour and alpha. The built-in returns `p.color`. With `per_pixel_particles = false` (the default) or without per-pixel lighting, a draw with a texture stage has its result limited to 0 to 1. |

| `ParticlePixel` | Type | Description |
| --- | --- | --- |
| `color` | `vec4f` | The colour and alpha after the texture stages. |
| `vertex_color` | `vec4f` | The particle's own colour and alpha from the game, with its fade. |
| `texcoords` | `vec2f` | The first texture coordinate. Without a texture transform, it is 0 to 1 across the particle. |
| `pixel` | `vec2f` | The place in the picture, in pixels. |
| `distance` | `f32` | The distance along the view axis, in world units. |

| Library | Description |
| --- | --- |
| `particle_texture(uv: vec2f) -> vec4f` | The draw's first texture, at the same level as its first stage. It also works in a branch. |
| `particle_adds() -> bool` | True if the draw adds to the picture, as fire does. Fade such a particle to black. Fade the alpha of the others. |
| `particle_time() -> f32` | The same as `sky_time()`. The guide says what it is before the game sends a time. |

### Grass

The hooks run only in the grass shader, `shaders/core/XE Mod Grass.wgsl`, which also has the
library. The built-in hooks are in `core_mods.rs`.

| Hook | Where it runs | Description |
| --- | --- | --- |
| `grass_sink(world: vec3f, eye: vec3f, range: f32) -> f32` | vertex | How far a vertex sinks, in world units. `world` is its place in the world before it moves, `eye` is the place of the camera, and `range` is the distance where the grass ends. The built-in gives 0. |
| `grass_sway(moved: vec2f, red: f32) -> vec2f` | vertex | How far a vertex moves in x and y, in world units. `moved` is the move by the wind and the player, and `red` is the red of the vertex colour. The built-in gives `moved`. |
| `grass_light(facing: f32, normal_light: f32, red: f32) -> f32` | pixel | How much sunlight a blade gets. `facing` is the light on the side that the camera sees, and `normal_light` is the light for the vertex normal. The built-in gives `facing`, or `-0.3 * facing` when it is below 0. |

| Library | Description |
| --- | --- |
| `bnoise(x: f32) -> f32` | A smooth noise of one number, -1 to 1. |

### Caustics

The hooks run in the pass of the sea caustics, `shaders/core/XE Mod Caustics.wgsl`, which also
has the library. The standard look of the water volumes takes `caustics_factor` too, when the
file fits there. The built-in hooks and the struct `CausticsPixel` are in `core_mods.rs`.

| Hook | Where it runs | Description |
| --- | --- | --- |
| `caustics_factor(p: CausticsPixel) -> vec3f` | pixel | The factor of each channel that multiplies the picture at a pixel near or under the sea. `p.under` is the place of the pixel less the level of the sea, `p.distance` its view depth, `p.caustics` the term of the built-in caustics, and `p.fade` their fade, 0 to 1. The built-in gives `vec3f(1.0 + p.caustics)`. |
| `caustics_reach() -> f32` | pixel | How far above the level of the sea the pass covers, in world units. The built-in gives 0. |

| Library | Description |
| --- | --- |
| `caustics_time() -> f32` | The time of the waves. |
| `caustics_sun_direction() -> vec3f` | The direction that the sunlight goes in. |
| `caustics_sun_visibility() -> f32` | The visibility of the sun, 0 to 1. |
| `caustics_strength() -> f32` | The strength of the built-in caustics in this frame. |
| `caustics_eye() -> vec3f` | The place of the camera. |
| `caustics_level() -> f32` | The level of the sea, or that of the surface in a water volume. |
| `caustics_wave(coords: vec3f) -> vec4f` | The wave texture of the water, at level 0. It also works in a branch. |
| `caustics_sun_color() -> vec3f` | The colour of the sun as the game gives it. |
| `caustics_underwater_color() -> vec3f` | The colour of the water (Morrowind.ini `[Weather]` Underwater Color). |
| `caustics_underwater_weight() -> f32` | The weight of the colour of the water in the game's sun in this frame (Underwater Color Weight under water, else 0; 0 with no sun). |

### Lighting

The built-in hooks, the struct `MaterialPixel` and the library are in
`shaders/core/XE Mod World.wgsl`. The guide says where each hook acts.

| Hook | Where it runs | Description |
| --- | --- | --- |
| `point_light_falloff(terms: vec3f, distance: f32, end_inverse: f32) -> f32` | pixel | How strong a point or spot light is at a distance. `terms` is its constant, linear and quadratic term, `end_inverse` 1 over its end, 0 for no end. The built-in gives `light_falloff` times `light_end_fade`. |
| `material_color(p: MaterialPixel) -> vec4f` | pixel, vertex | The colour and alpha of a lit pixel before its textures. The built-in gives `light_within_limit(p.diffuse * p.diffuse_light + p.ambient * p.ambient_light + p.emissive)`, and `p.alpha`. A file whose hook gives another alpha than `p.alpha` has the line `//! changes_alpha: material_color`. |
| `sun_shadow_color(color: vec3f, shadow: f32, tint: vec3f) -> vec3f` | pixel | The colour with the shadow of the sun on it. `shadow` is 0 to 1, `tint` how much of each channel the full shadow takes. The built-in gives `color * (1.0 - shadow * tint)`. |

| `MaterialPixel` | Type | Description |
| --- | --- | --- |
| `diffuse_light` | `vec3f` | The sum of the diffuse light. |
| `ambient_light` | `vec3f` | The sum of the ambient light. |
| `diffuse`, `ambient`, `emissive` | `vec3f` | The colours of the material, with the vertex colour in its place. |
| `alpha` | `f32` | The alpha of the material or of the vertex colour. |

| Library | Description |
| --- | --- |
| `light_falloff(terms: vec3f, distance: f32, distance2: f32) -> f32` | 1 over the three terms. `distance2` is the square of the distance. |
| `light_end_fade(distance: f32, end_inverse: f32) -> f32` | The fade to zero over the last quarter of the light's reach. |
| `light_within_limit(light: vec3f) -> vec3f` | The light with its brightest channel at most 1. The colour stays. |

## Names that are taken

The renderer joins your file and its shared code into one shader. Outside functions, a name
can be used only once in that shader. So your functions, structs, constants and aliases cannot
use a shared name. A parameter or a `let` inside a function can, and it then hides the shared
name there. The shared code does this too.

Start your own names with a prefix of your mod, as True Water uses `tw_`. An update can add
shared names, and a prefix makes a clash with them less likely.

Post shaders. Each shader is joined with the common part and its own variable functions:

- Values and textures: `u`, `depthframe`, `hdrframe`, `glowframe`, `watertexture`, `frame_lights`, `frame_light_info`,
  `modv`, `tex1` to `tex10`, `pass_info`, `lastshader`, `lastpass`, `pass0` to `pass7`, `world_around`,
  `sun_shadow_map`, `sun_shadow_sampler`, `land_height_map` and `normalframe`.
- Samplers: `point_clamp`, `point_wrap`, `point_mirror`, `linear_clamp`, `linear_wrap` and
  `linear_mirror`.
- Structs: `Variables`, `FrameLight`, `FrameLightInfo`, `WorldAround`, `ModValues` and `Quad`.
- Functions: `mview`, `mproj`, `use_expfog`, `weather_known`, `weather_now`, `weather_next`,
  `weather_ratio`, `weather_mix`, `weather_other`, `sun_shadow`, `sun_shadow_end`, `land_height`,
  `land_height_known`, `surface_normal`, `rcpres`, `target_size`, `target_rcpres`, `saturate`,
  `saturate3` and `vs`.
- The name of each variable in your header, with `_` at its end where
  [Variables in WGSL](#variables-in-wgsl) says so.
- `mge_xe_clamped_<name>`, where `<name>` is your last pass. The renderer adds it when it
  clamps that pass. The guide says when, under "The file".

If a post shader does not compile, the renderer skips only that shader. The log has the line
`post: the shader <name> does not compile; skipped`, with the reason. `mgeXE-shaders.txt` has
the result with the line numbers of your file.

Water shaders. Each shader is joined with the shared code in the sections above:

- Values: `u`, `water`, `s`, `lighting`, `lights`, `clusters`, `cluster_table`,
  `cluster_indexes`, `lamp_values`, `lamps` and `lamp_grid`.
- Textures and samplers: `reflection`, `clamp_sampler`, `waves`, `wave_sampler`, `picture`,
  `depth`, `rain`, `player_waves`, `mirror_depth`, `land_depth`, `shadow_map`, `shadow_sampler`, `mesh0`,
  `mesh1` and `mesh_sampler`.
- Constants: `WATER_DEBUG` and `DEPTH_REVERSED`. No name can contain `LIGHT_REACH_MAX`.
- Structs: `View`, `Water`, `Surface`, `Light`, `Clusters`, `Lighting`, `Lit`, `Lamp`,
  `LampValues`, `Refraction`, `Out`, `WaterSurface`, `WaterLook`, `WaterShade` and
  `MaterialPixel`.
- Entry points: `vs`, `vs_far`, `fs_depth` and `fs`.
- Each function in the water shader tables, with `air_scattering`. Only `water_shader` is
  yours.
- The functions of the lighting hooks and of their library: `point_light_falloff`,
  `material_color`, `sun_shadow_color`, `light_falloff`, `light_end_fade` and
  `light_within_limit`.
- Each name in the installed `XE Mod Shadow.wgsl` and `XE Mod Lighting.wgsl` core mods, which
  start with `mod_`. So do not use this prefix in a water shader.

If the check fails, the surface gets the standard look. See
[When a water shader fails](#when-a-water-shader-fails). Each water shader is checked on its
own, so your names cannot clash with another mod's water shader.

Core mods. Your own functions, structs and constants must start with `mod_`. No shared name
does, so these names cannot clash with the shared code. A file that breaks the rule is
dropped, and the log names the file and the reason.

Names from two core mods can clash:

- `XE Mod Shadow.wgsl`, `XE Mod Lighting.wgsl`, `XE Mod Sky.wgsl` and `XE Mod Particles.wgsl`
  join the same world shader.
- `XE Mod Shadow.wgsl`, `XE Mod Lighting.wgsl` and `XE Mod Grass.wgsl` join the same grass
  shader.
- `XE Mod Shadow.wgsl` and `XE Mod Lighting.wgsl` join the shader of the water volumes. With the
  standard look, `XE Mod Water.wgsl` and `XE Mod Caustics.wgsl` can join it too.

The check tests each of these files with the built-in hooks of the others, so it does not find
such a clash. Only the water volumes test the water and the caustics files with all the others:
a file that clashes there acts in the sea only. The guide says what happens when a shader then fails on the device, under "The
log". Add the name of your mod after `mod_`, for example `mod_mymod_noise`. Do not use
`mod_replaced_water_color` or `mod_replaced_underwater_color` in `XE Mod Water.wgsl`. The
debug view `water` uses these names.
