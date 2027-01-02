# The shader packs of the wgpu renderer

Each folder here is one pack: the `.wgsl` files that port the MGE XE shaders of one mod to the
wgpu renderer. The name of a pack is `<Mod> - wgpu shaders`. Its folders are those of
`Data Files`, so a pack installs as a mod of its own (in Mod Organizer, a mod placed after the
mod that it ports), or by a copy of its folders into `Data Files`.

The shader files of a pack are `.wgsl` files. The wgpu renderer does not read the mod's own
`.fx` files. It reads the `.wgsl` file of the same name:

- a post shader: `shaders/XEshaders/<name>.wgsl` (POST_SHADERS.md of mgeHost64);
- a core mod: `shaders/core-mods/XE Mod <name>.wgsl` (docs/core-mods.md);
- a water look: `shaders/water/<name>.wgsl`, the name of the look line's `shader=`.

[shader-mod-reference.md](../docs/shader-mod-reference.md) lists what these shaders can use.

| Pack | Its mod |
| --- | --- |
| Enhanced Water Shader - wgpu shaders | Enhanced Water Shader 2.2 Green-Blue by Krokantor, updated for MGE XE 0.13.0 by Hrnchamd |
| Ashfall - wgpu shaders | Ashfall (`ashfall.fx`) |
| Watch the Skies - wgpu shaders | Watch the Skies (its `Sunshafts.fx` and `XE Mod Sky.fx`) |
| Watch the Skies (older, Morrowind Refreshed) - wgpu shaders | the older Watch the Skies of Morrowind Refreshed (its `Sunshafts.fx` and `XE Mod Sky.fx`) |
| Joy of Painting - wgpu shaders | Joy of Painting (its 23 `jop_*.fx` shaders) |
| Magicka Expanded - wgpu shaders | Magicka Expanded (`oj_me_fog_box.fx`) |
| Skoomaesthesia - wgpu shaders | Skoomaesthesia (`skoomaesthesia.fx`) |
| MM - Enhanced Invisibility - wgpu shaders | MM - Enhanced Invisibility (`Invisibility.fx`) |
| Heat Haze - wgpu shaders | Heat Haze - A MGE XE Shader Mod (`heathaze.fx`) |
| Vapourmist - wgpu shaders | Vapourmist 5.1.0 (`tew_fogbox.fx`, `tew_dust.fx`) |
| Eternal Shine - wgpu shaders | Eternal Shine (`Eternal Shine.fx`; the lights of the frame and the weather of the game, W622, in place of its Lua) |
| Ultra Bloom - wgpu shaders | Ultra Bloom, the current version (`Ultra Bloom.fx`, `XERO-lut.fx`); no install has its `Ultra Bloom.fx` |
| STEP Shaders Compilation - wgpu shaders | STEP Shaders Compilation (its 6 shaders) |
| Morrowind Graphics Guide Shaders - wgpu shaders | Morrowind Graphics Guide Shaders (its 5 shaders that are not stock) |
| Outlander Configuration - wgpu shaders | Outlander Configuration (its 3 shaders) |
| Kogoruhn Expanded - wgpu shaders | Kogoruhn Expanded (`Disorient.fx`) |
| Inspect It - wgpu shaders | Inspect It (`InspectIt/Bokeh.fx`) |
| Modern Lockpicking (MWSE) - wgpu shaders | Modern Lockpicking (MWSE) (`modern-lockpicking/Bokeh.fx`) |
| Pixel Shader Style Water for MGE XE - wgpu shaders | Pixel Shader Style Water for MGE XE 1.0 by Hrnchamd (its `XE Mod Water.fx`, md5 7f40c5546d36b84cbdc83b2830def8ff, in Morrowind Refreshed and Morrowind Refreshed (260602)) |
| CRT Shader - wgpu shaders | CRT Shader (`CRT.fx`, md5 6a8b5ea4e1f7bc11074aa8e4752abed7, and `CRT Zoomed Out.fx`, md5 0be439714569ad6176827e796595ae15, in Outlander) |
| Darker Nights - wgpu shaders | `Darker Nights.fx`, md5 85d20186c83457f61cc449dcfa1544d3: a file of MGE XE v0.20.0 that MGE XE removed (d2ed258), in `mods/MGE XE G7 Fork` of Morrowind75 - Poison Song and in the game folder of Morrowind Refreshed (260602). Written by hand from the `.fx` |
| True Water - Odai - wgpu shaders | `tw_foam.fx`, md5 10c758a2be9a6e447316c655798409eb, of the True Water showcase `True Water - Odai`. Written by hand from the `.fx` |
| True Water - Flow Map - wgpu shaders | `tw_flowmap.fx`, md5 5439e388e2823c125485b09eebc912c4, of the True Water showcase `True Water - Flow Map`. Written by hand from the `.fx` |
| Underwater Dust - wgpu shaders | Underwater dust raymarching by vtastek v0.01a (`underwaterdust.fx`, md5 923d336015e7c56ff71c86df9096a43e). No install has its mod, so the pack has the name of the shader. Written by hand from the `.fx`. MIT licence, with vtastek's agreement (`LICENSE.txt` in the pack) |
| Remiros Groundcover - wgpu shaders | the looks of the grass shader of Remiros' Groundcover (the soft end, the vertex colour sway, the wrap light), which were options of MGE XE's core grass shader on wgpu from 2026-10-15, with Remiros' approval (`NOTE.txt` in the pack). Written by hand |
| zesterer's shader ports - wgpu shaders | no mod: the ports of the ideas of zesterer's mods, all in this pack. Now: two looks of the water from descriptions of the techniques of zesterer's openmw-shaders (the absorption of the light under the sea, the water line on the shore), and the point glow from a description of zesterer's Volumetric Clouds & Mist (a halo around each light). Our own code (D1226, `NOTE.txt` in the pack). Written by hand |

Two packs give `shaders/core-mods/XE Mod Water.wgsl`: Enhanced Water Shader and Pixel Shader
Style Water. Install one water pack at a time, the one of the water mod that is on. The test
`each_water_file_of_the_packs_is_used` of `core_mods.rs` checks each water file of the packs.

Three packs give `shaders/XEshaders/Sunshafts.wgsl`: Watch the Skies, the older Watch the Skies
and STEP Shaders Compilation. Two packs give `shaders/core-mods/XE Mod Sky.wgsl`: Watch the Skies
and the older Watch the Skies. Install one pack of a mod at a time, the pack of the version of
the mod that is on.

## Ports for the distant land

`Ashfall - distant land` has no shaders. Its Lua script shows the tents, campfires and other things
that the player places with Ashfall in the distant land, and hides the trees that the player fells.
It uses the module `distantLand` ([mwse-api.md](../docs/architecture/mwse-api.md)). Install it beside
Ashfall. Its metadata file adds 31 meshes to the distant land, so Numidium makes the distant land
again at the next start.

It does not show the covers that the player attaches to a tent. If the player placed a campfire over
one of the game's own before installing this port, the distant land shows both.

`Glow in the Dahrk - distant land` lights the distant windows when Glow in the Dahrk lights the near
ones. It has no shaders either. Install it beside Glow in the Dahrk. It follows the mod's own hours and its
option to spread the change over some minutes.

## The settings of the packs

If no mod controls a post shader of a pack, the player can adjust it like a stock shader. The line
`settings` of its header names the settings, and `<name>.toml` beside it gives each one a label, a
tooltip and a range. The Parameters button of the shader opens them in the game menu and in
MGEXEgui. Their defaults are the numbers of the mod's `.fx`.

The shaders of these packs have no settings, because the Lua of the mod turns them on and off and
sets their variables:

- Ashfall
- Heat Haze
- Inspect It
- Joy of Painting
- Kogoruhn Expanded
- Magicka Expanded
- MM - Enhanced Invisibility
- Modern Lockpicking (MWSE)
- Skoomaesthesia
- Vapourmist

The Sunshafts files, STEP's `Eye Adaptation (HDR).wgsl` and Krokantor's `Underwater Effects.wgsl`
share their file name and the names of their settings with a stock shader. A value that the player
saved for the stock shader also applies to the shader of the pack, and the other way round.

## The written ports

These pack files were written by hand from the mod's `.fx`, not exported: the files of core
mods, and post shaders of mods that the renderer had no built-in port of.

- `Remiros Groundcover - wgpu shaders/shaders/core-mods/XE Mod Grass.wgsl`: the three grass
  hooks, from the code of the three looks in MGE XE's core grass shader before W666 (the
  keys `soft_end`, `vertex_color_sway` and `wrap_lighting` of `[distant_land.grass]`). The
  three choices are the constants `mod_soft_end`, `mod_vertex_color_sway` and
  `mod_wrap_lighting`, all on. The test `the_grass_file_of_the_pack_is_used` of
  `core_mods.rs` checks the file.
- `zesterer's shader ports - wgpu shaders/shaders/core-mods/XE Mod Caustics.wgsl`: the two caustics
  hooks, from the descriptions of a page of our team, not from code (D1226). The three looks
  are the constants `mod_absorption`, `mod_water_line` and `mod_wet_band`, all on. Under water
  the bright lines of the built-in caustics take the sun of the weather (`mod_open_sun_gain`,
  from `caustics_underwater_color` and `caustics_underwater_weight`). The test
  `the_caustics_file_of_the_pack_is_used` of `core_mods.rs` checks the file.
- `zesterer's shader ports - wgpu shaders/shaders/XEshaders/Point Glow.wgsl`: a halo in the air
  around each light of the frame, from the description of a page of our team, not from code
  (D1226). Off until a chain names "Point Glow"; its 11 settings are in its header. The tests
  `the_halo_is_the_halo_by_the_steps`, `the_halo_takes_its_lights_and_its_radius` and
  `the_point_glow_values_are_the_settings_of_the_file` of `post.rs` check the file.
- `Watch the Skies - wgpu shaders/shaders/core-mods/XE Mod Sky.wgsl`: the `clouds_color` hook,
  from `CloudsPS` of `XE Mod Sky.fx`, md5 9ec82f14916051527a12be3577689c53, of
  `mods/Watch the Skies` in Outlander and Outlander-test and of
  `mods/Watch the Skies - Dynamic Weather and Sky Effects` in Morrowind Refreshed (260602). The
  `.fx` changes only `CloudsPS`, so the file has only that hook.
- `Pixel Shader Style Water for MGE XE - wgpu shaders/shaders/core-mods/XE Mod Water.wgsl`: the
  four water hooks, from `XE Mod Water.fx`, md5 7f40c5546d36b84cbdc83b2830def8ff, of
  `mods/Pixel Shader Style Water for MGE XE` in Morrowind Refreshed and Morrowind Refreshed
  (260602).
- `CRT Shader - wgpu shaders/shaders/XEshaders/CRT.wgsl` and `CRT Zoomed Out.wgsl`: from
  `CRT.fx` (md5 6a8b5ea4e1f7bc11074aa8e4752abed7) and `CRT Zoomed Out.fx` (md5
  0be439714569ad6176827e796595ae15) of `mods/CRT Shader` in Outlander. The two files differ only
  in their switches and the zoom of the curve; the switches and strengths are settings in the
  `.wgsl`.
- `Watch the Skies (older, Morrowind Refreshed) - wgpu shaders/shaders/XEshaders/Sunshafts.wgsl`:
  from `Sunshafts.fx`, md5 a0265743472e0aa94336b530a830c9d0, of
  `mods/Watch the Skies - Dynamic Weather and Sky Effects` in Morrowind Refreshed. It is the stock
  Sunshafts with other numbers, two of them in expressions, so the stock port did not take them:
  the file is the stock Sunshafts with all the numbers of the `.fx`.
- `Watch the Skies (older, Morrowind Refreshed) - wgpu shaders/shaders/core-mods/XE Mod Sky.wgsl`:
  from `XE Mod Sky.fx`, md5 56b31f168d28ae2453e019552a53308e, of the same mod in Morrowind
  Refreshed. It is the current Watch the Skies' `XE Mod Sky.fx` with 9 other numbers: the file is
  the port of the pack "Watch the Skies - wgpu shaders" with these numbers.
- `Underwater Dust - wgpu shaders/shaders/XEshaders/underwaterdust.wgsl`: from
  `underwaterdust.fx` by vtastek, md5 923d336015e7c56ff71c86df9096a43e. The `.fx` reads
  `depthframe` with a linear filter; the `.wgsl` reads it with `point_clamp`, the one filter that
  `depthframe` takes. The functions that the `.fx` does not call (`erot`, `GetNormal`) and the
  values of `GetDist` that it does not use are not in the `.wgsl`.
- `Vapourmist - wgpu shaders/shaders/XEshaders/tew_fogbox.wgsl` and `tew_dust.wgsl`: from
  `tew_fogbox.fx` (md5 bf4a50e688d3174cee99fa29e0471dc3) and `tew_dust.fx` (md5
  3e447c2a867a0ae8317e62e92fc4b11f) of Vapourmist 5.1.0. The mod changed the names of the
  variables in 5.1.0: with an older Vapourmist this pack draws no fog. The numbers that
  `tew_dust.fx` has as variables, and that the mod does not set, are constants in the `.wgsl`.

## Fixes that the mods do not have

- `Morrowind Graphics Guide Shaders - wgpu shaders/shaders/XEshaders/Bloom Soft Sky.wgsl` and
  `STEP Shaders Compilation - wgpu shaders/shaders/XEshaders/alternatebloom.wgsl`: in
  `blur_hor_3` the four outer taps step by the width of a pixel. The mods' `Bloom Soft Sky.fx`
  (md5 e9b8120b91b4b83412fdb359443e6f6d) and `alternatebloom.fx` (md5
  3d5b58e5eafd043623a83f7f14b78716), in Outlander, step by its height (`rcpres.y`, lines 184 to
  188), so on a wide screen their horizontal blur reaches further than their vertical blur.
  Upstream MGE XE fixed the same lines in its stock `Bloom Soft.fx` (24ad6386); the owner chose
  the fix for both ports too (W721).

## The exported packs

Until W609 step 5 the renderer had ports built in, which it found by the code key of the mod's
`.fx`. The test `export_packs` of `post_export.rs` wrote such a port as a pack file: the port as
the renderer ran it for the mod's real `.fx` (the `//!` header, then the WGSL with the file's
numbers in the lines that end with `// file`; some of these numbers are settings now, see above),
and the tests of that module checked each file
against its port. Step 5 removed the ports, the export and its tests: the pack files are the
shaders now. The wgpu renderer reads only `<name>.wgsl`, so a number changed in the `.fx` does
not reach the wgpu picture: change it in the Parameters window, or in the `.wgsl`.

The `.fx` copies that each exported pack was made from. All copies of a pack gave the same port.

- `Ashfall - wgpu shaders/shaders/XEshaders/ashfall.wgsl`: `ashfall.fx` of
  `mods/Ashfall - A Camping Survival and Needs Mod`, md5 a4719efd5ca35fd57fc90a379ab9926e in
  Morrowind Refreshed, Morrowind100, Morrowind75 - Poison Song, Morrowind75, Morrowind75testing,
  Outlander and Outlander-test; md5 318790efad83358df2940cfa5d287469 in Morrowind Refreshed
  (260602).
- `Watch the Skies - wgpu shaders/shaders/XEshaders/Sunshafts.wgsl`, the port "Sunshafts of
  Watch the Skies": `Sunshafts.fx`, md5 e9784b6a494fba25f6c4476b8328a24d, of
  `mods/Watch the Skies` in Outlander and Outlander-test and of
  `mods/Watch the Skies - Dynamic Weather and Sky Effects` in Morrowind Refreshed (260602). The
  older Watch the Skies of Morrowind Refreshed (md5 a0265743472e0aa94336b530a830c9d0) is
  another shader, with a pack of its own (above). `Sunshafts.wgsl` has the name of a stock shader,
  so the gate's game folder does not take it (D640 piece 2, addendum 2): a change of this file
  is not under the gate, and replays check it.
- `Joy of Painting - wgpu shaders/shaders/XEshaders/jop_*.wgsl`, 23 files: the `jop_*.fx` of
  `mods/Joy of Painting` in Morrowind Refreshed, Morrowind Refreshed (260602), Morrowind75 -
  Poison Song, Morrowind75testing, Outlander and Outlander-test (138 copies; each file has one
  md5 in all of them). The parts that the `.fx` files include (`jop_common.fx`, `jop_gaussian.fx`
  and the colour lookup) are written into each file that uses them. The older Joy of Painting of
  Morrowind100 and Morrowind75 is dropped (D654): its `jop_dof.fx` has `priorityAdjust = 67`, this
  pack's `jop_dof.wgsl` has 2, so with this pack `jop_dof` takes another place in the chain there.
- `Magicka Expanded - wgpu shaders/shaders/XEshaders/oj_me_fog_box.wgsl`: `oj_me_fog_box.fx`,
  md5 4d98da2b68af03585773483f5c92c53c, of `mods/Magicka Expanded` in all 8 installs.
- `Skoomaesthesia - wgpu shaders/shaders/XEshaders/skoomaesthesia.wgsl`: `skoomaesthesia.fx`,
  md5 0cf040ab916b7d50e613c4a98c9a2244, of `mods/Skoomaesthesia` in all 8 installs.
- `MM - Enhanced Invisibility - wgpu shaders/shaders/XEshaders/Invisibility.wgsl`:
  `Invisibility.fx`, md5 144556a6e16db5931ef74b597b4486a6, of `mods/MM - Enhanced Invisibility`
  in all installs but Morrowind75.
- `Heat Haze - wgpu shaders/shaders/XEshaders/heathaze.wgsl`: `heathaze.fx`, md5
  107c674f342c078c631c81eaf03023e4, of `mods/Heat Haze - A MGE XE Shader Mod` in Morrowind
  Refreshed, Morrowind Refreshed (260602), Outlander and Outlander-test, and of our
  `mods/Shader port tests` in Morrowind75testing.
- `Ultra Bloom - wgpu shaders/shaders/XEshaders/`, 2 files:
  - `Ultra Bloom.wgsl`: the port with its own numbers. No install has the `Ultra Bloom.fx` of the
    current version (the source of the port), so the file has no copy to take numbers from. The
    `Ultra Bloom.fx` of Morrowind100 is another version (md5 9685c45d1a98097cc6522601c6093555),
    dropped by the owner's D653: this pack is not for Morrowind100.
  - `XERO-lut.wgsl`: `XERO-lut.fx`, md5 726f9a2c9fead8de1a3eea9be3d0d4e8, of `mods/Ultra Bloom`
    in Morrowind100.
- `STEP Shaders Compilation - wgpu shaders/shaders/XEshaders/`, 6 files, from
  `mods/STEP Shaders Compilation` in Outlander and Outlander-test:
  - `Eye Adaptation (HDR).wgsl`, the port "Eye Adaptation (HDR) of STEP": md5
    b5d03bec06e7d3ad756130468c77183c;
  - `gammavtdt.wgsl`: md5 f0fe6580bfe5fb0f490a3b71c371b85d;
  - `SSAO HQ.wgsl`, the port "SSAO HQ of STEP": md5 538190720e77be4cfbef2f6f03dd00d3;
  - `Sunshafts.wgsl`, the port "Sunshafts of STEP": md5 31bbf78034d43613d6728d9d3a4309fb;
  - `alternatebloom.wgsl`, the port "Bloom Soft without the depth pass": md5
    3d5b58e5eafd043623a83f7f14b78716, also in our `mods/Shader port tests` in Morrowind75testing;
  - `ColorMood.wgsl`: md5 e19e7adafcb743c1a091be6293b9a6e5, also in our `mods/Shader port tests`
    in Morrowind75testing.

  `Eye Adaptation (HDR)` and `Sunshafts` have the names of stock shaders (`SSAO HQ` had one until 2026-12-28), so the gate's
  game folder does not take them (D640 piece 2, addendum 2): a change of these files is not under
  the gate, and replays check it.
- `Morrowind Graphics Guide Shaders - wgpu shaders/shaders/XEshaders/`, 5 files, from
  `mods/Morrowind Graphics Guide Shaders` in Outlander and Outlander-test, the game folder of
  Outlander (`Stock Game Folder/Data Files`) and our `mods/Shader port tests` in
  Morrowind75testing, one md5 for each file:
  - `Bloom Soft Sky.wgsl`, the port "Bloom Soft": md5 e9b8120b91b4b83412fdb359443e6f6d;
  - `deband_fogaware.wgsl`: md5 5b914e2f5b4bfa3ba3daa8dc31a43a25;
  - `film.wgsl`: md5 c76214bec9b9ec38fa80d217020678ad;
  - `MGG darker interiors.wgsl`: md5 a7876199c71dcc9a5210dee3fad7e77b;
  - `MGG SSAO.wgsl`: md5 0f90eb91deabf2e703db4a32c4f1d4f2.

  The mod's `Bloom Fine.fx` and `Depth of Field.fx` are stock shaders of MGE XE. Our own
  `Depth of Field.wgsl` ports the second. `Bloom.wgsl` took the place of the first on 2026-12-28.
- `Outlander Configuration - wgpu shaders/shaders/XEshaders/`, 3 files, from
  `mods/Outlander Configuration` in Outlander and Outlander-test and the game folder of Outlander:
  - `Cinematic Bokeh DoF.wgsl`: md5 80f933316ba8a644933ee612b0bc0211;
  - `Lens Effects.wgsl`: md5 3f91ae394d1c154ce1fc9f75a86c7cab, also in our
    `mods/Shader port tests` in Morrowind75testing;
  - `Special Process.wgsl`: md5 4686414c63cd611dbf44ebd310a65e20, also in our
    `mods/Shader port tests` in Morrowind75testing.
- `Kogoruhn Expanded - wgpu shaders/shaders/XEshaders/Disorient.wgsl`: `Disorient.fx`, md5
  ec6e7c421b12365fd1f157fd5b076aa6, of `mods/Kogoruhn Expanded` in Outlander and
  Outlander-test and of our `mods/Shader port tests` in Morrowind75testing.
- `Inspect It - wgpu shaders/shaders/XEshaders/InspectIt/Bokeh.wgsl`: `InspectIt/Bokeh.fx`, md5
  706d003ffb27afbcd126826c0b34724b, of `mods/Inspect It` in Outlander and Outlander-test and of
  our `mods/Shader port tests` in Morrowind75testing.
- `Modern Lockpicking (MWSE) - wgpu shaders/shaders/XEshaders/modern-lockpicking/Bokeh.wgsl`:
  `modern-lockpicking/Bokeh.fx` of `mods/Modern Lockpicking (MWSE)` in Morrowind Refreshed
  (260602). It is the file of Inspect It (the same md5), loaded by another name, so the pack file
  is the same as Inspect It's. Without this pack the shader does not run on wgpu.
