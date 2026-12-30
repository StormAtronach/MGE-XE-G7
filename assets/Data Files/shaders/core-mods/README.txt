This folder holds core mods: files that change parts of the core shaders of the MGE XE renderer (wgpu).

A core mod is a WGSL file with a name such as "XE Mod Shadow.wgsl", "XE Mod Water.wgsl", "XE Mod Sky.wgsl", "XE Mod Particles.wgsl", "XE Mod Grass.wgsl", "XE Mod Caustics.wgsl" or "XE Mod Lighting.wgsl". Its first line is:

//! interface: mge-xe-core 2

The file holds only hooks: the functions that the renderer names for that file, with their exact signatures. It can also hold helpers, constants and structs of its own whose names start with "mod_". It cannot hold a binding, an entry point or a variable outside a function. The renderer keeps all other parts of its shaders. "XE Mod Shadow Data.wgsl" holds no code, only a line of values ("//! values: shade = ..., shade_color = ..."). In the folder "Numidium docs" of the Morrowind folder (and in the source code of MGE XE), docs/core-mods.md describes the hooks, their signatures and the functions that each hook can call, and docs/shader-mod-reference.md lists them in short form.

The renderer reads these files when the game starts, and again when a mod calls mge.reloadDistantLand(). If a file breaks a rule, or the graphics device does not accept it, the renderer drops that file and uses its own built-in hooks for it. nirender-host.log in the Morrowind folder names the file and the reason. "XE Mod Shadow" and "XE Mod Shadow Data" are dropped together.

The shadow map has four cascades. The hook of "XE Mod Shadow.wgsl" is "shadow_filter": it says how dark the sun's shadow is at a point. Files made for the older interface (mge-xe-core 1) still load, except "XE Mod Shadow.wgsl". Its old hooks "shadow_esm" and "shadow_delta" belonged to an earlier kind of shadow map. The renderer drops such a file together with its "XE Mod Shadow Data.wgsl", and nirender-host.log gives the reason. To update the file, write its shadow as "shadow_filter" and change the first line to mge-xe-core 2.

The old Direct3D 9 files do not work here. Do not copy "XE Mod" .fx files into this folder: the renderer does not run an .fx file. nirender-host.log names each such file that the renderer knows and that has no .wgsl file of the same name.

For post shaders (the effects in shaders/XEshaders), see "Numidium Post Shaders Readme.md" in the Morrowind folder.