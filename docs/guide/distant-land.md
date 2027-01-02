# Distant land

Morrowind draws the cells around the player and nothing after them. MGE XE draws the rest: the
terrain, the buildings and trees, the grass, and the lights of the far towns.

The work has two halves:

- **The generator** (`distantland/`) reads the plugins, meshes, and textures of the game once. It
  writes simplified versions of them to `Data Files\distantland`.
- **The renderer** (`mgeHost64/`, built as `numidium.exe`) reads that folder and draws what the
  camera can see of it.

`numidium.exe` has both halves and runs the generator itself when the folder is missing or old. The
halves share the crates `foundation` and `formats`, which describe every file that goes between them.

## What the generator writes

| File | Holds |
| --- | --- |
| `version` | one byte, `MGE_DL_VERSION`, the version of the whole output |
| `generation_state.bin` | the list of the files, with the digests that say if they are still right |
| `checked_inputs.txt` | a note of the last check, which makes the next start quicker. It can be deleted |
| `terrain.bin` and five `.dds` files | the terrain meshes, the texture atlas, and the maps that place it |
| `statics\static_meshes_000` to `127` | the simplified meshes of the statics, in 128 files |
| `statics\usage.data` | the places of the statics, for each world space |
| `lights.data` | the lights of the exterior cells and of the interiors that act like an exterior |

`generation_state.bin` decides if the output can be used. A file that the state does not list is not
part of the output, even when it is in the folder.

There are two kinds of static mesh:

- **An ordinary static** is one mesh with many places, for example a tree.
- **A merged static** is a group of objects of one exterior cell, baked into one mesh with a shared
  texture atlas. One draw replaces many.

[incremental-generation.md](../../distantland/docs/incremental-generation.md) and
[binary-formats.md](../../distantland/docs/architecture/binary-formats.md) describe the output.

## When the files are made again

`ensure_distant_land_ready` runs at each start of the game, when `automatic_rebuild` is on. It
compares the state of the last run with the game of today: the plugins, the archives, the settings
of the generator, and the recipe versions of the code.

The generator works in units, and it compares each unit with the last run. Only the units that
changed are made, and only the files that hold them are written. A run with no change writes
nothing. The state is written last, so a run that stops halfway does not leave an output that looks
complete.

Three numbers in the code force new output. Raise the one that fits your change:

| Constant | Raise it when |
| --- | --- |
| `MGE_DL_VERSION` | a file has a new layout |
| `STATICS_RECIPE_VERSION`, `TERRAIN_RECIPE_VERSION`, `LIGHTS_RECIPE_VERSION` | the same input gives other content |

When `automatic_rebuild` is off, the renderer checks the output and does not make it. An output with
another version turns distant land off, with a line in the log that says why.

## Loading

The first frame of the game does not wait for the files:

```mermaid
flowchart LR
    A[Check or make the output] --> B[Read the terrain]
    A --> C[Read the lights]
    A --> D[Read the catalog of the statics]
    B --> E[Terrain on the GPU]
    D --> F[Shared buffers and pipelines]
    F --> G[Stream the meshes in play]
```

`DistantLand::start` starts one thread for the check. When it is done, the terrain, the lights, and
the statics each load on a thread of their own. `finish_load` and `Statics::finish_load` take the
results on the frame's thread and make the GPU objects there. `timed` writes how long each of these
steps took:

```text
step time: the terrain's GPU objects in 0.190 s
```

A failed load turns distant land off for the session and writes the reason to `nirender-host.log`.

## Terrain

The terrain is a set of meshes with one shared vertex buffer and one pipeline. All of it stays on the
GPU. A mesh is drawn when the sphere around it touches the view.

`TerrainMesh` holds the geometry. The colour comes from the maps: a material map names the texture of
each square, and the atlas holds the textures. The simplified terrain is not as exact as the game's
own landscape, so the shader lowers it near the camera. The game's landscape then covers it.

`LandHeight` makes a blurred height map from the same meshes, which post shaders can read (see
[post-shaders.md](post-shaders.md)).

## Statics

### Size tiers

`tier_of` puts each static in a tier: near, far, or very far. A small rock disappears at the end of
the near distance. A tower stays to the end of the very far distance. The tier comes from the size of
the model, and a building counts as twice its size. A static whose type names a tier keeps that tier.

A merged static has parts of different sizes, so each part has its own tier. The parts are sorted in
the index buffer, the very far ones first. The renderer then draws a shorter piece of the same buffer
as the distance grows.

### Residency

The same ordinary static stands in many places, so all those of a world space come to the GPU when the
player enters it.

A merged static belongs to one cell. A few reader threads (`READERS`) stream them as the camera moves, and
`take_arrivals` puts a limited amount on the GPU in one frame. While a load waits for them, it works
through each frame of the loading bar instead (`WAIT_WORK`), because the engine draws that bar every
50 ms at most. `StaticsResidency` says how long they stay:

- `Auto` keeps them until a memory limit. `trim_resident` then drops the ones that were not wanted
  for the longest time.
- `Near` keeps the ones inside the draw distance and a margin.
- `All` keeps the whole world space when it fits.

The memory limit comes from the budget that Windows gives the program (`cap_from_budget`). Without a
budget it comes from the settings.

In a loading screen, `Statics::prefetch` asks for the statics around the place that the player goes
to. The game can hold the loading bar until they are there.

### Culling on the GPU

`Culling` holds the list of all places of the current world space on the GPU. For each view, two
compute passes run before the frame:

1. `cull` tests every place against the view, the draw distance, and the tier.
2. `compact` packs the ones that stay into a list of draws for each texture.

One `multi_draw_indexed_indirect_count` for each texture then draws them all. The work of the
processor depends on the number of textures, not on the number of statics. A graphics card without
that call gets a path that culls on the processor.

The same list serves every view of the frame: the main view, the reflection, and each layer of the
shadow map. `CullSet` holds the values of one view.

A place can belong to a group that a quest or a global variable shows or hides. `set_groups` takes the
state of these groups from the game, and the cull leaves out the places of a hidden group.

Near the camera the game draws its own objects. The distant version fades in over a band, and the
constants `HANDOFF`, `HANDOFF_BAND`, and `HANDOFF_CULL` say where. The shader uses the same numbers.

### The layer of a save

A mod can hide objects of the distant land and add others, with lights, smoke, and ground without
grass. The save keeps these changes, and the Lua module `distantLand` sends all of them after each
change ([mwse-api.md](../architecture/mwse-api.md)). Each mod has a layer of its own, and the renderer gets
all of them as one. The files stay as they are.

- A hidden static gets a group of its own (`HIDDEN_GROUP`) that is never shown. If it is a part of a
  merged static, the reader threads read that static again without its triangles.
- An added static is a place after the places of the files.
- An object with a switch has all of its states in the files: the plugin's mesh and the ones that mods
  named for it (`switch_meshes`), or the children of a node that a mod named (`switch_nodes`). Record 19 has the state of each
  switch, and the other states are hidden in the same way. Nothing else is made or read for it, except
  for an object in a merged static. The save does not keep these states.
- A thread does the long work (`Work`): the buffers with the added places, and the search for the
  grass on cleared ground. A frame takes its result with the rest of the layer.
- Cleared ground (`statics/ground.rs`) is a circle, or the bounding box of an object. Each tuft near it gets a
  size (`GrassPlace::size`), 0 for none. Three things make it smaller: its distance from the box, a noise that
  changes the width of the band from place to place, and its own radius, so that it does not reach into the
  box. The band starts where the smallest size of the tuft has room. Its mean width is the distance that the mod gave, or else `distant_land.grass.clearance`, and
  how much it changes is the variation that the mod gave, or else `distant_land.grass.clearance_variation`.
  Each tuft has a fixed number from its place, so it does not come and go when the layer changes. A change of
  the setting starts the search again.

## Grass

Grass comes from the plugins in the grass list. The generator writes it as statics of the type grass.
The renderer draws it in a pass of its own, because grass bends in the wind and round the player, and
takes the sun's shadow.

`GrassGpu` chooses the tufts on the GPU in three compute passes: `cull` tests the chunks, `sums`
counts what is left, and `scatter` writes one record for each tuft. A graphics card that cannot do
this gets `choose_on_cpu`. The setting `distant_land.grass.distance` says how far the grass goes, in
view ranges of the game.

The edge of a blade uses alpha to coverage where the frame has more than one sample, and an alpha test
elsewhere. Grass has no tier, so it is in no other list of statics, and it casts no shadow.

## Distant lights

`DistantLights` reads `lights.data` on a thread and does three things with it:

- It lights the terrain, the statics, and the grass at night. The lamps are in a grid, which
  [shadows-and-lights.md](shadows-and-lights.md) describes.
- It draws a point of light for a lamp that is too far to see as an object.
- It draws columns of smoke over chimneys and fires, by day too.

## The local map

The game draws up to five tiles of its local map when the player crosses a cell border, and nine when
the player arrives at a new place by a load, a door or a teleport. For this it moves the geometry of its loaded cells into the map, draws the tiles, and moves the geometry back,
all in one frame. In a fast flight this was about 11 ms of a slow frame.

The helper now draws these tiles from the distant land and the distant statics. MWSE asks
`d3d8.dll` for each tile (`MWSE_NATIVE_OVERRIDE_MAP_TILE_SOURCE`). When the answer is yes, the
geometry of the game stays where it is, and the cell goes to the helper in record 17, with the height
of the engine's water plane. The helper draws the cell from above with the light that the game's map
has, and copies the picture into the tile. The sea has the colour and the opacity that the plain game
gives it on Direct3D 8.

A tile is drawn once. At a new place its statics are not on the GPU yet, so the helper waits for
those over the cell before it draws the tile.

- The game still draws the tiles of interiors. It draws all tiles when the distant land or the
  distant statics are off or not loaded.
- An object that is not in the distant land is not on a tile of the helper. This is an object that is
  too small, or one that a script can turn off, such as the ship at the start of the game.
- `MGE_XE_MAP_TILES=0` in the environment leaves every tile to the game, to compare the two.

The method and the values of the light come from MGE XES, with the permission of its author. The idea
to leave the geometry where it is comes from an MWSE patch of StormAtronach.

## Where to look in the code

- [startup_generation.rs](../../mgeHost64/src/startup_generation.rs): `ensure_distant_land_ready`,
  `check_output`, `DistantLandStartupStatus`
- [renderer.rs](../../mgeHost64/src/renderer.rs): `DistantLand::start`, `finish_generation`,
  `finish_load`, `make_gpu`, `before_world`
- [statics.rs](../../mgeHost64/src/renderer/statics.rs): `Statics`, `Pools`, `tier_of`,
  `take_arrivals`, `trim_resident`, `prefetch`
- [statics/cull.rs](../../mgeHost64/src/renderer/statics/cull.rs): `Culling`, `set_world`
- [statics/grass_gpu.rs](../../mgeHost64/src/renderer/statics/grass_gpu.rs): `GrassGpu`
- [layer.rs](../../mgeHost64/src/renderer/layer.rs) and
  [statics/layer.rs](../../mgeHost64/src/renderer/statics/layer.rs): `Layer`, `apply_layer`
- [map_tile.rs](../../mgeHost64/src/renderer/map_tile.rs) and
  [statics/map_tile.rs](../../mgeHost64/src/renderer/statics/map_tile.rs): `MapTiles`, `draw_map_tile`
- [distant_lights.rs](../../mgeHost64/src/renderer/distant_lights.rs): `DistantLights`, `Kind`
- [units.rs](../../distantland/crates/foundation/src/units.rs) and
  [output.rs](../../distantland/crates/foundation/src/output.rs): the versions
- [startup.rs](../../distantland/src/generation/startup.rs): `ensure_generated`,
  `check_output_status`

## Change it safely

- **Raise the right version.** The table above says which number fits your change.
- **Change the reader and the writer together.** Both use the crate `formats`. Do not write a second
  parser in the renderer.
- **Do not read files on the frame's thread.** Read on a thread and take the result later.
- **Keep the limit for one frame.** An arrival that goes past `ARRIVALS_IN_FRAME` or
  `ARRIVAL_BYTES_IN_FRAME` shows as a hitch when the player walks.
- **Give each view its own buffers.** All commands of a frame go to the GPU in one submit, so a
  second `write_buffer` to the same buffer replaces the first for every pass.
- **Test both cull paths** when you change what a static needs to be drawn. The processor's path and
  the shader hold the same rules.
