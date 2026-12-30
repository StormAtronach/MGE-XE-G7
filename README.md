# Numidium

Numidium is a graphics extender for *The Elder Scrolls III: Morrowind*.

It is based on [MGE XE](https://github.com/Hrnchamd/MGE%20XE), the Morrowind
Graphics Extender, through the [MGE XE Unofficial
Fork](https://github.com/NullCascade/MGE%20XE) and the MGE XE G7 fork. Some
files and folders still have their MGE XE names, so that existing installs and
mods keep working.

Numidium is a project of its own and has rough edges. Please report problems
here, not on the MGE XE page.

## What it does

Numidium extends Morrowind's visuals with distant land, animated grass, per-pixel
lighting, post-process shaders, and much more. It provides a GUI for configuring
various graphics-related settings and additionally enables the scripting
interface that MWSE Lua mods depend on.

It does not work with OpenMW.

## What's different from MGE XE 0.19.1

The primary expected difference is **performance**. Adding new visuals or
features was not the initial goal, but some snuck in and are detailed below.

The majority of changes are oriented around one goal: **reducing draw calls**.

We do this by:

1. Optimizing and simplifying objects into appropriate "LOD" representations
   suitable for rendering in a distant scene.
2. Generating a shared texture atlas and having all objects sample from it
   rather than their own individual textures.
3. Merging all objects of each cell into a single instance, which the prior
   steps' shared atlas makes possible.
4. Computing visibility data and doing runtime *occlusion culling*, so cells
   obscured by landscape do not draw at all.

## Other changes

* **Faster generation**

  We ask the generator to produce a lot more data than prior MGE XE builds did,
  but we also made it *much faster*. It's been rewritten from scratch, is now
  natively 64-bit (can handle larger installs), and is thoroughly multi-threaded
  and incremental. Despite doing more work it typically runs full rebuilds
  around 25x faster than the original MGE XE generator. On my 12-core 3.7 GHz
  machine, it went from 8m12s to 19s for a full TR+SHOTN+PC install. The more
  cores you have to throw at it, the larger that difference becomes.

  Since generation is now incremental, subsequent modifications after your first
  generation should be far faster. Typically just a few seconds (depending on
  what kinds of changes they contain). Automatic change detection and
  regeneration can now be enabled so you don't have to revisit the GUI after the
  initial run.

* **Better landscape detail**

  The landscape implementation has been rewritten entirely. In prior MGE XE
  builds the texture quality of landscape would get progressively worse the more
  landmass mods you installed. With large worlds it dedicated only a few pixels
  to each entire cell and relied on an overlaid noise texture to fake detail. In
  this fork, landscape texture quality is much higher and entirely independent
  of world size. Geometry quality is also improved. Distant landscapes now look
  basically identical to near ones.

* **Dark mode GUI**

  The GUI was rewritten from scratch and now features a dark mode theme while
  staying faithful to the original layout. Grass mods are auto-detected and
  displayed in their own list independent of plugins to reduce user mistakes.
  Across the GUI various new knobs for fine-tuning distant land performance are
  now available.

* **TOML configuration**

  All of MGE XE's configuration settings have been moved to a single
  `mgeXE.toml` file in the Morrowind root folder, aligning with other ecosystem
  tooling. The generator now also detects and auto-loads plugin `-metadata.toml`
  files, allowing authors to configure distant land overrides and dynamic
  visibility for their mods without requiring users to complete complicated,
  obscure installation steps.

* **Custom DXVK integration (older releases)**

  Older MGE XE G7 releases shipped (and required) a custom build of DXVK for
  their Direct3D 9 renderer. This build has neither of them. The highlights
  below are from those releases. They do not say what works with the wgpu
  renderer.

  Highlights:

  * **Native depth capture** allows us to avoid re-drawing the entire scene a
    second time just for depth information; we now read what's already on the
    GPU.
  * **Native per-pixel lighting** allows us to pass compact lighting data
    directly to the GPU rather than using slow legacy shader paths,
    significantly reducing PPL overhead.
  * **Expanded light limits**, an optional feature that raises the maximum
    number of lights that can influence an object from 8 to 32, removing most
    lighting seams.
  * **Indexed skinning** allows us to remove the 4-bones-per-shape limitation
    and render skinned objects like NPC hands in a single draw rather than
    dozens.
  * **BC7 texture support**, a newer compression format that preserves
    significantly more detail, providing better compatibility with OpenMW mods.

## The wgpu renderer (test build)

With this build, the game draws through the `nirender` MWSE plugin and `numidium.exe` with
wgpu instead of Direct3D. The archive includes the plugin. You can play without Numidium,
with no distant land and no Numidium graphics. To do so, close the game, start `MGEXEgui.exe`,
and tick "Disable Numidium in-game" on the page "Game and help", under
"Fix a problem". How to install and use it, its known issues and
how to report a problem are in the nirender docs: `nirender docs\README.md` in the archive,
or <https://github.com/StormAtronach/nirender-plugin/blob/master/README.md>. `Numidium Renderer Reference.md` is the
reference for developers and mod authors.

A recommended mod for the post shader Point Glow: [Improved Lights for All Shaders](https://www.nexusmods.com/morrowind/mods/51463)
(ILFAS) 1.3, meshes only. It moves the lights of the lamp meshes to their flames, where Point Glow draws its halo.

## Requirements (IMPORTANT, READ CAREFULLY)

This release raises the hardware floor a long way over MGE XE 0.19.1. On
unsupported hardware the symptom is a crash at launch or a permanent black
screen.

- 64-bit Windows 10 (1809 or later) or Windows 11. Windows 7, 8 and 8.1 cannot
  run this.
- A graphics card supporting Vulkan 1.3:
  - NVIDIA GeForce GTX 900 series or GTX 750 Ti (Maxwell) and newer. Kepler
    cards, the GTX 600 and 700 series, are not supported.
  - AMD Radeon RX 400 series (Polaris) and newer. HD 7000/8000 and R7/R9 200/300
    are not supported.
  - Intel Iris Xe (11th generation Core) or Arc. Older integrated graphics are
    not supported.
- Other cards with Vulkan 1.1 or Direct3D 12 (resource binding tier 2 and
  shader model 6), BC texture compression and 32 textures in a shader stage
  may work, but are not tested.
- Graphics drivers from 2023 or newer.
- A CPU with SSE4.2, so Intel Nehalem (2008) and AMD Bulldozer (2011) or newer.
- The DirectX June 2010 redistributable and the Visual C++ runtime.
- 8 GB or more of VRAM for large mod lists. Less may work but will require
  reducing generator settings below the defaults.
- SSD and your game data installed on it. Technically not required, but the
  generation experience will be excruciating without it.
- [Morrowind Code Patch](https://www.nexusmods.com/morrowind/mods/19510/) 2.4 or
  2.5 beta 19, needed for MWSE.
- [MWSE 2.1](https://www.nexusmods.com/morrowind/mods/45468) with the native ABI
  for DLL modules. The archive has this `MWSE.dll`; without it the game runs
  without Numidium.

## Install

There is no installer. Extract the archive into your Morrowind folder, the one
containing `Morrowind.exe`, overwriting when asked.

This build does not include `d3d9.dll`, the custom build of DXVK that older MGE XE G7
releases required, and the wgpu renderer does not need it.

The install steps of the test archive with the wgpu renderer (its name ends in
`-nirender-v<version>`) are in `nirender docs\docs\INSTALL.md` in the archive, or
<https://github.com/StormAtronach/nirender-plugin/blob/master/docs/INSTALL.md>.

After installing run `MGEXEgui.exe` from the Morrowind folder:

1. Generate distant land on the Distant land page, which opens first. This part can take a while.
2. Set your resolution and graphics options on the Settings page. Prefer
   borderless windowed mode if possible.

Re-run the generator whenever you add or remove mods that change the world, or
enable automatic regeneration.

## Upgrading from MGE XE

Extract over your existing install, run `MGEXEgui.exe`, and regenerate distant
land. That last step is not optional.

Your old settings will not carry over. We do not migrate `MGE.ini` into
`mgeXE.toml`. You will need to set your options up again from the GUI.

The wgpu renderer does not read `.fx` core mods. It reads WGSL hook files
(`Data Files/shaders/core-mods/XE Mod <name>.wgsl`) that replace named
functions of its shaders: see [docs/core-mods.md](docs/core-mods.md).
[docs/shader-mod-reference.md](docs/shader-mod-reference.md) lists what the
shaders of mods can use.

It does not read `.fx` post-process shaders either. A post-process shader needs
the file `Data Files/shaders/XEshaders/<name>.wgsl`. After running the game, check
`mgeXE.log` for errors. `mgeXE-shaders.txt` in the Morrowind folder says whether each
post-process shader compiled.

## Uninstall

Delete `d3d8.dll`, `d3d9.dll` (if present), `dinput8.dll`, `MGEXEgui.exe`,
`numidium.exe`, `mgeXE.toml`, `mge3\MGE XE Default Statics Classifiers.toml`,
the `Numidium docs` folder and `Data Files\distantland`. The test archive with
the wgpu renderer has more files: "Uninstall" in
`nirender docs\docs\INSTALL.md` lists them, or
<https://github.com/StormAtronach/nirender-plugin/blob/master/docs/INSTALL.md#uninstall>.

## Credits

A lot of people have worked on MGE and MGE XE over the years.

MGE was written by Timeslip, LizTail, Krzymar and Phal. Hrnchamd has maintained
MGE XE since. The "MGE XE Unofficial Fork" featured contributions from descawed,
Greatness7, NullCascade and vtastek. There's probably more names that belong in
this list but it's hard to keep track.

Additional thanks goes to the play-testers on the MMC discord who've been
helping with bug hunting and feature ideas for months. Thanks to Robin Hjelti,
Storm, vtastek, romavictrix3858, Kynesifnar, MS, Sharmat, Melchior Dahrk and any
others I can't remember at the moment.

## License

GPL v2. Copyright remains with the original authors. This fork adds no further
restrictions.
