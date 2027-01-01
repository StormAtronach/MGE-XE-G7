# PBR texture sets

The wgpu renderer can light a texture with PBR maps: how much of the surface is metal, how rough it
is, and which way it faces. It is off by default. Turn it on in `MGEXEgui.exe`, on the page
"Settings" under "Quality and speed", or in `mgeXE.toml`:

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

The setting also picks how the surface is lit, because the sets are painted for different shaders:

- `roughness`: a metal reflects in its own colour, and other surfaces reflect 4 % of the light that
  meets them head-on.
- `smoothness`: as in zesterer's shaders, a smooth surface reflects strongly and in white, and shows
  less of its own colour. The reflection is weaker where the base texture is dark. Only the textures
  of the set get this look. The colours and the light of the rest of the scene stay those of the game.

Some mods have `_spec` files that are not PBR maps. They hold the colour of the shine, which is what
OpenMW itself uses the name for. The renderer sees this from their colours and leaves these textures
as they are without PBR. `mgeXE.log` names them.
