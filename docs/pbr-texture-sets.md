# PBR texture sets

The wgpu renderer can light a texture with PBR maps: how much of the surface is metal, how rough it
is, and which way it faces. It is off by default. Turn it on in `mgeXE.toml`:

```toml
[render]
pbr_materials = true
```

Start the game again after the change. A texture without PBR maps looks the same on or off. A large
set needs much more memory of the graphics card.

## Install a set

1. Install the set as any texture mod. No plugin and no change of a mesh is needed: `rock.dds` has
   its maps beside it, as `rock_spec.dds` and `rock_nh.dds` or `rock_n.dds`.
2. If the set comes with a description file, or this folder has one ([`pbr-sets`](pbr-sets)), put it
   into `Data Files\shaders\pbr-sets`. Take only the files of sets that you have: two sets can name
   the same textures.
3. Turn Project Atlas off, unless the set has maps for its atlases. A mesh that uses an atlas does
   not use the textures that the set covers.

## The layouts

Two layouts are in use, with the same file names:

| Channel of `_spec` | OpenMW-PBR (wareya) | zesterer's shaders |
| --- | --- | --- |
| red | metal | metal |
| green | roughness | smoothness |
| blue | ambient occlusion | not used here |
| alpha | not used here | not used here |

A texture that no description file names has the first layout. With the wrong layout, rough and
shiny surfaces are the wrong way round.

Older mods have `_spec` files that hold the colour of the shine and are not PBR maps. The renderer
sees this from their colours and leaves these textures as they are without PBR. `mgeXE.log` names
them. When it is wrong about a texture, name the texture in a description file: a named texture is
always taken as PBR.

## The description file

A `.toml` file in `Data Files\shaders\pbr-sets`. A mod can ship its own.

```toml
name = "My set"
green = "smoothness"     # or "roughness", the default
blue = "unused"          # or "occlusion", the default
normal = ["_n"]          # the ends of the names of the normal maps; the default is ["_nh", "_n"]
spec = "_spec"           # the default
textures = ["tx_tent_02", "atl/atlas_velothi_*"]
```

- `textures` is needed. Each name is a path in the `textures` folder, without the end of the map. A
  `*` can stand at the end of a name; `"*"` alone is every texture.
- When two files name one texture, the first file in the order of the names has it. The log says so.
- A file with a fault is left out alone, with the reason in the log.
- The tool `tools/pbr_set.py` of the nirender repository writes the file from the folder of a set.

The files are read once, when the game starts.
