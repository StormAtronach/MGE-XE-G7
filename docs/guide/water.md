# Water

MGE XE replaces the flat water of Morrowind. The renderer hides the engine's plane and draws a sea
that reflects the sky and the land, bends what is under it, and moves with the wind, the rain, and
the player.

There are two kinds of water, and they share one shading:

- **The sea** is one plane at the water level of the cell.
- **A water volume** is a mesh that a mod marks as water: a pond on a hill, a waterfall, a pool of
  lava.

This page describes how the parts work. If you want to write a water shader, read
[water-shaders.md](../water-shaders.md). If you want to change the sea for every player of your mod,
read [core-mods.md](../core-mods.md).

## The order in a frame

[a-frame.md](a-frame.md) shows the whole frame. The water has these parts of it:

```mermaid
flowchart LR
    A[Dynamic waves] --> B[Reflection]
    B --> C[World]
    C --> D[Caustics]
    D --> E[Far water and volumes]
    E --> F[Sea plane]
    F --> G[Blended shapes]
```

The waves and the reflection run before the world, in command buffers of their own. The sea draws at
the place where the engine draws its plane, through the hook `draw_water_plane`. The caustics and the
surfaces come at the end of the world scene, before the sea plane, because they change or read the
picture of the world. One exception stays in the game's own order: a surface that itself blends or
uses the stencil buffer (`draw_held_in_order`).

## The sea

`Water::draw` draws a large disc at the water level. The shader reads four things for each pixel:

- a normal, from a wave texture that moves with the time
- the reflection
- the picture so far, which it reads at a shifted place for the refraction
- the depth of the picture, for the shore and for the colour of deep water

`PlanePipelines` holds the variants. With dynamic waves the plane is a finer disc, because the waves
move its vertices. The disc also has a variant for wireframe, and one that leaves out the dry spaces.

### Dry spaces

A dry space is a closed mesh with no water inside, for example the hold of a boat. A mod sends its
triangles, and `read_masks` reads them from the record. `Dry` draws the faces that lie behind the
water, and each face turns one bit of the stencil buffer over. An odd count means that the point is
inside, and the water does not draw there.

## The reflection

`begin_reflection` opens a pass with a mirrored camera. Three things draw into it, in this order: the
sky (`reflect_sky`), the distant terrain (`reflect_land`), and the distant statics
(`reflect_near_statics`). Everything under the water level is cut off.

The picture is square, 1024 pixels wide, or 512 with the setting `reflection_resolution` on half.
`finish_reflection` makes smaller copies of it when the blur is sharp at the waterline and soft
above. The pass that makes them does not run without that blur.

A reflection costs as much as a small frame, so the renderer leaves it out when it can. `Reflection`
has the three answers:

| Answer | When | Result |
| --- | --- | --- |
| `Mirror` | the sea can be in view, or another part reads the picture | the full pass |
| `Fill` | the cell has no distant land, or it is an interior and `reflect_interiors` is off | one colour |
| `None` | no water, a menu, or the plane is out of view | no pass |

`Water::plane_in_view` tests the plane. A mod's water shader that reads the reflection keeps it on in
every frame, because its surface can be in view when the sea is not.

## Dynamic waves

`Ripples` simulates two height fields on the GPU, 80 steps for each second of the game:

- **Rain.** Drops fall on a texture that repeats over all the water. The weather sets their number.
- **The player.** A texture lies around the player and moves along. Walking through water pushes it
  down.

The water shading adds the slope of both to its normal. When the time of the game stands still, the
simulation stops.

## Caustics

Caustics are the moving lines of light on the ground under water. `Caustics` draws one pass over the
picture and multiplies it: more where the waves focus the light, less in deep water and at a distance.
It reads only the depth, so it needs no copy of the picture.

One blend can make a pixel at most twice as bright. `draws` therefore repeats the draw for a higher
`caustics_intensity`.

## Water volumes

### How a mesh becomes water

A material that a mod marks has a specular power that no real material has:

| Specular power | Meaning |
| --- | --- |
| 99998 | water that reflects the picture and the sky |
| 99997 | water that reflects only the sky |
| 100000 and up | water with a look, and the look's slot is the rest of the number |

`volume_marked` tests it. The renderer then does not draw the shape as the game would. It keeps it
through the hook `hold`, and `Volumes::draw` draws it with the shading of the water.

A volume can face any way and be at any height, so the reflection picture of the sea does not fit it.
Its shader follows the reflected ray through the picture on the screen, and takes the sky where the
ray finds nothing.

Volumes far from the player come from the distant land. The generator keeps the look with the mesh,
and `far_water` gives the surfaces that are in view.

### Looks

`Look` holds what a surface can change:

- the direction and the speed of the flow, and the size of the ripples
- the glow, the opacity, and the clarity of the water
- the sky that it reflects
- sixteen free numbers, and the name of a shader

A look comes from one of two places:

- a script calls `MGE_WaterLookSet`, and the game side sends the table of looks as a record
- a line of text in the mesh, which `Look::parse` reads

### How a water shader is joined in

A look can name a shader, `Data Files\shaders\water\<name>.wgsl`. The file has one function:

```wgsl
//! interface: mge-xe-water-wgsl 1
fn water_shader(surface: WaterSurface) -> vec4f {
    let look = surface_look(surface);
    var shade = shade_water(surface, look);
    return finish_water(surface, shade, look);
}
```

`shader_with` puts the parts of the module in order: the view, the depth functions, the scattering,
the shared shading, the entry points of a surface, and the file. The standard look is the same module
with a built-in `water_shader`, so a mod can call everything that the standard look calls.

`shader_check::check` checks the text before the graphics card gets it. A file that is missing or
has an error gives a line in `nirender-host.log`, and the surface keeps the standard look.

`Key` lists what makes two pipelines differ, for example the vertex layout, the shader, and near or
far. `Volumes` makes a pipeline when a surface first needs it and keeps it.

## Hooks of core mods

A core mod changes one function of the water and leaves the rest. The sea has four hooks:
`water_vertex`, `water_color`, `underwater_color`, and `water_normal`. The volumes take the normal
and the caustics of such a mod too, but only for surfaces with the standard look. A shader of a mod
always gets the built-in ones, so it looks the same with every sea.

## Where to look in the code

- [water.rs](../../mgeHost64/src/renderer/water.rs): `Water`, `PlanePipelines`, `plane_source`,
  `begin_reflection`, `finish_reflection`
- [water/volume.rs](../../mgeHost64/src/renderer/water/volume.rs): `Look`, `Volumes`, `Key`,
  `shader_with`, `water_shader_source`
- [water/dry.rs](../../mgeHost64/src/renderer/water/dry.rs): `Dry`, `read_masks`
- [ripples.rs](../../mgeHost64/src/renderer/ripples.rs): `Ripples`, `simulate`
- [caustics.rs](../../mgeHost64/src/renderer/caustics.rs): `Caustics`, `draws`
- [statics/far_water.rs](../../mgeHost64/src/renderer/statics/far_water.rs): the far surfaces
- [renderer.rs](../../mgeHost64/src/renderer.rs): `make_plan`, `draw_sea_caustics`, `draw_surfaces`
- [XE Mod Water.wgsl](<../../assets/Data Files/shaders/core/XE Mod Water.wgsl>) and
  [XE Mod Water Volume.wgsl](<../../assets/Data Files/shaders/core/XE Mod Water Volume.wgsl>)

## Change it safely

- **Keep the names that mods call.** `surface_look`, `shade_water`, `finish_water`, and the fields of
  `WaterSurface` are an interface. A change of their meaning needs a new interface number.
- **Change the shared shading for both kinds of water.** Look at a lake and at a pond after it.
- **Do not add work without a reader.** The reflection, its smaller copies, and the caustics each have
  a reason to stay away. Give a new pass one too, and log it as skipped.
- **Do not read the reflection of the sea in a volume.** It is right only at the level of the sea.
  `pool_check` refuses a hook that does it.
- **Read only what the vertices may read** in `water_vertex`. `plane_check` tests this when the mods
  are read, so the error names the mod and not the pipeline.
- **Use the uniforms of your own kind.** The plane and the volumes have separate buffers, because one
  frame is one submit.
