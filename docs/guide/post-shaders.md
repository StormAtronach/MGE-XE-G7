# Post shaders

A post shader changes the finished picture of the world before the interface goes over it: bloom,
depth of field, ambient occlusion, colour. The user picks a chain of them, and a mod can add its own
and drive it from Lua.

This page describes how the renderer runs the chain. If you want to write a shader, read
[POST_SHADERS.md](../../mgeHost64/POST_SHADERS.md). The list of what a shader can read is in
[shader-mod-reference.md](../shader-mod-reference.md).

## Two programs share the work

Mods talk to the game, and the graphics card belongs to `numidium.exe`. So a post shader lives in both:

| Side | Holds | Does |
| --- | --- | --- |
| Game: `PostShaders` in `d3d8.dll` | the order, the enabled flags, the values of the variables | answers the calls of mods, reads and writes the settings files |
| Renderer: `Post` in `numidium.exe` | the pipelines, the textures, the passes | compiles the files and runs the chain |

The game side has no pipelines. `initShaderChainPlaceholders` makes one entry for each shader from the
header of its file. `sendShaderStates` sends the shaders that changed as a record, and `set_state`
puts the record into the chain of the renderer.

## The header

A shader is one file, `Data Files\shaders\XEshaders\<name>.wgsl`. Its first lines say how to run it:

```wgsl
//! interface: mge-xe-wgsl 1
//! passes: coc /2 f16, gather /2 f16, postfilter /2 f16, combine
//! category: lens
```

`post_header::parse` reads these lines. Both programs call this one function, the game side through
`mge_post_header_read`, so they cannot disagree about a file. A header with an unknown key is an error
and not a warning, because a typing mistake would otherwise be silent.

## Order

`chain_priorities` turns the category and the `priority_adjust` of each shader into a number, and
`Post::order` sorts by it:

1. `scene`
2. `atmosphere`
3. `lens`
4. `sensor`
5. `tone`
6. `final`

A shader with no category takes the number of the shader before it in the chain, so it stays where the
user put it. At the start of the chain it takes the number of the first shader that has one. Two
shaders with the same number keep the order of the chain.

## Compile

The renderer joins three texts into one module:

1. `COMMON`: the textures, the samplers, the uniform `u`, the vertex function, and helper functions
2. a function for each variable of the header, which `variables_wgsl` writes
3. the file of the mod

All modules of the chain have the same three bind groups: the frame, the shader, and the pass. A
shader thus never says which group a texture is in.

A line number in an error message counts from the start of the joined text. `own_lines` changes it to
the line in the file of the author.

### On a thread

The shaders of the user's chain compile when `Post` is made. A shader that a mod loads or reloads
later would stop the game if it compiled there, so `Background` compiles it on a thread:

```mermaid
sequenceDiagram
    participant Mod
    participant Game as d3d8.dll
    participant Frame as Renderer, frame
    participant Thread as Post shader thread
    Mod->>Game: load or reload
    Game->>Frame: record with the shader's name
    Frame->>Thread: compile
    Frame->>Frame: the old shader still runs
    Thread->>Frame: take_made
```

`take_made` puts the new pipelines into the chain at the start of a frame. A replay of a capture
compiles on the frame's thread, so that each run gives the same pictures.

## Inputs

A shader reads an input by its name. Some inputs cost a pass, so the renderer looks for the name in
the text of the enabled shaders first:

| Input | Made when |
| --- | --- |
| `lastshader`, `lastpass`, `pass0` to `pass7` | always |
| `depthframe` | a shader names it, or calls `surface_normal` |
| `glowframe` | a shader names it, in the main view |
| `surface_normal(pixel)` | a shader calls it |
| `frame_lights` | a shader names it |
| `sun_shadow(p)` | the frame has a shadow map |
| `land_height(at)` | an exterior with distant land |
| `HDR` in `u.hdr` | a shader has `requires_hdr: true` |

- **`depthframe`** joins two depths: the game's, and the distant land's where the game drew nothing.
- **`glowframe`** is the light that the world gives of its own. The alpha of the scene picture holds 1
  less the glow of each pixel, and the draws of the world write it (`glow.rs` of the host).
- **`surface_normal`** needs the shapes of the game a second time, because the picture holds no
  normals. The host draws them in a pass before the chain.
- **`sun_shadow`** reads the shadow map of the frame, with the filter of the world's own shadows. It
  does not use the shadow history.
- **`land_height`** reads the blurred height map that `LandHeight` makes with the terrain.

An input that the frame does not have still has a texture, so a shader never fails to bind. Functions
such as `weather_known` tell a shader what is there.

## A run of the chain

`Post::run` does this for each view:

1. It copies the picture into `lastshader`, a texture with 16-bit floats, and clamps it to 0 to 1. In
   a tone mode for the whole picture it applies the tone curve here.
2. It measures the brightness, when a shader needs it.
3. It makes the depth frame, when a shader needs it.
4. It runs the passes of each enabled shader in order. The textures come from a pool that all shaders
   share, by size and format.
5. It copies the result to the target.

The header can stop a shader in some frames. `mgeflags` names the states, for example an interior or
under water, and the renderer leaves the shader out while one of them is true.

A photo or a second view on the screen runs the same chain. `PostView` holds what belongs to one view.

### The brightness of the picture

`Hdr` gives shaders a brightness that follows the scene slowly, as an eye does. The picture goes into
512 x 512 pixels and then by halves to one. Reading that pixel back at once would stop the graphics
card, so `HdrCycle` spreads it over four frames: copy, map, wait, read. `HdrClock` moves the value
with the time of the game.

### The last pass and the dither

Most passes write 8-bit colours. A soft gradient in 8 bits shows steps, and two shaders in a row make
the steps worse. So `last_pass` changes the last pass of each shader: it renames the function, adds an
entry that clamps the result to 0 to 1, and gives it a 16-bit target. The shader itself notices
nothing. A pass before the last one keeps its format, because it can hold data instead of a colour.

The renderer rounds to the bits of the window once, in its output pass, and adds the dither there. So
a shader needs no dither of its own.

## Lua and reload

`mge.shaders.load` finds the file and gives the mod an object with its variables. A write to a
variable goes into the entry of the game side, and the next record carries it.

A variable that the header lists under `settings` belongs to the player. The game side keeps it in
`<name>.values.toml` next to the shader, and writes the file about a second after the last change.
MGEXEgui edits the same file. Both take the labels and the ranges from `<name>.toml`.

`reload()` raises a counter in the record, and the renderer compiles the file again. The result comes
back in the text file `mgeXE-shaders.txt`, with the error lines. `hotreload.lua` reads it and can
watch the files of the chain, so an author sees the change without a restart.

## Where to look in the code

- [post_header.rs](../../mge-config/src/post_header.rs): `parse`, `chain_priorities`
- [post.rs](../../mgeHost64/src/renderer/post.rs): `Post`, `Post::order`, `Post::run`, `last_pass`,
  `take_made`
- [post/compile.rs](../../mgeHost64/src/renderer/post/compile.rs): `Compiler`, `Background`
- [post/definition.rs](../../mgeHost64/src/renderer/post/definition.rs): `variables_wgsl`
- [post/hdr.rs](../../mgeHost64/src/renderer/post/hdr.rs): `Hdr`, `HdrCycle`, `HdrClock`
- [post/status.rs](../../mgeHost64/src/renderer/post/status.rs): `ShaderStatus`
- [land_height.rs](../../mgeHost64/src/renderer/land_height.rs): `LandHeight`
- [renderer.rs](../../mgeHost64/src/renderer.rs): `run_post`, `post_inputs`
- [postshaders.cpp](../../d3d8/cpp/mge/postshaders.cpp) and
  [shadervalues.cpp](../../d3d8/cpp/mge/shadervalues.cpp): the game side
- [hotreload.lua](<../../assets/Data Files/mwse/mods/MGE XE Options/hotreload.lua>)
- `host/src/output_pass.rs` in nirender-plugin: `mge_xe_dither`

## Change it safely

- **Do not take a name away.** Files of mods call the names of `COMMON`. Add a function, and leave the
  old one.
- **Watch for a name that a mod already uses.** A new name in `COMMON` can collide with a function in
  a shader that worked before.
- **Change the header in the parser only.** Both programs then follow. A new key needs an entry in
  [POST_SHADERS.md](../../mgeHost64/POST_SHADERS.md).
- **Keep the line numbers.** `last_pass` adds its text after the file, so errors still point to the
  right line.
- **Do not make an input that nobody reads.** Test for its name in the shader's text, as
  `reads_normals` does.
- **Do not compile in a frame of the game.** Give the work to `Background`.
- **Run the chain in a second view too.** A value that belongs to one view goes into `PostView`.
