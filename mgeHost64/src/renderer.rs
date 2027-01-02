//! The wgpu renderer mode of the helper (`runtime.renderer_wgpu`).
//!
//! The nirender plugin starts the helper with `--live <name>`. The crate `nirender_wgpu`
//! draws the stream of the game in the window of the game. This module adds what MGE XE
//! draws and the game does not: the distant land, its statics and grass, the water, the
//! shadows, the sky and the post shaders (the modules of this folder).
//!
//! In a game session with `automatic_rebuild` on, the loader thread first runs the startup
//! generation (`startup_generation`), so the files match the load order; the terrain and the
//! statics load after it.
//!
//! The terrain is `terrain.bin` and its five textures in the distant land folder. A thread
//! reads the files; the renderer thread makes one vertex buffer and one index buffer for
//! each mesh and draws the meshes that are in the view before the world of the game. The
//! shader is `LandscapePS` of `XE Mod Landscape.fx`: near the camera the texture atlas with
//! the material map and the blend patterns, far from it the patch albedo, times the vertex
//! colour and the light of the sun and the sky.
//!
//! The fog is `fogColour` of `XE Common.fx`: the exponential curve past the view range of the
//! game and the linear fog of the near cells before it, with the scattering of the
//! atmosphere in good weather. The distances and the scattering values come from
//! the 32-bit part of MGE XE with each frame (`Deviceless::sendEnvironment` in
//! `mged3d8device.cpp`), because they follow the weather. Without them (the game runs with
//! the `d3d8.dll` of the plugin and not with that of MGE XE) the fog is linear with the
//! distances of `mgeXE.toml`.
//!
//! The terrain has no quadtree and no horizon culling: each mesh is tested against the view.

// A link in a doc comment of the renderer that rustdoc cannot resolve fails the doc build.
#![deny(rustdoc::broken_intra_doc_links)]

use nirender_wgpu::objects::{Create, CreateView};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

mod arrival;
mod blend;
mod caustics;
mod core_files;
mod core_mods;
use core_mods::ModFile;
mod debug_view;
use debug_view::DebugView;
mod distant_lights;
use distant_lights::{GlowPart, Kind, SpriteFrame};
mod facts;
mod frame_slots;
use facts::{FrameFacts, LightFacts, ScatteringNumbers, ViewFacts, sky_scattering, view_scattering};
mod lamp_grid;
mod lamp_values;
mod land_height;
mod layer;
mod live_parts;
mod lua_shapes;
mod map_tile;
mod menu_keep;
mod point_light_shadows;
mod post;
mod ripples;
mod shader_check;
mod shadow;
mod shadow_temporal;
#[cfg(test)]
mod shared_structs;
mod statics;
mod tunables;
mod view;
mod water;

use crate::abi::constants::{
    BLUR_REFLECTIONS, DISPLAY_MESSAGES, DYNAMIC_RIPPLES, FPS_COUNTER, REFLECT_INTERIOR, REFLECT_NEAR, REFLECT_SKY,
    REFLECTIVE_WATER, USE_DISTANT_LAND, USE_DISTANT_STATICS, USE_DISTANT_WATER, USE_FFESHADER, USE_GRASS, USE_HDR,
    USE_HW_SHADER, USE_MENU_CACHING, USE_SHADOWS,
};
use distantland::mge_xe::distant_terrain::{
    TERRAIN_ATLAS_FILE_NAME, TERRAIN_BLEND_PATTERNS_FILE_NAME, TERRAIN_FILE_NAME, TERRAIN_MATERIAL_FILE_NAME,
    TERRAIN_MATERIAL_FLAGS_FILE_NAME, TERRAIN_PATCH_ALBEDO_FILE_NAME, TerrainFile, TerrainMesh, load_terrain_file,
};
use mge_config::{ConfigDocument, FILE_NAME, ReflectionResolution};
use nirender_wgpu::pass_report::{self, Skip};
use nirender_wgpu::wgpu;

/// The skips of the post chain and of the views of their own that more than one place gives.
const NO_POST: Skip = "no post state";
const NO_STATICS: Skip = "no distant statics";
const NO_OBJECT_CASTS: Skip = "cast_objects is off";
const NO_TABLE_CASTS: Skip = "cast_characters and cast_objects are off";
const SIZE_RULE: Skip = "refused by the size rule of the views of their own";
const OUT_OF_MEMORY: Skip = "out of memory";
const NOT_IN_OPTIONS: Skip = "not in the options of the view";
const ORTHOGRAPHIC: Skip = "an orthographic projection";

/// The names of this extension's parts in the pass report (`nirender_wgpu::pass_report`): a
/// part's pass or its debug group where it has one. A view of its own notes the same names; the
/// report keys them by the kind of the view.
mod part {
    pub const TERRAIN: &str = "distant land";
    pub const STATICS_CULL: &str = "distant statics: the GPU cull of all sets";
    pub const GLOW_CULL: &str = "distant lights: the glow cull";
    pub const GLOWS: &str = "distant lights";
    pub const GLOWS_BLEND: &str = "distant lights: the points in the blend";
    pub const SMOKE_CULL: &str = "distant lights: the smoke cull";
    pub const SMOKE: &str = "distant lights: the smoke";
    pub const SMOKE_BLEND: &str = "distant lights: the smoke in the blend";
    pub const SHADOW_MAP: &str = "shadow map";
    /// The temporal history of the sun's shadow (`shadow_temporal.rs`): its two passes in `post`.
    pub const SHADOW_HISTORY: &str = "shadow history";
    pub const REFLECTION: &str = "water reflection";
    pub const REFLECTION_FILL: &str = "water reflection fill";
    pub const REFLECTED_SKY: &str = "water reflection: the sky";
    pub const GRASS: &str = "grass";
    pub const WATER_PLANE: &str = "water plane";
    pub const VOLUMES: &str = "water volumes";
    pub const SEA_CAUSTICS: &str = "sea caustics";
    pub const DYNAMIC_WAVES: &str = "dynamic waves";
    pub const STATICS: &str = "distant statics";
    pub const SHADOW_STATICS: &str = "distant statics: the shadow layers";
    /// The game's objects and characters of the helper's table in the shadow layers (W437).
    pub const SHADOW_TABLE: &str = "the game's casters: the shadow layers";
    pub const MIRROR_STATICS: &str = "distant statics: the reflection";
    pub const MIRROR_LAND: &str = "distant land: the reflection";
    /// The game's draws of the glare of the sun (class 8), which go when a post shader draws its
    /// own sun.
    pub const SUN_GLARE: &str = "the game's sun glare";
    pub const CAUSTICS_DRY_CUT: &str = "sea caustics: the cut of the dry spaces";
    pub const UNDER_MENU: &str = "the kept picture under a menu";
    pub const OUT_OF_VIEW: &str = "the water plane is out of view";
    pub const NO_LIGHTS: &str = "no distant lights";
    /// The glows of a cell whose lamps do not light it: an interior that is not like an exterior,
    /// one without a block in the lights' file, or the time from a change of the block until the
    /// grid of the new block is in use (W630; the same answer as the lamps' light).
    pub const NO_LAMPS_HERE: &str = "no lamps for the cell";
    pub const NO_SMOKE_HERE: &str = "no smoke sources for the cell";
    pub const NOT_MADE: &str = "the bindings are not made yet";
    pub const NO_ENVIRONMENT: &str = "no environment record";
    /// The crate's name of the post chain's span (`Player::post_process`).
    pub const POST: &str = "the post chain (extension)";
}
use nirender_wgpu::debug_lines::{LineGroup, LineList, LineSources};
use nirender_wgpu::draw_bits::{
    GAME_LIGHTS_BIT, PBR_BRIGHT_BIT, PER_PIXEL_BIT, SHADE_LIGHTS_BIT, SHADED_BIT, SUN_SHADOW_ALPHA_BIT, SUN_SHADOW_BIT,
    UNDER_WATER_BITS,
};
use nirender_wgpu::matrix::multiply;
use nirender_wgpu::stamps::StampKind;
use nirender_wgpu::stream_records::{CLASS_LANDSCAPE, CLASS_OBJECT, CLASS_SKY_FIRST, CLASS_SKY_LAST, CLASS_UNKNOWN};
use nirender_wgpu::{
    Additions, DrawData, DrawFacts, DrawLights, Extension, ExtensionSettings, FrameParameters, HostReadiness, LightData,
    PictureRequest, ReadingCall, Reads, Replay, SceneView, ShaderText, Status, TableShade, WorldEndStage,
};
use post::{Post, Variables};
use shadow::Shadow;
use water::{Water, WaterFrame};

/// The side of an exterior cell of the game, in the units of the game: the one number of it in
/// the renderer's Rust and WGSL ([`cell_wgsl`]).
const CELL: f32 = 8192.0;

/// [`CELL`] as the WGSL constant `CELL_SIDE`, for a shader that finds the cell of a place: the
/// light of the distant lamps ([`lamp_grid::light_wgsl`]) and the cull of the distant statics.
fn cell_wgsl() -> String {
    format!("const CELL_SIDE: f32 = {CELL:?};\n")
}
/// The near plane of the projection of the distant land.
const NEAR: f32 = 64.0;
/// The view range of the game when no environment record gave it: the top of the game's
/// "Render Distance" (2500 to 7168, default 4834), which the Direct3D 9 path set at the load.
const DEFAULT_NEAR_VIEW_RANGE: f32 = 7168.0;
/// A test mask (`MGE_XE_SKIP=water,terrain,statics,grass,blend,glows,lamps,smoke` at the start, the tune `skip` while the
/// game runs: [`live_parts`]): the parts named are not drawn, for a test of one suspect at a time.
fn skipped(part: &str) -> bool {
    live_parts::bit(part).is_some_and(|bit| skip_set() & bit != 0)
}

/// The set of the parts left out that is in force: that of `MGE_XE_SKIP` until a tune changes it, at the end of a
/// frame (`frame_changed` of the extension).
fn skip_set() -> u32 {
    match SKIP_NOW.load(std::sync::atomic::Ordering::Relaxed) {
        SKIP_FROM_SWITCH => skip_switch(),
        set => set,
    }
}

/// The set of `MGE_XE_SKIP`, read once.
fn skip_switch() -> u32 {
    static SKIP: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *SKIP.get_or_init(|| live_parts::set_of_switch(&nirender_wgpu::switches::text("MGE_XE_SKIP").unwrap_or_default()))
}

/// The set in force after a tune; [`SKIP_FROM_SWITCH`] before the first.
static SKIP_NOW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(SKIP_FROM_SWITCH);
const SKIP_FROM_SWITCH: u32 = u32::MAX;
/// The number of the environment data in the stream. `Deviceless::EnvironmentId` of MGE XE.
/// The adaptation point of the main view is logged at every this many runs of its post chain,
/// for the first this many lines.
const MAIN_POINT_EVERY: u64 = 60;
/// How long a sample of the budget of the memory heap serves the size rule of the views of their
/// own, unless a set was made or freed since.
const VIEWS_BUDGET_PERIOD: Duration = Duration::from_millis(500);
const MAIN_POINT_LINES: u64 = 400;
const ENVIRONMENT_ID: u32 = 1;
/// The state of a post shader that a mod loaded: see [`post::ShaderState`].
const SHADER_STATE_ID: u32 = 2;
/// The settings that a mod can change while the game runs: see [`Settings`].
const SETTINGS_ID: u32 = 4;
/// A command for a parameter of the renderer, from `nirender.tune` of the plugin: see
/// [`tunables::Tunables::command`].
const TUNE_ID: u32 = 5;

/// The seconds of the tune word `test stall <s>`, 1 to 60; `None` for another text.
fn test_stall_seconds(text: &str) -> Option<u32> {
    let seconds = text.strip_prefix("test stall")?.trim().parse::<u32>().ok()?;
    (1..=60).contains(&seconds).then_some(seconds)
}

/// The looks of the slots of water volumes (`WaterLooks::sendToRenderer`): a state that the
/// stream keeps, so a capture file has it.
const WATER_LOOKS_ID: u32 = 6;
/// The triangles of the dry spaces (`MGE_WaterMasksSet`), kept as the looks are.
const WATER_MASKS_ID: u32 = 7;
/// The state of the vis groups of the distant statics (`Deviceless::scanVisGroups`), kept
/// as the looks are: version 1, the number of groups with the group 0, then a byte for each
/// group, 0 for a hidden one.
const VIS_GROUPS_ID: u32 = 8;

/// The settings record of MGE XE (`Deviceless::sendSettings`): the feature flags
/// (`Configuration.MGEFlags`), the lighting mode, the HDR reaction speed, the distances of
/// the distant land, the water numbers, the interior fog end and the shadow casters, as a mod
/// can change them while the game runs. The renderer starts with the values of mgeXE.toml and
/// takes the record over them. 4 bytes for each member, as in mged3d8device.cpp.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Settings {
    pub version: u32,
    pub flags: u32,
    /// 0 for each cell, 1 for the interiors only.
    pub per_pixel_mode: u32,
    pub hdr_reaction_speed: f32,
    /// In cells.
    pub draw_distance: f32,
    pub near_static_end: f32,
    pub far_static_end: f32,
    pub very_far_static_end: f32,
    pub far_static_min_size: f32,
    pub very_far_static_min_size: f32,
    /// As the settings file has them, 0 to 100.
    pub water_caustics: f32,
    pub water_wave_height: f32,
    /// In cells.
    pub interior_fog_end: f32,
    /// The debug views of a run ([`debug_view::SETTINGS_DEBUG_LIGHT`]).
    pub debug: u32,
    /// Version 3: the classes that cast sun shadows, [`SHADOW_CASTS_CHARACTERS`],
    /// [`SHADOW_CASTS_OBJECTS`] and [`SHADOW_CASTS_TERRAIN`]
    /// (`distant_land.shadows.cast_*`).
    pub shadow_casters: u32,
    /// Version 4: how far from the camera the characters and the loose objects cast sun shadows,
    /// in game units (`distant_land.shadows.actor_distance`).
    pub shadow_actor_distance: f32,
    /// Version 5: the multiple of a light's radius where the light for each pixel ends, 0 for no
    /// end (`distant_land.per_pixel_light_fade` and its radius).
    pub light_fade: f32,
    /// `render.tone_curve`, by the numbers of [`mge_config::ToneCurve`].
    pub tone_curve: u32,
    /// The `LOOK_*` bits.
    pub water_look: u32,
    /// `distant_land.water.volume_reflection_cells`.
    pub volume_reflection_cells: f32,
    /// Version 6: how far the grass goes, in view ranges of the game
    /// (`distant_land.grass.distance`).
    pub grass_distance: f32,
    /// Version 7: how far it goes away around an object of a mod (`distant_land.grass.clearance`).
    pub grass_clearance: f32,
    /// Version 8: how much that changes from place to place (`distant_land.grass.clearance_variation`).
    pub grass_clearance_variation: f32,
}

/// [`Settings::water_look`]: `distant_land.water.blur_contact_hardening`.
pub const LOOK_BLUR_CONTACT: u32 = 1;
/// [`Settings::water_look`]: `distant_land.water.volume_shadows`.
pub const LOOK_VOLUME_SHADOWS: u32 = 2;
/// [`Settings::water_look`]: `distant_land.water.volume_point_lights`.
pub const LOOK_VOLUME_LIGHTS: u32 = 4;
/// [`Settings::water_look`]: `distant_land.water.volume_caustics`.
pub const LOOK_VOLUME_CAUSTICS: u32 = 8;
/// [`Settings::water_look`]: `render.bloom_ignores_weather` is off, so the rain, the snow and the
/// storms glow. A record from before this bit has 0, the default of the setting.
pub const LOOK_WEATHER_GLOWS: u32 = 16;

/// [`Settings::shadow_casters`]: the table's class 0, the characters and the loose objects.
pub const SHADOW_CASTS_CHARACTERS: u32 = 1;
/// [`Settings::shadow_casters`]: the other objects of the game and the distant statics.
pub const SHADOW_CASTS_OBJECTS: u32 = 2;
/// [`Settings::shadow_casters`]: the terrain: the table's land shapes in the loaded cells, and
/// the distant terrain meshes that do not reach into them.
pub const SHADOW_CASTS_TERRAIN: u32 = 4;
/// [`Settings::shadow_casters`]: each class casts.
pub const SHADOW_CASTS_ALL: u32 = SHADOW_CASTS_CHARACTERS | SHADOW_CASTS_OBJECTS | SHADOW_CASTS_TERRAIN;

/// The classes of the helper's table that cast for a mask of [`Settings::shadow_casters`]:
/// [`CLASS_UNKNOWN`] for the characters and the loose objects, [`CLASS_OBJECT`] for the
/// objects, and [`CLASS_LANDSCAPE`] (the table's land shapes) for the terrain. The game's land of
/// the loaded cells casts in place of the distant terrain meshes there (W874: their coarser
/// surface shadowed the land with straight-edged patches).
fn table_cast_classes(mask: u32) -> u32 {
    let class = |bit: u32, class: u32| if mask & bit != 0 { 1 << class } else { 0 };
    class(SHADOW_CASTS_CHARACTERS, CLASS_UNKNOWN)
        | class(SHADOW_CASTS_OBJECTS, CLASS_OBJECT)
        | class(SHADOW_CASTS_TERRAIN, CLASS_LANDSCAPE)
}

/// How far from the camera the actors cast in a frame, for the plugin's animation: the setting
/// `distance`, and 0 with no shadow map or when the classes with skinned shapes (the characters
/// and the objects) do not cast.
fn actor_shadow_distance(shadow_in_frame: bool, casters: u32, distance: f32) -> f32 {
    if shadow_in_frame && casters & (SHADOW_CASTS_CHARACTERS | SHADOW_CASTS_OBJECTS) != 0 {
        distance
    } else {
        0.0
    }
}

/// Whether a sphere at `center` with `radius` reaches into the cells `[min x, min y, max x,
/// max y]` ([`Environment::loaded_cells`]) in x and y; never for no cells.
fn reaches_into_cells(cells: &[f32; 4], center: [f32; 3], radius: f32) -> bool {
    if cells[2] <= cells[0] {
        return false;
    }
    let dx = (cells[0] - center[0]).max(center[0] - cells[2]).max(0.0);
    let dy = (cells[1] - center[1]).max(center[1] - cells[3]).max(0.0);
    dx * dx + dy * dy < radius * radius
}

/// Whether a sphere at `center` with `radius` is inside every one of `planes` or crosses it:
/// each plane `(n, d)` with the inside where `n . p + d >= 0` ([`nirender_wgpu::view_planes`]).
pub(crate) fn sphere_in(planes: &[[f32; 4]; 6], center: [f32; 3], radius: f32) -> bool {
    planes
        .iter()
        .all(|p| p[0] * center[0] + p[1] * center[1] + p[2] * center[2] + p[3] >= -radius)
}

/// The casters of one shadow map by cascade, for the line of the first map after a change of
/// the cast switches: each switch shows in its counts.
#[derive(Default)]
struct CastersLine {
    /// The distant terrain meshes (`cast_terrain`).
    terrain: [u32; shadow::CASCADES],
    /// The draws of the distant statics (`cast_objects`).
    statics: [u32; shadow::CASCADES],
    /// The table's slots of class 0 (`cast_characters`) and of class 12 (`cast_objects`).
    characters: [u32; shadow::CASCADES],
    objects: [u32; shadow::CASCADES],
}

impl CastersLine {
    fn line(&self) -> String {
        let cascades: Vec<String> = (0..shadow::CASCADES)
            .map(|c| {
                format!(
                    "cascade {c}: {} terrain meshes, {} distant static draws, {} characters, {} objects",
                    self.terrain[c], self.statics[c], self.characters[c], self.objects[c]
                )
            })
            .collect();
        format!("shadow casters, the first map after the change: {}", cascades.join("; "))
    }
}

/// The cast mask of the three `distant_land.shadows.cast_*` keys of mgeXE.toml.
fn shadow_casters_of(shadows: &mge_config::ShadowSettings) -> u32 {
    let bit = |on: bool, mask: u32| if on { mask } else { 0 };
    bit(shadows.cast_characters, SHADOW_CASTS_CHARACTERS)
        | bit(shadows.cast_objects, SHADOW_CASTS_OBJECTS)
        | bit(shadows.cast_terrain, SHADOW_CASTS_TERRAIN)
}

/// [`Settings::water_look`] of the keys of mgeXE.toml.
fn water_look_of(all: &mge_config::Settings) -> u32 {
    let water = &all.distant_land.water;
    [
        (LOOK_BLUR_CONTACT, water.blur_contact_hardening),
        (LOOK_VOLUME_SHADOWS, water.volume_shadows),
        (LOOK_VOLUME_LIGHTS, water.volume_point_lights),
        (LOOK_VOLUME_CAUSTICS, water.volume_caustics),
        (LOOK_WEATHER_GLOWS, !all.render.bloom_ignores_weather),
    ]
    .iter()
    .filter(|(_, on)| *on)
    .fold(0, |bits, (bit, _)| bits | bit)
}

impl Settings {
    /// The record that d3d8 sends for the values of mgeXE.toml: the values before the first record.
    /// It has no [`USE_HDR`], which only the post chain takes, and only from a record.
    fn of(document: &ConfigDocument) -> Settings {
        let (all, land) = (document.settings(), &document.settings().distant_land);
        let flags = [
            (USE_DISTANT_LAND, land.enabled),
            (USE_DISTANT_WATER, land.water_without_land),
            (USE_DISTANT_STATICS, land.statics),
            (USE_GRASS, land.render_grass),
            (USE_SHADOWS, land.shadows.enabled),
            (USE_HW_SHADER, all.render.enable_shaders),
            (USE_FFESHADER, land.per_pixel_lighting),
            (DYNAMIC_RIPPLES, land.water.dynamic_ripples),
            (BLUR_REFLECTIONS, land.water.blur_reflections),
            (REFLECTIVE_WATER, land.water.reflect_land),
            (REFLECT_NEAR, land.water.reflect_near_statics),
            (REFLECT_SKY, land.water.reflect_sky),
            (REFLECT_INTERIOR, land.water.reflect_interiors),
        ];
        Settings {
            version: Self::VERSION,
            flags: flags.iter().filter(|(_, on)| *on).fold(0, |bits, (flag, _)| bits | flag),
            per_pixel_mode: u32::from(land.per_pixel_mode == mge_config::PerPixelMode::InteriorsOnly),
            hdr_reaction_speed: all.render.hdr_reaction_time,
            draw_distance: land.draw_distance,
            near_static_end: land.near_static_end,
            far_static_end: land.far_static_end,
            very_far_static_end: land.very_far_static_end,
            far_static_min_size: land.far_static_min_size,
            very_far_static_min_size: land.very_far_static_min_size,
            water_caustics: land.water.caustics_intensity as f32,
            water_wave_height: land.water.wave_height as f32,
            interior_fog_end: land.fog.interior_end,
            debug: 0,
            shadow_casters: shadow_casters_of(&land.shadows),
            shadow_actor_distance: land.shadows.actor_distance,
            light_fade: if land.per_pixel_light_fade {
                land.per_pixel_light_fade_radius
            } else {
                0.0
            },
            tone_curve: all.render.tone_curve.runtime_value(),
            water_look: water_look_of(all),
            volume_reflection_cells: land.water.volume_reflection_cells,
            grass_distance: land.grass.distance,
            grass_clearance: land.grass.clearance,
            grass_clearance_variation: land.grass.clearance_variation,
        }
    }

    /// The version of the record that this build reads, the one `Deviceless::sendSettings`
    /// writes.
    const VERSION: u32 = 8;

    /// Reads the record; [`None`] for a short record or another version.
    pub fn read(bytes: &[u8]) -> Option<Settings> {
        let settings: Settings = bytemuck::pod_read_unaligned(bytes.get(..size_of::<Settings>())?);
        (settings.version == Self::VERSION).then_some(settings)
    }

    /// The names of the flags that differ between two records, each with its new state.
    pub fn changed_flags(before: Option<Settings>, now: Settings) -> Vec<String> {
        const NAMES: [(u32, &str); 14] = [
            (USE_DISTANT_LAND, "distant land"),
            (USE_DISTANT_WATER, "distant water"),
            (USE_DISTANT_STATICS, "distant statics"),
            (USE_GRASS, "grass"),
            (USE_SHADOWS, "shadows"),
            (USE_HW_SHADER, "post shaders"),
            (USE_FFESHADER, "light for each pixel"),
            (USE_HDR, "HDR measure"),
            (DYNAMIC_RIPPLES, "dynamic waves"),
            (BLUR_REFLECTIONS, "blur of the reflections"),
            (REFLECTIVE_WATER, "land in the reflections"),
            (REFLECT_NEAR, "statics in the reflections"),
            (REFLECT_SKY, "sky in the reflections"),
            (REFLECT_INTERIOR, "reflections in interiors"),
        ];
        let before = before.map_or(!now.flags, |b| b.flags);
        NAMES
            .iter()
            .filter(|(flag, _)| (before ^ now.flags) & flag != 0)
            .map(|(flag, name)| format!("{name} {}", if now.flags & flag != 0 { "on" } else { "off" }))
            .collect()
    }
}
/// The record of MGE XE for a picture file that a mod asked for (`mge.saveScreenshot`): the
/// version 1, 1 for a picture with the interface of the game, the path.
const PICTURE_ID: u32 = 3;
/// The status text of MGE XE (`StatusOverlay::sendToRenderer`): the version 1, 1 for a warning or an
/// error, the time to show it in ms, the text. The stream does not keep it: a capture file
/// has no status text.
const STATUS_ID: u32 = 9;
/// The message of the helper for MGE XE about the distant land (`Deviceless::message`):
/// version 1, then 1 when the distant land of the session is loaded, 2 when after a game
/// load or a teleport the distant statics around the camera are there; then the number of
/// the wait that it answers ([`PREFETCH_ID`]), 0 for none.
const MESSAGE_DISTANT_LAND: u32 = 1;
const LOADED: u32 = 1;
const ARRIVED: u32 = 2;
/// The longest wait for the statics and the host's readiness after a game load or a teleport
/// ([`arrival`]), from the end of the load of the data: then [`ARRIVED`] goes anyway, as the
/// bootstrap of Direct3D 9 gives up.
const ARRIVAL_TIMEOUT: Duration = Duration::from_secs(10);
/// The place of the player after a teleport, or of a wait of a game load
/// (`Deviceless::prefetchDistantLand`; a teleport comes from MWSE's native event 5 and holds
/// with `distant_land.wait_on_load`): version 1, the number of the wait, the position of the
/// player, the name of the interior cell (64 bytes, empty for the exterior). The helper
/// streams for it at the end of each frame until a world frame comes, and gives the number
/// back with its [`ARRIVED`].
const PREFETCH_ID: u32 = 10;
/// The hello of MGE XE's d3d8.dll (`Deviceless::sendHello`), sent once at the plugin's load
/// and kept: version 1, the extension format of d3d8.dll, then its build id as 64 bytes of
/// ASCII. This build compares the format with [`EXTENSION_FORMAT`] and stops on a
/// difference; a session without the record stops at its first world frame (a d3d8.dll from
/// before the handshake). A replay stops in the same cases (D131).
const HELLO_ID: u32 = 11;
/// The light settings of MGE XE (`Deviceless::sendLightSettings`), kept: the engine's
/// `[LightAttenuation]` values and the light limit, see [`lamp_values::LightSettings`].
const LIGHT_SETTINGS_ID: u32 = 12;
/// The game's light records (`Deviceless::checkLightRecords`), kept: the values that the game
/// holds for each light record, see [`lamp_values::LightRecords`].
const LIGHT_RECORDS_ID: u32 = 13;
/// The reload of the core mods (`mge.reloadDistantLand`, `Deviceless::sendReload`), not kept:
/// version 1, then the number of calls in the session. A higher number reads the core-mod
/// files again at the start of the next frame (W426). A replay ignores it: its frames stay
/// those of the capture.
const RELOAD_ID: u32 = 14;
/// The Lua shapes of the debug views (`nirender.debug.line`, `box`, `sphere` and `clear` of
/// the plugin), one record for each call, not kept: the layout is
/// [`nirender_wgpu::debug_shapes_format`], see [`lua_shapes`].
const DEBUG_SHAPES_ID: u32 = nirender_wgpu::debug_shapes_format::RECORD_ID;
/// The weather of the game (`Deviceless::sendWeather`), not kept: it comes with each
/// environment record. See [`Weather`]; the post shaders read it (`weather_mix` of their
/// library, W622).
const WEATHER_ID: u32 = 16;
/// The map tile that the next tile record of the stream makes is drawn by this program
/// (`Deviceless::mapTileSource`), not kept: version 1, the cell in x and y, and the height of the
/// sea. See [`map_tile`].
const MAP_TILE_ID: u32 = 17;
/// The layer of the loaded save on the distant land (`MGE_DistantLandLayerSet`), kept as the looks
/// of the water are: see [`layer`].
const LAYER_ID: u32 = 18;
/// The switches of the distant land (`MGE_DistantLandSwitchesSet`), kept: version 1, the number of
/// switches, then for each in the order of `usage.data` a byte for its state, from `0` on.
const SWITCHES_ID: u32 = 19;
/// The version of each extension record that its reader takes, by id: the one home of these
/// versions (Environment and Settings have theirs in their `impl` blocks). A record of another
/// version needs its version word only, and its reader drops it. A change of a version here, of a
/// record's layout or of an id's meaning needs another [`EXTENSION_FORMAT`]: nirender's
/// `check_handshake.py --mge` reads this table and refuses a change of it with the same format.
const RECORD_VERSIONS: &[(u32, u32)] = &[
    (SHADER_STATE_ID, 1),
    (PICTURE_ID, 1),
    (WATER_LOOKS_ID, 1),
    (WATER_MASKS_ID, 1),
    (VIS_GROUPS_ID, 1),
    (STATUS_ID, 1),
    (PREFETCH_ID, 1),
    (LIGHT_SETTINGS_ID, 1),
    (LIGHT_RECORDS_ID, 1),
    (RELOAD_ID, 1),
    (WEATHER_ID, 1),
    (MAP_TILE_ID, 1),
    (LAYER_ID, 3),
    (SWITCHES_ID, 1),
];

/// The version of the record of `id` in [`RECORD_VERSIONS`]; [`None`] for an id that is not in it.
const fn record_version(id: u32) -> Option<u32> {
    let mut at = 0;
    while at < RECORD_VERSIONS.len() {
        if RECORD_VERSIONS[at].0 == id {
            return Some(RECORD_VERSIONS[at].1);
        }
        at += 1;
    }
    None
}

/// The version of the record of `id` for its reader, as a constant: an id with no entry in
/// [`RECORD_VERSIONS`] stops the build.
const fn version_of(id: u32) -> u32 {
    match record_version(id) {
        Some(version) => version,
        None => panic!("an extension id with no entry in RECORD_VERSIONS"),
    }
}
/// The format of the extension records of this build. The twin is `MGE_EXTENSION_FORMAT` in
/// `d3d8/cpp/mge/mgeversion.h`; a unit test compares the two. Bump both with any change of a
/// record's layout or of an id's meaning.
const EXTENSION_FORMAT: u32 = 15;
/// The bytes of a hello record: the version, the format, then the build id.
const HELLO_BUILD_ID_AT: usize = 8;
const HELLO_BUILD_ID_BYTES: usize = 64;

/// The name of an extension record that changes what this extension draws, for the count of
/// the GPU objects; [`None`] for the environment, a picture request and the status text, and
/// for the shader state, which `data` judges by its content.
fn changing_record_name(id: u32) -> Option<&'static str> {
    match id {
        ENVIRONMENT_ID | WEATHER_ID | PICTURE_ID | STATUS_ID | SHADER_STATE_ID => None,
        SETTINGS_ID => Some("extension record settings"),
        TUNE_ID => Some("extension record tune"),
        WATER_LOOKS_ID => Some("extension record water looks"),
        WATER_MASKS_ID => Some("extension record water masks"),
        VIS_GROUPS_ID => Some("extension record vis groups"),
        PREFETCH_ID => Some("extension record prefetch"),
        HELLO_ID => Some("extension record hello"),
        LIGHT_SETTINGS_ID => Some("extension record light settings"),
        LIGHT_RECORDS_ID => Some("extension record light records"),
        RELOAD_ID => Some("extension record reload"),
        DEBUG_SHAPES_ID => Some("extension record debug shapes"),
        MAP_TILE_ID => Some("extension record map tile"),
        LAYER_ID => Some("extension record layer of the save"),
        SWITCHES_ID => Some("extension record switches"),
        _ => Some("extension record of an unknown id"),
    }
}

/// The change of a frame for the count of the GPU objects ([`nirender_wgpu::objects`]): the
/// first changing record of the frame, else the load of the terrain, else the first change of
/// the distant statics (`Statics::take_change`: subsets that came from their reader thread, or
/// pools reserved). A frame with none of them is steady.
fn frame_change(record: Option<&'static str>, loading: bool, statics: Option<&'static str>) -> Option<&'static str> {
    record.or(loading.then_some("a load of distant land")).or(statics)
}

/// One GPU test at a time in the whole crate (W629): every test that makes a device holds this
/// lock while it lives. The helper has one device, and the process has one
/// `gpu::last_submission`: a test on another device at the same time changes the index that the
/// HDR read waits for, and its work changes the busy GPU of the HDR timing tests. A lock in each
/// module let the tests of two modules run at once. A test that fails does not stop the next one.
#[cfg(test)]
pub(crate) fn one_gpu_test_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static GPU_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    GPU_TESTS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The build id of this program: its name, its version and its commit (`build.rs` puts the
/// commit into MGE_COMMIT).
fn build_id() -> String {
    format!("numidium v{} {}", env!("CARGO_PKG_VERSION"), env!("MGE_COMMIT"))
}

/// The build id of d3d8.dll from its hello record, or why this build refuses the record.
fn hello_check(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() < HELLO_BUILD_ID_AT {
        return Err(mismatch_text(
            "d3d8.dll (a hello record too short to read)",
            "writes an extension format that this build cannot read",
        ));
    }
    let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let (version, format) = (word(0), word(4));
    let build = match bytes.get(HELLO_BUILD_ID_AT..HELLO_BUILD_ID_AT + HELLO_BUILD_ID_BYTES) {
        Some(text) => {
            let end = text.iter().position(|&byte| byte == 0).unwrap_or(text.len());
            String::from_utf8_lossy(&text[..end]).into_owned()
        }
        None => String::new(),
    };
    if version == 0 {
        return Err(mismatch_text(
            &format!("d3d8.dll ({build})"),
            "writes a hello record of version 0, which this build cannot read",
        ));
    }
    if format == EXTENSION_FORMAT {
        return Ok(build);
    }
    Err(mismatch_text(
        &format!("d3d8.dll ({build})"),
        &format!("writes the extension format {format}"),
    ))
}

/// The refusal of a live session whose d3d8.dll sent no hello record.
fn no_hello_text() -> String {
    mismatch_text("d3d8.dll (a build from before the handshake)", "sent no hello record")
}

/// The message of a refusal: the writer and what it writes, then this build and what it
/// reads, then what to do. The same form as the host crate's for the stream format.
fn mismatch_text(writer: &str, writes: &str) -> String {
    format!(
        "The parts of Numidium do not match.\n\
         {writer} {writes}.\n\
         numidium.exe ({}, {}) reads the extension format {EXTENSION_FORMAT}.\n\
         Install akulakhan.dll, numidium.exe and d3d8.dll from one archive.",
        nirender_wgpu::BUILD_ID,
        build_id()
    )
}

/// Ends this program for a d3d8.dll of another build: the refusal of the host crate writes
/// the lines into the log, then shows one message box and ends with the exit code that the
/// plugin reads (the plugin shows no second box). The refusal writes its lines without the
/// lock of stdout: another thread can hold that lock in a full log pipe. A replay (`replay`)
/// has no game, no log pipe and no box: it prints the lines and ends with the exit code.
fn stop_mismatch(message: &str, replay: bool) -> ! {
    if replay {
        for line in message.lines() {
            println!("{line}");
        }
        println!("make the capture again with this build");
        std::process::exit(nirender_wgpu::stream_format::EXIT_EXTENSION_FORMAT as i32);
    }
    nirender_wgpu::gpu::refuse(
        nirender_wgpu::stream_format::EXIT_EXTENSION_FORMAT,
        message,
        &format!("{message}\n\nClose this box: the game closes. nirender-host.log has the details."),
    )
}

/// True the first time `id` is seen: the log names an extension id without a reader once.
fn first_time(seen: &mut Vec<u32>, id: u32) -> bool {
    if seen.contains(&id) {
        return false;
    }
    seen.push(id);
    true
}

/// The length that a record of an extension id needs before its reader takes it: the fixed
/// part, and the variable parts that its counts name, as `tag::needed` of the host crate has
/// it for the records of the stream. A record shorter than its fixed part needs the fixed
/// part (the counts cannot be read yet). [`None`] for an id without a layout: the tune text,
/// the hello (its own check names both builds), and an id this build does not know.
fn extension_needed(id: u32, bytes: &[u8]) -> Option<usize> {
    let word = |at: usize| {
        bytes
            .get(at..at + 4)
            .map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
    };
    let sum = |parts: &[usize]| parts.iter().fold(0usize, |total, part| total.saturating_add(*part));
    // The ids of RECORD_VERSIONS are read at their version only: a record of another version
    // needs its version word, and its reader drops it.
    if record_version(id).is_some_and(|version| word(0) != version as usize) {
        return Some(4);
    }
    Some(match id {
        // The whole struct of its version; another version needs its version word only.
        ENVIRONMENT_ID => {
            if word(0) == Environment::VERSION as usize {
                size_of::<Environment>()
            } else {
                4
            }
        }
        // The version, the flags, the priority, the number of variables, the name (64), then
        // for each variable its name (64), its kind, its count and its floats.
        SHADER_STATE_ID => {
            if bytes.len() < 80 {
                return Some(80);
            }
            let mut at = 80usize;
            for _ in 0..word(12) {
                if bytes.len() < at.saturating_add(72) {
                    return Some(at.saturating_add(72));
                }
                at = sum(&[at, 72, word(at + 68).saturating_mul(4)]);
            }
            at
        }
        // The version, the ui flag; the path to the end.
        PICTURE_ID => 8,
        // The 15 words of its version; another version needs its version word only.
        SETTINGS_ID => {
            if word(0) == Settings::VERSION as usize {
                size_of::<Settings>()
            } else {
                4
            }
        }
        // The version, the number of slots, then for each its number, its size and its look
        // (at least 8 bytes).
        WATER_LOOKS_ID => {
            let mut at = 8usize;
            for _ in 0..word(4) {
                if bytes.len() < at.saturating_add(8) {
                    return Some(at.saturating_add(8));
                }
                at = sum(&[at, 4, word(at + 4).max(8)]);
            }
            at
        }
        // The version, the number of triangles, then 36 bytes for each.
        WATER_MASKS_ID => sum(&[8, word(4).saturating_mul(36)]),
        // The version, the number of groups, then a byte for each.
        VIS_GROUPS_ID => sum(&[8, word(4)]),
        // The version, the warning flag, the milliseconds; the text to the end.
        STATUS_ID => 12,
        // The version, the serial, the place (3 floats); the name of the cell to the end.
        PREFETCH_ID => 20,
        // Twelve words.
        LIGHT_SETTINGS_ID => lamp_values::LightSettings::BYTES,
        // The version, the number of records, then for each its radius, colour, flags and the
        // length of its id (16 bytes), and the id padded to 4 bytes.
        LIGHT_RECORDS_ID => {
            let mut at = 8usize;
            for _ in 0..word(4) {
                if bytes.len() < at.saturating_add(16) {
                    return Some(at.saturating_add(16));
                }
                at = sum(&[at, 16, word(at + 12).saturating_add(3) & !3]);
            }
            at
        }
        // The version and the number of calls.
        RELOAD_ID => 8,
        // Five words.
        WEATHER_ID => Weather::BYTES,
        // The version, the cell and the sea.
        MAP_TILE_ID => 16,
        // The version and the length of the text, then the text.
        LAYER_ID => sum(&[layer::HEAD, word(4)]),
        // The version and the number of switches, then a byte for each.
        SWITCHES_ID => sum(&[8, word(4)]),
        // The whole record of its version 1; another version needs its version word only.
        DEBUG_SHAPES_ID => nirender_wgpu::debug_shapes_format::needed(bytes),
        _ => return None,
    })
}

/// The number of calls in a reload record of version 1 ([`RELOAD_ID`]); [`None`] for another
/// version or a short record.
fn reload_count(bytes: &[u8]) -> Option<u32> {
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    (word(0)? == 1).then_some(word(4)?)
}

/// The cell of a map tile record of version 1 ([`MAP_TILE_ID`]) and the height of the sea; [`None`]
/// for another version or a short record.
fn read_map_tile(bytes: &[u8]) -> Option<([i32; 2], f32)> {
    let word = |at: usize| bytes.get(at..at + 4).map(|b| i32::from_le_bytes(b.try_into().unwrap()));
    (word(0)? == 1).then_some(([word(4)?, word(8)?], f32::from_bits(word(12)? as u32)))
}

/// The name of an extension id, for the line of a refused record.
fn extension_name(id: u32) -> &'static str {
    match id {
        ENVIRONMENT_ID => "environment",
        SHADER_STATE_ID => "shader state",
        PICTURE_ID => "picture request",
        SETTINGS_ID => "settings",
        TUNE_ID => "tune",
        WATER_LOOKS_ID => "water looks",
        WATER_MASKS_ID => "water masks",
        VIS_GROUPS_ID => "vis groups",
        STATUS_ID => "status text",
        PREFETCH_ID => "prefetch",
        HELLO_ID => "hello",
        LIGHT_SETTINGS_ID => "light settings",
        LIGHT_RECORDS_ID => "light records",
        RELOAD_ID => "reload",
        DEBUG_SHAPES_ID => "debug shapes",
        WEATHER_ID => "weather",
        MAP_TILE_ID => "map tile",
        LAYER_ID => "layer of the save",
        SWITCHES_ID => "switches",
        _ => "unknown",
    }
}

/// Runs the renderer with the distant land of MGE XE.
pub fn run(mut arguments: Vec<String>) {
    // The graphics API of the settings (`runtime.renderer_backend`), when the command line
    // names none: the plugin gives `--backend` only for a test.
    if !arguments.iter().any(|argument| argument == "--backend") {
        let document = ConfigDocument::open(Path::new(".").join(FILE_NAME));
        if let Some(backend) = document.settings().runtime.renderer_backend.argument() {
            arguments.extend(["--backend".to_string(), backend.to_string()]);
        }
    }
    // A replay draws the files that are there. A game session makes them again first when
    // they do not match the job of mgeXE.toml.
    let live = arguments.iter().any(|argument| argument == "--live");
    // A replay's view comes only from its arguments, which the crate does not take: they go
    // out of the list here, and a wrong one ends the program in the closure below, after the
    // log is set up, so that its line is in the log.
    let debug_view = DebugView::from_arguments(&mut arguments, !live);
    // The distant land starts after the log of the helper is set up: its lines are in it.
    nirender_wgpu::run_with(arguments, move || -> Option<Box<dyn Extension>> {
        let debug_view = debug_view.unwrap_or_else(|problem| {
            eprintln!("debug view: {problem}");
            std::process::exit(2);
        });
        // The core files before every pipeline, and before the core mods, whose checks take
        // the texts chosen here.
        core_files::use_files(&|name| core_file(Path::new("."), name), &build_id(), &|file, text| {
            core_files::with_candidate(file, text, check_core_files)
        });
        let mut land = DistantLand::start(Path::new("."), live);
        land.debug_view = debug_view;
        Some(Box::new(land))
    });
}

/// The light of the game's world draw that the land, the statics, the grass and the post
/// shaders take: the sun, if the draw has one, and the ambient light. The values of
/// [`SceneView`].
#[derive(Clone, Copy)]
struct SceneLight {
    sun_direction: Option<[f32; 3]>,
    sun_color: [f32; 3],
    sun_ambient: [f32; 3],
    ambient: [f32; 3],
}

impl SceneLight {
    fn of(scene: &SceneView) -> Self {
        Self {
            sun_direction: scene.sun_direction,
            sun_color: scene.sun_color,
            sun_ambient: scene.sun_ambient,
            ambient: scene.ambient,
        }
    }

    /// The ambient light: the ambient sum of the scene and the ambient colour of the sun. A
    /// draw without a sun has a sun ambient of 0.
    fn ambient(&self) -> [f32; 3] {
        core::array::from_fn(|i| self.ambient[i] + self.sun_ambient[i])
    }

    /// The sun colour and the ambient light of the land and the statics. Without a sun in the
    /// draw, the sun colour is 0 and the ambient light is that of the scene only.
    fn land(&self) -> ([f32; 3], [f32; 3]) {
        let sun_color = match self.sun_direction {
            Some(_) => self.sun_color,
            None => [0.0; 3],
        };
        (sun_color, self.ambient())
    }
}

/// The time of the animated textures of the distant statics: the time of the simulation of
/// the game, as `ehTime` of the Direct3D 9 path, which stops in a menu; the time of this
/// program before the first environment record.
fn game_time(environment: Option<Environment>, started: Instant) -> f32 {
    environment.map_or_else(|| started.elapsed().as_secs_f32(), |e| e.time)
}

/// The startup generation of distant land: when the output does not match the generation
/// job of mgeXE.toml, the generator makes it again, in a process of its own
/// ([`crate::land_process`]), which writes into this program's log. Runs on the loader thread.
/// False when the output is not usable after it.
fn generate_at_start() -> bool {
    let Ok(root) = std::env::current_dir() else {
        println!("distant land: no folder of the game; no startup generation");
        return true;
    };
    crate::land_process::prepare(&root)
}

/// The output check of a game session without the automatic rebuild, at every start: the distant land loads only when its output opens as a Routine
/// snapshot. Runs on the loader thread.
fn check_output_at_start() -> bool {
    let Ok(root) = std::env::current_dir() else {
        println!("distant land: no folder of the game; no output check");
        return true;
    };
    crate::startup_generation::usable_or_say(crate::startup_generation::check_output(&root.join("Data Files")))
}

/// The weather of the game, record 16 ([`WEATHER_ID`]): the twin of `Deviceless::Weather` in
/// `mged3d8device.cpp`. Its version is its entry in [`RECORD_VERSIONS`]. The handshake check
/// does not see a change of this layout with no change of the version: such a change needs
/// another [`EXTENSION_FORMAT`] by hand.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Weather {
    version: u32,
    /// No flag yet: kept for later.
    flags: u32,
    /// The weather now, as the game's index (0 clear to 9 blizzard).
    now: u32,
    /// The weather it changes to; the same as `now` when the weather does not change.
    next: u32,
    /// The ratio of the change, 0 to 1.
    ratio: f32,
}

impl Weather {
    /// The bytes of the record.
    const BYTES: usize = 20;

    /// Reads the record; [`None`] for a short record or another version than its entry in
    /// [`RECORD_VERSIONS`].
    fn read(bytes: &[u8]) -> Option<Weather> {
        const VERSION: u32 = version_of(WEATHER_ID);
        let weather: Weather = bytemuck::pod_read_unaligned(bytes.get(..Self::BYTES)?);
        (weather.version == VERSION).then_some(weather)
    }

    /// The `weather` of the post shaders' uniform: the weather now, the weather it changes
    /// to, the ratio, and 1 when a record came; all 0 without one (an older d3d8.dll or
    /// capture). The library of the shaders clamps the indices to 0 to 9.
    fn uniform(weather: Option<Weather>) -> [f32; 4] {
        match weather {
            Some(w) => [w.now as f32, w.next as f32, w.ratio, 1.0],
            None => [0.0; 4],
        }
    }
}

/// The bits of [`Environment::flags`]: the names of `EnvironmentFlag` in
/// `d3d8/cpp/mge/environmentflags.h`, which d3d8.dll sets (a test compares the two).
mod environment_flag {
    /// The fog is exponential.
    pub const EXP_FOG: u32 = 1;
    /// The camera is under water.
    pub const UNDER_WATER: u32 = 2;
    // 4 is not used since version 10: the scene says if the cell is like an exterior
    // ([`SceneView::like_exterior`](nirender_wgpu::SceneView::like_exterior)).
    /// Version 2: the scattering of the atmosphere is on for this frame.
    pub const SCATTER: u32 = 8;
    /// The camera is in a water volume; the level of the water is the top of the volume.
    pub const IN_WATER_VOLUME: u32 = 16;
    /// The camera is in a dry space.
    pub const CAMERA_DRY: u32 = 32;
    /// The game is in a menu.
    pub const MENU: u32 = 64;
    /// A mouse click in this frame: the picture kept for a menu ends.
    pub const MOUSE_CLICK: u32 = 128;
    /// A game was loaded: the renderer starts the prefetch of the distant land
    /// (`DistantLand::prefetch`) and says when the distant land is there.
    pub const GAME_LOADED: u32 = 256;
    /// Version 11: the engine mixes its sun, ambient and fog colours with `underwater_col` by
    /// `underwater_weight` in this frame ([`super::Environment::underwater_mix`]).
    pub const ENGINE_LIGHT_UNDERWATER: u32 = 512;

    /// Each bit with its name in `environmentflags.h`.
    #[cfg(test)]
    pub const CPP: [(&str, u32); 9] = [
        ("ExpFog", EXP_FOG),
        ("Underwater", UNDER_WATER),
        ("Scatter", SCATTER),
        ("InWaterVolume", IN_WATER_VOLUME),
        ("CameraDry", CAMERA_DRY),
        ("Menu", MENU),
        ("MouseClick", MOUSE_CLICK),
        ("GameLoaded", GAME_LOADED),
        ("EngineLightUnderwater", ENGINE_LIGHT_UNDERWATER),
    ];
}

/// The state of the game for a frame, from the 32-bit part of MGE XE. The layout is that of
/// `Deviceless::Environment` in `mged3d8device.cpp`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Environment {
    version: u32,
    /// The bits of [`environment_flag`].
    flags: u32,
    near_view_range: f32,
    fog_start: f32,
    fog_end: f32,
    fog_exp_start: f32,
    fog_exp_divisor: f32,
    fog_near_start: f32,
    fog_near_end: f32,
    nice_weather: f32,
    /// Version 12: the two per-pixel light multipliers that were here are removed (W814).
    wind_scaling: f32,
    /// The eye of the game when it wrote this record. Nothing reads it: the eye of a call is that
    /// of its scene.
    eye: [f32; 3],
    /// Version 2. [`environment_flag::SCATTER`]: the scattering of the atmosphere is on for this
    /// frame. The direction to the sun, turned at the horizon when the sun is not visible, as `sunPos`
    /// of the shaders of the Direct3D 9 path is (`DistantLand::setView`).
    sun_pos: [f32; 3],
    sky_col: [f32; 3],
    /// The fog colour of the weather, before the scattering changed it.
    fog_col_far: [f32; 3],
    outscatter: [f32; 3],
    inscatter: [f32; 3],
    sky_scatter_far: [f32; 4],
    /// Version 3, for the grass: the smooth wind, the position of the player with 1 when it
    /// is known, and the time of the simulation of the game.
    wind: [f32; 2],
    foot_pos: [f32; 3],
    foot_valid: u32,
    time: f32,
    /// Version 4, for the water: the level of the water of the cell, the visibility of the
    /// sun (0 to 1), and 1 when the cell has water.
    water_level: f32,
    sun_vis: f32,
    has_water: u32,
    /// Version 5: the name of the interior cell as the game has it, padded with zeros (the
    /// key of its world space in `usage.data`); all zeros in an exterior.
    interior_name: [u8; 64],
    /// Version 6, for the dynamic waves: the rain of the weather (1 for rain and snow, 1.5
    /// for a thunderstorm, below 0 for none, mixed between the two weathers of a change),
    /// and the height of the player.
    precipitation: f32,
    player_height: f32,
    /// Version 7: how much of the night there is, 1 at night and 0 in the day, from the
    /// hour against the weather's sunrise and sunset spans on the game side. Before the first
    /// record, the helper takes the night from the sun's colour ([`distant_lights::night_of`]).
    night: f32,
    /// Version 8: the height of the engine's water plane (`MWBridge::WaterPlaneHeight`): -1
    /// in an exterior, the cell's water level in an interior, the lowest float in a cell
    /// without water. The camera is above the sea above it.
    water_plane: f32,
    /// Version 9: the grid of the player's exterior cell (`MWBridge::getExteriorGrid`), and 1
    /// when the player is in an exterior. The game has that cell and the eight around it.
    exterior_grid: [i32; 2],
    exterior_grid_valid: u32,
    /// Version 11: the colour of the water and the weight by which the engine mixes it into its
    /// light under water (Morrowind.ini `[Weather]` Underwater Color and Underwater Color
    /// Weight), in each record; [`environment_flag::ENGINE_LIGHT_UNDERWATER`] says when the engine
    /// mixes.
    underwater_col: [f32; 3],
    underwater_weight: f32,
}

impl Environment {
    /// The version of the record that this build reads, the one `Deviceless::sendEnvironment`
    /// writes.
    const VERSION: u32 = 12;

    /// The range of x and y of the cells that the game has loaded, `[min x, min y, max x, max
    /// y]`: the player's cell and the eight around it, as `loadedCells` of the Direct3D 9
    /// path has them. Not the cells of the camera, which a free camera or a long third-person
    /// offset puts elsewhere. Empty when the player is in no exterior.
    fn loaded_cells(&self) -> [f32; 4] {
        if self.exterior_grid_valid == 0 {
            return [0.0; 4];
        }
        let [x, y] = self.exterior_grid.map(|grid| grid as f32);
        [(x - 1.0) * CELL, (y - 1.0) * CELL, (x + 2.0) * CELL, (y + 2.0) * CELL]
    }

    /// Reads the record; [`None`] for a short record or another version.
    fn read(bytes: &[u8]) -> Option<Environment> {
        let environment: Environment = bytemuck::pod_read_unaligned(bytes.get(..size_of::<Environment>())?);
        (environment.version == Self::VERSION).then_some(environment)
    }

    /// The height of the sea for the tests "above the sea" of the Direct3D 9 path: the
    /// engine's water plane.
    fn sea_plane(&self) -> f32 {
        self.water_plane
    }

    /// The colour of the water and the weight by which the engine mixes it into its sun,
    /// ambient and fog colours in this frame ([`environment_flag::ENGINE_LIGHT_UNDERWATER`]);
    /// [`None`] when it does not mix.
    fn underwater_mix(&self) -> Option<([f32; 3], f32)> {
        (self.flags & environment_flag::ENGINE_LIGHT_UNDERWATER != 0)
            .then_some((self.underwater_col, self.underwater_weight))
    }

    /// The height of the water surface that MGE XE draws: the engine's water plane, or the top
    /// of the water volume the camera is in ([`environment_flag::IN_WATER_VOLUME`]). A cell without
    /// water gives the level of the record, as Direct3D 9 draws it.
    fn surface_level(&self) -> f32 {
        if self.flags & environment_flag::IN_WATER_VOLUME == 0 && self.has_water != 0 {
            self.water_plane
        } else {
            self.water_level
        }
    }

    /// The values of the sky of MGE XE ([`sky_shader`] has their places). The caller checks
    /// [`sky_scattering`] first. The clouds hook has the sun colour and the ambient light of the
    /// land from `light`. `eye` is the eye of
    /// the scene: the dome has the scattering only with the eye above the sea.
    fn sky(&self, light: &LightFacts, eye: [f32; 3]) -> [[f32; 4]; 8] {
        let ScatteringNumbers { sky, altitude } = ScatteringNumbers::of(self);
        let (sun_color, ambient) = (light.land_sun, light.lit_ambient);
        let far_fog = FrameFacts::of(self).record_far_fog;
        [
            [far_fog[0], far_fog[1], far_fog[2], self.sun_vis],
            [self.sky_col[0], self.sky_col[1], self.sky_col[2], self.nice_weather],
            [sky[0], sky[1], sky[2], if eye[2] > self.sea_plane() { 1.0 } else { 0.0 }],
            [self.sun_pos[0], self.sun_pos[1], self.sun_pos[2], ambient[0]],
            [self.outscatter[0], self.outscatter[1], self.outscatter[2], ambient[1]],
            [self.inscatter[0], self.inscatter[1], self.inscatter[2], ambient[2]],
            [altitude[0], altitude[1], altitude[2], 0.0],
            [sun_color[0], sun_color[1], sun_color[2], self.time],
        ]
    }
}

/// What the loader thread gives to the renderer: the terrain and the bytes of its five DDS
/// files.
struct Loaded {
    terrain: TerrainFile,
    atlas: Vec<u8>,
    material: Vec<u8>,
    material_flags: Vec<u8>,
    patch_albedo: Vec<u8>,
    blend_patterns: Vec<u8>,
}

struct Mesh {
    vertices: wgpu::Buffer,
    indexes: wgpu::Buffer,
    index_count: u32,
    center: [f32; 3],
    radius: f32,
}

struct Gpu {
    pipelines: LandPipelines,
    /// The layout of `pipelines`: a reload of the core mods makes them again in it
    /// ([`DistantLand::reload_land`]).
    pipeline_layout: wgpu::PipelineLayout,
    /// The samples of the pipeline of the frame. A pass with another count (a view of its own
    /// into a rendered texture has one) takes the pipelines of a picture.
    samples: u32,
    /// Group 1 of the land ([`LandUniforms`] and the textures), the same in the main view and
    /// in the mirror; group 0 is the view group ([`view::ViewBinding`]).
    group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    /// The depth of the land from the sun, for the two layers of the shadow map: the view
    /// group only.
    shadow_pipeline: wgpu::RenderPipeline,
    meshes: Vec<Mesh>,
    /// The height of the land from above, for the post shaders.
    land_height: land_height::LandHeight,
    /// The numbers of the header of `terrain.bin` for the shader.
    terrain: [f32; 4],
    atlas: [f32; 4],
    atlas_more: [f32; 4],
    patterns: [f32; 4],
}

/// The pipelines of the land that draw its colour, made with the lighting hooks of one build
/// ([`land_pipelines`]). Each has the same as lines when the device has the line mode: for a
/// frame in which the game draws in wireframe (see `SceneView::wireframe`).
struct LandPipelines {
    fill: wgpu::RenderPipeline,
    lines: Option<wgpu::RenderPipeline>,
    /// The land in the mirror of the water: one side only.
    mirror: wgpu::RenderPipeline,
    mirror_lines: Option<wgpu::RenderPipeline>,
    /// A view of its own into a rendered texture: one sample, both sides.
    picture: wgpu::RenderPipeline,
    picture_lines: Option<wgpu::RenderPipeline>,
}

/// The settings of the light for each pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PixelLight {
    on: bool,
    /// Only in interior cells.
    interiors_only: bool,
    /// The number that the radius of a light is multiplied with for its end; 0: no end.
    fade: f32,
    /// The original lights of the game (`distant_land.per_pixel_original_lights`).
    original: bool,
}

impl PixelLight {
    /// The light for each pixel is on in a cell.
    fn active(self, interior: bool) -> bool {
        self.on && (interior || !self.interiors_only)
    }
}

/// The parts of the pass report that a kind of the distant sprites has.
struct SpriteParts {
    /// The choice on the GPU, in the main view and in a view of its own.
    cull: &'static str,
    /// The draw before the world.
    draw: &'static str,
    /// The draw in the game's blend: the main view only.
    blend: &'static str,
}

fn sprite_parts(kind: Kind) -> SpriteParts {
    match kind {
        Kind::Points => SpriteParts {
            cull: part::GLOW_CULL,
            draw: part::GLOWS,
            blend: part::GLOWS_BLEND,
        },
        Kind::Smoke => SpriteParts {
            cull: part::SMOKE_CULL,
            draw: part::SMOKE,
            blend: part::SMOKE_BLEND,
        },
    }
}

/// The facts of distant land that the decisions of a frame read (W341 step B), fixed in `frame`
/// once its settings, its loads and the cell's facts are final. The fields they come from can
/// change later in the frame (`after_frame` finishes a load and applies settings); no decision
/// reads those fields after this.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct DistantFacts {
    /// Distant land is on (`enabled`).
    on: bool,
    /// The cell has a world space of the distant land (`distant_cell`).
    cell: bool,
    /// The terrain is on the GPU.
    terrain: bool,
    /// The cell is like an exterior (`like_exterior`).
    like_exterior: bool,
}

impl DistantFacts {
    /// Distant land in the frame, with its terrain on the GPU: the shadow map, the fog range, the
    /// blend and the sky of the frame.
    fn distant(self) -> bool {
        self.on && self.cell && self.terrain
    }
}

/// The answers of a frame that the crate and the frame's later calls take (W341 step B), made
/// at the end of `frame`'s state, when the water and the post objects are made. Each path of
/// `frame` writes them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FrameAnswers {
    /// The picture kept under a menu shows: no part of the extension runs.
    UnderMenu,
    World(WorldAnswers),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct WorldAnswers {
    /// The chain of post shaders, or why the frame has none.
    chain: Option<Skip>,
    /// The caustics under the sea, or why the frame has none.
    sea_caustics: Option<Skip>,
}

/// The plan of a picture (W341 step B): made at `before_world` from the frame's answers, the
/// picture's scene and the environment, and kept for the picture's later calls (`draw_water_plane`,
/// the held calls, `after_world`). `frame` makes one too, so that no call takes the plan of the
/// frame before. It never gives more than the frame's answers promised. It keeps the decisions;
/// the values of the water (the camera, the sun, the fog) are those of each call's scene.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    /// Why the extension's parts of the world do not run (under a menu, no distant land), or
    /// nothing.
    world: Option<Skip>,
    /// Why the terrain is not drawn, or nothing.
    terrain: Option<Skip>,
    /// Why the picture has no water plane of the cell, or nothing.
    water: Option<Skip>,
    /// Why the picture has no surfaces of water volumes, or nothing.
    volumes: Option<Skip>,
    /// The reflection in the water. The mirror's cull set, its pass, the one-colour fill and
    /// their notes read it.
    reflection: Reflection,
}

/// The reflection in the water of a picture (W341 step B): the mirror, one colour, or none with
/// its reason.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reflection {
    /// The land, the sky and the statics, mirrored, in a pass of their own.
    Mirror,
    /// One colour: a cell without the distant land (`clearReflection` of the Direct3D 9 path),
    /// or an interior without `reflect_interiors`.
    Fill,
    None(Skip),
}

/// The plan of a view of its own (W341 step B): made from the frame's answers, the view's parts
/// and its scene at each of its three calls. It reads nothing that changes within a frame, so the
/// three calls get one answer. What a call makes for its set (the claim of a place, the groups
/// and sets of the view) stays at the draw.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ViewPlan {
    /// Why the view gets none of the extension's parts of the world (under a menu, no distant
    /// land), or nothing.
    world: Option<Skip>,
    /// The view has an orthographic projection (the local map's camera): its depth terms are not
    /// those of a perspective one, so it gets no land.
    orthographic: bool,
    /// Why the land is not ready for the view (no terrain in the frame's facts), or nothing.
    land: Option<Skip>,
    /// Why the terrain is not drawn in the view, or nothing.
    terrain: Option<Skip>,
    /// Why the statics are not drawn in the view (not in the options, `MGE_XE_SKIP`), or nothing.
    statics: Option<Skip>,
    /// Why the points of light and the smoke are not drawn in the view, by [`Kind`], or nothing.
    /// The option of the glows has the smoke too.
    sprites: [Option<Skip>; 2],
    /// Why the grass is not drawn in the view, or nothing.
    grass: Option<Skip>,
    /// Why the post chain does not run on the view, or nothing.
    post: Option<Skip>,
    /// The view asks for the water of MGE XE, which a view of its own does not draw.
    water_asked: bool,
}

/// The plan before the first frame.
const NO_FRAME: &str = "no frame yet";

impl Default for Plan {
    fn default() -> Plan {
        Plan {
            world: Some(NO_FRAME),
            terrain: Some(NO_FRAME),
            water: Some(NO_FRAME),
            volumes: Some(NO_FRAME),
            reflection: Reflection::None(NO_FRAME),
        }
    }
}

pub struct DistantLand {
    enabled: bool,
    /// The water is wanted: distant land is on, or only distant water is (`USE_DISTANT_WATER`,
    /// as `distantWater` of the Direct3D 9 path), by the flags alone. It does not need the
    /// land: a frame without terrain on the GPU (the land off, or never loaded) has the water
    /// with a one-colour reflection and no far water. The water-only picture equals that of
    /// Direct3D 9 (mean difference 0.73 of 255; E:/nirender-keep/d82-water-noui-2026-11-03/NUMBERS.txt,
    /// section 5).
    water_on: bool,
    /// `views.full_tier_max`: how many views of a frame get the parts that a mod asks for with
    /// `mge.camera.setViewOptions`. The number is the helper's places for the session
    /// ([`view::TierViews::new`]).
    full_tier_max: usize,
    /// The distances of the settings of MGE XE, in the units of the game.
    draw_distance: f32,
    settings_fog: (f32, f32),
    environment: Option<Environment>,
    /// The last weather record ([`WEATHER_ID`]), or none yet.
    weather: Option<Weather>,
    loading: Option<Receiver<Result<Loaded, String>>>,
    /// The start check of a game session (the startup generation, or the output check
    /// without the automatic rebuild): when it is done, whether the distant land is usable
    /// after it (false: no usable output; the reason is on the log).
    generation: Option<Receiver<bool>>,
    /// The folder of the statics to start after the start check.
    statics_after_generation: Option<PathBuf>,
    gpu: Option<Gpu>,
    /// The fog distances for the near cells of the frame, when the terrain is in it.
    near_fog: Option<(f32, f32)>,
    /// The settings of the light for each pixel.
    per_pixel: PixelLight,
    /// `distant_land.pbr_lights` is "bright": [`PerPixel::bright`].
    pbr_bright: bool,
    /// `distant_land.clustered_lights`: [`FrameParameters::clustered_lights`].
    clustered_lights: bool,
    /// `distant_land.land_blend` with its test switches: [`nirender_wgpu::LandBlendMode::of`].
    land_blend: nirender_wgpu::LandBlendMode,
    /// The tune `lights world` or `lights engine`: [`FrameParameters::world_lights`].
    world_lights: bool,
    /// The debug view of the frame. Its lights view: a draw lit for each pixel shows only the
    /// light it takes (the world variant `VIEW_LIGHTS`), without its material, its textures and the fog:
    /// a seam of the lights is a step at the edge of a shape.
    debug_view: DebugView,
    /// The shapes of the line source `lua`, from the records [`DEBUG_SHAPES_ID`].
    lua_shapes: lua_shapes::LuaShapes,
    /// The world of the frame is in an interior cell.
    interior: bool,
    /// The cell of the frame is an exterior, or an interior that is like one: the fact of the
    /// environment, and an exterior without it. The sky with the scattering, the shadow map
    /// and the distant statics are for such a cell, as `IntLikeExterior(true)` of the
    /// Direct3D 9 path has them.
    like_exterior: bool,
    /// The cell of the frame has a world space of the distant land: an exterior, or an
    /// interior cell with statics in `usage.data` (`isDistantCell` of the Direct3D 9 path).
    distant_cell: bool,
    /// The facts, the answers and the plan of the frame (W341 step B).
    facts: DistantFacts,
    answers: FrameAnswers,
    plan: Plan,
    /// The light for each pixel of this frame, or [`None`].
    shade: Option<PerPixel>,
    /// The particle systems of this frame take the light of the original engine
    /// ([`DistantLand::takes_engine_light`]).
    engine_particles: bool,
    /// The core mods of the session (`Data Files/shaders/core-mods`): the hooks of the shaders
    /// and the values of the shadow, shared with the homes that take them at their first build.
    core_mods: core_mods::Shared,
    /// The texts of the world shader to try after its text failed on the device (W317): attempt
    /// n of [`Extension::shader_fallback`] drops the units of entry n - 1. Made at the text that
    /// failed: each unit of the world alone, then all of them.
    world_trials: Vec<Vec<core_mods::ModFile>>,
    /// The error of the device with the world shader's text that failed, for the log.
    world_error: String,
    /// The sun of the frame for the shadow of a draw: the direction the light goes in and
    /// its colour, from the scene's sun (the weather's sky light, the plugin's scene record),
    /// [`None`] when the scene has none. A draw's own directional light never serves: it can
    /// be a mod's light. For a stream without the scene record the renderer gives the sun of
    /// the engine's draw in [`SceneView::sun_direction`].
    scene_sun: Option<([f32; 3], [f32; 3])>,
    /// How much of the day there is (1 less the night of the frame). The sun casts no
    /// shadow at night, and the shadow fades through dusk and dawn with the game's ambient
    /// of the hour. 0 means no shadow map for the frame.
    shadow_day: f32,
    /// The loads complete before a frame: a capture file, where each frame must be the same.
    synchronous: bool,
    /// Each part that the settings want at the start is made ([`DistantLand::make_early`]).
    early_made: bool,
    blend: Option<blend::Blend>,
    /// The caustics under the water; [`None`] before the first frame with them.
    caustics: Option<caustics::Caustics>,
    /// The setting `distant_land.water.caustics_intensity`: 0 is none.
    caustics_intensity: f32,
    /// The setting `distant_land.fog.interior_end`, in units: where the draws of the game
    /// end in an interior and under the water.
    interior_fog_end: f32,
    /// The last state of each post shader that a mod loaded, and the names whose state the
    /// post chain does not have yet.
    shader_states: Vec<post::ShaderState>,
    shader_states_new: Vec<String>,
    /// The picture files that a mod asked for and that the renderer did not take yet.
    pictures: Vec<PictureRequest>,
    /// The last status text of MGE XE: the text, true for a warning or an error, and the
    /// time at which it goes away.
    status: Option<(String, bool, Instant)>,
    /// The time of the last status text in the log.
    status_logged: Option<Instant>,
    /// The messages for MGE XE of this frame ([`Extension::messages`]).
    messages_out: Vec<(u32, Vec<u8>)>,
    /// [`LOADED`] was said.
    loaded_said: bool,
    /// After a game load or a teleport: the start of the wait for the statics, and the world
    /// frames since then.
    arrival: Option<(Instant, u32)>,
    /// The place of a teleport or of a wait of a game load (record 10): the world space and the eye, until a
    /// world frame comes; and the number of the wait that [`ARRIVED`] answers (0 for none).
    prefetch: Option<(Vec<u8>, [f32; 3])>,
    arrival_serial: u32,
    /// The build id of d3d8.dll from its hello record ([`HELLO_ID`]), once it came.
    hello: Option<String>,
    /// The engine's light settings from record 12 ([`LIGHT_SETTINGS_ID`]), once it came.
    light_settings: Option<lamp_values::LightSettings>,
    /// The game's light records from record 13 ([`LIGHT_RECORDS_ID`]), once they came.
    light_records: Option<Arc<lamp_values::LightRecords>>,
    /// The extension ids without a reader in this build that came: each is in the log once.
    unknown_ids: Vec<u32>,
    /// The ids whose first refused record is in the log, and the refused records counted.
    refused_ids: Vec<u32>,
    extension_refused: u32,
    /// The cell of the map tile record ([`MAP_TILE_ID`]) whose tile has not come yet.
    map_tile_cell: Option<[i32; 2]>,
    /// The height of the sea of the last map tile record.
    map_tile_sea: f32,
    /// The objects of the map tiles ([`map_tile`]).
    map_tiles: Option<map_tile::MapTiles>,
    /// The map tiles drawn, and the draws in them.
    map_tiles_drawn: u32,
    map_tile_draws: u64,
    /// The reasons why a map tile was not drawn, each once.
    map_tile_refusals: Vec<Skip>,
    /// True when an environment record of another version came and is in the log.
    environment_version_logged: bool,
    /// The first record of the frame that changed what this extension draws (all but the
    /// environment, the status text and a picture request), by its name: `frame_changed`
    /// gives it to the count of the GPU objects, with the loads.
    changed: Option<&'static str>,
    /// The parameters that a person can change while the game runs (tunables.rs).
    tunables: tunables::Tunables,
    /// The parts left out for a test, changed by a tune (live_parts.rs).
    live_parts: live_parts::LiveParts,
    /// The last settings record of MGE XE, and the one that the renderer follows.
    settings: Option<Settings>,
    settings_applied: Option<Settings>,
    /// The draw distance and the end of the last static tier of the last log line, in
    /// cells: a mod can change them in each frame (a zoom), and the log tells a change of
    /// a quarter of a cell or more.
    settings_told_distance: (f32, f32),
    statics: Option<statics::Statics>,
    /// The distant lights (`lights.data`), and the buffers of their lamps that the land and
    /// the statics read; [`None`] before the first frame.
    lights: Option<distant_lights::DistantLights>,
    light_binding: Option<lamp_grid::LampBinding>,
    /// The rebuilds of the lamps' list and grid on a worker, and their counts for the log at the
    /// end.
    lamp_rebuilds: lamp_grid::LampRebuilds,
    /// The line that the lamps wait for the light settings (record 12) is in the log.
    lamps_wait_told: bool,
    /// The frames of the session.
    frames_seen: u64,
    /// The block of the lights file for the cell of the frame ([`lamp_grid::lamp_block_key`]): the
    /// smoke's, which needs no grid of the lamps.
    cell_block: Option<distantland::mge_xe::lights::Key>,
    /// The block of the cell while the grid of the lamps in use is of it: the lamps may light
    /// it, and the glows are that block's (W630). [`None`] in a cell without lamps, and from a
    /// change of the block until the grid of the new block is in use.
    lit_block: Option<distantland::mge_xe::lights::Key>,
    /// The strength of the lamps' light in the last log line about it.
    lamp_strength_logged: f32,
    /// The darkness of the main view of the frame, made one time in `before_world`: the lamps'
    /// light and the points of light (the views of their own too) read it.
    darkness: lamp_grid::Darkness,
    /// The colour of the distant smoke in the light of the main view of the frame, made with the
    /// darkness ([`distant_lights::smoke_ash`]).
    smoke_ash: [f32; 3],
    /// The log line of the lamps' haze (D498).
    haze_route: lamp_grid::HazeRoute,
    /// The log line of the lamps' flicker and pulse (W449 step 4).
    flicker_route: lamp_grid::FlickerRoute,
    /// The view group (group 0) of the pipelines of MGE XE that take it; [`None`] before the
    /// first frame.
    view_binding: Option<view::ViewBinding>,
    /// The shadow map, when the settings have shadows; [`None`] before the first frame. True
    /// when the map is made in this frame.
    shadow: Option<Shadow>,
    shadow_in_frame: bool,
    shadows_enabled: bool,
    /// The temporal history of the sun's shadow (`shadow_temporal.rs`): its GPU objects, made at
    /// the first resolve; the rules of its reset; and what this frame knows for its resolve and
    /// its receivers, [`None`] in a frame without it (the tunable `shadow.temporal` off, no
    /// shadow map, a kept menu picture).
    shadow_temporal: Option<shadow_temporal::ShadowTemporal>,
    shadow_history: shadow_temporal::History,
    temporal_frame: Option<shadow_temporal::TemporalFrame>,
    /// The classes that cast sun shadows ([`Settings::shadow_casters`]). With none, the frame
    /// has no shadow map.
    shadow_casters: u32,
    /// How far from the camera the characters and the loose objects cast
    /// ([`Settings::shadow_actor_distance`]).
    actor_distance: f32,
    /// How far the grass goes, in view ranges of the game ([`Settings::grass_distance`]).
    grass_distance: f32,
    /// How far it goes away around an object of a mod, and how much that changes from place to place
    /// ([`Settings::grass_clearance`]).
    grass_clearance: (f32, f32),
    /// The table's casts into the cascades in the session (W437), for the line at the end.
    table_casts: shadow::TableCasts,
    /// The shadows of the point lights (the tunable `point_lights.shadows`), [`None`] while they are off.
    point_light_shadows: Option<point_light_shadows::PointLightShadows>,
    /// The camera, the time since the last frame and the time of this one, for them.
    lamp_eye: [f64; 3],
    lamp_step: f32,
    lamp_clock: Instant,
    /// The cast switches changed: the next shadow map writes its casters in a line
    /// ([`CastersLine`]).
    casters_to_report: bool,
    shadow_resolution: u32,
    /// The anisotropic filter of the settings (`graphics.anisotropy`): 1 is none.
    anisotropy: u16,
    /// How the sky's bilinear maps (the moons, the glare) are read (`graphics.sky_map_filter`, W632).
    sky_map_filter: nirender_wgpu::SkyMapFilter,
    /// The samples for each pixel of the frame (`graphics.anti_aliasing`): 1 is none. The
    /// renderer draws the pass of the game into multisampled targets with more.
    samples: u32,
    /// The room of the texture arrays (`runtime.renderer_texture_slots`): 0 is automatic.
    texture_slots: u32,
    /// The frames that may wait for the GPU (`runtime.renderer_frame_latency`).
    frame_latency: u32,
    /// The order of the draws that the engine does not sort (`render.table_order`, W563).
    table_order: nirender_wgpu::TableOrder,
    /// The tone curve (`render.tone_curve`, W765): the curve of MGE XE on each draw lit for each
    /// pixel in "mge", else the tone step at the end of the frame ([`tones_at_end`]).
    tone_curve: mge_config::ToneCurve,
    /// The curve that the settings ask for. It differs from `tone_curve` only until the next frame
    /// starts, when one of the two is "mge": the world shader's text changes then
    /// ([`Extension::world_shader_changed`]).
    tone_wanted: mge_config::ToneCurve,
    /// The tone mode changed with the text of the world shader: this frame makes the other
    /// pipelines that hold it again ([`DistantLand::renew_tone_pipelines`]).
    tone_changed: bool,
    /// The GPU time in ms of a frame's made mip levels (`render.mip_budget_ms`, W770): 0 is
    /// the fixed budget of blocks.
    mip_budget_ms: f32,
    /// The PBR maps of the textures light them (`render.pbr_materials`, W755).
    pbr_materials: bool,
    /// The green of the spec maps is the smoothness (`render.pbr_green`).
    pbr_smoothness: bool,
    /// Whether the window waits for the refresh of the screen (`graphics.vsync`, any
    /// interval but `immediate`).
    vsync: bool,
    /// The post-processing chain, when the settings have shaders; [`None`] before the first
    /// frame with the water (it needs the wave texture).
    post: Option<Post>,
    post_enabled: bool,
    /// The tone step at the end of a global mode (W766 commit 6) for a frame without the chain
    /// and for the picture that a menu keeps; made at its first frame.
    tone_end: Option<post::ToneEnd>,
    /// The picture kept under a menu (`runtime.menu_caching`), and its state: a picture is
    /// kept; this frame shows it (no work of distant land); this frame keeps a new one.
    menu_keep: Option<menu_keep::MenuKeep>,
    menu_kept: bool,
    menu_keeping: bool,
    post_chain: Vec<String>,
    /// `render.hdr_reaction_time`: the seconds that the HDR measure takes to follow the picture.
    hdr_reaction: f32,
    /// The folder of the game (the current folder), for the files of the shaders.
    root: PathBuf,
    /// The water, when its wave texture was found; [`None`] before the first frame.
    water: Option<Water>,
    water_enabled: bool,
    /// The dynamic waves (`distant_land.water.dynamic_ripples`), their wave height
    /// (`wave_height`, 0 to 250), and their simulation; [`None`] before the first frame
    /// with them.
    ripples_enabled: bool,
    wave_height: f32,
    ripples: Option<ripples::Ripples>,
    /// The blur of the reflection in the water (`distant_land.water.blur_reflections`),
    /// and its kind: sharp at the waterline (`blur_contact_hardening`), or the even blur
    /// of the Direct3D 9 path.
    blur_reflections: bool,
    blur_contact: bool,
    /// The size of the reflection in the water (`distant_land.water.reflection_resolution`),
    /// the same for the whole session.
    reflection_resolution: ReflectionResolution,
    /// The parts of the reflection in the water of the sea, as `renderWaterReflection` of the
    /// Direct3D 9 path has them: the land of an exterior (`distant_land.water.reflect_land`),
    /// the statics (`reflect_near_statics`) to the end of the near statics
    /// (`near_static_end`, in units) and of the fog, and the sky (`reflect_sky`). An interior
    /// has a reflection only with `reflect_interiors`; without it the reflection is one
    /// colour (`Water::fill_reflection`).
    reflect_land: bool,
    reflect_statics: bool,
    reflect_sky: bool,
    reflect_interior: bool,
    near_static_end: f32,
    /// `gpu lose device` of `nirender.tune`: the next frame destroys the device, the test of a
    /// lost device.
    lose_device: bool,
    /// `gpu lose device now` of `nirender.tune`: the end of the frame that read the word destroys
    /// the device, also in a frame with no world, such as a frame of the loading bar (W729). With
    /// `lose_device`, the device waits for the next world frame.
    lose_device_now: bool,
    /// `test panic` of `nirender.tune`: the end of the next frame panics, the test of a crash of
    /// the helper and of the plugin's restart (W849; the exit code 0xc0000409).
    test_panic: bool,
    /// `test stall <s>` of `nirender.tune`: the end of the next frame sleeps that many seconds,
    /// 1 to 60, the test of a stall (W849): 8 s passes the watchdog's 5 s, and it ends the
    /// helper with the code 30.
    test_stall: Option<u32>,
    /// What the host still makes, from its last `host_readiness`: ARRIVED waits for it (W640 part 3).
    readiness: HostReadiness,
    /// The times of the conditions of the wait that runs, for the line of its ARRIVED.
    arrival_times: arrival::Times,
    /// How far from the camera the surfaces of water volumes reflect what is in the picture,
    /// in cells (`distant_land.water.volume_reflection_cells`); 0 for the sky only.
    volume_reflect_cells: f32,
    /// The light of the frame on the surfaces of water volumes: the shadow map, the lights of
    /// the frame for each pixel, and the caustics under them
    /// (`distant_land.water.volume_shadows`, `volume_point_lights`, `volume_caustics`).
    volume_shadows: bool,
    volume_point_lights: bool,
    volume_caustics: bool,
    /// The rain, the snow and the storms glow: `render.bloom_ignores_weather` is off.
    weather_glows: bool,
    /// The surfaces of water volumes are taken from the renderer in this frame: the water
    /// is there, with the facts of the frame.
    volumes_ready: bool,
    /// A marked surface came while the water was not there: the water is made for the next
    /// frame, in a cell without water too.
    volumes_wanted: bool,
    /// Surfaces of water volumes were drawn in this frame.
    volumes_drawn: bool,
    /// Why the reflection is drawn in every frame with water, for the session: a shader that
    /// joins the water's library reads it ([`DistantLand::reflection_readers`]). [`None`]: a
    /// frame may skip it ([`DistantLand::reflection_needed`]).
    reflection_kept: Option<String>,
    /// The looks of the slots of water volumes, from the game (`MGE_WaterLookSet`).
    water_looks: std::collections::HashMap<u32, water::Look>,
    /// The water among the distant statics in view in this frame, from `before_world`.
    far_water: Vec<water::FarWater>,
    /// The kinds of the distant sprites that `before_world` chose for the main view of this
    /// frame, by [`Kind`]: `world_end` draws those in the game's blend
    /// ([`GlowPart::InTheBlend`]).
    sprites_chosen: [bool; 2],
    /// The triangles of the dry spaces from the game, until the water takes them.
    water_masks: Option<Vec<[f32; 3]>>,
    /// The triangles that the water took last: a reload of the core mods makes the water again,
    /// and the game sends them only once.
    water_masks_given: Option<Vec<[f32; 3]>>,
    /// The number of calls of the last reload record ([`RELOAD_ID`]).
    reloads_seen: u32,
    /// A reload record asked for a reload of the core mods: it runs at the start of the next
    /// frame ([`DistantLand::reload_core_mods`]).
    reload_wanted: bool,
    /// The bytes of the last record of the vis groups, for statics that start after it.
    vis_groups: Vec<u8>,
    /// The layer of the loaded save on the distant land ([`LAYER_ID`]).
    layer: layer::Layer,
    /// The bytes of the last [`SWITCHES_ID`] record, for statics that start after it.
    switch_states: Vec<u8>,
    /// The wave texture's file, for the water and the post shaders: read at the first need.
    waves: water::WaveFile,
    /// Why distant land is off when its data did not load (e.g. a data version that this
    /// build does not read), for the debug overlay.
    problem: Option<String>,
    started: Instant,
    meshes_drawn: u64,
    /// The views of their own with the land and the statics of the full tier.
    tier_views: view::TierViews,
    /// The state of the post chain for the main view (with the HDR measure), and for each place of
    /// the full tier (without it). A place's state lives as long as the view that holds the place
    /// (`note_place_holder`).
    post_main: Option<post::PostView>,
    /// The state of the shaders of the chain that run before the blends of the main view.
    post_world: Option<post::PostView>,
    /// They ran in this picture, so the chain at its end leaves them out.
    world_shaders_drawn: bool,
    /// By the number of the set: the places, then the spares of the later calls of a place in a
    /// frame (D82 section 3.4f, R2); a spare that no call used for [`view::SPARE_IDLE_FRAMES`]
    /// frames loses all its sets ([`view::TierViews::idle_spares`], [`DistantLand::free_sets`]).
    /// The list grows to the last set that made a state.
    post_places: Vec<Option<post::PostView>>,
    /// The last sample of the budget of the memory heap, for the size rule of the views of their
    /// own: when it was read, and the budget and the use ([`nirender_wgpu::gpu::memory_budget`]).
    views_budget_sample: Option<(Instant, Option<(u64, u64)>)>,
    post_spares_freed: u64,
    /// The lines logged for a new state of a place.
    post_view_lines: u32,
    /// The lines logged for a refused set of the views of their own.
    views_refusal_lines: u32,
    /// The runs of the post chain on the main view's picture.
    main_post_runs: u64,
}

/// The values of the land only, group 1 of its shader. Those of the view are in the view
/// group ([`view::View`]).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LandUniforms {
    /// The world origin of the terrain, and 1 over the size of the material map.
    terrain: [f32; 4],
    /// Of the atlas: the logical tile size, the gutter, the physical tile size, the tiles in a row.
    atlas: [f32; 4],
    /// 1 over the size of the atlas, and the number of patterns.
    atlas_more: [f32; 4],
    /// Of the patterns: the tile size, the gutter, the physical size, the patterns in a row.
    patterns: [f32; 4],
    /// x: the view range of the game; y: the ground blend
    /// ([`nirender_wgpu::LandBlendMode::uniform`]); z and w are 0.
    range: [f32; 4],
}

/// The bytes of a file under `Data Files`: in the game folder (the mods of Mod Organizer are
/// in its file system), in `MGE_XE_GAME_DIR`, or beside this program (for a replay).
fn data_file(root: &Path, relative: &str) -> Option<Vec<u8>> {
    data_places(root, relative).iter().find_map(|place| std::fs::read(place).ok())
}

/// The wave texture file (about 10 MB), with its read time in the log: in a frame, the read
/// stalls that frame.
fn wave_file(root: &Path) -> Option<Vec<u8>> {
    timed("the wave texture file", || data_file(root, water::WAVE_FILE))
}

/// The places of a path under `Data Files`, in the order [`data_file`] tries them. A place
/// whose real path is one already in the list (the game folder is also the folder of this
/// program, or `MGE_XE_GAME_DIR`) is left out. `relative` names its folders with `/`; each
/// place has the separator of the system only, so the log shows one kind.
fn data_places(root: &Path, relative: &str) -> Vec<PathBuf> {
    let mut name = PathBuf::from("Data Files");
    name.extend(relative.split('/'));
    let mut places = vec![root.join(&name)];
    if let Some(game) = nirender_wgpu::switches::path("MGE_XE_GAME_DIR") {
        places.push(game.join(&name));
    }
    if let Some(exe) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        places.push(exe.join(&name));
    }
    let mut real_paths = Vec::new();
    places.retain(|place| {
        let real = std::fs::canonicalize(place).unwrap_or_else(|_| place.clone());
        let new = !real_paths.contains(&real);
        real_paths.push(real);
        new
    });
    places
}

/// A path for the log, without the prefix `\\?\` that [`std::fs::canonicalize`] gives on
/// Windows.
fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix(r"\\?\").map_or(text.clone(), str::to_owned)
}

/// The core file `name` (`Data Files/shaders/core`) at the first of the places of [`data_file`]
/// that has it: its place for the log, and its bytes.
fn core_file(root: &Path, name: &str) -> Option<core_files::Found> {
    let place = data_places(root, &format!("{}/{name}", core_files::FOLDER))
        .into_iter()
        .find(|place| place.is_file())?;
    Some((shown(&place), std::fs::read(&place).map_err(|error| error.to_string())))
}

/// Every shader that a core file is part of, by its name, as the device checks it, with the
/// built-in hooks of the core mods: the check of an edited core file ([`check_core_files`]). A
/// test of `core_files.rs` proves that each part of each core file is in one of them.
fn core_file_compositions() -> [(&'static str, fn() -> Result<(), String>); 18] {
    fn checked(label: &str, source: &str) -> Result<(), String> {
        shader_check::check(label, source).map(drop)
    }
    fn built_in() -> core_mods::CoreMods {
        core_mods::CoreMods::built_in()
    }
    [
        ("the world shader", || check_world_source(&built_in().draw_hooks(), None)),
        ("the world shader with the clouds hook", || {
            check_world_source(&built_in().draw_hooks(), Some(&core_mods::built_in_sky_hooks()))
        }),
        ("distant land", || {
            checked("distant land", &land_source(built_in().hooks(ModFile::Lighting)))
        }),
        ("distant land shadow", || {
            checked("distant land shadow", &land_shadow_source())
        }),
        ("distant statics", || {
            checked(
                "distant statics",
                &statics::shader_source(built_in().hooks(ModFile::Lighting)),
            )
        }),
        ("distant statics shadow", || {
            checked("distant statics shadow", &statics::shadow_source())
        }),
        ("grass", || {
            checked(
                "grass",
                &statics::grass_source(&built_in().draw_hooks(), built_in().hooks(ModFile::Grass)),
            )
        }),
        ("map tile, water", || checked("map tile, water", &map_tile::water_source())),
        ("water plane", || water::plane_check(built_in().hooks(ModFile::Water))),
        ("water reflection level", || {
            checked("water reflection level", core_files::WATER.part("level"))
        }),
        ("water volume", || {
            checked(
                "water volume",
                &water::volume_source(&built_in().draw_hooks(), &Default::default()),
            )
        }),
        // The form that takes the hooks of sea mods, with the built-ins as the hooks.
        ("water volume with sea hooks", || {
            let mods = built_in();
            let pool = core_mods::PoolHooks {
                water: Some(mods.hooks(ModFile::Water).to_string()),
                caustics: Some(mods.hooks(ModFile::Caustics).to_string()),
            };
            water::pool_check(&mods.draw_hooks(), &pool)
        }),
        ("dry spaces", || checked("dry spaces", &water::dry_source())),
        ("caustics", || {
            checked("caustics", &caustics::shader(built_in().hooks(ModFile::Caustics)))
        }),
        ("ripples", || checked("ripples", core_files::WATER_PASSES.part("ripples"))),
        ("distant lights, glows", || {
            checked("distant lights, glows", &distant_lights::glow_source())
        }),
        ("distant lights, smoke", || {
            checked("distant lights, smoke", &distant_lights::smoke_source())
        }),
        ("the tone step", || checked("the tone step", &post::tone_blit_source(1.0))),
    ]
}

/// Checks the shaders of [`core_file_compositions`]: the first fault, by its shader.
fn check_core_files() -> Result<(), String> {
    core_file_compositions().into_iter().try_for_each(|(_, check)| check())
}

/// The core mods of the session: the files of `folder` (`MGE_XE_CORE_MODS_DIR`), else of the
/// places of `Data Files` under `root`, checked with the homes of this helper. A file that a
/// marker of `markers` names is not used.
fn load_core_mods(root: &Path, folder: Option<&Path>, markers: &core_mods::BuildMarkers) -> core_mods::CoreMods {
    let homes = core_mods::Homes::default()
        .with(ModFile::Shadow, &shadow_homes())
        .with(ModFile::Water, &water_homes())
        .with(ModFile::Sky, &sky_homes())
        .with(ModFile::Particles, &particle_homes())
        .with(ModFile::Grass, &grass_homes())
        .with(ModFile::Caustics, &caustics_homes())
        .with_pool(water::pool_check)
        .with(ModFile::Lighting, &lighting_homes());
    core_mods::CoreMods::load(&|name| core_mod_file(root, folder, name), homes, markers)
}

/// The bytes of a core mod file (`relative` under `Data Files`). With `folder`
/// (`MGE_XE_CORE_MODS_DIR`) the file comes only from that folder, by its name; else from the
/// places of [`data_file`]. The log names the place of each file read.
fn core_mod_file(root: &Path, folder: Option<&Path>, relative: &str) -> Option<Vec<u8>> {
    let place = match folder {
        Some(folder) => folder.join(Path::new(relative).file_name()?),
        None => data_places(root, relative).into_iter().find(|place| place.is_file())?,
    };
    let bytes = std::fs::read(&place).ok()?;
    println!("core mods: read {}", shown(&place));
    Some(bytes)
}

/// The draw part of the world shader with the shadow and the lighting hooks of the session
/// (`core_mods.rs`, [`core_mods::CoreMods::draw_hooks`]), and
/// with the particle hook of a core mod its library and `extension_particle_color`, which calls
/// the hook. Without the hook the world shader's plain `extension_particle_color` stays. The rows
/// of `frame.values` come first, by their names ([`frame_slots::wgsl`]).
fn draw_shader_text(draw_hooks: &str, particle_hooks: Option<&str>) -> String {
    let rows = frame_slots::wgsl();
    let (tone, shade) = (tone_curves(), draw_shade());
    let shadow = core_files::SHADOW.part("frame_rows");
    // A lighting file that says so has the constant in its hooks.
    let alpha = match draw_hooks.contains(core_mods::SHADE_CHANGES_ALPHA) {
        true => "",
        false => "const MGE_XE_SHADE_KEEPS_ALPHA: bool = true;\n",
    };
    match particle_hooks {
        None => format!("{alpha}{rows}{tone}{shade}{shadow}{draw_hooks}"),
        Some(hooks) => format!(
            "{alpha}{rows}{tone}{shade}{shadow}{draw_hooks}{PARTICLE_LIBRARY_BODIES}{hooks}\nfn extension_particle_color(p: ParticlePixel) -> vec4f {{ return particle_color(p); }}\n"
        ),
    }
}

/// The library of the particle hook (`core_mods::PARTICLE_LIBRARY`): the values of the frame.
/// `ParticlePixel`, `particle_texture` and `particle_adds` are the world shader's
/// (`nirender_wgpu`).
const PARTICLE_LIBRARY_BODIES: &str = "
fn particle_time() -> f32 { return frame.values[FRAME_PARTICLE_TIME].x; }
";

/// The `choice` of `tone_step` in [`tone_curves`] for `render.tone_curve`, in a global mode
/// ([`tones_at_end`]). "mge" has no tone step: its 0 is read by no shader.
fn tone_curve_value(curve: mge_config::ToneCurve) -> f32 {
    curve.runtime_value() as f32
}

/// The tone curve of "mge" (W765) for the draws lit for each pixel, which `extension_finish`
/// of [`draw_shade`] applies, and the tone step of the global modes at the end of the frame.
/// They take and give the game's colour values (gamma values, not linear).
fn tone_curves() -> &'static str {
    core_files::WORLD.part("tone")
}

/// The text of the world shader of `hooks`, for [`Extension::shader_fallback`] and the others;
/// `tone_at_end` is [`ExtensionSettings::tone_at_end`] of the session.
fn world_shader_text(hooks: &core_mods::WorldHooks, label: &str, tone_at_end: bool) -> ShaderText {
    ShaderText {
        sky: Some(sky_shader_text(hooks.sky.as_deref())),
        draw: Some(draw_shader_text(&hooks.draw, hooks.particles.as_deref())),
        label: label.to_string(),
        tone_at_end,
    }
}

/// True for a global tone mode of `render.tone_curve` (W766 commits 6 and 8): the scene keeps its light
/// above 1 and the tone step at the end of the frame ([`tone_curves`] `tone_step`) tones it.
/// False for "mge": each draw lit for each pixel takes its curve.
fn tones_at_end(curve: mge_config::ToneCurve) -> bool {
    curve.at_end()
}

/// [`world_source_with_particles`] with no particle hook, for the tests.
#[cfg(test)]
fn world_source(shadow_hooks: &str, sky_hooks: Option<&str>) -> String {
    world_source_with_particles(shadow_hooks, sky_hooks, None)
}

/// [`world_source_in`] of tier A.
fn world_source_with_particles(shadow_hooks: &str, sky_hooks: Option<&str>, particle_hooks: Option<&str>) -> String {
    world_source_in(nirender_wgpu::TextureTier::A, shadow_hooks, sky_hooks, particle_hooks)
}

/// The world shader of the texture tier `tier` with the text of this extension, the shadow hooks,
/// the clouds hook and the particle hook, as the host joins them (`extension_shaders` of
/// `nirender_wgpu`).
fn world_source_in(
    tier: nirender_wgpu::TextureTier,
    shadow_hooks: &str,
    sky_hooks: Option<&str>,
    particle_hooks: Option<&str>,
) -> String {
    let text = format!(
        "{}\n{}\n",
        sky_shader_text(sky_hooks),
        draw_shader_text(shadow_hooks, particle_hooks)
    );
    nirender_wgpu::world_shader_source(&text, tier)
}

/// The world shader as the device checks it, in both texture tiers: tier A with the binding
/// arrays of its request, tier C with the request of every adapter.
fn check_world_source(shadow_hooks: &str, sky_hooks: Option<&str>) -> Result<(), String> {
    check_world_source_with_particles(shadow_hooks, sky_hooks, None)
}

/// [`check_world_source`] with the particle hook of a core mod.
fn check_world_source_with_particles(
    shadow_hooks: &str,
    sky_hooks: Option<&str>,
    particle_hooks: Option<&str>,
) -> Result<(), String> {
    let source = world_source_with_particles(shadow_hooks, sky_hooks, particle_hooks);
    let tier_a = nirender_wgpu::required_features_of(nirender_wgpu::TextureTier::A);
    shader_check::check_with("the world shader, tier a", &source, tier_a)?;
    let tier_c = world_source_in(nirender_wgpu::TextureTier::C, shadow_hooks, sky_hooks, particle_hooks);
    shader_check::check("the world shader, tier c", &tier_c)?;
    Ok(())
}

/// The shaders that call the shadow hooks: the draws of the game, the grass, the surfaces of
/// the water volumes.
fn shadow_homes() -> [core_mods::Home; 3] {
    fn with_lighting(hooks: &str) -> String {
        format!("{hooks}{}", core_mods::CoreMods::built_in().hooks(ModFile::Lighting))
    }
    [
        core_mods::Home {
            name: core_mods::WORLD_HOME,
            check: |hooks| check_world_source(&with_lighting(hooks), None),
        },
        core_mods::Home {
            name: core_mods::GRASS_HOME,
            check: |hooks| check_grass(&with_lighting(hooks)),
        },
        core_mods::Home {
            name: core_mods::WATER_VOLUME_HOME,
            check: |hooks| check_volume(&with_lighting(hooks)),
        },
    ]
}

/// The grass with `draw_hooks` and the built-in grass hooks, as the device checks it.
fn check_grass(draw_hooks: &str) -> Result<(), String> {
    let source = statics::grass_source(draw_hooks, core_mods::CoreMods::built_in().hooks(ModFile::Grass));
    shader_check::check(core_mods::GRASS_HOME, &source).map(drop)
}

/// The standard surface of the water volumes with `draw_hooks`, as the device checks it.
fn check_volume(draw_hooks: &str) -> Result<(), String> {
    shader_check::check(
        core_mods::WATER_VOLUME_HOME,
        &water::volume_source(draw_hooks, &Default::default()),
    )
    .map(drop)
}

/// The shaders that call the lighting hooks: the draws of the game, the distant land, the
/// distant statics, the grass and the surfaces of the water volumes. The check of a part that
/// takes the shadow hooks too has the built-in ones.
fn lighting_homes() -> [core_mods::Home; 5] {
    fn with_shadow(hooks: &str) -> String {
        format!("{}{hooks}", core_mods::CoreMods::built_in().hooks(ModFile::Shadow))
    }
    [
        core_mods::Home {
            name: core_mods::WORLD_HOME,
            check: |hooks| check_world_source(&with_shadow(hooks), None),
        },
        core_mods::Home {
            name: core_mods::LAND_HOME,
            check: |hooks| shader_check::check(core_mods::LAND_HOME, &land_source(hooks)).map(drop),
        },
        core_mods::Home {
            name: core_mods::STATICS_HOME,
            check: |hooks| shader_check::check(core_mods::STATICS_HOME, &statics::shader_source(hooks)).map(drop),
        },
        core_mods::Home {
            name: core_mods::GRASS_HOME,
            check: |hooks| check_grass(&with_shadow(hooks)),
        },
        core_mods::Home {
            name: core_mods::WATER_VOLUME_HOME,
            check: |hooks| check_volume(&with_shadow(hooks)),
        },
    ]
}

/// The shader that calls the clouds hook: the world shader, with the built-in shadow hooks.
fn sky_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: "world shader",
        check: |hooks| check_world_source(&core_mods::CoreMods::built_in().draw_hooks(), Some(hooks)),
    }]
}

/// The shader that calls the particle hook: the world shader, with the built-in shadow hooks
/// and no clouds hook.
fn particle_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: "world shader",
        check: |hooks| check_world_source_with_particles(&core_mods::CoreMods::built_in().draw_hooks(), None, Some(hooks)),
    }]
}

/// The shader that calls the grass hooks: the grass, with the built-in shadow hooks.
fn grass_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: "grass",
        check: |hooks| {
            shader_check::check(
                "grass",
                &statics::grass_source(&core_mods::CoreMods::built_in().draw_hooks(), hooks),
            )
            .map(|_| ())
        },
    }]
}

/// The shader that calls the caustics hooks: the pass of the sea caustics. The standard look of
/// the water volumes takes `caustics_factor` too, when it can (`water::pool_check`).
fn caustics_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: core_mods::CAUSTICS_HOME,
        check: |hooks| shader_check::check(core_mods::CAUSTICS_HOME, &caustics::shader(hooks)).map(|_| ()),
    }]
}

/// The shader that calls the water hooks: the plane of the water. The standard look of the water
/// volumes takes `water_normal` too, when it can (`water::pool_check`); the dry spaces keep the
/// built-ins.
fn water_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: "water plane",
        check: water::plane_check,
    }]
}

/// The shader of the distant land: the view group, the light of the distant lamps, the ground
/// blend of the crate, the land (`XE Mod Landscape.fx`) and the fog with its scattering.
fn land_source(lighting_hooks: &str) -> String {
    format!(
        "{}{}{}{}{}{}",
        view::wgsl(),
        lamp_grid::light_wgsl(lighting_hooks),
        nirender_wgpu::LAND_BLEND_WGSL,
        core_files::LANDSCAPE.stored(Some("landscape")),
        scattering_function(),
        fog_function()
    )
}

/// The casters of the shadow map of the land (`ShadowVS` and `ShadowPS` of `XE Shadowmap.fx`):
/// the view group and the land's part of the shadow map.
fn land_shadow_source() -> String {
    format!("{}{}", view::wgsl(), core_files::SHADOWMAP.part("land"))
}

/// `fogColour` and `fogApply` of `XE Common.fx` for a shader of this module: the colour of a
/// pixel at a place in the world with the fog on it. The uniforms `u` of the shader must
/// have `eye`, `fog_color`, `fog`, `flags`, `sun_pos`, `sky`, `outscatter`, `inscatter` and
/// `sun_altitude`, and the shader a function `fog_range()`, the view range of the game, and
/// [`scattering_function`]. The fog takes the haze of the distant lamps too (D498), from
/// `lamp_values` of the view group.
fn fog_function() -> &'static str {
    core_files::COMMON.part("fog")
}

/// `air_scattering`: the one formula of the scattering (`fogColourScatter` of `XE Common.fx`),
/// for the fog, the water and the sky. It reads no binding. A shader with the fog, with the
/// shared shading of the water or with the sky must have it.
fn scattering_function() -> &'static str {
    core_files::COMMON.part("scattering")
}

impl DistantLand {
    /// The shaders that join the water's library and read the reflection, for the session
    /// ([`DistantLand::reflection_kept`]): the files of `Data Files/shaders/water` (each place
    /// of [`data_places`], listed: a look loads its file only during the volume draws, after
    /// the reflection pass) and the shadow hooks of the core mods, which every volume shader
    /// takes. A folder that cannot be listed keeps the reflection too. Logs one line with the
    /// files, each real path once (two places can be one folder).
    fn reflection_readers(root: &Path, shadow_hooks: &str) -> Option<String> {
        let mut files = std::collections::BTreeSet::new();
        let mut kept = None;
        if Water::shader_reads_reflection(shadow_hooks) {
            kept = Some("the shadow hooks of the core mods".to_string());
        }
        for folder in data_places(root, "shaders/water") {
            let entries = match std::fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    kept.get_or_insert_with(|| format!("{} cannot be listed: {error}", folder.display()));
                    continue;
                }
            };
            for path in entries.filter_map(|entry| entry.ok().map(|entry| entry.path())) {
                if path
                    .extension()
                    .is_none_or(|extension| !extension.eq_ignore_ascii_case("wgsl"))
                {
                    continue;
                }
                let path = std::fs::canonicalize(&path).unwrap_or(path);
                if !files.insert(path.clone()) {
                    continue;
                }
                let reads = std::fs::read(&path)
                    .map_or(true, |bytes| Water::shader_reads_reflection(&String::from_utf8_lossy(&bytes)));
                if reads {
                    kept.get_or_insert_with(|| format!("{} reads it", shown(&path)));
                }
            }
        }
        let listed = files.iter().map(|path| shown(path)).collect::<Vec<_>>().join("; ");
        let count = files.len();
        match &kept {
            Some(reason) => println!(
                "water: {count} water shaders of mods listed ({listed}); the reflection is drawn in every frame with water: {reason}"
            ),
            None => println!(
                "water: {count} water shaders of mods listed ({listed}), none reads the reflection: a frame skips it when the plane is out of view"
            ),
        }
        kept
    }

    /// The frame draws the reflection (or its one colour): [`Water::reflection_kept_everywhere`], or
    /// the plane can be in the main view ([`Water::plane_in_view`], to the end of the plane in
    /// the frame).
    fn reflection_needed(&self, scene: &SceneView, frame: &WaterFrame) -> bool {
        let water_view = self.debug_view.water_term() != 0.0;
        if Water::reflection_kept_everywhere(frame.underwater, self.reflection_kept.is_some(), water_view) {
            return true;
        }
        let far = frame.view_end.unwrap_or(self.draw_distance);
        Water::plane_in_view(
            &scene.view,
            &scene.projection,
            scene.eye[2] as f32,
            frame.water_level,
            frame.wave_height.unwrap_or(0.0),
            far,
        )
    }

    /// Reads the settings of MGE XE in `root` and starts the load of the terrain.
    /// `live`: a game session, which runs the startup generation when `automatic_rebuild` is
    /// on. The terrain and the statics load after it.
    pub fn start(root: &Path, live: bool) -> DistantLand {
        let document = ConfigDocument::open(root.join(FILE_NAME));
        let settings = &document.settings().distant_land;
        let mods_folder = core_mods::folder_of_switch();
        let markers = core_mods::BuildMarkers::of_user().apart_from(mods_folder.as_deref());
        let mods = load_core_mods(root, mods_folder.as_deref(), &markers);
        if live {
            mods.record_last_start(root);
        }
        let core_mods = core_mods::Shared::new(mods, markers);
        let reflection_kept = Self::reflection_readers(root, &core_mods.hooks(ModFile::Shadow));
        let full_tier_max = document.settings().views.full_tier_max as usize;
        let mut land = DistantLand {
            enabled: false,
            water_on: false,
            full_tier_max,
            draw_distance: 0.0,
            settings_fog: (settings.fog.above_water_start * CELL, settings.fog.above_water_end * CELL),
            environment: None,
            weather: None,
            loading: None,
            generation: None,
            statics_after_generation: None,
            gpu: None,
            near_fog: None,
            per_pixel: PixelLight {
                fade: if settings.per_pixel_light_fade {
                    settings.per_pixel_light_fade_radius
                } else {
                    0.0
                },
                original: settings.per_pixel_original_lights,
                ..PixelLight::default()
            },
            pbr_bright: settings.pbr_lights == mge_config::PbrLights::Bright,
            clustered_lights: settings.clustered_lights,
            land_blend: nirender_wgpu::LandBlendMode::of(settings.land_blend),
            world_lights: false,
            debug_view: DebugView::default(),
            lua_shapes: lua_shapes::LuaShapes::default(),
            interior: false,
            like_exterior: true,
            distant_cell: true,
            facts: DistantFacts::default(),
            answers: FrameAnswers::World(WorldAnswers {
                chain: Some(NO_FRAME),
                sea_caustics: Some(NO_FRAME),
            }),
            plan: Plan::default(),
            shade: None,
            engine_particles: false,
            core_mods,
            world_trials: Vec::new(),
            world_error: String::new(),
            scene_sun: None,
            shadow_day: 1.0,
            synchronous: false,
            blend: None,
            caustics: None,
            caustics_intensity: 0.0,
            interior_fog_end: 0.0,
            shader_states: Vec::new(),
            shader_states_new: Vec::new(),
            pictures: Vec::new(),
            status: None,
            status_logged: None,
            messages_out: Vec::new(),
            loaded_said: false,
            arrival: None,
            prefetch: None,
            arrival_serial: 0,
            hello: None,
            light_settings: None,
            light_records: None,
            unknown_ids: Vec::new(),
            refused_ids: Vec::new(),
            extension_refused: 0,
            map_tile_cell: None,
            map_tile_sea: 0.0,
            map_tiles: None,
            map_tiles_drawn: 0,
            map_tile_draws: 0,
            map_tile_refusals: Vec::new(),
            environment_version_logged: false,
            changed: Some("the first frame"),
            tunables: {
                // The light of a particle starts from the user's setting; the tune changes it in play.
                let mut tunables = tunables::Tunables::new();
                tunables.start_at(tunables::PARTICLES, if settings.per_pixel_particles { 1.0 } else { 0.0 });
                if !document.settings().render.soft_particles {
                    tunables.start_at(tunables::SOFT_PARTICLES, 0.0);
                }
                tunables
            },
            live_parts: live_parts::LiveParts::new(skip_switch()),
            settings: None,
            settings_applied: None,
            settings_told_distance: (settings.draw_distance, settings.very_far_static_end),
            statics: None,
            lights: None,
            light_binding: None,
            lamp_rebuilds: lamp_grid::LampRebuilds::default(),
            frames_seen: 0,
            cell_block: None,
            lit_block: None,
            lamp_strength_logged: -1.0,
            darkness: lamp_grid::Darkness::default(),
            smoke_ash: [0.0; 3],
            haze_route: lamp_grid::HazeRoute::default(),
            flicker_route: lamp_grid::FlickerRoute::default(),
            lamps_wait_told: false,
            view_binding: None,
            shadow: None,
            shadow_in_frame: false,
            shadows_enabled: false,
            shadow_temporal: None,
            shadow_history: shadow_temporal::History::default(),
            temporal_frame: None,
            shadow_casters: 0,
            actor_distance: 0.0,
            grass_distance: 1.0,
            grass_clearance: (0.0, 0.0),
            table_casts: shadow::TableCasts::default(),
            point_light_shadows: None,
            lamp_eye: [0.0; 3],
            lamp_step: 0.0,
            lamp_clock: Instant::now(),
            casters_to_report: false,
            shadow_resolution: settings.shadows.map_resolution,
            anisotropy: document.settings().graphics.anisotropy.runtime_value() as u16,
            sky_map_filter: match document.settings().graphics.sky_map_filter {
                mge_config::SkyMapFilter::Engine => nirender_wgpu::SkyMapFilter::Engine,
                mge_config::SkyMapFilter::Area => nirender_wgpu::SkyMapFilter::Area,
            },
            samples: (document.settings().graphics.anti_aliasing.runtime_value() as u32).max(1),
            texture_slots: document.settings().runtime.renderer_texture_slots,
            frame_latency: document.settings().runtime.renderer_frame_latency,
            table_order: match document.settings().render.table_order {
                mge_config::TableOrder::Grouped => nirender_wgpu::TableOrder::Grouped,
                mge_config::TableOrder::Engine => nirender_wgpu::TableOrder::Engine,
            },
            tone_curve: document.settings().render.tone_curve,
            tone_wanted: document.settings().render.tone_curve,
            tone_changed: false,
            mip_budget_ms: document.settings().render.mip_budget_ms,
            pbr_materials: document.settings().render.pbr_materials,
            pbr_smoothness: document.settings().render.pbr_green == mge_config::PbrGreen::Smoothness,
            vsync: document.settings().graphics.vsync.waits_for_screen(),
            post: None,
            tone_end: None,
            menu_keep: None,
            menu_kept: false,
            menu_keeping: false,
            root: root.to_path_buf(),
            post_enabled: false,
            post_chain: document.settings().shaders.chain.clone(),
            hdr_reaction: 0.0,
            water: None,
            water_enabled: true,
            ripples_enabled: false,
            wave_height: 0.0,
            ripples: None,
            early_made: false,
            blur_reflections: false,
            blur_contact: settings.water.blur_contact_hardening,
            reflection_resolution: settings.water.reflection_resolution,
            reflect_land: false,
            reflect_statics: false,
            reflect_sky: false,
            reflect_interior: false,
            near_static_end: 0.0,
            lose_device: false,
            lose_device_now: false,
            test_panic: false,
            test_stall: None,
            readiness: HostReadiness::default(),
            arrival_times: arrival::Times::default(),
            volume_reflect_cells: settings.water.volume_reflection_cells,
            volume_shadows: settings.water.volume_shadows,
            volume_point_lights: settings.water.volume_point_lights,
            volume_caustics: settings.water.volume_caustics,
            weather_glows: !document.settings().render.bloom_ignores_weather,
            volumes_ready: false,
            volumes_wanted: false,
            volumes_drawn: false,
            reflection_kept,
            water_looks: std::collections::HashMap::new(),
            far_water: Vec::new(),
            sprites_chosen: [false; 2],
            water_masks: None,
            water_masks_given: None,
            reloads_seen: 0,
            reload_wanted: false,
            vis_groups: Vec::new(),
            layer: Default::default(),
            switch_states: Vec::new(),
            waves: water::WaveFile::NotTried,
            problem: None,
            started: Instant::now(),
            meshes_drawn: 0,
            tier_views: view::TierViews::new(full_tier_max),
            post_main: None,
            post_world: None,
            world_shaders_drawn: false,
            post_places: Vec::new(),
            views_budget_sample: None,
            post_spares_freed: 0,
            post_view_lines: 0,
            views_refusal_lines: 0,
            main_post_runs: 0,
        };
        // The values that a settings record can change come through the record's own conversion.
        land.take_settings(&Settings::of(&document), true);
        // The wave file before the first frame when the settings want the water or the post
        // chain: a read in a frame stalls it. A later need (the water switched on in play)
        // reads it then.
        if land.water_on || land.post_enabled {
            land.waves.get(|| wave_file(root));
        }
        println!(
            "distant land: {}, draw distance {:.1} cells, fog from {:.2} to {:.2} cells",
            if land.enabled { "on" } else { "off in mgeXE.toml" },
            settings.draw_distance,
            settings.fog.above_water_start,
            settings.fog.above_water_end
        );
        if land.enabled {
            // For a test, the distant land of another folder: MGE_XE_DISTANT_LAND_DIR.
            let test_folder = nirender_wgpu::switches::path("MGE_XE_DISTANT_LAND_DIR");
            // A game session loads only a usable output: after the
            // startup generation, or else after the output check. A replay, and a test folder
            // without the automatic rebuild, load without the check.
            let start_check: Option<fn() -> bool> = if live && settings.automatic_rebuild {
                Some(generate_at_start)
            } else if live && test_folder.is_none() {
                Some(check_output_at_start)
            } else {
                None
            };
            let folder: PathBuf = test_folder.unwrap_or_else(|| root.join("Data Files").join("distantland"));
            let statics_wanted = settings.statics || settings.render_grass;
            let (sender, receiver) = channel();
            land.loading = Some(receiver);
            if let Some(start_check) = start_check {
                let (done, generation) = channel();
                land.generation = Some(generation);
                land.statics_after_generation = statics_wanted.then(|| folder.clone());
                thread::spawn(move || {
                    let usable = start_check();
                    let _ = done.send(usable);
                    let _ = sender.send(load_after_generation(usable, &folder));
                });
            } else {
                // Data of another version: `load` gives the problem, and no statics start.
                if statics_wanted && version_problem(&folder).is_none() {
                    land.statics = Some(statics::Statics::start(&document, folder.clone(), &land.core_mods));
                    land.lights = Some(distant_lights::DistantLights::start(&folder));
                }
                thread::spawn(move || {
                    let _ = sender.send(load(&folder));
                });
            }
        }
        land
    }

    /// Starts the statics when the start check (the startup generation, or the output check)
    /// is done: their files are then the new ones. Not when the output is not usable: the
    /// terrain load fails then too ([`DistantLand::finish_load`] turns the distant land off).
    fn finish_generation(&mut self) {
        let Some(generation) = self.generation.as_ref() else { return };
        let usable = match generation.try_recv() {
            Ok(usable) => usable,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => false,
        };
        self.generation = None;
        // Taken either way: no statics start on the output of a failed generation.
        let folder = self.statics_after_generation.take();
        if !usable {
            return;
        }
        if let Some(folder) = folder.filter(|folder| version_problem(folder).is_none()) {
            let document = ConfigDocument::open(self.root.join(FILE_NAME));
            let mut lights = distant_lights::DistantLights::start(&folder);
            lights.set_layer(&self.layer);
            self.lights = Some(lights);
            let mut statics = statics::Statics::start(&document, folder, &self.core_mods);
            statics.set_groups(&self.vis_groups);
            statics.set_layer(&self.layer);
            statics.set_switches(&self.switch_states);
            statics.set_grass_clearance(self.grass_clearance);
            statics.set_places(self.tier_views.places());
            self.statics = Some(statics);
        }
    }

    /// Writes the game view of the frame ([`view::GAME`], the projection of the game) for the
    /// grass, the water and the caustics. In each frame with a world: the water draws in a cell
    /// without the distant land too.
    fn write_game_view(&mut self, scene: &SceneView) {
        let game_view = self.frame_view(scene, &scene.projection);
        let binding = self
            .light_binding
            .get_or_insert_with(|| lamp_grid::LampBinding::new(scene.device));
        let views = self.view_binding.get_or_insert_with(|| view::ViewBinding::new(scene.device));
        views.refresh(scene.device, binding);
        views.write(scene.queue, view::GAME, &game_view);
    }

    /// The distant lights: the file when it comes, the buffers of the lamps when the file, the
    /// light settings or the fade change, and the view groups with those buffers, for the
    /// statics too.
    fn poll_lights(&mut self, scene: &SceneView) {
        let near = lamp_grid::NearLights {
            fade: self.lamp_fade(scene.interior),
            original: self.lamp_original(scene.interior),
            interior: scene.interior,
        };
        let interior_name = self.environment.map_or([0; 64], |e| e.interior_name);
        // In an interior that is not like an exterior the lamps do not light, and the grid
        // stays for the next cell.
        let block = lamp_grid::lamp_block_key(scene.interior, scene.like_exterior, &interior_name);
        let binding = self
            .light_binding
            .get_or_insert_with(|| lamp_grid::LampBinding::new(scene.device));
        let views = self.view_binding.get_or_insert_with(|| view::ViewBinding::new(scene.device));
        if let Some(lights) = self.lights.as_mut()
            && lights.poll(scene, &views.layout, self.synchronous)
        {
            self.lamp_rebuilds.inputs_changed();
        }
        let blocks = self.lights.as_ref().and_then(distant_lights::DistantLights::file_lamps);
        if let (Some(blocks), Some(block)) = (blocks, block.clone()) {
            match self.light_settings {
                // The terms of a lamp come from the engine's settings only (the page, section
                // 2.1): without them the lamps wait.
                None if !self.lamps_wait_told => {
                    let count: usize = blocks.values().map(|lamps| lamps.lamps.len()).sum();
                    println!("distant lamps: {count} lamps wait for the light settings (record 12)");
                    self.lamps_wait_told = true;
                }
                // One rebuild at a time: a change that comes while one runs starts after it,
                // with the newest inputs.
                Some(settings) => {
                    let lamps = |block: &distantland::mge_xe::lights::Key| {
                        blocks.get(block).cloned().unwrap_or_else(|| {
                            println!(
                                "distant lamps: no lamps here: the lights file has no block for {}",
                                lamp_grid::block_name(block)
                            );
                            Arc::default()
                        })
                    };
                    let records = self.light_records.clone();
                    self.lamp_rebuilds.want(settings, near, block, lamps, records);
                }
                None => {}
            }
        }
        // A finished rebuild: its list and grid go into the buffers, the frame thread's only part.
        // The old ones draw until then. A replay waits for it, as for its loads.
        match self.lamp_rebuilds.finished(self.synchronous, block.as_ref()) {
            None => {}
            Some(lamp_grid::Finished::Failed(key)) => println!(
                "distant lamps: the worker ended without the list and the grid ({})",
                lamp_grid::block_name(&key.block)
            ),
            Some(lamp_grid::Finished::OtherBlock(key)) => println!(
                "distant lamps: the list and the grid of {} are dropped: the cell's block is another",
                lamp_grid::block_name(&key.block)
            ),
            Some(lamp_grid::Finished::HandOver(made)) => {
                let new_buffers = binding.set(scene.device, scene.queue, &made.grid);
                if let (Some(lights), Some(block)) = (self.lights.as_mut(), block.as_ref()) {
                    lights.set_points(scene.device, scene.queue, block, &made.points);
                }
                if made.not_found != 0 {
                    println!(
                        "distant lamps: warning: {} lamps have no light record in the game; they keep the values of the lights file",
                        made.not_found
                    );
                }
                println!(
                    "{}; the buffers: {}",
                    made.grid.report.describe(),
                    if new_buffers {
                        "new buffers"
                    } else {
                        "written into the buffers"
                    }
                );
            }
        }
        self.lit_block = self.lamp_rebuilds.lit_block(block.clone());
        self.cell_block = block;
        views.refresh(scene.device, binding);
        if let Some(statics) = self.statics.as_mut() {
            statics.set_views(views);
        }
    }

    /// Distant statics with subset flags that this build does not know: distant land is off for
    /// the session, as on Direct3D 9, and the data must be generated again. Read once a frame, in
    /// `frame`, after the statics' load and the settings of the frame (W341 step B).
    fn reject_unknown_statics(&mut self) {
        let Some(problem) = self
            .statics
            .as_ref()
            .and_then(|statics| statics.rejected())
            .map(str::to_string)
        else {
            return;
        };
        println!("distant land: off: {problem}");
        self.problem = Some(format!("distant land is off: {problem}"));
        self.enabled = false;
        self.statics = None;
        self.lights = None;
    }

    /// Makes the buffers, the textures and the pipeline when the loader thread is done.
    fn finish_load(&mut self, scene: &SceneView) {
        let Some(receiver) = self.loading.as_ref() else { return };
        // A loader thread that ended without an answer (a panic) is a failed load, not a
        // load still to come.
        let result = if self.synchronous {
            receiver
                .recv()
                .unwrap_or_else(|_| Err("the loader thread ended without an answer".to_string()))
        } else {
            match receiver.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("the loader thread ended without an answer".to_string()),
            }
        };
        self.loading = None;
        // The land's store takes the tone mode of the scene; it is the frame's (W766 commit 6).
        debug_assert_eq!(scene.tone_at_end, tones_at_end(self.tone_curve), "one tone mode in a frame");
        let views = self.view_binding.get_or_insert_with(|| view::ViewBinding::new(scene.device));
        let core_mods = &self.core_mods;
        match result.and_then(|loaded| {
            timed("the terrain's GPU objects", || {
                make_gpu(scene, &loaded, &views.layout, core_mods)
            })
        }) {
            Ok(gpu) => {
                println!("distant land: {} terrain meshes on the GPU", gpu.meshes.len());
                self.gpu = Some(gpu);
            }
            Err(problem) => {
                println!("distant land: off: {problem}");
                self.problem = Some(format!("distant land is off: {problem}"));
                self.enabled = false;
                // The statics and the lights can have started on the same data.
                self.statics = None;
                self.lights = None;
            }
        }
    }
}

impl Drop for DistantLand {
    fn drop(&mut self) {
        println!("{}", self.table_casts.line());
        if let Some(temporal) = self.shadow_temporal.as_ref() {
            println!(
                "shadow history: {} resolves, {} of them resets",
                temporal.resolves, temporal.resets
            );
        }
        println!(
            "distant land: {} terrain mesh draws, fog distances {}",
            self.meshes_drawn,
            if self.environment.is_some() {
                "from the game with each frame"
            } else {
                "from mgeXE.toml"
            }
        );
        println!("distant land: {}", self.tier_views.post_line());
        let places = self.tier_views.places().min(self.post_places.len());
        let (own, spares) = self.post_places.split_at(places);
        println!(
            "post state: main view {:.2} MB; places in use: {} ({:.2} MB); spares in use: {} ({:.2} MB), {} spares freed after {} idle frames",
            [&self.post_main, &self.post_world]
                .into_iter()
                .flatten()
                .map(post::PostView::bytes)
                .sum::<u64>() as f64
                / 1e6,
            own.iter().flatten().count(),
            own.iter().flatten().map(post::PostView::bytes).sum::<u64>() as f64 / 1e6,
            spares.iter().flatten().count(),
            spares.iter().flatten().map(post::PostView::bytes).sum::<u64>() as f64 / 1e6,
            self.post_spares_freed,
            view::SPARE_IDLE_FRAMES
        );
        println!(
            "distant land: the sets of the views of their own have {:.2} MB now ({:.2} MB at most at one time)",
            self.views_live_bytes() as f64 / 1e6,
            self.tier_views.peak_live as f64 / 1e6
        );
        println!(
            "water: {} surfaces of water volumes, {} far water draws",
            self.water.as_ref().map_or(0, |w| w.volumes_drawn()),
            self.water.as_ref().map_or(0, |w| w.far_drawn())
        );
        println!(
            "post: {} shaders run, the depth frame in {} frames",
            self.post.as_ref().map_or(0, |p| p.shaders_run),
            self.post.as_ref().map_or(0, |p| p.depth_frames)
        );
        println!(
            "extension: {} records of any id shorter than their id needs, refused (the first of each id is in the log)",
            self.extension_refused
        );
        println!(
            "map tiles: {} drawn from the distant land with {} draws; {}",
            self.map_tiles_drawn,
            self.map_tile_draws,
            self.statics.as_ref().map_or_else(String::new, statics::Statics::tile_report)
        );
    }
}

/// The terrain after the start check: loaded from `folder`, or the problem when the check
/// found no usable output (the files there are missing, stale or mixed).
fn load_after_generation(usable: bool, folder: &Path) -> Result<Loaded, String> {
    if !usable {
        return Err("the start check found no usable distant land (its lines are above)".to_string());
    }
    load(folder)
}

fn load(folder: &Path) -> Result<Loaded, String> {
    if let Some(problem) = version_problem(folder).or_else(|| statics::tables_problem_in(folder)) {
        return Err(problem);
    }
    let read = |name: &str| std::fs::read(folder.join(name)).map_err(|error| format!("{name}: {error}"));
    Ok(Loaded {
        terrain: load_terrain_file(&folder.join(TERRAIN_FILE_NAME))
            .map_err(|error| format!("{TERRAIN_FILE_NAME}: {error}"))?,
        atlas: read(TERRAIN_ATLAS_FILE_NAME)?,
        material: read(TERRAIN_MATERIAL_FILE_NAME)?,
        material_flags: read(TERRAIN_MATERIAL_FLAGS_FILE_NAME)?,
        patch_albedo: read(TERRAIN_PATCH_ALBEDO_FILE_NAME)?,
        blend_patterns: read(TERRAIN_BLEND_PATTERNS_FILE_NAME)?,
    })
}

/// What is wrong with the `version` byte of the distant land data in `folder` for this
/// build, if anything. The startup generation (only with `automatic_rebuild`), the GUI and
/// the Direct3D 9 path check the same byte; without this, data of another version loads.
fn version_problem(folder: &Path) -> Option<String> {
    version_byte_problem(std::fs::read(folder.join("version")).ok().as_deref())
}

/// The player's words for the crate's check of the byte (`distantland::check_version_byte`).
fn version_byte_problem(bytes: Option<&[u8]>) -> Option<String> {
    use distantland::VersionProblem;
    let needed = distantland::MGE_DL_VERSION;
    match distantland::check_version_byte(bytes) {
        Ok(()) => None,
        Err(VersionProblem::Newer(version)) => Some(format!(
            "the data is version {version}, from a newer Numidium, and this Numidium reads version {needed}: update Numidium, or generate distant land again in MGEXEgui.exe"
        )),
        Err(VersionProblem::Older(version)) => Some(format!(
            "the data is version {version}, and this Numidium reads version {needed}: generate distant land again in MGEXEgui.exe"
        )),
        Err(VersionProblem::Missing) => Some(
            "the file distantland\\version is missing or not one byte: generate distant land in MGEXEgui.exe".to_string(),
        ),
    }
}

/// The part of a DDS file that a texture is made from ([`dds_layout`]).
#[derive(Debug, PartialEq)]
struct DdsLayout {
    format: wgpu::TextureFormat,
    /// The size and the levels of the texture: the file's, or from its first level that fits
    /// the GPU.
    width: u32,
    height: u32,
    levels: u32,
    /// The top levels of the file left out, and the offset in the file of the first level
    /// taken.
    skipped: u32,
    offset: usize,
}

/// The header of a DDS file: `DDS ` and 124 bytes, read by ddsfile. The pixels follow it.
/// A file with the DX10 header is refused later, by its format.
fn dds_header(name: &str, dds: &[u8]) -> Result<ddsfile::Header, String> {
    if dds.len() < 128 || &dds[0..4] != b"DDS " {
        return Err(format!("{name} is not a DDS file"));
    }
    ddsfile::Header::read(&dds[4..128])
        .map_err(|problem| format!("{name} has a DDS header that this program does not read: {problem}"))
}

/// Reads the head of a DDS file ([`dds_header`]). The texture formats: DXT1, DXT3 and DXT5,
/// and 4 bytes for each pixel, red first or blue first. The levels follow the header, the
/// largest first.
///
/// A file larger than the GPU's `limit` with mip levels starts at its first level that fits:
/// the top levels are left out (the atlas of the distant statics is 16384 wide, and a GPU can
/// take less). A file without such a level is refused.
fn dds_layout(name: &str, dds: &[u8], limit: u32) -> Result<DdsLayout, String> {
    use ddsfile::D3DFormat;
    let header = dds_header(name, dds)?;
    let (height, width) = (header.height, header.width);
    // ddsfile gives the level count only with the flag MIPMAPCOUNT. A file without the flag
    // keeps the count of its field (bytes 28 to 31), as before ddsfile: Tamriel Data (HD)
    // has a file with 11 levels and no flag.
    let raw_levels = || u32::from_le_bytes([dds[28], dds[29], dds[30], dds[31]]);
    let levels = header.mip_map_count.unwrap_or_else(raw_levels).max(1);
    let format = match D3DFormat::try_from_pixel_format(&header.spf) {
        Some(D3DFormat::DXT1) => wgpu::TextureFormat::Bc1RgbaUnorm,
        Some(D3DFormat::DXT3) => wgpu::TextureFormat::Bc2RgbaUnorm,
        Some(D3DFormat::DXT5) => wgpu::TextureFormat::Bc3RgbaUnorm,
        // The 4th byte goes to the GPU as alpha also when the file says that it has none.
        Some(D3DFormat::A8B8G8R8 | D3DFormat::X8B8G8R8) => wgpu::TextureFormat::Rgba8Unorm,
        Some(D3DFormat::A8R8G8B8 | D3DFormat::X8R8G8B8) => wgpu::TextureFormat::Bgra8Unorm,
        _ => return Err(format!("{name} has a pixel format that this program does not read")),
    };
    let block = format.is_compressed();
    let size_of = |level: u32| ((width >> level).max(1), (height >> level).max(1));
    let Some(skipped) = (0..levels).find(|&level| {
        let (w, h) = size_of(level);
        w <= limit && h <= limit
    }) else {
        return Err(format!(
            "{name} has the size {width} x {height} and {levels} levels, and the GPU takes {limit} at most"
        ));
    };
    let (block_width, block_height) = format.block_dimensions();
    let block_bytes = format.block_copy_size(None).unwrap_or(4) as usize;
    let level_bytes = |level: u32| {
        let (w, h) = size_of(level);
        w.div_ceil(block_width) as usize * h.div_ceil(block_height) as usize * block_bytes
    };
    let (taken_width, taken_height) = size_of(skipped);
    if block && (taken_width % 4 != 0 || taken_height % 4 != 0) {
        return Err(format!(
            "{name} has the size {taken_width} x {taken_height}, not a multiple of 4"
        ));
    }
    let offset = 128 + (0..skipped).map(level_bytes).sum::<usize>();
    let taken = (skipped..levels).map(level_bytes).sum::<usize>();
    if dds.len() < offset + taken {
        return Err(format!("{name} ends before its {levels} levels"));
    }
    Ok(DdsLayout {
        format,
        width: taken_width,
        height: taken_height,
        levels: levels - skipped,
        skipped,
        offset,
    })
}

/// Makes a texture from the bytes of a DDS file ([`dds_layout`]).
fn dds_texture(
    device: &wgpu::Device,
    queue: &nirender_wgpu::queue::Queue,
    name: &str,
    dds: &[u8],
) -> Result<wgpu::TextureView, String> {
    let limit = device.limits().max_texture_dimension_2d;
    let layout = dds_layout(name, dds, limit)?;
    if layout.skipped != 0 {
        println!(
            "{name} loaded at {} x {}, {} levels skipped: the GPU takes {limit} at most",
            layout.width, layout.height, layout.skipped
        );
    }
    let texture = device.counted_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some(name),
            size: wgpu::Extent3d {
                width: layout.width,
                height: layout.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: layout.levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: layout.format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        wgpu::util::TextureDataOrder::MipMajor,
        &dds[layout.offset..],
    );
    Ok(texture.counted_view(&Default::default()))
}

/// The pixels of a TGA file as red, green, blue, alpha, the top row first, decoded by the
/// image crate: a true-colour file of 24 or 32 bits, with or without run lengths. A mod can
/// name such a file as the texture of its post shader. Other kinds of TGA file (colour map,
/// grey, 16 bits) are refused before the decoder, as before it: to read them would change
/// what a post shader shows.
fn tga_pixels(name: &str, tga: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if tga.len() < 18 {
        return Err(format!("{name} is not a TGA file"));
    }
    let (kind, bits) = (tga[2], tga[16]);
    let (width, height) = (u16::from_le_bytes([tga[12], tga[13]]), u16::from_le_bytes([tga[14], tga[15]]));
    if !matches!(kind, 2 | 10) || !matches!(bits / 8, 3 | 4) || width == 0 || height == 0 {
        return Err(format!(
            "{name} is a TGA file of a kind that this program does not read (type {kind}, {bits} bits)"
        ));
    }
    let image = image::load_from_memory_with_format(tga, image::ImageFormat::Tga)
        .map_err(|problem| format!("{name} is not read: {problem}"))?;
    let pixels = image.into_rgba8();
    Ok((pixels.width(), pixels.height(), pixels.into_raw()))
}

/// The texture of a post shader: a DDS file, or a TGA file by its name.
fn image_texture(scene: &SceneView, name: &str, bytes: &[u8]) -> Result<wgpu::TextureView, String> {
    if !name.to_ascii_lowercase().ends_with(".tga") {
        return dds_texture(scene.device, scene.queue, name, bytes);
    }
    let (width, height, pixels) = tga_pixels(name, bytes)?;
    let texture = scene.device.counted_texture_with_data(
        scene.queue,
        &wgpu::TextureDescriptor {
            label: Some(name),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        wgpu::util::TextureDataOrder::MipMajor,
        &pixels,
    );
    Ok(texture.counted_view(&Default::default()))
}

/// Does `work`, the GPU objects of a load or the pipelines of a part, as a long step: a slow PC
/// does not make it a stall. Logs its time: one line for each such step of the frame thread, the
/// numbers for the watchdog's limits on slow hardware.
fn timed<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let _long = nirender_wgpu::LongStep::begin();
    let started = Instant::now();
    let done = work();
    println!("step time: {what} in {:.3} s", started.elapsed().as_secs_f64());
    done
}

fn make_ripples(scene: &SceneView) -> ripples::Ripples {
    timed("the dynamic waves' pipelines", || ripples::Ripples::new(scene))
}

fn make_blend(scene: &SceneView) -> blend::Blend {
    timed("the blend's pipeline", || blend::Blend::new(scene))
}

fn make_map_tiles(scene: &SceneView, views: &view::ViewBinding) -> map_tile::MapTiles {
    timed("the map tiles' pipeline", || map_tile::MapTiles::new(scene, views))
}

fn make_shadow_history(scene: &SceneView) -> shadow_temporal::ShadowTemporal {
    timed("the shadow history's pipelines", || {
        shadow_temporal::ShadowTemporal::new(scene.device)
    })
}

fn make_caustics(
    scene: &SceneView,
    intensity: f32,
    session: &core_mods::Shared,
    view_layout: &wgpu::BindGroupLayout,
) -> caustics::Caustics {
    timed("the caustics' pipeline", || {
        session.first_build(
            scene.device,
            core_mods::CAUSTICS_HOME,
            core_mods::ModFile::Caustics,
            |hooks| caustics::Caustics::new(scene, intensity, Water::dry_cut(), view_layout, hooks),
        )
    })
}

/// A terrain vertex of `terrain.bin` has 20 bytes: the position, the normal and the colour.
const LAND_VERTEX: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Unorm8x4];

/// The pipelines of the land with `lighting_hooks`, in `layout`.
fn land_pipelines(scene: &SceneView, layout: &wgpu::PipelineLayout, lighting_hooks: &str) -> LandPipelines {
    let device = scene.device;
    let source = land_source(lighting_hooks);
    let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("distant land"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    // The land of the frame goes into the pass of the game (its samples); the mirror of the
    // water is a texture of this program, with one sample.
    let make_pipeline =
        |cull_mode: Option<wgpu::Face>, polygon_mode: wgpu::PolygonMode, multisample: wgpu::MultisampleState| {
            device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("distant land"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 20,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &LAND_VERTEX,
                    })],
                },
                // The frame has the two sides of the land. The mirror of the water has one side,
                // as the Direct3D 9 path has it (`CullMode` of the pass of the land reflection):
                // the land under the water, which the lower cut of the dynamic waves lets in, is
                // then seen from its back and is not drawn over the reflection.
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode,
                    polygon_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: scene.depth_format,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(nirender_wgpu::depth::compare(wgpu::CompareFunction::LessEqual)),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample,
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(core_files::STORED_FS),
                    // The tone mode of the session for the store (W766 commit 6).
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[nirender_wgpu::keeps_above_1_constant(scene)],
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format: scene.target_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
    let fill = make_pipeline(None, wgpu::PolygonMode::Fill, scene.multisample(false));
    // The same as lines, for a frame in which the game draws in wireframe (see
    // `SceneView::wireframe`); a device without the line mode draws the land filled then.
    let line_mode = device.features().contains(wgpu::Features::POLYGON_MODE_LINE);
    let lines = line_mode.then(|| make_pipeline(None, wgpu::PolygonMode::Line, scene.multisample(false)));
    // The mirror turns the winding: the front of the land is the other face there, as
    // the statics have it.
    let mirror = make_pipeline(Some(wgpu::Face::Front), wgpu::PolygonMode::Fill, Default::default());
    let mirror_lines =
        line_mode.then(|| make_pipeline(Some(wgpu::Face::Front), wgpu::PolygonMode::Line, Default::default()));
    // A view of its own into a rendered texture: one sample, both sides, as the frame has them.
    let picture = make_pipeline(None, wgpu::PolygonMode::Fill, Default::default());
    let picture_lines = line_mode.then(|| make_pipeline(None, wgpu::PolygonMode::Line, Default::default()));
    LandPipelines {
        fill,
        lines,
        mirror,
        mirror_lines,
        picture,
        picture_lines,
    }
}

/// The GPU objects of the land. `core_mods`: the core mods of the session, whose lighting hooks
/// join its shader.
fn make_gpu(
    scene: &SceneView,
    loaded: &Loaded,
    view_layout: &wgpu::BindGroupLayout,
    core_mods: &core_mods::Shared,
) -> Result<Gpu, String> {
    let device = scene.device;
    let textures = [
        dds_texture(scene.device, scene.queue, TERRAIN_ATLAS_FILE_NAME, &loaded.atlas)?,
        dds_texture(scene.device, scene.queue, TERRAIN_MATERIAL_FILE_NAME, &loaded.material)?,
        dds_texture(
            scene.device,
            scene.queue,
            TERRAIN_MATERIAL_FLAGS_FILE_NAME,
            &loaded.material_flags,
        )?,
        dds_texture(
            scene.device,
            scene.queue,
            TERRAIN_PATCH_ALBEDO_FILE_NAME,
            &loaded.patch_albedo,
        )?,
        dds_texture(
            scene.device,
            scene.queue,
            TERRAIN_BLEND_PATTERNS_FILE_NAME,
            &loaded.blend_patterns,
        )?,
    ];
    let sampler = device.counted_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });
    let uniforms = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("distant land"),
        size: size_of::<LandUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("distant land"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture_entry(1),
            texture_entry(2),
            texture_entry(3),
            texture_entry(4),
            texture_entry(5),
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let mut entries = vec![wgpu::BindGroupEntry {
        binding: 0,
        resource: uniforms.as_entire_binding(),
    }];
    for (index, view) in textures.iter().enumerate() {
        entries.push(wgpu::BindGroupEntry {
            binding: index as u32 + 1,
            resource: wgpu::BindingResource::TextureView(view),
        });
    }
    entries.push(wgpu::BindGroupEntry {
        binding: 6,
        resource: wgpu::BindingResource::Sampler(&sampler),
    });
    let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("distant land"),
        layout: &layout,
        entries: &entries,
    });
    // Group 0: the view group (the view of the pass and the lamps); group 1: the values
    // and the textures of the land. The shadow map has the view group only.
    let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("distant land"),
        bind_group_layouts: &[Some(view_layout), Some(&layout)],
        immediate_size: 0,
    });
    let shadow_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("distant land shadow"),
        bind_group_layouts: &[Some(view_layout)],
        immediate_size: 0,
    });
    let attributes = LAND_VERTEX;
    let pipelines = core_mods.first_build(device, core_mods::LAND_HOME, ModFile::Lighting, |hooks| {
        land_pipelines(scene, &pipeline_layout, hooks)
    });

    // The casters of the shadow map (`ShadowVS` and `ShadowPS` of `XE Shadowmap.fx`): the land
    // with the depth from the sun. The view group only (the matrix of the layer in
    // `view_projection`).
    let shadow_source = land_shadow_source();
    let shadow_module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("distant land shadow"),
        source: wgpu::ShaderSource::Wgsl(shadow_source.into()),
    });
    let shadow_pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("distant land shadow"),
        layout: Some(&shadow_layout),
        vertex: wgpu::VertexState {
            module: &shadow_module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 20,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            })],
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            unclipped_depth: shadow::unclipped_depth(device),
            ..Default::default()
        },
        // The depth of the shadow map only (cleared to 1, the far end): no fragment stage.
        depth_stencil: Some(shadow::caster_depth()),
        multisample: Default::default(),
        fragment: None,
        multiview_mask: None,
        cache: None,
    });

    let terrain = &loaded.terrain;
    let mut meshes = Vec::with_capacity(terrain.meshes.len());
    for mesh in &terrain.meshes {
        if mesh.vertices.is_empty() || mesh.triangles.is_empty() {
            continue;
        }
        let vertices = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("distant land, vertices"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let indexes = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("distant land, indexes"),
            contents: bytemuck::cast_slice(&mesh.triangles),
            usage: wgpu::BufferUsages::INDEX,
        });
        let center = mesh.bounding_sphere.center;
        meshes.push(Mesh {
            vertices,
            indexes,
            index_count: mesh.triangles.len() as u32 * 3,
            center: [center.x, center.y, center.z],
            radius: mesh.bounding_sphere.radius,
        });
    }
    let bounds = |pick: fn(f32, f32) -> f32, corner: fn(&TerrainMesh) -> [f32; 2]| {
        terrain
            .meshes
            .iter()
            .filter(|mesh| !mesh.vertices.is_empty())
            .map(corner)
            .reduce(|a, b| [pick(a[0], b[0]), pick(a[1], b[1])])
            .unwrap_or_default()
    };
    let land_height = land_height::LandHeight::new(
        scene,
        &meshes,
        wgpu::VertexBufferLayout {
            array_stride: 20,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        },
        bounds(f32::min, |mesh| [mesh.bounding_box.min.x, mesh.bounding_box.min.y]),
        bounds(f32::max, |mesh| [mesh.bounding_box.max.x, mesh.bounding_box.max.y]),
    );
    let material = terrain.material_size_xy;
    Ok(Gpu {
        pipelines,
        pipeline_layout,
        samples: scene.samples,
        group,
        uniforms,
        shadow_pipeline,
        meshes,
        land_height,
        terrain: [
            terrain.world_origin.x,
            terrain.world_origin.y,
            1.0 / material[0].max(1) as f32,
            1.0 / material[1].max(1) as f32,
        ],
        atlas: [
            terrain.logical_tile_size as f32,
            terrain.gutter_size as f32,
            terrain.physical_tile_size as f32,
            terrain.tiles_per_row.max(1) as f32,
        ],
        atlas_more: [
            1.0 / terrain.atlas_size.max(1) as f32,
            1.0 / terrain.atlas_size.max(1) as f32,
            terrain.pattern_count as f32,
            0.0,
        ],
        patterns: [
            terrain.pattern_tile_size as f32,
            terrain.pattern_gutter_size as f32,
            terrain.pattern_physical_size.max(1) as f32,
            terrain.patterns_per_row.max(1) as f32,
        ],
    })
}

/// The near plane of the land's projection for a view whose own near plane is `game_near`.
/// It is MGE XE's own near plane, 64 units, unless the view's near plane is farther: a mirror
/// whose near plane is the mirror itself must not show land or statics between its camera and
/// the mirror.
fn land_near(game_near: f32) -> f32 {
    (NEAR - 1e-2).max(game_near)
}

/// The projection is a perspective one: Direct3D's `m[2][3]` is 1 for it and 0 for an
/// orthographic one, whose depth terms the land's projection cannot take.
fn is_perspective(projection: &[f32; 16]) -> bool {
    projection[11] != 0.0
}

impl Gpu {
    /// The pipeline of the land for the frame: lines when the game draws in wireframe and
    /// the device has the line mode, filled otherwise.
    fn pipeline_for(&self, scene: &SceneView) -> &wgpu::RenderPipeline {
        let (fill, lines) = if scene.samples == self.samples {
            (&self.pipelines.fill, &self.pipelines.lines)
        } else {
            (&self.pipelines.picture, &self.pipelines.picture_lines)
        };
        if scene.wireframe {
            lines.as_ref().unwrap_or(fill)
        } else {
            fill
        }
    }

    /// Draws the land in the main view or in a view of its own, or notes why not (`skip`).
    /// Returns the number of meshes drawn.
    fn draw_land(
        &self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        view: &wgpu::BindGroup,
        planes: &[[f32; 4]; 6],
        skip: Option<Skip>,
    ) -> u64 {
        if let Some(reason) = skip {
            pass_report::note_skipped(part::TERRAIN, reason);
            return 0;
        }
        pass.push_debug_group("distant land");
        let groups = [Some(view), Some(&self.group)];
        let drawn = self.draw_meshes(pass, self.pipeline_for(scene), &groups, planes, |_| false);
        pass.pop_debug_group();
        pass_report::note_ran(part::TERRAIN);
        drawn
    }

    /// Writes the values of the land for the frame: the view range of the game, and the blend of
    /// the ground.
    fn write_uniforms(&self, scene: &SceneView, view_range: f32, blend: nirender_wgpu::LandBlendMode) {
        let land = LandUniforms {
            terrain: self.terrain,
            atlas: self.atlas,
            atlas_more: self.atlas_more,
            patterns: self.patterns,
            range: [view_range, blend.uniform(), 0.0, 0.0],
        };
        scene.queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&land));
    }

    /// Draws the meshes of the land that are inside `planes` and not `skip`ped into the pass of
    /// a view (the main view, a view of its own, a layer of the shadow map, the mirror), with
    /// `pipeline` and the bind groups `groups` from 0 on. Returns the number of meshes drawn.
    fn draw_meshes(
        &self,
        pass: &mut wgpu::RenderPass<'static>,
        pipeline: &wgpu::RenderPipeline,
        groups: &[Option<&wgpu::BindGroup>],
        planes: &[[f32; 4]; 6],
        skip: impl Fn(&Mesh) -> bool,
    ) -> u64 {
        pass.set_pipeline(pipeline);
        for (index, group) in groups.iter().enumerate() {
            pass.set_bind_group(index as u32, *group, &[]);
        }
        let mut drawn = 0;
        for mesh in &self.meshes {
            if !sphere_in(planes, mesh.center, mesh.radius) || skip(mesh) {
                continue;
            }
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indexes.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            drawn += 1;
        }
        drawn
    }

    /// The same for the land in the mirror of the water.
    fn mirror_pipeline_for(&self, scene: &SceneView) -> &wgpu::RenderPipeline {
        if scene.wireframe {
            self.pipelines.mirror_lines.as_ref().unwrap_or(&self.pipelines.mirror)
        } else {
            &self.pipelines.mirror
        }
    }
}

/// The light for each pixel of MGE XE, for the draws of the world of a frame.
#[derive(Clone, Copy)]
struct PerPixel {
    /// A point light ends at this number times its radius. 0: a light has no end.
    fade: f32,
    /// The lights as MGE XE on Direct3D 9 decodes them
    /// (`distant_land.per_pixel_original_lights`); else the lights of the game.
    original: bool,
    /// The PBR path lights its draws as OpenMW's PBR shaders do (`distant_land.pbr_lights`
    /// "bright", [`PBR_BRIGHT_BIT`]: only the PBR functions of the draw shader read it, and it is
    /// outside the shade bits of a stage key, so it makes no new pipeline); else with the strength
    /// and the falloff of the game.
    bright: bool,
}

/// The constant of the falloff that the lights of a draw share when none of them has one.
pub(crate) const ORIGINAL_SHARED_CONSTANT: f32 = 0.33;

/// A point light as MGE XE on Direct3D 9 decodes it (`distant_land.per_pixel_original_lights`):
/// its colour, the part of its light that does not depend on the facing, its quadratic term,
/// and the distance that it moves along the camera's z axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OriginalLight {
    pub color: [f32; 3],
    pub wrap: f32,
    pub quadratic: f32,
    pub bias: f32,
}

/// The packing of one point light with the `falloff` (constant, linear, quadratic) and the
/// `color` of the game, for [`PerPixel::shade_lights`] and the distant lamps. A light with a
/// constant term sets `shared_constant`, which the lights of the draw share; the lights after it
/// read it.
pub(crate) fn original_light(falloff: [f32; 3], color: [f32; 3], shared_constant: &mut f32) -> OriginalLight {
    let mut color = color;
    let (mut wrap, mut quadratic, mut bias) = (0.0f32, 0.0f32, 0.0f32);
    if falloff[0] > 0.0 {
        *shared_constant = falloff[0];
        quadratic = falloff[2];
    } else if falloff[2] > 0.0 {
        color = color.map(|c| c * *shared_constant);
        wrap = 1.0 + 1e-4 / falloff[2].sqrt();
        quadratic = *shared_constant * falloff[2];
    } else if falloff[1] == 0.100_000_01 {
        quadratic = 5e-5;
    } else if falloff[1] > 0.0 {
        color = [0.25 + 1e-4 / falloff[1]; 3];
        wrap = 1.0;
        quadratic = 0.5555 * falloff[1] * falloff[1];
        bias = 25.0;
    }
    OriginalLight {
        color,
        wrap,
        quadratic,
        bias,
    }
}

impl PerPixel {
    /// The lights of a draw as the per-pixel light changes them; `camera_z` is the z axis of
    /// the camera in the space of the lights.
    fn shade_lights(&self, lights: &mut [LightData], camera_z: [f32; 3], sky: bool) {
        let mut shared_constant = ORIGINAL_SHARED_CONSTANT;
        for light in lights.iter_mut() {
            if light.position[3] == 3.0 {
                let direction = light.direction;
                let length = (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
                    .sqrt()
                    .max(1e-12);
                let scale = if sky { 0.0 } else { 1.0 };
                light.diffuse = [
                    light.diffuse[0] * scale,
                    light.diffuse[1] * scale,
                    light.diffuse[2] * scale,
                    0.0,
                ];
                light.ambient = [
                    light.ambient[0] * scale,
                    light.ambient[1] * scale,
                    light.ambient[2] * scale,
                    0.0,
                ];
                light.position = [0.0, 0.0, 0.0, 3.0];
                light.direction = [direction[0] / length, direction[1] / length, direction[2] / length, 0.0];
            } else if !self.original {
                // The light of the game as it is: only the fade of MGE XE at a multiple of
                // its radius. The engine's light has no range and no fade (0x6BAAF0). A spot
                // light keeps its type and its cone.
                let radius = light.cone[2];
                let cutoff = if self.fade > 0.0 && radius > 0.0 {
                    lamp_grid::fade_end(radius, self.fade)
                } else {
                    0.0
                };
                if light.position[3] != 2.0 {
                    light.position[3] = 1.0;
                }
                light.cone[3] = if cutoff > 0.0 { 1.0 / cutoff } else { 0.0 };
            } else {
                let falloff = light.attenuation;
                let OriginalLight {
                    color,
                    wrap,
                    quadratic,
                    bias,
                } = original_light(
                    [falloff[0], falloff[1], falloff[2]],
                    [light.diffuse[0], light.diffuse[1], light.diffuse[2]],
                    &mut shared_constant,
                );
                let radius = light.cone[2];
                let cutoff = if self.fade > 0.0 && radius > 0.0 {
                    lamp_grid::fade_end(radius, self.fade)
                } else {
                    0.0
                };
                let position = light.position;
                let kind = if position[3] == 2.0 { 2.0 } else { 1.0 };
                light.diffuse = [color[0], color[1], color[2], 0.0];
                light.ambient = [wrap, 0.0, 0.0, 0.0];
                light.position = [
                    position[0] + bias * camera_z[0],
                    position[1] + bias * camera_z[1],
                    position[2] + bias * camera_z[2],
                    kind,
                ];
                // `w` stays: the falloff exponent of a spot light.
                light.attenuation = [0.0, 0.0, quadratic, falloff[3]];
                // The cosines of a spot light stay, and the radius: the reach of the light in
                // the clusters of the frame without a cut-off (`nirender_wgpu::FrameLights`).
                light.cone[3] = if cutoff > 0.0 { 1.0 / cutoff } else { 0.0 };
            }
        }
        // One constant for all the lights of the draw, as the one register of Direct3D 9.
        if self.original {
            for light in lights.iter_mut() {
                light.attenuation[0] = shared_constant;
            }
        }
    }
}

/// The light of a pixel, and the curve of MGE XE for its light for each pixel. A point light
/// is the light of the game ([`GAME_LIGHTS_BIT`] of `counts.w`): its colour, its ambient colour, the
/// three numbers of its falloff and its range, as the fixed function of Direct3D 8 lights a
/// vertex, at the pixel. Without the bit it is packed as MGE XE on Direct3D 9 has it
/// (`PerPixelPS` of `XE FixedFuncEmu.fx`, `distant_land.per_pixel_original_lights`):
/// `ambient.x` is a part that does not depend on the normal, `attenuation.z` and
/// `attenuation.x` are the two numbers of the falloff. In both, `cone.w` is 1 over the
/// distance where the light ends (0: no end), the fade of MGE XE, a spot light (`position.w`
/// 2) has the cone of Direct3D 8 (`spot_cone` of [`nirender_wgpu::spot`], which the world
/// shader has), and a directional light is the sun.
/// [`UNDER_WATER_BITS`] of `counts.w`: the draw adds to the picture and the camera is under water:
/// the light of the draw goes to the colour of the water with the distance. Any other draw
/// takes the fog of the crate's `fogged`: a draw that adds to the picture gets darker and
/// takes no fog colour. The text reads the bits of `counts.w` and `light_range.w` by the names
/// of `nirender_wgpu::draw_bits`, which the world shader has as WGSL constants.
fn draw_shade() -> &'static str {
    core_files::WORLD.part("shade")
}

/// True for a class of the sky: [`CLASS_SKY_FIRST`] (the dome) to [`CLASS_SKY_LAST`] (the glare of the sun).
fn sky_class(class: u32) -> bool {
    (CLASS_SKY_FIRST..=CLASS_SKY_LAST).contains(&class)
}

/// True when a draw with these facts takes the sun's shadow (`DrawData::extension` 5 and 7):
/// it writes depth, it does not add to the picture, and it is not of the sky, whose values have
/// those places ([`sky_shader`]).
fn takes_sun_shadow(facts: &DrawFacts) -> bool {
    facts.depth_write && !(facts.blend_enable && facts.destination_blend == 2) && !sky_class(facts.class)
}

/// True when the shadow of a draw takes its alpha ([`SUN_SHADOW_ALPHA_BIT`]): it blends, and the
/// blend does not scale its colour by the alpha. A blend whose source factor is the alpha (5)
/// scales the shadow with the colour; the alpha in the shadow too makes a half-covered pixel too
/// light, as the neighbour texture of the near land was (W856).
fn shadow_takes_alpha(facts: &DrawFacts) -> bool {
    facts.blend_enable && facts.source_blend != 5
}

/// The sky of MGE XE: `SkyVS` and `SkyPS` of `XE Mod Sky.fx` for the sky dome, with
/// `fogColourSky` and `fogColourScatter` of `XE Common.fx`. The values of `draw.extension`
/// ([`Environment::sky`]):
/// 0 the far fog colour, and `sunVis` in w; 1 the sky colour, and the nice weather number in w;
/// 2 the sky colour for the scattering, and 1 in w when the camera is above the water; 3 the
/// direction to the sun, and the red of `sunAmb` in w; 4 `outscatter`, and the green of
/// `sunAmb` in w; 5 `inscatter`, and the blue of `sunAmb` in w; 6 the three numbers of the
/// altitude of the sun; 7 `sunCol`, and `time` in w. `sunVis`, `sunAmb`, `sunCol` and `time`
/// are for the clouds hook ([`SKY_LIBRARY_BODIES`]).
fn sky_shader() -> &'static str {
    core_files::SKY.part("sky")
}

/// The library of the clouds hook (`core_mods::SKY_LIBRARY`) without `sky_fog_color`, which
/// [`sky_shader`] has: the values of the frame from the sky's values. `cloud_texture` and
/// `CloudPixel` are the world shader's (`nirender_wgpu`).
const SKY_LIBRARY_BODIES: &str = "
fn sky_time() -> f32 { return draw.extension[7].w; }
fn sky_sun_color() -> vec3f { return draw.extension[7].rgb; }
fn sky_ambient_color() -> vec3f { return vec3f(draw.extension[3].w, draw.extension[4].w, draw.extension[5].w); }
fn sky_sun_position() -> vec3f { return draw.extension[3].xyz; }
fn sky_sun_visibility() -> f32 { return draw.extension[0].w; }
fn sky_color_value() -> vec3f { return draw.extension[1].rgb; }
fn sky_fog_far_color() -> vec3f { return draw.extension[0].rgb; }
";

/// The sky part of the world shader: [`scattering_function`] and [`sky_shader`], and with the
/// clouds hook of a core mod (`core_mods.rs`) its library and `extension_clouds_color`, which
/// calls the hook.
fn sky_shader_text(sky_hooks: Option<&str>) -> String {
    let sky = format!("{}{}", scattering_function(), sky_shader());
    match sky_hooks {
        None => sky,
        Some(hooks) => format!(
            "{sky}{SKY_LIBRARY_BODIES}{hooks}\nfn extension_clouds_color(p: CloudPixel) -> vec4f {{ return clouds_color(p); }}\n"
        ),
    }
}

/// A stage at the end of the world scene ([`Extension::world_end`]), in the order of the draws.
#[derive(Clone, Copy, PartialEq, Debug)]
enum WorldEnd {
    /// The points of light or the smoke of the distant lamps and fires, where the game's draws
    /// blend into the distant land.
    Sprites(Kind),
    SeaCaustics,
    /// The far water and the surfaces of water volumes: one draw list ([`Water::draw_volumes`]).
    Surfaces,
}

impl WorldEnd {
    /// The stage for the renderer: its number is the place in the order.
    fn stage(self) -> WorldEndStage {
        let (id, name, reads) = match self {
            WorldEnd::Sprites(kind) => (kind as u32, "distant lamps in the blend", Reads::NONE),
            // They multiply the picture by a blend.
            WorldEnd::SeaCaustics => (Kind::ALL.len() as u32, "caustics under the sea", Reads::DEPTH),
            WorldEnd::Surfaces => (Kind::ALL.len() as u32 + 1, "far water and water volumes", Reads::ALL),
        };
        WorldEndStage { id, name, reads }
    }

    fn of(id: u32) -> Option<WorldEnd> {
        Kind::ALL
            .into_iter()
            .map(WorldEnd::Sprites)
            .chain([WorldEnd::SeaCaustics, WorldEnd::Surfaces])
            .find(|stage| stage.stage().id == id)
    }
}

/// What the chain of the main view can read of the world around it: the sun's shadow map when the
/// frame has it (`shadow`), and the height map of the land in an exterior.
fn main_around<'a>(scene: &SceneView, shadow: Option<&'a Shadow>, gpu: Option<&'a Gpu>) -> post::Around<'a> {
    let axis = [scene.view[2], scene.view[6], scene.view[10]];
    post::Around {
        shadow: shadow.map(|shadow| (&*shadow.map_view, shadow.receiver(scene.eye, axis))),
        land: gpu.filter(|_| !scene.interior).map(|gpu| &gpu.land_height),
    }
}

/// The flags of the environment for the post chain, as `postProcess` of the Direct3D 9 path sets them:
/// 1 an interior that is not like an exterior, 2 an exterior, 4 an interior that behaves as an
/// exterior, 8 under water, 16 above, 32 the sun visible, 64 not. The key `mgeflags` of a shader
/// names those that turn it off.
fn post_flags(scene: &SceneView, frame: &FrameFacts) -> u32 {
    let like_exterior = scene.like_exterior;
    (if like_exterior { 0 } else { 1 })
        | (if scene.interior { 0 } else { 2 })
        | (if scene.interior && like_exterior { 4 } else { 0 })
        | (if frame.under_water { 8 } else { 16 })
        | (if frame.sun_vis >= 0.001 { 32 } else { 64 })
}

impl Extension for DistantLand {
    fn name(&self) -> String {
        build_id()
    }

    fn overlay_lines(&self) -> Vec<String> {
        self.problem
            .iter()
            .cloned()
            .chain(self.core_mods.problems())
            .chain(self.tunables.lines())
            .chain(self.live_parts.lines())
            .chain(self.debug_view.left_out_line().map(str::to_owned))
            .chain(debug_view::shadow_boxes_line(self.debug_view.lines, self.shadow_in_frame))
            .chain(
                self.debug_view
                    .lines
                    .contains(LineSources::LUA)
                    .then(|| self.lua_shapes.line()),
            )
            .collect()
    }

    /// The status text and the frame rate of MGE XE, as `StatusOverlay::show` draws them on
    /// Direct3D 9: nothing without `render.messages`.
    fn status(&self) -> Status {
        let flags = self.settings.map_or(0, |settings| settings.flags);
        if flags & DISPLAY_MESSAGES == 0 {
            return Status::default();
        }
        let message = self
            .status
            .as_ref()
            .filter(|(_, _, until)| Instant::now() < *until)
            .map(|(text, warning, _)| (text.clone(), *warning));
        Status {
            message,
            frame_rate: flags & FPS_COUNTER != 0,
        }
    }

    fn settings(&self) -> ExtensionSettings {
        ExtensionSettings {
            anisotropy: self.anisotropy,
            sky_map_filter: self.sky_map_filter,
            frame_latency: self.frame_latency,
            land_blend: self.land_blend,
            table_order: Some(self.table_order),
            made_levels_ms: Some(f64::from(self.mip_budget_ms)),
            vsync: self.vsync,
            texture_slots: self.texture_slots,
            samples: self.samples,
            tone_at_end: tones_at_end(self.tone_curve),
            pbr_materials: self.pbr_materials,
            pbr_smoothness: self.pbr_smoothness,
        }
    }

    fn loading(&self) -> bool {
        self.loading.is_some() || self.generation.is_some() || self.statics.as_ref().is_some_and(|statics| statics.loading())
    }

    fn offline(&mut self) {
        self.synchronous = true;
        if let Some(statics) = self.statics.as_mut() {
            statics.synchronous = true;
        }
    }

    /// The answers for the frame: the fog distances and the blend when the terrain is in
    /// the frame, the light for each pixel by its settings, the sky with the scattering.
    fn frame(&mut self, scene: &SceneView) -> FrameParameters {
        self.frames_seen += 1;
        // The pipelines of the listed stores take the tone mode from the scene (W766 commit 6).
        debug_assert_eq!(scene.tone_at_end, tones_at_end(self.tone_curve), "one tone mode in a frame");
        // `before_world` of this frame chooses the glows and the smoke again.
        self.sprites_chosen = [false; 2];
        self.stop_without_hello();
        if std::mem::take(&mut self.reload_wanted) {
            self.reload_core_mods(scene);
        }
        if std::mem::take(&mut self.tone_changed) {
            self.renew_tone_pipelines(scene);
        }
        self.scene_sun = scene.sun_direction.map(|direction| (direction, scene.sun_color));
        self.shadow_day = 1.0 - self.night(scene);
        self.finish_generation();
        self.finish_load(scene);
        // The statics' catalog is taken in any cell, as the terrain is: an interior cell is a
        // world space of its own only once the catalog is there (`cell_facts`).
        self.poll_lights(scene);
        if let Some(statics) = self.statics.as_mut() {
            statics.finish_load(scene);
        }
        self.apply_settings();
        self.reject_unknown_statics();
        self.cell_facts(scene);
        self.facts = DistantFacts {
            on: self.enabled,
            cell: self.distant_cell,
            terrain: self.gpu.is_some(),
            like_exterior: self.like_exterior,
        };
        self.free_idle_spares(scene.frame);
        if let Some(statics) = self.statics.as_mut() {
            statics.set_margin(self.tunables.get(tunables::STATICS_MARGIN));
        }
        // A game load or a teleport (the prefetch record) waits for the statics; each world
        // frame counts for a wait.
        self.prefetch = None;
        if let Some((_, frames)) = self.arrival.as_mut() {
            *frames += 1;
        }
        // The picture kept under a menu (`runtime.menu_caching`): a frame that shows it does
        // no work of distant land; the frame that keeps a new one runs the post stage.
        let flags = self.environment.map_or(0, |e| e.flags);
        // The shadow's history: this frame's, from its shadow map below.
        self.temporal_frame = None;
        let caching = self.settings.is_some_and(|s| s.flags & USE_MENU_CACHING != 0) && flags & environment_flag::MENU != 0;
        self.menu_kept &= caching;
        self.menu_keeping = caching && !self.menu_kept;
        if self.menu_kept {
            // The answers of this path too: no later call of the frame takes those of the frame
            // before.
            self.answers = FrameAnswers::UnderMenu;
            self.plan = self.make_plan(scene);
            return FrameParameters {
                post: true,
                ..FrameParameters::default()
            };
        }
        // The terrain is for an exterior; the water for any cell with water. The statics, the
        // fog distances and the blend are for a cell with a world space (`isDistantCell` of
        // the Direct3D 9 path): an exterior, an interior that is like one, or a plain interior
        // cell with statics in the distant land data. The shadow map and the sky are for a
        // cell that is like an exterior.
        let distant = self.facts.distant();
        // The water: a cell with water (`CellHasWater` of MGE XE), an exterior or an interior,
        // with the land or without it. Without terrain in the frame its reflection is one
        // colour (`reflection`).
        let water_cell = self.water_on && self.environment.is_some_and(|e| e.has_water != 0);
        if (water_cell || (self.water_on && self.volumes_wanted)) && self.water_enabled && self.water.is_none() {
            self.make_water(scene);
        }
        let water = water_cell && self.water.is_some();
        if let Some(water) = self.water.as_mut() {
            if let Some(corners) = self.water_masks.take() {
                println!("water: {} triangles of dry spaces", corners.len() / 3);
                water.set_masks(scene, &corners);
                self.water_masks_given = Some(corners);
            }
        }
        // The surfaces of water volumes: in any cell, when the water is there. The lights of
        // the frame are binned for them when the last frame drew one near the camera.
        let near_volumes = std::mem::replace(&mut self.volumes_drawn, false);
        if let Some(water) = self.water.as_mut() {
            water.start_frame();
            water.set_debug(scene, self.debug_view.water_term());
        }
        self.far_water.clear();
        self.volumes_ready = self.water_on && self.water_enabled && self.water.is_some() && self.volume_skip().is_none();
        // In a water volume its top is the level of the water of the frame: the sea plane is
        // not cut there.
        let in_volume = self
            .environment
            .is_some_and(|e| e.flags & environment_flag::IN_WATER_VOLUME != 0);
        // The dynamic waves: the simulation of the frame, before a water surface reads it.
        // With distant land off too: the water is the only reader, so the waves run in a cell
        // with water, and where the last frame drew a surface of a water volume. After a pause
        // the first step is short (`MOST_FRAME_TIME`), and waves from another place are gone
        // (`kept_part`).
        if !self.water_on {
            pass_report::note_skipped(part::DYNAMIC_WAVES, "the water is off");
        } else if !self.ripples_enabled {
            pass_report::note_skipped(part::DYNAMIC_WAVES, "the dynamic waves are off");
        } else if !water_cell && !near_volumes {
            pass_report::note_skipped(part::DYNAMIC_WAVES, "no water in the cell");
        } else {
            if let Some(e) = self.environment {
                let ripples = self.ripples.get_or_insert_with(|| make_ripples(scene));
                ripples.simulate(
                    scene,
                    &ripples::Inputs {
                        time: e.time,
                        like_exterior: scene.like_exterior,
                        precipitation: e.precipitation,
                        foot: (e.foot_valid != 0).then_some(e.foot_pos),
                        water_level: e.surface_level(),
                        player_height: e.player_height,
                    },
                );
            } else {
                pass_report::note_skipped(part::DYNAMIC_WAVES, "no environment record");
            }
        }
        // The chain of post shaders runs in an interior and with distant land off too, as it
        // does with MGE XE on Direct3D 9: its wave texture is that of the water, or one made
        // from the same wave file when the frame has no water object. Without the file the
        // shaders get a flat wave texture: a shader that reads it is wrong, but the chain still
        // runs.
        if self.post_enabled && self.post.is_none() {
            self.make_post(scene);
        }
        // The shaders that a mod loaded or changed since the last frame, and those that the
        // thread of the post shaders made.
        let end_tone = self.end_tone();
        if let Some(post) = self.post.as_mut() {
            post.set_tone(scene.device, end_tone);
            post.set_debug(scene, self.debug_view.post_term());
            let mut names = post.take_made(scene);
            for name in std::mem::take(&mut self.shader_states_new) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            for name in names {
                if let Some(state) = self.shader_states.iter().find(|state| state.name == name) {
                    let root = self.root.clone();
                    post.set_state(scene, state, &|name| data_file(&root, name));
                }
            }
            // The results of the loads, for the game side. A replay of a capture writes no
            // file.
            if !self.synchronous {
                post.status.write(&self.root);
            }
        }
        let chain = self.chain_skip();
        let post = chain.is_none();
        let (normals, before_blends) = self
            .environment
            .zip(self.post.as_ref())
            .filter(|_| post)
            .map(|(environment, chain)| {
                let flags = post_flags(scene, &FrameFacts::of(&environment));
                (chain.reads_normals(flags), chain.runs_before_blends(flags))
            })
            .unwrap_or_default();
        // The glare of the sun of the game (class 8) goes when a shader draws its own sun.
        // This is apart from the engine's own glare (the jump at 0x4404FB): d3d8.dll asks MWSE
        // to turn it off when its chain at the start has such a shader
        // (`MWPatches::disableSunglare`).
        let no_glare = post && self.post.as_ref().is_some_and(|post| post.no_sun_glare);
        if no_glare {
            pass_report::on_request(&[part::SUN_GLARE]);
            pass_report::note_skipped(part::SUN_GLARE, "a post shader draws its own sun");
        }
        // The shadow map: its matrices from the camera and the sun of this frame.
        let mut values = [[0.0f32; 4]; 32];
        let mut shadow_map = None;
        self.shadow_in_frame = false;
        let mut shadow_sweep = [0.0; 3];
        if let Some(shadow) = self.shadow.as_mut() {
            shadow.set_debug(scene, &self.debug_view);
        }
        if let Some(reason) = self.shadow_skip(distant) {
            Self::note_shadow_skipped(reason);
        } else {
            if self.shadow.is_none() {
                self.make_shadow(scene);
            }
            let light_vec = shadow::light_vector(scene.sun_direction);
            let snap = shadow::Snap::of_tunable(self.tunables.get(tunables::SHADOW_SNAP));
            let filter = shadow::Filter {
                bias: self.tunables.get(tunables::SHADOW_BIAS),
                normal_offset: self.tunables.get(tunables::SHADOW_NORMAL_OFFSET),
                kernel: self.tunables.get(tunables::SHADOW_KERNEL),
                receiver_plane: self.tunables.get(tunables::SHADOW_RECEIVER_PLANE),
            };
            let first_end = self.tunables.get(tunables::SHADOW_FIRST_END);
            let band = self.tunables.get(tunables::SHADOW_BLEND);
            let far_every = self.tunables.get(tunables::SHADOW_FAR_EVERY).round().max(1.0) as u32;
            match (self.shadow.as_mut(), self.environment, light_vec) {
                (Some(shadow), Some(e), Some(light_vec)) => {
                    let eye = scene.eye.map(|v| v as f32);
                    // Other classes cast now: no layer keeps the casters of before.
                    if self.casters_to_report {
                        shadow.turns.forget();
                    }
                    shadow.set_frame(
                        eye,
                        &scene.view,
                        &scene.projection,
                        self.draw_distance,
                        e.near_view_range,
                        light_vec,
                        snap,
                        first_end,
                        band,
                        far_every,
                    );
                    shadow.set_filter(filter);
                    values = shadow.frame_values(
                        e.sun_vis,
                        &scene.view,
                        eye[2] > e.sea_plane(),
                        &self.core_mods.shadow_values(),
                    );
                    shadow_map = Some(shadow.map_view.clone());
                    self.shadow_in_frame = true;
                    let length = self.tunables.get(tunables::SHADOW_CASTER_REACH).max(0.0);
                    shadow_sweep = light_vec.map(|v| v * length);
                    self.temporal_frame = self.temporal_frame_of(scene, light_vec, filter.receiver_plane, &values);
                }
                (_, None, _) => Self::note_shadow_skipped("no environment record"),
                _ => Self::note_shadow_skipped("the sun has no direction"),
            }
        }
        // The receivers of the draws of the game read the history of the frame before when it
        // serves this frame; else its rows stay 0 and the texture white, as without it.
        let receivers = self.temporal_frame.as_ref().and_then(|frame| frame.receivers.as_ref());
        if let Some(receivers) = receivers {
            receivers.values.write_rows(&mut values);
        }
        let history_texture = receivers.map(|receivers| receivers.history.clone());
        self.choose_light();
        self.start_point_light_shadows(scene);
        values[frame_slots::POINT_LIGHT_SHADOWS] = self.point_light_shadow_filter();
        values[frame_slots::POINT_LIGHT_SHADOW_STRENGTH] = [
            self.tunables.get(tunables::POINT_LIGHT_SHADOW_STRENGTH),
            self.tunables.get(tunables::POINT_LIGHT_SHADOW_NEAR),
            self.tunables.get(tunables::LAMP_SHADES),
            self.tunables.get(tunables::LAMP_SHADE_SOFT),
        ];
        values[frame_slots::POINT_LIGHT_SHADOW_EDGE] = [
            self.tunables.get(tunables::POINT_LIGHT_SHADOW_LIGHT_SIZE),
            self.tunables.get(tunables::POINT_LIGHT_SHADOW_WIDEST).to_radians().tan(),
            self.tunables.get(tunables::POINT_LIGHT_SHADOW_SEARCH).round(),
            0.0,
        ];
        let lamps_cast = self.point_light_shadows.is_some();
        values[frame_slots::WATER_LIGHT][0] = self.tunables.get(tunables::WATER_LIGHT_COLOUR);
        values[frame_slots::PARTICLE_TIME][0] = game_time(self.environment, self.started);
        // The answers of the frame, after its objects are made; the parameters are made from them.
        self.answers = FrameAnswers::World(WorldAnswers {
            chain,
            sea_caustics: self.sea_caustics_skip(),
        });
        self.plan = self.make_plan(scene);
        let sky = self.sky(scene);
        FrameParameters {
            fog_range: distant.then(|| {
                self.environment
                    .map_or(self.settings_fog, |e| (e.fog_near_start, e.fog_near_end))
            }),
            shade: self.shade.is_some() || self.shadow_in_frame || self.under_water(),
            sky,
            clouds: sky.is_some() && self.core_mods.uses(ModFile::Sky),
            particles: self.core_mods.uses(ModFile::Particles),
            soft_particles: self.tunables.get(tunables::SOFT_PARTICLES),
            weather_glows: self.weather_glows,
            before_blends,
            blend: distant,
            hide_sun_glare: no_glare,
            values,
            texture: history_texture,
            shadow_map,
            point_light_shadows: self.point_light_shadows.as_ref().map(|lamps| lamps.map_view.clone()),
            // A global mode tones the picture at the end of each frame, with the chain or without.
            // The shadow's history makes its resolve there.
            post: post
                || self.menu_keeping
                || self.picture_without_ui_wanted()
                || self.end_tone().is_some()
                || self.temporal_frame.is_some(),
            water_plane: water.then(|| nirender_wgpu::WaterPlane {
                // The surface of the water (`Environment::mirror_level`): what blends on its far
                // side goes into the picture before the water, so the water shows it, and what
                // blends on the side of the camera goes over the water.
                split: (!in_volume).then(|| {
                    let level = self.environment.map_or(-1.0, |e| e.surface_level()) as f64;
                    if self.under_water() {
                        [0.0, 0.0, -1.0, level]
                    } else {
                        [0.0, 0.0, 1.0, -level]
                    }
                }),
            }),
            hold: self.volumes_ready || (self.water_on && self.water_enabled && self.water.is_none()),
            lights: (self.volume_point_lights && near_volumes && self.volumes_ready)
                || self.post.as_ref().is_some_and(Post::reads_lights),
            normals,
            clustered_lights: self.clustered_lights,
            world_lights: self.world_lights,
            // Where the plugin follows what is out of the view for the shadow map.
            shadow_reach: if self.shadow_in_frame {
                shadow::MOVE_REACH.max(self.actor_distance)
            } else if lamps_cast {
                shadow::MOVE_REACH
            } else {
                0.0
            },
            shadow_sweep,
            actor_shadow_distance: actor_shadow_distance(
                self.shadow_in_frame || lamps_cast,
                self.shadow_casters,
                self.actor_distance,
            ),
            full_tier_max: Some(self.full_tier_max),
            debug_view: self.debug_view.frame_id(self.shadow_in_frame),
            debug_lines: self.debug_view.lines,
        }
    }

    /// The shadow hooks of the session now. The marker of the world shader goes up only around the
    /// first build of a text ([`Extension::world_shader_building`]).
    fn draw_shader(&self) -> Option<String> {
        let hooks = self.core_mods.world_hooks();
        Some(draw_shader_text(&hooks.draw, hooks.particles.as_deref()))
    }

    /// Packs the lights of a world draw for the light of a pixel. A point light stays as the
    /// game gives it, with the fade of MGE XE ([`GAME_LIGHTS_BIT`] of `counts.w`). With
    /// `per_pixel_original_lights`, as `buildPplDrawData` and `decodeMorrowindPointLight` of
    /// MGE XE do (`ffeshader.cpp`): the shader of Direct3D 9 drops the linear number of the
    /// falloff, so each of the four forms of the three numbers has its own sum, and one
    /// constant is for all lights of the draw, from the last light that has one.
    /// All lights of the draw: the game gives at most 7 for each node, or 48 when
    /// `expanded_light_limit` is on and MWSE takes the request (`mged3d8device.cpp`, the
    /// light limit after the game loads).
    /// A particle system with the light of the original engine
    /// ([`DistantLand::takes_engine_light`]) keeps its lights and its ambient light as the game
    /// gives them. The vertex stage lights it, and it takes none of the world's lights.
    fn shade(&mut self, draw: &mut DrawData, lights: &mut [LightData], facts: &DrawFacts) -> DrawLights {
        draw.counts[3] |= self.shade_flags(facts);
        if let Some((direction, light)) = self.shadow_sun(facts) {
            draw.extension[5] = direction;
            draw.extension[7] = light;
        }
        let Some(p) = self.shade else {
            return DrawLights::WithWorld;
        };
        // The fog of this shading is on the distance from the camera.
        draw.fog[3] = 1.0;
        if self.takes_engine_light(facts) {
            return DrawLights::OwnOnly;
        }
        // The z axis of the camera in the space of the lights: MGE XE moves one form of
        // light 25 units along it.
        let camera_z = [draw.view[2], draw.view[6], draw.view[10]];
        // A draw of the sky has a fixed ambient light and no sun. The plugin names the sky by
        // its class: CLASS_SKY_FIRST to CLASS_SKY_LAST. The colour of the ambient is no test: a
        // cell can have a white ambient light.
        let sky = sky_class(facts.class);
        p.shade_lights(lights, camera_z, sky);
        if sky {
            draw.scene_ambient = [1.25, 1.25, 1.25, 1.0];
        }
        DrawLights::WithWorld
    }

    fn shade_table(
        &mut self,
        view: &[f32; 16],
        lights: &mut [LightData],
        kinds: &[DrawFacts; 8],
        world: &nirender_wgpu::WorldLightSlots,
    ) -> TableShade {
        // The table's draws are of the world (CLASS_OBJECT), never of the sky.
        let mut table = TableShade {
            flags: kinds.map(|facts| self.shade_flags(&facts)),
            ..TableShade::default()
        };
        // The opaque kind with a depth write.
        if let Some((direction, light)) = self.shadow_sun(&kinds[1]) {
            table.extension5 = direction;
            table.extension7 = light;
        }
        if let Some(p) = self.shade {
            p.shade_lights(lights, [view[2], view[6], view[10]], false);
            table.radial_fog = true;
            // A point light has no direction: the shader finds the cube of its shadow there.
            for light in lights.iter_mut().filter(|light| light.position[3] == 1.0) {
                light.direction[0] = 0.0;
            }
            let set = |name| self.tunables.get(name) > 0.0;
            // One switch for all that stands in the light: without the shadows no lampshade.
            let shades = self.point_light_shadows.is_some() && set(tunables::LAMP_SHADES);
            point_light_shadows::put_shades(lights, world, shades, set(tunables::LAMP_SHADES_BELOW));
            let inputs = self.point_light_shadow_inputs();
            if let Some(lamps) = self.point_light_shadows.as_mut() {
                lamps.choose(self.frames_seen as u32, self.lamp_step, self.lamp_eye, lights, world, &inputs);
            }
        }
        table
    }

    fn sky_shader(&self) -> Option<String> {
        Some(sky_shader_text(self.core_mods.world_hooks().sky.as_deref()))
    }

    /// The list of W317: the text without each unit of the world shader alone, then without all
    /// of them. None when the list is done.
    fn shader_fallback(&mut self, attempt: u32, error: &str) -> Option<ShaderText> {
        if attempt == 1 {
            self.world_error = error.to_string();
            let units = self.core_mods.world_files();
            self.world_trials = units.iter().map(|unit| vec![*unit]).collect();
            if units.len() > 1 {
                self.world_trials.push(units);
            }
        }
        let dropped = self.world_trials.get(attempt as usize - 1)?;
        let label = dropped.iter().map(|unit| unit.label()).collect::<Vec<_>>().join(" and ");
        Some(world_shader_text(
            &self.core_mods.world_hooks_without(dropped),
            &format!("without {label}"),
            tones_at_end(self.tone_curve),
        ))
    }

    /// The marker of the world shader goes up around the first build of the text of `attempt`,
    /// for the units in it: the build that a fault of the driver can end.
    fn world_shader_building(&mut self, attempt: u32) {
        let dropped = match attempt {
            0 => &[][..],
            n => self.world_trials.get(n as usize - 1).map_or(&[][..], Vec::as_slice),
        };
        let units: Vec<_> = self
            .core_mods
            .world_files()
            .into_iter()
            .filter(|unit| !dropped.contains(unit))
            .collect();
        self.core_mods.mark_world(&units);
    }

    /// The world shader's text without every unit of the world: the probe of a fault (W317).
    /// None when no unit is in the world shader.
    fn built_in_text(&mut self) -> Option<ShaderText> {
        let units = self.core_mods.world_files();
        if units.is_empty() {
            return None;
        }
        Some(world_shader_text(
            &self.core_mods.world_hooks_without(&units),
            "built in",
            tones_at_end(self.tone_curve),
        ))
    }

    /// The fault is no core mod's: no unit is dropped, and the marker of the world goes.
    fn world_shader_kept(&mut self, error: &str) {
        self.core_mods.world_held(&[], error);
    }

    /// The shadow map's pass, when the table casts into it.
    fn table_cast_state(&self, device: &wgpu::Device) -> Option<nirender_wgpu::TableCastState> {
        let casts = self.enabled && self.shadows_enabled && table_cast_classes(self.shadow_casters) != 0;
        casts.then(|| nirender_wgpu::TableCastState {
            depth_format: shadow::MAP_FORMAT,
            depth_bias: shadow::CASTER_BIAS,
            unclipped_depth: shadow::unclipped_depth(device),
        })
    }

    /// The text of `attempt` holds: the units its entry of the list dropped leave the session
    /// (the homes not yet built take the built-ins), and the marker of the world goes.
    fn world_shader_held(&mut self, attempt: u32) {
        let dropped = match attempt {
            0 => &[][..],
            n => self.world_trials.get(n as usize - 1).map_or(&[][..], Vec::as_slice),
        };
        self.core_mods.world_held(dropped, &self.world_error);
    }

    /// A home dropped a unit of the world shader since the last frame, or the tone mode changed:
    /// the world takes the hooks of the session and the tone mode now ([`Extension::world_shader_building`] puts up its marker).
    fn world_shader_changed(&mut self) -> Option<ShaderText> {
        let tone = self.take_tone_mode();
        if !self.core_mods.take_world_changed() && !tone {
            return None;
        }
        Some(world_shader_text(
            &self.core_mods.world_hooks(),
            "of the core mods now",
            tones_at_end(self.tone_curve),
        ))
    }

    /// What the host still makes, before `after_frame` and `messages` of the same frame: the line of
    /// ARRIVED names it.
    fn host_readiness(&mut self, ready: &HostReadiness) {
        self.readiness = *ready;
    }

    /// The events of the distant land for MGE XE (`distantLandReady` of its Lua), at the end
    /// of a frame: [`LOADED`] one time when the data of the session is loaded; [`ARRIVED`] after a
    /// game load or a jump when the statics near the camera are there ([`arrival`]). A wait needs two world frames: the
    /// first one asks for the statics of the new place.
    fn messages(&mut self) -> Vec<(u32, Vec<u8>)> {
        let statics_loaded = self.statics.as_ref().is_none_or(|statics| statics.load_ended());
        let say = |reason: u32, serial: u32| {
            (
                MESSAGE_DISTANT_LAND,
                [1u32, reason, serial]
                    .iter()
                    .flat_map(|w| w.to_le_bytes())
                    .collect::<Vec<u8>>(),
            )
        };
        if self.loaded_due(self.gpu.is_some(), statics_loaded) {
            self.loaded_said = true;
            println!("distant land: ready (loaded)");
            self.messages_out.push(say(LOADED, 0));
        }
        // The facts of the wait at the end of this frame (W640 part 3: the host's readiness too).
        let facts = self.arrival.map(|(_, frames)| arrival::Facts {
            loaded: self.loading.is_none() && statics_loaded,
            frames,
            settled: self.statics.as_ref().is_none_or(|statics| statics.settled()),
            ready: self.readiness,
        });
        if let (Some((since, frames)), Some(facts)) = (self.arrival, facts) {
            let now = Instant::now();
            self.arrival_times.note(now, &facts);
            if !facts.loaded {
                // The wait counts from the end of the load of the data.
                self.arrival = Some((now, frames));
            } else if let decision @ (arrival::Decision::Arrived | arrival::Decision::AtTheLimit) =
                arrival::decide(&facts, since.elapsed(), ARRIVAL_TIMEOUT)
            {
                self.arrival = None;
                println!(
                    "{}",
                    self.arrival_times.line(since, now, self.arrival_serial, decision, &facts)
                );
                if let Some(wait) = self.statics.as_mut().and_then(|statics| statics.take_wait()) {
                    println!("distant land: the wait: {wait}");
                }
                self.messages_out.push(say(ARRIVED, std::mem::take(&mut self.arrival_serial)));
            }
        }
        std::mem::take(&mut self.messages_out)
    }

    /// In a frame with no world (the loading screen of a wait), the statics stream for the
    /// place of the wait; each frame counts for the wait. In a frame with no wait (the main
    /// menu before the first game load), only the work that needs no place: the end of the
    /// start check, which starts the statics and the distant lights, the terrain's GPU objects,
    /// and those of the statics, after [`DistantLand::poll_lights`] gave them their view layout.
    /// Each of them does its work one time. The statics ask for no subset before a wait or a
    /// frame gives them their world space (W648 (b)).
    fn after_frame(&mut self, scene: &SceneView) {
        // The host calls this in every frame, also under a menu and in the loading bar, where
        // `before_world` returns before its own test of a lost device.
        if std::mem::take(&mut self.lose_device_now) {
            println!(
                "gpu: the device is destroyed at the end of frame {} for the test of a lost device (now)",
                scene.frame
            );
            nirender_wgpu::gpu::test_loss(scene.device);
        }
        if let Some(seconds) = self.test_stall.take() {
            println!(
                "test: the end of frame {} sleeps {seconds} s for the test of a stall",
                scene.frame
            );
            std::thread::sleep(std::time::Duration::from_secs(u64::from(seconds)));
        }
        if std::mem::take(&mut self.test_panic) {
            panic!("test: a panic at the end of frame {} for the test of a crash", scene.frame);
        }
        self.make_early(scene);
        let Some((world, eye)) = self.prefetch.clone() else {
            self.finish_generation();
            self.finish_load(scene);
            // The statics' GPU objects come in the main menu too, so that the first load of a
            // session does not wait for them.
            if !self.synchronous && self.statics.as_ref().is_some_and(|statics| statics.loading()) {
                self.poll_lights(scene);
                if let Some(statics) = self.statics.as_mut() {
                    statics.finish_load(scene);
                }
            }
            return;
        };
        // At the first load of a session the data comes in a frame with no world: the loads
        // are finished here, as in `frame`.
        self.finish_generation();
        self.poll_lights(scene);
        self.finish_load(scene);
        self.apply_settings();
        if let Some(statics) = self.statics.as_mut() {
            statics.prefetch(scene, &world, eye);
        }
        if let Some((_, frames)) = self.arrival.as_mut() {
            *frames += 1;
        }
    }

    fn pictures(&mut self) -> Vec<PictureRequest> {
        std::mem::take(&mut self.pictures)
    }

    fn frame_changed(&mut self) -> Option<&'static str> {
        // Each frame takes the change of the statics, so that it does not stay for the next.
        let statics = self.statics.as_mut().and_then(|statics| statics.take_change());
        let change = frame_change(self.changed.take(), self.loading.is_some(), statics);
        // A tune's set of the parts left out comes in force here, between two frames: each view of the next frame
        // draws with it. That frame is a changed one: a part that comes back can make its pipeline.
        if let Some(set) = self.live_parts.end_frame() {
            SKIP_NOW.store(set, std::sync::atomic::Ordering::Relaxed);
            self.changed = Some(live_parts::CHANGE);
        }
        // The tile of a record comes in the frame of the record.
        self.map_tile_cell = None;
        // The Lua shapes of this frame only go, and those whose seconds have passed.
        self.lua_shapes.end_frame(game_time(self.environment, self.started));
        change
    }

    fn take_map_tile(&mut self) -> Option<[i32; 2]> {
        self.map_tile_cell.take()
    }

    fn draw_map_tile(
        &mut self,
        scene: &SceneView,
        cell: [i32; 2],
        size: (u32, u32),
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<wgpu::TextureView> {
        match self.draw_tile(scene, cell, size, encoder) {
            Ok((picture, draws)) => {
                if self.map_tiles_drawn == 0 {
                    println!("map tile: the cell {cell:?} drawn from the distant land with {draws} draws (said once)");
                }
                self.map_tiles_drawn += 1;
                self.map_tile_draws += draws;
                Some(picture)
            }
            Err(reason) => {
                if !self.map_tile_refusals.contains(&reason) {
                    self.map_tile_refusals.push(reason);
                    println!("map tile: the cell {cell:?} is not drawn: {reason} (said once for this reason)");
                }
                None
            }
        }
    }

    fn data(&mut self, id: u32, bytes: &[u8]) {
        if let Some(name) = changing_record_name(id) {
            self.changed.get_or_insert(name);
        }
        if id == HELLO_ID {
            match hello_check(bytes) {
                Ok(build) => {
                    println!("d3d8.dll {build}, extension format {EXTENSION_FORMAT}");
                    self.hello = Some(build);
                }
                Err(message) => stop_mismatch(&message, self.synchronous),
            }
            return;
        }
        // A record shorter than its id needs is refused: not read, counted, the first of
        // each id in the log. The readers below keep their own checks as a second line.
        if let Some(needed) = extension_needed(id, bytes)
            && bytes.len() < needed
        {
            self.extension_refused += 1;
            if first_time(&mut self.refused_ids, id) {
                println!(
                    "extension record {id} ({}): {} bytes, {needed} needed: refused (the first such record of this id; the count is in the end report)",
                    extension_name(id),
                    bytes.len()
                );
            }
            return;
        }
        if id == DEBUG_SHAPES_ID {
            self.lua_shapes.take_record(bytes, game_time(self.environment, self.started));
            return;
        }
        if id == WATER_LOOKS_ID {
            if let Some(table) = water::Look::read_table(bytes) {
                self.water_looks = table;
            }
            return;
        }
        if id == WATER_MASKS_ID {
            if let Some(corners) = water::read_masks(bytes) {
                self.water_masks = Some(corners);
            }
            return;
        }
        if id == RELOAD_ID {
            if let Some(count) = reload_count(bytes) {
                self.reload_asked(count);
            }
            return;
        }
        if id == MAP_TILE_ID {
            self.map_tile_cell = read_map_tile(bytes).map(|(cell, sea)| {
                self.map_tile_sea = sea;
                cell
            });
            return;
        }
        if id == LAYER_ID {
            // The layer before it can be the one of another save, so it does not stay.
            let new = layer::Layer::read(bytes).unwrap_or_else(|problem| {
                println!("extension record {id} (layer of the save): {problem}: the layer is empty");
                layer::Layer::default()
            });
            // A capture file and the stream start with the kept record again.
            if self.layer != new {
                println!("{}", new.describe());
                self.layer = new;
                if let Some(statics) = self.statics.as_mut() {
                    statics.set_layer(&self.layer);
                }
                if let Some(lights) = self.lights.as_mut() {
                    lights.set_layer(&self.layer);
                }
            }
            return;
        }
        if id == SWITCHES_ID {
            let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
            if let (Some(1), Some(count)) = (word(0), word(4))
                && let Some(states) = bytes.get(8..8 + count as usize)
                && self.switch_states != states
            {
                self.switch_states = states.to_vec();
                if let Some(statics) = self.statics.as_mut() {
                    statics.set_switches(states);
                }
            }
            return;
        }
        if id == WEATHER_ID {
            if let Some(weather) = Weather::read(bytes) {
                self.weather = Some(weather);
            }
            return;
        }
        if id == VIS_GROUPS_ID {
            let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
            if let (Some(1), Some(count)) = (word(0), word(4)) {
                if let Some(shown) = bytes.get(8..8 + count as usize) {
                    self.vis_groups = shown.to_vec();
                    if let Some(statics) = self.statics.as_mut() {
                        statics.set_groups(shown);
                    }
                }
            }
            return;
        }
        if id == LIGHT_SETTINGS_ID {
            match lamp_values::LightSettings::read(bytes) {
                // A capture file and the stream start with the kept record again: the same
                // values are in the log once.
                Some(settings) => {
                    if self.light_settings != Some(settings) {
                        println!("{}", settings.describe());
                        self.light_settings = Some(settings);
                    }
                }
                None => println!(
                    "extension record {id} (light settings): {} bytes, not the 48 bytes of version 1: not read",
                    bytes.len()
                ),
            }
            return;
        }
        if id == LIGHT_RECORDS_ID {
            let start = std::time::Instant::now();
            match lamp_values::LightRecords::read(bytes) {
                // A capture file and the stream start with the kept record again: the same
                // records are in the log once.
                Some(records) => {
                    if self.light_records.as_deref() != Some(&records) {
                        println!("{}", records.describe(bytes.len(), start.elapsed()));
                        self.light_records = Some(Arc::new(records));
                        // The lamps take the new values.
                        self.lamp_rebuilds.inputs_changed();
                    }
                }
                None => println!(
                    "extension record {id} (light records): {} bytes, not a whole record of version 1: not read",
                    bytes.len()
                ),
            }
            return;
        }
        if id == TUNE_ID {
            match core::str::from_utf8(bytes).map(str::trim) {
                Ok("gpu lose device") => {
                    self.lose_device = true;
                    return;
                }
                Ok("gpu lose device now") => {
                    self.lose_device_now = true;
                    return;
                }
                Ok("test panic") => {
                    self.test_panic = true;
                    return;
                }
                Ok(text) if text.starts_with("test stall") => {
                    match test_stall_seconds(text) {
                        Some(seconds) => self.test_stall = Some(seconds),
                        None => println!("tune: {text}: not test stall <seconds>, 1 to 60"),
                    }
                    return;
                }
                _ => {}
            }
            // `lights world` or `lights engine`: the lights of a lit draw of the world, for an
            // A/B inside one run (`FrameParameters::world_lights`).
            if let Some(mode) = core::str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.trim().strip_prefix("lights "))
            {
                match mode.trim() {
                    "world" => self.world_lights = true,
                    "engine" => self.world_lights = false,
                    other => println!("tune: lights {other}: not world or engine"),
                }
                println!("tune: lights {}", if self.world_lights { "world" } else { "engine" });
                return;
            }
            // `far blends on` or `far blends off`: the blends of the game past its far plane, for
            // an A/B inside one run (W886, `nirender_wgpu::depth::set_far_blends`; on at the start).
            if let Some(mode) = core::str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.trim().strip_prefix("far blends "))
            {
                let on = nirender_wgpu::depth::set_far_blends(mode.trim() == "on");
                println!("tune: far blends {}", if on { "on" } else { "off" });
                return;
            }
            // `debug view <name> [term]`, `debug view off`, `debug lines <name> on|off`: the
            // debug view of the frame (`debug_view.rs`).
            if let Some(text) = core::str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.trim().strip_prefix("debug "))
            {
                println!("{}", self.debug_view.tune(text.trim()));
                return;
            }
            // `statics report <label>`: the work of the distant statics since the last report, and
            // the table's casts since then (W437 8.1: the casts and the slots left out at a spot).
            if let Some(label) = core::str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.trim().strip_prefix("statics report"))
            {
                if let Some(statics) = self.statics.as_mut() {
                    statics.report(label.trim());
                }
                println!("statics report {}: {}", label.trim(), self.table_casts.report_line());
                return;
            }
            // `skip ...`: the parts left out for a test, from the end of this frame (live_parts.rs).
            let text = core::str::from_utf8(bytes).unwrap_or_default();
            if let Some(line) = self.live_parts.command(text) {
                println!("tune: {line}");
                return;
            }
            // A command for a parameter, as a text. It changes a value of this run only.
            if let Some(line) = core::str::from_utf8(bytes).ok().and_then(|text| self.tunables.command(text)) {
                println!("tune: {line}");
            }
            return;
        }
        // Version 4 (a capture from before the name of the cell) is the same without the
        // name: the bytes that are not there stay zero.
        if id == PICTURE_ID {
            let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
            if let (Some(1), Some(with_ui), Some(path)) = (word(0), word(4), bytes.get(8..)) {
                let path =
                    String::from_utf8_lossy(&path[..path.iter().position(|c| *c == 0).unwrap_or(path.len())]).into_owned();
                // A replay of a capture writes no file of a mod, and a file that is there
                // stays, as MGE XE on Direct3D 9 has it.
                if self.synchronous {
                    println!("picture: {path} is not written in a replay");
                } else if Path::new(&path).exists() {
                    println!("picture: {path} is there already; not written");
                } else {
                    self.pictures.push(PictureRequest {
                        path,
                        with_ui: with_ui != 0,
                    });
                }
            }
            return;
        }
        if id == PREFETCH_ID {
            let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
            if let (Some(1), Some(serial), Some(x), Some(y), Some(z)) = (word(0), word(4), word(8), word(12), word(16)) {
                let name = bytes.get(20..).map(statics::unpadded).unwrap_or(&[]).to_vec();
                let eye = [f32::from_bits(x), f32::from_bits(y), f32::from_bits(z)];
                println!(
                    "distant land: wait {serial} for the place ({:.0}, {:.0}, {:.0}) in '{}'",
                    eye[0],
                    eye[1],
                    eye[2],
                    String::from_utf8_lossy(&name)
                );
                self.prefetch = Some((name, eye));
                self.start_arrival(serial);
            }
            return;
        }
        if id == STATUS_ID {
            let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
            if let (Some(1), Some(warning), Some(ms), Some(text)) = (word(0), word(4), word(8), bytes.get(12..)) {
                let text =
                    String::from_utf8_lossy(&text[..text.iter().position(|c| *c == 0).unwrap_or(text.len())]).into_owned();
                let now = Instant::now();
                // A key that the player holds can give a new text in each frame (the camera
                // macros): the log gets 4 texts in a second at most. A text shown again
                // (`showLastMessage`) is not logged again.
                let again = self.status.as_ref().is_some_and(|(last, _, _)| *last == text);
                if !again
                    && self
                        .status_logged
                        .is_none_or(|logged| now - logged >= Duration::from_millis(250))
                {
                    println!("status: {text}");
                    self.status_logged = Some(now);
                }
                self.status = Some((text, warning != 0, now + Duration::from_millis(ms.into())));
            }
            return;
        }
        if id == SETTINGS_ID {
            if let Some(settings) = Settings::read(bytes) {
                self.settings = Some(settings);
            }
            return;
        }
        if id == SHADER_STATE_ID {
            if let Some(state) = post::ShaderState::read(bytes) {
                // New values of the variables of a known shader are no change of what this
                // extension draws for the count of the GPU objects.
                if !self.shader_states.iter().any(|known| known.same_but_values(&state)) {
                    self.changed.get_or_insert("extension record shader state");
                }
                if !self.shader_states_new.contains(&state.name) {
                    self.shader_states_new.push(state.name.clone());
                }
                self.shader_states.retain(|known| known.name != state.name);
                self.shader_states.push(state);
            }
            return;
        }
        if id == ENVIRONMENT_ID
            && let Some(environment) = Environment::read(bytes)
        {
            // A game was loaded (flag 256, in one record only): the wait for the statics
            // starts. The record can come in a loading screen, which has no world frame.
            if environment.flags & environment_flag::GAME_LOADED != 0 && self.prefetch.is_none() {
                self.start_arrival(0);
            }
            self.environment = Some(environment);
        } else if id == ENVIRONMENT_ID && !self.environment_version_logged {
            // A record of another version: the frame keeps the last environment of this
            // version, or none. The first such record is in the log.
            self.environment_version_logged = true;
            let seen = bytes
                .get(..4)
                .map_or(0, |word| u32::from_le_bytes([word[0], word[1], word[2], word[3]]));
            println!(
                "environment record of version {seen} refused: this build reads version {}; d3d8.dll or the capture is of another build",
                Environment::VERSION
            );
        }
        if id != ENVIRONMENT_ID && first_time(&mut self.unknown_ids, id) {
            println!("extension id {id}: no reader in this build; d3d8.dll is another build");
        }
    }

    fn before_world(&mut self, scene: &SceneView, pass: &mut wgpu::RenderPass<'static>, replay: &mut dyn Replay) -> bool {
        self.plan = self.make_plan(scene);
        if self.answers == FrameAnswers::UnderMenu {
            Self::note_world_skipped(self.shadow_in_frame, part::UNDER_MENU, true);
            return false;
        }
        let inputs = self.point_light_shadow_inputs();
        if let Some(lamps) = self.point_light_shadows.as_mut() {
            lamps.draw(scene, replay, self.frames_seen as u32, &inputs);
        }
        self.near_fog = None;
        self.write_game_view(scene);
        if std::mem::take(&mut self.lose_device) {
            println!("gpu: the device is destroyed for the test of a lost device");
            nirender_wgpu::gpu::test_loss(scene.device);
        }
        if let Some(reason) = self.plan.world {
            Self::note_world_skipped(self.shadow_in_frame, reason, false);
            self.fill_flat_reflection(scene);
            return false;
        }
        self.poll_lights(scene);
        // The terrain that the frame's facts have: one that came after them waits for the next frame.
        let Some(gpu) = self.gpu.as_ref().filter(|_| self.facts.terrain) else {
            Self::note_world_skipped(self.shadow_in_frame, "no terrain on the GPU", false);
            self.fill_flat_reflection(scene);
            return false;
        };

        let projection = self.land_projection(scene);
        let eye = scene.eye.map(|v| v as f32);
        let main_view = self.frame_view(scene, &projection);
        // The fog: from the game with this frame, or the linear fog of the settings.
        let (view_range, near_fog) = match self.environment {
            Some(e) => (e.near_view_range, (e.fog_near_start, e.fog_near_end)),
            None => (0.0, self.settings_fog),
        };
        // The eye with the view range of the game, as the statics and the glows take it.
        let eye_range = [eye[0], eye[1], eye[2], view_range];
        gpu.write_uniforms(scene, view_range, self.land_blend);
        // The darkness of the frame, one time for the lamps' light and the points of light; the
        // colour of the smoke from the same light.
        self.darkness = self.frame_darkness(&main_view);
        self.smoke_ash = {
            let [r, g, b, _] = main_view.sun_color;
            let [ar, ag, ab, _] = main_view.ambient;
            distant_lights::smoke_ash([r, g, b], self.environment.map_or(1.0, |e| e.sun_vis), [ar, ag, ab])
        };
        let lamp_strength = self.lamp_strength();
        if (lamp_strength - self.lamp_strength_logged).abs() > 0.01 {
            self.lamp_strength_logged = lamp_strength;
            let sun_vis = self.environment.map_or(1.0, |e| e.sun_vis);
            let [r, g, b, _] = main_view.sun_color;
            let [ar, ag, ab, _] = main_view.ambient;
            println!(
                "distant lamps: the strength {lamp_strength:.3} (lit {}): the brightness {:.3} of the sun [{r:.3}, {g:.3}, {b:.3}] \
                 x {sun_vis:.3} and the ambient [{ar:.3}, {ag:.3}, {ab:.3}]; the points {:.3}",
                self.lit_block.is_some(),
                self.darkness.luminance,
                self.darkness.points
            );
        }
        let haze = lamp_grid::HazeFrame {
            k: self.tunables.get(tunables::LAMP_HAZE),
            draw_distance: self.draw_distance,
            water_plane: self.environment.map_or(f32::MIN, |e| e.sea_plane()),
        };
        let motion = lamp_grid::MotionFrame {
            time: game_time(self.environment, self.started),
            depth: self.tunables.get(tunables::LAMP_FLICKER),
        };
        let Some(lamps) = self.light_binding.as_mut() else {
            Self::note_world_skipped(self.shadow_in_frame, part::NOT_MADE, true);
            return false;
        };
        lamps.set_frame(scene.queue, lamp_strength, haze, motion);
        if let Some(line) = self.haze_route.line(&haze) {
            println!("{line}");
        }
        if let Some(line) = self.flicker_route.line(motion.depth) {
            println!("{line}");
        }
        let Some(views) = self.view_binding.as_ref() else {
            Self::note_world_skipped(self.shadow_in_frame, part::NOT_MADE, true);
            return false;
        };
        let Some(main_group) = views.group(view::MAIN) else {
            Self::note_world_skipped(self.shadow_in_frame, part::NOT_MADE, true);
            return false;
        };
        views.write(scene.queue, view::MAIN, &main_view);

        let planes = nirender_wgpu::view_planes(&scene.view, &projection);
        // The terrain is for an exterior; an interior cell has the statics of its own world
        // space over the clear colour.
        let drawn = gpu.draw_land(scene, pass, main_group, &planes, self.plan.terrain);
        self.meshes_drawn += drawn;
        self.near_fog = Some(near_fog);

        // The places of the distant statics for the sets of this frame (the main view, the
        // layers of the shadow map, the mirror), chosen on the GPU in one command buffer before
        // the passes that draw them.
        let water_frame = self.water_frame(scene);
        let fog_end = self.fog_end();
        if let Some(statics) = self.statics.as_mut() {
            let eye = [eye[0], eye[1], eye[2], 0.0];
            let mut sets = vec![statics::CullSet {
                set: 0,
                planes,
                eye: eye_range,
                fog_end,
            }];
            // The shadow sets: the distant statics cast with the game's objects.
            let statics_cast = self.shadow_in_frame && self.shadow_casters & SHADOW_CASTS_OBJECTS != 0;
            if let Some(shadow) = self.shadow.as_ref().filter(|_| statics_cast) {
                let toward_sun = shadow::cull_reach(shadow.unclipped, self.tunables.get(tunables::SHADOW_CASTER_REACH));
                for (cascade, viewproj) in shadow.viewproj.iter().enumerate().filter(|(cascade, _)| shadow.due[*cascade]) {
                    sets.push(statics::CullSet {
                        set: statics::SHADOW_SETS[cascade],
                        planes: nirender_wgpu::matrix::toward_light(nirender_wgpu::matrix::planes(viewproj), toward_sun),
                        eye,
                        fog_end: 1.0e9,
                    });
                }
            }
            // The mirror's set, only for a picture that draws the mirror with its statics.
            if let (Reflection::Mirror, true, Ok(frame)) = (self.plan.reflection, self.reflect_statics, water_frame.as_ref())
            {
                let mirrored_view = multiply(&Water::mirror(frame.mirror_level), &scene.view);
                let projection = Water::far_projection(scene, frame.draw_distance);
                sets.push(statics::CullSet {
                    set: 1,
                    planes: Water::reflection_planes(&mirrored_view, &projection),
                    eye,
                    fog_end: fog_end.min(self.near_static_end),
                });
            }
            statics.set_waiting(self.arrival.is_some());
            statics.set_far_level(self.tunables.get(tunables::SHADOW_FAR_LEVEL).round().max(0.0) as u32);
            // The game's own shapes cast in the loaded cells: the shadow sets skip the distant
            // statics there.
            let loaded = self.environment.map_or([0.0; 4], |e| e.loaded_cells());
            statics.set_loaded_cells(statics::LoadedCells::new(loaded));
            pass_report::note_result(part::STATICS_CULL, statics.prepare(scene, &sets));
        } else {
            pass_report::note_skipped(part::STATICS_CULL, "no distant statics");
        }
        // The points of light of the distant lamps in the dark, and the smoke of the distant fires
        // at day and at night, from the game's blend on: those in the blend draw after it
        // (`world_end`).
        for kind in Kind::ALL {
            let parts = sprite_parts(kind);
            if let Some(reason) = self.sprite_skip(kind) {
                for name in [parts.cull, parts.draw, parts.blend] {
                    pass_report::note_skipped(name, reason);
                }
            } else {
                let chosen = self.choose_sprites(kind, scene, eye_range, planes, &projection, 0);
                pass_report::note_result(parts.cull, chosen);
                self.sprites_chosen[kind as usize] = true;
            }
        }

        // The shadow map: the land and the statics from the sun, in passes of their own
        // that go to the GPU before the frame.
        let loaded_cells = self.environment.map_or([0.0; 4], |e| e.loaded_cells());
        if let Some(shadow) = self.shadow.as_mut().filter(|_| self.shadow_in_frame) {
            let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("shadow map"),
            });
            let at = scene.commands.stamps().begin(&mut encoder, "shadow map", StampKind::Before);
            // Each cascade that this frame draws (`shadow::Turns`): its casters into the cast
            // texture, then their depth into its layer of the map. The switches of
            // `distant_land.shadows` choose the casters.
            let terrain_casts =
                self.shadow_casters & SHADOW_CASTS_TERRAIN != 0 && self.tunables.get(tunables::SHADOW_TERRAIN) >= 0.5;
            let objects_cast = self.shadow_casters & SHADOW_CASTS_OBJECTS != 0;
            let mut table_classes = table_cast_classes(self.shadow_casters);
            if !terrain_casts {
                table_classes &= !(1 << CLASS_LANDSCAPE);
            }
            let mut casters = CastersLine::default();
            let toward_sun = shadow::cull_reach(shadow.unclipped, self.tunables.get(tunables::SHADOW_CASTER_REACH));
            let due = shadow.due;
            for cascade in (0..shadow::CASCADES).filter(|cascade| due[*cascade]) {
                let mut pass = shadow.begin(&mut encoder);
                let viewproj = shadow.viewproj[cascade];
                let layer_view = view::View {
                    view_projection: viewproj,
                    relative: view::relative_of_product(&viewproj, eye),
                    ..main_view
                };
                views.write(scene.queue, view::SHADOW[cascade], &layer_view);
                let layer_planes = nirender_wgpu::matrix::toward_light(nirender_wgpu::matrix::planes(&viewproj), toward_sun);
                // The terrain casts a shadow in an exterior, as `renderShadowLayerGeneric`
                // of the Direct3D 9 path has it.
                if !scene.interior && terrain_casts {
                    // The game's land of the loaded cells casts from the table: a mesh that
                    // reaches into them would shadow that land with its coarser surface.
                    let drawn = gpu.draw_meshes(
                        &mut pass,
                        &gpu.shadow_pipeline,
                        &[views.group(view::SHADOW[cascade])],
                        &layer_planes,
                        |mesh| reaches_into_cells(&loaded_cells, mesh.center, mesh.radius),
                    );
                    casters.terrain[cascade] += drawn as u32;
                }
                match self.statics.as_mut() {
                    Some(_) if !objects_cast => pass_report::note_skipped(part::SHADOW_STATICS, NO_OBJECT_CASTS),
                    Some(statics) => {
                        let layer_frame = statics::Frame {
                            eye: [eye[0], eye[1], eye[2], 0.0],
                            planes: layer_planes,
                            fog_end: 1.0e9,
                            time: game_time(self.environment, self.started),
                        };
                        let drawn = statics.draw(scene, &mut pass, &layer_frame, statics::SHADOW_SETS[cascade]);
                        casters.statics[cascade] = drawn.unwrap_or(0);
                        pass_report::note_result(part::SHADOW_STATICS, drawn);
                    }
                    None => pass_report::note_skipped(part::SHADOW_STATICS, NO_STATICS),
                }
                // The game's objects and characters from the helper's table (W437), into the same
                // pass. The actors cast within their distance from the camera: there the plugin
                // sends the poses of those out of the view.
                if table_classes == 0 {
                    pass_report::note_skipped(part::SHADOW_TABLE, NO_TABLE_CASTS);
                } else {
                    let cast = nirender_wgpu::TableCast {
                        view_projection: shadow.cascades.world[cascade],
                        depth_format: shadow::MAP_FORMAT,
                        depth_bias: shadow::CASTER_BIAS,
                        unclipped_depth: shadow.unclipped,
                        toward_sun,
                        classes: table_classes,
                        eye: scene.eye,
                        actor_distance: self.actor_distance,
                        cascade: cascade as u32,
                        lamp: None,
                    };
                    let count = replay.cast_table(&mut pass, &cast);
                    self.table_casts.note(cascade, &count);
                    casters.characters[cascade] = count.characters;
                    casters.objects[cascade] = count.objects;
                    pass_report::note_ran(part::SHADOW_TABLE);
                }
                drop(pass);
                shadow.store(&mut encoder, cascade);
            }
            if std::mem::take(&mut self.casters_to_report) {
                println!("{}", casters.line());
            }
            scene.commands.stamps().end(&mut encoder, at);
            scene.commands.defer(encoder.finish());
        }

        // The reflection of the picture (the plan). An interior without `reflect_interiors` has
        // one colour, as a cell without the distant land.
        let reflection = self.plan.reflection;
        match reflection {
            Reflection::Mirror => pass_report::note_skipped(part::REFLECTION_FILL, "the mirror is drawn"),
            Reflection::Fill => {
                pass_report::note_skipped(part::REFLECTION, "an interior, and reflect_interiors is off");
                pass_report::note_skipped(part::REFLECTED_SKY, "no mirror");
                pass_report::note_skipped(part::MIRROR_LAND, "no mirror");
                pass_report::note_skipped(part::MIRROR_STATICS, "no mirror");
            }
            Reflection::None(reason) => Self::note_reflection_skipped(reason),
        }
        if let (Some(water), Ok(frame), Reflection::Fill) = (self.water.as_mut(), water_frame.as_ref(), reflection) {
            water.fill_reflection(scene, frame);
        }

        // The reflection in the water: the sky, the land and the statics, mirrored, in a pass
        // of their own that goes to the GPU before the frame.
        if let (Some(water), Ok(frame), Reflection::Mirror) = (self.water.as_mut(), water_frame.as_ref(), reflection) {
            let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("water reflection"),
            });
            let at = scene.commands.stamps().begin(&mut encoder, "reflection", StampKind::Before);
            let (mut mirror_pass, mirrored_view, far_projection) = water.begin_reflection(scene, &mut encoder, frame);
            let mirror_projection = nirender_wgpu::depth::gpu_projection(&far_projection);
            let mut mirror_view = view::View {
                view_projection: multiply(&mirrored_view, &mirror_projection),
                relative: view::relative(&mirrored_view, &mirror_projection, eye),
                ..main_view
            };
            // Only the side of the water plane that the mirror shows.
            mirror_view.flags[1] = if frame.underwater { -1.0 } else { 1.0 };
            // With the dynamic waves the plane can be lower by half of the wave height:
            // the cut moves to the side that the mirror does not show.
            mirror_view.flags[2] = frame.mirror_level - mirror_view.flags[1] * 0.5 * frame.wave_height.unwrap_or(0.0);
            views.write(scene.queue, view::MIRROR, &mirror_view);
            // W641: the sky first, on the cleared depth. It writes no depth, so the land and the
            // statics below are in front of it at any radius of the dome (a sky at infinity).
            if self.reflect_sky {
                water.reflect_sky(scene, &mut mirror_pass, replay, frame);
            } else {
                pass_report::note_skipped(part::REFLECTED_SKY, "reflect_sky is off");
            }
            let mirror_planes = Water::reflection_planes(&mirrored_view, &far_projection);
            // The land is in the reflection of an exterior (`IsExterior` of the Direct3D 9
            // path) with `reflect_land`; an interior cell reflects its statics only.
            if scene.interior {
                pass_report::note_skipped(part::MIRROR_LAND, "an interior");
            } else if !self.reflect_land {
                pass_report::note_skipped(part::MIRROR_LAND, "reflect_land is off");
            } else {
                pass_report::note_ran(part::MIRROR_LAND);
                gpu.draw_meshes(
                    &mut mirror_pass,
                    gpu.mirror_pipeline_for(scene),
                    &[views.group(view::MIRROR), Some(&gpu.group)],
                    &mirror_planes,
                    |_| false,
                );
            }
            // The statics of each tier to the end of the near statics and of the fog
            // (`renderReflectedStatics`), with `reflect_near_statics`. The game draws nothing in
            // the reflection, so there is no handoff (a view range of 0, as the Direct3D 9 path
            // has it).
            let reflect_statics = self.reflect_statics;
            let statics_end = fog_end.min(self.near_static_end);
            if !reflect_statics {
                pass_report::note_skipped(part::MIRROR_STATICS, "reflect_near_statics is off");
            } else if let Some(statics) = self.statics.as_mut() {
                let mirror_frame = statics::Frame {
                    eye: [eye[0], eye[1], eye[2], 0.0],
                    planes: mirror_planes,
                    fog_end: statics_end,
                    time: game_time(self.environment, self.started),
                };
                let drawn = statics.draw(scene, &mut mirror_pass, &mirror_frame, 1);
                pass_report::note_result(part::MIRROR_STATICS, drawn);
            } else {
                pass_report::note_skipped(part::MIRROR_STATICS, NO_STATICS);
            }
            drop(mirror_pass);
            water.finish_reflection(&mut encoder);
            scene.commands.stamps().end(&mut encoder, at);
            scene.commands.defer(encoder.finish());
        }
        let far_water_wanted = self.volumes_ready && !scene.interior && !self.under_water();
        if skipped("statics") {
            pass_report::note_skipped(part::STATICS, "left out by MGE_XE_SKIP");
        } else if let Some(statics) = self.statics.as_mut() {
            let frame = statics::Frame {
                eye: eye_range,
                planes,
                fog_end,
                time: game_time(self.environment, self.started),
            };
            pass.push_debug_group("distant statics");
            let drawn = statics.draw(scene, pass, &frame, 0);
            pass.pop_debug_group();
            pass_report::note_result(part::STATICS, drawn);
            // The water among the distant statics, for `world_end`: in an exterior, above the
            // water, as `flushWaterVolumes` of the Direct3D 9 path has it. The game has the
            // cells around the player (`Environment::loaded_cells`).
            if far_water_wanted {
                let loaded = self.environment.map_or([0.0; 4], |e| e.loaded_cells());
                self.far_water = statics.far_water(eye, &planes, loaded);
            }
        } else {
            pass_report::note_skipped(part::STATICS, NO_STATICS);
        }
        if !scene.interior && !skipped("grass") {
            // The grass past the far plane of the game. The game draws its own cells over it.
            let mut frame = self.grass_frame(scene);
            if frame.end > frame.eye[3]
                && let Some(statics) = self.statics.as_mut()
            {
                frame.past = Some(frame.planes[5]);
                frame.planes = planes;
                frame.shadow = None;
                pass.push_debug_group("far grass");
                statics.draw_far_grass(scene, pass, &frame);
                pass.pop_debug_group();
            }
        }
        for kind in self.chosen_sprites() {
            // The clamp of the scene (W766) before each draw that blends.
            replay.scene_blend(pass, kind.blend(), None);
            self.draw_sprites(kind, scene, pass, main_group, 0, GlowPart::PastTheGame);
        }
        true
    }

    /// The distant land and the distant statics in a view of its own that has them in its
    /// options (D82 section 3.4f, slice 1), and the glows (slice 2). The projection is the view's own with the far plane
    /// at the draw distance; the view group, the cull set and the uniforms of the statics are
    /// the view's own, so that the main view's values in the same submit stay as they are. It
    /// does not redo the work of the frame: the cell facts, the lights, the arrivals and the
    /// residency of the statics are the main view's and come from its calls (the last frame's,
    /// when this call comes first in a frame). The residency is keyed to the main eye, so a
    /// view far from it shows the statics that are resident for that eye only.
    fn view_before_world(
        &mut self,
        scene: &SceneView,
        parts: Additions,
        pass: &mut wgpu::RenderPass<'static>,
        _replay: &mut dyn Replay,
    ) -> bool {
        let plan = self.view_plan(scene, parts);
        if plan.water_asked {
            pass_report::note_skipped(part::WATER_PLANE, "not drawn in a view of its own");
        }
        if let Some(reason) = plan.world {
            Self::note_view_skipped(parts, reason);
            return false;
        }
        if plan.orthographic {
            Self::note_view_skipped(parts, ORTHOGRAPHIC);
            return false;
        }
        let not_ready = plan
            .land
            .or_else(|| (!self.view_binding.as_ref().is_some_and(view::ViewBinding::is_ready)).then_some(part::NOT_MADE));
        let claimed = match not_ready {
            Some(reason) => Err(reason),
            None => self
                .tier_views
                .claim(scene.frame, scene.view_key.place, scene.view_key.repeat),
        };
        let k = match claimed {
            Ok(k) => k,
            Err(reason) => {
                Self::note_view_skipped(parts, reason);
                return false;
            }
        };
        self.note_place_holder(k, scene.view_key.slot);
        if let Err(reason) = self.ensure_view_groups(scene, k) {
            Self::note_view_skipped(parts, reason);
            return false;
        }
        // What this call makes for its set is made before the draws, within the size rule and an
        // out-of-memory scope: a part that is refused leaves the call without it.
        let statics_skip = plan.statics.or_else(|| self.ensure_statics_set(scene, k).err());
        let statics_ready = statics_skip.is_none();
        if let Some(reason) = statics_skip {
            pass_report::note_skipped(part::STATICS, reason);
        }
        // The glows and the smoke have one set in a view of its own: it is made when either of
        // the two draws.
        let set_skip = if plan.sprites.contains(&None) {
            self.ensure_glow_set(scene, k).err()
        } else {
            None
        };
        let sprites_skip = plan.sprites.map(|skip| skip.or(set_skip));
        for (kind, skip) in Kind::ALL.into_iter().zip(sprites_skip) {
            if let Some(reason) = skip {
                Self::note_view_sprites_skipped(kind, reason);
            }
        }
        let sprites_ready = sprites_skip.map(|skip| skip.is_none());
        let (Some(gpu), Some(views)) = (self.gpu.as_ref(), self.view_binding.as_ref()) else {
            Self::note_view_drawn_skipped(parts, statics_ready, sprites_ready, part::NOT_MADE);
            return false;
        };
        let group = view::tier(k);
        let Some(view_group) = views.group(group) else {
            Self::note_view_drawn_skipped(parts, statics_ready, sprites_ready, part::NOT_MADE);
            return false;
        };
        let projection = self.land_projection(scene);
        let own = -scene.projection[14] / scene.projection[10];
        if self.tier_views.note_near(own) {
            println!(
                "distant land: place {} (call {}): the near plane of the view {own:.1}, of its land {:.1}",
                k,
                self.tier_views.calls,
                -projection[14] / projection[10]
            );
        }
        views.write(scene.queue, group, &self.frame_view(scene, &projection));
        let planes = nirender_wgpu::view_planes(&scene.view, &projection);
        let eye = scene.eye.map(|v| v as f32);
        let view_range = self.environment.map_or(0.0, |e| e.near_view_range);
        let eye_range = [eye[0], eye[1], eye[2], view_range];
        let mut drew = false;
        // The terrain is for an exterior, as in the main view.
        drew |= gpu.draw_land(scene, pass, view_group, &planes, plan.terrain) > 0;
        if statics_ready {
            let fog_end = self.fog_end();
            let time = game_time(self.environment, self.started);
            if let Some(statics) = self.statics.as_mut() {
                let set = statics::tier_set(k);
                match statics.prepare_view(
                    scene,
                    &statics::CullSet {
                        set,
                        planes,
                        eye: eye_range,
                        fog_end,
                    },
                ) {
                    Ok(()) => {
                        pass.push_debug_group("distant statics (view of its own)");
                        let drawn = statics.draw(
                            scene,
                            pass,
                            &statics::Frame {
                                eye: eye_range,
                                planes,
                                fog_end,
                                time,
                            },
                            set,
                        );
                        pass.pop_debug_group();
                        let calls = pass_report::note_result(part::STATICS, drawn).unwrap_or(0);
                        drew |= calls > 0;
                    }
                    Err(reason) => {
                        pass_report::note_skipped(part::STATICS, reason);
                    }
                }
            } else {
                pass_report::note_skipped(part::STATICS, NO_STATICS);
            }
        }
        // The points and the smoke as the main view has them, from the set of the call (set 0 is
        // the main view's).
        for kind in Kind::ALL.into_iter().filter(|kind| sprites_ready[*kind as usize]) {
            let chosen = self.choose_sprites(kind, scene, eye_range, planes, &projection, k + 1);
            pass_report::note_result(sprite_parts(kind).cull, chosen);
            drew |= self.draw_sprites(kind, scene, pass, view_group, k + 1, GlowPart::All);
        }
        drew
    }

    /// The grass of a view of its own that has it in its options (D82 section 3.4f, slice 2),
    /// at the end of the world of the view. The view group has the projection of the game, as
    /// the main view's grass has; the places, the uniforms and the group are the call's own
    /// (the one-submit rule). The grass of the view has no shadow, and the wind, the sun and
    /// the fog are the main view's.
    fn view_after_world(
        &mut self,
        scene: &SceneView,
        parts: Additions,
        pass: &mut wgpu::RenderPass<'static>,
        _replay: &mut dyn Replay,
    ) {
        let grass_skip = self
            .view_plan(scene, parts)
            .grass
            .or_else(|| self.statics.is_none().then_some(NO_STATICS));
        if let Some(reason) = grass_skip {
            pass_report::note_skipped(part::GRASS, reason);
            return;
        }
        let claimed = if self.view_binding.as_ref().is_some_and(view::ViewBinding::is_ready) {
            self.tier_views
                .claim_after(scene.frame, scene.view_key.place, scene.view_key.repeat)
        } else {
            Err(part::NOT_MADE)
        };
        let k = match claimed {
            Ok(k) => k,
            Err(reason) => {
                pass_report::note_skipped(part::GRASS, reason);
                return;
            }
        };
        self.note_place_holder(k, scene.view_key.slot);
        if let Err(reason) = self
            .ensure_view_groups(scene, k)
            .and_then(|()| self.ensure_grass_set(scene, k))
        {
            pass_report::note_skipped(part::GRASS, reason);
            return;
        }
        let Some(views) = self.view_binding.as_ref() else {
            pass_report::note_skipped(part::GRASS, part::NOT_MADE);
            return;
        };
        views.write(scene.queue, view::tier_game(k), &self.frame_view(scene, &scene.projection));
        let mut frame = self.grass_frame(scene);
        // A view of its own keeps the range of the game.
        frame.end = frame.eye[3];
        frame.shadow = None;
        let Some(statics) = self.statics.as_mut() else {
            pass_report::note_skipped(part::GRASS, NO_STATICS);
            return;
        };
        pass.push_debug_group("grass (view of its own)");
        statics.draw_grass_view(scene, pass, &frame, k);
        pass.pop_debug_group();
    }

    /// The post chain on the picture of a place of the full tier that has the option `shaders`
    /// (D82 section 3.4f, slice 3), at the end of the scene. The scene is the view's own, so the
    /// variables are its camera's; the state of the run is the place's ([`post::PostView`]), so
    /// the main view's pool, depth frame and buffers are not touched. The HDR point is the main
    /// view's.
    fn view_post(
        &mut self,
        scene: &SceneView,
        parts: Additions,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        let blocked = if let Some(reason) = self.view_plan(scene, parts).post {
            Some(reason)
        } else if scene.picture.is_none() {
            Some("no copy of the picture")
        } else if scene.depth.is_none() {
            Some("no copy of the depth")
        } else {
            None
        };
        if let Some(reason) = blocked {
            pass_report::note_skipped(part::POST, reason);
            return;
        }
        let k = match self
            .tier_views
            .claim_post(scene.frame, scene.view_key.place, scene.view_key.repeat)
        {
            Ok(k) => k,
            Err(reason) => {
                pass_report::note_skipped(part::POST, reason);
                return;
            }
        };
        self.note_place_holder(k, scene.view_key.slot);
        if !self.run_view_post(k, scene, encoder, target) {
            self.tier_views.post_unserved += 1;
        }
    }

    /// The grass, at the end of the world scene of the game: with the projection and the
    /// depth of the game, as `renderStage1` of the Direct3D 9 path draws it.
    fn after_world(&mut self, scene: &SceneView, pass: &mut wgpu::RenderPass<'static>, _replay: &mut dyn Replay) {
        // Under a menu, no grass. The grass of a cell with a world space, a plain interior cell
        // among them, as `renderStage1` of the Direct3D 9 path has it.
        if let Some(reason) = self.plan.world {
            pass_report::note_skipped(part::GRASS, reason);
            return;
        }
        if self.statics.is_none() {
            pass_report::note_skipped(part::GRASS, NO_STATICS);
            return;
        }
        let frame = self.grass_frame(scene);
        let Some(statics) = self.statics.as_mut() else { return };
        if skipped("grass") {
            pass_report::note_skipped(part::GRASS, "left out by MGE_XE_SKIP");
        } else {
            statics.draw_grass(scene, pass, &frame);
        }
        if let Some(shadow) = self.shadow.as_ref() {
            shadow.draw_debug(pass, scene.samples);
        }
    }

    /// The draws of the game near the end of their view range go into the distant land.
    /// The shader chain on the picture of the frame.
    fn post(&mut self, scene: &SceneView, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let world_done = std::mem::take(&mut self.world_shaders_drawn);
        // Under a menu: the kept picture, until a click; the frame after it draws again.
        if self.answers == FrameAnswers::UnderMenu {
            pass_report::note_skipped(part::POST, part::UNDER_MENU);
            if let Some(keep) = self.menu_keep.as_ref() {
                keep.show(scene, encoder, target);
            }
            self.menu_kept &= self.environment.is_none_or(|e| e.flags & environment_flag::MOUSE_CLICK == 0);
            return;
        }
        // The shadow's history of this frame, on the world's depth, before the chain.
        self.resolve_shadow(scene, encoder);
        // The first frame of a menu: the result goes into the kept picture, then to the
        // target. Without post shaders the picture is kept as it is.
        if self.menu_keeping {
            let mut keep = self.menu_keep.take().unwrap_or_else(|| menu_keep::MenuKeep::new(scene));
            let kept = keep.target(scene);
            let chain = match self.chain() {
                None => true,
                Some(reason) => {
                    pass_report::note_skipped(part::POST, reason);
                    false
                }
            };
            // Without the chain, a global mode tones the kept picture once (W766 commit 6); the
            // frames under the menu show it as it is.
            if !(chain && self.run_post(scene, encoder, &kept, world_done))
                && let Some(picture) = scene.picture
            {
                match self.end_tone() {
                    Some(choice) => self.tone_end(scene, choice).run(scene, encoder, picture, &kept),
                    None => keep.copy(scene, encoder, picture, &kept),
                }
            }
            keep.show(scene, encoder, target);
            self.menu_keep = Some(keep);
            self.menu_kept = true;
            return;
        }
        // A frame without a chain runs this call to take a picture before the interface
        // (`picture_without_ui_wanted`), and in a global mode for the tone step at the end (W766
        // commit 6). In "mge" the picture of the game stays as it is.
        if let Some(reason) = self.chain() {
            pass_report::note_skipped(part::POST, reason);
            self.tone_without_chain(scene, encoder, target);
            return;
        }
        // A chain that did not run (no inputs, or no post state) wrote nothing: a global mode
        // still tones the picture once (the Reviewer's C3, verdict 1154).
        if !self.run_post(scene, encoder, target, world_done) {
            self.tone_without_chain(scene, encoder, target);
        }
    }

    /// The shaders of the chain that darken the solid world (`before_blends` in their files), so
    /// that steam, flames and water draw over what they did.
    fn make_before_blends(&mut self, scene: &SceneView, encoder: &mut wgpu::CommandEncoder) -> bool {
        self.world_shaders_drawn = self.run_before_blends(scene, encoder);
        self.world_shaders_drawn
    }

    fn draw_before_blends(&mut self, _scene: &SceneView, pass: &mut wgpu::RenderPass<'static>, replay: &mut dyn Replay) {
        if let Some(post) = self.post.as_ref() {
            replay.scene_blend(pass, post::FACTOR_BLEND, None);
            post.draw_factor(pass);
        }
    }

    /// The line source `shadow-boxes`: the box that each layer of the shadow map drew in this
    /// frame, from the inverse of its matrix (the one the pass of the casters used, with its
    /// snap to whole texels). Drawn on top: the camera is inside the boxes. A frame with no
    /// shadow pass adds nothing; the overlay says why (`debug_lines_line`).
    ///
    /// The line source `lua`: the shapes that a mod sent ([`lua_shapes`]).
    fn debug_lines(&mut self, _scene: &SceneView, sources: LineSources, list: &mut LineList) {
        if sources.contains(LineSources::LUA) {
            self.lua_shapes.add_segments(list);
        }
        if !sources.contains(LineSources::SHADOW_BOXES) || !self.shadow_in_frame {
            return;
        }
        if let Some(shadow) = self.shadow.as_ref() {
            for (matrix, color) in shadow.viewproj.iter().zip(debug_view::SHADOW_BOX_COLORS) {
                list.projection_box(matrix, color, LineGroup::OnTop);
            }
        }
    }

    /// The depth of `before_world` is that of the distant land, with its own projection, while
    /// the distant land is on (as for the post chain's depth frame, `post_inputs`; here also
    /// under the water, where the lines need the depth as it is).
    fn before_depth_terms(&self, scene: &SceneView) -> Option<[f32; 2]> {
        self.facts
            .on
            .then(|| nirender_wgpu::depth::terms(&self.land_projection(scene)))
    }

    /// Takes the surfaces of water volumes: a material that a mod marked with its specular
    /// power. Without the water yet, the surface keeps its own look in this frame and the
    /// water is made for the next one.
    fn hold(&mut self, facts: &DrawFacts) -> bool {
        if !water::volume_marked(facts.specular_power) {
            return false;
        }
        if !self.volumes_ready {
            self.volumes_wanted = true;
        }
        self.volumes_ready
    }

    /// The surfaces of water volumes are this extension's, whether the water is made yet or
    /// not: the retained table offers them to `hold` in each frame. `hold` takes no other shape,
    /// so each held shape is one.
    fn claims(&self, facts: &DrawFacts) -> bool {
        water::volume_marked(facts.specular_power)
    }

    /// The end of the world scene, in this order: the points of light and the smoke of the
    /// distant lamps, the caustics under the sea, then the far water with the surfaces of water
    /// volumes, which go over them. A surface that has a place in the order of the game is not
    /// here (`held_in_order`).
    fn world_end(&mut self, held: &[nirender_wgpu::HeldDraw]) -> Vec<WorldEndStage> {
        let mut stages: Vec<_> = self.chosen_sprites().map(|kind| WorldEnd::Sprites(kind).stage()).collect();
        let caustics = self.sea_caustics();
        if caustics.is_none() {
            stages.push(WorldEnd::SeaCaustics.stage());
        }
        let surfaces = !held.is_empty() || !self.far_water.is_empty();
        if surfaces {
            stages.push(WorldEnd::Surfaces.stage());
        }
        if !stages.is_empty() {
            pass_report::on_request(&[part::VOLUMES, part::SEA_CAUSTICS]);
            if let Some(reason) = caustics {
                pass_report::note_skipped(part::SEA_CAUSTICS, reason);
            }
            if !surfaces {
                pass_report::note_skipped(part::VOLUMES, "no surface of a water volume");
            }
        }
        stages
    }

    fn draw_world_end(
        &mut self,
        stage: &WorldEndStage,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        held: &[nirender_wgpu::HeldDraw],
        replay: &mut dyn Replay,
    ) {
        match WorldEnd::of(stage.id) {
            Some(WorldEnd::Sprites(kind)) => self.draw_sprites_in_the_blend(kind, scene, pass, replay),
            Some(WorldEnd::SeaCaustics) => self.draw_sea_caustics(scene, pass, replay),
            Some(WorldEnd::Surfaces) => self.draw_end_surfaces(scene, pass, held),
            None => {}
        }
    }

    /// A surface of a water volume that shows through a mask of its mesh (its own stencil test,
    /// as the water of a well) is drawn in its place in the order of the game: after the mask,
    /// which the shapes before it in the mesh write, and before the shapes after it that draw
    /// over it through the same mask (the shaft of a well).
    ///
    /// One that blends draws among the blends of the game, far to near: the engine draws it in
    /// its sorted queue, so a blend behind it goes first and shows through it, and a blend
    /// before it goes over it. That place is after the sea plane, which must know now that the
    /// surface will be drawn.
    fn held_in_order(&mut self, held: &nirender_wgpu::HeldDraw, queued: bool) -> bool {
        self.volumes_drawn |= queued;
        queued || held.stencil[0] != 0
    }

    fn draw_held_in_order(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        held: &[nirender_wgpu::HeldDraw],
        _replay: &mut dyn Replay,
    ) {
        pass_report::on_request(&[part::VOLUMES]);
        let frame = match self.volume_frame(scene) {
            Ok(frame) => frame,
            Err(reason) => {
                pass_report::note_skipped(part::VOLUMES, reason);
                return;
            }
        };
        if self.draw_surfaces(scene, pass, &frame, held, &[], false) > 0 {
            self.volumes_drawn = true;
        }
    }

    /// The water plane of MGE XE in place of the water plane of the game.
    fn draw_water_plane(&mut self, scene: &SceneView, pass: &mut wgpu::RenderPass<'static>, _replay: &mut dyn Replay) {
        pass_report::on_request(&[part::WATER_PLANE]);
        if skipped("water") {
            pass_report::note_skipped(part::WATER_PLANE, "left out by MGE_XE_SKIP");
            return;
        }
        // In a water volume whose surface was drawn, that surface is the water: the plane at
        // the top of the volume is not drawn.
        let in_volume = self
            .environment
            .is_some_and(|e| e.flags & environment_flag::IN_WATER_VOLUME != 0);
        let frame = match self.water_frame(scene) {
            Ok(_) if in_volume && self.volumes_drawn => Err("the surface of the water volume is the water"),
            frame => frame,
        };
        let game_view = self.view_binding.as_ref().and_then(|views| views.group(view::GAME));
        match (self.water.as_mut(), frame, game_view) {
            (_, Err(reason), _) => pass_report::note_skipped(part::WATER_PLANE, reason),
            (_, Ok(_), None) => pass_report::note_skipped(part::WATER_PLANE, part::NOT_MADE),
            (None, Ok(_), Some(_)) => pass_report::note_skipped(part::WATER_PLANE, "no water state"),
            (Some(water), Ok(frame), Some(game_view)) => {
                let drawn = water.draw(scene, pass, game_view, &frame, self.ripples.as_ref());
                pass_report::note_result(part::WATER_PLANE, drawn);
            }
        }
        // The debug view of the shadow map again: the water is drawn over that corner.
        if let Some(shadow) = self.shadow.as_ref() {
            shadow.draw_debug(pass, scene.samples);
        }
    }

    fn blend(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        before: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) {
        // The views `fog` and `glow` leave the blend out: it mixes the near scene into the distant
        // land's colour.
        if skipped("blend") || self.debug_view.leaves_out().is_some() {
            return;
        }
        let near_view_range = self.environment.map_or(DEFAULT_NEAR_VIEW_RANGE, |e| e.near_view_range);
        self.blend
            .get_or_insert_with(|| make_blend(scene))
            .draw(scene, pass, before, depth, near_view_range);
    }

    /// The water refracts the picture and reads the depth; the blend reads its arguments only.
    fn reads(&self, call: ReadingCall) -> Reads {
        match call {
            ReadingCall::Blend => Reads::NONE,
            // A frame without the chain: in a global mode the tone step at the end reads the
            // picture (W766 commit 6); in "mge" the call reads nothing.
            // The shadow's history reads the depth (`resolve_shadow`).
            ReadingCall::Post if self.answers != FrameAnswers::UnderMenu && self.chain().is_some() && !self.menu_keeping => {
                Reads {
                    picture: self.end_tone().is_some(),
                    depth: self.temporal_frame.is_some(),
                }
            }
            _ => Reads::ALL,
        }
    }
}

impl DistantLand {
    /// Ends this program when no hello record of d3d8.dll ([`HELLO_ID`]) came before the
    /// first world frame: the kept records come before it, so the d3d8.dll is from before the
    /// handshake (the owner's choice: stop). A replay ends with the exit code and no box.
    fn stop_without_hello(&self) {
        if self.hello.is_none() {
            stop_mismatch(&no_hello_text(), self.synchronous);
        }
    }

    /// [`LOADED`] is due: the load of the session ended with its data on the GPU (`on_gpu`; a
    /// failed load has none) and its statics, and it was not said yet. The flag of distant land
    /// does not count: a land that the player turned off during its load is still loaded, and
    /// d3d8 lets the flag go on again only after this message (W581).
    fn loaded_due(&self, on_gpu: bool, statics_loaded: bool) -> bool {
        !self.loaded_said && self.loading.is_none() && on_gpu && statics_loaded
    }

    /// The start of a wait for the statics (a game load or a teleport). The record of the wait
    /// comes before the frame ends.
    fn start_arrival(&mut self, serial: u32) {
        self.arrival = Some((Instant::now(), 0));
        self.arrival_serial = serial;
        self.arrival_times = arrival::Times::default();
        // The shadow's history of the place left behind does not serve the next frame.
        self.shadow_history.note_arrival();
        if let Some(shadow) = self.shadow.as_mut() {
            shadow.turns.forget();
        }
    }

    /// What a frame with a shadow map knows for the shadow's history (`shadow_temporal.rs`):
    /// [`None`] with the tunable `shadow.temporal` off, which forgets the history, so that the
    /// picture is the one without it. `light_vec` is the sun's light of the shadow map, `values`
    /// the frame's values with this frame's cascades. The history of the last resolve serves the
    /// frame when no rule of [`shadow_temporal::History::reset_of`] resets it and its texture is
    /// there.
    fn temporal_frame_of(
        &mut self,
        scene: &SceneView,
        light_vec: [f32; 3],
        receiver_plane: f32,
        values: &[[f32; 4]; 32],
    ) -> Option<shadow_temporal::TemporalFrame> {
        if self.tunables.get(tunables::SHADOW_TEMPORAL) < 0.5 {
            self.shadow_history.forget();
            return None;
        }
        let camera = shadow_temporal::Camera::of(scene);
        let reset = self.shadow_history.reset_of(scene.frame, &camera);
        let history = self.shadow_temporal.as_ref().and_then(|temporal| temporal.history());
        let receivers = match (reset, history, self.shadow_history.previous()) {
            (None, Some(history), Some(previous)) => Some(shadow_temporal::Receivers {
                history,
                values: shadow_temporal::ReceiverValues::new(
                    &camera,
                    previous,
                    self.tunables.get(tunables::SHADOW_TEMPORAL_CLAMP),
                ),
            }),
            _ => None,
        };
        // The sun's light in the view space: the direction through the view's turn.
        let v = &scene.view;
        let sun_view = core::array::from_fn(|c| (0..3).map(|r| light_vec[r] * v[r * 4 + c]).sum());
        Some(shadow_temporal::TemporalFrame {
            frame: scene.frame,
            camera,
            reset: if receivers.is_some() {
                None
            } else {
                reset.or(Some(shadow_temporal::Reset::First))
            },
            values: *values,
            resolved: shadow_temporal::Resolved {
                alpha: self.tunables.get(tunables::SHADOW_TEMPORAL_ALPHA),
                sun_view,
                receiver_plane,
            },
            receivers,
        })
    }

    /// The two passes of the shadow's history of the frame (`shadow_temporal.rs`), in `post`
    /// before the chain: on the world's depth of the frame with its shadow map. A frame without
    /// them (no history in the frame, no copy of the depth) makes no resolve, and the next frame
    /// starts the history again.
    fn resolve_shadow(&mut self, scene: &SceneView, encoder: &mut wgpu::CommandEncoder) {
        let Some(frame) = self.temporal_frame.as_ref() else {
            return;
        };
        pass_report::on_request(&[part::SHADOW_HISTORY]);
        let (Some(depth), Some(shadow)) = (scene.depth, self.shadow.as_ref()) else {
            pass_report::note_skipped(part::SHADOW_HISTORY, "no copy of the world's depth");
            return;
        };
        let temporal = self.shadow_temporal.get_or_insert_with(|| make_shadow_history(scene));
        let stamps = scene.commands.stamps();
        let at = stamps.begin(encoder, part::SHADOW_HISTORY, StampKind::Part);
        encoder.push_debug_group(part::SHADOW_HISTORY);
        let inputs = shadow_temporal::Inputs {
            depth,
            map: &shadow.map_view,
            frame,
            previous: self.shadow_history.previous(),
        };
        temporal.run(scene.device, scene.queue, encoder, &inputs);
        encoder.pop_debug_group();
        stamps.end(encoder, at);
        pass_report::note_result(part::SHADOW_HISTORY, Ok(2));
        self.shadow_history.resolved(frame.frame, frame.camera);
    }

    /// A reload record with `count` calls (W426): a count above the last one asks for a reload of
    /// the core mods at the start of the next frame. A replay ignores it: its frames stay those
    /// of the capture.
    fn reload_asked(&mut self, count: u32) {
        if self.synchronous || count <= self.reloads_seen {
            return;
        }
        self.reloads_seen = count;
        self.reload_wanted = true;
    }

    /// The reload of the core mods (`mge.reloadDistantLand`, W426), at the start of a frame: the
    /// files are read again, and each home takes their hooks. The world shader takes them at the
    /// next frame of nirender (`world_shader_changed`), the water when a frame next needs it (it
    /// is made again, with the dry spaces it had), the grass, the statics and the land now. A file that fails on the
    /// device is dropped, as at the start.
    fn reload_core_mods(&mut self, scene: &SceneView) {
        println!("core mods: read again (mge.reloadDistantLand)");
        let folder = core_mods::folder_of_switch();
        let mods = load_core_mods(&self.root, folder.as_deref(), &self.core_mods.markers());
        mods.record_last_start(&self.root);
        self.core_mods.reload(mods);
        self.drop_water_for_reload();
        // The next frame with sea caustics makes their pass with the new hooks.
        self.caustics = None;
        if let Some(statics) = self.statics.as_mut() {
            statics.reload_pipelines(scene);
        }
        self.reload_land(scene);
        // A new shadow hook may read the reflection. A reason found before stays: a water shader
        // of a mod that reads it is not listed again until the new water names it.
        let readers = Self::reflection_readers(&self.root, &self.core_mods.hooks(ModFile::Shadow));
        self.reflection_kept = readers.or(self.reflection_kept.take());
    }

    /// Makes the pipelines of the land again with the lighting hooks of the session. Before the
    /// land is on the GPU it does nothing: its build takes the hooks of the session then.
    fn reload_land(&mut self, scene: &SceneView) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let layout = &gpu.pipeline_layout;
        gpu.pipelines = self
            .core_mods
            .first_build(scene.device, core_mods::LAND_HOME, ModFile::Lighting, |hooks| {
                land_pipelines(scene, layout, hooks)
            });
    }

    /// Makes one part of the world's draws that the settings want and that is not there yet, for
    /// each call, until all are made. The calls start with the first frame of a session, in the
    /// main menu, so that no frame of play stops for them: a save in an interior made four of
    /// them at its first door (0.17 s). A part that is wanted later (a setting changed in play)
    /// is made at its first use, as is each part of a replay.
    fn make_early(&mut self, scene: &SceneView) {
        if self.synchronous || self.early_made {
            return;
        }
        let caustics = self.caustics_intensity > 0.0 || self.core_mods.uses(ModFile::Caustics);
        if self.water_on && self.water_enabled && self.water.is_none() {
            self.make_water(scene);
        } else if self.water_on && self.ripples_enabled && self.ripples.is_none() {
            self.ripples = Some(make_ripples(scene));
        } else if self.post_enabled && self.post.is_none() {
            self.make_post(scene);
        } else if self.enabled && self.shadows_enabled && self.shadow.is_none() {
            self.make_shadow(scene);
        } else if self.enabled && self.shadows_enabled && self.shadow_temporal.is_none() {
            self.shadow_temporal = Some(make_shadow_history(scene));
        } else if self.enabled && self.blend.is_none() {
            self.blend = Some(make_blend(scene));
        } else if self.enabled && self.map_tiles.is_none() {
            let views = self.view_binding.get_or_insert_with(|| view::ViewBinding::new(scene.device));
            self.map_tiles = Some(make_map_tiles(scene, views));
        } else if caustics && self.water.is_some() && self.caustics.is_none() {
            let views = self.view_binding.get_or_insert_with(|| view::ViewBinding::new(scene.device));
            self.caustics = Some(make_caustics(scene, self.caustics_intensity, &self.core_mods, &views.layout));
        } else {
            self.early_made = true;
        }
    }

    /// Draws the map tile of `cell` ([`map_tile`]): its picture and the number of draws, or why it
    /// is not drawn.
    fn draw_tile(
        &mut self,
        scene: &SceneView,
        cell: [i32; 2],
        size: (u32, u32),
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(wgpu::TextureView, u64), Skip> {
        let gpu = self.gpu.as_ref().ok_or("no distant land on the GPU")?;
        let statics = self.statics.as_mut().ok_or(NO_STATICS)?;
        if !statics.loaded() {
            return Err("the distant statics are not loaded");
        }
        let views = self.view_binding.as_ref().ok_or(part::NOT_MADE)?;
        let tiles = self.map_tiles.get_or_insert_with(|| make_map_tiles(scene, views));
        statics.load_over_cell(scene, cell);
        // After a game load the tiles come before the first view of the world, which writes the same.
        let view_range = self.environment.map_or(0.0, |e| e.near_view_range);
        gpu.write_uniforms(scene, view_range, self.land_blend);
        let (view, projection, _) = map_tile::camera(cell);
        let planes = nirender_wgpu::view_planes(&view, &projection);
        let mut drawn = Ok(0);
        let picture = tiles.draw(scene, views, cell, self.map_tile_sea, size, encoder, |pass, group| {
            let groups = [Some(group), Some(&gpu.group)];
            let meshes = gpu.draw_meshes(pass, &gpu.pipelines.picture, &groups, &planes, |_| false);
            drawn = statics
                .draw_map_tile(scene, pass, group, cell)
                .map(|draws| meshes + u64::from(draws));
        });
        drawn.map(|draws| (picture, draws))
    }

    /// Makes the water. A missing wave file leaves the engine's own plane.
    fn make_water(&mut self, scene: &SceneView) {
        let root = &self.root;
        let Some(waves) = self.waves.get(|| wave_file(root)) else {
            self.water_enabled = false;
            return;
        };
        let views = self.view_binding.get_or_insert_with(|| view::ViewBinding::new(scene.device));
        match timed("the water's pipelines", || {
            Water::new(scene, waves, &views.layout, &self.core_mods, self.reflection_resolution)
        }) {
            Ok(water) => self.water = Some(water),
            Err(problem) => {
                println!("water: {problem}; no water");
                self.water_enabled = false;
            }
        }
    }

    fn make_shadow(&mut self, scene: &SceneView) {
        let mut shadow = timed("the shadow map's pipelines", || Shadow::new(scene, self.shadow_resolution));
        shadow.set_debug(scene, &self.debug_view);
        self.shadow = Some(shadow);
    }

    /// Makes the chain of post shaders of the settings, and starts the thread that compiles the
    /// shaders of mods.
    fn make_post(&mut self, scene: &SceneView) {
        let root = &self.root;
        let waves = match self.water.as_ref() {
            Some(water) => water.waves(),
            None => match self.waves.get(|| wave_file(root)) {
                Some(bytes) => water::wave_texture(scene, bytes).unwrap_or_else(|problem| {
                    println!("post: {problem}; the shaders get a flat wave texture");
                    water::flat_wave_texture(scene)
                }),
                None => water::flat_wave_texture(scene),
            },
        };
        let root = self.root.clone();
        self.post = Some(timed("the post chain's pipelines", || {
            Post::new(
                scene,
                &self.post_chain,
                waves,
                &|name| data_file(&root, name),
                self.hdr_reaction,
                self.end_tone(),
            )
        }));
        if let Some(post) = self.post.as_mut().filter(|_| !self.synchronous) {
            let root = self.root.clone();
            post.compile_in_background(Box::new(move |name| data_file(&root, name)));
        }
    }

    /// Drops the water, so that the next frame that needs it makes it with the hooks of the
    /// session. d3d8 sends the dry spaces once: the new water gets the last ones that a water
    /// took, unless newer ones wait.
    fn drop_water_for_reload(&mut self) {
        self.water = None;
        if self.water_masks.is_none() {
            self.water_masks = self.water_masks_given.clone();
        }
    }

    /// Why the frame draws no distant land, or nothing when it does.
    fn distant_skip(&self) -> Option<Skip> {
        if !self.facts.on {
            return Some("distant land is off");
        }
        if !self.facts.cell {
            return Some("a cell without distant land");
        }
        None
    }

    /// The plan of the picture of `scene` (W341 step B), from the frame's answers.
    fn make_plan(&self, scene: &SceneView) -> Plan {
        let world = match self.answers {
            FrameAnswers::UnderMenu => Some(part::UNDER_MENU),
            FrameAnswers::World(_) => self.distant_skip(),
        };
        let water = self.water_skip();
        Plan {
            world,
            terrain: Self::terrain_skip(scene),
            water,
            volumes: self.volume_skip(),
            reflection: self.reflection(scene, world, water),
        }
    }

    /// The reflection of the picture of `scene`, for the plan. A picture whose plane is out of
    /// view and that has no other reader draws none: the texture keeps its last content, which
    /// nothing reads in it.
    fn reflection(&self, scene: &SceneView, world: Option<Skip>, water: Option<Skip>) -> Reflection {
        if self.answers == FrameAnswers::UnderMenu {
            return Reflection::None(part::UNDER_MENU);
        }
        let frame = match self.water_frame_of(scene, water) {
            Ok(frame) => frame,
            Err(reason) => return Reflection::None(reason),
        };
        if !self.reflection_needed(scene, &frame) {
            return Reflection::None(part::OUT_OF_VIEW);
        }
        // Without terrain in the frame (the land off, never loaded or not loaded yet) the
        // reflection is one colour, as `clearReflection` of the Direct3D 9 path has it. An
        // interior reflects only with `reflect_interiors`.
        if world.is_some() || !self.facts.terrain || (scene.interior && !self.reflect_interior) {
            return Reflection::Fill;
        }
        Reflection::Mirror
    }

    /// The chain of post shaders of the frame, or why it has none: the frame's answer.
    fn chain(&self) -> Option<Skip> {
        match self.answers {
            FrameAnswers::UnderMenu => Some(part::UNDER_MENU),
            FrameAnswers::World(answers) => answers.chain,
        }
    }

    /// The caustics under the sea of the frame, or why it has none: the frame's answer.
    fn sea_caustics(&self) -> Option<Skip> {
        match self.answers {
            FrameAnswers::UnderMenu => Some(part::UNDER_MENU),
            FrameAnswers::World(answers) => answers.sea_caustics,
        }
    }

    /// The shadows of the lamps for the frame: their maps are made when the tunable goes on, and
    /// dropped when it goes off. They need the light of each pixel, with its end.
    fn start_point_light_shadows(&mut self, scene: &SceneView) {
        self.lamp_eye = scene.eye;
        let now = Instant::now();
        self.lamp_step = (now - self.lamp_clock).as_secs_f32();
        self.lamp_clock = now;
        let on = self.tunables.get(tunables::POINT_LIGHT_SHADOWS) >= 0.5 && self.shade.is_some();
        if !on {
            self.point_light_shadows = None;
            return;
        }
        let lamps = self.tunables.get(tunables::POINT_LIGHT_SHADOW_LIGHTS).round() as usize;
        let size = self.tunables.get(tunables::POINT_LIGHT_SHADOW_SIZE).round() as u32;
        if !self.point_light_shadows.as_ref().is_some_and(|held| held.fits(lamps, size)) {
            self.point_light_shadows = Some(point_light_shadows::PointLightShadows::new(scene.device, lamps, size));
        }
    }

    /// The row [`frame_slots::POINT_LIGHT_SHADOWS`].
    fn point_light_shadow_filter(&self) -> [f32; 4] {
        [
            self.tunables.get(tunables::POINT_LIGHT_SHADOW_SOFT),
            self.tunables.get(tunables::POINT_LIGHT_SHADOW_READS).round(),
            self.tunables.get(tunables::POINT_LIGHT_SHADOW_BIAS),
            self.tunables.get(tunables::POINT_LIGHT_SHADOW_NORMAL_OFFSET),
        ]
    }

    fn point_light_shadow_inputs(&self) -> point_light_shadows::Inputs {
        point_light_shadows::Inputs {
            per_frame: self.tunables.get(tunables::POINT_LIGHT_SHADOW_PER_FRAME).round() as usize,
            close: self.tunables.get(tunables::POINT_LIGHT_SHADOW_CLOSE),
            fade: self.tunables.get(tunables::POINT_LIGHT_SHADOW_FADE),
            keep: self.tunables.get(tunables::POINT_LIGHT_SHADOW_KEEP),
            near: self.tunables.get(tunables::POINT_LIGHT_SHADOW_NEAR),
            classes: table_cast_classes(SHADOW_CASTS_ALL),
        }
    }

    /// Why the frame has no shadow map, or nothing when it has one. `distant`: distant land in
    /// the frame, with its terrain on the GPU.
    fn shadow_skip(&self, distant: bool) -> Option<Skip> {
        if !distant {
            return Some("no distant land in the frame");
        }
        if !self.facts.like_exterior {
            return Some("a cell that is not like an exterior");
        }
        if !self.shadows_enabled {
            return Some("the shadows are off");
        }
        if self.shadow_casters & SHADOW_CASTS_ALL == 0 {
            return Some("no class casts shadows");
        }
        if self.shadow_day > 0.0 {
            None
        } else {
            Some("no daylight for the shadows")
        }
    }

    /// Why the terrain of `scene` is not drawn, or nothing when it is.
    fn terrain_skip(scene: &SceneView) -> Option<Skip> {
        if scene.interior {
            return Some("an interior");
        }
        if skipped("terrain") {
            return Some("left out by MGE_XE_SKIP");
        }
        None
    }

    /// The reflection of a frame without the land's world (no distant land in the cell, or no
    /// terrain on the GPU): one colour, as `clearReflection` of the Direct3D 9 path has it.
    fn fill_flat_reflection(&mut self, scene: &SceneView) {
        match self.plan.reflection {
            Reflection::None(reason) => pass_report::note_skipped(part::REFLECTION_FILL, reason),
            _ => {
                let frame = self.water_frame(scene);
                if let (Some(water), Ok(frame)) = (self.water.as_mut(), frame.as_ref()) {
                    water.fill_reflection(scene, frame);
                }
            }
        }
    }

    /// The parts of the world's start of the main view did not run, for `reason`: the shadow map
    /// too when the frame call chose it (`shadow_in_frame`), the reflection's fill with
    /// `with_fill`.
    fn note_world_skipped(shadow_in_frame: bool, reason: Skip, with_fill: bool) {
        for name in [
            part::TERRAIN,
            part::STATICS_CULL,
            part::GLOW_CULL,
            part::GLOWS,
            part::SMOKE_CULL,
            part::SMOKE,
            part::REFLECTION,
            part::REFLECTED_SKY,
            part::STATICS,
            part::MIRROR_LAND,
            part::MIRROR_STATICS,
        ] {
            pass_report::note_skipped(name, reason);
        }
        if shadow_in_frame {
            Self::note_shadow_skipped(reason);
        }
        if with_fill {
            pass_report::note_skipped(part::REFLECTION_FILL, reason);
        }
    }

    /// The parts of the world's start of a view of its own did not run, for `reason`; a part that
    /// the view's options do not have, for that.
    fn note_view_skipped(parts: Additions, reason: Skip) {
        let of = |flag| if parts.contains(flag) { reason } else { NOT_IN_OPTIONS };
        pass_report::note_skipped(part::TERRAIN, of(Additions::LAND));
        pass_report::note_skipped(part::STATICS, of(Additions::STATICS));
        for kind in Kind::ALL {
            Self::note_view_sprites_skipped(kind, of(Additions::GLOWS));
        }
    }

    /// The draws of a view of its own did not run, for `reason`, after its sprites were
    /// chosen (`sprites_ready`, by [`Kind`]) or said why not.
    fn note_view_drawn_skipped(parts: Additions, statics_ready: bool, sprites_ready: [bool; 2], reason: Skip) {
        for kind in Kind::ALL.into_iter().filter(|kind| sprites_ready[*kind as usize]) {
            Self::note_view_sprites_skipped(kind, reason);
        }
        let terrain = if parts.contains(Additions::LAND) {
            reason
        } else {
            NOT_IN_OPTIONS
        };
        pass_report::note_skipped(part::TERRAIN, terrain);
        if statics_ready {
            pass_report::note_skipped(part::STATICS, reason);
        }
    }

    /// The sprites of `kind` did not draw in a view of its own, for `reason`.
    fn note_view_sprites_skipped(kind: Kind, reason: Skip) {
        let parts = sprite_parts(kind);
        pass_report::note_skipped(parts.cull, reason);
        pass_report::note_skipped(parts.draw, reason);
    }

    /// Why a view of its own draws no grass before its place is claimed, or nothing.
    fn view_plan(&self, scene: &SceneView, parts: Additions) -> ViewPlan {
        let under_menu = self.answers == FrameAnswers::UnderMenu;
        let world = if under_menu {
            Some(part::UNDER_MENU)
        } else {
            self.distant_skip()
        };
        let orthographic = !is_perspective(&scene.projection);
        let of = |flag: Additions| (!parts.contains(flag)).then_some(NOT_IN_OPTIONS);
        let terrain = of(Additions::LAND).or_else(|| Self::terrain_skip(scene));
        let statics = of(Additions::STATICS).or_else(|| skipped("statics").then_some("left out by MGE_XE_SKIP"));
        let sprites = Kind::ALL.map(|kind| of(Additions::GLOWS).or_else(|| self.sprite_skip(kind)));
        let grass = world
            .or_else(|| of(Additions::GRASS))
            .or_else(|| skipped("grass").then_some("left out by MGE_XE_SKIP"))
            .or_else(|| orthographic.then_some(ORTHOGRAPHIC));
        let post = if under_menu {
            Some(part::UNDER_MENU)
        } else {
            of(Additions::POST_COVER).or_else(|| self.chain())
        };
        ViewPlan {
            world,
            orthographic,
            land: (!self.facts.terrain).then_some("no terrain on the GPU"),
            terrain,
            statics,
            sprites,
            grass,
            post,
            water_asked: parts.contains(Additions::WATER),
        }
    }

    /// No shadow map in the frame, for `reason`: no statics in its layers either.
    fn note_shadow_skipped(reason: Skip) {
        pass_report::note_skipped(part::SHADOW_MAP, reason);
        pass_report::note_skipped(part::SHADOW_STATICS, reason);
        pass_report::note_skipped(part::SHADOW_TABLE, reason);
    }

    /// No reflection of the water in the frame, for `reason`.
    fn note_reflection_skipped(reason: Skip) {
        for name in [
            part::REFLECTION,
            part::REFLECTION_FILL,
            part::REFLECTED_SKY,
            part::MIRROR_LAND,
            part::MIRROR_STATICS,
        ] {
            pass_report::note_skipped(name, reason);
        }
    }

    /// Why the frame has no chain of post shaders, or nothing when it has one.
    fn chain_skip(&self) -> Option<Skip> {
        if let Some(reason) = self.debug_view.leaves_out() {
            return Some(reason);
        }
        if !self.post_enabled {
            return Some("the post shaders are off");
        }
        match self.post.as_ref() {
            None => Some(NO_POST),
            Some(post) if post.is_empty() => Some("the chain has no shader"),
            Some(_) => None,
        }
    }

    /// A picture file without the interface of the game is asked for. The renderer takes it
    /// after the post call, so the frame has that call even without a chain, as the
    /// Direct3D 9 path takes it in its post step with or without shaders
    /// (`checkCaptureScreenshot(false)` in `DistantLand::postProcess`).
    fn picture_without_ui_wanted(&self) -> bool {
        self.pictures.iter().any(|request| !request.with_ui)
    }

    /// The curve of the tone step at the end of the frame (`tone_curve_value`) in a global mode of
    /// `render.tone_curve` (W766 commit 6); None in "mge".
    fn end_tone(&self) -> Option<f32> {
        tones_at_end(self.tone_curve).then(|| tone_curve_value(self.tone_curve))
    }

    /// The pipeline of the tone step at the end for the curve `choice`, made at its first use.
    fn tone_end(&mut self, scene: &SceneView, choice: f32) -> &post::ToneEnd {
        self.tone_end
            .get_or_insert_with(|| timed("the tone step's pipeline", || post::ToneEnd::new(scene, choice)))
    }

    /// The tone step at the end of a frame without the chain in a global mode: the picture of the
    /// frame, toned into `target`. In "mge", nothing.
    fn tone_without_chain(&mut self, scene: &SceneView, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let Some(choice) = self.end_tone() else {
            return;
        };
        let Some(picture) = scene.picture else {
            // `reads` asks for the picture in a global mode, so the renderer gives one.
            debug_assert!(false, "a global mode without the picture of the frame");
            return;
        };
        self.tone_end(scene, choice).run(scene, encoder, picture, target);
    }

    /// The chain of post shaders into `target`, with the values of the frame. False when the
    /// chain did not run: then it wrote nothing into `target`.
    /// `world_done`: the shaders before the blends ran in this picture.
    fn run_post(
        &mut self,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        world_done: bool,
    ) -> bool {
        let (variables, flags, distant) = match self.post_inputs(scene) {
            Ok(inputs) => inputs,
            Err(reason) => {
                pass_report::note_skipped(part::POST, reason);
                return false;
            }
        };
        let Some(post) = self.post.as_mut() else {
            pass_report::note_skipped(part::POST, NO_POST);
            return false;
        };
        let shadow = self.shadow.as_ref().filter(|_| self.shadow_in_frame);
        let around = main_around(scene, shadow, self.gpu.as_ref());
        let main = self.post_main.get_or_insert_with(|| post::PostView::main(scene.device));
        let main_point = [1.0; 4];
        let ran = post.run(
            main, scene, encoder, target, &variables, flags, distant, main_point, around, world_done,
        );
        // A chain that gave an error wrote nothing (`Post::run` returns its errors before its first
        // pass): the callers tone or copy the picture in its place (W766 commit 6).
        if pass_report::note_result(part::POST, ran).is_none() {
            return false;
        }
        // The adaptation point of the main view, now and then: a picture with the post chain
        // must not move it (the null test of the post of the views of their own).
        self.main_post_runs += 1;
        if self.main_post_runs % MAIN_POINT_EVERY == 1 && self.main_post_runs / MAIN_POINT_EVERY < MAIN_POINT_LINES {
            let point = main.hdr_point();
            println!(
                "post: main adaptation point ({:.3}, {:.3}, {:.3}, {:.3}) after {} main runs and {} runs of places",
                point[0], point[1], point[2], point[3], self.main_post_runs, self.tier_views.post_calls
            );
        }
        true
    }

    /// Makes the factor of the shaders that run before the blends of the main view. False: nothing
    /// to draw, and they run in the chain at the end.
    fn run_before_blends(&mut self, scene: &SceneView, encoder: &mut wgpu::CommandEncoder) -> bool {
        let Ok((variables, flags, distant)) = self.post_inputs(scene) else {
            return false;
        };
        let Some(post) = self.post.as_mut() else { return false };
        let shadow = self.shadow.as_ref().filter(|_| self.shadow_in_frame);
        let around = main_around(scene, shadow, self.gpu.as_ref());
        let view = self.post_world.get_or_insert_with(|| post::PostView::place(scene.device));
        post.run_before_blends(view, scene, encoder, &variables, flags, distant, around)
    }

    /// The chain of post shaders on the picture of a place of the full tier, with the values of
    /// that view's scene. The place's state is its own ([`post::PostView`]); the adaptation point
    /// is the main view's, as of the frame before when the main view's post comes later.
    fn run_view_post(
        &mut self,
        place: usize,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) -> bool {
        let (variables, flags, distant) = match self.post_inputs(scene) {
            Ok(inputs) => inputs,
            Err(reason) => {
                pass_report::note_skipped(part::POST, reason);
                return false;
            }
        };
        let main_point = self.post_main.as_ref().map_or([1.0; 4], post::PostView::hdr_point);
        // A new state, or one for another size of the picture, makes textures: the size rule
        // first, then the run inside an out-of-memory scope. A state of the size of the picture
        // makes nothing.
        let wanted = self.post_bytes_needed(place, scene.target_size);
        if wanted > 0 && !self.admit_views(scene.device, wanted) {
            pass_report::note_skipped(part::POST, SIZE_RULE);
            return false;
        }
        if self.post_places.len() <= place {
            self.post_places.resize_with(place + 1, || None);
        }
        let Some(post) = self.post.as_mut() else {
            pass_report::note_skipped(part::POST, NO_POST);
            return false;
        };
        // The shadow map is fitted to the main view's camera: a view of its own has none.
        let around = post::Around {
            shadow: None,
            land: self.gpu.as_ref().filter(|_| !scene.interior).map(|gpu| &gpu.land_height),
        };
        let made = self.post_places[place].is_none();
        let view = self.post_places[place].get_or_insert_with(|| post::PostView::place(scene.device));
        let ran = if wanted > 0 {
            let ran = view::within_scope(&mut view::DeviceScope::new(scene.device), || {
                post.run(
                    view, scene, encoder, target, &variables, flags, distant, main_point, around, false,
                )
            });
            self.views_budget_sample = None;
            let Some(ran) = ran else {
                self.tier_views.creation_failed();
                self.post_places[place] = None;
                println!(
                    "distant land: the post state of place {place} could not be made: out of memory ({:.2} MB wanted); no new set of the views of their own is made until one is freed",
                    wanted as f64 / 1e6
                );
                pass_report::note_skipped(part::POST, OUT_OF_MEMORY);
                return false;
            };
            ran
        } else {
            post.run(
                view, scene, encoder, target, &variables, flags, distant, main_point, around, false,
            )
        };
        pass_report::note_result(part::POST, ran);
        if made && self.post_view_lines < 12 {
            self.post_view_lines += 1;
            let bytes = self.post_places[place].as_ref().map_or(0, post::PostView::bytes);
            println!(
                "distant land: the post state of place {place} is made: {:.2} MB for its pool and its depth frame",
                bytes as f64 / 1e6
            );
        }
        true
    }

    /// The bytes that a run of the post chain of the set `place` makes for a picture of `size`:
    /// 0 when its state has the textures of that size already. Else the bytes of the main view's
    /// state at that size (the same chain, so the same pool), or a bound by the size alone when
    /// the main view has no state yet, less what the state holds now. A picture runs the shaders of
    /// [`DistantLand::post_world`] in its chain, so their textures count too.
    fn post_bytes_needed(&self, place: usize, size: (u32, u32)) -> u64 {
        let current = self.post_places.get(place).and_then(Option::as_ref);
        let fit = current.is_some_and(|state| state.has_textures_of(size));
        let estimate = self
            .post_main
            .as_ref()
            .map_or_else(|| post::PostView::bytes_bound(size), |main| main.bytes_at(size))
            + self.post_world.as_ref().map_or(0, |world| world.bytes_at(size));
        view::bytes_needed(fit, estimate, current.map_or(0, post::PostView::bytes))
    }

    /// The values of the post chain for a scene: its variables, the flags of the environment and the
    /// terms of the distant stage's depth. Without the environment, the reason. The facts are
    /// those of this call ([`facts`]): a newer record can come after `frame`, and the post of a
    /// view of its own can come before it.
    fn post_inputs(&self, scene: &SceneView) -> Result<(post::Variables, u32, Option<[f32; 2]>), Skip> {
        let land_terms = nirender_wgpu::depth::terms(&self.land_projection(scene));
        let environment = self.environment.ok_or(part::NO_ENVIRONMENT)?;
        let frame = FrameFacts::of(&environment);
        let view = ViewFacts::of(scene, Some(&environment), self.facts);
        let fog = view.fog.ok_or(part::NO_ENVIRONMENT)?;
        let rows = |m: &[f32; 16]| -> [[f32; 4]; 4] {
            core::array::from_fn(|r| [m[r * 4], m[r * 4 + 1], m[r * 4 + 2], m[r * 4 + 3]])
        };
        // `sun_pos` of the environment is the `sunPos` of the Direct3D 9 path: the game side
        // turned it at the horizon when the sun is not visible. The direction of the light is
        // the opposite of the direction before that turn.
        let sun_pos = frame.sun_pos;
        let mut light_source = sun_pos;
        if frame.sun_vis == 0.0 {
            light_source[2] = -light_source[2];
        }
        let sunvec = scene.sun_direction.unwrap_or(light_source.map(|v| -v));
        let exponential = frame.record_exponential_fog;
        // An exterior, or an interior cell with the flag "behaves like exterior" of the game
        // (`Cell::isExteriorInterior`), from the plugin's scene record: `IntLikeExterior(true)`
        // of MGE XE. `isInterior` of a shader is its opposite.
        let like_exterior = scene.like_exterior;
        let sunvis = frame.sun_vis + (1.0 - frame.sun_vis) * 0.333 * frame.nice_weather;
        let fov = 2.0 * (1.0 / scene.projection[0].max(1e-6)).atan().to_degrees();
        let variables = Variables {
            mview: rows(&scene.view),
            mproj: rows(&scene.projection),
            eyevec: [scene.view[2], scene.view[6], scene.view[10], sunvis],
            eyepos: [view.eye[0], view.eye[1], view.eye[2], fov],
            sunvec: [sunvec[0], sunvec[1], sunvec[2], frame.time],
            suncol: [
                view.sun_raw[0],
                view.sun_raw[1],
                view.sun_raw[2],
                if frame.has_water { frame.water_level } else { -1.0e9 },
            ],
            sunamb: [
                view.ambient_raw[0],
                view.ambient_raw[1],
                view.ambient_raw[2],
                if like_exterior { 0.0 } else { 1.0 },
            ],
            sunpos: [sun_pos[0], sun_pos[1], sun_pos[2], if frame.under_water { 1.0 } else { 0.0 }],
            hdr: [1.0; 4],
            fogcol: [
                frame.record_far_fog[0],
                frame.record_far_fog[1],
                frame.record_far_fog[2],
                if exponential { fog.exp_start } else { fog.start },
            ],
            fognearcol: [
                view.near_fog[0],
                view.near_fog[1],
                view.near_fog[2],
                if exponential { fog.exp_divisor } else { fog.end },
            ],
            fog_near: [
                fog.near_start,
                fog.near_end,
                1.0 / scene.target_size.0.max(1) as f32,
                1.0 / scene.target_size.1.max(1) as f32,
            ],
            switches: [if exponential { 1.0 } else { 0.0 }, frame.night, frame.precipitation, 0.0],
            weather: Weather::uniform(self.weather),
        };
        let flags = post_flags(scene, &frame);
        // The depth of the distant land and the distant statics is a part of the depth frame
        // above the water only, as `DistantLand::renderDepth` of the Direct3D 9 path has
        // it. The numbers are those of the projection of `before_world`. With distant land
        // off there is no distant stage, and the depth of the game stands in for it.
        let distant = (self.facts.on && !frame.under_water).then_some(land_terms);
        Ok((variables, flags, distant))
    }

    /// The facts of the cell of the frame, from the scene and from the environment. The
    /// world space of the statics is that of the cell: the exterior, or the interior cell
    /// by its name.
    fn cell_facts(&mut self, scene: &SceneView) {
        self.interior = scene.interior;
        let environment = self.environment;
        self.like_exterior = scene.like_exterior;
        let name: &[u8] = match environment.as_ref() {
            Some(e) if scene.interior => statics::unpadded(&e.interior_name),
            _ => &[],
        };
        let has_world = self.statics.as_mut().is_some_and(|statics| statics.set_world(name));
        self.distant_cell = !scene.interior || has_world;
    }

    /// Why the frame has no caustics under the sea, or nothing when it has them: an exterior with
    /// water, and the setting above 0 or a caustics hook of a core mod. The held stage draws
    /// them, where the count of the dry spaces is.
    fn sea_caustics_skip(&self) -> Option<Skip> {
        if let Some(reason) = self.debug_view.leaves_out() {
            return Some(reason);
        }
        if self.interior {
            return Some("an interior");
        }
        let has_intensity = self.caustics_intensity > 0.0;
        if !has_intensity && !self.core_mods.uses(ModFile::Caustics) {
            return Some("the caustics' intensity is 0");
        }
        if !self.environment.is_some_and(|e| e.has_water != 0) {
            return Some("no water in the cell");
        }
        if self.water.is_none() {
            return Some("no water state");
        }
        None
    }

    /// The points of light or the smoke in the game's blend, with the game view and the depth of
    /// the game, so that a point goes over the game's lamp as the blend takes the lamp away. The
    /// clamp of the scene (W766) comes before each draw that blends.
    fn draw_sprites_in_the_blend(
        &mut self,
        kind: Kind,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        replay: &mut dyn Replay,
    ) {
        replay.scene_blend(pass, kind.blend(), None);
        match self.view_binding.as_ref().and_then(|views| views.group(view::GAME)) {
            Some(game_view) => {
                self.draw_sprites(kind, scene, pass, game_view, 0, GlowPart::InTheBlend);
            }
            None => pass_report::note_skipped(sprite_parts(kind).blend, part::NOT_MADE),
        }
    }

    /// The colour of the water and its weight in the engine's sun, for a caustics hook.
    fn underwater_values(&self, scene: &SceneView) -> [f32; 4] {
        caustics::underwater_values(
            self.environment.map_or([0.0; 3], |e| e.underwater_col),
            self.environment.and_then(|e| e.underwater_mix()).map(|(_, weight)| weight),
            scene.sun_direction.is_some(),
        )
    }

    /// The caustics under the sea, on the picture of the game.
    fn draw_sea_caustics(&mut self, scene: &SceneView, pass: &mut wgpu::RenderPass<'static>, replay: &mut dyn Replay) {
        let frame = match self.volume_frame(scene) {
            Ok(frame) => frame,
            Err(reason) => {
                pass_report::note_skipped(part::SEA_CAUSTICS, reason);
                return;
            }
        };
        // The caustics of the sea are under the sea: in a water volume the level of the
        // frame is the top of the volume, and the ground below it outside the volume
        // would take them. The volume's own caustics are on its surface.
        let sea = self.environment.map(|e| e.sea_plane());
        let caustics_frame = self.water_frame(scene).ok().zip(sea).map(|(w, sea)| caustics::CausticsFrame {
            water_level: sea,
            time: w.time,
            sun_vis: w.sun_vis,
            fog_color_far: w.fog_color_far,
            near_view_range: self.environment.map_or(DEFAULT_NEAR_VIEW_RANGE, |e| e.near_view_range),
            sun_color: scene.sun_color,
            underwater: self.underwater_values(scene),
        });
        let views = self.view_binding.as_ref();
        if let (Some(water), Some(caustics_frame), Some(views)) = (self.water.as_mut(), caustics_frame, views) {
            let intensity = self.caustics_intensity;
            let session = &self.core_mods;
            let caustics = self
                .caustics
                .get_or_insert_with(|| make_caustics(scene, intensity, session, &views.layout));
            caustics.intensity = intensity;
            match views.group(view::GAME) {
                Some(game_view) => {
                    replay.scene_blend(pass, caustics::BLEND, None);
                    let drawn = water.draw_sea_caustics(
                        scene,
                        pass,
                        game_view,
                        &frame,
                        self.ripples.as_ref(),
                        caustics,
                        &caustics_frame,
                    );
                    pass_report::note_result(part::SEA_CAUSTICS, drawn);
                }
                None => pass_report::note_skipped(part::SEA_CAUSTICS, part::NOT_MADE),
            }
        } else {
            pass_report::note_skipped(part::SEA_CAUSTICS, "no water facts or no view groups");
        }
    }

    /// The far water, and the surfaces of water volumes of the end of the world scene.
    fn draw_end_surfaces(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        held: &[nirender_wgpu::HeldDraw],
    ) {
        let frame = match self.volume_frame(scene) {
            Ok(frame) => frame,
            Err(reason) => {
                pass_report::note_skipped(part::VOLUMES, reason);
                return;
            }
        };
        let far = std::mem::take(&mut self.far_water);
        // The flag is for the near surfaces: the sea plane at the top of the volume of the
        // camera goes when one was drawn.
        let near_surfaces = self.draw_surfaces(scene, pass, &frame, held, &far, true) > far.len();
        self.volumes_drawn |= near_surfaces;
    }

    /// Draws the surfaces of water volumes `held` and the far water `far`, with the look
    /// and the light of the frame. `before_plane`: the sea plane of the frame comes after them.
    /// Returns the number drawn ([`Water::draw_volumes`]).
    fn draw_surfaces(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        frame: &WaterFrame,
        held: &[nirender_wgpu::HeldDraw],
        far: &[water::FarWater],
        before_plane: bool,
    ) -> usize {
        // What a surface reflects in place of the sky in an interior: the light of the room,
        // as the reflection of the water of the cell has it ([`water::fill_colour`]; the
        // Direct3D 9 path takes the same sum for the volumes, renderwater.cpp).
        let sky = if self.facts.like_exterior {
            [0.0; 4]
        } else {
            let light = water::fill_colour(false, scene.fog_color, scene.sun_color, scene.ambient);
            [light[0], light[1], light[2], 1.0]
        };
        let look = water::VolumeLook {
            reflect_range: self.volume_reflect_cells * CELL,
            sky,
            land_clip: view::relative(
                &scene.view,
                &nirender_wgpu::depth::gpu_projection(&self.land_projection(scene)),
                scene.eye.map(|v| v as f32),
            ),
            view_range: self.environment.map_or(0.0, |e| e.near_view_range),
        };
        // The light of the frame on the surfaces, each part as its setting says.
        let shadow = self
            .shadow
            .as_ref()
            .filter(|_| self.volume_shadows && self.shadow_in_frame)
            .map(|shadow| {
                let axis = [scene.view[2], scene.view[6], scene.view[10]];
                (&*shadow.map_view, shadow.receiver(scene.eye, axis))
            });
        let outdoors = self.facts.like_exterior && !scene.interior;
        let light = water::VolumeLight {
            shadow,
            lights: scene.lights.as_ref().filter(|_| self.volume_point_lights),
            // As in the sea, a caustics hook of a mod also gives its light at a strength of 0.
            caustics: (self.volume_caustics && outdoors)
                .then(|| water::caustic_strength(self.caustics_intensity, frame.sun_vis, frame.fog_color_far))
                .filter(|strength| *strength > 0.0 || self.core_mods.pool_hooks().caustics.is_some()),
            underwater: self.underwater_values(scene),
            sun_direction: scene.sun_direction.unwrap_or([0.0, 0.0, -1.0]),
        };
        let Some(water) = self.water.as_mut() else {
            pass_report::note_skipped(part::VOLUMES, "no water state");
            return 0;
        };
        // The water shaders of mods that the looks name, the first time one is named: from
        // `Data Files/shaders/water/<name>.wgsl`.
        let mut names: Vec<String> = far.iter().filter_map(|w| w.look.shader_name()).collect();
        names.extend(
            held.iter()
                .filter_map(|h| water::Look::of(h.facts.specular_power, &self.water_looks).shader_name()),
        );
        for name in names {
            if water.knows_water_shader(&name) {
                continue;
            }
            let file = data_file(&self.root, &format!("shaders/water/{name}.wgsl"))
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            // A file that came after the start of the session (`reflection_readers` listed
            // the folder then): the reflection is drawn from the next frame on.
            if self.reflection_kept.is_none() && file.as_deref().is_some_and(Water::shader_reads_reflection) {
                println!(
                    "water shader {name}: reads the reflection; it is drawn in every frame with water from the next frame"
                );
                self.reflection_kept = Some(format!("shaders/water/{name}.wgsl reads it"));
            }
            match water.add_water_shader(scene.device, &name, file.as_deref()) {
                Ok(()) => println!("water shader {name}: loaded"),
                Err(problem) => println!("water shader {name}: the standard look in its place: {problem}"),
            }
        }
        let Some(game_view) = self.view_binding.as_ref().and_then(|views| views.group(view::GAME)) else {
            pass_report::note_skipped(part::VOLUMES, part::NOT_MADE);
            return 0;
        };
        water.draw_volumes(
            scene,
            pass,
            game_view,
            frame,
            self.ripples.as_ref(),
            held,
            far,
            &look,
            &self.water_looks,
            &light,
            before_plane,
        )
    }

    /// Why the frame has no water plane of the cell, or nothing: no environment, no water in
    /// the cell, no water state. The land is not asked: the water draws without it. Asked by
    /// the plan (W341 step B).
    fn water_skip(&self) -> Option<Skip> {
        let Some(e) = self.environment else {
            return Some(part::NO_ENVIRONMENT);
        };
        if e.has_water == 0 {
            return Some("no water in the cell");
        }
        self.volume_skip()
    }

    /// Why the frame has no surfaces of water volumes, or nothing: as `water_skip`, in a cell
    /// without water too. Asked by the plan and by `frame`.
    fn volume_skip(&self) -> Option<Skip> {
        if self.environment.is_none() {
            return Some(part::NO_ENVIRONMENT);
        }
        if self.water.is_none() {
            return Some("no water state");
        }
        None
    }

    /// What the water plane of the cell needs for the call of `scene`, or why the plan has
    /// none. The plan decides; the values (the camera, the sun, the fog) are those of the call.
    fn water_frame(&self, scene: &SceneView) -> Result<WaterFrame, Skip> {
        self.water_frame_of(scene, self.plan.water)
    }

    /// The projection of the game with a far plane at the draw distance of the distant land.
    /// In a projection of Direct3D the two numbers of the depth are at 10 and 14. The near
    /// plane (64) is MGE XE's own value. The game's near plane is 1.0 (0x4049C2), and
    /// `renderStage0` of the Direct3D 9 path uses 4. A draw of the game then wins the depth
    /// test against the same geometry among the statics (a static of the cell itself, in an
    /// interior).
    fn land_projection(&self, scene: &SceneView) -> [f32; 16] {
        let mut projection = scene.projection;
        let game_near = -scene.projection[14] / scene.projection[10];
        let near = land_near(game_near);
        let far = self.draw_distance.max(NEAR * 2.0);
        projection[10] = far / (far - near);
        projection[14] = -near * far / (far - near);
        projection
    }

    /// The values of a view of the frame ([`view::View`]) for its view and projection: the
    /// main view of the land, or the game view with the projection of the game.
    fn frame_view(&self, scene: &SceneView, projection: &[f32; 16]) -> view::View {
        let eye = scene.eye.map(|v| v as f32);
        // The depth convention of the world view (`nirender_wgpu::depth`): the matrices that
        // go to the GPU.
        let projection = &nirender_wgpu::depth::gpu_projection(projection);
        let view_projection = multiply(&scene.view, projection);
        let relative = view::relative(&scene.view, projection, eye);
        let facts = ViewFacts::of(scene, self.environment.as_ref(), self.facts);
        // The fog: from the game with this frame, or the linear fog of the settings.
        let fog = match facts.fog {
            Some(ranges) => [ranges.exp_start, ranges.exp_divisor, ranges.near_start, ranges.near_end],
            None => [0.0, 1.0, self.settings_fog.0, self.settings_fog.1],
        };
        let sun = scene.sun_direction.unwrap_or([0.0, 0.0, -1.0]);
        let light = LightFacts::of(&SceneLight::of(scene));
        let (sun_color, ambient) = (light.land_sun, light.lit_ambient);
        let mut scattering = [[0.0f32; 4]; 5];
        if let Some(e) = self.environment.filter(|e| view_scattering(e, scene.like_exterior)) {
            let ScatteringNumbers { sky, altitude } = ScatteringNumbers::of(&e);
            scattering = [
                [e.sun_pos[0], e.sun_pos[1], e.sun_pos[2], e.nice_weather],
                [sky[0], sky[1], sky[2], 1.0],
                [e.outscatter[0], e.outscatter[1], e.outscatter[2], 0.0],
                [e.inscatter[0], e.inscatter[1], e.inscatter[2], 0.0],
                [altitude[0], altitude[1], altitude[2], 0.0],
            ];
        }
        view::View {
            view_projection,
            eye: [eye[0], eye[1], eye[2], 0.0],
            fog_color: facts.view_far_fog,
            fog,
            flags: [
                facts.view_exponential_fog as u32 as f32,
                0.0,
                0.0,
                self.environment.map_or(-1.0, |e| e.sea_plane()),
            ],
            sun_direction: [sun[0], sun[1], sun[2], 0.0],
            sun_color: [sun_color[0], sun_color[1], sun_color[2], 0.0],
            ambient: [ambient[0], ambient[1], ambient[2], 0.0],
            sun_pos: scattering[0],
            sky: scattering[1],
            outscatter: scattering[2],
            inscatter: scattering[3],
            sun_altitude: scattering[4],
            relative,
            debug: view::fog_view_lane(self.debug_view.fog(), self.debug_view.glow()),
            camera_z: [scene.view[2], scene.view[6], scene.view[10], 0.0],
        }
    }

    /// What the surfaces of water volumes need: as `water_frame`, in a cell without water too.
    fn volume_frame(&self, scene: &SceneView) -> Result<WaterFrame, Skip> {
        self.water_frame_of(scene, self.plan.volumes)
    }

    fn water_frame_of(&self, scene: &SceneView, skip: Option<Skip>) -> Result<WaterFrame, Skip> {
        if let Some(reason) = skip {
            return Err(reason);
        }
        let e = self.environment.ok_or(part::NO_ENVIRONMENT)?;
        let view = ViewFacts::of(scene, Some(&e), self.facts);
        let fog_color_far = view.water_far_fog.ok_or(part::NO_ENVIRONMENT)?;
        // The draws of the game end at the fog end of an interior, and under the water: the
        // plane ends there too (the clip plane of `renderStageWater`). With distant land off
        // they end at the far plane of the game, its view range: Direct3D 9 moves that plane
        // out to the draw distance only with distant land.
        let underwater = e.flags & environment_flag::UNDER_WATER != 0;
        let view_end = if self.interior || underwater {
            Some(self.interior_fog_end)
        } else if !self.facts.on {
            Some(e.near_view_range)
        } else {
            None
        };
        if !scene.like_exterior {
            // A plain interior cell: no sun on the water (`sunPos` is straight down and
            // `sunVis` 0 on Direct3D 9), the sky colour and the far fog colour are the
            // colour of the horizon of the game (its fog colour), no scattering.
            let [red, green, blue, _] = view.near_fog;
            return Ok(WaterFrame {
                water_level: e.surface_level(),
                mirror_level: e.surface_level(),
                underwater,
                like_exterior: false,
                time: e.time,
                sun_pos: [0.0, 0.0, -1.0],
                sun_vis: 0.0,
                sun_color: view.sun_raw,
                sky_color: [red, green, blue],
                fog_color_far,
                nice_weather: 0.0,
                wind: e.wind,
                draw_distance: self.draw_distance,
                land_projection: self.land_projection(scene),
                camera_dry: e.flags & environment_flag::CAMERA_DRY != 0,
                view_end,
                wave_height: self.wave_height_of_frame(),
                blur_reflections: self.blur_reflections,
                blur_contact: self.blur_contact,
                blur_tune: self.tunables.blur(),
            });
        }
        let sun_pos = e.sun_pos;
        Ok(WaterFrame {
            water_level: e.surface_level(),
            mirror_level: e.surface_level(),
            underwater,
            like_exterior: true,
            time: e.time,
            sun_pos,
            sun_vis: e.sun_vis,
            sun_color: LightFacts::of(&SceneLight::of(scene)).grass_sun,
            sky_color: e.sky_col,
            fog_color_far,
            nice_weather: e.nice_weather,
            wind: e.wind,
            draw_distance: self.draw_distance,
            land_projection: self.land_projection(scene),
            camera_dry: e.flags & environment_flag::CAMERA_DRY != 0,
            view_end,
            wave_height: self.wave_height_of_frame(),
            blur_reflections: self.blur_reflections,
            blur_contact: self.blur_contact,
            blur_tune: self.tunables.blur(),
        })
    }

    /// The wave height for the water of the frame, when the dynamic waves run.
    fn wave_height_of_frame(&self) -> Option<f32> {
        (self.ripples_enabled && self.ripples.is_some()).then_some(self.wave_height)
    }

    /// The values of the sky of MGE XE, in a frame that has it ([`sky_scattering`]).
    fn sky(&mut self, scene: &SceneView) -> Option<[[f32; 4]; 8]> {
        let environment = self.environment.filter(|e| sky_scattering(e, self.facts))?;
        let light = LightFacts::of(&SceneLight::of(scene));
        Some(environment.sky(&light, scene.eye.map(|v| v as f32)))
    }

    /// The light for each pixel, by the setting `distant_land.per_pixel_lighting` and its
    /// mode, with the numbers of the weather for the sun and the ambient light.
    /// Takes the settings record over the values of mgeXE.toml when a new one came: the
    /// feature flags, the lighting mode, the HDR reaction speed, the draw distance and the
    /// ends of the static tiers. The distant land stays off when its data was not loaded
    /// at the start. The sizes of the static tiers are for the load only, as on Direct3D 9
    /// (`classifyStaticComponent` runs when the statics load). The dynamic waves, their
    /// wave height, the strength of the caustics, the interior fog end (where the water
    /// plane ends in an interior and under the water), the shadow casters and the look (the end of
    /// the lights, the tone curve, the water's) are followed too.
    fn apply_settings(&mut self) {
        let Some(settings) = self.settings else { return };
        if self.settings_applied == Some(settings) {
            return;
        }
        let before = self.settings_applied;
        self.settings_applied = Some(settings);
        let loaded = self.gpu.is_some() || self.loading.is_some();
        self.take_settings(&settings, loaded);
        let mut changes = Settings::changed_flags(before, settings);
        if before.map_or(true, |b| b.per_pixel_mode != settings.per_pixel_mode) {
            changes.push(format!(
                "light for each pixel in {}",
                if settings.per_pixel_mode == 1 {
                    "the interiors only"
                } else {
                    "each cell"
                }
            ));
        }
        if before.map_or(true, |b| b.hdr_reaction_speed != settings.hdr_reaction_speed) {
            changes.push(format!("HDR reaction {} s", settings.hdr_reaction_speed));
        }
        if before.is_none_or(|b| b.shadow_actor_distance != settings.shadow_actor_distance) {
            changes.push(format!("the characters' shadows to {} units", settings.shadow_actor_distance));
        }
        if before.is_none_or(|b| b.shadow_casters != settings.shadow_casters) {
            self.casters_to_report = true;
            let state = |bit: u32| if settings.shadow_casters & bit != 0 { "on" } else { "off" };
            changes.push(format!(
                "shadow casters: characters {}, objects {}, terrain {}",
                state(SHADOW_CASTS_CHARACTERS),
                state(SHADOW_CASTS_OBJECTS),
                state(SHADOW_CASTS_TERRAIN)
            ));
        }
        if before.is_some_and(|b| {
            (b.water_caustics, b.water_wave_height) != (settings.water_caustics, settings.water_wave_height)
        }) {
            changes.push(format!(
                "caustics {}, wave height {}",
                settings.water_caustics, settings.water_wave_height
            ));
        }
        if before.is_some_and(|b| b.light_fade != settings.light_fade) {
            changes.push(format!("the lights' end at {} times the radius", settings.light_fade));
        }
        if before.is_some_and(|b| {
            (b.water_look, b.volume_reflection_cells) != (settings.water_look, settings.volume_reflection_cells)
        }) {
            changes.push(format!(
                "water look {:#x}, volumes reflect to {} cells",
                settings.water_look, settings.volume_reflection_cells
            ));
        }
        if before.is_some_and(|b| b.grass_distance != settings.grass_distance) {
            changes.push(format!("grass to {} view ranges", settings.grass_distance));
        }
        let clearance = |s: Settings| (s.grass_clearance, s.grass_clearance_variation);
        if before.is_some_and(|b| clearance(b) != clearance(settings)) {
            let (units, variation) = clearance(settings);
            changes.push(format!("grass clearance {units} units, variation {variation}"));
        }
        if before.is_some_and(|b| b.tone_curve != settings.tone_curve) {
            changes.push(format!("tone curve {:?}", self.tone_wanted));
        }
        if before.is_some_and(|b| b.interior_fog_end != settings.interior_fog_end) {
            changes.push(format!("interior fog end {:.3} cells", settings.interior_fog_end));
        }
        let told = self.settings_told_distance;
        if (settings.draw_distance - told.0).abs() >= 0.25 || (settings.very_far_static_end - told.1).abs() >= 0.25 {
            self.settings_told_distance = (settings.draw_distance, settings.very_far_static_end);
            changes.push(format!(
                "draw distance {:.2} cells, static ends {:.2} {:.2} {:.2}",
                settings.draw_distance, settings.near_static_end, settings.far_static_end, settings.very_far_static_end
            ));
        }
        if !changes.is_empty() {
            println!("settings: {}", changes.join(", "));
        }
    }

    /// The values of a settings record: the one conversion for mgeXE.toml ([`Settings::of`]) and
    /// for each record. `loaded`: the data of the distant land is loaded or loads.
    fn take_settings(&mut self, settings: &Settings, loaded: bool) {
        let on = |flag: u32| settings.flags & flag != 0;
        // The lights view, as `mge.render.lightDebug` sets it.
        self.debug_view.settings_word(settings.debug);
        self.enabled = on(USE_DISTANT_LAND) && loaded;
        self.water_on = on(USE_DISTANT_LAND) || on(USE_DISTANT_WATER);
        self.shadows_enabled = on(USE_SHADOWS);
        self.shadow_casters = settings.shadow_casters & SHADOW_CASTS_ALL;
        self.actor_distance = settings.shadow_actor_distance;
        if settings.grass_distance.is_finite() {
            self.grass_distance = settings.grass_distance.max(1.0);
        }
        if settings.grass_clearance.is_finite() && settings.grass_clearance_variation.is_finite() {
            self.grass_clearance = (
                settings.grass_clearance.max(0.0),
                settings.grass_clearance_variation.clamp(0.0, 1.0),
            );
        }
        if let Some(statics) = self.statics.as_mut() {
            statics.set_grass_clearance(self.grass_clearance);
        }
        if settings.light_fade.is_finite() {
            self.per_pixel.fade = settings.light_fade.max(0.0);
        }
        self.take_tone_curve(settings.tone_curve);
        let look = |bit: u32| settings.water_look & bit != 0;
        self.blur_contact = look(LOOK_BLUR_CONTACT);
        self.volume_shadows = look(LOOK_VOLUME_SHADOWS);
        self.volume_point_lights = look(LOOK_VOLUME_LIGHTS);
        self.volume_caustics = look(LOOK_VOLUME_CAUSTICS);
        self.weather_glows = look(LOOK_WEATHER_GLOWS);
        if settings.volume_reflection_cells.is_finite() {
            self.volume_reflect_cells = settings.volume_reflection_cells.max(0.0);
        }
        self.post_enabled = on(USE_HW_SHADER);
        self.per_pixel.on = on(USE_FFESHADER);
        self.per_pixel.interiors_only = settings.per_pixel_mode == 1;
        self.hdr_reaction = settings.hdr_reaction_speed;
        self.ripples_enabled = on(DYNAMIC_RIPPLES);
        self.blur_reflections = on(BLUR_REFLECTIONS);
        self.reflect_land = on(REFLECTIVE_WATER);
        self.reflect_statics = on(REFLECT_NEAR);
        self.reflect_sky = on(REFLECT_SKY);
        self.reflect_interior = on(REFLECT_INTERIOR);
        if settings.water_wave_height.is_finite() {
            self.wave_height = settings.water_wave_height.clamp(0.0, 250.0);
        }
        if settings.water_caustics.is_finite() {
            self.caustics_intensity = settings.water_caustics.clamp(0.0, 100.0);
        }
        if settings.interior_fog_end.is_finite() && settings.interior_fog_end > 0.0 {
            self.interior_fog_end = settings.interior_fog_end * CELL;
        }
        if let Some(post) = self.post.as_mut() {
            post.set_hdr(on(USE_HDR), settings.hdr_reaction_speed);
        }
        if let Some(statics) = self.statics.as_mut() {
            statics.set_enabled(on(USE_DISTANT_STATICS), on(USE_GRASS));
        }
        // The distances, in cells in the record. A number that is not a distance (not
        // finite, or not above 0) keeps the value before.
        let distance = |cells: f32, before: f32| {
            if cells.is_finite() && cells > 0.0 {
                cells * CELL
            } else {
                before
            }
        };
        self.draw_distance = distance(settings.draw_distance, self.draw_distance);
        self.near_static_end = distance(settings.near_static_end, self.near_static_end);
        if let Some(statics) = self.statics.as_mut() {
            statics.set_distances(
                self.draw_distance,
                [
                    settings.near_static_end,
                    settings.far_static_end,
                    settings.very_far_static_end,
                ]
                .map(|cells| (cells.is_finite() && cells > 0.0).then_some(cells * CELL)),
            );
        }
    }

    /// Takes the tone curve of a record. A curve at the end of the frame gives way to another at
    /// once. "mge" is in the text of the world shader: a change to or from it comes with the next
    /// frame ([`DistantLand::take_tone_mode`]).
    fn take_tone_curve(&mut self, value: u32) {
        let Some(curve) = mge_config::ToneCurve::from_runtime(value) else {
            return;
        };
        self.tone_wanted = curve;
        if tones_at_end(curve) == tones_at_end(self.tone_curve) {
            self.set_tone_curve(curve);
        }
    }

    fn set_tone_curve(&mut self, curve: mge_config::ToneCurve) {
        if curve != self.tone_curve {
            self.tone_curve = curve;
            // Its pipeline holds the curve. The chain takes it in `frame` (`Post::set_tone`).
            self.tone_end = None;
            // The picture kept under a menu has the curve from before.
            self.menu_kept = false;
        }
    }

    /// Takes the wanted curve between two frames. True when the tone mode changed with it: the
    /// world shader needs its new text.
    fn take_tone_mode(&mut self) -> bool {
        let changed = tones_at_end(self.tone_wanted) != tones_at_end(self.tone_curve);
        self.set_tone_curve(self.tone_wanted);
        self.tone_changed |= changed;
        changed
    }

    /// Makes the pipelines whose store follows the tone mode again
    /// (`nirender_wgpu::keeps_above_1_constant`): the statics with the grass, the land and the
    /// distant lights now, the water and the blend when a frame next needs them.
    fn renew_tone_pipelines(&mut self, scene: &SceneView) {
        self.drop_water_for_reload();
        self.blend = None;
        if let Some(statics) = self.statics.as_mut() {
            statics.reload_pipelines(scene);
        }
        self.reload_land(scene);
        if let (Some(lights), Some(views)) = (self.lights.as_mut(), self.view_binding.as_ref()) {
            lights.reload_pipelines(scene, &views.layout);
        }
    }

    /// The end of the frame's fog: the game's with the frame, or the settings'.
    fn fog_end(&self) -> f32 {
        self.environment.map_or(self.settings_fog.1, |e| e.fog_end)
    }

    /// The camera is under the water in this frame.
    fn under_water(&self) -> bool {
        self.environment.is_some_and(|e| e.flags & environment_flag::UNDER_WATER != 0)
    }

    /// Frees all the sets of a spare that no call has used for [`view::SPARE_IDLE_FRAMES`] frames:
    /// the view groups, the statics, the glows, the grass and the post state (D82 caps, design B).
    /// Once in a frame, from the first world draw.
    fn free_idle_spares(&mut self, frame: u64) {
        for set in self.tier_views.idle_spares(frame) {
            self.free_sets(set);
            self.post_spares_freed += 1;
        }
    }

    /// Drops every part that the set `set` of the views of their own has: the two view groups, the
    /// statics set with its cull buffers and its grass set, the glow set (index `set` + 1; 0 is
    /// the main view's) and the post state.
    fn release_parts(&mut self, set: usize) {
        for part in view::SetPart::ALL {
            match part {
                view::SetPart::ViewGroups => {
                    if let Some(views) = self.view_binding.as_mut() {
                        views.release_set(set);
                    }
                    if let Some(statics) = self.statics.as_mut() {
                        statics.release_view_groups(set);
                    }
                }
                view::SetPart::Statics => {
                    if let Some(statics) = self.statics.as_mut() {
                        statics.release_view_set(set);
                    }
                }
                view::SetPart::Grass => {
                    if let Some(statics) = self.statics.as_mut() {
                        statics.release_grass_set(set);
                    }
                }
                view::SetPart::Glows => {
                    if let Some(lights) = self.lights.as_mut() {
                        lights.release_set(set + 1);
                    }
                }
                view::SetPart::Post => {
                    if let Some(state) = self.post_places.get_mut(set) {
                        *state = None;
                    }
                }
            }
        }
    }

    /// Frees the set `set` whole, and lets the views make new sets again if an out-of-memory
    /// error held them.
    fn free_sets(&mut self, set: usize) {
        self.release_parts(set);
        self.views_budget_sample = None;
        self.tier_views.freed();
    }

    /// The bytes of GPU memory that the sets of the views of their own have now: the cull
    /// buffers and the grass sets of the statics, the glow sets, and the post states. Counted
    /// from the sets that exist, so a free, a drop at a change of the holder, a remake of a post
    /// pool at a new size and a remake of the cull buffers for another world space all show.
    fn views_live_bytes(&self) -> u64 {
        self.statics.as_ref().map_or(0, statics::Statics::views_bytes)
            + self.lights.as_ref().map_or(0, distant_lights::DistantLights::views_bytes)
            + self.post_places.iter().flatten().map(post::PostView::bytes).sum::<u64>()
    }

    /// The size rule for `wanted` more bytes for the views of their own: false (and counted)
    /// while the views are held after an out-of-memory error, or when the bytes that exist plus
    /// these are above the budget of the views. The budget is sampled from the memory heap
    /// every half second.
    fn admit_views(&mut self, device: &wgpu::Device, wanted: u64) -> bool {
        let live = self.views_live_bytes();
        self.tier_views.note_live(live);
        let heap = match self.views_budget_sample {
            Some((at, heap)) if at.elapsed() < VIEWS_BUDGET_PERIOD => heap,
            _ => {
                let heap = nirender_wgpu::gpu::memory_budget(device);
                self.views_budget_sample = Some((Instant::now(), heap));
                heap
            }
        };
        let budget = view::views_budget(heap, live);
        let admitted = self.tier_views.admit(live, wanted, budget);
        if !admitted && self.views_refusal_lines < 12 {
            self.views_refusal_lines += 1;
            println!(
                "distant land: a set of the views of their own is refused: {:.2} MB wanted, {:.2} MB exist, the budget is {:.2} MB{}",
                wanted as f64 / 1e6,
                live as f64 / 1e6,
                budget as f64 / 1e6,
                if self.tier_views.held() {
                    " (held after an out-of-memory error)"
                } else {
                    ""
                }
            );
        }
        admitted
    }

    /// Makes something of the views of their own (a part of the set `set`): the size rule for
    /// `wanted` bytes, then `make` inside an out-of-memory scope. `None` when the rule refuses, or
    /// when the scope caught an error: the parts of the set are then dropped, the creation is
    /// counted, and no new set is made until one is freed.
    fn make_for_set<T>(
        &mut self,
        device: &wgpu::Device,
        set: usize,
        wanted: u64,
        make: impl FnOnce(&mut DistantLand) -> T,
    ) -> Result<T, Skip> {
        if !self.admit_views(device, wanted) {
            return Err(SIZE_RULE);
        }
        let made = view::within_scope(&mut view::DeviceScope::new(device), || make(self));
        // The heap's use has changed: the next sample is a new one.
        self.views_budget_sample = None;
        if made.is_none() {
            self.tier_views.creation_failed();
            self.release_parts(set);
            println!(
                "distant land: a part of the set {set} of the views of their own could not be made: out of memory ({:.2} MB wanted); no new set is made until one is freed",
                wanted as f64 / 1e6
            );
        }
        made.ok_or(OUT_OF_MEMORY)
    }

    /// Makes the two view groups of the set `k` when they are not there. Answers why the call must
    /// draw without them.
    fn ensure_view_groups(&mut self, scene: &SceneView, k: usize) -> Result<(), Skip> {
        let present = self
            .view_binding
            .as_ref()
            .is_some_and(|views| views.group(view::tier(k)).is_some() && views.group(view::tier_game(k)).is_some());
        if present {
            return Ok(());
        }
        let device = scene.device;
        self.make_for_set(device, k, 2 * size_of::<view::View>() as u64, |land| {
            let (Some(views), Some(light)) = (land.view_binding.as_mut(), land.light_binding.as_ref()) else {
                return Err(part::NOT_MADE);
            };
            if !views.ensure_set(device, light, k) {
                return Err("the view groups of the set could not be made");
            }
            if let Some(statics) = land.statics.as_mut() {
                statics.set_view_set(views, k);
            }
            Ok(())
        })?
    }

    /// Makes the statics sets of the set `k` (the cull buffers, the uniforms and the group of
    /// group 1) when they are not there. False when the call must draw without them.
    fn ensure_statics_set(&mut self, scene: &SceneView, k: usize) -> Result<(), Skip> {
        let Some(wanted) = self.statics.as_ref().map(|statics| statics.view_set_bytes_needed(k)) else {
            return Err(NO_STATICS);
        };
        if wanted == 0 {
            return Ok(());
        }
        let device = scene.device;
        match self.make_for_set(device, k, wanted, |land| {
            land.statics.as_mut().and_then(|statics| statics.ensure_view_set(device, k))
        }) {
            Ok(Some(made)) => {
                println!(
                    "distant land: the statics set of place {} is made: {:.2} MB for its cull buffers ({:.2} MB in all for the views of their own)",
                    k,
                    made as f64 / 1e6,
                    (self.tier_views.bytes + made) as f64 / 1e6
                );
                self.tier_views.bytes += made;
                Ok(())
            }
            Ok(None) => Err("the statics cannot draw the set (off, failed, no catalog, no world space, no GPU cull)"),
            Err(reason) => Err(reason),
        }
    }

    /// Makes the glow set of the set `k` when it is not there: the buffers of the glows and of the
    /// smoke. The error is the reason when the call must draw without glows and smoke.
    fn ensure_glow_set(&mut self, scene: &SceneView, k: usize) -> Result<(), Skip> {
        let Some(lights) = self.lights.as_ref().filter(|lights| lights.has_sprites()) else {
            return Err(part::NO_LIGHTS);
        };
        if lights.has_set(k + 1) {
            return Ok(());
        }
        let (wanted, device) = (lights.next_set_bytes(), scene.device);
        match self.make_for_set(device, k, wanted, |land| {
            land.lights.as_mut().map_or(0, |lights| lights.ensure_set(device, k + 1))
        }) {
            Ok(made) => {
                println!(
                    "distant land: the glow set of place {} is made: {:.2} MB ({:.2} MB in all for the views of their own)",
                    k,
                    made as f64 / 1e6,
                    (self.tier_views.bytes + made) as f64 / 1e6
                );
                self.tier_views.bytes += made;
                Ok(())
            }
            Err(reason) => Err(reason),
        }
    }

    /// Makes the grass set of the set `k` when it is not there. The error is the reason when the
    /// call must draw without grass.
    fn ensure_grass_set(&mut self, scene: &SceneView, k: usize) -> Result<(), Skip> {
        let Some(wanted) = self.statics.as_ref().map(|statics| statics.grass_set_bytes_needed(k)) else {
            return Err(NO_STATICS);
        };
        if wanted == 0 {
            return Ok(());
        }
        let device = scene.device;
        match self.make_for_set(device, k, wanted, |land| {
            land.statics.as_mut().map_or(0, |statics| statics.ensure_grass_set(device, k))
        }) {
            Ok(made) => {
                println!(
                    "distant land: the grass set of place {} is made: {:.2} MB ({:.2} MB in all for the views of their own)",
                    k,
                    made as f64 / 1e6,
                    (self.tier_views.bytes + made) as f64 / 1e6
                );
                self.tier_views.bytes += made;
                Ok(())
            }
            Err(reason) => Err(reason),
        }
    }

    /// Logs the first changes of the view slot that holds a place of the views of their own.
    fn note_place_holder(&mut self, place: usize, slot: u32) {
        if self.tier_views.note_holder(place, slot) {
            // A new holder starts with a new pool: the old one holds the last picture's output.
            if self.post_places.get_mut(place).and_then(Option::take).is_some() {
                self.tier_views.freed();
            }
            if self.tier_views.holder_changes <= 12 {
                println!(
                    "distant land: place {place} is held by view slot {slot} (change {})",
                    self.tier_views.holder_changes
                );
            }
        }
    }

    /// The values of the points of light for a view: `eye` has the view range of the game in w,
    /// `planes` and `projection` are the view's (the land's projection). The points fade in over
    /// the game's blend ([`distant_lights::fade_band`]); their strength has the darkness of the
    /// frame ([`lamp_grid::point_darkness`]).
    fn glow_frame(
        &self,
        scene: &SceneView,
        eye: [f32; 4],
        planes: [[f32; 4]; 6],
        projection: &[f32; 16],
    ) -> distant_lights::GlowFrame {
        distant_lights::GlowFrame {
            eye,
            planes,
            fade: distant_lights::fade_band(eye[3]),
            draw_distance: self.draw_distance,
            screen: [
                scene.target_size.0 as f32,
                scene.target_size.1 as f32,
                projection[5] * scene.target_size.1 as f32 * 0.5,
            ],
            point: [
                self.tunables.get(tunables::POINT_SIZE),
                self.tunables.get(tunables::POINT_STRENGTH) * self.darkness.points,
                self.tunables.get(tunables::POINT_PIXELS),
                self.tunables.get(tunables::POINT_GLASS),
            ],
        }
    }

    /// The values of the smoke for a view: `eye` has the view range of the game in w, `planes`
    /// and `projection` are the view's (the land's projection). A column fades in over the game's
    /// blend by its source's distance ([`distant_lights::fade_band`]); the time is the
    /// simulation's ([`game_time`]), the wind the environment record's, the colour the frame's
    /// ([`DistantLand::smoke_ash`]).
    fn smoke_frame(&self, eye: [f32; 4], planes: [[f32; 4]; 6], projection: &[f32; 16]) -> distant_lights::SmokeFrame {
        distant_lights::SmokeFrame {
            eye,
            planes,
            fade: distant_lights::fade_band(eye[3]),
            draw_distance: self.draw_distance,
            time: game_time(self.environment, self.started),
            wind: self.environment.map_or([0.0; 2], |e| e.wind),
            clip: [projection[0], projection[5]],
            ash: self.smoke_ash,
            opacity: self.tunables.get(tunables::SMOKE_STRENGTH),
            rise: self.tunables.get(tunables::SMOKE_RISE),
            size: self.tunables.get(tunables::SMOKE_SIZE),
            drift: self.tunables.get(tunables::SMOKE_DRIFT),
        }
    }

    /// The kinds of sprites that `before_world` chose for the main view of this frame, in the
    /// order in which they draw.
    fn chosen_sprites(&self) -> impl Iterator<Item = Kind> + use<> {
        let chosen = self.sprites_chosen;
        Kind::ALL.into_iter().filter(move |kind| chosen[*kind as usize])
    }

    /// Chooses the sprites of `kind` for the set `set` of a view, on the GPU before the frame.
    fn choose_sprites(
        &self,
        kind: Kind,
        scene: &SceneView,
        eye: [f32; 4],
        planes: [[f32; 4]; 6],
        projection: &[f32; 16],
        set: usize,
    ) -> Result<(), Skip> {
        let lights = self.lights.as_ref().ok_or(part::NO_LIGHTS)?;
        let (block, frame) = match kind {
            Kind::Points => (
                &self.lit_block,
                SpriteFrame::Points(self.glow_frame(scene, eye, planes, projection)),
            ),
            Kind::Smoke => (
                &self.cell_block,
                SpriteFrame::Smoke(self.smoke_frame(eye, planes, projection)),
            ),
        };
        let block = block.as_ref().ok_or(part::NO_LAMPS_HERE)?;
        lights.prepare(scene, &frame, set, block)
    }

    /// Draws the `part` of the sprites of `kind` that [`DistantLand::choose_sprites`] chose for
    /// `set`, with the view group `view`, and notes the part. True when they drew.
    fn draw_sprites(
        &self,
        kind: Kind,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        view: &wgpu::BindGroup,
        set: usize,
        part: GlowPart,
    ) -> bool {
        let parts = sprite_parts(kind);
        let name = if part == GlowPart::InTheBlend {
            parts.blend
        } else {
            parts.draw
        };
        pass.push_debug_group(name);
        let drawn = match self.lights.as_ref() {
            Some(lights) => lights.draw(kind, pass, view, set, scene.samples, part),
            None => Err(part::NO_LIGHTS),
        };
        pass.pop_debug_group();
        let drew = drawn.is_ok();
        pass_report::note_result(name, drawn);
        drew
    }

    /// How much of the night there is: the environment record's night of the hour; before the
    /// first record, from the colour of the sun.
    fn night(&self, scene: &SceneView) -> f32 {
        self.environment
            .map_or_else(|| distant_lights::night_of(scene.sun_color), |e| e.night)
    }

    /// The values of the grass for a view: the camera, the light of the game, the wind and the
    /// shadow map of the frame. A view of its own takes the shadow off.
    fn grass_frame(&self, scene: &SceneView) -> statics::GrassFrame {
        let eye = scene.eye.map(|v| v as f32);
        let environment = self.environment;
        // The shadow of the ground (`shadow_sun`) takes the same sun.
        let light = LightFacts::of(&SceneLight::of(scene));
        let (sun_color, ambient) = (light.grass_sun, light.lit_ambient);
        statics::GrassFrame {
            // The view range of the game is the end of the grass.
            eye: [
                eye[0],
                eye[1],
                eye[2],
                environment.map_or(DEFAULT_NEAR_VIEW_RANGE, |e| e.near_view_range),
            ],
            // The grass has the linear fog of the near cells (in the game view), with their
            // fog colour.
            fog_color: ViewFacts::of(scene, environment.as_ref(), self.facts).near_fog,
            // The light of the sun of the game, also in a frame without its direction (the
            // land then has none).
            sun_color: [sun_color[0], sun_color[1], sun_color[2], 0.0],
            ambient: [ambient[0], ambient[1], ambient[2], 0.0],
            wind: environment.map_or([0.0; 4], |e| [e.wind[0], e.wind[1], e.time, 0.0]),
            foot: environment.map_or([0.0; 4], |e| {
                [e.foot_pos[0], e.foot_pos[1], e.foot_pos[2], e.foot_valid as f32]
            }),
            planes: nirender_wgpu::view_planes(&scene.view, &scene.projection),
            end: {
                let near = environment.map_or(DEFAULT_NEAR_VIEW_RANGE, |e| e.near_view_range);
                // Not past the distant land, which has the ground under it.
                (near * self.grass_distance).min(self.draw_distance).max(near)
            },
            past: None,
            // The shadow map of the frame (an exterior or a cell like one, with shadows on),
            // as `renderGrassInst` of the Direct3D 9 path.
            shadow: self
                .shadow
                .as_ref()
                .filter(|_| self.shadow_in_frame)
                .map(|shadow| statics::GrassShadow {
                    map: shadow.map_view.clone(),
                    receiver: shadow.receiver(scene.eye, [scene.view[2], scene.view[6], scene.view[10]]),
                    sun_vis: environment.map_or(0.0, |e| e.sun_vis),
                    day: self.shadow_day,
                    above_sea: eye[2] > environment.map_or(-1.0, |e| e.sea_plane()),
                    edge: self.tunables.get(tunables::GRASS_SHADOW) > 1.5,
                    history: self.temporal_frame.as_ref().and_then(|frame| frame.receivers.clone()),
                })
                .filter(|_| self.tunables.get(tunables::GRASS_SHADOW) > 0.5),
            shadow_values: self.core_mods.shadow_values(),
        }
    }

    /// The bits of `counts.w` that `shade` sets for a draw with these facts, all of
    /// [`nirender_wgpu::draw_bits::EXTENSION_OWN`]: [`SHADED_BIT`] the extension shades,
    /// [`UNDER_WATER_BITS`] a draw that adds under water, [`SHADE_LIGHTS_BIT`] and
    /// [`PER_PIXEL_BIT`] the light for each pixel, [`SUN_SHADOW_BIT`] the sun's shadow,
    /// [`SUN_SHADOW_ALPHA_BIT`] the shadow takes the alpha, [`GAME_LIGHTS_BIT`] the game's lights
    /// with MGE XE's fade (not the original lights), [`PBR_BRIGHT_BIT`] the bright light of the PBR
    /// path. A particle system with the light of the original engine
    /// ([`DistantLand::takes_engine_light`]) has none of the light for each pixel and the game's
    /// lights. The renderer adds its own [`nirender_wgpu::NO_LIGHTS_BIT`] after `shade` for a draw
    /// lit for each pixel with no lights.
    fn shade_flags(&self, facts: &DrawFacts) -> u32 {
        // A draw that adds to the picture (a glow, a spell, a bug) under water: its light goes
        // to the colour of the water with the distance, and the fog adds no colour to it.
        let adds = facts.adds_to_picture();
        let mut bits = 0;
        if adds && self.under_water() {
            bits |= SHADED_BIT | UNDER_WATER_BITS;
        }
        if self.shade.is_none() && !(self.shadow.is_some() && self.shadow_in_frame) {
            return bits;
        }
        if self.shadow_sun(facts).is_some() {
            bits |= SHADED_BIT | SUN_SHADOW_BIT;
            if shadow_takes_alpha(facts) {
                bits |= SUN_SHADOW_ALPHA_BIT;
            }
        }
        let Some(p) = self.shade.filter(|_| !self.takes_engine_light(facts)) else {
            return bits | SHADED_BIT;
        };
        bits |= SHADE_LIGHTS_BIT | PER_PIXEL_BIT;
        if !p.original {
            bits |= GAME_LIGHTS_BIT;
        }
        if p.bright {
            bits |= PBR_BRIGHT_BIT;
        }
        bits | SHADED_BIT
    }

    /// The light of a frame, chosen one time at its start: the light for each pixel, and
    /// whether the particle systems take the light of the original engine in its place
    /// (`distant_land.per_pixel_particles` false, or the tune [`tunables::PARTICLES`] 0).
    /// Without the light for each pixel they do not, and nothing changes.
    fn choose_light(&mut self) {
        self.shade = self.per_pixel();
        self.engine_particles = self.shade.is_some() && self.tunables.get(tunables::PARTICLES) < 0.5;
    }

    /// True when a draw takes the light of the original engine in place of the light for each
    /// pixel: the light at its vertices, kept between 0 and 1, each texture stage kept between
    /// 0 and 1, and no tone curve. In a frame that has it ([`DistantLand::choose_light`]), these
    /// are the particle systems, lit or not and with any blend, but for those of the sky's
    /// classes.
    fn takes_engine_light(&self, facts: &DrawFacts) -> bool {
        self.engine_particles && facts.particles && !sky_class(facts.class)
    }

    /// [`DrawData::extension`] 5 and 7 of a draw with these facts: the sun for its shadow, its
    /// direction and the light it gives, as shadowSunEstimate takes it. The sun is the scene's (the weather's sky light), so the
    /// lights of a draw do not change the shadow. A scene without a sun gives no shadow.
    fn shadow_sun(&self, facts: &DrawFacts) -> Option<([f32; 4], [f32; 4])> {
        let shadows = self.shadow.is_some() && self.shadow_in_frame;
        if !shadows || !takes_sun_shadow(facts) {
            return None;
        }
        let (d, diffuse) = self.scene_sun?;
        let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-12);
        let sun_vis = self.environment.map_or(0.0, |e| e.sun_vis);
        let light = shadow::sun_light([diffuse[0], diffuse[1], diffuse[2]], sun_vis, self.shadow_day);
        Some(([d[0] / length, d[1] / length, d[2] / length, 0.0], [light, 0.0, 0.0, 0.0]))
    }

    /// The fade of a near light in the cell, which a distant lamp takes too: the number of
    /// radii where a light ends, 0 when the light for each pixel is not on in the cell or the
    /// fade is off (the page, section 2.2).
    fn lamp_fade(&self, interior: bool) -> f32 {
        if self.per_pixel.active(interior) {
            self.per_pixel.fade
        } else {
            0.0
        }
    }

    /// A distant lamp is packed as MGE XE on Direct3D 9 packs a near light when the near lights
    /// of the cell are (`distant_land.per_pixel_original_lights`).
    fn lamp_original(&self, interior: bool) -> bool {
        self.per_pixel.active(interior) && self.per_pixel.original
    }

    /// Why the sprites of `kind` draw nothing in a view, or nothing.
    fn sprite_skip(&self, kind: Kind) -> Option<Skip> {
        if self.debug_view.fog() {
            return Some(debug_view::FOG_VIEW_OUT);
        }
        match kind {
            Kind::Points => self.glows_skip(),
            Kind::Smoke => self.smoke_skip(),
        }
    }

    /// Why the points of light of the distant lamps draw nothing in a view: left out, not dark
    /// ([`lamp_grid::point_darkness`] of the frame), no lamps for the cell (no block of the
    /// lights file for it, or its grid not made yet), or under water (the page, section 6).
    fn glows_skip(&self) -> Option<Skip> {
        if skipped("glows") {
            Some("left out by MGE_XE_SKIP")
        } else if self.darkness.points <= 0.0 {
            Some("not dark")
        } else if self.lit_block.is_none() {
            Some(part::NO_LAMPS_HERE)
        } else if self.under_water() {
            Some("under water")
        } else {
            None
        }
    }

    /// Why the frame has no distant smoke, or nothing. The smoke has no darkness rule: it shows
    /// at day and at night (the page, section 2.8).
    fn smoke_skip(&self) -> Option<Skip> {
        if skipped("smoke") {
            Some("left out by MGE_XE_SKIP")
        } else if self.tunables.get(tunables::SMOKE_STRENGTH) <= 0.0 {
            Some("off (the tunable lights.smoke.strength is 0)")
        } else if self.under_water() {
            Some("under water")
        } else {
            match (self.lights.as_ref(), self.cell_block.as_ref()) {
                (None, _) => Some(part::NO_LIGHTS),
                (_, None) => Some(part::NO_LAMPS_HERE),
                (Some(lights), Some(block)) => (!lights.has_smoke_in(block)).then_some(part::NO_SMOKE_HERE),
            }
        }
    }

    /// The darkness of the frame of `main_view`, from its sun and ambient light.
    fn frame_darkness(&self, main_view: &view::View) -> lamp_grid::Darkness {
        let sun_vis = self.environment.map_or(1.0, |e| e.sun_vis);
        let [r, g, b, _] = main_view.sun_color;
        let [ar, ag, ab, _] = main_view.ambient;
        lamp_grid::Darkness::of([r, g, b], sun_vis, [ar, ag, ab])
    }

    /// The strength of the distant lamps' light in the frame: by the gate of the frame's
    /// darkness ([`lamp_grid::darkness_gate`]) while the grid in use is of the cell's block of
    /// the lights file ([`lamp_grid::lamp_block_key`]); else 0: in an interior without distant
    /// lamps, and from a change of the block until the grid of the new block.
    fn lamp_strength(&self) -> f32 {
        if self.lit_block.is_none() || skipped("lamps") {
            return 0.0;
        }
        self.darkness.gate * self.tunables.get(tunables::LAMP_STRENGTH)
    }

    fn per_pixel(&self) -> Option<PerPixel> {
        self.per_pixel.active(self.interior).then_some(PerPixel {
            fade: self.per_pixel.fade,
            original: self.per_pixel.original,
            bright: self.pbr_bright,
        })
    }
}

#[cfg(test)]
mod tests;
