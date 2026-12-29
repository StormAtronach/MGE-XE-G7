//! The core mods of the wgpu renderer (the owner's D226, "wgsl hook files"): a file
//! `Data Files/shaders/core-mods/XE Mod <name>.wgsl` replaces named functions (the hooks) of
//! the renderer's shaders, as `XE Mod <name>.fx` replaces the core file of that name on
//! Direct3D 9. The design: `moreFPS/docs/Numidium Project/designs/core-mod-hooks-2026-11-10.md`.
//!
//! The files are read when the helper starts, and again at each `mge.reloadDistantLand()`. A
//! file starts with the line `//! interface: mge-xe-core 2`. It holds only hook functions with
//! their exact signatures, and helpers, constants and structs of its own whose names start
//! with `mod_`: no binding, no entry point, no variable outside a function. A hook may call
//! the library of its file: the functions that every home of the hook (each shader that calls
//! it) gives in the same form. So one hook text joins every home, and the renderer can change
//! all that is outside the hooks.
//!
//! A file that breaks a rule, or that makes one of its homes fail the device's check, is
//! dropped alone: its hooks take the built-ins, and the log names the file and the reason.
//! `XE Mod Shadow` and `XE Mod Shadow Data` are dropped together, so that the code of one mod
//! never runs with the values of another. With `MGE_XE_CORE_MODS=0` no file is read: the
//! replays of the baseline gate set it, so the accepted pictures do not depend on what is
//! installed.
//!
//! The hooks of interface 2 in this module. A file of interface 1 (`mge-xe-core 1`) still
//! loads, except a Shadow file: the hook `shadow_esm` of interface 1 belonged to the
//! exponential shadow map, and interface 2 has a depth map with a comparison sampler in its
//! place (W874). Such a Shadow file is dropped with its Shadow Data file, and the log gives the
//! reason.
//!
//! - `XE Mod Shadow`: `fn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32` (the
//!   shadow amount, 0 lit to 1 in shadow, of a receiver at the depth `depth` at `uv` of the
//!   cascade). Its homes: the draws of the game (the world shader), the grass, the surfaces of
//!   the water volumes. Each home also gets the shadow of the cascades (`cascades` of `XE Mod
//!   Shadow.wgsl`, not a hook): it chooses the cascade of a pixel, moves the point by the normal
//!   offset and the depth by the receiver bias, and calls `shadow_filter`. The built-in is the
//!   tent of 5 x 5 texels from 9 bilinear compares (3 x 3 from 4 with the kernel 3). The library:
//!   `shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32` (one bilinear compare of
//!   the map: 1 where `depth` is at or before the map's depth, that is lit, and 0 behind it;
//!   cascade 0 to 3, `uv` 0 to 1 over the cascade, the depth 0 at the sun side to 1),
//!   `shadow_texel() -> f32` (1 over the resolution of a cascade), `shadow_kernel() -> f32` (5
//!   or 3 the tent of that width, 1 one compare: the tunable `shadow.kernel`), `shadow_normal_offset() -> f32` (in
//!   texels), `shadow_receiver_bias() -> f32` (in the unit of 16384 world units),
//!   `shadow_texel_size(cascade: u32) -> f32` (a texel of the cascade in world units),
//!   `shadow_depth_range(cascade: u32) -> f32` (the cascade's depth range / 16384),
//!   `shadow_slice_end(cascade: u32) -> f32` (the far end of the cascade's slice along the view
//!   axis), `shadow_band() -> f32` (the last part of a slice where it blends with the next
//!   cascade: the tunable `shadow.blend`), `shadow_place(cascade: u32, p: vec4f) -> vec3f` (the home's point `p` in the
//!   cascade: x and y -1 to 1, the depth 0 to 1) and `shadow_history(p: vec4f, own: f32) -> f32`
//!   (the temporal history of the shadow at the home's point `p`, within the clamp of `own`,
//!   the point's own shadow of the frame: `shadow_temporal.rs`; `own` in a home without a
//!   history, the water volumes). The part `cascades` gives `shadow_of_cascades_temporal`, which
//!   the draws of the game and the grass call.
//! - `XE Mod Shadow Data`: no code, the line `//! values: shade = 0.4, shade_color = 1.0 0.97
//!   0.81` (each key may be left out). A value out of its range drops the file and the Shadow
//!   file with it: `shade` 0.01 or more, each number of `shade_color` 0 to 1. The keys `esm_c`
//!   (above 0, at most 88) and `esm_bias` of interface 1 are still read and checked, and not
//!   used: the log says so.
//! - `XE Mod Water`: `fn water_vertex(start: vec3f) -> WaterVertex` (`WaterVS`), `fn
//!   water_normal(texcoords: vec4f, distance: f32, world_xy: vec2f) -> vec3f`
//!   (`getFinalWaterNormal`), `fn water_color(p: WaterPixel) -> vec4f` (`WaterPS`) and `fn
//!   underwater_color(p: WaterPixel) -> vec4f` (`UnderwaterPS`), with the structs of
//!   [`WATER_INTERFACE`]. Their home: the plane of the water. The standard look of the water
//!   volumes is an optional home of `water_normal` ([`PoolHooks`]), with the drift, the speed and
//!   the size of the look; the dry spaces keep the built-ins. The library is [`WATER_LIBRARY`]. Only the built-in `water_color` and
//!   `underwater_color` show the terms of the debug view `water`.
//! - `XE Mod Sky`: `fn clouds_color(p: CloudPixel) -> vec4f` (`CloudsPS`): the colour and the
//!   alpha of a pixel of the clouds, final (no light, no tone curve, no fog after it; the draw's
//!   alpha test still acts on it). Its home: the world shader, for the cloud draws where the sky
//!   of MGE XE is drawn (distant land with the scattering, in a place like an exterior), as
//!   Direct3D 9 runs `CloudsPS` there. Only a file that defines it changes the clouds: there is
//!   no built-in in that path. The struct and the texture read are [`SKY_INTERFACE`], the
//!   library [`SKY_LIBRARY`]. `sky_color` (`SkyPS`) is not a hook yet: no installed mod changes
//!   it.
//! - `XE Mod Particles`: `fn particle_color(p: ParticlePixel) -> vec4f`: the colour and the
//!   alpha of a pixel of a particle after the draw's texture stages. The fog, the light, the
//!   tone curve, the alpha test and the draw's blend, depth and stencil state stay the
//!   renderer's, after the hook. Its home: the world shader, for each draw of a particle system
//!   of the game, in every scene and into every target. Direct3D 9 has no core file for it: the
//!   hook is new. The struct and the texture read are [`PARTICLE_INTERFACE`], the library
//!   [`PARTICLE_LIBRARY`]. The built-in returns `p.color`.
//! - `XE Mod Grass`: `fn grass_sink(world: vec3f, eye: vec3f, range: f32) -> f32` (how far a
//!   vertex sinks into the ground: `world` its place before the wind moves it, `eye` the place
//!   of the eye, `range` the end of the grass), `fn grass_sway(moved: vec2f, red: f32) -> vec2f`
//!   (the move of a vertex by the wind and the player, with the red of its vertex colour) and
//!   `fn grass_light(facing: f32, normal_light: f32, red: f32) -> f32` (the sun light of a
//!   blade: `facing` for the side that the camera sees, `normal_light` for the vertex normal).
//!   Their home: the grass only. The library is [`GRASS_LIBRARY`]. The built-ins give MGE XE's
//!   grass: no sink, the move unchanged, and the light of the side that the camera sees with
//!   0.3 of it on the back. The looks of Remiros' Groundcover are the pack
//!   `ports/Remiros Groundcover - wgpu shaders`.
//! - `XE Mod Caustics`: `fn caustics_factor(p: CausticsPixel) -> vec3f` (the factor for each
//!   channel that multiplies the picture at a pixel near or under the sea) and `fn
//!   caustics_reach() -> f32` (how far above the level of the sea the pass covers, in units of
//!   the world). Their home: the pass of the sea caustics (`caustics.rs`), at the end of the
//!   world scene and before the surfaces of the water: the plane of the sea then shows the
//!   changed picture through its refraction. The standard look of the water volumes is an
//!   optional home of `caustics_factor` ([`PoolHooks`]). The struct is [`CAUSTICS_INTERFACE`], the library [`CAUSTICS_LIBRARY`]. The
//!   built-ins give the caustics of the renderer: the factor `1 + p.caustics` and a reach of 0.
//!   With a file, the pass also runs when `distant_land.water.caustics_intensity` is 0. A factor
//!   is at most `2^n` with `n` the draws of the pass (1 draw, so 2, at an intensity of 1 or less).
//! - `XE Mod Lighting`: `fn point_light_falloff(terms: vec3f, distance: f32, end_inverse: f32) ->
//!   f32` (how strong a point or spot light is at a distance, without its cone), `fn
//!   material_color(p: MaterialPixel) -> vec4f` (the colour of a lit pixel, or of a vertex of a
//!   draw with no lights, before the texture stages) and `fn sun_shadow_color(color: vec3f,
//!   shadow: f32, tint: vec3f) -> vec3f` (the colour of a surface with the sun's shadow on it).
//!   The falloff is that of the draws of the game, the distant land, the distant statics and the
//!   lamps on the water volumes, so a light is the same near and far; the haze of the lamps keeps
//!   the built-in (D498). The material is that of the draws without PBR maps, the shadow that of
//!   the same draws and of the grass. The struct is [`LIGHTING_INTERFACE`], the library
//!   [`LIGHTING_LIBRARY`]. The built-ins are parts of `XE Mod World.wgsl`. The renderer takes
//!   `p.alpha` for the alpha of `material_color` before the light runs; a file that gives another
//!   alpha has the line `//! changes_alpha: material_color`.
//!
//! A hook may call the other hooks of its file, also those that the file leaves to the
//! built-ins. A hook that never ends stops the GPU: the renderer does not limit a hook.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mge_config::shader_header::{self, Form, Layout};
use nirender_wgpu::wgpu;
use nirender_wgpu::wgpu::naga;

use super::core_files::{SHADOW, SKY, WORLD};
use super::shadow;

/// The interface that the first line of a file names.
pub(crate) const INTERFACE: &str = "mge-xe-core 2";

/// The interface before [`INTERFACE`]: its files load, except a Shadow file
/// ([`SHADOW_INTERFACE_1_DROPPED`]).
pub(crate) const INTERFACE_1: &str = "mge-xe-core 1";

/// The `//!` lines of a file of hooks: the interface only.
const HOOK_FORM: Form = Form {
    interfaces: &[INTERFACE, INTERFACE_1],
    keys: &[],
    layout: Layout::Spaced,
};

/// The key of a lighting file whose `material_color` gives another alpha than `p.alpha`:
/// `//! changes_alpha: material_color`. Without the line, the alpha test and the depth pass of the
/// world take the alpha of the material before the light.
const CHANGES_ALPHA: &str = "changes_alpha";

/// The `//!` lines of a file of hooks that has the hook `material_color`.
const LIGHTING_FORM: Form = Form {
    keys: &[CHANGES_ALPHA],
    ..HOOK_FORM
};

/// What [`CHANGES_ALPHA`] adds to the hooks, for the world shader (`extension_shade_alpha`).
pub(crate) const SHADE_CHANGES_ALPHA: &str = "const MGE_XE_SHADE_KEEPS_ALPHA: bool = false;\n";

/// The `//!` lines of `XE Mod Shadow Data.wgsl`.
const DATA_FORM: Form = Form {
    keys: &["values"],
    ..HOOK_FORM
};

/// The folder of the files, under `Data Files`.
const FOLDER: &str = "shaders/core-mods";

/// The core files of the Direct3D 9 path that a mod can replace with an `.fx`, and that the
/// wgpu renderer reads here as a `.wgsl`: such an `.fx` without its `.wgsl` is named in the log.
const DIRECT3D9_CORE_MOD_FILES: [&str; 6] = ["Shadow", "Shadow Data", "Water", "Caustics", "Grass", "Sky"];

/// The core files of the Direct3D 9 path that a mod can replace with an `.fx`, and that the
/// wgpu renderer draws with a core file of `shaders/core` (`core_files.rs`), not a core mod:
/// an `.fx` or a `.wgsl` of such a name is named in the log with that core file.
const DIRECT3D9_CORE_FILE_FILES: [&str; 4] = ["Water Standard", "Water Volume", "Landscape", "Statics"];

/// A function of the renderer that a core mod may replace: its name, the types of its
/// arguments and of its result as naga writes them, and its built-in WGSL.
struct Hook {
    name: &'static str,
    arguments: &'static [&'static str],
    result: &'static str,
    built_in: fn() -> &'static str,
}

const SHADOW_HOOKS: [Hook; 1] = [Hook {
    name: "shadow_filter",
    arguments: &["u32", "vec2<f32>", "f32"],
    result: "f32",
    built_in: shadow_filter,
}];

/// The reason in the log for a Shadow file of [`INTERFACE_1`].
const SHADOW_INTERFACE_1_DROPPED: &str = "it is of interface mge-xe-core 1, whose hooks belonged to the exponential shadow map: interface mge-xe-core 2 has the depth map and the hook `shadow_filter`";

/// The shadow of the cascades that joins each home after the shadow hooks (not a hook).
fn cascades() -> &'static str {
    SHADOW.part("cascades")
}

/// The text of the shadow for the homes: the hooks (the built-ins of those that `defined` lacks,
/// then `text`), and the shadow of the cascades.
fn shadow_text(defined: &[&str], text: &str) -> String {
    let mut joined = hook_text(&SHADOW_HOOKS, defined, text);
    joined.push_str(cascades());
    joined
}

/// The built-in `shadow_filter`: the tent of 5 x 5 or 3 x 3 texels.
fn shadow_filter() -> &'static str {
    SHADOW.part("shadow_filter")
}

/// The library of the shadow hooks as declarations, for the check of a file alone. Each home
/// has its own bodies.
pub(crate) const SHADOW_LIBRARY: &str = "
fn shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32 { return 1.0; }
fn shadow_texel() -> f32 { return 0.0; }
fn shadow_kernel() -> f32 { return 3.0; }
fn shadow_normal_offset() -> f32 { return 0.0; }
fn shadow_receiver_bias() -> f32 { return 0.0; }
fn shadow_texel_size(cascade: u32) -> f32 { return 0.0; }
fn shadow_depth_range(cascade: u32) -> f32 { return 1.0; }
fn shadow_slice_end(cascade: u32) -> f32 { return 0.0; }
fn shadow_band() -> f32 { return 0.1; }
fn shadow_place(cascade: u32, p: vec4f) -> vec3f { return vec3f(0.0); }
fn shadow_history(p: vec4f, own: f32) -> f32 { return own; }
";

/// The names of the functions of [`SHADOW_LIBRARY`].
const SHADOW_LIBRARY_NAMES: [&str; 11] = [
    "shadow_map_compare",
    "shadow_texel",
    "shadow_kernel",
    "shadow_normal_offset",
    "shadow_receiver_bias",
    "shadow_texel_size",
    "shadow_depth_range",
    "shadow_slice_end",
    "shadow_band",
    "shadow_place",
    "shadow_history",
];

const WATER_HOOKS: [Hook; 4] = [
    Hook {
        name: "water_vertex",
        arguments: &["vec3<f32>"],
        result: "WaterVertex",
        built_in: super::water::water_vertex,
    },
    Hook {
        name: "water_normal",
        arguments: &["vec4<f32>", "f32", "vec2<f32>"],
        result: "vec3<f32>",
        built_in: super::water::water_normal,
    },
    Hook {
        name: "water_color",
        arguments: &["WaterPixel"],
        result: "vec4<f32>",
        built_in: super::water::water_color,
    },
    Hook {
        name: "underwater_color",
        arguments: &["WaterPixel"],
        result: "vec4<f32>",
        built_in: super::water::underwater_color,
    },
];

/// The structs of the water hooks, part of the interface: they join the plane's shader.
pub(crate) const WATER_INTERFACE: &str = "
// A vertex of the plane of the water from `water_vertex`: its place in the world, the two wave
// coordinates (far in xy, close in zw), and how far under that place the reflection is read
// (with the dynamic waves, the point that is not above the plane).
struct WaterVertex {
    world: vec3f,
    texcoords: vec4f,
    lowered: f32,
}

// The pixel of the plane of the water for the hooks of `XE Mod Water`: its place in the
// picture (0 to 1) and its view depth (the clip w); the two wave coordinates (far in xy, close
// in zw); its place in the world; the direction from the eye to it (length 1) and its
// distance; where the reflection is read (with the dynamic waves, the point that is not above
// the plane).
struct WaterPixel {
    uv: vec2f,
    clip_w: f32,
    texcoords: vec4f,
    world: vec3f,
    eye_vec: vec3f,
    distance: f32,
    reflect_uv: vec2f,
    reflect_w: f32,
}
";

/// The library of the water hooks as declarations, for the check of a file alone. The plane's
/// shader has the bodies (`water.rs`, `shading.rs`):
///
/// - `reflection_at(uv, w, stretch)`: the reflection at a place of the picture, at the view
///   depth `w`, with the blur that is sharp at the waterline (`stretch` 1 or more makes it
///   taller);
/// - `fog_water(direction, distance)`: the fog over the water, rgb the colour it adds and a
///   what is left of the colour of the thing;
/// - `sun_glint(eye, normal, fog_a)`: the light of the sun that the water mirrors to the eye;
/// - `deep_color(fog, tint)`: the colour of deep water with the fog over it (`tint` black for
///   the usual colour);
/// - `transmission(tint, depth)`: what is left of light through this much water of a colour;
/// - `sky_color(direction)`: the colour of the sky in a direction;
/// - `picture_at(uv)`: the picture behind the water (the refraction texture of Direct3D 9);
/// - `ground_distance_at(uv)`: the view depth of the nearest thing at a place of the picture,
///   the distant land too;
/// - `wave_at(coords)`: the volume of the waves (x and y the place, z the time);
/// - `ripples_on(normal, close, world_xy)`: `normal` with the ripples of the rain (at the close
///   wave coordinates) and of the player (at the place) added; unchanged without the dynamic
///   waves;
/// - the values of the frame, each the variable of Direct3D 9 that it stands for: the time
///   (`time`), the direction to the sun (`sunPos`), its visibility (`sunVis`), its colour
///   (`sunCol`: without the sunlight factor), the wind (`windVec`), the sky colour (`skyCol`),
///   the far fog colour (`fogColFar`), the place of the eye (`eyePos`), the ambient light
///   (`sunAmb`: the sun's ambient and the scene's together), 1 over the size of the picture
///   (`rcpRes`), and the height of the dynamic waves (`waveHeight`, 0 without them). The sun
///   colour and the ambient light are the game's. A value that the built-in derives from
///   these (the sunlight factor, the wind factor) is not in the library.
/// - `water_is_interior()`: true in a plain interior, false in an exterior and in an interior
///   that behaves like one. A mod tells an interior by this fact, not by `sunCol > 0.003`;
///   the raw `water_sun_color()` stays for a faithful port.
/// - for `water_vertex` too: `wave_level_at(coords)`, the volume of the waves read with no
///   derivatives (`tex3Dlod`); `water_level()`, the level of the water (`waterLevel`);
///   `water_near_fog(distance)`, the linear fog of the game (`fogMWScalar`); and
///   `water_dynamic_waves()`, true with the dynamic waves (`DYNAMIC_RIPPLES`).
///
/// Pixel only: `reflection_at`, `picture_at`, `ground_distance_at`, `wave_at` and
/// `ripples_on` read what the vertices of the plane do not have (the textures of the pixel, or
/// a read with the derivatives of the pixel). A `water_vertex` that calls one of them fails the
/// check of the plane (`water.rs`, `plane_check`).
pub(crate) const WATER_LIBRARY: &str = "
fn reflection_at(uv: vec2f, w: f32, stretch: f32) -> vec3f { return vec3f(0.0); }
fn fog_water(direction: vec3f, distance: f32) -> vec4f { return vec4f(0.0); }
fn sun_glint(eye_vec: vec3f, normal: vec3f, fog_a: f32) -> vec3f { return vec3f(0.0); }
fn deep_color(fog: vec4f, tint: vec3f) -> vec3f { return vec3f(0.0); }
fn transmission(tint: vec3f, depth: f32) -> vec3f { return vec3f(0.0); }
fn sky_color(direction: vec3f) -> vec3f { return vec3f(0.0); }
fn picture_at(uv: vec2f) -> vec3f { return vec3f(0.0); }
fn ground_distance_at(uv: vec2f) -> f32 { return 0.0; }
fn wave_at(coords: vec3f) -> vec4f { return vec4f(0.0); }
fn ripples_on(normal: vec2f, close: vec2f, world_xy: vec2f) -> vec2f { return vec2f(0.0); }
fn water_time() -> f32 { return 0.0; }
fn water_sun_direction() -> vec3f { return vec3f(0.0); }
fn water_sun_visibility() -> f32 { return 0.0; }
fn water_sun_color() -> vec3f { return vec3f(0.0); }
fn water_wind() -> vec2f { return vec2f(0.0); }
fn water_sky_color() -> vec3f { return vec3f(0.0); }
fn water_fog_color() -> vec3f { return vec3f(0.0); }
fn water_eye() -> vec3f { return vec3f(0.0); }
fn water_ambient_color() -> vec3f { return vec3f(0.0); }
fn water_texel() -> vec2f { return vec2f(0.0); }
fn water_wave_height() -> f32 { return 0.0; }
fn water_is_interior() -> bool { return false; }
fn wave_level_at(coords: vec3f) -> vec4f { return vec4f(0.0); }
fn water_level() -> f32 { return 0.0; }
fn water_near_fog(distance: f32) -> f32 { return 0.0; }
fn water_dynamic_waves() -> bool { return false; }
";

/// The names of [`WATER_LIBRARY`] and of the structs of [`WATER_INTERFACE`].
const WATER_LIBRARY_NAMES: [&str; 28] = [
    "reflection_at",
    "fog_water",
    "sun_glint",
    "deep_color",
    "transmission",
    "sky_color",
    "picture_at",
    "ground_distance_at",
    "wave_at",
    "ripples_on",
    "water_time",
    "water_sun_direction",
    "water_sun_visibility",
    "water_sun_color",
    "water_wind",
    "water_sky_color",
    "water_fog_color",
    "water_eye",
    "water_ambient_color",
    "water_texel",
    "water_wave_height",
    "water_is_interior",
    "wave_level_at",
    "water_level",
    "water_near_fog",
    "water_dynamic_waves",
    "WaterPixel",
    "WaterVertex",
];

const SKY_HOOKS: [Hook; 1] = [Hook {
    name: "clouds_color",
    arguments: &["CloudPixel"],
    result: "vec4<f32>",
    built_in: clouds_color,
}];

/// The built-in `clouds_color` (`CloudsPS` of `XE Mod Sky.fx`): the colour of the vertex times
/// the clouds' texture. `cloud_texture` reads the largest level, and `CloudsPS` a smaller level
/// where the texture is made smaller on the screen: the two are equal only where it is not.
fn clouds_color() -> &'static str {
    SKY.part("clouds_color")
}

/// The clouds hook with its built-in only: the world shader of a sky file that gives no
/// function, for the check of an edited core file.
pub(crate) fn built_in_sky_hooks() -> String {
    hook_text(&SKY_HOOKS, &[], "")
}

/// The struct of the clouds hook and the texture read, part of the interface, as declarations
/// for the check of a file alone. The world shader of `nirender_wgpu` defines both (a test
/// compares them): `CloudPixel` has the coordinate of the clouds' texture (`IN.texcoords`), the
/// colour of the vertex (`IN.color`), the direction from the eye, length 1, in the space of the
/// world (`normalize(IN.skypos)`), and the screen pixel; `cloud_texture(uv)` reads the clouds'
/// texture with its sampler at level 0 (`tex2Dlod(sampBaseTex, ...)`), also in a branch.
pub(crate) const SKY_INTERFACE: &str = "
struct CloudPixel {
    texcoords: vec2f,
    color: vec4f,
    direction: vec3f,
    pixel: vec2f,
}
fn cloud_texture(uv: vec2f) -> vec4f { return vec4f(0.0); }
";

/// The library of the clouds hook as declarations, for the check of a file alone. The world
/// shader has the bodies (`SKY_LIBRARY_BODIES` of the renderer):
///
/// - `sky_fog_color(direction)`: the colour of the fog of the sky in a direction from the eye
///   (`fogColourSky` of `XE Common.fx`), as the sky dome has it;
/// - the values of the frame, each the variable of Direct3D 9 that it stands for: the time
///   (`time`), the sun colour (`sunCol`), the ambient light (`sunAmb`: the sun's ambient and
///   the scene's together), the direction to the sun (`sunPos`), its visibility (`sunVis`), the
///   sky colour (`skyCol`) and the far fog colour (`fogColFar`). The sun colour and the ambient
///   light are the game's, as for the water.
pub(crate) const SKY_LIBRARY: &str = "
fn sky_fog_color(direction: vec3f) -> vec4f { return vec4f(0.0); }
fn sky_time() -> f32 { return 0.0; }
fn sky_sun_color() -> vec3f { return vec3f(0.0); }
fn sky_ambient_color() -> vec3f { return vec3f(0.0); }
fn sky_sun_position() -> vec3f { return vec3f(0.0); }
fn sky_sun_visibility() -> f32 { return 0.0; }
fn sky_color_value() -> vec3f { return vec3f(0.0); }
fn sky_fog_far_color() -> vec3f { return vec3f(0.0); }
";

/// The names of [`SKY_LIBRARY`] and of [`SKY_INTERFACE`].
const SKY_LIBRARY_NAMES: [&str; 10] = [
    "sky_fog_color",
    "sky_time",
    "sky_sun_color",
    "sky_ambient_color",
    "sky_sun_position",
    "sky_sun_visibility",
    "sky_color_value",
    "sky_fog_far_color",
    "cloud_texture",
    "CloudPixel",
];

const GRASS_HOOKS: [Hook; 3] = [
    Hook {
        name: "grass_sink",
        arguments: &["vec3<f32>", "vec3<f32>", "f32"],
        result: "f32",
        built_in: || GRASS_SINK,
    },
    Hook {
        name: "grass_sway",
        arguments: &["vec2<f32>", "f32"],
        result: "vec2<f32>",
        built_in: || GRASS_SWAY,
    },
    Hook {
        name: "grass_light",
        arguments: &["f32", "f32", "f32"],
        result: "f32",
        built_in: || GRASS_LIGHT,
    },
];

/// The built-in `grass_sink`: the grass does not sink.
const GRASS_SINK: &str = "
// How far a vertex of the grass sinks into the ground.
fn grass_sink(world: vec3f, eye: vec3f, range: f32) -> f32 {
    return 0.0;
}
";

/// The built-in `grass_sway`: the move of the wind and the player, unchanged.
const GRASS_SWAY: &str = "
// The move of a vertex of the grass by the wind and the player.
fn grass_sway(moved: vec2f, red: f32) -> vec2f {
    return moved;
}
";

/// The built-in `grass_light`: the light of the side that the camera sees, and 0.3 of it on the
/// back (the back-scatter of MGE XE).
const GRASS_LIGHT: &str = "
// The sun light of a blade of the grass.
fn grass_light(facing: f32, normal_light: f32, red: f32) -> f32 {
    var light = facing;
    if light < 0.0 {
        light *= -0.3;
    }
    return light;
}
";

/// The library of the grass hooks as declarations, for the check of a file alone. The grass
/// shader has the body: `bnoise(x)`, a smooth noise of one number, -1 to 1 (`bnoise` of Remiros'
/// shader).
pub(crate) const GRASS_LIBRARY: &str = "
fn bnoise(x: f32) -> f32 { return 0.0; }
";

/// The names of [`GRASS_LIBRARY`].
const GRASS_LIBRARY_NAMES: [&str; 1] = ["bnoise"];

const LIGHTING_HOOKS: [Hook; 3] = [
    Hook {
        name: "point_light_falloff",
        arguments: &["vec3<f32>", "f32", "f32"],
        result: "f32",
        built_in: || WORLD.part("point_light_falloff"),
    },
    Hook {
        name: "material_color",
        arguments: &["MaterialPixel"],
        result: "vec4<f32>",
        built_in: || WORLD.part("material_color"),
    },
    Hook {
        name: "sun_shadow_color",
        arguments: &["vec3<f32>", "f32", "vec3<f32>"],
        result: "vec3<f32>",
        built_in: || WORLD.part("sun_shadow_color"),
    },
];

/// The struct of the lighting hooks, part of the interface. The part `lights` of `XE Mod
/// World.wgsl` defines it for the homes (a test compares them): the diffuse and the ambient light
/// of the pixel, the colours of the material (the vertex colour is in the place that the draw
/// gives it), and the alpha.
pub(crate) const LIGHTING_INTERFACE: &str = "
struct MaterialPixel {
    diffuse_light: vec3f,
    ambient_light: vec3f,
    diffuse: vec3f,
    ambient: vec3f,
    emissive: vec3f,
    alpha: f32,
}
";

/// The library of the lighting hooks as declarations: the falloff of a light with its three
/// terms at a distance and its square, the fade at its end, and the limit of the light of a pixel.
pub(crate) const LIGHTING_LIBRARY: &str = "
fn light_falloff(terms: vec3f, distance: f32, distance2: f32) -> f32 { return 0.0; }
fn light_end_fade(distance: f32, end_inverse: f32) -> f32 { return 0.0; }
fn light_within_limit(light: vec3f) -> vec3f { return vec3f(0.0); }
";

/// The names of [`LIGHTING_LIBRARY`] and of [`LIGHTING_INTERFACE`].
const LIGHTING_LIBRARY_NAMES: [&str; 4] = ["light_falloff", "light_end_fade", "light_within_limit", "MaterialPixel"];

/// The library and the struct of the lighting hooks, which join every home after them.
fn light_functions() -> &'static str {
    WORLD.part("lights")
}

const PARTICLE_HOOKS: [Hook; 1] = [Hook {
    name: "particle_color",
    arguments: &["ParticlePixel"],
    result: "vec4<f32>",
    built_in: || PARTICLE_COLOR,
}];

/// The built-in `particle_color`: the colour of the texture stages, unchanged.
const PARTICLE_COLOR: &str = "
// The colour of a pixel of a particle after the texture stages.
fn particle_color(p: ParticlePixel) -> vec4f {
    return p.color;
}
";

/// The struct of the particle hook and the functions of the draw, part of the interface, as
/// declarations for the check of a file alone. The world shader of `nirender_wgpu` defines them
/// (a test compares them): `ParticlePixel` has the colour after the texture stages, the
/// particle's own colour and alpha from the game (its fade over its life is in it), the
/// coordinate of the first texture stage (0 to 1 across a particle's quad without a texture
/// transform), the screen pixel, and the depth along the view in units of the world;
/// `particle_texture(uv)` reads the draw's first texture with its sampler at the level of the
/// stage's own read, also in a branch; `particle_adds()` is true for a draw that adds to the
/// picture.
pub(crate) const PARTICLE_INTERFACE: &str = "
struct ParticlePixel {
    color: vec4f,
    vertex_color: vec4f,
    texcoords: vec2f,
    pixel: vec2f,
    distance: f32,
}
fn particle_texture(uv: vec2f) -> vec4f { return vec4f(0.0); }
fn particle_adds() -> bool { return false; }
";

/// The library of the particle hook as declarations, for the check of a file alone. The world
/// shader has the bodies (`PARTICLE_LIBRARY_BODIES` of the renderer): `particle_time()`, the
/// time of the simulation of the game in seconds, the same value as `sky_time()` (`time` of
/// Direct3D 9).
pub(crate) const PARTICLE_LIBRARY: &str = "
fn particle_time() -> f32 { return 0.0; }
";

/// The names of [`PARTICLE_LIBRARY`] and of [`PARTICLE_INTERFACE`].
const PARTICLE_LIBRARY_NAMES: [&str; 4] = ["particle_time", "particle_texture", "particle_adds", "ParticlePixel"];

const CAUSTICS_HOOKS: [Hook; 2] = [
    Hook {
        name: "caustics_factor",
        arguments: &["CausticsPixel"],
        result: "vec3<f32>",
        built_in: || CAUSTICS_FACTOR,
    },
    Hook {
        name: "caustics_reach",
        arguments: &[],
        result: "f32",
        built_in: || CAUSTICS_REACH,
    },
];

/// The built-in `caustics_factor`: the caustics of the renderer, the same in each channel.
const CAUSTICS_FACTOR: &str = "
// The factor that multiplies the picture at a pixel near or under the sea.
fn caustics_factor(p: CausticsPixel) -> vec3f {
    return vec3f(1.0 + p.caustics);
}
";

/// The built-in `caustics_reach`: the pass covers what is under the level of the sea only.
const CAUSTICS_REACH: &str = "
// How far above the level of the sea the pass of the caustics covers.
fn caustics_reach() -> f32 {
    return 0.0;
}
";

/// The struct of the caustics hooks, part of the interface. The pass of the sea caustics defines
/// it (a test compares them): `under` is the point of the pixel in the world less the level of
/// the sea, so its z is the height above the sea (at most `caustics_reach()`); `distance` its
/// depth along the view; `caustics` the term of the built-in caustics, with their fade in it;
/// `fade` that fade alone, 0 to 1, which ends the caustics with the view range of the game and
/// over the blend into the distant land.
pub(crate) const CAUSTICS_INTERFACE: &str = "
struct CausticsPixel {
    under: vec3f,
    distance: f32,
    caustics: f32,
    fade: f32,
}
";

/// The library of the caustics hooks as declarations, for the check of a file alone. The pass
/// has the bodies (`caustics.rs`): the time of the waves (`caustics_time`), the direction that
/// the light of the sun goes in (`caustics_sun_direction`), the visibility of the sun 0 to 1, the
/// strength of the built-in caustics, the place of the eye, the level of the sea, a read of
/// the wave texture of the water at level 0 (`caustics_wave`, with the coordinates of
/// `wave_at` of the water: x and y repeat, z is the time), the colour of the sun as the engine
/// gives it (`caustics_sun_color`), and the colour of the
/// water with its weight in that sun in this frame (`caustics_underwater_color`,
/// `caustics_underwater_weight`: Morrowind.ini `[Weather]` Underwater Color and Underwater
/// Color Weight; the weight is 0 when the engine does not mix the colour in, or with no sun).
/// Under water the engine's sun is `(1 - weight) * sun + weight * colour`.
pub(crate) const CAUSTICS_LIBRARY: &str = "
fn caustics_time() -> f32 { return 0.0; }
fn caustics_sun_direction() -> vec3f { return vec3f(0.0); }
fn caustics_sun_visibility() -> f32 { return 0.0; }
fn caustics_strength() -> f32 { return 0.0; }
fn caustics_eye() -> vec3f { return vec3f(0.0); }
fn caustics_level() -> f32 { return 0.0; }
fn caustics_wave(coords: vec3f) -> vec4f { return vec4f(0.0); }
fn caustics_sun_color() -> vec3f { return vec3f(0.0); }
fn caustics_underwater_color() -> vec3f { return vec3f(0.0); }
fn caustics_underwater_weight() -> f32 { return 0.0; }
";

/// The names of [`CAUSTICS_LIBRARY`] and of [`CAUSTICS_INTERFACE`].
const CAUSTICS_LIBRARY_NAMES: [&str; 11] = [
    "caustics_time",
    "caustics_sun_direction",
    "caustics_sun_visibility",
    "caustics_strength",
    "caustics_eye",
    "caustics_level",
    "caustics_wave",
    "caustics_sun_color",
    "caustics_underwater_color",
    "caustics_underwater_weight",
    "CausticsPixel",
];

/// The values of `XE Mod Shadow Data.fx` that a core mod may set: the shade of a shadow, and
/// the two numbers of the exponential shadow map of interface 1 (checked, and not used).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadowValues {
    pub shade: f32,
    pub shade_color: [f32; 3],
    pub esm_c: f32,
    pub esm_bias: f32,
}

impl Default for ShadowValues {
    fn default() -> ShadowValues {
        ShadowValues {
            shade: shadow::SHADE,
            shade_color: shadow::SHADE_COLOR,
            esm_c: shadow::ESM_C,
            esm_bias: shadow::ESM_BIAS,
        }
    }
}

impl ShadowValues {
    /// The shade vector of the shaders: `shadecolor`, and `shade` of `shadowSunEstimate`.
    pub fn shade(&self) -> [f32; 4] {
        let [r, g, b] = self.shade_color;
        [r, g, b, self.shade]
    }

    /// The values of a `values:` line, over the built-in ones.
    fn parse(line: &str) -> Result<ShadowValues, String> {
        let mut values = ShadowValues::default();
        for item in line.split(',').map(str::trim).filter(|item| !item.is_empty()) {
            let Some((key, numbers)) = item.split_once('=') else {
                return Err(format!("the value `{item}` has no `name = number`"));
            };
            let numbers: Vec<f32> = numbers
                .split_whitespace()
                .map(|word| {
                    word.parse::<f32>()
                        .ok()
                        .filter(|number| number.is_finite())
                        .ok_or_else(|| format!("`{word}` of the value {} is not a number", key.trim()))
                })
                .collect::<Result<_, _>>()?;
            let key = key.trim();
            let count = if key == "shade_color" { 3 } else { 1 };
            if numbers.len() != count {
                return Err(format!("the value {key} has {} numbers, not {count}", numbers.len()));
            }
            match key {
                "shade" => values.shade = numbers[0],
                "shade_color" => values.shade_color = [numbers[0], numbers[1], numbers[2]],
                "esm_c" => values.esm_c = numbers[0],
                "esm_bias" => values.esm_bias = numbers[0],
                other => {
                    return Err(format!(
                        "the value `{other}` is not known (shade, shade_color, esm_c, esm_bias)"
                    ));
                }
            }
        }
        // `shadowSunEstimate` divides by the shade plus the light, which is 0 at night: 0/0 at a
        // shade of 0.
        if values.shade < 0.01 {
            return Err(format!(
                "the value shade = {} is out of its range: 0.01 or more",
                values.shade
            ));
        }
        if values.shade_color.iter().any(|part| !(0.0..=1.0).contains(part)) {
            let [r, g, b] = values.shade_color;
            return Err(format!(
                "the value shade_color = {r} {g} {b} is out of its range: 0 to 1 in each number"
            ));
        }
        if !(values.esm_c > 0.0 && values.esm_c <= 88.0) {
            return Err(format!(
                "the value esm_c = {} is out of its range: above 0, at most 88",
                values.esm_c
            ));
        }
        Ok(values)
    }
}

/// A shader that calls the hooks of a file: its name for the log, and the device's check of
/// its whole source with a hook text in it.
#[derive(Clone, Copy)]
pub(crate) struct Home {
    pub name: &'static str,
    pub check: fn(&str) -> Result<(), String>,
}

/// The hooks of sea mods in the standard look of the water volumes: a pool then has the ripples
/// and the caustics of the sea. Each is the whole hook text of its unit ([`CoreMods::hooks`]), of
/// a file that defines the hook; [`None`] keeps the built-in. The water shaders of mods
/// (`shaders/water`) take neither.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PoolHooks {
    /// The text with the `water_normal` of `XE Mod Water.wgsl`.
    pub water: Option<String>,
    /// The text with the `caustics_factor` of `XE Mod Caustics.wgsl`.
    pub caustics: Option<String>,
}

impl PoolHooks {
    /// The units that can join a pool, each with its hook and what the pool keeps without it.
    const UNITS: [(ModFile, &'static str, &'static str); 2] = [
        (ModFile::Water, "water_normal", "the built-in ripples"),
        (ModFile::Caustics, "caustics_factor", "the built-in caustics"),
    ];

    fn slot(&mut self, file: ModFile) -> &mut Option<String> {
        match file {
            ModFile::Water => &mut self.water,
            ModFile::Caustics => &mut self.caustics,
            other => unreachable!("{} has no hook for the water volumes", other.label()),
        }
    }

    /// The units that are in the pool.
    fn files(&self) -> Vec<ModFile> {
        let water = self.water.is_some().then_some(ModFile::Water);
        let caustics = self.caustics.is_some().then_some(ModFile::Caustics);
        water.into_iter().chain(caustics).collect()
    }
}

/// The check of the standard look of the water volumes with the draw hooks and the hooks of sea
/// mods ([`Homes::with_pool`]).
pub(crate) type PoolCheck = fn(&str, &PoolHooks) -> Result<(), String>;

/// The core mods of the session: the hook text for the homes of each file, and the values.
pub(crate) struct CoreMods {
    /// The hook text of each unit, by [`ModFile`]: the hooks of its file and the built-ins of the
    /// others ([`built_in_hooks`]). An optional unit ([`Unit::optional`]: the clouds hook, the
    /// particle hook) has [`None`] without a file that defines its hook: the clouds then stay as
    /// the game draws them, and the particles keep the colour of their texture stages, with no
    /// call.
    hooks: [Option<String>; UNIT_COUNT],
    pool: PoolHooks,
    /// The device refused a pool with the hooks of the sea mods: the session has none in it.
    pool_refused: bool,
    shadow_values: ShadowValues,
    /// The water hooks of the plane for the debug view `water`: the built-in colour hooks with
    /// the file's other hooks ([`water_debug_hooks`]).
    water_debug_hooks: String,
    /// What the log says about the files, one line each.
    report: Vec<String>,
    /// The problems for the debug overlay: the files that a build marker drops.
    problems: Vec<String>,
    /// The texts of the files and the homes, for the hooks of the session without a file.
    texts: Texts,
    homes: Homes,
}

impl CoreMods {
    /// The built-in hooks only.
    pub fn built_in() -> CoreMods {
        CoreMods {
            hooks: ModFile::ALL.map(built_in_hooks),
            pool: PoolHooks::default(),
            pool_refused: false,
            shadow_values: ShadowValues::default(),
            water_debug_hooks: hook_text(&WATER_HOOKS, &[], ""),
            report: Vec::new(),
            problems: Vec::new(),
            texts: Texts::default(),
            homes: Homes::default(),
        }
    }

    /// The files under `Data Files` (`read` gives the bytes of a path there), each checked with
    /// its homes in `homes`; nothing with `MGE_XE_CORE_MODS=0`. A file that a build marker of
    /// `markers` names is not used. The report is printed.
    pub fn load(read: &dyn Fn(&str) -> Option<Vec<u8>>, homes: Homes, markers: &BuildMarkers) -> CoreMods {
        let mods = if off() {
            CoreMods {
                report: vec!["core mods: off (MGE_XE_CORE_MODS=0)".to_string()],
                ..CoreMods::built_in()
            }
        } else {
            CoreMods::read(read, homes, markers)
        };
        for line in &mods.report {
            println!("{line}");
        }
        mods
    }

    /// [`load`](Self::load) without the switch and the print.
    fn read(read: &dyn Fn(&str) -> Option<Vec<u8>>, homes: Homes, markers: &BuildMarkers) -> CoreMods {
        // A byte order mark, which an editor on Windows can put first, is not part of the text.
        let file = |name: &str, extension: &str| {
            read(&format!("{FOLDER}/XE Mod {name}.{extension}"))
                .map(|bytes| String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_string())
        };
        let mut report = Vec::new();
        for name in DIRECT3D9_CORE_MOD_FILES {
            if file(name, "wgsl").is_none() && file(name, "fx").is_some() {
                report.push(format!("core mod: XE Mod {name}.fx is for Direct3D 9; the wgpu renderer reads XE Mod {name}.wgsl, and there is none"));
            }
        }
        for name in DIRECT3D9_CORE_FILE_FILES {
            for extension in ["fx", "wgsl"] {
                if file(name, extension).is_some() {
                    report.push(format!("core mod: XE Mod {name}.{extension} is not read; on wgpu, the core file shaders/core/XE Mod {name}.wgsl draws this part"));
                }
            }
        }
        let mut texts = Texts {
            files: ModFile::ALL.map(|unit| file(unit.key(), "wgsl")),
            shadow_data: file("Shadow Data", "wgsl"),
        };
        let mut problems = Vec::new();
        for (dropped, home) in markers.left(&texts) {
            texts = texts.without(dropped);
            problems.push(format!(
                "core mod: {}: a start before ended in the build of the {home} with it; it is not used until it changes",
                dropped.label()
            ));
        }
        report.extend(problems.iter().cloned());
        let mut mods = CoreMods::of_texts(texts, homes);
        report.append(&mut mods.report);
        mods.report = report;
        mods.problems = problems;
        mods
    }

    /// The hooks of the files of `texts`, checked with `homes`.
    fn of_texts(texts: Texts, homes: Homes) -> CoreMods {
        let mut mods = CoreMods::built_in();
        let mut used = Vec::new();
        let mut for_pool = Vec::new();
        let (shadow_file, data_file) = (texts.hook_text(ModFile::Shadow), texts.shadow_data.as_deref());
        if shadow_file.is_some() || data_file.is_some() {
            match shadow_mod(shadow_file, data_file, homes.of(ModFile::Shadow)) {
                Ok(shadow) => {
                    mods.hooks[ModFile::Shadow as usize] = Some(shadow.hooks);
                    mods.shadow_values = shadow.values;
                    if shadow_file.is_some() {
                        used.push(format!(
                            "XE Mod Shadow.wgsl ({})",
                            if shadow.defined.is_empty() {
                                "no hook".to_string()
                            } else {
                                shadow.defined.join(", ")
                            }
                        ));
                    }
                    if let Some(values) = shadow.values_line {
                        let esm = values.split(',').any(|item| item.trim().starts_with("esm_"));
                        let unused = if esm { "; esm_c and esm_bias are not used" } else { "" };
                        used.push(format!("XE Mod Shadow Data.wgsl ({values}{unused})"));
                    }
                }
                Err((name, problem)) => {
                    let other = if name == "Shadow" { "Shadow Data" } else { "Shadow" };
                    let with = if shadow_file.is_some() && data_file.is_some() {
                        format!("; XE Mod {other}.wgsl is dropped with it")
                    } else {
                        String::new()
                    };
                    mods.report.push(format!(
                        "core mod: XE Mod {name}.wgsl: {problem}; the built-in shadow is used{with}"
                    ));
                }
            }
        }
        // The other units: one file of hooks each.
        for file in ModFile::ALL.into_iter().filter(|file| *file != ModFile::Shadow) {
            let unit = file.unit();
            let Some(text) = texts.hook_text(file) else {
                continue;
            };
            let library = format!("{}{}", unit.interface, unit.library);
            match hook_file(text, unit.hooks, &library, unit.library_names, (unit.tail)(), homes.of(file)) {
                Ok((_, defined)) if defined.is_empty() && !unit.no_hook_joins => {
                    used.push(format!("{} (no hook)", unit.file_name));
                }
                Ok((hooks, defined)) => {
                    if file == ModFile::Water {
                        // The debug text must pass the homes as the file's text does; else the
                        // view shows the built-in water.
                        let debug = water_debug_hooks(text, &defined);
                        if homes.of(file).iter().all(|home| (home.check)(&debug).is_ok()) {
                            mods.water_debug_hooks = debug;
                        }
                    }
                    mods.hooks[file as usize] = Some(hooks);
                    used.push(format!(
                        "{} ({})",
                        unit.file_name,
                        if defined.is_empty() {
                            "no hook".to_string()
                        } else {
                            defined.join(", ")
                        }
                    ));
                    if let Some(line) = unit.used_line {
                        mods.report.push(format!("core mod: {}: {line}", unit.file_name));
                    }
                    for_pool.push((file, defined.clone()));
                    if file == ModFile::Water && defined.iter().any(|hook| WATER_COLOUR_HOOKS.contains(hook)) {
                        mods.report.push("core mod: XE Mod Water.wgsl: the debug view water shows the terms of the built-in colour on the surface of the file".to_string());
                    }
                }
                Err(problem) => mods
                    .report
                    .push(format!("core mod: {}: {problem}; {}", unit.file_name, unit.fallback)),
            }
        }
        if let Some(check) = homes.pool {
            mods.join_pool(&for_pool, check);
        }
        mods.report.push(if used.is_empty() {
            format!("core mods: none used (Data Files/{FOLDER}, interface {INTERFACE})")
        } else {
            format!("core mods: {} (interface {INTERFACE})", used.join(", "))
        });
        mods.texts = texts;
        mods.homes = homes;
        mods
    }

    /// Puts the hooks of the sea mods that `check` takes into the water volumes: `files` are the
    /// units in use with the hooks that each defines. A pool is an optional home: a file that it
    /// does not take keeps its place in the sea. The second file is checked with the first, as two
    /// files can have a helper of the same name.
    fn join_pool(&mut self, files: &[(ModFile, Vec<&'static str>)], check: PoolCheck) {
        let draw = self.draw_hooks();
        for (file, hook, kept) in PoolHooks::UNITS {
            let Some((_, defined)) = files.iter().find(|(used, _)| *used == file) else {
                continue;
            };
            let name = file.file_name();
            self.report.push(if !defined.contains(&hook) {
                format!("core mod: {name}: the water volumes keep {kept}: the file has no {hook}")
            } else {
                let mut with = self.pool.clone();
                *with.slot(file) = Some(self.hooks(file).to_string());
                match check(&draw, &with) {
                    Ok(()) => {
                        self.pool = with;
                        format!("core mod: {name}: the standard look of the water volumes takes its {hook}")
                    }
                    Err(problem) => format!("core mod: {name}: the water volumes keep {kept}: {problem}"),
                }
            });
        }
    }

    /// The hooks of sea mods in the standard look of the water volumes.
    pub fn pool_hooks(&self) -> &PoolHooks {
        &self.pool
    }

    /// Takes the hooks of sea mods out of the water volumes; the sea keeps them.
    fn refuse_pool(&mut self) {
        self.pool = PoolHooks::default();
        self.pool_refused = true;
    }

    /// The hooks of the session without the file `dropped`: its hooks take the built-ins.
    fn without(&self, dropped: ModFile) -> CoreMods {
        let mut mods = CoreMods::of_texts(self.texts.without(dropped), self.homes.clone());
        mods.problems = self.problems.clone();
        if self.pool_refused {
            mods.refuse_pool();
        }
        mods
    }

    /// The hooks of `file` join a home: the session uses the file.
    pub fn uses(&self, file: ModFile) -> bool {
        self.hooks[file as usize] != built_in_hooks(file)
    }

    /// The names of the files whose hooks join a home, for the record of the start
    /// ([`record_last_start`](Self::record_last_start)).
    pub fn used_files(&self) -> Vec<&'static str> {
        ModFile::ALL
            .into_iter()
            .filter(|file| self.uses(*file))
            .map(ModFile::file_name)
            .collect()
    }

    /// Writes the files of this load into `mgeXE-last-start.toml` of the game folder `root`, which
    /// d3d8.dll wrote at the start: the line `core_mods = [...]` in place of an earlier one. The
    /// configurator shows it. Nothing is written when the file is not there. A game session only:
    /// a replay writes no file of the game.
    pub fn record_last_start(&self, root: &std::path::Path) {
        let path = root.join(LAST_START_FILE);
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let names: Vec<String> = self.used_files().iter().map(|name| format!("\"{name}\"")).collect();
        let text = record_core_mods(&String::from_utf8_lossy(&bytes), &names.join(", "));
        if let Err(error) = std::fs::write(&path, text) {
            println!("core mods: no record in {} ({error})", path.display());
        }
    }

    /// The hook text of `file` for its homes (empty for an optional unit without its hook): the
    /// shadow hooks join a home's source after its library; the water hooks of the plane after
    /// its library and [`WATER_INTERFACE`]; the clouds hook and the particle hook the world shader
    /// after [`SKY_INTERFACE`] or [`PARTICLE_INTERFACE`] and the library; the grass hooks the grass
    /// shader after the shadow hooks; the caustics hooks the pass of the sea caustics after
    /// [`CAUSTICS_INTERFACE`] and the library.
    pub fn hooks(&self, file: ModFile) -> &str {
        self.hooks[file as usize].as_deref().unwrap_or_default()
    }

    /// The hook text of [`DRAW_UNITS`], for the world shader, the grass and the water volumes.
    pub fn draw_hooks(&self) -> String {
        DRAW_UNITS.map(|file| self.hooks(file)).concat()
    }

    /// The hooks of the world shader: those of [`DRAW_UNITS`], and the clouds hook and the
    /// particle hook of the files in use.
    fn world_hooks(&self) -> WorldHooks {
        let optional = |file: ModFile| self.uses(file).then(|| self.hooks(file).to_string());
        WorldHooks {
            draw: self.draw_hooks(),
            sky: optional(ModFile::Sky),
            particles: optional(ModFile::Particles),
        }
    }

    /// The water hooks of the plane for the debug view `water`: those of
    /// [`hooks`](Self::hooks) of the water with the built-in colour hooks.
    #[cfg(test)]
    pub fn water_debug_hooks(&self) -> &str {
        &self.water_debug_hooks
    }

    /// The hook text of `file`, [`None`] for an optional unit without its hook (the clouds hook,
    /// the particle hook of a file that defines none).
    #[cfg(test)]
    pub fn optional_hooks(&self, file: ModFile) -> Option<&str> {
        self.hooks[file as usize].as_deref()
    }

    /// The core mods of `files` (names under the folder, and texts), for a test of a home. The
    /// particle hook has no home here: [`of_files_with_particles`](Self::of_files_with_particles).
    #[cfg(test)]
    pub fn of_files(files: &[(&str, &str)], shadow_homes: &[Home], water_homes: &[Home], sky_homes: &[Home]) -> CoreMods {
        Self::of_files_with_particles(files, shadow_homes, water_homes, sky_homes, &[])
    }

    /// The core mods of `files` with only the homes of the grass hooks.
    #[cfg(test)]
    pub fn of_files_with_grass(files: &[(&str, &str)], grass_homes: &[Home]) -> CoreMods {
        Self::of_files_with_homes(files, Homes::default().with(ModFile::Grass, grass_homes))
    }

    /// The core mods of `files` with only the homes of the caustics hooks.
    #[cfg(test)]
    pub fn of_files_with_caustics(files: &[(&str, &str)], caustics_homes: &[Home]) -> CoreMods {
        Self::of_files_with_homes(files, Homes::default().with(ModFile::Caustics, caustics_homes))
    }

    /// [`of_files`](Self::of_files) with the homes of the particle hook.
    #[cfg(test)]
    pub fn of_files_with_particles(
        files: &[(&str, &str)],
        shadow_homes: &[Home],
        water_homes: &[Home],
        sky_homes: &[Home],
        particle_homes: &[Home],
    ) -> CoreMods {
        let homes = Homes::default()
            .with(ModFile::Shadow, shadow_homes)
            .with(ModFile::Water, water_homes)
            .with(ModFile::Sky, sky_homes)
            .with(ModFile::Particles, particle_homes);
        Self::of_files_with_homes(files, homes)
    }

    /// The core mods of `files` (names under the folder, and texts) with `homes`.
    #[cfg(test)]
    fn of_files_with_homes(files: &[(&str, &str)], homes: Homes) -> CoreMods {
        let files: std::collections::HashMap<String, String> = files
            .iter()
            .map(|(name, text)| (format!("{FOLDER}/XE Mod {name}"), text.to_string()))
            .collect();
        CoreMods::read(
            &|path| files.get(path).map(|text| text.as_bytes().to_vec()),
            homes,
            &BuildMarkers::default(),
        )
    }

    /// The lines of the log about the files.
    #[cfg(test)]
    fn report(&self) -> &[String] {
        &self.report
    }
}

/// A unit of the core mods that a fault on the device drops as one (W317): the shadow
/// (`XE Mod Shadow` with `XE Mod Shadow Data`), the water, the sky, the particles, the grass,
/// the caustics, or the lighting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModFile {
    Shadow,
    Water,
    Sky,
    Particles,
    Grass,
    Caustics,
    Lighting,
}

/// The units whose hooks join each shader that takes the lamps and the shadow of the sun as the
/// draws of the game do: the world shader, the grass and the water volumes
/// ([`CoreMods::draw_hooks`]).
pub(crate) const DRAW_UNITS: [ModFile; 2] = [ModFile::Shadow, ModFile::Lighting];

impl ModFile {
    const ALL: [ModFile; 7] = [
        ModFile::Shadow,
        ModFile::Water,
        ModFile::Sky,
        ModFile::Particles,
        ModFile::Grass,
        ModFile::Caustics,
        ModFile::Lighting,
    ];

    /// The unit's row of [`UNITS`].
    fn unit(self) -> &'static Unit {
        &UNITS[self as usize]
    }

    /// The name of the unit in a build marker, and of its file (`XE Mod <key>.wgsl`).
    fn key(self) -> &'static str {
        self.unit().key
    }

    fn of_key(key: &str) -> Option<ModFile> {
        ModFile::ALL
            .into_iter()
            .find(|file| file.key().eq_ignore_ascii_case(key.trim()))
    }

    /// The files of the unit, for the log.
    pub fn label(self) -> &'static str {
        self.unit().label
    }

    /// The name of the unit's file with the hooks.
    pub fn file_name(self) -> &'static str {
        self.unit().file_name
    }

    /// The world shader takes the hooks of the unit.
    pub fn in_world(self) -> bool {
        self.unit().in_world
    }
}

/// The number of units.
const UNIT_COUNT: usize = ModFile::ALL.len();

/// What a unit of the core mods is: its file, its hooks with their library, and what the log
/// says of it. [`UNITS`] has a row for each [`ModFile`], in its order.
struct Unit {
    /// The name in a build marker; the file is `XE Mod <key>.wgsl`.
    key: &'static str,
    /// The files of the unit, for the log.
    label: &'static str,
    /// The file with the hooks.
    file_name: &'static str,
    /// The world shader takes the hooks.
    in_world: bool,
    hooks: &'static [Hook],
    /// The interface and the library of the hooks, as declarations for the check of a file alone.
    interface: &'static str,
    library: &'static str,
    library_names: &'static [&'static str],
    /// The text that joins every home after the hooks (not a hook): the shadow of the cascades.
    tail: fn() -> &'static str,
    /// Without a file that defines its hook the unit has no hook text, and its homes make no
    /// call: the clouds hook, the particle hook.
    optional: bool,
    /// The text of a file that defines no hook joins the homes with the built-ins (the water, the
    /// grass); for the other units, such a file changes nothing.
    no_hook_joins: bool,
    /// The end of the log line of a file that fails: what draws in its place.
    fallback: &'static str,
    /// A line of the log for a file whose hooks the homes take.
    used_line: Option<&'static str>,
}

/// No text after the hooks.
fn no_tail() -> &'static str {
    ""
}

/// The units of the core mods, by [`ModFile`]. The shadow is read with its data file
/// (`shadow_mod`); the others through `hook_file`.
static UNITS: [Unit; UNIT_COUNT] = [
    Unit {
        key: "Shadow",
        label: "XE Mod Shadow.wgsl (with XE Mod Shadow Data.wgsl)",
        file_name: "XE Mod Shadow.wgsl",
        in_world: true,
        hooks: &SHADOW_HOOKS,
        interface: "",
        library: SHADOW_LIBRARY,
        library_names: &SHADOW_LIBRARY_NAMES,
        tail: cascades,
        optional: false,
        no_hook_joins: true,
        fallback: "the built-in shadow is used",
        used_line: None,
    },
    Unit {
        key: "Water",
        label: "XE Mod Water.wgsl",
        file_name: "XE Mod Water.wgsl",
        in_world: false,
        hooks: &WATER_HOOKS,
        interface: WATER_INTERFACE,
        library: WATER_LIBRARY,
        library_names: &WATER_LIBRARY_NAMES,
        tail: no_tail,
        optional: false,
        no_hook_joins: true,
        fallback: "the built-in water is used",
        used_line: Some("the plane of the water takes its hooks; the dry spaces keep the built-in water"),
    },
    Unit {
        key: "Sky",
        label: "XE Mod Sky.wgsl",
        file_name: "XE Mod Sky.wgsl",
        in_world: true,
        hooks: &SKY_HOOKS,
        interface: SKY_INTERFACE,
        library: SKY_LIBRARY,
        library_names: &SKY_LIBRARY_NAMES,
        tail: no_tail,
        optional: true,
        no_hook_joins: false,
        fallback: "the clouds stay as the game draws them",
        used_line: Some(
            "the clouds take its clouds_color where the sky of MGE XE is drawn (distant land with the scattering, in a place like an exterior)",
        ),
    },
    Unit {
        key: "Particles",
        label: "XE Mod Particles.wgsl",
        file_name: "XE Mod Particles.wgsl",
        in_world: true,
        hooks: &PARTICLE_HOOKS,
        interface: PARTICLE_INTERFACE,
        library: PARTICLE_LIBRARY,
        library_names: &PARTICLE_LIBRARY_NAMES,
        tail: no_tail,
        optional: true,
        no_hook_joins: false,
        fallback: "the particles stay as the game draws them",
        used_line: None,
    },
    Unit {
        key: "Grass",
        label: "XE Mod Grass.wgsl",
        file_name: "XE Mod Grass.wgsl",
        in_world: false,
        hooks: &GRASS_HOOKS,
        interface: "",
        library: GRASS_LIBRARY,
        library_names: &GRASS_LIBRARY_NAMES,
        tail: no_tail,
        optional: false,
        no_hook_joins: true,
        fallback: "the built-in grass is used",
        used_line: None,
    },
    Unit {
        key: "Caustics",
        label: "XE Mod Caustics.wgsl",
        file_name: "XE Mod Caustics.wgsl",
        in_world: false,
        hooks: &CAUSTICS_HOOKS,
        interface: CAUSTICS_INTERFACE,
        library: CAUSTICS_LIBRARY,
        library_names: &CAUSTICS_LIBRARY_NAMES,
        tail: no_tail,
        optional: false,
        no_hook_joins: false,
        fallback: "the built-in caustics are used",
        used_line: Some("the pass of the sea caustics takes its hooks"),
    },
    Unit {
        key: "Lighting",
        label: "XE Mod Lighting.wgsl",
        file_name: "XE Mod Lighting.wgsl",
        in_world: true,
        hooks: &LIGHTING_HOOKS,
        interface: LIGHTING_INTERFACE,
        library: LIGHTING_LIBRARY,
        library_names: &LIGHTING_LIBRARY_NAMES,
        tail: light_functions,
        optional: false,
        no_hook_joins: false,
        fallback: "the built-in lighting is used",
        used_line: None,
    },
];

/// The hook text of `file` without a file: the built-ins of its hooks and its tail; [`None`] for
/// an optional unit.
fn built_in_hooks(file: ModFile) -> Option<String> {
    let unit = file.unit();
    (!unit.optional).then(|| format!("{}{}", hook_text(unit.hooks, &[], ""), (unit.tail)()))
}

/// The texts of the files as the start read them: the file with the hooks of each unit, by
/// [`ModFile`], and the data file of the shadow.
#[derive(Clone, Default)]
struct Texts {
    files: [Option<String>; UNIT_COUNT],
    shadow_data: Option<String>,
}

impl Texts {
    fn without(&self, file: ModFile) -> Texts {
        let mut texts = self.clone();
        texts.files[file as usize] = None;
        if file == ModFile::Shadow {
            texts.shadow_data = None;
        }
        texts
    }

    /// The text of the unit's file with the hooks: a build marker names it by this text.
    fn hook_text(&self, file: ModFile) -> Option<&str> {
        self.files[file as usize].as_deref()
    }

    /// These texts with `text` as the file of `file`.
    #[cfg(test)]
    fn with(mut self, file: ModFile, text: &str) -> Texts {
        self.files[file as usize] = Some(text.to_string());
        self
    }
}

/// The homes of each unit, by [`ModFile`]: the shaders that a file's hooks join, each with its
/// check.
#[derive(Clone, Default)]
pub(crate) struct Homes {
    units: [Vec<Home>; UNIT_COUNT],
    /// The check of the optional home of the sea mods, the water volumes; [`None`] in a test
    /// without them.
    pool: Option<PoolCheck>,
}

impl Homes {
    /// These homes with `homes` for the unit `file`.
    pub fn with(mut self, file: ModFile, homes: &[Home]) -> Homes {
        self.units[file as usize] = homes.to_vec();
        self
    }

    /// These homes with the water volumes as the optional home of the sea mods.
    pub fn with_pool(mut self, check: PoolCheck) -> Homes {
        self.pool = Some(check);
        self
    }

    fn of(&self, file: ModFile) -> &[Home] {
        &self.units[file as usize]
    }
}

/// The length of a text and its FNV-1a hash: a build marker names a file by them, so that a
/// changed file is used again.
fn identity(text: &str) -> (usize, u64) {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    (text.len(), hash)
}

/// The start of the name of a build marker; the home follows, with `-` for each space.
const MARKER_PREFIX: &str = "core-mod-build-";

/// The build markers of the core mods (W317): a file in the user's folder
/// (`%LOCALAPPDATA%\MGE XE`, or the folder of `MGE_XE_CORE_MOD_MARKERS`) around the first build
/// of each home with the hooks of a mod. A build that ends the helper (a lost device, a fault
/// of the driver) leaves its marker. The next start does not use the files that the marker
/// names, until a file changes.
#[derive(Clone, Default)]
pub(crate) struct BuildMarkers {
    folder: Option<PathBuf>,
    /// The lines of the files that a marker held off at this start ([`BuildMarkers::left`]), each
    /// with the home of its marker. A new marker of that home keeps them, and its removal writes
    /// them back, so that a file stays held off until it changes.
    held_off: std::cell::RefCell<Vec<(String, String)>>,
}

impl BuildMarkers {
    /// The markers in the user's folder, or in the folder of `MGE_XE_CORE_MOD_MARKERS`.
    pub fn of_user() -> BuildMarkers {
        let folder = std::env::var_os("MGE_XE_CORE_MOD_MARKERS")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(|folder| PathBuf::from(folder).join("MGE XE")));
        BuildMarkers {
            folder,
            ..BuildMarkers::default()
        }
    }

    /// No marker is written into `mods_folder`, the folder of `MGE_XE_CORE_MODS_DIR`: its files
    /// are fixtures of a repository. When the marker folder is that folder, no marker is kept.
    pub fn apart_from(self, mods_folder: Option<&std::path::Path>) -> BuildMarkers {
        let same = |a: &std::path::Path, b: &std::path::Path| {
            std::fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf())
                == std::fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf())
        };
        match (&self.folder, mods_folder) {
            (Some(markers), Some(mods)) if same(markers, mods) => {
                println!(
                    "core mods: the build markers are not written: their folder is that of MGE_XE_CORE_MODS_DIR ({})",
                    mods.display()
                );
                BuildMarkers::default()
            }
            _ => self,
        }
    }

    #[cfg(test)]
    pub fn in_folder(folder: &std::path::Path) -> BuildMarkers {
        BuildMarkers {
            folder: Some(folder.to_path_buf()),
            ..BuildMarkers::default()
        }
    }

    fn path(&self, home: &str) -> Option<PathBuf> {
        let name = format!("{MARKER_PREFIX}{}.txt", home.replace(' ', "-"));
        self.folder.as_ref().map(|folder| folder.join(name))
    }

    /// Writes the marker of `home` with the files of its build: a line for each, with the unit,
    /// the length and the hash of its text. The lines that the home's marker held off at this
    /// start stay in it.
    fn write(&self, home: &str, files: &[(ModFile, String)]) {
        let built: String = files
            .iter()
            .map(|(file, text)| {
                let (length, hash) = identity(text);
                format!("{}\t{length}\t{hash:016x}\n", file.key())
            })
            .collect();
        self.write_lines(home, self.held_off_lines(home) + &built);
    }

    /// Takes down the marker of `home` after its build. The lines that it held off at this start
    /// stay: their files are held off until they change.
    fn remove(&self, home: &str) {
        let held_off = self.held_off_lines(home);
        if !held_off.is_empty() {
            self.write_lines(home, held_off);
        } else if let Some(path) = self.path(home) {
            let _ = std::fs::remove_file(path);
        }
    }

    fn held_off_lines(&self, home: &str) -> String {
        self.held_off
            .borrow()
            .iter()
            .filter(|(of, _)| of == home)
            .map(|(_, line)| format!("{line}\n"))
            .collect()
    }

    fn write_lines(&self, home: &str, lines: String) {
        let Some(path) = self.path(home) else { return };
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, lines));
        if let Err(error) = written {
            println!("core mods: no build marker {} ({error})", path.display());
        }
    }

    /// The files of `texts` that a marker names with the same text, each with the home of its
    /// marker. A marker whose files all changed is removed. The lines of the files held off are
    /// kept for the markers of this start ([`BuildMarkers::write`], [`BuildMarkers::remove`]).
    fn left(&self, texts: &Texts) -> Vec<(ModFile, String)> {
        self.held_off.borrow_mut().clear();
        let Some(entries) = self.folder.as_ref().and_then(|folder| std::fs::read_dir(folder).ok()) else {
            return Vec::new();
        };
        let mut left: Vec<(ModFile, String)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(home) = name.strip_prefix(MARKER_PREFIX).and_then(|rest| rest.strip_suffix(".txt")) else {
                continue;
            };
            let home = home.replace('-', " ");
            let marker = std::fs::read_to_string(entry.path()).unwrap_or_default();
            let unchanged: Vec<(ModFile, &str)> = marker
                .lines()
                .filter_map(|line| {
                    let mut parts = line.split('\t');
                    let file = ModFile::of_key(parts.next()?)?;
                    let length: usize = parts.next()?.parse().ok()?;
                    let hash = u64::from_str_radix(parts.next()?, 16).ok()?;
                    (texts.hook_text(file).map(identity) == Some((length, hash))).then_some((file, line))
                })
                .collect();
            if unchanged.is_empty() {
                let _ = std::fs::remove_file(entry.path());
            }
            for (file, line) in unchanged {
                self.held_off.borrow_mut().push((home.clone(), line.to_string()));
                if !left.iter().any(|(known, _)| *known == file) {
                    left.push((file, home.clone()));
                }
            }
        }
        left
    }
}

/// The hooks of the world shader: the shadow and the lighting hooks (the built-ins without a
/// file), and the clouds hook and the particle hook of files that define them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorldHooks {
    pub draw: String,
    pub sky: Option<String>,
    pub particles: Option<String>,
}

/// The core mods of a running session, shared by the homes (W317). Each home takes its hooks at
/// its first build, so a file that failed on the device in one home is dropped for the homes
/// built after it.
#[derive(Clone)]
pub(crate) struct Shared(Arc<Mutex<Session>>);

struct Session {
    mods: CoreMods,
    markers: BuildMarkers,
    /// The problems for the debug overlay.
    problems: Vec<String>,
    /// A home dropped a file that the world shader has: the world takes a new text.
    world_changed: bool,
}

impl Session {
    /// Drops `file` from the session: its hooks take the built-ins in the homes built after now.
    fn drop_file(&mut self, file: ModFile, line: String) {
        if !self.mods.uses(file) {
            return;
        }
        println!("{line}");
        self.problems.push(line);
        self.mods = self.mods.without(file);
        self.world_changed |= file.in_world();
    }
}

impl Shared {
    pub fn new(mods: CoreMods, markers: BuildMarkers) -> Shared {
        let problems = mods.problems.clone();
        Shared(Arc::new(Mutex::new(Session {
            mods,
            markers,
            problems,
            world_changed: false,
        })))
    }

    /// The build markers of the session, for a load of the files again.
    pub fn markers(&self) -> BuildMarkers {
        self.session().markers.clone()
    }

    /// The core-mod files were read again (`mge.reloadDistantLand`, W426): the session takes
    /// `mods` and their problems, and the world shader takes a new text. The markers stay. Each
    /// home takes the new hooks at its next build.
    pub fn reload(&self, mods: CoreMods) {
        let mut session = self.session();
        session.problems = mods.problems.clone();
        session.mods = mods;
        session.world_changed = true;
    }

    /// The built-in hooks, with no marker.
    pub fn built_in() -> Shared {
        Shared::new(CoreMods::built_in(), BuildMarkers::default())
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// [`CoreMods::hooks`] of the session now.
    pub fn hooks(&self, file: ModFile) -> String {
        self.session().mods.hooks(file).to_string()
    }

    /// [`CoreMods::draw_hooks`] of the session now.
    pub fn draw_hooks(&self) -> String {
        self.session().mods.draw_hooks()
    }

    /// [`CoreMods::pool_hooks`] of the session now.
    pub fn pool_hooks(&self) -> PoolHooks {
        self.session().mods.pool_hooks().clone()
    }

    pub fn shadow_values(&self) -> ShadowValues {
        self.session().mods.shadow_values
    }

    /// The water hooks of the plane for the debug view `water`, of the session now: the file's
    /// hooks with the built-in colour hooks ([`water_debug_hooks`]).
    pub fn water_debug_hooks(&self) -> String {
        self.session().mods.water_debug_hooks.clone()
    }

    /// The session uses the file of `file` ([`CoreMods::uses`]): a clouds hook, a particle hook;
    /// a caustics hook runs the pass of the sea caustics also when the built-in caustics are off.
    pub fn uses(&self, file: ModFile) -> bool {
        self.session().mods.uses(file)
    }

    /// The problems for the debug overlay.
    pub fn problems(&self) -> Vec<String> {
        self.session().problems.clone()
    }

    /// The hooks of the world shader now.
    pub fn world_hooks(&self) -> WorldHooks {
        self.session().mods.world_hooks()
    }

    /// The units in the world shader now.
    pub fn world_files(&self) -> Vec<ModFile> {
        let session = self.session();
        ModFile::ALL
            .into_iter()
            .filter(|file| file.in_world() && session.mods.uses(*file))
            .collect()
    }

    /// The hooks of the world shader without the units `dropped`.
    pub fn world_hooks_without(&self, dropped: &[ModFile]) -> WorldHooks {
        let session = self.session();
        let mut mods = None::<CoreMods>;
        for file in dropped {
            mods = Some(mods.as_ref().unwrap_or(&session.mods).without(*file));
        }
        mods.as_ref().unwrap_or(&session.mods).world_hooks()
    }

    /// Writes the marker of the world shader for the units `files` (none: no marker).
    pub fn mark_world(&self, files: &[ModFile]) {
        let session = self.session();
        let marked: Vec<(ModFile, String)> = files
            .iter()
            .filter_map(|file| Some((*file, session.mods.texts.hook_text(*file)?.to_string())))
            .collect();
        if marked.is_empty() {
            session.markers.remove(WORLD_HOME);
            return;
        }
        session.markers.write(WORLD_HOME, &marked);
    }

    /// The world shader holds without the units `dropped`: they are dropped for the homes not
    /// yet built, and the marker of the world goes.
    pub fn world_held(&self, dropped: &[ModFile], error: &str) {
        let mut session = self.session();
        for file in dropped {
            let line = format!(
                "core mod: {}: the world shader failed with it on the device ({error}); the built-in hooks are used",
                file.label()
            );
            session.drop_file(*file, line);
        }
        // The world has the text of this drop already.
        session.world_changed = false;
        session.markers.remove(WORLD_HOME);
    }

    /// A home dropped a unit of the world shader since the last call.
    pub fn take_world_changed(&self) -> bool {
        std::mem::take(&mut self.session().world_changed)
    }

    /// Makes the first GPU objects of the water volumes with the hooks of the sea mods (`make`
    /// takes the draw hooks and those), under the error scopes and the build marker of
    /// [`first_build`](Self::first_build). [`None`] when the volumes have no such hooks, and on a
    /// fault: the hooks then leave the volumes, and the sea keeps them. A build that ends the
    /// helper leaves the marker, and the next start does not use the files at all.
    pub fn pool_build<T>(&self, device: &wgpu::Device, make: impl FnOnce(&str, &PoolHooks) -> T) -> Option<T> {
        let (draw, pool) = {
            let session = self.session();
            let files = session.mods.pool.files();
            if files.is_empty() {
                return None;
            }
            let marked: Vec<(ModFile, String)> = DRAW_UNITS
                .into_iter()
                .filter(|file| session.mods.uses(*file))
                .chain(files)
                .map(|file| (file, session.mods.texts.hook_text(file).unwrap_or_default().to_string()))
                .collect();
            session.markers.write(WATER_VOLUME_HOME, &marked);
            (session.mods.draw_hooks(), session.mods.pool.clone())
        };
        let (made, error) = nirender_wgpu::gpu::guarded(device, || make(&draw, &pool));
        let mut session = self.session();
        session.markers.remove(WATER_VOLUME_HOME);
        let Some(error) = error else { return Some(made) };
        let names: Vec<&str> = pool.files().into_iter().map(ModFile::file_name).collect();
        let line = format!(
            "core mod: {}: the water volumes failed with it on the device ({error}); they keep the built-in water",
            names.join(", ")
        );
        println!("{line}");
        session.problems.push(line);
        session.mods.refuse_pool();
        None
    }

    /// Makes the first GPU objects of `home` with the hooks of `file` (`make` takes the hook
    /// text), under the error scopes of the device and with the build marker around them. On a
    /// fault the file is dropped from the session and `make` runs again with the built-in hooks.
    /// A home whose hooks are the built-ins builds with no marker and no scope.
    pub fn first_build<T>(
        &self,
        device: &wgpu::Device,
        home: &'static str,
        file: ModFile,
        mut make: impl FnMut(&str) -> T,
    ) -> T {
        self.first_build_of(device, home, &[file], |hooks| make(&hooks[0]))
    }

    /// [`first_build`](Self::first_build) of a home with the hooks of several units: `make`
    /// takes the hook text of each unit of `files`, in that order. On a fault the home builds
    /// again without each unit that it uses alone, then without all of them (the list of the
    /// world shader); the units of the build that holds leave the session.
    pub fn first_build_of<T>(
        &self,
        device: &wgpu::Device,
        home: &'static str,
        files: &[ModFile],
        mut make: impl FnMut(&[String]) -> T,
    ) -> T {
        let (hooks, used) = {
            let session = self.session();
            let used: Vec<ModFile> = files.iter().copied().filter(|file| session.mods.uses(*file)).collect();
            if used.is_empty() {
                let hooks: Vec<String> = files.iter().map(|file| session.mods.hooks(*file).to_string()).collect();
                drop(session);
                return make(&hooks);
            }
            let marked: Vec<(ModFile, String)> = used
                .iter()
                .map(|file| (*file, session.mods.texts.hook_text(*file).unwrap_or_default().to_string()))
                .collect();
            session.markers.write(home, &marked);
            let hooks: Vec<String> = files.iter().map(|file| session.mods.hooks(*file).to_string()).collect();
            (hooks, used)
        };
        let (made, error) = nirender_wgpu::gpu::guarded(device, || make(&hooks));
        let Some(error) = error else {
            self.session().markers.remove(home);
            return made;
        };
        let mut trials: Vec<Vec<ModFile>> = used.iter().map(|file| vec![*file]).collect();
        if used.len() > 1 {
            trials.push(used.clone());
        }
        let last = trials.len() - 1;
        for (index, dropped) in trials.iter().enumerate() {
            let hooks: Vec<String> = {
                let session = self.session();
                let without = dropped
                    .iter()
                    .fold(None::<CoreMods>, |mods, file| {
                        Some(mods.as_ref().unwrap_or(&session.mods).without(*file))
                    })
                    .expect("a trial drops a unit");
                files.iter().map(|file| without.hooks(*file).to_string()).collect()
            };
            // The last trial has the built-ins of every unit that the home used: it builds with no
            // guard, as a home with no core mod does.
            let made = if index == last {
                make(&hooks)
            } else {
                match nirender_wgpu::gpu::guarded(device, || make(&hooks)) {
                    (made, None) => made,
                    (_, Some(_)) => continue,
                }
            };
            let mut session = self.session();
            for file in dropped {
                let line = format!(
                    "core mod: {}: the {home} failed with it on the device ({error}); the built-in hooks are used",
                    file.label()
                );
                session.drop_file(*file, line);
            }
            session.markers.remove(home);
            return made;
        }
        unreachable!("the last trial returns")
    }
}

/// The record of the last start in the game folder (d3d8.dll, `Session::writeLastStart`).
const LAST_START_FILE: &str = "mgeXE-last-start.toml";

/// The text of a last-start record with the line `core_mods = [<names>]` in place of an earlier
/// one, at the end, with the line end of the file.
fn record_core_mods(text: &str, names: &str) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("core_mods"))
        .collect();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    let line = format!("core_mods = [{names}]");
    lines.push(&line);
    let mut joined = lines.join(newline);
    joined.push_str(newline);
    joined
}

/// The core mods are off (`MGE_XE_CORE_MODS=0`): no file is read, with or without
/// `MGE_XE_CORE_MODS_DIR`.
fn off() -> bool {
    nirender_wgpu::switches::on("MGE_XE_CORE_MODS") == Some(false)
}

/// The folder of `MGE_XE_CORE_MODS_DIR` (W528): the core mods are read only from it, never from
/// `Data Files`. The log names it, or says that it is not a folder, and then no core mod is read.
/// The build markers stay in their own folder ([`BuildMarkers::apart_from`]).
pub(crate) fn folder_of_switch() -> Option<PathBuf> {
    let folder = nirender_wgpu::switches::path("MGE_XE_CORE_MODS_DIR")?;
    if !off() {
        if folder.is_dir() {
            println!("core mods: only the folder {} (MGE_XE_CORE_MODS_DIR)", folder.display());
        } else {
            println!(
                "core mods: MGE_XE_CORE_MODS_DIR={} is not a folder: no core mod is read",
                folder.display()
            );
        }
    }
    Some(folder)
}

/// The home names in a marker and in the log.
pub(crate) const WORLD_HOME: &str = "world shader";
pub(crate) const GRASS_HOME: &str = "grass";
pub(crate) const WATER_PLANE_HOME: &str = "water plane";
pub(crate) const WATER_VOLUME_HOME: &str = "water volume";
pub(crate) const CAUSTICS_HOME: &str = "caustics";
pub(crate) const LAND_HOME: &str = "distant land";
pub(crate) const STATICS_HOME: &str = "distant statics";

/// The shadow files that pass.
struct ShadowMod {
    hooks: String,
    values: ShadowValues,
    defined: Vec<&'static str>,
    values_line: Option<String>,
}

/// Checks the shadow files and joins them; the error names the file that failed.
fn shadow_mod(
    shadow_file: Option<&str>,
    data_file: Option<&str>,
    homes: &[Home],
) -> Result<ShadowMod, (&'static str, String)> {
    let mut values = ShadowValues::default();
    let mut values_line = None;
    if let Some(text) = data_file {
        let fail = |problem: String| ("Shadow Data", problem);
        let header = shader_header::read(text, &DATA_FORM).map_err(fail)?;
        if let Some(line) = header.first("values") {
            values = ShadowValues::parse(line).map_err(fail)?;
            values_line = Some(line.to_string());
        }
        rules(text, &[], "", &[]).map_err(fail)?;
    }
    let Some(text) = shadow_file else {
        return Ok(ShadowMod {
            hooks: shadow_text(&[], ""),
            values,
            defined: Vec::new(),
            values_line,
        });
    };
    let header = shader_header::read(text, &HOOK_FORM).map_err(|problem| ("Shadow", problem))?;
    if header.interface == INTERFACE_1 {
        return Err(("Shadow", SHADOW_INTERFACE_1_DROPPED.to_string()));
    }
    let (hooks, defined) = hook_file(text, &SHADOW_HOOKS, SHADOW_LIBRARY, &SHADOW_LIBRARY_NAMES, cascades(), homes)
        .map_err(|problem| ("Shadow", problem))?;
    Ok(ShadowMod {
        hooks,
        values,
        defined,
        values_line,
    })
}

/// Checks a file of hooks with its header, its rules and each of its homes. Gives the hook text
/// for the homes (the file's hooks and the built-ins of the others, then `tail`: the text that
/// joins every home after the hooks), and the hooks it defines.
fn hook_file(
    text: &str,
    hooks: &'static [Hook],
    library: &str,
    library_names: &[&str],
    tail: &str,
    homes: &[Home],
) -> Result<(String, Vec<&'static str>), String> {
    let lights = hooks.iter().any(|hook| hook.name == "material_color");
    let header = shader_header::read(text, if lights { &LIGHTING_FORM } else { &HOOK_FORM })?;
    let changes_alpha = header.first(CHANGES_ALPHA);
    if let Some(other) = changes_alpha.filter(|hook| *hook != "material_color") {
        return Err(format!(
            "`{CHANGES_ALPHA}: {other}`: the one hook that it can name is `material_color`"
        ));
    }
    let defined = rules(text, hooks, library, library_names)?;
    let mut joined = hook_text(hooks, &defined, text);
    if changes_alpha.is_some() {
        joined.push_str(SHADE_CHANGES_ALPHA);
    }
    joined.push_str(tail);
    for home in homes {
        (home.check)(&joined).map_err(|problem| format!("the {} fails with it: {problem}", home.name))?;
    }
    Ok((joined, defined))
}

/// The rule of a file, checked with naga: only the hooks of `hooks` with their signatures, the
/// names of `library` (functions and structs) used, and names of its own that start with
/// `mod_`. Gives the hooks that the file defines.
fn rules(text: &str, hooks: &'static [Hook], library: &str, library_names: &[&str]) -> Result<Vec<&'static str>, String> {
    let defined: Vec<&'static str> = hooks
        .iter()
        .filter(|hook| defines(text, hook.name))
        .map(|hook| hook.name)
        .collect();
    // The file comes first, so that the lines of an error are the lines of the file. The hooks
    // that it lacks are declarations: a file may call them, and the built-ins may use what the
    // renderer has outside the interface.
    let lacking: String = hooks
        .iter()
        .filter(|hook| !defined.contains(&hook.name))
        .map(declaration)
        .collect();
    let source = format!("{text}\n{library}\n{lacking}");
    let module = naga::front::wgsl::parse_str(&source).map_err(|error| error.emit_to_string(&source))?;
    if let Some(entry) = module.entry_points.first() {
        return Err(format!("the entry point `{}`: a core mod has none", entry.name));
    }
    if let Some((_, variable)) = module.global_variables.iter().next() {
        return Err(format!(
            "the variable `{}` outside a function: a core mod has none (no binding)",
            variable.name.as_deref().unwrap_or("?")
        ));
    }
    if let Some((_, value)) = module.overrides.iter().next() {
        return Err(format!(
            "the override `{}`: a core mod has none",
            value.name.as_deref().unwrap_or("?")
        ));
    }
    let own = |name: &str| name.starts_with("mod_");
    for (_, function) in module.functions.iter() {
        let name = function.name.as_deref().unwrap_or("");
        if let Some(hook) = hooks.iter().find(|hook| hook.name == name) {
            let arguments: Vec<String> = function
                .arguments
                .iter()
                .map(|argument| type_name(&module, argument.ty))
                .collect();
            let result = function
                .result
                .as_ref()
                .map_or("nothing".to_string(), |result| type_name(&module, result.ty));
            if arguments != hook.arguments || result != hook.result {
                return Err(format!(
                    "the hook `{name}` takes ({}) and gives {result}; interface 2 has ({}) -> {}",
                    arguments.join(", "),
                    hook.arguments.join(", "),
                    hook.result
                ));
            }
        } else if !own(name) && !library_names.contains(&name) {
            return Err(format!(
                "the function `{name}`: a function of a core mod is a hook of its file, or its name starts with `mod_`"
            ));
        }
    }
    for (_, kind) in module.types.iter() {
        // naga names the result structs of some built-in functions `__...`.
        if let (naga::TypeInner::Struct { .. }, Some(name)) = (&kind.inner, kind.name.as_deref())
            && !own(name)
            && !name.starts_with("__")
            && !library_names.contains(&name)
        {
            return Err(format!(
                "the struct `{name}`: the name of a struct of a core mod starts with `mod_`"
            ));
        }
    }
    if let Some(name) = module
        .constants
        .iter()
        .filter_map(|(_, constant)| constant.name.as_deref())
        .find(|name| !own(name))
    {
        return Err(format!(
            "the constant `{name}`: the name of a constant of a core mod starts with `mod_`"
        ));
    }
    Ok(defined)
}

/// A hook as a function with its signature and a zero result, for the check of a file that
/// lacks it.
fn declaration(hook: &Hook) -> String {
    let arguments: Vec<String> = hook
        .arguments
        .iter()
        .enumerate()
        .map(|(index, kind)| format!("a{index}: {kind}"))
        .collect();
    format!(
        "fn {}({}) -> {} {{ return {}(); }}\n",
        hook.name,
        arguments.join(", "),
        hook.result,
        hook.result
    )
}

/// True when `text` declares the function `name` (`fn name`), outside a line comment.
fn defines(text: &str, name: &str) -> bool {
    text.lines().any(|line| {
        let code = line.split("//").next().unwrap_or("");
        let words: Vec<&str> = code
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|word| !word.is_empty())
            .collect();
        words.windows(2).any(|pair| pair[0] == "fn" && pair[1] == name)
    })
}

/// The built-ins of the hooks that `defined` lacks, then `text`.
fn hook_text(hooks: &[Hook], defined: &[&str], text: &str) -> String {
    let mut joined: String = hooks
        .iter()
        .filter(|hook| !defined.contains(&hook.name))
        .map(|hook| (hook.built_in)())
        .collect();
    joined.push_str(text);
    joined
}

/// The hooks of the colour of the plane: the debug view `water` shows the terms of their
/// built-ins.
const WATER_COLOUR_HOOKS: [&str; 2] = ["water_color", "underwater_color"];

/// The water hooks of a mod's file for the debug view `water`: the built-in colour hooks in
/// place of the file's, and the file's other hooks (its `water_normal`). The file's colour
/// functions stay under other names, so that its other functions still find what they call.
fn water_debug_hooks(text: &str, defined: &[&'static str]) -> String {
    let kept: Vec<&str> = defined
        .iter()
        .copied()
        .filter(|hook| !WATER_COLOUR_HOOKS.contains(hook))
        .collect();
    let renamed = WATER_COLOUR_HOOKS
        .iter()
        .filter(|hook| defined.contains(hook))
        .fold(text.to_string(), |text, hook| rename_definition(&text, hook));
    hook_text(&WATER_HOOKS, &kept, &renamed)
}

/// The text with the definition of the function `name` named `mod_replaced_<name>`: a name of
/// the mod's own (the rule of a file), so a built-in of `name` can join the text. A call of
/// `name` then reaches the built-in.
fn rename_definition(text: &str, name: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(at) = rest.find("fn") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let name_start = after.trim_start();
        let word_before = matches!(out.chars().last(), Some(c) if c.is_ascii_alphanumeric() || c == '_');
        let spaced = name_start.len() < after.len();
        let definition = !word_before
            && spaced
            && name_start
                .strip_prefix(name)
                .is_some_and(|tail| tail.trim_start().starts_with('('));
        if definition {
            out.push_str("fn mod_replaced_");
            out.push_str(name);
            rest = &name_start[name.len()..];
        } else {
            out.push_str("fn");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// A type as the hooks' signatures write it: `f32`, `vec3<f32>`, or the name of a struct.
fn type_name(module: &naga::Module, handle: naga::Handle<naga::Type>) -> String {
    let scalar = |scalar: naga::Scalar| match (scalar.kind, scalar.width) {
        (naga::ScalarKind::Float, 4) => "f32".to_string(),
        (naga::ScalarKind::Sint, 4) => "i32".to_string(),
        (naga::ScalarKind::Uint, 4) => "u32".to_string(),
        (naga::ScalarKind::Bool, _) => "bool".to_string(),
        (kind, width) => format!("{kind:?}{}", width * 8),
    };
    let kind = &module.types[handle];
    match &kind.inner {
        naga::TypeInner::Scalar(s) => scalar(*s),
        naga::TypeInner::Vector { size, scalar: s } => format!("vec{}<{}>", *size as u8, scalar(*s)),
        naga::TypeInner::Struct { .. } => kind.name.clone().unwrap_or_else(|| "a struct".to_string()),
        other => format!("{other:?}"),
    }
}

/// The functions of a library whose signature differs in the source of a home, or that the
/// home lacks: an empty list when the home gives the library of the interface. For a test of
/// each home (`library` is [`SHADOW_LIBRARY`] or [`WATER_LIBRARY`]).
#[cfg(test)]
pub(crate) fn library_differences(library: &str, home_source: &str) -> Vec<String> {
    let declared = naga::front::wgsl::parse_str(library).unwrap();
    let home =
        naga::front::wgsl::parse_str(home_source).unwrap_or_else(|error| panic!("{}", error.emit_to_string(home_source)));
    let signature = |module: &naga::Module, function: &naga::Function| {
        let arguments: Vec<String> = function
            .arguments
            .iter()
            .map(|argument| type_name(module, argument.ty))
            .collect();
        format!(
            "({}) -> {}",
            arguments.join(", "),
            function
                .result
                .as_ref()
                .map_or("nothing".to_string(), |result| type_name(module, result.ty))
        )
    };
    let mut differences = Vec::new();
    for (_, function) in declared.functions.iter() {
        let name = function.name.as_deref().unwrap_or("");
        let wanted = signature(&declared, function);
        match home.functions.iter().find(|(_, other)| other.name.as_deref() == Some(name)) {
            Some((_, other)) if signature(&home, other) == wanted => {}
            Some((_, other)) => differences.push(format!(
                "{name}: the home has {}, the interface {wanted}",
                signature(&home, other)
            )),
            None => differences.push(format!("{name}: not in the home")),
        }
    }
    differences
}

/// The names of the hooks of the shadow, the water, the sky and the grass, without the particle
/// hook and the lighting hooks. For the test that a shader without hooks names none of them.
#[cfg(test)]
pub(crate) fn hook_names() -> Vec<&'static str> {
    SHADOW_HOOKS
        .iter()
        .chain(WATER_HOOKS.iter())
        .chain(SKY_HOOKS.iter())
        .chain(GRASS_HOOKS.iter())
        .map(|hook| hook.name)
        .collect()
}

#[cfg(test)]
pub(crate) use tests::marker_water_file;

#[cfg(test)]
mod tests;
