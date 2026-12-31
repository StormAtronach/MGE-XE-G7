# Shadows and lights

The engine of Morrowind has no shadow from the sun on the land, and its lights end a few cells from
the player. MGE XE adds both. This page covers five parts of the renderer:

- the shadow map of the sun, and its cascades
- the shadow history, which keeps the edges of the shadows calm
- the shadows of the point lights near the camera, and the lampshades
- the lamps of the distant land
- the fog, and the light that the air adds to it

The light of the game's own point lights near the camera is not here. It belongs to the crate
`nirender_wgpu` in the repository nirender-plugin.

## The shadow map

A shadow map is a picture of the depth of the world as the sun sees it. A pixel is in shadow when
something in that picture is nearer to the sun.

One picture cannot be sharp at your feet and reach the horizon, so the renderer makes four, the
cascades. Cascade 0 covers the ground near the camera, and each next one covers a longer piece of the
view. `Shadow` keeps them in one depth texture with a layer for each cascade.

`Snap` places each layer on whole texels of the sun's view. Without it, the edges of the shadows
would crawl while you walk.

### The far cascades take turns

A shadow in the distance changes slowly on the screen, so the renderer does not draw every cascade in
every frame. `Turns` decides:

| Cascade | Drawn |
| --- | --- |
| 0 | in every frame |
| 1 | in every second frame |
| 2 and 3 | in one frame of `shadow.far_every`, never both in the same frame at the start value |

Between its turns a cascade keeps its layer and the matrix it was drawn with, so the shader still
reads the right place. Four things draw a layer again at once:

- the view turns so far that its part leaves the layer (`holds`)
- the sun jumps, for example when the player rests
- the player arrives at another place
- the settings of the casters change

### What casts

Three settings choose the groups that cast: `cast_characters`, `cast_objects`, and `cast_terrain` of
`distant_land.shadows`. In the cells that the game has loaded, the game's own shapes cast. The distant
terrain and the distant statics cast outside those cells. `reaches_into_cells` keeps the two apart, so
nothing casts twice.

`shadow_skip` gives the reason when a frame has no shadow map, for example an ordinary interior or a
night with no sunlight. The passes then do not run.

### What receives

The shader code of the shadow is in one file, `XE Mod Shadow.wgsl`, and every receiver includes it:

- the draws of the game, through the values that `frame_values` puts in the frame's group
- the grass and the water volumes, through `ShadowReceiver`
- post shaders, through `sun_shadow` (see [post-shaders.md](post-shaders.md))

`shadow_cascade_of` picks the cascade for a distance and blends two of them at the border.
`shadow_cascade_amount` moves the point a little along its normal, so that a wall does not shade
itself. `shadow_filter` then reads the map in a tent of 5 x 5 texels, with nine reads that each
compare four texels. A core mod can replace `shadow_filter`.

## The shadow history

The sun moves. Each texel of the map goes from lit to dark at once, so the edges of the shadows pulse,
and a filter cannot hide it. `ShadowTemporal` keeps the shadow of each pixel from frame to frame, and
the edge glides.

The renderer has no depth of the world before it draws the world, so the history works over two
frames:

```mermaid
flowchart LR
    A[Frame 1: world drawn] --> B[Raw pass: shadow of each pixel]
    B --> C[Resolve pass: mix with the old history]
    C --> D[Frame 2: the draws read the history]
```

In frame 2, a pixel finds the place where its point was in frame 1. `shadow_history_take` then does
two checks. If another object was at that place, the pixel uses its own shadow. If not, it takes the
history, but no further from its own shadow than `shadow.temporal_clamp`. A moving character thus
keeps a correct shadow.

The history starts again when it no longer fits: at the first frame, with another picture size, after
a frame with no resolve, at an arrival, and when the eye jumps. `Reset` names these cases.

Water volumes do not use the history. They blend over the picture and are not in its depth.

## The shadows of the point lights

A point light of the game shines through walls and people. With the tunable `point_lights.shadows` at
1, they and the lamp's own shade stop its light. It is off at the start, because it costs processor and GPU time in rooms with
many lamps.

A point light shines in all directions, so its shadow map has six faces, one for each side of a cube.
`PointLightShadows` keeps one layer for each light, with the faces side by side in it.

- `choose` picks the lights that matter most to the camera, 16 at the start. A light that comes or
  goes fades its shadow.
- `draw` draws a map again only when a shape in the light moves, comes, or goes, or when the light
  moves. The lights within `point_lights.shadows.close` of the camera are drawn at once. The others
  wait for their turn.
- `lamp_lit` in `XE Mod World.wgsl` reads the map. The edge gets softer away from the object that
  casts the shadow.

The object that holds a light casts no shadow from it. Else a lantern would darken its whole room, and
a carried torch would be hidden by the hand.

The lampshades fill that gap. The plugin looks at the model of the lamp and sends how much of the light
its shade and its bowl cover. `lamp_open` takes that part away, with no read of a map. The same switch
turns them on, and `point_lights.shadows.shades` says how dark they are.

The ambient light has no shadow, so the shadows are weak in a room where it is strong. For this reason
`point_lights.shadows.strength` starts above 1, which takes some of the other light too.

## The lamps of the distant land

At night a far town is lit by its lamps. The generator writes each lamp of the exterior cells to
`lights.data`. The radius and the colour come from the running game when it sends them, so a mod that
changes a light changes the distant one too.

A pixel cannot loop over all lamps of the world, so `LampBuilder` sorts them into a grid with two
levels:

1. One entry for each exterior cell. Most are empty and end the search at once.
2. Small cells inside a lit cell, each with a short list of the lamps that reach it.

The small cells are 1024, 512, or 256 units wide. The builder takes the largest size where no list is
longer than the light limit of the game. At 256 units it keeps the strongest lamps of a list that is
still too long. `LampRebuilds` runs the builder on a thread, because a change of the light settings
makes the whole grid again.

In the shader, `lamp_sums` finds the small cell of the pixel and adds its lamps. It uses the same
light functions as the game's near lights, so a lamp does not change its look when you walk to it. The
lamps flicker and pulse as their light record says.

The lamps light when the frame is dark: `darkness_gate` brings them in as the brightness of the sun
and the ambient light goes down. They light the exterior and the interiors that act like one.

[distant-land.md](distant-land.md) describes the points of light and the smoke, which come from the
same file.

## Fog and the light of the air

Three kinds of pixel have to agree about the fog: the ones that the game draws, the ones that MGE XE
draws, and the ones that a post shader changes. So the rules are written once, in `facts.rs`.

`FogRanges` takes the start and the end of the fog from the distant land settings in a cell with
distant land, and from the game in any other cell. `view_exponential_fog` says when the far part uses
an exponential curve.

`air_scattering` in `XE Common.wgsl` gives the light that the air adds in a direction, from the angle
to the sun and the height of the sun. The land, the water, and the sky share this one function.
`view_scattering` and `sky_scattering` say when it is on.

`fog_with` puts the parts together for a pixel of the distant land: the pixel's colour, the fog, the
light of the air, and `lamp_haze`, the glow of the lamps in the fog.

## Try a value while the game runs

The numbers of this page are tunables. `tunables.toml` holds their start values and their ranges, and
a command changes one while the game runs:

```lua
nirender.tune("set shadow.far_every 1")   -- draw all cascades in every frame
nirender.tune("reset shadow.far_every")
```

## Where to look in the code

- [shadow.rs](../../mgeHost64/src/renderer/shadow.rs): `Shadow`, `Snap`, `Turns`, `frame_values`,
  `CASTER_BIAS`
- [shadow_temporal.rs](../../mgeHost64/src/renderer/shadow_temporal.rs): `ShadowTemporal`, `Reset`
- [renderer.rs](../../mgeHost64/src/renderer.rs): `shadow_skip`, `reaches_into_cells`,
  `resolve_shadow`, `before_world`
- [XE Mod Shadow.wgsl](<../../assets/Data Files/shaders/core/XE Mod Shadow.wgsl>):
  `shadow_of_cascades`, `shadow_history_take`
- [point_light_shadows.rs](../../mgeHost64/src/renderer/point_light_shadows.rs): `PointLightShadows`,
  `put_shades`
- [lamp_grid.rs](../../mgeHost64/src/renderer/lamp_grid.rs): `LampGrid`, `LampBuilder`,
  `LampRebuilds`, `darkness_gate`
- [lamp_values.rs](../../mgeHost64/src/renderer/lamp_values.rs): `LightSettings`, `LightRecords`
- [facts.rs](../../mgeHost64/src/renderer/facts.rs): `ViewFacts`, `LightFacts`, `FogRanges`
- [XE Common.wgsl](<../../assets/Data Files/shaders/core/XE Common.wgsl>): `air_scattering`,
  `fog_with`
- [tunables.rs](../../mgeHost64/src/renderer/tunables.rs): the names of the tunables

## Change it safely

- **Keep a layer with its matrix.** A cascade that is not drawn in this frame must be read with the
  matrix of the frame that drew it.
- **Call `forget` when the casters change.** Else a far cascade shows the old casters until its next
  turn.
- **Change the shadow in the shared file.** A copy of the filter in one receiver makes a seam where
  two receivers meet.
- **Change the fog in the shared function.** The same is true for the land, the water, and the sky.
- **Test a slow sun and a fast camera.** The history hides a fault in a still picture. Turn the view,
  rest for an hour, and walk through a door.
- **Give each pass its own values.** The four layers go to the GPU in one submit, so each has its own
  view group (`view::SHADOW`).
