# Examples

Each file here is a whole shader that shows one feature. To try one, copy it to
`Data Files/shaders/XEshaders`, then add it to the active shaders in `MGEXEgui.exe`.
[Your first shader](../quick-start/first-shader.md) shows how.

`cargo test -p mgeHost64 of_the_docs` compiles them all, so they fit the renderer of the same commit.

| File | Shows |
| --- | --- |
| [`01 Tint.wgsl`](01%20Tint.wgsl) | one pass, the picture, and two variables |
| [`02 Depth Mist.wgsl`](02%20Depth%20Mist.wgsl) | the depth, the fog colour, and `mgeflags` |
| [`03 World Place.wgsl`](03%20World%20Place.wgsl) | how to get from a pixel to its place in the world |
| [`04 Snow On Top.wgsl`](04%20Snow%20On%20Top.wgsl) | `surface_normal`, with a normal from the depth where the model has none |
| [`05 Sun Rays.wgsl`](05%20Sun%20Rays.wgsl) | two passes, a target of half size, and `sun_shadow` |
| [`06 Lamp Halos.wgsl`](06%20Lamp%20Halos.wgsl) | the lights of the frame, and how to get from the world to the picture |
| [`07 Lua Pulse.wgsl`](07%20Lua%20Pulse.wgsl) and [`07 Lua Pulse.lua`](07%20Lua%20Pulse.lua) | a shader that a mod drives from Lua |
| [`water_foam.wgsl`](water_foam.wgsl) | a water shader, for `Data Files/shaders/water` |

## Things that the examples do on purpose

- `depthframe` has 1e38 where nothing was drawn, such as the sky. Every example limits the depth before it
  multiplies with it.
- `surface_normal` gives no normal for distant land, grass and the sky. `04 Snow On Top.wgsl` checks `w` and
  uses the depth there.
- The list of lights also has lamps behind a wall. `06 Lamp Halos.wgsl` compares each lamp with the depth.
- `05 Sun Rays.wgsl` walks along the ray at half size, which is a quarter of the pixels.
- The mod in `07 Lua Pulse.lua` turns its shader off when the effect ends, because a shader that is off costs
  no time.
