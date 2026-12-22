# PBR texture sets

The wgpu renderer can light a texture with PBR maps: how much of the surface is metal, how rough it
is, and which way it faces. It is off by default. Turn it on in `MGEXEgui.exe`, on the page "Mods
and tools" under "PBR textures", or in `mgeXE.toml`:

```toml
[render]
pbr_materials = true
pbr_green = "roughness"   # or "smoothness", see below
```

Start the game again after a change. A texture without PBR maps looks the same on or off. A large
set needs much more memory of the graphics card.

1. Install one set, as any texture mod. No plugin and no change of a mesh is needed: `rock.dds` has
   its maps beside it, as `rock_spec.dds` and `rock_nh.dds` or `rock_n.dds`.
2. Set `pbr_green` to the layout of the set. The files of both layouts have the same names, so the
   renderer cannot tell them apart. With the wrong one, rough surfaces shine and shiny ones do not.
3. Turn Project Atlas off, unless the set has maps for its atlases. A mesh that uses an atlas does
   not use the textures that the set covers.

| Channel of `_spec` | `roughness`: sets for OpenMW-PBR (wareya) | `smoothness`: sets for zesterer's shaders |
| --- | --- | --- |
| red | metal | metal |
| green | roughness | smoothness |
| blue | ambient occlusion | not used |
| alpha | not used | not used |

Some older mods have `_spec` files that hold the colour of the shine and are not PBR maps. The
renderer sees this from their colours and leaves these textures as they are without PBR.
`mgeXE.log` names them. A few PBR maps, mostly of leaves with large empty parts, are taken for old
ones and also keep the light of the game.
