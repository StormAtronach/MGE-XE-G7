//! The core mods of the wgpu renderer (the owner's D226, "wgsl hook files"): a file
//! `Data Files/shaders/core-mods/XE Mod <name>.wgsl` replaces named functions (the hooks) of
//! the renderer's shaders, as `XE Mod <name>.fx` replaces the core file of that name on
//! Direct3D 9. The design: `moreFPS/docs/Numidium Project/designs/core-mod-hooks-2026-11-10.md`.
//!
//! The files are read when the helper starts, and again at each `mge.reloadDistantLand()`. A
//! file starts with the line `//! interface: mge-xe-core 1`. It holds only hook functions with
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
//! The hooks of interface 1 in this module:
//!
//! - `XE Mod Shadow`: `fn shadow_esm(dz: f32) -> f32` (`shadowESM`: the shadow amount, 0 to
//!   1, of a negative `dz`, in the unit of 16384 world units). Its homes: the draws of the game
//!   (the world shader), the grass, the surfaces of the water volumes. Each home also gets the
//!   shadow of the cascades (`cascades` of `XE Mod Shadow.wgsl`, not a hook), which chooses
//!   the cascade of a pixel and calls `shadow_esm`. The library: `shadow_map_depth(cascade:
//!   u32, uv: vec2f) -> f32` (the map at level 0, cascade 0 to 3, `uv` 0 to 1 over the
//!   cascade), `shadow_texel() -> f32` (1 over the resolution of a cascade),
//!   `shadow_esm_scale() -> f32` (the scale of the map's depth), `shadow_esm_values() ->
//!   vec2f` (`esm_c` and `esm_bias` of `XE Mod Shadow Data`), `shadow_depth_range(cascade:
//!   u32) -> f32` (the cascade's depth range / 16384), `shadow_slice_end(cascade: u32) -> f32`
//!   (the far end of the cascade's slice along the view axis) and `shadow_place(cascade: u32,
//!   p: vec4f) -> vec3f` (the home's point `p` in the cascade: x and y -1 to 1, the depth 0
//!   to 1).
//!   The hook `shadow_delta` of interface 1 (two layers) is not called by the cascades. A file
//!   that defines it is dropped with its `XE Mod Shadow Data` file, and the log gives the
//!   reason; the change to interface 2 gives its new form (W437 item 5).
//! - `XE Mod Shadow Data`: no code, the line `//! values: shade = 0.4, shade_color = 1.0 0.97
//!   0.81, esm_c = 60, esm_bias = 0.12` (each key may be left out). The scale of the map's depth
//!   stays out: it matches the map's format. A value out of its range drops the file and the
//!   Shadow file with it: `shade` 0.01 or more, each number of `shade_color` 0 to 1, `esm_c`
//!   above 0 and at most 88, `esm_bias` any number.
//! - `XE Mod Water`: `fn water_vertex(start: vec3f) -> WaterVertex` (`WaterVS`), `fn
//!   water_normal(texcoords: vec4f, distance: f32, world_xy: vec2f) -> vec3f`
//!   (`getFinalWaterNormal`), `fn water_color(p: WaterPixel) -> vec4f` (`WaterPS`) and `fn
//!   underwater_color(p: WaterPixel) -> vec4f` (`UnderwaterPS`), with the structs of
//!   [`WATER_INTERFACE`]. Their home: the plane of the water only. The surfaces of the water
//!   volumes and the dry spaces keep the built-ins, as Direct3D 9 has a core file of its own
//!   for the volumes. The library is [`WATER_LIBRARY`]. Only the built-in `water_color` and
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
//!   changed picture through its refraction. The surfaces of the water volumes keep the built-in
//!   caustics. The struct is [`CAUSTICS_INTERFACE`], the library [`CAUSTICS_LIBRARY`]. The
//!   built-ins give the caustics of the renderer: the factor `1 + p.caustics` and a reach of 0.
//!   With a file, the pass also runs when `distant_land.water.caustics_intensity` is 0. A factor
//!   is at most `2^n` with `n` the draws of the pass (1 draw, so 2, at an intensity of 1 or less).
//!
//! A hook may call the other hooks of its file, also those that the file leaves to the
//! built-ins. A hook that never ends stops the GPU: the renderer does not limit a hook.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nirender_wgpu::wgpu;
use nirender_wgpu::wgpu::naga;

use super::core_files::{SHADOW, SKY};
use super::shadow;

/// The interface that the first line of a file names.
pub(crate) const INTERFACE: &str = "mge-xe-core 1";

/// The folder of the files, under `Data Files`.
const FOLDER: &str = "shaders/core-mods";

/// The core files of the Direct3D 9 path that a mod can replace with an `.fx`: such a file
/// without its `.wgsl` is named in the log.
const DIRECT3D9_FILES: [&str; 10] = [
    "Shadow",
    "Shadow Data",
    "Water",
    "Water Standard",
    "Water Volume",
    "Caustics",
    "Grass",
    "Landscape",
    "Sky",
    "Statics",
];

/// A function of the renderer that a core mod may replace: its name, the types of its
/// arguments and of its result as naga writes them, and its built-in WGSL.
struct Hook {
    name: &'static str,
    arguments: &'static [&'static str],
    result: &'static str,
    built_in: fn() -> &'static str,
}

const SHADOW_HOOKS: [Hook; 1] = [Hook {
    name: "shadow_esm",
    arguments: &["f32"],
    result: "f32",
    built_in: shadow_esm,
}];

/// The hook of interface 1 that the cascades do not call: a Shadow file that defines it is
/// dropped ([`SHADOW_DELTA_DROPPED`]).
const SHADOW_DELTA: &str = "shadow_delta";

/// The reason in the log for a Shadow file that defines [`SHADOW_DELTA`].
const SHADOW_DELTA_DROPPED: &str = "it defines `shadow_delta` of interface 1 (two layers): the cascades do not call it, and the change to interface 2 (W437 item 5) gives its new form";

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

/// The built-in `shadow_esm` (`shadowESM`).
fn shadow_esm() -> &'static str {
    SHADOW.part("shadow_esm")
}

/// The library of the shadow hooks as declarations, for the check of a file alone. Each home
/// has its own bodies.
pub(crate) const SHADOW_LIBRARY: &str = "
fn shadow_map_depth(cascade: u32, uv: vec2f) -> f32 { return 0.0; }
fn shadow_texel() -> f32 { return 0.0; }
fn shadow_esm_scale() -> f32 { return 1.0; }
fn shadow_esm_values() -> vec2f { return vec2f(0.0); }
fn shadow_depth_range(cascade: u32) -> f32 { return 1.0; }
fn shadow_slice_end(cascade: u32) -> f32 { return 0.0; }
fn shadow_place(cascade: u32, p: vec4f) -> vec3f { return vec3f(0.0); }
";

/// The names of the functions of [`SHADOW_LIBRARY`].
const SHADOW_LIBRARY_NAMES: [&str; 7] = [
    "shadow_map_depth",
    "shadow_texel",
    "shadow_esm_scale",
    "shadow_esm_values",
    "shadow_depth_range",
    "shadow_slice_end",
    "shadow_place",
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
///   colour and the ambient light have the light multipliers of the weather in them while
///   per-pixel lighting is on in the cell (the default). Else, and in a plain interior, the
///   multipliers are 1. A value that the built-in derives from these (the sunlight
///   factor, the wind factor) is not in the library.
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
///   light have the light multipliers of the weather in them, as for the water.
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
/// gives it (`caustics_sun_color`, before the multipliers of MGE XE), and the colour of the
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

/// The values of `XE Mod Shadow Data.fx` that a core mod may set: the shade of a shadow and
/// the two numbers of the exponential shadow map.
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
    /// The ESM vector of the shaders: c, the bias, the scale of the map's depth, and `rcp` (1
    /// over the resolution of a cascade).
    pub fn esm(&self, rcp: f32) -> [f32; 4] {
        [self.esm_c, self.esm_bias, shadow::ESM_SCALE, rcp]
    }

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

/// The core mods of the session: the hook text for the homes of each file, and the values.
pub(crate) struct CoreMods {
    /// The text of the shadow hooks: the hooks of the file, and the built-ins of the others.
    shadow_hooks: String,
    shadow_values: ShadowValues,
    /// The text of the water hooks for the plane, the same way.
    water_hooks: String,
    /// The water hooks of the plane for the debug view `water`: the built-in colour hooks with
    /// the file's other hooks ([`water_debug_hooks`]).
    water_debug_hooks: String,
    /// The text of the clouds hook of a file that defines it, or [`None`]: the clouds then
    /// stay as the game draws them.
    sky_hooks: Option<String>,
    /// The text of the particle hook of a file that defines it, or [`None`]: the particles then
    /// keep the colour of their texture stages, with no call.
    particle_hooks: Option<String>,
    /// The text of the grass hooks: the hooks of the file, and the built-ins of the others.
    grass_hooks: String,
    /// The text of the caustics hooks, the same way.
    caustics_hooks: String,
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
            shadow_hooks: shadow_text(&[], ""),
            shadow_values: ShadowValues::default(),
            water_hooks: hook_text(&WATER_HOOKS, &[], ""),
            water_debug_hooks: hook_text(&WATER_HOOKS, &[], ""),
            sky_hooks: None,
            particle_hooks: None,
            grass_hooks: hook_text(&GRASS_HOOKS, &[], ""),
            caustics_hooks: hook_text(&CAUSTICS_HOOKS, &[], ""),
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
        for name in DIRECT3D9_FILES {
            if file(name, "wgsl").is_none() && file(name, "fx").is_some() {
                report.push(format!("core mod: XE Mod {name}.fx is for Direct3D 9; the wgpu renderer reads XE Mod {name}.wgsl, and there is none"));
            }
        }
        let mut texts = Texts {
            shadow: file("Shadow", "wgsl"),
            shadow_data: file("Shadow Data", "wgsl"),
            water: file("Water", "wgsl"),
            sky: file("Sky", "wgsl"),
            particles: file("Particles", "wgsl"),
            grass: file("Grass", "wgsl"),
            caustics: file("Caustics", "wgsl"),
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
        let (shadow_homes, water_homes, sky_homes, particle_homes, grass_homes, caustics_homes) = (
            &homes.shadow[..],
            &homes.water[..],
            &homes.sky[..],
            &homes.particles[..],
            &homes.grass[..],
            &homes.caustics[..],
        );
        let mut used = Vec::new();
        let (shadow_file, data_file) = (texts.shadow.clone(), texts.shadow_data.clone());
        if shadow_file.is_some() || data_file.is_some() {
            match shadow_mod(shadow_file.as_deref(), data_file.as_deref(), shadow_homes) {
                Ok(shadow) => {
                    mods.shadow_hooks = shadow.hooks;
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
                        used.push(format!("XE Mod Shadow Data.wgsl ({values})"));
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
        if let Some(text) = &texts.water {
            match hook_file(
                text,
                &WATER_HOOKS,
                &format!("{WATER_INTERFACE}{WATER_LIBRARY}"),
                &WATER_LIBRARY_NAMES,
                "",
                water_homes,
            ) {
                Ok((hooks, defined)) => {
                    mods.water_hooks = hooks;
                    // The debug text must pass the homes as the file's text does; else the
                    // view shows the built-in water.
                    let debug = water_debug_hooks(text, &defined);
                    if water_homes.iter().all(|home| (home.check)(&debug).is_ok()) {
                        mods.water_debug_hooks = debug;
                    }
                    used.push(format!(
                        "XE Mod Water.wgsl ({})",
                        if defined.is_empty() {
                            "no hook".to_string()
                        } else {
                            defined.join(", ")
                        }
                    ));
                    mods.report.push("core mod: XE Mod Water.wgsl: the plane of the water takes its hooks; the water volumes and the dry spaces keep the built-in water".to_string());
                    if defined.iter().any(|hook| WATER_COLOUR_HOOKS.contains(hook)) {
                        mods.report.push("core mod: XE Mod Water.wgsl: the debug view water shows the terms of the built-in colour on the surface of the file".to_string());
                    }
                }
                Err(problem) => mods
                    .report
                    .push(format!("core mod: XE Mod Water.wgsl: {problem}; the built-in water is used")),
            }
        }
        if let Some(text) = &texts.sky {
            match hook_file(
                text,
                &SKY_HOOKS,
                &format!("{SKY_INTERFACE}{SKY_LIBRARY}"),
                &SKY_LIBRARY_NAMES,
                "",
                sky_homes,
            ) {
                Ok((_, defined)) if defined.is_empty() => used.push("XE Mod Sky.wgsl (no hook)".to_string()),
                Ok((hooks, defined)) => {
                    mods.sky_hooks = Some(hooks);
                    used.push(format!("XE Mod Sky.wgsl ({})", defined.join(", ")));
                    mods.report.push("core mod: XE Mod Sky.wgsl: the clouds take its clouds_color where the sky of MGE XE is drawn (distant land with the scattering, in a place like an exterior)".to_string());
                }
                Err(problem) => mods.report.push(format!(
                    "core mod: XE Mod Sky.wgsl: {problem}; the clouds stay as the game draws them"
                )),
            }
        }
        if let Some(text) = &texts.particles {
            match hook_file(
                text,
                &PARTICLE_HOOKS,
                &format!("{PARTICLE_INTERFACE}{PARTICLE_LIBRARY}"),
                &PARTICLE_LIBRARY_NAMES,
                "",
                particle_homes,
            ) {
                Ok((_, defined)) if defined.is_empty() => used.push("XE Mod Particles.wgsl (no hook)".to_string()),
                Ok((hooks, defined)) => {
                    mods.particle_hooks = Some(hooks);
                    used.push(format!("XE Mod Particles.wgsl ({})", defined.join(", ")));
                }
                Err(problem) => mods.report.push(format!(
                    "core mod: XE Mod Particles.wgsl: {problem}; the particles stay as the game draws them"
                )),
            }
        }
        if let Some(text) = &texts.grass {
            match hook_file(text, &GRASS_HOOKS, GRASS_LIBRARY, &GRASS_LIBRARY_NAMES, "", grass_homes) {
                Ok((hooks, defined)) => {
                    mods.grass_hooks = hooks;
                    used.push(format!(
                        "XE Mod Grass.wgsl ({})",
                        if defined.is_empty() {
                            "no hook".to_string()
                        } else {
                            defined.join(", ")
                        }
                    ));
                }
                Err(problem) => mods
                    .report
                    .push(format!("core mod: XE Mod Grass.wgsl: {problem}; the built-in grass is used")),
            }
        }
        if let Some(text) = &texts.caustics {
            match hook_file(
                text,
                &CAUSTICS_HOOKS,
                &format!("{CAUSTICS_INTERFACE}{CAUSTICS_LIBRARY}"),
                &CAUSTICS_LIBRARY_NAMES,
                "",
                caustics_homes,
            ) {
                Ok((_, defined)) if defined.is_empty() => used.push("XE Mod Caustics.wgsl (no hook)".to_string()),
                Ok((hooks, defined)) => {
                    mods.caustics_hooks = hooks;
                    used.push(format!("XE Mod Caustics.wgsl ({})", defined.join(", ")));
                    mods.report.push("core mod: XE Mod Caustics.wgsl: the pass of the sea caustics takes its hooks; the water volumes keep the built-in caustics".to_string());
                }
                Err(problem) => mods.report.push(format!(
                    "core mod: XE Mod Caustics.wgsl: {problem}; the built-in caustics are used"
                )),
            }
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

    /// The hooks of the session without the file `dropped`: its hooks take the built-ins.
    fn without(&self, dropped: ModFile) -> CoreMods {
        let mut mods = CoreMods::of_texts(self.texts.without(dropped), self.homes.clone());
        mods.problems = self.problems.clone();
        mods
    }

    /// The hooks of `file` join a home: the session uses the file.
    pub fn uses(&self, file: ModFile) -> bool {
        match file {
            ModFile::Shadow => self.shadow_hooks != shadow_text(&[], ""),
            ModFile::Water => self.water_hooks != hook_text(&WATER_HOOKS, &[], ""),
            ModFile::Sky => self.sky_hooks.is_some(),
            ModFile::Particles => self.particle_hooks.is_some(),
            ModFile::Grass => self.grass_hooks != hook_text(&GRASS_HOOKS, &[], ""),
            ModFile::Caustics => self.caustics_hooks != hook_text(&CAUSTICS_HOOKS, &[], ""),
        }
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

    /// The hook text of `file` for its homes: the shadow hooks, the water hooks of the plane, the
    /// clouds hook, the particle hook (empty without one), the grass hooks or the caustics hooks.
    fn hooks(&self, file: ModFile) -> String {
        match file {
            ModFile::Shadow => self.shadow_hooks.clone(),
            ModFile::Water => self.water_hooks.clone(),
            ModFile::Sky => self.sky_hooks.clone().unwrap_or_default(),
            ModFile::Particles => self.particle_hooks.clone().unwrap_or_default(),
            ModFile::Grass => self.grass_hooks.clone(),
            ModFile::Caustics => self.caustics_hooks.clone(),
        }
    }

    /// The shadow hooks for a home: the text joins the home's source after its library.
    pub fn shadow_hooks(&self) -> &str {
        &self.shadow_hooks
    }

    /// The water hooks for the plane of the water: the text joins the plane's source after its
    /// library and [`WATER_INTERFACE`].
    pub fn water_hooks(&self) -> &str {
        &self.water_hooks
    }

    /// The grass hooks for the grass: the text joins the grass shader after the shadow hooks.
    pub fn grass_hooks(&self) -> &str {
        &self.grass_hooks
    }

    /// The caustics hooks for the pass of the sea caustics: the text joins the pass's shader
    /// after [`CAUSTICS_INTERFACE`] and the library.
    pub fn caustics_hooks(&self) -> &str {
        &self.caustics_hooks
    }

    /// The water hooks of the plane for the debug view `water`: those of
    /// [`water_hooks`](Self::water_hooks) with the built-in colour hooks.
    #[cfg(test)]
    pub fn water_debug_hooks(&self) -> &str {
        &self.water_debug_hooks
    }

    /// The clouds hook of a file that defines it, for the world shader after
    /// [`SKY_INTERFACE`] and the library; [`None`] without one.
    #[cfg(test)]
    pub fn sky_hooks(&self) -> Option<&str> {
        self.sky_hooks.as_deref()
    }

    /// The particle hook of a file that defines it, for the world shader after
    /// [`PARTICLE_INTERFACE`] and the library; [`None`] without one.
    #[cfg(test)]
    pub fn particle_hooks(&self) -> Option<&str> {
        self.particle_hooks.as_deref()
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
        let homes = Homes {
            grass: grass_homes.to_vec(),
            ..Homes::default()
        };
        Self::of_files_with_homes(files, homes)
    }

    /// The core mods of `files` with only the homes of the caustics hooks.
    #[cfg(test)]
    pub fn of_files_with_caustics(files: &[(&str, &str)], caustics_homes: &[Home]) -> CoreMods {
        let homes = Homes {
            caustics: caustics_homes.to_vec(),
            ..Homes::default()
        };
        Self::of_files_with_homes(files, homes)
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
        let homes = Homes {
            shadow: shadow_homes.to_vec(),
            water: water_homes.to_vec(),
            sky: sky_homes.to_vec(),
            particles: particle_homes.to_vec(),
            ..Homes::default()
        };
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
/// (`XE Mod Shadow` with `XE Mod Shadow Data`), the water, the sky, the particles, the grass, or
/// the caustics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModFile {
    Shadow,
    Water,
    Sky,
    Particles,
    Grass,
    Caustics,
}

impl ModFile {
    const ALL: [ModFile; 6] = [
        ModFile::Shadow,
        ModFile::Water,
        ModFile::Sky,
        ModFile::Particles,
        ModFile::Grass,
        ModFile::Caustics,
    ];

    /// The name of the unit in a build marker and in `MGE_XE_CORE_MOD_FAULT`.
    fn key(self) -> &'static str {
        match self {
            ModFile::Shadow => "Shadow",
            ModFile::Water => "Water",
            ModFile::Sky => "Sky",
            ModFile::Particles => "Particles",
            ModFile::Grass => "Grass",
            ModFile::Caustics => "Caustics",
        }
    }

    fn of_key(key: &str) -> Option<ModFile> {
        ModFile::ALL
            .into_iter()
            .find(|file| file.key().eq_ignore_ascii_case(key.trim()))
    }

    /// The files of the unit, for the log.
    pub fn label(self) -> &'static str {
        match self {
            ModFile::Shadow => "XE Mod Shadow.wgsl (with XE Mod Shadow Data.wgsl)",
            ModFile::Water => "XE Mod Water.wgsl",
            ModFile::Sky => "XE Mod Sky.wgsl",
            ModFile::Particles => "XE Mod Particles.wgsl",
            ModFile::Grass => "XE Mod Grass.wgsl",
            ModFile::Caustics => "XE Mod Caustics.wgsl",
        }
    }

    /// The name of the unit's file with the hooks.
    pub fn file_name(self) -> &'static str {
        match self {
            ModFile::Shadow => "XE Mod Shadow.wgsl",
            other => other.label(),
        }
    }

    /// The world shader takes the hooks of the unit.
    pub fn in_world(self) -> bool {
        !matches!(self, ModFile::Water | ModFile::Grass | ModFile::Caustics)
    }
}

/// The texts of the files as the start read them.
#[derive(Clone, Default)]
struct Texts {
    shadow: Option<String>,
    shadow_data: Option<String>,
    water: Option<String>,
    sky: Option<String>,
    particles: Option<String>,
    grass: Option<String>,
    caustics: Option<String>,
}

impl Texts {
    fn without(&self, file: ModFile) -> Texts {
        let mut texts = self.clone();
        match file {
            ModFile::Shadow => {
                texts.shadow = None;
                texts.shadow_data = None;
            }
            ModFile::Water => texts.water = None,
            ModFile::Sky => texts.sky = None,
            ModFile::Particles => texts.particles = None,
            ModFile::Grass => texts.grass = None,
            ModFile::Caustics => texts.caustics = None,
        }
        texts
    }

    /// The text of the unit's file with the hooks: a build marker names it by this text.
    fn hook_text(&self, file: ModFile) -> Option<&str> {
        match file {
            ModFile::Shadow => self.shadow.as_deref(),
            ModFile::Water => self.water.as_deref(),
            ModFile::Sky => self.sky.as_deref(),
            ModFile::Particles => self.particles.as_deref(),
            ModFile::Grass => self.grass.as_deref(),
            ModFile::Caustics => self.caustics.as_deref(),
        }
    }
}

/// The homes of each file: the shaders that a file's hooks join, each with its check.
#[derive(Clone, Default)]
pub(crate) struct Homes {
    pub shadow: Vec<Home>,
    pub water: Vec<Home>,
    pub sky: Vec<Home>,
    pub particles: Vec<Home>,
    pub grass: Vec<Home>,
    pub caustics: Vec<Home>,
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

/// The fragment entry point of a pipeline that a plant of `MGE_XE_CORE_MOD_FAULT` breaks: no
/// module has it.
const PLANTED_ENTRY: &str = "fs_core_mod_fault_plant";

/// The fragment entry point `entry` of a home's pipeline, or [`PLANTED_ENTRY`] when the source
/// has the plant's line ([`nirender_wgpu::CORE_MOD_FAULT_PLANT`]).
pub(crate) fn fragment_entry(source: &str, entry: &'static str) -> &'static str {
    if source.contains(nirender_wgpu::CORE_MOD_FAULT_PLANT) {
        PLANTED_ENTRY
    } else {
        entry
    }
}

/// What a planted build does after its fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlantEnd {
    /// The fallback, as for a real fault.
    Fallback,
    /// The failed build stays: the null test of the fallback.
    Keep,
    /// The helper ends in the build, after the marker.
    Exit,
}

/// The plant of a test of the fallback (W317): `MGE_XE_CORE_MOD_FAULT=<file>[@<home>][:keep|:exit]`,
/// with `<file>` Shadow, Water, Sky, Particles, Grass or Caustics and `<home>` a home's name of the log
/// (`world shader`, `grass`, `water plane`, `water volume`, `caustics`). The homes of the file (or the one home) build its
/// hooks with a fragment entry point that the module lacks: the device refuses the pipeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Plant {
    file: ModFile,
    home: Option<String>,
    end: PlantEnd,
}

impl Plant {
    /// The plant of `MGE_XE_CORE_MOD_FAULT`, or [`None`].
    pub fn of_env() -> Option<Plant> {
        let text = std::env::var("MGE_XE_CORE_MOD_FAULT").ok()?;
        if text.trim() == "world key" {
            println!(
                "core mods: MGE_XE_CORE_MOD_FAULT plants a fault in the first world key, whatever the text (no core mod's)"
            );
            return None;
        }
        let plant = Plant::parse(&text);
        match &plant {
            Some(plant) => println!("core mods: MGE_XE_CORE_MOD_FAULT plants a fault: {plant:?}"),
            None => println!("core mods: MGE_XE_CORE_MOD_FAULT=`{text}` is not <file>[@<home>][:keep|:exit]"),
        }
        plant
    }

    fn parse(text: &str) -> Option<Plant> {
        let (rest, end) = match text.trim().rsplit_once(':') {
            Some((rest, "keep")) => (rest, PlantEnd::Keep),
            Some((rest, "exit")) => (rest, PlantEnd::Exit),
            Some(_) => return None,
            None => (text.trim(), PlantEnd::Fallback),
        };
        let (file, home) = match rest.split_once('@') {
            Some((file, home)) => (file, Some(home.trim().to_string())),
            None => (rest, None),
        };
        Some(Plant {
            file: ModFile::of_key(file)?,
            home,
            end,
        })
    }

    fn plants(&self, file: ModFile, home: &str) -> bool {
        self.file == file && self.home.as_deref().is_none_or(|planted| planted == home)
    }
}

/// The hooks of the world shader: the shadow hooks (the built-ins without a file), and the
/// clouds hook and the particle hook of files that define them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorldHooks {
    pub shadow: String,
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
    plant: Option<Plant>,
    /// The problems for the debug overlay.
    problems: Vec<String>,
    /// A home dropped a file that the world shader has: the world takes a new text.
    world_changed: bool,
}

impl Session {
    /// The hooks of `file` for `home`, with the plant's line when it plants there.
    fn hooks_for(&self, file: ModFile, home: &str) -> String {
        self.hooks_in(&self.mods, file, home)
    }

    /// The hooks of `file` in `mods` for `home`. The plant's line goes only on the hooks of a
    /// file that `mods` uses: the built-in hooks of a dropped file never take it.
    fn hooks_in(&self, mods: &CoreMods, file: ModFile, home: &str) -> String {
        let hooks = mods.hooks(file);
        let planted = mods.uses(file) && self.plant.as_ref().is_some_and(|plant| plant.plants(file, home));
        if planted {
            format!("{}\n{hooks}", nirender_wgpu::CORE_MOD_FAULT_PLANT)
        } else {
            hooks
        }
    }

    /// The hooks of the world shader in `mods`, with the plant's line where it plants.
    fn world_hooks_in(&self, mods: &CoreMods) -> WorldHooks {
        let optional = |file: ModFile| mods.uses(file).then(|| self.hooks_in(mods, file, WORLD_HOME));
        WorldHooks {
            shadow: self.hooks_in(mods, ModFile::Shadow, WORLD_HOME),
            sky: optional(ModFile::Sky),
            particles: optional(ModFile::Particles),
        }
    }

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
    pub fn new(mods: CoreMods, markers: BuildMarkers, plant: Option<Plant>) -> Shared {
        let problems = mods.problems.clone();
        Shared(Arc::new(Mutex::new(Session {
            mods,
            markers,
            plant,
            problems,
            world_changed: false,
        })))
    }

    /// The build markers of the session, for a load of the files again.
    pub fn markers(&self) -> BuildMarkers {
        self.session().markers.clone()
    }

    /// The core-mod files were read again (`mge.reloadDistantLand`, W426): the session takes
    /// `mods` and their problems, and the world shader takes a new text. The markers and the
    /// plant stay. Each home takes the new hooks at its next build.
    pub fn reload(&self, mods: CoreMods) {
        let mut session = self.session();
        session.problems = mods.problems.clone();
        session.mods = mods;
        session.world_changed = true;
    }

    /// The built-in hooks, with no marker and no plant.
    pub fn built_in() -> Shared {
        Shared::new(CoreMods::built_in(), BuildMarkers::default(), None)
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// [`CoreMods::shadow_hooks`] of the session now.
    pub fn shadow_hooks(&self) -> String {
        self.session().mods.shadow_hooks.clone()
    }

    pub fn shadow_values(&self) -> ShadowValues {
        self.session().mods.shadow_values
    }

    /// The water hooks of the plane for the debug view `water`, of the session now: the file's
    /// hooks with the built-in colour hooks ([`water_debug_hooks`]).
    pub fn water_debug_hooks(&self) -> String {
        self.session().mods.water_debug_hooks.clone()
    }

    /// The session has a clouds hook.
    pub fn has_sky_hooks(&self) -> bool {
        self.session().mods.sky_hooks.is_some()
    }

    /// The session has a particle hook.
    pub fn has_particle_hooks(&self) -> bool {
        self.session().mods.particle_hooks.is_some()
    }

    /// The session has a caustics hook: the pass of the sea caustics then runs also when the
    /// built-in caustics are off.
    pub fn has_caustics_hooks(&self) -> bool {
        self.session().mods.uses(ModFile::Caustics)
    }

    /// The problems for the debug overlay.
    pub fn problems(&self) -> Vec<String> {
        self.session().problems.clone()
    }

    /// The hooks of the world shader now, with the plant's line where it plants.
    pub fn world_hooks(&self) -> WorldHooks {
        let session = self.session();
        session.world_hooks_in(&session.mods)
    }

    /// The units in the world shader now.
    pub fn world_files(&self) -> Vec<ModFile> {
        let session = self.session();
        ModFile::ALL
            .into_iter()
            .filter(|file| file.in_world() && session.mods.uses(*file))
            .collect()
    }

    /// The hooks of the world shader without the units `dropped`, with the plant's line where
    /// it plants.
    pub fn world_hooks_without(&self, dropped: &[ModFile]) -> WorldHooks {
        let session = self.session();
        let mut mods = None::<CoreMods>;
        for file in dropped {
            mods = Some(mods.as_ref().unwrap_or(&session.mods).without(*file));
        }
        session.world_hooks_in(mods.as_ref().unwrap_or(&session.mods))
    }

    /// The plant keeps a failed build of `home`: the null test of the fallback.
    pub fn plant_keeps(&self, home: &str) -> bool {
        let session = self.session();
        session.plant.as_ref().is_some_and(|plant| {
            plant.end == PlantEnd::Keep && ModFile::ALL.into_iter().any(|file| plant.plants(file, home))
        })
    }

    /// Writes the marker of the world shader for the units `files` (none: no marker). The plant's
    /// `:exit` for one of them in the world shader ends the helper here, after the marker.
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
        let exits = session
            .plant
            .as_ref()
            .is_some_and(|plant| plant.end == PlantEnd::Exit && files.iter().any(|file| plant.plants(*file, WORLD_HOME)));
        if exits {
            println!("core mods: MGE_XE_CORE_MOD_FAULT ends the helper in the build of the {WORLD_HOME}");
            std::process::exit(3);
        }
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
        let (hooks, used, end) = {
            let session = self.session();
            let used: Vec<ModFile> = files.iter().copied().filter(|file| session.mods.uses(*file)).collect();
            if used.is_empty() {
                let hooks: Vec<String> = files.iter().map(|file| session.mods.hooks(*file)).collect();
                drop(session);
                return make(&hooks);
            }
            let marked: Vec<(ModFile, String)> = used
                .iter()
                .map(|file| (*file, session.mods.texts.hook_text(*file).unwrap_or_default().to_string()))
                .collect();
            session.markers.write(home, &marked);
            let end = session
                .plant
                .as_ref()
                .filter(|plant| used.iter().any(|file| plant.plants(*file, home)))
                .map(|plant| plant.end);
            let hooks: Vec<String> = files.iter().map(|file| session.hooks_for(*file, home)).collect();
            (hooks, used, end)
        };
        if end == Some(PlantEnd::Exit) {
            println!("core mods: MGE_XE_CORE_MOD_FAULT ends the helper in the build of the {home}");
            std::process::exit(3);
        }
        let (made, error) = nirender_wgpu::gpu::guarded(device, || make(&hooks));
        let Some(error) = error else {
            self.session().markers.remove(home);
            return made;
        };
        let labels = used.iter().map(|file| file.label()).collect::<Vec<_>>().join(" and ");
        if end == Some(PlantEnd::Keep) {
            println!("core mods: the {home} failed with {labels} ({error}); MGE_XE_CORE_MOD_FAULT keeps it");
            self.session().markers.remove(home);
            return made;
        }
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
                files.iter().map(|file| session.hooks_in(&without, *file, home)).collect()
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

/// The home names in a marker, in the log and in `MGE_XE_CORE_MOD_FAULT`.
pub(crate) const WORLD_HOME: &str = "world shader";
pub(crate) const GRASS_HOME: &str = "grass";
pub(crate) const WATER_PLANE_HOME: &str = "water plane";
pub(crate) const WATER_VOLUME_HOME: &str = "water volume";
pub(crate) const CAUSTICS_HOME: &str = "caustics";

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
        let header = header(text, &["values"]).map_err(fail)?;
        if let Some((_, line)) = header.iter().find(|(key, _)| *key == "values") {
            values = ShadowValues::parse(line).map_err(fail)?;
            values_line = Some(line.clone());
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
    if defines(text, SHADOW_DELTA) {
        return Err(("Shadow", SHADOW_DELTA_DROPPED.to_string()));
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
    header(text, &[])?;
    let defined = rules(text, hooks, library, library_names)?;
    let mut joined = hook_text(hooks, &defined, text);
    joined.push_str(tail);
    for home in homes {
        (home.check)(&joined).map_err(|problem| format!("the {} fails with it: {problem}", home.name))?;
    }
    Ok((joined, defined))
}

/// The `//! key: value` lines at the start of a file, with blank lines between them: the first
/// is the interface, the others are keys of `allowed`. A `//!` line after the first line of
/// code is an error, so that no value is lost without a word.
fn header(text: &str, allowed: &[&str]) -> Result<Vec<(String, String)>, String> {
    let mut rest = text
        .lines()
        .map(str::trim)
        .skip_while(|line| line.is_empty())
        .filter(|line| !line.is_empty())
        .peekable();
    let mut header_lines = Vec::new();
    while let Some(line) = rest.next_if(|line| line.starts_with("//!")) {
        header_lines.push(&line[3..]);
    }
    if let Some(late) = rest.find(|line| line.starts_with("//!")) {
        return Err(format!("the line `{late}` comes after the code: the `//!` lines come first"));
    }
    let mut lines = header_lines.into_iter();
    let interface = lines
        .next()
        .and_then(|line| line.split_once(':'))
        .filter(|(key, _)| key.trim() == "interface")
        .map(|(_, value)| value.trim().to_string());
    match interface {
        None => return Err(format!("no line `//! interface: {INTERFACE}` at its start")),
        Some(value) if value != INTERFACE => return Err(format!("the interface `{value}` is not {INTERFACE}")),
        Some(_) => {}
    }
    let mut keys = Vec::new();
    for line in lines {
        let Some((key, value)) = line.split_once(':') else {
            return Err(format!("the line `//!{line}` has no `key: value`"));
        };
        let key = key.trim();
        if !allowed.contains(&key) {
            return Err(format!("the key `{key}` is not known in this file"));
        }
        keys.push((key.to_string(), value.trim().to_string()));
    }
    Ok(keys)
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
                    "the hook `{name}` takes ({}) and gives {result}; interface 1 has ({}) -> {}",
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
/// hook. For the test that a shader without hooks names none of them.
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
mod tests {
    use super::*;
    use nirender_wgpu::objects::Create;
    use std::collections::HashMap;

    /// A home with a library that reads a texture, and an entry point that calls the shadow of
    /// the cascades (and so the hook).
    const TEST_HOME: &str = "
@group(0) @binding(0) var map: texture_2d<f32>;
@group(0) @binding(1) var map_sampler: sampler;
@group(0) @binding(2) var<uniform> esm: vec4f;
fn shadow_map_depth(cascade: u32, uv: vec2f) -> f32 {
    return textureSampleLevel(map, map_sampler, shadow_atlas_uv(cascade, uv), 0.0).r;
}
fn shadow_texel() -> f32 { return esm.w; }
fn shadow_esm_scale() -> f32 { return esm.z; }
fn shadow_esm_values() -> vec2f { return esm.xy; }
fn shadow_depth_range(cascade: u32) -> f32 { return 1.0 + f32(cascade); }
fn shadow_slice_end(cascade: u32) -> f32 { return 1000.0 * f32(cascade + 1u); }
fn shadow_place(cascade: u32, p: vec4f) -> vec3f { return p.xyz; }
@fragment fn fs(@location(0) s0: vec3f, @location(1) s1: vec3f) -> @location(0) vec4f {
    return vec4f(shadow_of_cascades(s0.z, vec4f(s1, 1.0)));
}
";

    fn test_home(hooks: &str) -> Result<(), String> {
        crate::renderer::shader_check::check("test home", &format!("{TEST_HOME}{hooks}")).map(|_| ())
    }

    fn failing_home(_hooks: &str) -> Result<(), String> {
        Err("a planted failure".to_string())
    }

    const HOMES: [Home; 1] = [Home {
        name: "test home",
        check: test_home,
    }];

    fn mods_of(files: &[(&str, &str)], homes: &[Home]) -> CoreMods {
        let files: HashMap<String, String> = files
            .iter()
            .map(|(name, text)| (format!("{FOLDER}/XE Mod {name}"), text.to_string()))
            .collect();
        mods_with_markers(files, homes, &BuildMarkers::default())
    }

    fn mods_with_markers(files: HashMap<String, String>, homes: &[Home], markers: &BuildMarkers) -> CoreMods {
        let homes = Homes {
            shadow: homes.to_vec(),
            ..Homes::default()
        };
        CoreMods::read(&|path| files.get(path).map(|text| text.as_bytes().to_vec()), homes, markers)
    }

    fn header_line() -> String {
        format!("//! interface: {INTERFACE}\n")
    }

    #[test]
    fn the_built_in_hooks_are_valid_in_a_home() {
        test_home(CoreMods::built_in().shadow_hooks()).unwrap();
        let mods = mods_of(&[], &HOMES);
        assert_eq!(mods.shadow_hooks(), CoreMods::built_in().shadow_hooks());
        assert_eq!(
            mods.report(),
            [format!("core mods: none used (Data Files/{FOLDER}, interface {INTERFACE})")]
        );
    }

    #[test]
    fn a_copy_of_the_built_ins_is_used_whole() {
        let file = format!("{}{}", header_line(), shadow_esm());
        let mods = mods_of(&[("Shadow.wgsl", &file)], &HOMES);
        // The hook comes from the file: no built-in is joined, only the shadow of the cascades.
        assert_eq!(mods.shadow_hooks(), format!("{file}{}", cascades()));
        assert_eq!(
            mods.report(),
            [format!("core mods: XE Mod Shadow.wgsl (shadow_esm) (interface {INTERFACE})")]
        );
    }

    #[test]
    fn a_file_with_a_helper_of_its_own_is_used() {
        let file = format!(
            "{}fn mod_half(x: f32) -> f32 {{ return 0.5 * x; }}\nfn shadow_esm(dz: f32) -> f32 {{ return mod_half(1.0); }}\n",
            header_line()
        );
        let mods = mods_of(&[("Shadow.wgsl", &file)], &HOMES);
        assert_eq!(mods.shadow_hooks(), format!("{file}{}", cascades()));
        assert!(
            mods.report()[0].contains("XE Mod Shadow.wgsl (shadow_esm)"),
            "{:?}",
            mods.report()
        );
    }

    /// Each rule drops the file with its reason, and the built-ins stay.
    #[test]
    fn a_file_that_breaks_a_rule_is_dropped_with_its_reason() {
        let cases = [
            (
                "fn shadow_esm(dz: f32) -> f32 { return 0.0; }\n".to_string(),
                "no line `//! interface: mge-xe-core 1` at its start",
            ),
            (
                "//! interface: mge-xe-core 2\n".to_string(),
                "the interface `mge-xe-core 2` is not mge-xe-core 1",
            ),
            (
                format!("{}//! values: shade = 1\n", header_line()),
                "the key `values` is not known in this file",
            ),
            (
                format!("{}@group(3) @binding(0) var<uniform> mod_u: vec4f;\n", header_line()),
                "the variable `mod_u` outside a function",
            ),
            (
                format!("{}var<private> mod_p: f32;\n", header_line()),
                "the variable `mod_p` outside a function",
            ),
            (
                format!(
                    "{}@fragment fn mod_fs() -> @location(0) vec4f {{ return vec4f(1.0); }}\n",
                    header_line()
                ),
                "the entry point `mod_fs`",
            ),
            (
                format!("{}fn helper() -> f32 {{ return 1.0; }}\n", header_line()),
                "the function `helper`",
            ),
            (format!("{}struct Light {{ x: f32 }}\n", header_line()), "the struct `Light`"),
            (format!("{}const SCALE: f32 = 2.0;\n", header_line()), "the constant `SCALE`"),
            (
                format!("{}fn shadow_esm(dz: f32, x: f32) -> f32 {{ return 0.0; }}\n", header_line()),
                "the hook `shadow_esm` takes (f32, f32) and gives f32; interface 1 has (f32) -> f32",
            ),
            (
                format!(
                    "{}fn shadow_delta(s0: vec3f, s1: vec3f) -> vec2f {{ return vec2f(0.0); }}\n",
                    header_line()
                ),
                SHADOW_DELTA_DROPPED,
            ),
            (
                format!("{}fn shadow_esm(dz: f32) -> f32 {{ return no_such(dz); }}\n", header_line()),
                "no_such",
            ),
        ];
        for (file, reason) in cases {
            let mods = mods_of(&[("Shadow.wgsl", &file)], &HOMES);
            assert_eq!(mods.shadow_hooks(), CoreMods::built_in().shadow_hooks(), "{file}");
            assert!(
                mods.report()[0].starts_with("core mod: XE Mod Shadow.wgsl: ") && mods.report()[0].contains(reason),
                "{file}: {:?}",
                mods.report()
            );
            assert!(
                mods.report()[0].ends_with("; the built-in shadow is used"),
                "{:?}",
                mods.report()
            );
            assert!(mods.report()[1].starts_with("core mods: none used"), "{:?}", mods.report());
        }
    }

    #[test]
    fn a_file_that_a_home_refuses_is_dropped() {
        let file = format!("{}{}", header_line(), shadow_esm());
        let homes = [
            Home {
                name: "test home",
                check: test_home,
            },
            Home {
                name: "grass",
                check: failing_home,
            },
        ];
        let mods = mods_of(&[("Shadow.wgsl", &file)], &homes);
        assert_eq!(mods.shadow_hooks(), CoreMods::built_in().shadow_hooks());
        assert!(
            mods.report()[0].contains("the grass fails with it: a planted failure"),
            "{:?}",
            mods.report()
        );
    }

    #[test]
    fn the_values_of_shadow_data_replace_the_built_in_ones() {
        let data = format!("{}//! values: shade = 0.8, shade_color = 1 0.5 0.25\n", header_line());
        let mods = mods_of(&[("Shadow Data.wgsl", &data)], &HOMES);
        let values = mods.shadow_values;
        assert_eq!((values.shade, values.shade_color), (0.8, [1.0, 0.5, 0.25]));
        assert_eq!((values.esm_c, values.esm_bias), (shadow::ESM_C, shadow::ESM_BIAS));
        assert_eq!(values.shade(), [1.0, 0.5, 0.25, 0.8]);
        assert_eq!(values.esm(0.5), [shadow::ESM_C, shadow::ESM_BIAS, shadow::ESM_SCALE, 0.5]);
        assert_eq!(mods.shadow_hooks(), CoreMods::built_in().shadow_hooks());
        assert!(
            mods.report()[0].contains("XE Mod Shadow Data.wgsl (shade = 0.8, shade_color = 1 0.5 0.25)"),
            "{:?}",
            mods.report()
        );
    }

    /// A Shadow file that defines `shadow_delta` of interface 1 is dropped with its Shadow Data
    /// file, and the log gives the reason (W437 step 2: the cascades do not call it). A Shadow
    /// file with only `shadow_esm` loads with its Shadow Data file.
    #[test]
    fn a_shadow_file_with_shadow_delta_is_dropped_with_its_data_file() {
        let data = format!("{}//! values: shade = 0.5\n", header_line());
        let delta = format!(
            "{}fn shadow_delta(s0: vec3f, s1: vec3f) -> f32 {{ return 1.0; }}\n{}",
            header_line(),
            shadow_esm()
        );
        let mods = mods_of(&[("Shadow.wgsl", &delta), ("Shadow Data.wgsl", &data)], &HOMES);
        assert_eq!(mods.shadow_values, ShadowValues::default());
        assert_eq!(mods.shadow_hooks(), CoreMods::built_in().shadow_hooks());
        assert_eq!(
            mods.report()[0],
            format!(
                "core mod: XE Mod Shadow.wgsl: {SHADOW_DELTA_DROPPED}; the built-in shadow is used; XE Mod Shadow Data.wgsl is dropped with it"
            )
        );
        assert!(mods.report()[1].starts_with("core mods: none used"), "{:?}", mods.report());
        // The null: the same files without `shadow_delta` load.
        let esm_only = format!("{}{}", header_line(), shadow_esm());
        let mods = mods_of(&[("Shadow.wgsl", &esm_only), ("Shadow Data.wgsl", &data)], &HOMES);
        assert_eq!(mods.shadow_values.shade, 0.5);
        assert_eq!(mods.shadow_hooks(), format!("{esm_only}{}", cascades()));
        assert!(
            mods.report()[0].contains("XE Mod Shadow.wgsl (shadow_esm)")
                && mods.report()[0].contains("XE Mod Shadow Data.wgsl (shade = 0.5)"),
            "{:?}",
            mods.report()
        );
    }

    /// A bad value drops Shadow Data and the Shadow file with it; a bad Shadow file drops the
    /// values of Shadow Data too.
    #[test]
    fn shadow_and_shadow_data_fall_back_together() {
        let good_data = format!("{}//! values: shade = 0.8\n", header_line());
        let good_shadow = format!("{}{}", header_line(), shadow_esm());
        for (shadow_file, data, reason) in [
            (
                good_shadow.clone(),
                format!("{}//! values: shade = dark\n", header_line()),
                "XE Mod Shadow Data.wgsl: `dark` of the value shade is not a number",
            ),
            (
                good_shadow.clone(),
                format!("{}//! values: depth = 1\n", header_line()),
                "the value `depth` is not known",
            ),
            (
                good_shadow.clone(),
                format!("{}//! values: shade_color = 1 1\n", header_line()),
                "the value shade_color has 2 numbers, not 3",
            ),
            (
                good_shadow.clone(),
                format!("{}//! values: shade = 0\n", header_line()),
                "the value shade = 0 is out of its range: 0.01 or more",
            ),
            (
                good_shadow.clone(),
                format!("{}//! values: shade_color = 1 2 0\n", header_line()),
                "the value shade_color = 1 2 0 is out of its range: 0 to 1 in each number",
            ),
            (
                good_shadow.clone(),
                format!("{}//! values: esm_c = 88.5\n", header_line()),
                "the value esm_c = 88.5 is out of its range: above 0, at most 88",
            ),
            (
                good_shadow.clone(),
                format!(
                    "{}//! values: shade = 0.8\nfn mod_x() {{}}\nfn shadow_esm(dz: f32) -> f32 {{ return dz; }}\n",
                    header_line()
                ),
                "XE Mod Shadow Data.wgsl: the function `shadow_esm`",
            ),
            (
                format!("{}fn helper() {{}}\n", header_line()),
                good_data.clone(),
                "XE Mod Shadow.wgsl: the function `helper`",
            ),
        ] {
            let mods = mods_of(&[("Shadow.wgsl", &shadow_file), ("Shadow Data.wgsl", &data)], &HOMES);
            assert_eq!(mods.shadow_values, ShadowValues::default(), "{reason}");
            assert_eq!(mods.shadow_hooks(), CoreMods::built_in().shadow_hooks(), "{reason}");
            assert!(
                mods.report()[0].contains(reason) && mods.report()[0].ends_with("is dropped with it"),
                "{reason}: {:?}",
                mods.report()
            );
        }
    }

    #[test]
    fn an_fx_file_without_its_wgsl_is_named() {
        let sky = header_line();
        let mods = mods_of(
            &[
                ("Water.fx", "technique T {}"),
                ("Sky.fx", "technique T {}"),
                ("Sky.wgsl", &sky),
            ],
            &HOMES,
        );
        assert_eq!(
            mods.report()[0],
            "core mod: XE Mod Water.fx is for Direct3D 9; the wgpu renderer reads XE Mod Water.wgsl, and there is none"
        );
        assert_eq!(mods.report().len(), 2, "{:?}", mods.report());
        assert!(mods.report()[1].contains("XE Mod Sky.wgsl (no hook)"), "{:?}", mods.report());
        assert!(mods.sky_hooks().is_none());
    }

    /// Blank lines between the `//!` lines keep the values; a `//!` line after the code drops
    /// the file with a word; a byte order mark before the first line is not read.
    #[test]
    fn the_header_takes_blank_lines_and_a_byte_order_mark() {
        let data = format!("\n{}\n//! values: shade = 0.8\n", header_line());
        let mods = mods_of(&[("Shadow Data.wgsl", &data)], &HOMES);
        assert_eq!(mods.shadow_values.shade, 0.8, "{:?}", mods.report());
        let late = format!("{}fn mod_x() {{}}\n//! values: shade = 0.8\n", header_line());
        let mods = mods_of(&[("Shadow Data.wgsl", &late)], &HOMES);
        assert_eq!(mods.shadow_values, ShadowValues::default());
        assert!(
            mods.report()[0].contains("the line `//! values: shade = 0.8` comes after the code"),
            "{:?}",
            mods.report()
        );
        let marked = format!("\u{feff}{}//! values: shade = 0.8\n", header_line());
        let mods = mods_of(&[("Shadow Data.wgsl", &marked)], &HOMES);
        assert_eq!(mods.shadow_values.shade, 0.8, "{:?}", mods.report());
        let marked = format!("\u{feff}{}{}", header_line(), shadow_esm());
        let mods = mods_of(&[("Shadow.wgsl", &marked)], &HOMES);
        assert!(
            !mods.shadow_hooks().contains('\u{feff}') && mods.report()[0].contains("XE Mod Shadow.wgsl (shadow_esm)"),
            "{:?}",
            mods.report()
        );
    }

    #[test]
    fn a_declaration_is_found_outside_comments_and_by_its_whole_name() {
        assert!(defines("fn shadow_esm(dz: f32) -> f32", "shadow_esm"));
        assert!(defines("  fn   shadow_esm (dz: f32)", "shadow_esm"));
        assert!(!defines("// fn shadow_esm(dz: f32)", "shadow_esm"));
        assert!(!defines("fn shadow_esm_values() -> vec2f", "shadow_esm"));
        assert!(!defines("fn mod_shadow_esm(dz: f32)", "shadow_esm"));
        assert!(!defines("let x = shadow_esm(dz);", "shadow_esm"));
    }

    /// The names of each library are those that its declarations declare.
    #[test]
    fn the_library_names_match_its_declarations() {
        let module = naga::front::wgsl::parse_str(SHADOW_LIBRARY).unwrap();
        let names: Vec<&str> = module
            .functions
            .iter()
            .filter_map(|(_, function)| function.name.as_deref())
            .collect();
        assert_eq!(names, SHADOW_LIBRARY_NAMES);
        let module = naga::front::wgsl::parse_str(&format!("{WATER_INTERFACE}{WATER_LIBRARY}")).unwrap();
        let mut names: Vec<&str> = module
            .functions
            .iter()
            .filter_map(|(_, function)| function.name.as_deref())
            .collect();
        names.extend(["WaterPixel", "WaterVertex"]);
        assert_eq!(names, WATER_LIBRARY_NAMES);
    }

    /// A water file that colours the plane one colour and calls the built-in normal, which it
    /// lacks: the marker of the tests of the plane and of the other water modules.
    pub(crate) fn marker_water_file() -> String {
        format!(
            "{}fn water_color(p: WaterPixel) -> vec4f {{\n    return vec4f(mod_marker(water_normal(p.texcoords, p.distance, p.world.xy)), 1.0);\n}}\nfn mod_marker(normal: vec3f) -> vec3f {{\n    return vec3f(0.123, 0.0, 0.0) + 0.0 * normal;\n}}\n",
            header_line()
        )
    }

    #[test]
    fn a_water_file_joins_the_plane_with_the_built_ins_it_lacks() {
        let file = marker_water_file();
        let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &HOMES, &[], &[]);
        assert_eq!(
            mods.water_hooks(),
            format!(
                "{}{}{}{file}",
                super::super::water::water_vertex(),
                super::super::water::water_normal(),
                super::super::water::underwater_color()
            )
        );
        assert_eq!(mods.shadow_hooks(), CoreMods::built_in().shadow_hooks());
        assert!(
            mods.report()
                .iter()
                .any(|line| line.contains("XE Mod Water.wgsl (water_color)")),
            "{:?}",
            mods.report()
        );
        assert!(
            mods.report()
                .iter()
                .any(|line| line.contains("the water volumes and the dry spaces keep the built-in water")),
            "{:?}",
            mods.report()
        );
        assert!(
            mods.report()
                .iter()
                .any(|line| line.contains("the debug view water shows the terms of the built-in colour")),
            "{:?}",
            mods.report()
        );
        // The debug view: the built-in colour hooks, and the file's colour under another name.
        let debug = mods.water_debug_hooks();
        assert_eq!(debug.matches("fn water_color(").count(), 1);
        assert!(debug.contains(super::super::water::water_color()) && debug.contains("fn mod_replaced_water_color("));
        assert!(debug.contains(super::super::water::underwater_color()) && debug.contains("fn mod_marker("));
        assert_eq!(CoreMods::built_in().water_debug_hooks(), CoreMods::built_in().water_hooks());
    }

    /// A file's colour hooks give way to the built-ins in the debug text; its normal stays.
    #[test]
    fn the_debug_text_of_a_water_file_keeps_its_normal() {
        let text = "fn water_normal(a: vec4f, b: f32, c: vec2f) -> vec3f { return vec3f(0.0, 0.0, 1.0); }\nfn  underwater_color (p: WaterPixel) -> vec4f { return water_color(p); }\n";
        let debug = water_debug_hooks(text, &["water_normal", "underwater_color"]);
        assert!(!debug.contains(super::super::water::water_normal()));
        assert!(debug.contains("fn water_normal(a: vec4f"));
        assert!(debug.contains("fn mod_replaced_underwater_color (p: WaterPixel)"));
        assert!(
            debug.contains(super::super::water::water_color()) && debug.contains(super::super::water::underwater_color())
        );
        // Only a definition is renamed: a call, a longer name and a comment word stay.
        assert_eq!(
            rename_definition(
                "fn water_color2() {} let x = water_color(p); // fn water_color(",
                "water_color"
            ),
            "fn water_color2() {} let x = water_color(p); // fn mod_replaced_water_color("
        );
        assert_eq!(rename_definition("fnwater_color(", "water_color"), "fnwater_color(");
    }

    #[test]
    fn a_water_file_that_breaks_a_rule_is_dropped() {
        for (file, reason) in [
            (
                format!(
                    "{}fn water_color(p: WaterPixel) -> vec3f {{ return vec3f(0.0); }}\n",
                    header_line()
                ),
                "the hook `water_color` takes (WaterPixel) and gives vec3<f32>",
            ),
            (format!("{}struct WaterPixel {{ x: f32 }}\n", header_line()), "WaterPixel"),
            (
                format!(
                    "{}fn water_color(p: WaterPixel) -> vec4f {{ return vec4f(water.sky_col.rgb, 1.0); }}\n",
                    header_line()
                ),
                "water",
            ),
        ] {
            let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &HOMES, &[], &[]);
            assert_eq!(mods.water_hooks(), CoreMods::built_in().water_hooks(), "{file}");
            assert!(
                mods.report()[0].starts_with("core mod: XE Mod Water.wgsl: ")
                    && mods.report()[0].contains(reason)
                    && mods.report()[0].ends_with("; the built-in water is used"),
                "{file}: {:?}",
                mods.report()
            );
        }
    }

    #[test]
    fn a_hook_is_declared_by_its_signature() {
        assert_eq!(
            declaration(&WATER_HOOKS[2]),
            "fn water_color(a0: WaterPixel) -> vec4<f32> { return vec4<f32>(); }\n"
        );
        assert_eq!(
            declaration(&WATER_HOOKS[0]),
            "fn water_vertex(a0: vec3<f32>) -> WaterVertex { return WaterVertex(); }\n"
        );
        assert_eq!(
            declaration(&SHADOW_HOOKS[0]),
            "fn shadow_esm(a0: f32) -> f32 { return f32(); }\n"
        );
    }

    #[test]
    fn a_plant_names_its_file_its_home_and_its_end() {
        let plant = |file, home: Option<&str>, end| Plant {
            file,
            home: home.map(str::to_string),
            end,
        };
        assert_eq!(Plant::parse("Sky"), Some(plant(ModFile::Sky, None, PlantEnd::Fallback)));
        assert_eq!(
            Plant::parse(" water@water plane:exit "),
            Some(plant(ModFile::Water, Some(WATER_PLANE_HOME), PlantEnd::Exit))
        );
        assert_eq!(
            Plant::parse("Shadow@grass:keep"),
            Some(plant(ModFile::Shadow, Some(GRASS_HOME), PlantEnd::Keep))
        );
        for wrong in ["", "Fog", "Sky:stop", "@grass"] {
            assert_eq!(Plant::parse(wrong), None, "{wrong}");
        }
        let grass = Plant::parse("Shadow@grass").unwrap();
        assert!(grass.plants(ModFile::Shadow, GRASS_HOME));
        assert!(!grass.plants(ModFile::Shadow, WORLD_HOME) && !grass.plants(ModFile::Sky, GRASS_HOME));
        assert!(Plant::parse("Shadow").unwrap().plants(ModFile::Shadow, WORLD_HOME));
    }

    /// A reload (`mge.reloadDistantLand`) gives the session the new hooks and their problems,
    /// and the world a new text; the plant stays. The null: before the reload, the session has
    /// the old hooks and no change of the world.
    #[test]
    fn a_reload_gives_the_new_hooks_and_problems_and_keeps_the_plant() {
        let shared = Shared::new(
            mods_of(&[], &HOMES),
            BuildMarkers::default(),
            Plant::parse("Shadow@grass:keep"),
        );
        assert_eq!(shared.shadow_hooks(), CoreMods::built_in().shadow_hooks());
        assert!(shared.problems().is_empty());
        assert!(!shared.take_world_changed());
        // Every clone sees a reload: the statics and the water hold one.
        let other = shared.clone();

        // A file that breaks a rule is dropped, and the built-ins stay. The problems of the load
        // (the drops by a build marker) replace those of the session.
        let mut broken = mods_of(&[("Shadow.wgsl", "fn shadow_esm(dz: f32) -> f32 { return 0.0; }\n")], &HOMES);
        assert!(!broken.uses(ModFile::Shadow));
        broken.problems = vec!["core mod: a drop of the load".to_string()];
        shared
            .session()
            .problems
            .push("core mod: a drop of the first build".to_string());
        shared.reload(broken);
        assert_eq!(other.shadow_hooks(), CoreMods::built_in().shadow_hooks());
        assert_eq!(other.problems(), ["core mod: a drop of the load"]);
        assert!(other.take_world_changed());

        // The file fixed: its hooks, and no problem.
        let file = format!("{}{}", header_line(), shadow_esm());
        shared.reload(mods_of(&[("Shadow.wgsl", &file)], &HOMES));
        assert_eq!(other.shadow_hooks(), format!("{file}{}", cascades()));
        assert!(other.problems().is_empty());
        assert!(other.take_world_changed());
        assert!(shared.plant_keeps(GRASS_HOME));
    }

    /// No build marker goes into the folder of `MGE_XE_CORE_MODS_DIR`. The null: a marker folder
    /// that is another folder stays.
    #[test]
    fn the_markers_stay_out_of_the_folder_of_the_core_mods() {
        let folder = std::env::temp_dir().join(format!("core-mods-apart-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let other = folder.join("markers");

        assert_eq!(BuildMarkers::in_folder(&folder).apart_from(Some(&folder)).folder, None);
        assert_eq!(
            BuildMarkers::in_folder(&other).apart_from(Some(&folder)).folder,
            Some(other.clone())
        );
        assert_eq!(BuildMarkers::in_folder(&other).apart_from(None).folder, Some(other));
        std::fs::remove_dir(&folder).unwrap();
    }

    /// The plant marks the hooks of the world only while the file is in use: the text without the
    /// planted file, and the world after the file is dropped, have the built-in hooks with no plant
    /// (live run R2 of 2026-11-16 failed again on the planted built-in hooks). The null: the text
    /// with the file has the plant.
    #[test]
    fn the_world_without_the_planted_file_has_no_plant() {
        let shadow = format!("{}{}", header_line(), shadow_esm());
        let files: HashMap<String, String> = [(format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow)].into();
        let shared = Shared::new(
            mods_with_markers(files, &HOMES, &BuildMarkers::default()),
            BuildMarkers::default(),
            Plant::parse("Shadow@world shader"),
        );
        let built_in = CoreMods::built_in().shadow_hooks().to_string();

        assert!(shared.world_hooks().shadow.starts_with(nirender_wgpu::CORE_MOD_FAULT_PLANT));
        assert_eq!(shared.world_hooks_without(&[ModFile::Shadow]).shadow, built_in);

        shared.world_held(&[ModFile::Shadow], "planted");
        assert_eq!(shared.world_hooks().shadow, built_in);
    }

    /// Without `MGE_XE_CORE_MOD_FAULT` there is no plant, and no text of the world has the plant's
    /// line, with the file in use or without it. The null is
    /// [`the_world_without_the_planted_file_has_no_plant`]: the same file with the plant has it.
    #[test]
    fn without_the_switch_no_text_has_the_plant() {
        assert!(
            std::env::var_os("MGE_XE_CORE_MOD_FAULT").is_none(),
            "the test runs without the switch"
        );
        assert_eq!(Plant::of_env(), None);

        let shadow = format!("{}{}", header_line(), shadow_esm());
        let files: HashMap<String, String> = [(format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone())].into();
        let shared = Shared::new(
            mods_with_markers(files, &HOMES, &BuildMarkers::default()),
            BuildMarkers::default(),
            Plant::of_env(),
        );
        let texts = [
            shared.world_hooks().shadow,
            shared.world_hooks_without(&[ModFile::Shadow]).shadow,
        ];
        assert_eq!(texts[0], format!("{shadow}{}", cascades()));
        for text in texts {
            assert!(!text.contains(nirender_wgpu::CORE_MOD_FAULT_PLANT));
        }
    }

    /// A marker drops the files it names with the same text; a changed file is used again, and
    /// a marker whose files all changed goes. The null: the start without markers uses the file.
    #[test]
    fn a_build_marker_drops_its_files_until_they_change() {
        let folder = std::env::temp_dir().join(format!("core-mod-markers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let markers = BuildMarkers::in_folder(&folder);
        let shadow = format!("{}{}", header_line(), shadow_esm());
        markers.write(WATER_PLANE_HOME, &[(ModFile::Water, "water".to_string())]);
        markers.write(
            WORLD_HOME,
            &[(ModFile::Shadow, shadow.clone()), (ModFile::Sky, "sky".to_string())],
        );
        let texts = Texts {
            shadow: Some(shadow.clone()),
            water: Some("water".to_string()),
            ..Texts::default()
        };
        let mut left = markers.left(&texts);
        left.sort_by_key(|(file, _)| file.key());
        assert_eq!(
            left,
            [
                (ModFile::Shadow, WORLD_HOME.to_string()),
                (ModFile::Water, WATER_PLANE_HOME.to_string())
            ]
        );

        // The start drops the shadow file with the line of its marker; the null uses it.
        let files: HashMap<String, String> = [(format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone())].into();
        let mods = mods_with_markers(files.clone(), &HOMES, &markers);
        assert!(!mods.uses(ModFile::Shadow));
        assert_eq!(
            mods.problems,
            [
                "core mod: XE Mod Shadow.wgsl (with XE Mod Shadow Data.wgsl): a start before ended in the build of the world shader with it; it is not used until it changes"
            ]
        );
        assert!(mods_with_markers(files, &HOMES, &BuildMarkers::default()).uses(ModFile::Shadow));

        // A changed water file is used again, and its marker goes.
        let changed = Texts {
            water: Some("water, changed".to_string()),
            ..texts
        };
        assert_eq!(markers.left(&changed), [(ModFile::Shadow, WORLD_HOME.to_string())]);
        assert!(!folder.join("core-mod-build-water-plane.txt").exists());

        // The removal of the world marker after a build keeps the line of the file it held off.
        markers.remove(WORLD_HOME);
        assert_eq!(markers.left(&changed), [(ModFile::Shadow, WORLD_HOME.to_string())]);

        // A changed shadow file is used again, and the last marker goes.
        let all_changed = Texts {
            shadow: Some(format!("{shadow}// changed\n")),
            ..changed
        };
        assert!(markers.left(&all_changed).is_empty());
        assert!(!folder.join("core-mod-build-world-shader.txt").exists());
        std::fs::remove_dir(&folder).unwrap();
    }

    /// A file that ended the helper in the world shader's build stays held off over the start that
    /// obeys the marker: that start writes the world's marker for its own units and takes it down
    /// after the build ([`Shared::mark_world`], [`Shared::world_held`]), and the next start still
    /// does not use the file. The null: a start with the marker's lines not kept uses it again.
    #[test]
    fn the_world_marker_holds_its_file_over_the_start_that_obeys_it() {
        let folder = std::env::temp_dir().join(format!("core-mod-world-marker-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let shadow = format!("{}{}", header_line(), shadow_esm());
        let files: HashMap<String, String> = [(format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone())].into();
        BuildMarkers::in_folder(&folder).write(WORLD_HOME, &[(ModFile::Shadow, shadow.clone())]);

        // Start 1 obeys the marker, and its world shader builds and holds.
        let markers = BuildMarkers::in_folder(&folder);
        let mods = mods_with_markers(files.clone(), &HOMES, &markers);
        assert!(!mods.uses(ModFile::Shadow));
        let shared = Shared::new(mods, markers, None);
        shared.mark_world(&shared.world_files());
        shared.world_held(&[], "");

        // Start 2 still holds the file off.
        let markers = BuildMarkers::in_folder(&folder);
        assert!(!mods_with_markers(files.clone(), &HOMES, &markers).uses(ModFile::Shadow));

        // The null: the same start 1 without the kept lines takes the marker down.
        let markers = BuildMarkers::in_folder(&folder);
        let mods = mods_with_markers(files.clone(), &HOMES, &markers);
        markers.held_off.borrow_mut().clear();
        let shared = Shared::new(mods, markers, None);
        shared.mark_world(&shared.world_files());
        shared.world_held(&[], "");
        assert!(mods_with_markers(files, &HOMES, &BuildMarkers::in_folder(&folder)).uses(ModFile::Shadow));
        assert!(!folder.join("core-mod-build-world-shader.txt").exists());
        std::fs::remove_dir(&folder).unwrap();
    }

    /// The vertex stage of the test home of [`first_build_a_planted_fault_gives_way_to_the_built_in_hooks`].
    const TEST_VERTEX: &str = "
struct TestOut { @builtin(position) position: vec4f, @location(0) s0: vec3f, @location(1) s1: vec3f }
@vertex fn vs() -> TestOut { return TestOut(vec4f(0.0), vec3f(0.0), vec3f(0.0)); }
";

    /// A planted fault in a home's first build gives way to the built-in hooks, drops the file
    /// for the homes after it and takes the marker down. The null: under `:keep` the failed
    /// build stays and the file stays in use. Needs a GPU:
    /// `cargo test -p mgeHost64 -- --ignored first_build --test-threads=1`.
    #[test]
    #[ignore = "needs a GPU"]
    fn first_build_a_planted_fault_gives_way_to_the_built_in_hooks() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        let (device, _queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
        let folder = std::env::temp_dir().join(format!("core-mod-first-build-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let shadow = format!("{}{}", header_line(), shadow_esm());
        let files: HashMap<String, String> = [(format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone())].into();
        let build = |plant: &str| {
            let markers = BuildMarkers::in_folder(&folder);
            let shared = Shared::new(
                mods_with_markers(files.clone(), &HOMES, &markers),
                markers,
                Plant::parse(plant),
            );
            let mut texts = Vec::new();
            shared.first_build(&device, GRASS_HOME, ModFile::Shadow, |hooks| {
                texts.push(hooks.to_string());
                let source = format!("{TEST_HOME}{hooks}{TEST_VERTEX}");
                let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("test home"),
                    source: wgpu::ShaderSource::Wgsl(source.as_str().into()),
                });
                // The pipeline is made for its error alone.
                let _pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("test home"),
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(fragment_entry(&source, "fs")),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                });
            });
            assert!(!folder.join("core-mod-build-grass.txt").exists(), "{plant}: the marker stays");
            (shared, texts)
        };

        let (shared, texts) = build("Shadow@grass");
        assert_eq!(texts.len(), 2);
        assert!(texts[0].starts_with(nirender_wgpu::CORE_MOD_FAULT_PLANT));
        assert_eq!(texts[1], CoreMods::built_in().shadow_hooks());
        assert_eq!(shared.shadow_hooks(), CoreMods::built_in().shadow_hooks());
        assert!(
            shared
                .problems()
                .iter()
                .any(|line| line.contains("the grass failed with it on the device"))
        );
        assert!(shared.take_world_changed() && !shared.take_world_changed());

        let (shared, texts) = build("Shadow@grass:keep");
        assert_eq!(texts.len(), 1);
        assert_eq!(shared.shadow_hooks(), format!("{shadow}{}", cascades()));
        assert!(shared.problems().is_empty());

        let (shared, texts) = build("Sky");
        let joined = format!("{shadow}{}", cascades());
        assert_eq!(texts, [joined.as_str()]);
        assert_eq!(shared.shadow_hooks(), joined);
        std::fs::remove_dir(&folder).unwrap();
    }

    /// A home of two units (the grass: the shadow and the grass hooks) with a planted fault in
    /// one of them builds again without each unit alone: the unit with the fault leaves the
    /// session, the other stays. Needs a GPU:
    /// `cargo test -p mgeHost64 -- --ignored first_build --test-threads=1`.
    #[test]
    #[ignore = "needs a GPU"]
    fn first_build_of_two_units_drops_only_the_unit_with_the_fault() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        let (device, _queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
        let folder = std::env::temp_dir().join(format!("core-mod-first-build-of-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let shadow = format!("{}{}", header_line(), shadow_esm());
        let grass = pack_grass_file();
        let files: HashMap<String, String> = [
            (format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone()),
            (format!("{FOLDER}/XE Mod Grass.wgsl"), grass.clone()),
        ]
        .into();
        let build = |plant: &str| {
            let markers = BuildMarkers::in_folder(&folder);
            // The grass file passes with no home here: the device's build is the test.
            let homes = Homes {
                shadow: HOMES.to_vec(),
                ..Homes::default()
            };
            let mods = CoreMods::read(&|path| files.get(path).map(|text| text.as_bytes().to_vec()), homes, &markers);
            let shared = Shared::new(mods, markers, Plant::parse(plant));
            let mut texts = Vec::new();
            shared.first_build_of(&device, GRASS_HOME, &[ModFile::Shadow, ModFile::Grass], |hooks| {
                texts.push(hooks.to_vec());
                let source = format!(
                    "{TEST_HOME}{}{}\nfn bnoise(x: f32) -> f32 {{ return x; }}\n{TEST_VERTEX}",
                    hooks[0], hooks[1]
                );
                let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("test home"),
                    source: wgpu::ShaderSource::Wgsl(source.as_str().into()),
                });
                let _pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("test home"),
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(fragment_entry(&source, "fs")),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                });
            });
            assert!(!folder.join("core-mod-build-grass.txt").exists(), "{plant}: the marker stays");
            (shared, texts)
        };
        let uses = |shared: &Shared, file: ModFile| shared.session().mods.uses(file);

        // The fault is in the grass unit: the build without the shadow fails again, the build
        // without the grass holds.
        let (shared, texts) = build("Grass@grass");
        assert_eq!(texts.len(), 3);
        assert!(texts[1][1].starts_with(nirender_wgpu::CORE_MOD_FAULT_PLANT));
        assert_eq!(texts[2][1], CoreMods::built_in().grass_hooks());
        assert!(uses(&shared, ModFile::Shadow) && !uses(&shared, ModFile::Grass));
        let problems = shared.problems();
        assert!(
            problems
                .iter()
                .any(|line| line.starts_with("core mod: XE Mod Grass.wgsl: the grass failed with it on the device")),
            "{problems:?}"
        );
        assert!(!problems.iter().any(|line| line.contains("XE Mod Shadow")), "{problems:?}");

        // The null: with no plant both units stay, in one build.
        let (shared, texts) = build("Sky");
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0][1], grass);
        assert!(uses(&shared, ModFile::Shadow) && uses(&shared, ModFile::Grass));
        std::fs::remove_dir(&folder).unwrap();
    }

    /// The plane of the water as the home of the water hooks, checked as the renderer checks it.
    const PLANE_HOMES: [Home; 1] = [Home {
        name: "water plane",
        check: super::super::water::plane_check,
    }];

    /// A water file with a `water_vertex` whose body is `body`.
    fn vertex_file(body: &str) -> String {
        format!(
            "{}fn water_vertex(start: vec3f) -> WaterVertex {{\n    var out: WaterVertex;\n{body}    return out;\n}}\n",
            header_line()
        )
    }

    /// The file of the hook's null: it raises the plane by a constant, with the built-in's wave
    /// coordinates and no lowered point of the reflection.
    pub(crate) fn raise_water_file() -> String {
        vertex_file(
            "    out.world = start + vec3f(0.0, 0.0, 50.0);\n    out.texcoords = vec4f(start.xy / 3900.0, start.xy / 527.0);\n",
        )
    }

    #[test]
    fn a_water_file_can_move_the_plane() {
        let file = raise_water_file();
        let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &[], &PLANE_HOMES, &[]);
        assert!(mods.uses(ModFile::Water), "{:?}", mods.report());
        assert_eq!(mods.water_hooks().matches("fn water_vertex(").count(), 1);
        assert!(mods.water_hooks().contains("start + vec3f(0.0, 0.0, 50.0)"));
        assert!(!mods.water_hooks().contains(super::super::water::water_vertex()));
        assert!(
            mods.report()
                .iter()
                .any(|line| line.contains("XE Mod Water.wgsl (water_vertex)")),
            "{:?}",
            mods.report()
        );
        // The built-in through the hook passes the same check.
        super::super::water::plane_check(CoreMods::built_in().water_hooks()).unwrap();
    }

    /// Each water file of the packs in `ports/` (`<pack>/shaders/core-mods/XE Mod Water.wgsl`)
    /// passes the rules of a file and the check of the plane, so the renderer uses it.
    #[test]
    fn each_water_file_of_the_packs_is_used() {
        let ports = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("ports");
        let mut checked = Vec::new();
        for pack in std::fs::read_dir(&ports).unwrap() {
            let file = pack
                .unwrap()
                .path()
                .join("shaders")
                .join("core-mods")
                .join("XE Mod Water.wgsl");
            if !file.is_file() {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            let mods = CoreMods::of_files(&[("Water.wgsl", &text)], &[], &PLANE_HOMES, &[]);
            assert!(mods.uses(ModFile::Water), "{}: {:?}", file.display(), mods.report());
            checked.push(file);
        }
        // Enhanced Water Shader and Pixel Shader Style Water at least.
        assert!(checked.len() >= 2, "{checked:?}");
    }

    /// The grass with the built-in shadow hooks, as the home of the grass hooks.
    fn grass_home(hooks: &str) -> Result<(), String> {
        crate::renderer::shader_check::check(
            "grass",
            &super::super::statics::grass_source(CoreMods::built_in().shadow_hooks(), hooks),
        )
        .map(|_| ())
    }

    const GRASS_HOMES: [Home; 1] = [Home {
        name: "grass",
        check: grass_home,
    }];

    /// The grass file of the pack `ports/Remiros Groundcover - wgpu shaders`.
    fn pack_grass_file() -> String {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ports")
            .join("Remiros Groundcover - wgpu shaders")
            .join("shaders")
            .join("core-mods")
            .join("XE Mod Grass.wgsl");
        std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
    }

    #[test]
    fn the_grass_file_of_the_pack_is_used() {
        let text = pack_grass_file();
        let mods = CoreMods::of_files_with_grass(&[("Grass.wgsl", &text)], &GRASS_HOMES);
        assert!(mods.uses(ModFile::Grass), "{:?}", mods.report());
        assert!(
            mods.report()
                .iter()
                .any(|line| line.contains("XE Mod Grass.wgsl (grass_sink, grass_sway, grass_light)")),
            "{:?}",
            mods.report()
        );
        // Every hook is the file's: no built-in joins the grass.
        assert_eq!(mods.grass_hooks(), text);
        assert_eq!(mods.used_files(), ["XE Mod Grass.wgsl"]);
    }

    #[test]
    fn without_a_grass_file_the_grass_takes_the_built_ins() {
        grass_home(CoreMods::built_in().grass_hooks()).unwrap();
        let mods = CoreMods::of_files_with_grass(&[], &GRASS_HOMES);
        assert!(!mods.uses(ModFile::Grass));
        assert!(mods.used_files().is_empty());
        // A file with a wrong signature is dropped with its reason, and the built-ins stay.
        let broken = format!("{}fn grass_sway(moved: vec2f) -> vec2f {{ return moved; }}\n", header_line());
        let mods = CoreMods::of_files_with_grass(&[("Grass.wgsl", &broken)], &GRASS_HOMES);
        assert!(!mods.uses(ModFile::Grass));
        assert_eq!(mods.grass_hooks(), CoreMods::built_in().grass_hooks());
        assert!(
            mods.report().iter().any(
                |line| line.starts_with("core mod: XE Mod Grass.wgsl: the hook `grass_sway` takes")
                    && line.ends_with("; the built-in grass is used")
            ),
            "{:?}",
            mods.report()
        );
    }

    /// The pass of the sea caustics, as the home of the caustics hooks.
    fn caustics_home(hooks: &str) -> Result<(), String> {
        crate::renderer::shader_check::check(CAUSTICS_HOME, &super::super::caustics::shader(hooks)).map(|_| ())
    }

    const CAUSTICS_HOMES: [Home; 1] = [Home {
        name: CAUSTICS_HOME,
        check: caustics_home,
    }];

    /// The caustics file of the pack `ports/zesterer's shader ports - wgpu shaders`.
    fn pack_caustics_file() -> String {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("ports")
            .join("zesterer's shader ports - wgpu shaders")
            .join("shaders")
            .join("core-mods")
            .join("XE Mod Caustics.wgsl");
        std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
    }

    /// Without a file the pass takes the built-ins and the session has no caustics hook; a copy
    /// of the built-ins as a file is used, with every hook its own.
    #[test]
    fn a_caustics_file_gives_the_caustics_hooks() {
        caustics_home(CoreMods::built_in().caustics_hooks()).unwrap();
        let mods = CoreMods::of_files_with_caustics(&[], &CAUSTICS_HOMES);
        assert!(!mods.uses(ModFile::Caustics));
        assert!(!Shared::new(mods, BuildMarkers::default(), None).has_caustics_hooks());

        let copy = format!("{}{CAUSTICS_FACTOR}{CAUSTICS_REACH}", header_line());
        let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &copy)], &CAUSTICS_HOMES);
        assert!(mods.uses(ModFile::Caustics), "{:?}", mods.report());
        assert_eq!(mods.caustics_hooks(), copy);
        assert!(
            mods.report()
                .iter()
                .any(|line| line.contains("XE Mod Caustics.wgsl (caustics_factor, caustics_reach)")),
            "{:?}",
            mods.report()
        );
        assert_eq!(mods.used_files(), ["XE Mod Caustics.wgsl"]);
        assert!(!ModFile::Caustics.in_world());
        assert!(Shared::new(mods, BuildMarkers::default(), None).has_caustics_hooks());
    }

    /// A hook can read the wave texture in a branch and call each function of the library; a
    /// file with a wrong signature is dropped with its reason, and the built-ins stay.
    #[test]
    fn a_caustics_hook_has_the_library_and_a_wrong_one_drops() {
        let file = format!(
            "{}fn caustics_factor(p: CausticsPixel) -> vec3f {{\n    var light = vec3f(1.0 + p.caustics);\n    if p.under.z > -10.0 {{\n        light += caustics_wave(vec3f(p.under.xy / 1104.0, caustics_time())).rgb * caustics_strength() * caustics_sun_visibility();\n    }}\n    return light + caustics_sun_direction() * 0.0 + caustics_eye() * 0.0 + vec3f(caustics_level() * 0.0 + p.distance * 0.0 + p.fade * 0.0);\n}}\n",
            header_line()
        );
        let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &file)], &CAUSTICS_HOMES);
        assert!(mods.uses(ModFile::Caustics), "{:?}", mods.report());
        // The other hook is the built-in.
        assert!(mods.caustics_hooks().starts_with(CAUSTICS_REACH));

        let broken = format!("{}fn caustics_reach(level: f32) -> f32 {{ return level; }}\n", header_line());
        let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &broken)], &CAUSTICS_HOMES);
        assert!(!mods.uses(ModFile::Caustics));
        assert_eq!(mods.caustics_hooks(), CoreMods::built_in().caustics_hooks());
        assert!(
            mods.report().iter().any(|line| line
                .starts_with("core mod: XE Mod Caustics.wgsl: the hook `caustics_reach` takes")
                && line.ends_with("; the built-in caustics are used")),
            "{:?}",
            mods.report()
        );
    }

    /// The plant of a test of the fallback can name the caustics and their home.
    #[test]
    fn a_plant_names_the_caustics() {
        assert_eq!(
            Plant::parse("Caustics@caustics:keep"),
            Some(Plant {
                file: ModFile::Caustics,
                home: Some(CAUSTICS_HOME.to_string()),
                end: PlantEnd::Keep,
            })
        );
    }

    /// The sample file of the mod authors' page (docs/core-mods.md, the caustics hooks): the
    /// `wgsl` block of the section that starts with the header.
    #[test]
    fn the_caustics_sample_of_the_page_is_used() {
        let page = include_str!("../../../docs/core-mods.md");
        let section = &page[page.find("## The caustics hooks").expect("the section")..];
        let section = &section[..section[3..].find("\n## ").expect("the next section")];
        // The page's lines end in CRLF in a checkout with Windows line ends.
        let start = section.find("//! interface").expect("the sample");
        let sample = section[start..][..section[start..].find("```").expect("the end of the sample")].replace("\r\n", "\n");
        let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &sample)], &CAUSTICS_HOMES);
        assert!(mods.uses(ModFile::Caustics), "{:?}", mods.report());
    }

    #[test]
    fn the_caustics_file_of_the_pack_is_used() {
        let text = pack_caustics_file();
        let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &text)], &CAUSTICS_HOMES);
        assert!(mods.uses(ModFile::Caustics), "{:?}", mods.report());
        assert!(
            mods.report()
                .iter()
                .any(|line| line.contains("XE Mod Caustics.wgsl (caustics_factor, caustics_reach)")),
            "{:?}",
            mods.report()
        );
        assert_eq!(mods.caustics_hooks(), text);
    }

    #[test]
    fn the_record_of_the_last_start_takes_the_core_mods() {
        let start = "# The last start.\r\nrenderer = \"wgpu\"\r\nreason = \"\"\r\n";
        let once = record_core_mods(start, "\"XE Mod Grass.wgsl\"");
        assert_eq!(
            once,
            "# The last start.\r\nrenderer = \"wgpu\"\r\nreason = \"\"\r\ncore_mods = [\"XE Mod Grass.wgsl\"]\r\n"
        );
        // A reload writes the line again, in place of the old one.
        assert_eq!(
            record_core_mods(&once, ""),
            "# The last start.\r\nrenderer = \"wgpu\"\r\nreason = \"\"\r\ncore_mods = []\r\n"
        );

        let folder = std::env::temp_dir().join(format!("core-mod-last-start-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(LAST_START_FILE);
        // No record of d3d8.dll: no file is made.
        CoreMods::built_in().record_last_start(&folder);
        assert!(!path.exists());
        std::fs::write(&path, start).unwrap();
        let text = pack_grass_file();
        CoreMods::of_files_with_grass(&[("Grass.wgsl", &text)], &GRASS_HOMES).record_last_start(&folder);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), once);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn a_water_vertex_can_call_the_functions_for_both_stages() {
        let file = vertex_file(
            "    let fog = fog_water(vec3f(0.0, 0.0, -1.0), 100.0).a * water_near_fog(100.0);\n    let wave = wave_level_at(vec3f(start.xy, water_time())).a;\n    let deep = deep_color(vec4f(0.0), sky_color(vec3f(0.0, 0.0, 1.0))).r + transmission(vec3f(1.0), 1.0).g;\n    out.world = vec3f(start.xy, water_level() + fog + wave + deep + water_wave_height() + f32(water_dynamic_waves()));\n    out.texcoords = vec4f(start.xy, start.xy) + vec4f(water_wind(), water_eye().xy);\n",
        );
        let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &[], &PLANE_HOMES, &[]);
        assert!(mods.uses(ModFile::Water), "{:?}", mods.report());
    }

    #[test]
    fn a_water_vertex_that_reads_a_pixel_function_drops_the_file() {
        for (call, reason) in [
            // A read with the derivatives of the pixel: naga refuses it at the vertex stage.
            ("picture_at(start.xy).r", "forbidden at this stage"),
            ("ground_distance_at(start.xy)", "which only the pixels have"),
            ("reflection_at(start.xy, 1.0, 1.0).r", "which only the pixels have"),
            ("ripples_on(start.xy, start.xy, start.xy).x", "which only the pixels have"),
            ("wave_at(start).a", "forbidden at this stage"),
        ] {
            let file = vertex_file(&format!("    out.world = start + vec3f(0.0, 0.0, {call});\n"));
            let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &[], &PLANE_HOMES, &[]);
            assert!(!mods.uses(ModFile::Water), "{call}");
            assert_eq!(mods.water_hooks(), CoreMods::built_in().water_hooks(), "{call}");
            assert!(
                mods.report().iter().any(|line| line
                    .starts_with("core mod: XE Mod Water.wgsl: the water plane fails with it: ")
                    && line.contains(reason)
                    && line.ends_with("; the built-in water is used")),
                "{call}: {:?}",
                mods.report()
            );
        }
    }
}
