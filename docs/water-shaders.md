# Water shaders of mods

A mod can give the surface of a water volume a pixel shader of its own: foam, lava, ice,
anything. Numidium does not ship such looks. It gives the place to plug them in.

A mod ships one file for each shader, `Data Files\shaders\water\<name>.wgsl`. Numidium does not
read the `.fx` files that mods made for the old Direct3D 9 renderer. The file name, without
`.wgsl`, is the name of the shader. It is not case
sensitive, and it has at most 31 bytes.

A surface uses the shader when its look names it (`WaterLook::shader`, see
`MGE_WaterLookSet`). The mod that owns the water volumes sets the look; with True Water it is
the key `shader=<name>` in the look line of the mesh.

The user can turn on shadows, point lights and caustics for water volumes
(`distant_land.water.volume_*`). They are part of the standard shading, so a shader that
calls it has them. Water from the distant land has no point lights.

The standard shading that a shader calls has the built-in ripples and caustics, also when a sea
mod gives its own to the surfaces with the standard look
([core-mods.md](core-mods.md), "Sea mods in the water volumes").

From under the water, every surface has the look from below, and not the shader of the mod.

## Near and far

The same shader draws a surface near the player and the same surface from the distant land.
Far away:

- `look.distant` is true, and the colour part of `surface.color` is 1. A tint from the vertex
  colour is not there.
- The look is the one in the mesh: the generator copies the look line of a water mesh into
  the distant land. A look that a script sets while the game runs does not reach it.
- The texture coordinates are those of the baked mesh. There is no second texture: `mesh1` is
  transparent black.

## The shader file

The example is `tw_lava.wgsl` of the True Water lava pool.

The file starts with the line `//! interface: mge-xe-water-wgsl 1`. The rest is WGSL with one
function:

```wgsl
//! interface: mge-xe-water-wgsl 1
fn water_shader(surface: WaterSurface) -> vec4f {
    let look = surface_look(surface);
    var shade = shade_water(surface, look);

    // Change shade.colour here.

    return finish_water(surface, shade, look);
}
```

Each water shader is a shader module of its own, so the names of a file do not meet those of
another file, and there is no limit of registers: two calls of the standard shading are only
slower. The renderer checks the file when a look first names it; a file that fails has the
standard look. So does a look that names a shader whose file is not there. Then
`nirender-host.log` in the game folder has the line
`water shader <name>: the standard look in its place: <reason>`. The reason can be the message
of the compiler.

| Name | What it is |
| --- | --- |
| `surface.world` | The place in the world |
| `surface.facing` | The way the mesh faces, length 1 (up for a mesh without normals) |
| `surface.tint` | The colour of the water: the emissive colour of the material |
| `surface.color` | The vertex colour of the mesh (white for a mesh without one). From the distant land: white, with the alpha of the mesh when the look has `opacity=vertex` |
| `surface.uv` | The texture coordinates of the mesh: the first set in `xy`, the second in `zw` (the first again when the mesh has one set) |
| `surface.flat` | The place in the plane of the ripples (that of the sea for a level surface) |
| `surface.screen`, `surface.pixel`, `surface.view_depth` | The place in the picture (0 to 1), the pixel, the view depth |
| `mesh0`, `mesh1`, `mesh_sampler` | The base texture of the mesh (white without one) and its second texture (transparent black without one, and far away), with mip levels, wrapped |
| `surface_look(surface)` | `WaterLook`: `drift`, `speed`, `scale`, `glow`, `opacity`, `clarity`, `tint`, `reflects_scene`, `distant`, `no_depth_test`, `p0` to `p3` |
| `standard_ripple(surface, look)` | The standard ripples: the normal as on a level surface, z up |
| `shade_water(surface, look)` | The standard shading up to the look, with the standard ripples |
| `shade_water_rippled(surface, look, ripple)` | The same with ripples of your own: `ripple` is the normal of the ripples as on a level surface, z up, of length 1. For a normal map, or ripples that move along a flow map |
| `WaterShade` | Its result: `colour`, `eye_vec`, `dist`, `fog`, `ripple`, `face`, `ray_depth` (how far the view ray goes through the water to what is behind the surface), `water_depth` (how deep that is under the surface) and `sun` (how much of the sun reaches the point, 0 to 1) |
| `finish_water(surface, shade, look)` | The last steps: glow and opacity |
| `fog_apply(colour, fog)`, `water_time()` | The fog of the shade on a colour; the time of the water in seconds |

The rest of the shared shading can be used too (`u` for the view of the frame: the camera,
the fog, the sun and the scattering; `water` for the values of the water; `reflect_scene`,
`sky_color`), but it can change; the names above are the interface.
[shader-mod-reference.md](shader-mod-reference.md) lists the names, also those that are taken.

`textureSample` needs uniform control flow in WGSL. Read the textures before a branch that
depends on the pixel, or use `textureSampleLevel` in it, and use `select` for a choice of
values.

A surface with a stencil test of its own (the water of a well, behind the mask of its opening)
is drawn in its place in the order of the game, after the mask, as the engine draws the shapes
of a mesh in order. That is so for every shader.
