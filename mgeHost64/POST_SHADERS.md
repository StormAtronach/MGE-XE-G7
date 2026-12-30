# Post shaders for the wgpu renderer

The wgpu renderer of Numidium runs the shader chain of `mgeXE.toml` (`[shaders] chain`) with
shaders written in WGSL. An effect file of Direct3D 9 (`.fx`, HLSL) does not run there. For
each name of the chain the renderer takes the file `Data Files/shaders/XEshaders/<name>.wgsl`.
A name with no such file is skipped, also when a file `<name>.fx` is there: the log has the
line `post: no file <name>.wgsl; skipped`, and `mgeXE-shaders.txt` has "The wgpu renderer has
no file <name>.wgsl." The renderer has no copy of a shader of its own.

Numidium's package has these files in `Data Files/shaders/XEshaders`. It has no `.fx` files
there:
- the five stock shaders: `Depth of Field.wgsl`, `Eye Adaptation (HDR).wgsl`, `Sunshafts.wgsl`,
  `Underwater Effects.wgsl` and `Underwater Interior Effects.wgsl`. Each has the switches and
  the numbers of the `.fx` that older packages had;
- three shaders of the renderer, with methods that the pass model of Direct3D 9 did not
  allow: `Bloom.wgsl` (a chain of half-size levels, after Jimenez 2014, of `glowframe` only), `SSAO S_A.wgsl`
  (ground-truth ambient occlusion at half size, after Jimenez 2016) and
  `Depth of Field S_A.wgsl` (a thin lens with the near and the far field apart, at half size).
  A chain names them like any other. The chain of a new `mgeXE.toml` has SSAO S_A, Sunshafts and Bloom;
  Depth of Field S_A is off by default.

The shaders of mods come in shader packs. A pack is a small mod `<Mod> - wgpu shaders` with the
`.wgsl` files of the mod's shaders (the folders of `ports/` in the repository, and of
`Numidium docs/ports` in the archive), installed after
the mod. A mod without its pack runs no shader on wgpu: the log names each one that is skipped.
A mod's file with the name of a stock shader (the Sunshafts of the STEP Shaders Compilation and
of Watch the Skies, the Eye Adaptation (HDR) of STEP, Krokantor's Underwater
Effects) has a `.wgsl` file of that name in the mod's pack: the pack must be after Numidium in the
mod order, as the mod's `.fx` is, so that its file wins. Without the pack, the stock shader of
our package runs.

The packs: Morrowind Graphics Guide Shaders (MGG SSAO, MGG darker interiors, film,
deband_fogaware, Bloom Soft Sky), STEP Shaders Compilation (ColorMood, gammavtdt,
alternatebloom, and its files with the names of stock shaders), Heat Haze (heathaze),
Outlander Configuration (Special Process, Lens Effects, Cinematic Bokeh DoF), Magicka Expanded
(oj_me_fog_box), Vapourmist (tew_fogbox, tew_dust), Skoomaesthesia (skoomaesthesia), Kogoruhn Expanded
(Disorient), MM - Enhanced Invisibility (Invisibility), Inspect It (InspectIt/Bokeh), Modern
Lockpicking, Ashfall (ashfall), Joy of Painting (the 23 shaders `jop_*`), Ultra Bloom (Ultra
Bloom and XERO-lut; XERO-lut reads the colour table `Textures/XERO-lut.tga` of the mod), CRT
Shader (CRT, CRT Zoomed Out), Darker Nights, Watch the Skies (the current and the older
version), Krokantor's Enhanced Water Shader, Eternal Shine, vtastek's Underwater Dust
(underwaterdust), and zesterer's shader ports (Point Glow). `ports/README.md` lists them
with their mods. On wgpu, Ultra Bloom takes its exposure from the night and the cell: 1 in the
day, 2 at night, 1.5 in an interior. The mod's menu values Exposure, Interior exposure bonus and
Night exposure bonus do not act on wgpu; its other values do.

Eternal Shine runs on wgpu only with its pack: its `Eternal Shine.wgsl` gives a glow around
each light from the lights of the frame, without the mod's Lua. The mod's menu does not act on
wgpu; the values are the settings of the file (see "Settings"), with the Lua's defaults:
`radmult` 0.3, `int` 0.25, `ext` 0.4, `rain` 0.5, and `near_eye` 100. A line of Lua sets one,
for example `mge.shaders.find({ name = "Eternal Shine" }).radmult = 0.4`. The lights are those
of the frame (see "What a shader has"), and a light within `near_eye` units of the eye gives
none (the torch of the player in first person).

Point Glow, in the pack zesterer's shader ports, is our own shader: it gives a soft halo in the
air around each light of the frame, also against the sky, and lights no surface. It runs when a
chain names it. Its settings are in the header of `Point Glow.wgsl`: the strength, the shape of
the halo, its reach, a fade for a light near the eye, a cut at the light's radius, spot lights
(off) and a wider halo in misty weather (off). The pass has no occlusion: a light just behind a
thin wall puts a halo on the wall. With Eternal Shine in the same chain, two glows add on one
light: use one of the two. A recommended mod: Improved Lights for All Shaders (ILFAS, Nexus Mods
51463, version 1.3, meshes only). It moves the lights of the lamp meshes to their flames, where
Point Glow draws its halo.

The log lines start with `post:`. A shader without a category stays where the chain has it, as
on Direct3D 9: it takes the place of the shader with a category before it.

A mod needs a `.wgsl` file for each shader. It can also have an `.fx` file with the same name,
for an older MGE XE on Direct3D 9. This Numidium does not read the `.fx`.

## The file

The file starts with lines `//! key: value`. They have what the technique of an effect file
has in its annotations. The rest of the file is WGSL.

```wgsl
//! interface: mge-xe-wgsl 1
//! passes: tint
//! category: final

@fragment fn tint(in: Quad) -> @location(0) vec4f {
    let c = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    return vec4f(c.b, c.g, c.r, 1.0);
}
```

| key | needed | meaning |
|---|---|---|
| `interface` | yes | `mge-xe-wgsl 1` |
| `passes` | yes | the fragment functions, one for each pass, with commas, in their order. A pass draws into a texture of the size of the picture with 8-bit colours; `name /N` draws into one of the picture size over N (2, 4, 8, ...), `name f16` into 16-bit floats, and `name /4 f16` both |
| `category` | no | `scene`, `atmosphere`, `lens`, `sensor`, `tone`, `none` or `final`: the place in the chain, as in an effect file. `none` without the key |
| `priority_adjust` | no | a number added to the place of the category |
| `mgeflags` | no | the shader does not run in a frame that has one of these bits: 1 interior, 2 exterior, 4 interior that behaves as an exterior, 8 under the water, 16 above the water, 32 the sun is visible, 64 the sun is not visible |
| `requires_hdr` | no | `true` turns the HDR measure on; the shader reads it as `u.hdr` |
| `disable_sunglare` | no | `true` takes the sun glare of the game out of the frame, when the shader is in the chain at the start of the game (as MGE XE on Direct3D 9: a shader that a mod loads later does not change the sun glare) |
| `title` | no | The name that MGEXEgui and the options in the game show in place of the file name, for example `Ambient occlusion`. `mgeXE.toml`, Lua and the log use the file name. A Numidium older than this key refuses a file that has it |
| `before_blends` | no | `true` for a shader that only darkens or tints the solid world, such as ambient occlusion. In the main view it runs before the water, the steam and the flames are drawn, so they cover its result. See "A shader under the blended draws" |
| `texture` | no | up to ten files under `Data Files/textures`, with commas, bound as `tex1` to `tex10` in their order: DDS files, or TGA files (true colour, 24 or 32 bits). A file that is not found reads black |
| `variables` | no | the variables that a mod sets from Lua: see "A shader that a mod drives from Lua" |
| `settings` | no | the variables that a player adjusts and that Numidium keeps between game sessions, with commas: see "Settings" |

Numidium on the game side (d3d8.dll) reads these lines with the same parser as the renderer
(mge-config's `post_header`): a file that one of them refuses, the other refuses too.

The last pass of a shader is its picture, which the next shader reads as `lastshader`. The
renderer draws it into 16-bit floats, clamped to 0 to 1 as an 8-bit store clips, so that a soft
gradient keeps its fine steps when the next shaders stretch it. The renderer does this by
its own entry point around the last pass, so the last pass must have the form of a pass (below)
and must not be a pass twice; a last pass of another form stays in 8 bits. A last pass with
`f16` in the header is not clamped. The passes before the last keep their format: they can keep
data in their 8 bits, as the SSAO shaders keep a depth in two colours. So the last pass must not
keep data: it is a picture. The copy of a 16-bit result into the frame adds less than half a
level of a fixed noise of the pixel to red, green and blue: the one dither of the chain. The GPU
rounds a sum near half a level either way, so a few pixels of a flat colour move by one level.
Alpha keeps its value, and the noise is the same in every frame. MGE XE on Direct3D 9 stores
each picture in 8 bits and has no dither.

## What a shader has

`docs/shader-mod-reference.md` (in the repository, and in the folder `Numidium docs` of the
archive) lists in short form what a shader can read.

The renderer puts a common part before the file. A shader does not declare these:

- `struct Quad` with `position` and `tex` (the texture coordinate of the pixel, 0 to 1, the
  top left corner is 0, 0), and the vertex function `vs`. A pass is a fragment function
  that takes `in: Quad` and returns `@location(0) vec4f`.
- The textures: `lastshader` (the picture before this shader), `lastpass` (the output of
  the pass before, the picture for the first pass), `pass0` to `pass7` (the outputs of the
  first eight passes of this shader, white before they are drawn), `depthframe` (the
  distance of the pixel from the camera along the view axis in its red part, in units of
  the game; `1e38` where the game drew nothing), `hdrframe` (the scene before the tone step;
  in the main view in 16-bit floats; in a global tone mode it keeps the light above 1 and
  `lastshader` holds the toned picture; in `mge` both hold values in 0 to 1; the values are
  gamma values, and `pow(c, 2.2)` gives linear light), `glowframe` (the part of the
  picture before the chain that is light of its own, such as lamps and flames, and black elsewhere), `watertexture` (the
  wave texture of the water, 3D), `tex1` to `tex10` (the textures of the shader, white without
  one).
- The samplers: `point_clamp`, `linear_clamp`, `linear_wrap`, `linear_mirror`,
  `point_wrap`, `point_mirror`. Read a texture with `textureSampleLevel(texture, sampler, coordinate, 0.0)`.
  `depthframe` takes `point_clamp`, `point_wrap` or `point_mirror` only (32-bit floats take no
  filter);
  `textureLoad(depthframe, vec2i, 0)` reads one texel.
- `target_size()` and `target_rcpres()`: the size of the target of this pass and 1 over it
  (`rcpres()` is always 1 over the size of the picture).
- The variables of Numidium, in the uniform `u`:

| HLSL of Numidium | WGSL here |
|---|---|
| `mview[row][col]`, `mproj[row][col]` | `mview(row, col)`, `mproj(row, col)` |
| `eyevec`, `sunvis` | `u.eyevec.xyz`, `u.eyevec.w` |
| `eyepos`, `fov` | `u.eyepos.xyz`, `u.eyepos.w` |
| `sunvec`, `time` | `u.sunvec.xyz`, `u.sunvec.w` |
| `suncol`, `waterlevel` | `u.suncol.xyz`, `u.suncol.w` |
| `sunamb`, `isInterior` | `u.sunamb.xyz`, `u.sunamb.w` |
| `sunpos`, `isUnderwater` | `u.sunpos.xyz`, `u.sunpos.w` |
| `HDR` | `u.hdr` |
| `fogcol`, `fogstart` | `u.fogcol.xyz`, `u.fogcol.w` |
| `fognearcol`, `fogrange` | `u.fognearcol.xyz`, `u.fognearcol.w` |
| `fognearstart`, `fognearrange` | `u.fog_near.x`, `u.fog_near.y` |
| `#ifdef USE_EXPFOG` | `if use_expfog() { ... }` |
| `rcpres` | `rcpres()` |

- The helpers `saturate(x)` for a number and `saturate3(x)` for a `vec3f`.
- The weather of the game, which no variable of Numidium has:
  - `weather_known()`: false without the weather record (an older d3d8.dll or capture); the
    functions below then give weather 0;
  - `weather_now()` and `weather_next()`: the index of the weather now and of the weather it
    changes to (the same when it does not change), 0 to 9;
  - `weather_ratio()`: the ratio of the change, 0 to 1;
  - `weather_mix(table)`: a table of 10 values (`array<f32, 10>`), one for each weather, gives
    the value of the weather now, mixed with the value of the weather it changes to by the
    ratio;
  - `weather_other()`: how much of the weather is a custom weather, 0 to 1 (1 while it is
    one, and the ratio of a change into or out of one).

  The indices are the game's: 0 Clear, 1 Cloudy, 2 Foggy, 3 Overcast, 4 Rain, 5 Thunder,
  6 Ash, 7 Blight, 8 Snow, 9 Blizzard. A custom weather of MWSE (id 10 to 254) counts as
  0 Clear in `weather_now()`, `weather_next()` and `weather_mix()`.
- The lights of the frame, for a shader that names `frame_lights`: `frame_lights[i]` for `i`
  less than `frame_light_info.count`. `position.w` is the type (1 point, 2 spot,
  3 directional), `cone.z` the radius of the game's light, and `position.xyz +
  frame_light_info.offset.xyz` the place of the light relative to the eye. The list holds:
  - the point and spot lights that are on in the active cells (the interior, or the exterior
    cells) whose sphere (the place and the reach of the light) meets the view, the nearest to
    the eye first, at most 64. Only the near plane and the side planes of the view count, not
    the far plane: the chain draws over the distant land, past the far plane of the game's
    camera. A lamp that lights no surface in view is in the list too, and so is a lamp behind
    a wall;
  - the directional lights of the draws (the sun or the moon);
  - without MWSE's light events (an older MWSE), the lights of the lit draws in view only.

  The helper's report has the line "point lights of the world for the extension" with the
  numbers kept, outside the view and past the cap.

- The sun's shadow and the height of the land, for effects in the air such as mist and rays of
  light:
  - `sun_shadow(p)`: 1 where the sun reaches a point and 0 in a shadow. `p` is the point less the
    eye: `point - u.eyepos.xyz`. It reads the shadow map of the frame, so it knows the shadows of
    the land, buildings, trees and actors, but only for points in the view;
  - `sun_shadow_end()`: how far the shadow map goes along the view axis, 7168 units by default.
    Past it, `sun_shadow` gives 1. It is 0 in a frame without a shadow map;
  - `land_height(xy)`: x is the height of the land at a place in the world, smooth over about 500
    units, and y is the mean height some 4500 units around. Where y is more than x, the place is
    in a valley. The sea counts as height 0;
  - `land_height_known()`: false in an interior and without distant land. `land_height` then
    gives 0.

- `surface_normal(pixel)`: the normal of the model at a pixel, in the world. All parts are 0 where
  the game has none, such as the sky, the water and the distant land.
  [The reference](../docs/shader-mod-reference.md#functions-and-structs) has the details.
- The night and the precipitation, in `u.switches.y` and `u.switches.z`: see
  [Frame values](../docs/shader-mod-reference.md#frame-values).

Each pass draws the whole of its target. A pass that uses `discard` keeps what the texture
held at that pixel. The output of the last pass is what the next shader gets, whatever its
size and format.

## A shader that a mod drives from Lua

A mod can load a shader and set its variables with the MWSE functions of Numidium.
`docs/shader-mod-reference.md` has a list of these functions.

```lua
local shader = mge.shaders.load({ name = "my_shader" })
shader.intensity = 0.5
shader.enabled = true
```

This works with the wgpu renderer too. Numidium reads the variables of the file that the
renderer runs, keeps what the mod sets, and sends it to the renderer. With
`my_shader.wgsl`, the Lua object has the variables of its line `variables` (`f32` is a
number, `f32[N]` a list of N numbers, `vec2` to `vec4` a vector, and `vecK[N]` a list of N
vectors), with the values after `=` before a mod sets them, and `mgeflags` when the header
has it; the category, `priority_adjust`, `requires_hdr` and `disable_sunglare` come from
the header too. Without a `.wgsl` file, the shader does not load: `mge.shaders.load` and
`mge.shaders.find` give `nil`, also when a file `my_shader.fx` is there. Numidium does not
read the `.fx` file. The renderer loads the shader of that name
when a mod loads it: the file `my_shader.wgsl`. It compiles in the background, so the game does
not stop for it, and the shader draws some frames later. A shader that a mod loaded is
on until the mod turns it off, and has its place in the chain by its category, as on
Direct3D 9.

The shaders of the chain of the settings that have a right `.wgsl` file are there too:
`mge.shaders.find` and `mge.shaders.list` give them, and the old calls
(`mge.enableShader`, `mge.disableShader`,
`mge.setShaderFloat`, `mge.setShaderLong`) work on them, as the mod Heat Haze uses them. A
shader of the chain runs as the settings have it until a mod changes it.

`shader:reload()` works too: the renderer reads the files of the shader again (its WGSL
file and its textures), and the variables go back
to the values of the file, as a reload on Direct3D 9 makes the effect again. A mod that
writes a texture while the game runs (a canvas, a colour table, a mask) calls it to show
the new texture; an author of a shader calls it after a change of the `.wgsl` file, and a
shader that did not compile gets a new try. The old shader draws until the new one is ready. `mge.saveScreenshot` writes its file in this
mode too (`.png`, `.bmp`, `.tga`, `.dds`, `.jpg`), with the post shaders in it, with or
without the interface of the game.

The WGSL side names the variables that it reads, with the header line `variables`:

```wgsl
//! interface: mge-xe-wgsl 1
//! passes: tint
//! variables: intensity f32 = 0, colour vec3 = 1 0.5 0, weights f32[8]

@fragment fn tint(in: Quad) -> @location(0) vec4f {
    let c = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    return vec4f(mix(c.rgb, c.rgb * colour(), intensity()), 1.0);
}
```

A variable with the name of a function or a word of WGSL (`distance`, `length`, `step`, ...)
is read with `_` after its name: `distance_()`.

- A variable is `name type`, with `= numbers` for its values before a mod sets it (0
  without them). The types: `f32`, `vec2`, `vec3`, `vec4`, and an array `type[N]`.
- The WGSL reads a variable with a function of its name: `intensity()`, `colour()`,
  `weights(i)` for an array.
- The names are those of the effect file. `float name[N][3]` of an effect file (N groups of
  3 numbers, set from Lua as one list) is `name vec3[N]`.
- A shader has room for 256 values or vectors in all. A variable that the WGSL side does
  not name is not read; the log says so one time.

## A shader under the blended draws

Ambient occlusion comes from the depth of the solid surfaces. Steam, smoke, flames and glass
write no depth, so on the finished picture it darkens them by what is behind them. With
`before_blends: true`, a shader runs in the main view when only the solid world is drawn. The
water and the draws that blend go over its result.

- The shader must give `lastshader` times a factor from 0 to 1. `lastshader` is white there, so
  the output of the last pass is the factor, and the renderer multiplies the picture by it.
- `depthframe` has the solid world, without the first person's arms. The arms are drawn later and
  take nothing from the shader.
- The priority orders it among the other shaders with the key. All of them come before the rest
  of the chain.
- The key has no effect with `requires_hdr`, `hdrframe`, `glowframe` or `surface_normal`: these need the
  finished frame. In a mirror or another picture of its own, the shader runs in the chain.
- An older Numidium refuses a file with this key, as it does with each key that it does not know.

## Settings

The line `settings` names the variables that a player adjusts. It also declares that the shader is
for the player, and not controlled by a mod:

- The page Effects of the Numidium options lists the shader under "More effects" while it is not in
  the player's chain, even if nothing has loaded it. The player turns it on there, and Keep adds it
  to the chain. A loaded shader without this line is under "Controlled by mods", a list that is
  closed when the game starts. MGEXEgui has the same two groups on its Shaders page.
- The shader gets a button "Parameters" on that page and on the Shaders page of MGEXEgui.

The shader needs no other change. A line of Lua or a menu of a mod can set them too:

```wgsl
//! variables: radius f32 = 0.3, strength f32 = 0.5, flicker f32 = 0
//! settings: radius, strength
```

Numidium keeps their values between game sessions in the file `<name>.values.toml` beside the
shader file (`Data Files/shaders/XEshaders`). Under Mod Organizer 2, a new values file goes
into the overwrite folder, and a values file that is already in a mod's folder is changed
there. The file has one line `name = number` for each setting. It reads the file when the shader loads, and
writes it about 1 s after the last change from Lua, so a change in the last second before the
game ends can be lost. A missing file gives the values of the line `variables`; a line of the
file that is not valid is skipped, with a line in mgeXE.log.

- Each setting is a variable of the line `variables` of type `f32` (one number), named once.
  Another name drops the file, with its reason in the log.
- A variable that is not a setting is not kept: a mod that sets a variable in each frame
  makes no write of the file.
- MGEXEgui shows the settings only, not the other variables. It writes the same values file.
- The file `<name>.toml` beside the shader gives the settings a label, a tooltip and a range: see
  "Edit a shader while the game runs".

## From HLSL to WGSL

- `lerp` is `mix`, `frac` is `fract`, `tex2Dlod(s, float4(t, 0, 0))` is
  `textureSampleLevel`. WGSL has no implicit conversions: write `1.0`, not `1`, and
  `vec3f(0.5)`, not `0.5`, where a vector is needed.
- WGSL has no preprocessor and no `static` globals computed from variables: compute such a
  value at the start of the fragment function.
- `pow(x, n)` with a negative `x` has no defined result in WGSL. Multiply instead
  (`x * x * x * x`).
- `clip(v)` is `if v < 0.0 { discard; }`.

## When a file does not work

The renderer writes one line for each shader of the chain to its log. A file with a wrong
header line, a file whose WGSL does not compile, and a pass that is not a function of the
file are reported with the reason and skipped; the other shaders run. The line numbers of a
compile error in the log count the common part first: the message says which line of it is
the first line of the file. A texture that the renderer cannot read is black. The log says so,
but `mgeXE-shaders.txt` does not.

The renderer also writes the result of each shader into `mgeXE-shaders.txt` in the folder
of the game, with the line numbers of your file. The Numidium options read it: see the next
part.

## Edit a shader while the game runs

The Numidium options (the mod configuration menu, then Numidium) have the list of the loaded post
shaders on the page Effects.

- **Reload when the file changes.** With the setting "Reload a shader when its file
  changes" on (it is off at the start: switch it on while you work on a shader), the
  options look at the `.wgsl` file of each loaded shader two times in a
  second. When you save that file, the shader is loaded
  again. A shader that compiles shows "shader reloaded"; a shader that does not compile
  shows the error of the compiler with the line of your file, and the full text goes into
  `MWSE.log`.
- **Parameters.** The button "Parameters" of a row opens a window with an editor for each
  variable of the shader that a mod can set (the variables of its header; not
  the variables that Numidium sets itself, such as `time` or `eyepos`). A change is in the
  picture at once. The settings are saved in the values file. The button "Keep" of the menu
  saves the other variables that you changed, in the MWSE config file "Numidium shader values".
  The button "Reload" of the window loads the shader again by hand.

Each number has an input box and the buttons - and +. A file `<name>.toml` beside the shader
(`XEshaders/<name>.toml`) describes the parameters, for the game and for MGEXEgui:

```toml
[[parameter]]
name = "strength"       # the name of the variable in the header
label = "Strength"      # the text of its row; the name without it
about = "How much of the tint is in the picture."  # shows when the mouse is on the name
least = 0.0             # the range; without it, any value
most = 2.0
step = 0.05             # the step of the buttons - and +
```

"Reset" gives a setting the value of the line `variables`. For a variable that is not a setting,
`start = 0.5` gives the value of "Reset"; without it, that is the first value. A setting that is 0
or 1 has `switch = true` in place of the range, and shows as a switch.

The rows of the parameters that the file names come first, in its order. An entry of a
vector (`float3`) is for each of its parts. An array, a matrix and a text are listed, but
they are not editable in the window.

Each part of the wgpu renderer that has parameters (its water, its lights, its distant
statics, its shadow and its grass) has a row of its own on the page Developer, for
example "water". Their parameters are in `tunables.toml` of the Numidium options, in the same form.
