# Move a mod from MGE XE to Numidium

This page is for authors of mods that ship something for MGE XE. For each kind of file it says whether
Numidium reads it, and what to do if it does not.

| Your mod has | Numidium | What to do |
| --- | --- | --- |
| a post shader, `shaders/XEshaders/<name>.fx` | does not read it | Add `<name>.wgsl`: [from HLSL to WGSL](hlsl-to-wgsl.md) |
| a core mod, `shaders/core-mods/XE Mod <name>.fx` | does not read it | Write the functions that you change as hooks: [core mods](../core-mods.md) |
| a water shader, `shaders/water/<name>.fx` | does not read it | Add `<name>.wgsl`: [water shaders](../water-shaders.md) |
| Lua that uses `mge.shaders` | works | Keep the names of the shader and its variables |
| Lua that uses `mge.weather`, `mge.camera` and the other tables | works, with some differences | See the [Lua API](../architecture/mwse-api.md) |
| `MGE.ini` settings | does not read it | Use `mgeXE.toml`: [settings](../configuration/mge-toml.md) |
| distant land overrides | works | Ship them as [metadata](../mod-metadata-guide.md), so that the player has no extra step |

## Ship both

A player with an older MGE XE needs the `.fx` file, and a player with Numidium needs the `.wgsl` file. Both can be
in the same folder. Each program reads its own.

## Things that a post shader can do only here

- a pass at a smaller size, or with 16-bit floats
- the light above white, in `hdrframe`
- the weather, the lights of the frame, the shadow of the sun, the height of the land and the normals of the
  models
- values that Numidium saves between sessions, with the header key `settings`

The [examples](../examples/README.md) have a shader for most of them.
