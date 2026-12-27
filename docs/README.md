# Numidium documentation

Numidium replaces the renderer of Morrowind. The pages here are sorted by what you want to do.

## Start here

| You want to | Read |
| --- | --- |
| Play with Numidium | [Play with it](quick-start/play.md) |
| Write a shader for the picture | [Your first shader](quick-start/first-shader.md) |
| Build Numidium and change it | [Build and change the renderer](quick-start/build.md) |

## Write shaders

- The [examples](examples/README.md) are small shaders that work. Each one shows one feature.
- The [shader reference](shader-mod-reference.md) lists every value and function that a shader can use.
- The guides explain each kind of shader: [post shaders](../mgeHost64/POST_SHADERS.md),
  [water shaders](water-shaders.md) and [core mods](core-mods.md).
- The migration guides help you to move an old shader: [from HLSL to WGSL](migration/hlsl-to-wgsl.md)
  and [from MGE XE to Numidium](migration/from-mge-xe.md).

## Fix a problem

- [Errors](errors.md) lists the messages, with the cause and the fix of each one.
- The [help page for players](https://github.com/StormAtronach/nirender-plugin/blob/master/docs/TROUBLESHOOTING.md)
  covers the start of the game and how to report a problem.

## Understand the renderer

Read these pages in this order the first time:

1. [Two programs](guide/two-programs.md)
2. [A frame from start to end](guide/a-frame.md)
3. [Retained objects](guide/retained-objects.md)
4. [Pipelines and textures](guide/pipelines-and-textures.md)
5. [Distant land](guide/distant-land.md)
6. [Shadows and lights](guide/shadows-and-lights.md)
7. [Water](guide/water.md)
8. [Post shaders](guide/post-shaders.md)

`cargo doc -p mgeHost64 --document-private-items --open` makes the code reference from the comments in
the code.

## Settings and mods

- [Every setting of `mgeXE.toml`](configuration/mge-toml.md)
- [Metadata that a mod can ship for distant land](mod-metadata-guide.md)
- [PBR texture sets](pbr-texture-sets.md)
