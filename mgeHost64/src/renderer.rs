//! The wgpu renderer mode of the helper (`runtime.renderer_wgpu`).
//!
//! The nirender plugin starts the helper with `--live <name>`. The crate `nirender_wgpu`
//! draws the stream of the game in the window of the game. This module adds what MGE XE
//! draws and the game does not: the distant land, its statics and grass, the water, the
//! shadows, the sky and the post shaders (the modules of this folder).
//!
//! In a game session with `automatic_rebuild` on, the loader thread first runs the startup
//! generation of the IPC host mode, so the files match the load order; the terrain and the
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
mod debug_view;
use debug_view::DebugView;
mod distant_lights;
mod facts;
use facts::{FrameFacts, LightFacts, ScatteringNumbers, ViewFacts, sky_scattering, view_scattering};
mod gpu_time;
mod lamp_grid;
mod lamp_values;
mod live_parts;
mod load_watch;
mod lua_shapes;
mod menu_keep;
mod post;
mod ripples;
mod shader_check;
mod shadow;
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
    TERRAIN_MATERIAL_FLAGS_FILE_NAME, TERRAIN_PATCH_ALBEDO_FILE_NAME, TerrainFile, load_terrain_file,
};
use mge_config::{ConfigDocument, FILE_NAME, ReflectionResolution};
use nirender_wgpu::pass_report::{self, Skip};
use nirender_wgpu::wgpu;

/// The skips of the post chain and of the views of their own that more than one place gives.
const NO_POST: Skip = "no post state";
const NO_STATICS: Skip = "no distant statics";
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
use nirender_wgpu::{
    Additions, DrawData, DrawFacts, DrawLights, Extension, FrameParameters, HostReadiness, LightData, PictureRequest,
    ReadingCall, Reads, Replay, SceneView, ShaderText, Status, TableShade,
};
use post::{Post, Variables};
use shadow::Shadow;
use water::{Water, WaterFrame};

/// The side of an exterior cell of the game, in the units of the game.
const CELL: f32 = 8192.0;
/// The near plane of the projection of the distant land.
const NEAR: f32 = 64.0;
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
/// the distant land, the water numbers and the interior fog end, as a mod can change them
/// while the game runs. The renderer starts with the values of mgeXE.toml and takes the
/// record over them. 4 bytes for each member, as in mged3d8device.cpp.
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
}

impl Settings {
    /// The version of the record that this build reads, the one `Deviceless::sendSettings`
    /// writes.
    const VERSION: u32 = 2;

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
const EXTENSION_FORMAT: u32 = 4;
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

#[cfg(test)]
mod frame_change_tests {
    use super::*;

    /// A frame that took subsets of the distant statics is not steady: the subsets can need
    /// buffers (W340: after a far teleport, 29 buffers in frames that counted as steady).
    #[test]
    fn a_frame_with_an_arrival_of_distant_statics_is_changed() {
        assert_eq!(frame_change(None, false, Some(statics::ARRIVAL)), Some(statics::ARRIVAL));
    }

    /// A frame that reserved the pools of a world space (residency "all") is not steady: the
    /// pools are new buffers.
    #[test]
    fn a_frame_that_reserved_the_pools_of_distant_statics_is_changed() {
        assert_eq!(
            frame_change(None, false, Some(statics::POOLS_RESERVED)),
            Some(statics::POOLS_RESERVED)
        );
    }

    /// The null: a frame with no changing record, no load and no change of the statics is
    /// steady.
    #[test]
    fn a_frame_without_records_loads_or_arrivals_is_steady() {
        assert_eq!(frame_change(None, false, None), None);
    }

    /// The first changing record names the frame, then the load, then the statics.
    #[test]
    fn a_record_names_the_frame_before_a_load_and_a_load_before_an_arrival() {
        assert_eq!(
            frame_change(Some("extension record settings"), true, Some(statics::ARRIVAL)),
            Some("extension record settings")
        );
        assert_eq!(
            frame_change(None, true, Some(statics::ARRIVAL)),
            Some("a load of distant land")
        );
    }

    /// The baseline gate counts the frames that an arrival changed first by this name
    /// (`tools/validate_retained.py`, `OBJECTS_ARRIVAL`): a new name needs the gate too.
    #[test]
    fn the_name_of_an_arrival_is_the_one_the_gate_reads() {
        assert_eq!(statics::ARRIVAL, "an arrival of distant statics");
    }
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
        "The parts of the wgpu renderer of MGE XE do not match.\n\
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
        // The 14 words of its version; another version needs its version word only.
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
        _ => "unknown",
    }
}

#[cfg(test)]
mod handshake_tests {
    use super::*;

    fn hello(version: u32, format: u32, build: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&format.to_le_bytes());
        let mut text = [0u8; HELLO_BUILD_ID_BYTES];
        text[..build.len()].copy_from_slice(build.as_bytes());
        bytes.extend_from_slice(&text);
        bytes
    }

    #[test]
    fn a_hello_of_this_format_gives_the_build_of_d3d8() {
        assert_eq!(
            hello_check(&hello(1, EXTENSION_FORMAT, "MGE-XE G7 Fork v0.21.0 846ed77")).unwrap(),
            "MGE-XE G7 Fork v0.21.0 846ed77"
        );
    }

    #[test]
    fn a_hello_of_another_format_is_refused_with_both_builds_named() {
        let message = hello_check(&hello(1, EXTENSION_FORMAT + 1, "MGE-XE G7 Fork v0.22.0 abcdef0")).unwrap_err();
        assert!(
            message.contains(&format!(
                "d3d8.dll (MGE-XE G7 Fork v0.22.0 abcdef0) writes the extension format {}",
                EXTENSION_FORMAT + 1
            )),
            "{message}"
        );
        assert!(
            message.contains(&format!(
                "numidium.exe ({}, {}) reads the extension format {EXTENSION_FORMAT}",
                nirender_wgpu::BUILD_ID,
                build_id()
            )),
            "{message}"
        );
        assert!(message.contains("one archive"), "{message}");
    }

    #[test]
    fn a_short_hello_and_a_missing_hello_are_refused() {
        assert!(hello_check(&[1, 0, 0, 0]).unwrap_err().contains("too short"));
        assert!(
            hello_check(&hello(0, EXTENSION_FORMAT, "x"))
                .unwrap_err()
                .contains("a hello record of version 0")
        );
        assert!(no_hello_text().contains("d3d8.dll (a build from before the handshake) sent no hello record"));
    }

    #[test]
    fn the_extension_format_of_the_cpp_is_the_one_of_this_build() {
        let header = include_str!("../../d3d8/cpp/mge/mgeversion.h");
        let define = header
            .lines()
            .find_map(|line| line.strip_prefix("#define MGE_EXTENSION_FORMAT "))
            .expect("mgeversion.h defines MGE_EXTENSION_FORMAT");
        assert_eq!(define.trim().parse::<u32>().unwrap(), EXTENSION_FORMAT);
    }

    #[test]
    fn an_unknown_id_is_named_once() {
        let mut seen = Vec::new();
        assert!(first_time(&mut seen, 99));
        assert!(!first_time(&mut seen, 99));
        assert!(first_time(&mut seen, 100));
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
    // they do not match the job of mgeXE.toml, as the IPC host mode does.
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
        if let Some(line) = debug_view::retired_switches_line(|name| nirender_wgpu::switches::text(name).is_some()) {
            println!("{line}");
        }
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

    /// The ambient light: the ambient sum of the scene and the ambient colour of the sun,
    /// times `multiplier`. A draw without a sun has a sun ambient of 0.
    fn ambient(&self, multiplier: f32) -> [f32; 3] {
        core::array::from_fn(|i| (self.ambient[i] + self.sun_ambient[i]) * multiplier)
    }

    /// The sun colour and the ambient light of the land and the statics. Without a sun in the
    /// draw, the sun colour is 0 and the ambient light is that of the scene only.
    fn land(&self, sun_mult: f32, ambient_mult: f32) -> ([f32; 3], [f32; 3]) {
        let sun_color = match self.sun_direction {
            Some(_) => self.sun_color.map(|c| c * sun_mult),
            None => [0.0; 3],
        };
        (sun_color, self.ambient(ambient_mult))
    }
}

#[cfg(test)]
mod scene_light_tests {
    use super::*;

    // Binary fractions: the sums and products below are exact in f32.
    const SUN_COLOR: [f32; 3] = [0.75, 0.625, 0.5];
    const SUN_AMBIENT: [f32; 3] = [0.25, 0.375, 0.5];

    /// A draw with the sun on: the sun colour times its multiplier, and the scene's ambient sum
    /// plus the sun's ambient, times the ambient multiplier.
    #[test]
    fn with_a_sun_the_land_has_the_sun_and_both_ambient_parts() {
        let light = SceneLight {
            sun_direction: Some([0.0, 0.6, -0.8]),
            sun_color: SUN_COLOR,
            sun_ambient: SUN_AMBIENT,
            ambient: [0.125; 3],
        };
        let (sun_color, ambient) = light.land(2.0, 0.5);
        assert_eq!(sun_color, [1.5, 1.25, 1.0]);
        assert_eq!(ambient, [0.1875, 0.25, 0.3125]);
    }

    /// A draw with the sun off and no ambient light (W23, the set s2 outdoors): the land is
    /// black before the fog, as the engine's own shapes are. Before, its ambient was 1.
    #[test]
    fn without_a_sun_and_without_an_ambient_light_the_land_has_no_light() {
        let light = SceneLight {
            sun_direction: None,
            sun_color: [0.0; 3],
            sun_ambient: [0.0; 3],
            ambient: [0.0; 3],
        };
        assert_eq!(light.land(1.0, 1.0), ([0.0; 3], [0.0; 3]));
    }

    /// A draw with the sun off and an ambient light: the land has that ambient light times the
    /// multiplier, and no sun colour, also when the scene still has a sun colour.
    #[test]
    fn without_a_sun_the_land_has_the_ambient_light_of_the_scene_only() {
        let light = SceneLight {
            sun_direction: None,
            sun_color: SUN_COLOR,
            sun_ambient: [0.0; 3],
            ambient: [0.25, 0.5, 0.75],
        };
        assert_eq!(light.land(1.0, 2.0), ([0.0; 3], [0.5, 1.0, 1.5]));
    }

    /// The grass and the post shaders take the same ambient light as the land.
    #[test]
    fn the_ambient_light_is_the_same_for_the_land_and_the_grass() {
        let light = SceneLight {
            sun_direction: Some([0.0, 0.0, -1.0]),
            sun_color: SUN_COLOR,
            sun_ambient: SUN_AMBIENT,
            ambient: [0.125, 0.25, 0.375],
        };
        assert_eq!(light.land(1.0, 0.75).1, light.ambient(0.75));
        assert_eq!(light.ambient(1.0), [0.375, 0.625, 0.875]);
    }
}

/// The time of the animated textures of the distant statics: the time of the simulation of
/// the game, as `ehTime` of the Direct3D 9 path, which stops in a menu; the time of this
/// program before the first environment record.
fn game_time(environment: Option<Environment>, started: Instant) -> f32 {
    environment.map_or_else(|| started.elapsed().as_secs_f32(), |e| e.time)
}

/// The startup generation of distant land, as the IPC host mode does it in `main.rs`: when
/// the output does not match the generation job of mgeXE.toml, the generator makes it again.
/// Its lines go into this program's own log (`logging::init_stdout_logger`); mgeHost64.log
/// is the IPC host mode's only. Runs on the loader thread. False when the output is not
/// usable after the generation's status (`DistantLandStartupStatus::output_usable`): the
/// generation failed and left no valid output, or it stopped before it looked at the output
/// and the output does not open as a Routine snapshot.
fn generate_at_start() -> bool {
    let Ok(root) = std::env::current_dir() else {
        println!("distant land: no folder of the game; no startup generation");
        return true;
    };
    let _ = crate::logging::init_stdout_logger();
    let mut configuration = crate::config::Configuration::load_at(&root);
    let started = Instant::now();
    let status = crate::startup_generation::ensure_distant_land_ready(&mut configuration, &root);
    println!(
        "distant land: startup generation {status:?} in {:.1} s",
        started.elapsed().as_secs_f32()
    );
    usable_or_say(status.output_usable(&root.join("Data Files")))
}

/// The output check of a game session without the automatic rebuild, as the IPC host mode
/// does it at every start: the distant land loads only when its output opens as a Routine
/// snapshot. Runs on the loader thread.
fn check_output_at_start() -> bool {
    let Ok(root) = std::env::current_dir() else {
        println!("distant land: no folder of the game; no output check");
        return true;
    };
    usable_or_say(crate::startup_generation::check_output(&root.join("Data Files")))
}

/// True when the distant land is usable; else the reason goes on the log.
fn usable_or_say(usable: Result<(), String>) -> bool {
    match usable {
        Ok(()) => true,
        Err(reason) => {
            println!("distant land: not usable: {reason}");
            false
        }
    }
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

/// The state of the game for a frame, from the 32-bit part of MGE XE. The layout is that of
/// `Deviceless::Environment` in `mged3d8device.cpp`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Environment {
    version: u32,
    /// 1: exponential fog. 2: the camera is under water. 4: not used since version 10: the
    /// scene says if the cell is like an exterior ([`SceneView::like_exterior`](nirender_wgpu::SceneView::like_exterior)).
    /// 16: the camera is in a water volume; the
    /// level of the water is the top of the volume. 32: the camera is in a dry space. 64:
    /// the game is in a menu. 128: a mouse click in this frame.
    flags: u32,
    near_view_range: f32,
    fog_start: f32,
    fog_end: f32,
    fog_exp_start: f32,
    fog_exp_divisor: f32,
    fog_near_start: f32,
    fog_near_end: f32,
    nice_weather: f32,
    light_sun_mult: f32,
    light_amb_mult: f32,
    wind_scaling: f32,
    /// The eye of the game when it wrote this record. Nothing reads it: the eye of a call is that
    /// of its scene.
    eye: [f32; 3],
    /// Version 2. Flag 8: the scattering of the atmosphere is on for this frame. The
    /// direction to the sun, turned at the horizon when the sun is not visible, as `sunPos`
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
}

impl Environment {
    /// The version of the record that this build reads, the one `Deviceless::sendEnvironment`
    /// writes.
    const VERSION: u32 = 10;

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

    /// The height of the water surface that MGE XE draws: the engine's water plane, or the top
    /// of the water volume the camera is in (flag 16). A cell without water gives the level of
    /// the record, as Direct3D 9 draws it.
    fn surface_level(&self) -> f32 {
        if self.flags & 16 == 0 && self.has_water != 0 {
            self.water_plane
        } else {
            self.water_level
        }
    }

    /// The height of the mirror of the reflection and of the split of the blends at the water:
    /// the surface.
    fn mirror_level(&self) -> f32 {
        self.surface_level()
    }

    /// The values of the sky of MGE XE ([`sky_shader`] has their places). The caller checks
    /// [`sky_scattering`] first. The clouds hook has the sun colour and the ambient light of the
    /// land from `light`, which has the multipliers of the weather already. `eye` is the eye of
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
    pipeline: wgpu::RenderPipeline,
    /// The same as lines, when the device has the line mode.
    pipeline_lines: Option<wgpu::RenderPipeline>,
    /// The land in the mirror of the water: one side only.
    mirror_pipeline: wgpu::RenderPipeline,
    mirror_pipeline_lines: Option<wgpu::RenderPipeline>,
    /// The samples of `pipeline`. A pass with another count (a view of its own into a rendered
    /// texture has one) takes the two pipelines below.
    samples: u32,
    picture_pipeline: wgpu::RenderPipeline,
    picture_pipeline_lines: Option<wgpu::RenderPipeline>,
    /// Group 1 of the land ([`LandUniforms`] and the textures), the same in the main view and
    /// in the mirror; group 0 is the view group ([`view::ViewBinding`]).
    group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    /// The depth of the land from the sun, for the two layers of the shadow map: the view
    /// group only.
    shadow_pipeline: wgpu::RenderPipeline,
    meshes: Vec<Mesh>,
    /// The numbers of the header of `terrain.bin` for the shader.
    terrain: [f32; 4],
    atlas: [f32; 4],
    atlas_more: [f32; 4],
    patterns: [f32; 4],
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
/// picture's scene and the environment, and kept for the picture's later calls (`draw_class`,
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
    /// Why the glows are not drawn in the view (not in the options, not night, an interior), or
    /// nothing.
    glows: Option<Skip>,
    /// Why the smoke is not drawn in the view (not in the options, an interior, under water), or
    /// nothing. The option of the glows has the smoke too.
    smoke: Option<Skip>,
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
    /// `mge.camera.setViewOptions`. `MGE_XE_FULL_TIER_MAX` (0 to 32, the view slots) overrides
    /// the file for a test. The number is the helper's places for the session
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
    /// The settings for the light for each pixel: on, only in interior cells, the number
    /// that the radius of a light is multiplied with for its end (0: no end), and the
    /// original lights of the game (`distant_land.per_pixel_original_lights`).
    per_pixel: (bool, bool, f32, bool),
    /// `distant_land.pbr_lights` is "bright": [`PerPixel::bright`].
    pbr_bright: bool,
    /// `distant_land.clustered_lights`: [`FrameParameters::clustered_lights`].
    clustered_lights: bool,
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
    /// The line that compares the game's light records with the lights file is still to
    /// write: it waits for the file.
    light_records_line_due: bool,
    /// The extension ids without a reader in this build that came: each is in the log once.
    unknown_ids: Vec<u32>,
    /// The ids whose first refused record is in the log, and the refused records counted.
    refused_ids: Vec<u32>,
    extension_refused: u32,
    /// True when an environment record of another version came and is in the log.
    environment_version_logged: bool,
    /// The first record of the frame that changed what this extension draws (all but the
    /// environment, the status text and a picture request), by its name: `frame_changed`
    /// gives it to the count of the GPU objects, with the loads.
    changed: Option<&'static str>,
    /// The parameters that a person can change while the game runs (tunables.rs).
    tunables: tunables::Tunables,
    /// The parts left out for a test and the alpha to coverage, changed by a tune (live_parts.rs).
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
    /// The tone curve of the draws lit for each pixel (`render.tone_curve`, W765), in
    /// [`TONE_CURVE_SLOT`] of the frame values.
    tone_curve: mge_config::ToneCurve,
    /// The GPU time in ms of a frame's made mip levels (`render.mip_budget_ms`, W770): 0 is
    /// the fixed budget of blocks.
    mip_budget_ms: f32,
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
    /// The GPU time of the shadow map and of the reflection, in a replay with
    /// `MGE_XE_GPU_TIME=1` (`gpu_time`); made at the first frame of a replay.
    gpu_time: Option<gpu_time::GpuTime>,
    gpu_time_made: bool,
    /// `gpu lose device` of `nirender.tune`: the next frame destroys the device, the test of a
    /// lost device.
    lose_device: bool,
    /// `gpu lose device now` of `nirender.tune`: the end of the frame that read the word destroys
    /// the device, also in a frame with no world, such as a frame of the loading bar (W729). With
    /// `lose_device`, the device waits for the next world frame.
    lose_device_now: bool,
    /// `MGE_XE_SLOW_STEP=<seconds>`: one slow step, the test of the long limits.
    slow_step: Option<SlowStep>,
    /// `MGE_XE_LOAD_WATCH=1`, the host's switch: the `load watch:` lines of a wait
    /// ([`load_watch`]).
    load_watch: bool,
    /// The conditions of the wait that runs, with the switch; and the end of the window after the
    /// last ARRIVED.
    arrival_watch: Option<load_watch::ArrivalWatch>,
    watch_until: Option<Instant>,
    /// What the host still makes, from its last `host_readiness`: ARRIVED waits for it (W640 part 3).
    readiness: HostReadiness,
    /// The times of the conditions of the wait that runs, for the line of its ARRIVED.
    arrival_times: arrival::Times,
    /// The last frame that ended: the `frame` of the scene of the last `after_frame`.
    ended_frame: u64,
    /// While the window of the load watch is open: the frame of the lines now (the host's
    /// `load watch: frame N`). [`Extension::frame`] and [`Extension::after_frame`] set it.
    watch_now: Option<u64>,
    /// How far from the camera the surfaces of water volumes reflect what is in the picture,
    /// in cells (`distant_land.water.volume_reflection_cells`); 0 for the sky only.
    volume_reflect_cells: f32,
    /// The light of the frame on the surfaces of water volumes: the shadow map, the lights of
    /// the frame for each pixel, and the caustics under them
    /// (`distant_land.water.volume_shadows`, `volume_point_lights`, `volume_caustics`).
    volume_shadows: bool,
    volume_point_lights: bool,
    volume_caustics: bool,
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
    /// `before_world` chose the main view's glows of this frame: `draw_held` draws those in the
    /// game's blend ([`distant_lights::GlowPart::InTheBlend`]).
    blend_glows: bool,
    /// The same for the smoke: `draw_held` draws the main view's smoke in the game's blend,
    /// after the points.
    blend_smoke: bool,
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
    /// The wave texture's file, for the water and the post shaders: read at the first need.
    waves: water::WaveFile,
    /// Why distant land is off when its data did not load (e.g. a data version that this
    /// build does not read), for the debug overlay.
    problem: Option<String>,
    started: Instant,
    meshes_drawn: u64,
    /// The views of their own with the land and the statics of the full tier.
    tier_views: view::TierViews,
    /// The wind and the time that the environment records carried, for the report.
    environment_watch: view::EnvironmentWatch,
    /// The state of the post chain for the main view (with the HDR measure), and for each place of
    /// the full tier (without it). A place's state lives as long as the view that holds the place
    /// (`note_place_holder`).
    post_main: Option<post::PostView>,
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
    /// x: the view range of the game; y, z and w are 0.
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
fn core_file_compositions() -> [(&'static str, fn() -> Result<(), String>); 16] {
    fn checked(label: &str, source: &str) -> Result<(), String> {
        shader_check::check(label, source).map(drop)
    }
    fn built_in() -> core_mods::CoreMods {
        core_mods::CoreMods::built_in()
    }
    [
        ("the world shader", || check_world_source(built_in().shadow_hooks(), None)),
        ("the world shader with the clouds hook", || {
            check_world_source(built_in().shadow_hooks(), Some(&core_mods::built_in_sky_hooks()))
        }),
        ("distant land", || checked("distant land", &land_source())),
        ("distant land shadow", || {
            checked("distant land shadow", &land_shadow_source())
        }),
        ("distant statics", || checked("distant statics", &statics::shader_source())),
        ("distant statics shadow", || {
            checked("distant statics shadow", &statics::shadow_source())
        }),
        ("grass", || {
            checked(
                "grass",
                &statics::grass_source(built_in().shadow_hooks(), built_in().grass_hooks()),
            )
        }),
        ("shadow blur", || checked("shadow blur", core_files::SHADOWMAP.part("blur"))),
        ("water plane", || water::plane_check(built_in().water_hooks())),
        ("water reflection level", || {
            checked("water reflection level", core_files::WATER.part("level"))
        }),
        ("water volume", || {
            checked("water volume", &water::volume_source(built_in().shadow_hooks()))
        }),
        ("dry spaces", || checked("dry spaces", &water::dry_source())),
        ("caustics", || {
            checked("caustics", &caustics::shader(built_in().caustics_hooks()))
        }),
        ("ripples", || checked("ripples", core_files::WATER_PASSES.part("ripples"))),
        ("distant lights, glows", || {
            checked("distant lights, glows", &distant_lights::glow_source())
        }),
        ("distant lights, smoke", || {
            checked("distant lights, smoke", &distant_lights::smoke_source())
        }),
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
    let homes = core_mods::Homes {
        shadow: shadow_homes().to_vec(),
        water: water_homes().to_vec(),
        sky: sky_homes().to_vec(),
        particles: particle_homes().to_vec(),
        grass: grass_homes().to_vec(),
        caustics: caustics_homes().to_vec(),
    };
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

/// The draw part of the world shader with the shadow hooks of the session (`core_mods.rs`), and
/// with the particle hook of a core mod its library and `extension_particle_color`, which calls
/// the hook. Without the hook the world shader's plain `extension_particle_color` stays.
fn draw_shader_text(shadow_hooks: &str, particle_hooks: Option<&str>) -> String {
    match particle_hooks {
        None => format!("{LIGHT_FUNCTIONS}{TONE_CURVES}{DRAW_SHADER}{shadow_hooks}"),
        Some(hooks) => format!(
            "{LIGHT_FUNCTIONS}{TONE_CURVES}{DRAW_SHADER}{shadow_hooks}{PARTICLE_LIBRARY_BODIES}{hooks}\nfn extension_particle_color(p: ParticlePixel) -> vec4f {{ return particle_color(p); }}\n"
        ),
    }
}

/// The library of the particle hook (`core_mods::PARTICLE_LIBRARY`): the values of the frame.
/// `ParticlePixel`, `particle_texture` and `particle_adds` are the world shader's
/// (`nirender_wgpu`).
const PARTICLE_LIBRARY_BODIES: &str = "
fn particle_time() -> f32 { return frame.values[12].x; }
";

/// The slot of `frame.values` with the time of the simulation of the game in x, for
/// `particle_time()` of [`PARTICLE_LIBRARY_BODIES`] (a test compares the two).
const PARTICLE_TIME_SLOT: usize = 12;

/// The slot of `frame.values` with the tone curve in x ([`tone_curve_value`]), for
/// `extension_finish` of [`DRAW_SHADER`] (a test compares the two).
const TONE_CURVE_SLOT: usize = 23;

/// The value of `render.tone_curve` in [`TONE_CURVE_SLOT`]: the `choice` of `tone_curve` in
/// [`TONE_CURVES`].
fn tone_curve_value(curve: mge_config::ToneCurve) -> f32 {
    match curve {
        mge_config::ToneCurve::Mge => 0.0,
        mge_config::ToneCurve::KhronosPbrNeutral => 1.0,
        mge_config::ToneCurve::None => 2.0,
        mge_config::ToneCurve::Agx => 3.0,
    }
}

/// The tone curves of `render.tone_curve` (W765) for the draws lit for each pixel, which
/// `extension_finish` of [`DRAW_SHADER`] applies. They take and give the game's colour values
/// (gamma values, not linear).
const TONE_CURVES: &str = "
// The tone curve `choice` of the colour `c`: 0 the curve of MGE XE, 1 Khronos PBR Neutral, and
// 2 no curve (the slot TONE_CURVE_SLOT of the frame values). The draws call it in `mge` only; the
// global modes (1, 2 and 3, AgX) tone at the end of the frame (`tone_step`), and here 3 cuts at 1.
fn tone_curve(choice: f32, c: vec3f) -> vec3f {
    if choice < 0.5 {
        // 0 stays 0, 1 becomes 0.84, and 2.2 and more become 1.
        let x = clamp(c, vec3f(0.0), vec3f(2.2));
        return (((0.0548303 * x - 0.189786) * x - 0.154732) * x + 1.12969) * x;
    }
    if choice < 1.5 {
        // The curve works on linear values.
        let linear = pow(max(c, vec3f(0.0)), vec3f(2.2));
        return pow(tone_pbr_neutral(linear), vec3f(1.0 / 2.2));
    }
    return clamp(c, vec3f(0.0), vec3f(1.0));
}

// The exposure of the tone step at the end of a global mode: fixed (the owner's Q5, W766).
const TONE_EXPOSURE: f32 = 1.0;

// The tone step at the end of a global mode (W766 commits 6 and 8; `choice` 1 Khronos PBR Neutral,
// 2 no curve, 3 AgX): the gamma value of the scene to linear light, times the exposure, the curve,
// and back to gamma values from 0 to 1. A value above 1 is light above white; a value below 0
// counts as 0.
fn tone_step(choice: f32, c: vec3f) -> vec3f {
    let linear = pow(max(c, vec3f(0.0)), vec3f(2.2)) * TONE_EXPOSURE;
    var toned = linear;
    if choice < 1.5 {
        toned = tone_pbr_neutral(linear);
    } else if choice > 2.5 {
        toned = tone_agx(linear);
    }
    return clamp(pow(max(toned, vec3f(0.0)), vec3f(1.0 / 2.2)), vec3f(0.0), vec3f(1.0));
}

// AgX (W766 commit 8): a WGSL port of AgXToneMapping of three.js
// (src/renderers/shaders/ShaderChunk/tonemapping_pars_fragment.glsl.js at commit 7b690028, MIT,
// third_party/agx_threejs), in its order, with the sigmoid of degree 7 of Filament
// (filament/src/ToneMapper.cpp:691-788 at commit 0880ea05, Apache-2.0, third_party/agx_filament).
// Both follow Blender's AgX with Rec. 2020 primaries. Linear Rec. 709 values in; linear values from
// 0 to 1 out. The matrices are written column by column, as in GLSL.
fn tone_agx(color_in: vec3f) -> vec3f {
    // three.js LINEAR_SRGB_TO_LINEAR_REC2020 and LINEAR_REC2020_TO_LINEAR_SRGB (ITU-R BT.2407).
    let srgb_to_rec2020 = mat3x3f(
        vec3f(0.6274, 0.0691, 0.0164),
        vec3f(0.3293, 0.9195, 0.0880),
        vec3f(0.0433, 0.0113, 0.8956),
    );
    let rec2020_to_srgb = mat3x3f(
        vec3f(1.6605, -0.1246, -0.0182),
        vec3f(-0.5876, 1.1329, -0.1006),
        vec3f(-0.0728, -0.0083, 1.1187),
    );
    // Filament ToneMapper.cpp:699-703: the inset matrix.
    let inset = mat3x3f(
        vec3f(0.856627153315983, 0.137318972929847, 0.11189821299995),
        vec3f(0.0951212405381588, 0.761241990602591, 0.0767994186031903),
        vec3f(0.0482516061458583, 0.101439036467562, 0.811302368396859),
    );
    // The inverse of Filament's AgXOutsetMatrixInv (ToneMapper.cpp:704-709), as three.js writes it.
    let outset = mat3x3f(
        vec3f(1.1271005818144368, -0.1413297634984383, -0.14132976349843826),
        vec3f(-0.11060664309660323, 1.157823702216272, -0.11060664309660294),
        vec3f(-0.016493938717834573, -0.016493938717834257, 1.2519364065950405),
    );
    // Filament ToneMapper.cpp:714-715: log2 of 2^-10 and of 2^6.5 times the middle grey 0.18.
    let min_ev = -12.47393;
    let max_ev = 4.026069;

    var v = inset * (srgb_to_rec2020 * max(color_in, vec3f(0.0)));
    v = log2(max(v, vec3f(1e-10)));
    v = clamp((v - vec3f(min_ev)) / (max_ev - min_ev), vec3f(0.0), vec3f(1.0));
    // Filament ToneMapper.cpp:718-730, agxDefaultContrastApprox: a fit of the default contrast.
    let x2 = v * v;
    let x4 = x2 * x2;
    let x6 = x4 * x2;
    v = -17.86 * x6 * v + 78.01 * x6 - 126.7 * x4 * v + 92.06 * x4 - 28.72 * x2 * v + 4.361 * x2
        - 0.1718 * v + vec3f(0.002857);
    v = pow(max(outset * v, vec3f(0.0)), vec3f(2.2));
    return clamp(rec2020_to_srgb * v, vec3f(0.0), vec3f(1.0));
}

// Khronos PBR Neutral: a WGSL port of PBRNeutralToneMapping in PBR_Neutral/pbrNeutral.glsl of
// https://github.com/KhronosGroup/ToneMapping (commit 180b1a7b), Copyright 2024 The Khronos
// Group, Inc., Apache-2.0 (third_party/khronos_pbr_neutral). Linear Rec. 709 values that are not
// negative in; linear values from 0 to 1 out.
fn tone_pbr_neutral(color_in: vec3f) -> vec3f {
    let start_compression = 0.8 - 0.04;
    let desaturation = 0.15;

    var color = color_in;
    let x = min(color.r, min(color.g, color.b));
    let offset = select(0.04, x - 6.25 * x * x, x < 0.08);
    color -= vec3f(offset);

    let peak = max(color.r, max(color.g, color.b));
    if peak < start_compression {
        return color;
    }

    let d = 1.0 - start_compression;
    let new_peak = 1.0 - d * d / (peak + d - start_compression);
    color *= new_peak / peak;

    let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return mix(color, vec3f(new_peak), g);
}
";

/// The text of the world shader of `hooks`, for [`Extension::shader_fallback`] and the others;
/// `tone_at_end` is [`Extension::tone_at_end`] of the session.
fn world_shader_text(hooks: &core_mods::WorldHooks, label: &str, tone_at_end: bool) -> ShaderText {
    ShaderText {
        sky: Some(sky_shader_text(hooks.sky.as_deref())),
        draw: Some(draw_shader_text(&hooks.shadow, hooks.particles.as_deref())),
        label: label.to_string(),
        tone_at_end,
    }
}

/// True for a global tone mode of `render.tone_curve` (W766 commits 6 and 8): the scene keeps its light
/// above 1 and the tone step at the end of the frame ([`TONE_CURVES`] `tone_step`) tones it.
/// False for "mge": each draw lit for each pixel takes its curve.
fn tones_at_end(curve: mge_config::ToneCurve) -> bool {
    !matches!(curve, mge_config::ToneCurve::Mge)
}

/// The light of a point light at a pixel, which the draws of the game ([`DRAW_SHADER`]) and the
/// distant lamps (`lamp_grid::LAMP_LIGHT_WGSL`) share: one light near and far (the page
/// `distant-lights-from-fork-2026-11-12.md`, section 2.1).
pub(crate) const LIGHT_FUNCTIONS: &str = "
// The falloff of a light of the game at a distance: 1 over its constant, linear and quadratic
// terms, as the fixed function of Direct3D 8 lights a vertex.
fn light_falloff(terms: vec3f, distance: f32, distance2: f32) -> f32 {
    return 1.0 / max(terms.x + terms.y * distance + terms.z * distance2, 0.0001);
}

// The falloff of a light as MGE XE on Direct3D 9 decodes it: its quadratic term and the
// constant that the lights of a draw share.
fn light_original_falloff(constant: f32, quadratic: f32, distance2: f32) -> f32 {
    return 1.0 / max(quadratic * distance2 + constant, 0.0001);
}

// The fade of MGE XE: the light goes to zero over the last quarter of its end. end_inverse is 1
// over the end; 0 is no end.
fn light_end_fade(distance: f32, end_inverse: f32) -> f32 {
    var fade = clamp(4.0 * distance * end_inverse - 3.0, 0.0, 1.0);
    fade = 1.0 - fade * fade;
    return fade * fade;
}
";

/// [`world_source_with_particles`] with no particle hook, for the tests.
#[cfg(test)]
fn world_source(shadow_hooks: &str, sky_hooks: Option<&str>) -> String {
    world_source_with_particles(shadow_hooks, sky_hooks, None)
}

/// The world shader with the text of this extension, the shadow hooks, the clouds hook and the
/// particle hook, as the host joins them (`extension_shaders` of `nirender_wgpu`).
fn world_source_with_particles(shadow_hooks: &str, sky_hooks: Option<&str>, particle_hooks: Option<&str>) -> String {
    nirender_wgpu::world_shader_source(&format!(
        "{}\n{}\n",
        sky_shader_text(sky_hooks),
        draw_shader_text(shadow_hooks, particle_hooks)
    ))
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
    shader_check::check("the world shader, tier c", &nirender_wgpu::tier_c_shader_source(&source))?;
    Ok(())
}

/// The shaders that call the shadow hooks: the draws of the game, the grass, the surfaces of
/// the water volumes.
fn shadow_homes() -> [core_mods::Home; 3] {
    [
        core_mods::Home {
            name: "world shader",
            check: |hooks| check_world_source(hooks, None),
        },
        core_mods::Home {
            name: "grass",
            check: |hooks| {
                shader_check::check(
                    "grass",
                    &statics::grass_source(hooks, core_mods::CoreMods::built_in().grass_hooks()),
                )
                .map(|_| ())
            },
        },
        core_mods::Home {
            name: "water volume",
            check: |hooks| shader_check::check("water volume", &water::volume_source(hooks)).map(|_| ()),
        },
    ]
}

/// The shader that calls the clouds hook: the world shader, with the built-in shadow hooks.
fn sky_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: "world shader",
        check: |hooks| check_world_source(core_mods::CoreMods::built_in().shadow_hooks(), Some(hooks)),
    }]
}

/// The shader that calls the particle hook: the world shader, with the built-in shadow hooks
/// and no clouds hook.
fn particle_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: "world shader",
        check: |hooks| check_world_source_with_particles(core_mods::CoreMods::built_in().shadow_hooks(), None, Some(hooks)),
    }]
}

/// The shader that calls the grass hooks: the grass, with the built-in shadow hooks.
fn grass_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: "grass",
        check: |hooks| {
            shader_check::check(
                "grass",
                &statics::grass_source(core_mods::CoreMods::built_in().shadow_hooks(), hooks),
            )
            .map(|_| ())
        },
    }]
}

/// The shader that calls the caustics hooks: the pass of the sea caustics. The surfaces of the
/// water volumes keep the built-in caustics.
fn caustics_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: core_mods::CAUSTICS_HOME,
        check: |hooks| shader_check::check(core_mods::CAUSTICS_HOME, &caustics::shader(hooks)).map(|_| ()),
    }]
}

/// The shader that calls the water hooks: the plane of the water. The surfaces of the water
/// volumes and the dry spaces keep the built-ins.
fn water_homes() -> [core_mods::Home; 1] {
    [core_mods::Home {
        name: "water plane",
        check: water::plane_check,
    }]
}

/// The shader of the distant land: the view group, the light of the distant lamps, the land
/// (`XE Mod Landscape.fx`) and the fog with its scattering.
fn land_source() -> String {
    format!(
        "{}{}{}{}{}",
        view::wgsl(),
        lamp_grid::light_wgsl(),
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
        let core_mods = core_mods::Shared::new(mods, markers, core_mods::Plant::of_env());
        let reflection_kept = Self::reflection_readers(root, &core_mods.shadow_hooks());
        // The places of the full tier: the player's setting, or the environment variable for a
        // test, which may go up to the code's bound (one place for each view slot).
        let full_tier_max = std::env::var("MGE_XE_FULL_TIER_MAX")
            .ok()
            .and_then(|text| text.trim().parse::<usize>().ok())
            .map_or(document.settings().views.full_tier_max as usize, |value| {
                value.min(view::MAX_PLACES)
            });
        let mut land = DistantLand {
            enabled: settings.enabled,
            water_on: settings.enabled || settings.water_without_land,
            full_tier_max,
            draw_distance: settings.draw_distance * CELL,
            settings_fog: (settings.fog.above_water_start * CELL, settings.fog.above_water_end * CELL),
            environment: None,
            weather: None,
            loading: None,
            generation: None,
            statics_after_generation: None,
            gpu: None,
            near_fog: None,
            per_pixel: (
                settings.per_pixel_lighting,
                matches!(settings.per_pixel_mode, mge_config::PerPixelMode::InteriorsOnly),
                if settings.per_pixel_light_fade {
                    settings.per_pixel_light_fade_radius
                } else {
                    0.0
                },
                settings.per_pixel_original_lights,
            ),
            pbr_bright: settings.pbr_lights == mge_config::PbrLights::Bright,
            clustered_lights: settings.clustered_lights,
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
            caustics_intensity: settings.water.caustics_intensity as f32,
            interior_fog_end: settings.fog.interior_end * CELL,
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
            light_records_line_due: false,
            unknown_ids: Vec::new(),
            refused_ids: Vec::new(),
            extension_refused: 0,
            environment_version_logged: false,
            changed: Some("the first frame"),
            tunables: {
                // The light of a particle starts from the user's setting; the tune changes it in play.
                let mut tunables = tunables::Tunables::new();
                tunables.start_at(tunables::PARTICLES, if settings.per_pixel_particles { 1.0 } else { 0.0 });
                if let Some(k) = lamp_grid::haze_switch() {
                    tunables.start_at(tunables::LAMP_HAZE, k);
                }
                if let Some(depth) = lamp_grid::flicker_switch() {
                    tunables.start_at(tunables::LAMP_FLICKER, depth);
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
            shadows_enabled: settings.shadows.enabled,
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
            mip_budget_ms: document.settings().render.mip_budget_ms,
            vsync: document.settings().graphics.vsync.waits_for_screen(),
            post: None,
            tone_end: None,
            menu_keep: None,
            menu_kept: false,
            menu_keeping: false,
            root: root.to_path_buf(),
            post_enabled: document.settings().render.enable_shaders,
            post_chain: document.settings().shaders.chain.clone(),
            hdr_reaction: document.settings().render.hdr_reaction_time,
            water: None,
            water_enabled: true,
            ripples_enabled: settings.water.dynamic_ripples,
            wave_height: settings.water.wave_height as f32,
            ripples: None,
            blur_reflections: settings.water.blur_reflections,
            blur_contact: settings.water.blur_contact_hardening,
            reflection_resolution: settings.water.reflection_resolution,
            reflect_land: settings.water.reflect_land,
            reflect_statics: settings.water.reflect_near_statics,
            reflect_sky: settings.water.reflect_sky,
            reflect_interior: settings.water.reflect_interiors,
            near_static_end: settings.near_static_end * CELL,
            gpu_time: None,
            gpu_time_made: false,
            lose_device: false,
            lose_device_now: false,
            slow_step: nirender_wgpu::switches::parsed("MGE_XE_SLOW_STEP", "a number of seconds", |seconds| {
                seconds.parse().ok()
            })
            .map(|seconds| SlowStep {
                seconds,
                quiet_frames: 0,
            }),
            load_watch: nirender_wgpu::switches::on("MGE_XE_LOAD_WATCH") == Some(true),
            arrival_watch: None,
            watch_until: None,
            readiness: HostReadiness::default(),
            arrival_times: arrival::Times::default(),
            ended_frame: 0,
            watch_now: None,
            volume_reflect_cells: settings.water.volume_reflection_cells,
            volume_shadows: settings.water.volume_shadows,
            volume_point_lights: settings.water.volume_point_lights,
            volume_caustics: settings.water.volume_caustics,
            volumes_ready: false,
            volumes_wanted: false,
            volumes_drawn: false,
            reflection_kept,
            water_looks: std::collections::HashMap::new(),
            far_water: Vec::new(),
            blend_glows: false,
            blend_smoke: false,
            water_masks: None,
            water_masks_given: None,
            reloads_seen: 0,
            reload_wanted: false,
            vis_groups: Vec::new(),
            waves: water::WaveFile::NotTried,
            problem: None,
            started: Instant::now(),
            meshes_drawn: 0,
            tier_views: view::TierViews::new(full_tier_max),
            environment_watch: view::EnvironmentWatch::default(),
            post_main: None,
            post_places: Vec::new(),
            views_budget_sample: None,
            post_spares_freed: 0,
            post_view_lines: 0,
            views_refusal_lines: 0,
            main_post_runs: 0,
        };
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
            // A game session loads only a usable output, as the IPC host mode: after the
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
            self.lights = Some(distant_lights::DistantLights::start(&folder));
            let mut statics = statics::Statics::start(&document, folder, &self.core_mods);
            statics.set_groups(&self.vis_groups);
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
            self.lamp_rebuilds.inputs_changed(self.frames_seen);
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
        match self
            .lamp_rebuilds
            .finished(self.synchronous, self.frames_seen, block.as_ref())
        {
            None => {}
            Some(lamp_grid::Finished::Failed(key)) => println!(
                "distant lamps: the worker ended without the list and the grid ({})",
                lamp_grid::block_name(&key.block)
            ),
            Some(lamp_grid::Finished::OtherBlock(key)) => println!(
                "distant lamps: the list and the grid of {} are dropped: the cell's block is another",
                lamp_grid::block_name(&key.block)
            ),
            Some(lamp_grid::Finished::HandOver(lamp_grid::HandOver { made, delay })) => {
                let start = Instant::now();
                let new_buffers = binding.set(scene.device, scene.queue, &made.grid);
                let frame_ms = start.elapsed().as_secs_f64() * 1000.0;
                let waited = match delay {
                    Some((ms, frames)) => format!("; {ms:.3} ms and {frames} frames after the change of its inputs"),
                    None => String::new(),
                };
                println!("{}", made.values.describe());
                println!(
                    "{}; made on a worker in {:.3} ms: the game's values {:.3}, the lamps {:.3}, the list and the grid {:.3}; the frame thread {frame_ms:.3} ms for the buffers ({}){waited}",
                    made.grid.report.describe(),
                    made.worker_ms(),
                    made.values_ms,
                    made.lamps_ms,
                    made.grid_ms,
                    if new_buffers {
                        "new buffers"
                    } else {
                        "written into the buffers"
                    }
                );
                if let (Some(frame), Some(block)) = (self.watch_now, block.as_ref()) {
                    println!(
                        "load watch: the lamp grid of {} at frame {frame}{waited}",
                        lamp_grid::block_name(block)
                    );
                }
                self.lamp_rebuilds.counts.note(frame_ms, made.worker_ms(), delay);
            }
        }
        self.lit_block = self.lamp_rebuilds.lit_block(block);
        if self.light_records_line_due {
            let file = self.lights.as_ref().and_then(distant_lights::DistantLights::file_records);
            if let (Some(records), Some(file)) = (self.light_records.as_deref(), file) {
                println!("{}", records.describe_against_file(file));
                self.light_records_line_due = false;
            }
        }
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
        // The land's store takes the tone mode of the scene; it is the session's (W766 commit 6).
        debug_assert_eq!(scene.tone_at_end, tones_at_end(self.tone_curve), "one tone mode in a session");
        let views = self.view_binding.get_or_insert_with(|| view::ViewBinding::new(scene.device));
        match result.and_then(|loaded| timed("the terrain's GPU objects", || make_gpu(scene, &loaded, &views.layout))) {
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
        println!("{}", self.lamp_rebuilds.counts.line());
        println!(
            "distant land: {} terrain mesh draws, fog distances {}",
            self.meshes_drawn,
            if self.environment.is_some() {
                "from the game with each frame"
            } else {
                "from mgeXE.toml"
            }
        );
        println!("distant land: {}", self.tier_views.line());
        println!("distant land: {}", self.environment_watch.line());
        println!("distant land: {}", self.tier_views.post_line());
        let places = self.tier_views.places().min(self.post_places.len());
        let (own, spares) = self.post_places.split_at(places);
        println!(
            "post state: main view {:.2} MB; places in use: {} ({:.2} MB); spares in use: {} ({:.2} MB), {} spares freed after {} idle frames",
            self.post_main.as_ref().map_or(0, post::PostView::bytes) as f64 / 1e6,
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
        if let Some(ripples) = self.ripples.as_ref() {
            println!("dynamic waves: {} steps, {} drops", ripples.steps, ripples.drops_made);
        }
        println!(
            "post: {} shaders run, the depth frame in {} frames",
            self.post.as_ref().map_or(0, |p| p.shaders_run),
            self.post.as_ref().map_or(0, |p| p.depth_frames)
        );
        if let Some(timer) = self.gpu_time.as_ref() {
            println!("{}", timer.report());
        }
        println!(
            "extension: {} records of any id shorter than their id needs, refused (the first of each id is in the log)",
            self.extension_refused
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
            "the data is version {version}, from a newer MGE XE, and this MGE XE reads version {needed}: update MGE XE, or generate distant land again in the MGE XE GUI"
        )),
        Err(VersionProblem::Older(version)) => Some(format!(
            "the data is version {version}, and this MGE XE reads version {needed}: generate distant land again in the MGE XE GUI"
        )),
        Err(VersionProblem::Missing) => Some(
            "the file distantland\\version is missing or not one byte: generate distant land in the MGE XE GUI".to_string(),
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
fn dds_texture(scene: &SceneView, name: &str, dds: &[u8]) -> Result<wgpu::TextureView, String> {
    let limit = scene.device.limits().max_texture_dimension_2d;
    let layout = dds_layout(name, dds, limit)?;
    if layout.skipped != 0 {
        println!(
            "{name} loaded at {} x {}, {} levels skipped: the GPU takes {limit} at most",
            layout.width, layout.height, layout.skipped
        );
    }
    let texture = scene.device.counted_texture_with_data(
        scene.queue,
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
        return dds_texture(scene, name, bytes);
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

/// The frames without a load before the slow step of [`SlowStep`]: the watchdog's flag of the
/// load, which follows at a frame's end, is off by then, so the test shows the guard alone.
const SLOW_STEP_QUIET_FRAMES: u32 = 300;
/// The rest of the slow step's step, after its guard: over two looks of the watchdog (250 ms
/// apart), so that the watchdog looks at the step after the guard's drop. Without the restart
/// of the step's clock at the drop, that look is a stall.
const SLOW_STEP_REST: Duration = Duration::from_millis(600);

/// `MGE_XE_SLOW_STEP=<seconds>`: one long step of that many seconds, inside the guard of [`timed`],
/// after the loads ended: the test of the long limits of the watchdog and the plugin.
struct SlowStep {
    seconds: u64,
    quiet_frames: u32,
}

impl SlowStep {
    /// One frame's end: the seconds when the step is due. A load starts the count again.
    fn due(&mut self, loading: bool) -> Option<u64> {
        self.quiet_frames = if loading { 0 } else { self.quiet_frames + 1 };
        (self.quiet_frames >= SLOW_STEP_QUIET_FRAMES).then_some(self.seconds)
    }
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

fn make_gpu(scene: &SceneView, loaded: &Loaded, view_layout: &wgpu::BindGroupLayout) -> Result<Gpu, String> {
    let device = scene.device;
    let textures = [
        dds_texture(scene, TERRAIN_ATLAS_FILE_NAME, &loaded.atlas)?,
        dds_texture(scene, TERRAIN_MATERIAL_FILE_NAME, &loaded.material)?,
        dds_texture(scene, TERRAIN_MATERIAL_FLAGS_FILE_NAME, &loaded.material_flags)?,
        dds_texture(scene, TERRAIN_PATCH_ALBEDO_FILE_NAME, &loaded.patch_albedo)?,
        dds_texture(scene, TERRAIN_BLEND_PATTERNS_FILE_NAME, &loaded.blend_patterns)?,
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
    let source = land_source();
    let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("distant land"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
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
    // A terrain vertex of `terrain.bin` has 20 bytes: the position, the normal and the colour.
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Unorm8x4];
    // The land of the frame goes into the pass of the game (its samples); the mirror of the
    // water is a texture of this program, with one sample.
    let make_pipeline =
        |cull_mode: Option<wgpu::Face>, polygon_mode: wgpu::PolygonMode, multisample: wgpu::MultisampleState| {
            device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("distant land"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 20,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attributes,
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
    let pipeline = make_pipeline(None, wgpu::PolygonMode::Fill, scene.multisample(false));
    // The same as lines, for a frame in which the game draws in wireframe (see
    // `SceneView::wireframe`); a device without the line mode draws the land filled then.
    let lines = device.features().contains(wgpu::Features::POLYGON_MODE_LINE);
    let pipeline_lines = lines.then(|| make_pipeline(None, wgpu::PolygonMode::Line, scene.multisample(false)));
    // The mirror turns the winding: the front of the land is the other face there, as
    // the statics have it.
    let mirror_pipeline = make_pipeline(Some(wgpu::Face::Front), wgpu::PolygonMode::Fill, Default::default());
    let mirror_pipeline_lines =
        lines.then(|| make_pipeline(Some(wgpu::Face::Front), wgpu::PolygonMode::Line, Default::default()));
    // A view of its own into a rendered texture: one sample, both sides, as the frame has them.
    let picture_pipeline = make_pipeline(None, wgpu::PolygonMode::Fill, Default::default());
    let picture_pipeline_lines = lines.then(|| make_pipeline(None, wgpu::PolygonMode::Line, Default::default()));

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
            ..Default::default()
        },
        // The shadow map is a target of its own with the plain convention (cleared to 1).
        depth_stencil: Some(wgpu::DepthStencilState {
            format: Shadow::depth_format(scene.depth_format),
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shadow_module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::R16Float,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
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
    let material = terrain.material_size_xy;
    Ok(Gpu {
        pipeline,
        pipeline_lines,
        mirror_pipeline,
        mirror_pipeline_lines,
        samples: scene.samples,
        picture_pipeline,
        picture_pipeline_lines,
        group,
        uniforms,
        shadow_pipeline,
        meshes,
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

/// `a * b` for two matrices of Direct3D, row after row.
fn multiply(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0; 16];
    for row in 0..4 {
        for column in 0..4 {
            out[row * 4 + column] = (0..4).map(|k| a[row * 4 + k] * b[k * 4 + column]).sum();
        }
    }
    out
}

/// The six planes of the view of a matrix of Direct3D, each with a normal of length 1 that
/// goes into the view.
impl Gpu {
    /// The pipeline of the land for the frame: lines when the game draws in wireframe and
    /// the device has the line mode, filled otherwise.
    fn pipeline_for(&self, scene: &SceneView) -> &wgpu::RenderPipeline {
        let (fill, lines) = if scene.samples == self.samples {
            (&self.pipeline, &self.pipeline_lines)
        } else {
            (&self.picture_pipeline, &self.picture_pipeline_lines)
        };
        if scene.wireframe {
            lines.as_ref().unwrap_or(fill)
        } else {
            fill
        }
    }

    /// Draws the meshes of the land that are inside `planes` into the pass of a view, with the
    /// view group of that view. Returns the number of meshes drawn.
    fn draw_meshes(
        &self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        view_group: &wgpu::BindGroup,
        planes: &[[f32; 4]; 6],
    ) -> u64 {
        pass.set_pipeline(self.pipeline_for(scene));
        pass.set_bind_group(0, view_group, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        let mut drawn = 0;
        for mesh in &self.meshes {
            let inside = planes
                .iter()
                .all(|p| p[0] * mesh.center[0] + p[1] * mesh.center[1] + p[2] * mesh.center[2] + p[3] >= -mesh.radius);
            if !inside {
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
            self.mirror_pipeline_lines.as_ref().unwrap_or(&self.mirror_pipeline)
        } else {
            &self.mirror_pipeline
        }
    }
}

/// The planes of an orthographic view from its combined matrix: the layers of the shadow
/// map. A view in perspective takes `nirender_wgpu::view_planes`: its far plane is the
/// difference of two columns that differ by about near / far, which 32 bits lose far from the
/// origin of the world; the far plane of an orthographic view is not such a difference.
fn planes(m: &[f32; 16]) -> [[f32; 4]; 6] {
    let column = |j: usize| [m[j], m[4 + j], m[8 + j], m[12 + j]];
    let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
    let subtract = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
    let (x, y, z, w) = (column(0), column(1), column(2), column(3));
    let mut planes = [add(w, x), subtract(w, x), add(w, y), subtract(w, y), z, subtract(w, z)];
    for plane in &mut planes {
        let length = (plane[0] * plane[0] + plane[1] * plane[1] + plane[2] * plane[2])
            .sqrt()
            .max(1e-12);
        for value in plane.iter_mut() {
            *value /= length;
        }
    }
    planes
}

/// The light for each pixel of MGE XE, for the draws of the world of a frame.
#[derive(Clone, Copy)]
struct PerPixel {
    /// The numbers that the light of the sun and the ambient light are multiplied with: the
    /// settings of MGE XE for the weather.
    sun: f32,
    ambient: f32,
    /// A point light ends at this number times its radius. 0: a light has no end.
    fade: f32,
    /// The lights as MGE XE on Direct3D 9 decodes them
    /// (`distant_land.per_pixel_original_lights`); else the lights of the game.
    original: bool,
    /// The PBR path lights its draws as OpenMW's PBR shaders do (`distant_land.pbr_lights`
    /// "bright", [`PBR_BRIGHT_BIT`]); else with the strength and the falloff of the game.
    bright: bool,
}

/// The bit of `counts.w` for `distant_land.pbr_lights` "bright". Only the PBR functions of the
/// draw shader read it. It is outside the shade bits of a stage key, so it makes no new pipeline.
const PBR_BRIGHT_BIT: u32 = 1 << 16;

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
                let (sun, amb) = if sky { (0.0, 0.0) } else { (self.sun, self.ambient) };
                light.diffuse = [light.diffuse[0] * sun, light.diffuse[1] * sun, light.diffuse[2] * sun, 0.0];
                light.ambient = [light.ambient[0] * amb, light.ambient[1] * amb, light.ambient[2] * amb, 0.0];
                light.position = [0.0, 0.0, 0.0, 3.0];
                light.direction = [direction[0] / length, direction[1] / length, direction[2] / length, 0.0];
            } else if !self.original {
                // The light of the game as it is: only the fade of MGE XE at a multiple of
                // its radius. The engine's light has no range and no fade (0x6BAAF0). A spot
                // light keeps its type and its cone.
                let radius = light.cone[2];
                let cutoff = if self.fade > 0.0 && radius > 0.0 {
                    (self.fade * radius.max(16.0)).min(8192.0)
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
                    (self.fade * radius.max(16.0)).min(8192.0)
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
/// is the light of the game (bit 512 of `counts.w`): its colour, its ambient colour, the
/// three numbers of its falloff and its range, as the fixed function of Direct3D 8 lights a
/// vertex, at the pixel. Without bit 512 it is packed as MGE XE on Direct3D 9 has it
/// (`PerPixelPS` of `XE FixedFuncEmu.fx`, `distant_land.per_pixel_original_lights`):
/// `ambient.x` is a part that does not depend on the normal, `attenuation.z` and
/// `attenuation.x` are the two numbers of the falloff. In both, `cone.w` is 1 over the
/// distance where the light ends (0: no end), the fade of MGE XE, a spot light (`position.w`
/// 2) has the cone of Direct3D 8 (`spot_cone` of [`nirender_wgpu::spot`], which the world
/// shader has), and a directional light is the sun.
/// Bits 2 and 256 of `counts.w`: the draw adds to the picture and the camera is under water:
/// the light of the draw goes to the colour of the water with the distance. Any other draw
/// takes the fog of the crate's `fogged`: a draw that adds to the picture gets darker and
/// takes no fog colour.
const DRAW_SHADER: &str = "
// The shadow of the draw at the pixel: `RenderShadowsPS` of `XE Mod Shadow.fx`. From
// `extension_shade` for `extension_finish`.
var<private> shadow_v: f32;
// The debug view of the cascades (the variant VIEW_SHADOW_LAYERS): the cascade of the pixel
// (0 to 3, 4 past the last, -1 for a draw without the shadow test), the weight of the next
// cascade in it (`shadow_cascade_of`), and 1 where the map shadows it. Only that variant
// writes them.
var<private> shadow_layer: f32;
var<private> shadow_blend: f32;
var<private> shadow_hit: f32;
// The light that the pixel takes (`d + a` of `extension_shade`), for the debug view of the
// lights (the variant VIEW_LIGHTS); `light_term_set` when the draw is lit for each pixel.
// Only that variant writes them. A draw lit at its vertices has no light here, so the view
// shows its normal colour: a particle with the light of the original engine too.
var<private> light_term: vec3f;
var<private> light_term_set: bool;
// The light of the specular reflection of a PBR pixel (W755), in linear values: `extension_shade`
// makes it, and `extension_finish` adds it after the texture stages. The sun's part is kept
// apart, because the sun's shadow takes it (design W755 v3.2): `shadow_map_v` is the test of the
// cascades alone (1 in a full shadow), 0 for a draw without the sun's shadow.
var<private> pbr_specular: vec3f;
var<private> pbr_sun_specular: vec3f;
var<private> shadow_map_v: f32;
// The pixel took the PBR light of `extension_shade`, with the sun's shadow in it.
var<private> pbr_lit: bool;

// The library of the shadow hooks (`core_mods.rs`): the shadow map of the frame in the
// texture of the extension, and its values (`Shadow::frame_values`).
fn shadow_map_depth(cascade: u32, uv: vec2f) -> f32 {
    return textureSampleLevel(extension_texture, extension_sampler, shadow_atlas_uv(cascade, uv), 0.0).r;
}
fn shadow_texel() -> f32 {
    return frame.values[8].w;
}
fn shadow_esm_scale() -> f32 {
    return frame.values[8].z;
}
fn shadow_esm_values() -> vec2f {
    return frame.values[8].xy;
}
fn shadow_depth_range(cascade: u32) -> f32 {
    return frame.values[22][cascade];
}
fn shadow_slice_end(cascade: u32) -> f32 {
    return frame.values[21][cascade];
}
// The point `p` in the view space of the draw, in a cascade: the matrices of cascades 0 and 1
// are in the rows 0 to 7, those of cascades 2 and 3 in the rows 13 to 20.
fn shadow_place(cascade: u32, p: vec4f) -> vec3f {
    let row = select(4u * cascade, 5u + 4u * cascade, cascade >= 2u);
    let s = mat4x4f(frame.values[row], frame.values[row + 1u], frame.values[row + 2u], frame.values[row + 3u]) * p;
    return vec3f(s.xy, s.z / s.w);
}
// How much of the sun's shadow stays in the fog (`clear` 1 is no fog), as the overlay of the
// shadow: the square of `clear` above the sea (frame.values[10].y 1), else four times that, at
// most 1.
fn shadow_fog_fade(clear: f32) -> f32 {
    let fogatt = clear * clear;
    return select(clamp(4.0 * fogatt, 0.0, 1.0), fogatt, frame.values[10].y > 0.5);
}
// The `clear` of the pixel from its fog distance, as the crate's fragment stage makes it for
// `extension_finish`, for the shade before the stages.
fn pixel_clear(fog_distance: f32) -> f32 {
    let fog = draw_fog();
    if fog.z == 0.0 {
        return 1.0;
    }
    return clamp((fog.y - fog_distance) / max(fog.y - fog.x, 0.0001), 0.0, 1.0);
}

// The diffuse and the ambient light that one light gives a pixel at `p` with `normal`.
struct LightTerms {
    d: vec3f,
    a: vec3f,
}
fn light_terms(light: Light, normal: vec3f, p: vec3f) -> LightTerms {
    var terms = LightTerms(vec3f(0.0), vec3f(0.0));
    if light.position.w == 3.0 {
        terms.d = light.diffuse.rgb * clamp(dot(normal, -light.direction.xyz), 0.0, 1.0);
        terms.a = light.ambient.rgb;
    } else if (draw.counts.w & 512u) != 0u {
        // The light of the game: the whole falloff, the range, the colour and the ambient
        // colour of the light, and the fade of MGE XE over the last quarter.
        let to_light = light.position.xyz - p;
        let distance2 = dot(to_light, to_light);
        let distance = sqrt(distance2);
        if distance <= light.direction.w {
            let lambert = clamp(dot(normal, to_light) / max(distance, 0.0001), 0.0, 1.0);
            var strength = light_falloff(light.attenuation.xyz, distance, distance2);
            strength *= spot_cone(light, to_light / max(distance, 0.0001));
            strength *= light_end_fade(distance, light.cone.w);
            terms.d = lambert * strength * light.diffuse.rgb;
            terms.a = strength * light.ambient.rgb;
        }
    } else {
        let to_light = light.position.xyz - p;
        let distance2 = dot(to_light, to_light);
        let distance = sqrt(distance2);
        let lambert = clamp(dot(normal, to_light) / max(distance, 0.0001), 0.0, 1.0);
        var strength = light_original_falloff(light.attenuation.x, light.attenuation.z, distance2);
        strength *= spot_cone(light, to_light / max(distance, 0.0001));
        strength *= light_end_fade(distance, light.cone.w);
        terms.d = (lambert + light.ambient.x) * strength * light.diffuse.rgb;
    }
    return terms;
}

// The PBR light (W755): the crate's `draw_pbr` draws, whose stage 0 has a normal map and a spec
// map. The light is summed in linear values: a colour of the game goes to the power 2.2, and the
// sum back to the power 1 / 2.2. The stages multiply the base texel by the shade colour in gamma
// values, and a power of a product is the product of the powers, so the stage gives the base
// texel in linear values times the light (design W755 section 3.2).
fn pbr_linear(c: vec3f) -> vec3f {
    return pow(max(c, vec3f(0.0)), vec3f(2.2));
}
fn pbr_gamma(c: vec3f) -> vec3f {
    return pow(max(c, vec3f(0.0)), vec3f(1.0 / 2.2));
}

// The surface of a PBR pixel: the normal from the normal map, the direction to the camera, the
// colour of the reflection at a right angle (0.04 for a surface that is not metal, the base
// colour for a metal), the GGX alpha (the spec map's roughness squared), the metal part and the
// ambient occlusion.
struct PbrSurface {
    n: vec3f,
    v: vec3f,
    f0: vec3f,
    alpha: f32,
    metal: f32,
    occlusion: f32,
}
fn pbr_surface(normal: vec3f, p: vec3f) -> PbrSurface {
    let maps = pbr_spec();
    let metal = clamp(maps.r, 0.0, 1.0);
    let base = pbr_linear(pbr_base().rgb);
    // The direction to the camera. The view matrix turns the world (`turn`) and then moves it
    // (its last column), so the eye is at minus the move turned back.
    let view = draw.view;
    let turn = mat3x3f(view[0].xyz, view[1].xyz, view[2].xyz);
    let eye = -(transpose(turn) * view[3].xyz);
    let to_camera = eye - p;
    // A smaller alpha gives a highlight of one pixel from a point light.
    let roughness = clamp(maps.g, 0.0, 1.0);
    return PbrSurface(
        pbr_normal(normal),
        normalize(to_camera + vec3f(0.0, 0.0, 1e-20)),
        mix(vec3f(0.04), base, metal),
        max(roughness * roughness, 0.02),
        metal,
        clamp(maps.b, 0.0, 1.0),
    );
}

// The specular reflection of one light of direction `l`, for the light that reaches the surface
// at a right angle: GGX (Trowbridge-Reitz) for the spread of the micro-facets, Smith with the
// Schlick-GGX form for their shadows, Schlick for the Fresnel term. The diffuse light of the
// game's light has no 1 / pi (the convention of games, so a white surface lit by a light of colour
// c shows c), so the reflection is pi times the textbook BRDF, and the pi of the GGX term goes.
// The bright light divides both by pi (`pbr_light_terms`).
fn pbr_reflection(s: PbrSurface, l: vec3f) -> vec3f {
    let h = normalize(l + s.v + vec3f(0.0, 0.0, 1e-20));
    let n_l = max(dot(s.n, l), 0.0);
    let n_v = max(dot(s.n, s.v), 1e-4);
    let n_h = max(dot(s.n, h), 0.0);
    let v_h = max(dot(s.v, h), 0.0);
    let a2 = s.alpha * s.alpha;
    let spread = n_h * n_h * (a2 - 1.0) + 1.0;
    let facets = a2 / max(spread * spread, 1e-8);
    let k = s.alpha * 0.5;
    let shadows = (n_l / (n_l * (1.0 - k) + k)) * (n_v / (n_v * (1.0 - k) + k));
    let fresnel = s.f0 + (vec3f(1.0) - s.f0) * pow(1.0 - v_h, 5.0);
    return fresnel * (facets * shadows / max(4.0 * n_l * n_v, 1e-4));
}

// The diffuse light, the specular light and the ambient light that one light gives a PBR pixel at
// `p`, in linear values: the same reach, cone and fade as `light_terms`.
// `distant_land.pbr_lights` (the bit 65536 of `counts.w`, PBR_BRIGHT_BIT of the renderer):
// - game: the falloff of the game. The game scales a light's colour by the strength in gamma
//   values, so in linear values the strength goes to the power 2.2, and one light alone keeps
//   its strength of the light without PBR.
// - bright: the colour of a light and of the sun 2.4 times as strong before it goes to linear
//   values, a falloff of 1 / ((d^2 + 16) * linear^2) with the light's linear number of the
//   falloff, half the specular light on a surface that is not metal, and the diffuse and the
//   specular light divided by pi (as OpenMW's PBR shaders). A light with no linear number keeps
//   the falloff of the game. The ambient light of a light is not divided.
struct PbrTerms {
    d: vec3f,
    s: vec3f,
    a: vec3f,
}
fn pbr_light_terms(light: Light, s: PbrSurface, p: vec3f) -> PbrTerms {
    var terms = PbrTerms(vec3f(0.0), vec3f(0.0), vec3f(0.0));
    let bright = (draw.counts.w & 65536u) != 0u;
    var l: vec3f;
    // The strength of the light in linear values.
    var strength = 1.0;
    // The part of an original light that does not depend on the normal (`light_terms`).
    var flat_part = 0.0;
    if light.position.w == 3.0 {
        l = normalize(-light.direction.xyz + vec3f(0.0, 0.0, 1e-20));
        terms.a = pbr_linear(light.ambient.rgb);
    } else {
        let to_light = light.position.xyz - p;
        let distance2 = dot(to_light, to_light);
        let distance = sqrt(distance2);
        l = to_light / max(distance, 0.0001);
        if (draw.counts.w & 512u) != 0u {
            if distance > light.direction.w {
                return terms;
            }
            let linear = light.attenuation.y;
            if bright && linear > 0.0 {
                strength = 1.0 / ((distance2 + 16.0) * linear * linear);
            } else {
                strength = pow(max(light_falloff(light.attenuation.xyz, distance, distance2), 0.0), 2.2);
            }
        } else {
            let falloff = light_original_falloff(light.attenuation.x, light.attenuation.z, distance2);
            strength = pow(max(falloff, 0.0), 2.2);
            flat_part = light.ambient.x;
        }
        strength *= pow(max(spot_cone(light, l) * light_end_fade(distance, light.cone.w), 0.0), 2.2);
        if (draw.counts.w & 512u) != 0u {
            terms.a = strength * pbr_linear(light.ambient.rgb);
        }
    }
    let colour_scale = select(1.0, 2.4, bright);
    let brdf_scale = select(1.0, 0.31830988, bright);
    let radiance = strength * brdf_scale * pbr_linear(colour_scale * light.diffuse.rgb);
    let specular_weight = select(1.0, mix(0.5, 1.0, s.metal), bright);
    let n_l = clamp(dot(s.n, l), 0.0, 1.0);
    terms.d = (n_l + flat_part) * radiance;
    terms.s = n_l * radiance * pbr_reflection(s, l) * specular_weight;
    return terms;
}

// The colour of a lit PBR draw before the texture stages, in linear values: `material_color` with
// the material's colours to the power 2.2.
fn pbr_material_color(d: vec3f, a: vec3f, vertex_color: vec4f) -> vec4f {
    if draw.more.x == 1u {
        return vec4f(pbr_linear(vertex_color.rgb) * (d + a) + pbr_linear(draw.material_emissive.rgb), vertex_color.a);
    }
    if draw.more.y == 1u {
        return vec4f(pbr_linear(draw.material_diffuse.rgb) * d + pbr_linear(draw.material_ambient.rgb) * a + pbr_linear(vertex_color.rgb), draw.material_diffuse.a);
    }
    return vec4f(pbr_linear(draw.material_diffuse.rgb) * d + pbr_linear(draw.material_ambient.rgb) * a + pbr_linear(draw.material_emissive.rgb), draw.material_diffuse.a);
}

// The diffuse colour of a lit PBR draw in linear values, as `pbr_material_color` takes it: the
// vertex colour when the draw takes its diffuse colour from the vertices, otherwise the
// material's diffuse colour. It multiplies the sun's specular light as it multiplies the sun's
// diffuse light (design W755 v3.5 A). The colour is clamped to 0..1, so the highlight never gets
// stronger: with multisampling, a pixel on the edge of a triangle reads the vertex colour at its
// centre, outside the triangle, where the colour can be above 1.
fn pbr_diffuse_color(vertex_color: vec4f) -> vec3f {
    var color = draw.material_diffuse.rgb;
    if draw.more.x == 1u {
        color = vertex_color.rgb;
    }
    return pbr_linear(clamp(color, vec3f(0.0), vec3f(1.0)));
}

fn extension_shade(in: VertexOut) -> vec4f {
    shadow_v = 0.0;
    shadow_map_v = 0.0;
    pbr_specular = vec3f(0.0);
    pbr_sun_specular = vec3f(0.0);
    pbr_lit = false;
    if DEBUG_VIEW == VIEW_SHADOW_LAYERS {
        shadow_layer = -1.0;
        shadow_hit = 0.0;
    }
    if (draw.counts.w & 32u) != 0u {
        // The light that the sun gives the pixel, as shadowSunEstimate: the sun of the draw
        // is in draw.extension[5] (its direction) and [7].x (its colour and visibility). A
        // draw without normals has a zero normal, as a missing input of a shader of
        // Direct3D 9 reads.
        var normal = vec3f(0.0);
        if draw.flags.y != 0u {
            normal = normalize(in.world_normal + vec3f(0.0, 0.0, 1e-20));
        }
        let x = clamp(dot(normal, -draw.extension[5].xyz), 0.0, 1.0) * draw.extension[7].x;
        var light = x / (frame.values[9].w + x);
        // The shadow of the cascades, from the view space of the draw: the cascade of the
        // distance along the view axis.
        let view_position = draw.view * vec4f(in.world_position, 1.0);
        let along = abs(view_position.z);
        if DEBUG_VIEW == VIEW_SHADOW_LAYERS {
            let choice = shadow_cascade_of(along);
            shadow_layer = choice.x;
            shadow_blend = choice.y;
        }
        let v = shadow_of_cascades(along, view_position);
        if v > 0.0 {
            if DEBUG_VIEW == VIEW_SHADOW_LAYERS {
                shadow_hit = 1.0;
            }
            shadow_v = v * light;
            shadow_map_v = v;
        }
    }
    if (draw.counts.w & 16u) == 0u {
        // No light for each pixel: the colour of the vertex stage.
        return in.color;
    }
    if draw.flags.x == 0u {
        return in.vertex_color;
    }
    // A draw with no lights of any source (the renderer's NO_LIGHTS_BIT, 32768u): no lookup
    // of the clusters, no lights of the world, no loop. The bit is a fact of the stage key, so
    // the stage shader of such a draw has none of that code.
    let no_lights = (draw.counts.w & 32768u) != 0u;
    // The PBR light (W755): a fact of the stage key (the crate's PBR_BIT) and of the frame (128).
    let pbr = draw_pbr();
    // Such a draw that is not flat-shaded: the vertex stage made its colour from the scene's
    // ambient light (`extension_no_lights_shade`). The sun's shadow above stays for each pixel.
    // Flat shading (bit 16 of `light_range.w`) is a fact of the stage key too. A PBR draw takes
    // the ambient light at the pixel, with the occlusion of its spec map.
    if no_lights && !pbr && (draw.light_range.w & 16u) == 0u {
        light_term = draw.scene_ambient.rgb;
        light_term_set = true;
        return in.color;
    }
    // A lit draw without normals: a zero normal, as the fixed function and a shader of
    // Direct3D 9 have it. The lights give it their ambient light and no diffuse light.
    var normal = vec3f(0.0);
    if draw.flags.y != 0u {
        normal = normalize(in.world_normal + vec3f(0.0, 0.0, 1e-20));
    }
    var d = vec3f(0.0);
    var a = draw.scene_ambient.rgb;
    var specular = vec3f(0.0);
    // The sun's light of a PBR draw, apart: the sun's shadow takes it (design W755 v3.4 B).
    var sun_diffuse = vec3f(0.0);
    var sun_specular = vec3f(0.0);
    var surface: PbrSurface;
    if pbr {
        surface = pbr_surface(normal, in.world_position);
        a = pbr_linear(a);
    }
    // The lights of the world (`world_lights_here`): the point lights with an end of the
    // cluster of the pixel, in place of the draw's own lights with an end. The draw keeps its
    // directional lights and its point lights with no end (`cone.w` 0): the engine's own and
    // the world's that meet its bound, which the host puts in its list (W587).
    let world = !no_lights && world_lights_here();
    // The lights of the draw, or of the cluster of the pixel when the frame has clusters.
    var first = draw.light_range.x;
    var count = select(draw.light_range.y, 0u, no_lights);
    var clustered = false;
    if !no_lights && !world && (draw.light_range.w & 1u) != 0u {
        let view_z = (draw.view * vec4f(in.world_position, 1.0)).z;
        let cluster = cluster_lights(in.clip.xy, view_z);
        if clusters.grid.w != 0u {
            first = cluster.x;
            count = cluster.y;
            clustered = true;
        }
    }
    for (var i = 0u; i < count; i++) {
        var at = first + i;
        if clustered {
            // The slot of the light in the masks of the draws, and its index: the pixel
            // takes the light only when the draw has it (the lights of its effect state).
            let entry = cluster_indexes[at];
            let slot = entry >> 16u;
            if (draw.light_mask[slot >> 7u][(slot >> 5u) & 3u] & (1u << (slot & 31u))) == 0u {
                continue;
            }
            at = entry & 0xFFFFu;
        }
        let light = lights[at];
        if world && light.position.w != 3.0 && light.cone.w > 0.0 {
            continue;
        }
        if pbr {
            let terms = pbr_light_terms(light, surface, in.world_position);
            // The game's only directional light is the sun (the weather's sky light).
            if light.position.w == 3.0 {
                sun_diffuse += terms.d;
                sun_specular += terms.s;
            } else {
                d += terms.d;
                specular += terms.s;
            }
            a += terms.a;
            continue;
        }
        let terms = light_terms(light, normal, in.world_position);
        d += terms.d;
        a += terms.a;
    }
    if world {
        let view_z = (draw.view * vec4f(in.world_position, 1.0)).z;
        let cluster = world_cluster(in.clip.xy, view_z);
        for (var i = 0u; i < cluster.y; i++) {
            if pbr {
                let terms = pbr_light_terms(world_light(cluster.x + i), surface, in.world_position);
                d += terms.d;
                specular += terms.s;
                a += terms.a;
                continue;
            }
            let terms = light_terms(world_light(cluster.x + i), normal, in.world_position);
            d += terms.d;
            a += terms.a;
        }
    }
    if pbr {
        // In the sun's shadow only the ambient light and the other lights stay: the test of the
        // cascades alone, with the fade of the shadow in the fog. A PBR draw gets no overlay.
        d += sun_diffuse * (1.0 - shadow_map_v * shadow_fog_fade(pixel_clear(in.fog)));
    }
    if DEBUG_VIEW == VIEW_LIGHTS {
        light_term = d + a;
        light_term_set = true;
    }
    if pbr {
        // The metal part has no diffuse light; the occlusion takes from the ambient light only.
        // The stages multiply the result by the base texel, so it is in gamma values.
        let diffuse_part = 1.0 - surface.metal;
        let lit = pbr_material_color(d * diffuse_part, a * surface.occlusion * diffuse_part, in.vertex_color);
        pbr_specular = specular;
        pbr_sun_specular = sun_specular * pbr_diffuse_color(in.vertex_color);
        pbr_lit = true;
        return vec4f(pbr_gamma(lit.rgb), lit.a);
    }
    return material_color(d, a, in.vertex_color);
}

// The colour of a lit draw before the texture stages, from its diffuse light `d` and its
// ambient light `a`: the three ways of a material with a vertex colour.
fn material_color(d: vec3f, a: vec3f, vertex_color: vec4f) -> vec4f {
    if draw.more.x == 1u {
        return vec4f(vertex_color.rgb * (d + a) + draw.material_emissive.rgb, vertex_color.a);
    }
    if draw.more.y == 1u {
        return vec4f(draw.material_diffuse.rgb * d + draw.material_ambient.rgb * a + vertex_color.rgb, draw.material_diffuse.a);
    }
    return vec4f(draw.material_diffuse.rgb * d + draw.material_ambient.rgb * a + draw.material_emissive.rgb, draw.material_diffuse.a);
}

// The colour of a draw lit for each pixel with no lights (the renderer's NO_LIGHTS_BIT), in the
// vertex stage: no diffuse light and the scene's ambient light, as `extension_shade` makes it
// at a pixel. The renderer calls it for such a draw that is not flat-shaded, and
// `extension_shade` takes the colour. A draw that this shade does not light for each pixel
// keeps the vertex stage's colour.
fn extension_no_lights_shade(vertex_color: vec4f, color: vec4f) -> vec4f {
    if (draw.counts.w & 1u) == 0u || (draw.counts.w & 16u) == 0u || draw.flags.x == 0u {
        return color;
    }
    return material_color(vec3f(0.0), draw.scene_ambient.rgb, vertex_color);
}

// What the water leaves of a light under water, for each colour: the light goes as the fog
// comes (`clear` 1 is no fog), and a colour that the water has less of goes first, so the
// light takes the colour of the water. A grey fog makes it darker only.
// The parameter water.light.colour (frame.values[11].x) makes the difference of the colours
// stronger. The way through the water is from the camera: the fog under water starts behind
// the camera (it is also the haze of the water around it), so its own `clear` is less than
// 1 at the camera.
fn water_transmission(clear: f32) -> vec3f {
    if draw.fog.z == 0.0 {
        return vec3f(1.0);
    }
    let distance = max(draw.fog.y - clear * (draw.fog.y - draw.fog.x), 0.0);
    let left = clamp(1.0 - distance / max(draw.fog.y, 1.0), 0.0, 1.0);
    let water = max(draw.fog_color.rgb, vec3f(1e-3));
    let rate = pow(vec3f(max(water.r, max(water.g, water.b))) / water, vec3f(max(frame.values[11].x, 1.0)));
    return pow(vec3f(left), min(rate, vec3f(16.0)));
}

// The tone curve of `render.tone_curve` for a colour with light for each pixel (`tone_curve`;
// the curve of MGE XE by default), in the mode mge only: in a global mode (`MGE_XE_TONE_AT_END`, W766
// commit 6) the colour goes on with its light above 1, and the tone step at the end of the frame
// tones it. Then the shadow, as the overlay of the Direct3D 9 path:
// the colour times 1 - v * shadecolor, with the light in the fog and the alpha of a draw that
// blends; not on a pixel with the PBR light, whose shadow takes the sun's light in
// `extension_shade`.
fn extension_finish(color: vec3f, alpha: f32, clear: f32) -> vec4f {
    var out: vec4f;
    let under_water = (draw.counts.w & 258u) == 258u;
    // The shadow fades in the fog: the overlay below and the sun's highlight of a PBR draw.
    let shadow_fade = shadow_fog_fade(clear);
    if (draw.counts.w & 16u) != 0u {
        var shaded = color;
        if draw_pbr() {
            // The specular light of the PBR shade after the stages, in linear values; the sun's
            // part goes where the map has the sun's shadow. Then the same curve as every draw
            // lit for each pixel.
            let sun_specular = pbr_sun_specular * (1.0 - shadow_map_v * shadow_fade);
            shaded = pbr_gamma(pbr_linear(color) + pbr_specular + sun_specular);
        }
        var lit = shaded;
        if !MGE_XE_TONE_AT_END {
            lit = tone_curve(frame.values[23].x, shaded);
        }
        if under_water {
            out = vec4f(lit * water_transmission(clear), alpha);
        } else {
            out = vec4f(fogged(lit, clear), alpha);
        }
    } else if under_water {
        out = vec4f(color * water_transmission(clear), alpha);
    } else {
        out = vec4f(fogged(color, clear), alpha);
    }
    // So the shadow colour of a shadow shader mod acts only on draws without PBR maps (design
    // W755 v3.4 B).
    if (draw.counts.w & 32u) != 0u && shadow_v > 0.0 && !pbr_lit {
        var v = shadow_v * shadow_fade;
        if (draw.counts.w & 64u) != 0u {
            v *= alpha;
        }
        if v >= 2.0 / 255.0 {
            out = vec4f(out.rgb * (1.0 - v * frame.values[9].xyz), out.a);
        }
    }
    if DEBUG_VIEW == VIEW_LIGHTS && light_term_set {
        // The debug view of the lights (the debug view `lights`).
        return vec4f(light_term, alpha);
    }
    if DEBUG_VIEW == VIEW_SHADOW_LAYERS {
        // The debug view of the cascades (the debug view `shadow-layers`): red, green, blue and
        // yellow, the mix of two in a blend band, and black past the last cascade.
        if shadow_layer < -0.5 {
            return vec4f(0.3, 0.3, 0.3, out.a);
        }
        let colors = array<vec3f, 5>(
            vec3f(1.0, 0.0, 0.0),
            vec3f(0.0, 1.0, 0.0),
            vec3f(0.0, 0.0, 1.0),
            vec3f(1.0, 1.0, 0.0),
            vec3f(0.0),
        );
        let cascade = min(u32(shadow_layer), 4u);
        let c = mix(colors[cascade], colors[min(cascade + 1u, 4u)], shadow_blend);
        return vec4f(c * (1.0 - 0.6 * shadow_hit), out.a);
    }
    return out;
}
";

/// True for a class of the sky: MGE_LINK_CLASS_SKY_DOME (1) to MGE_LINK_CLASS_SUN_GLARE (8).
fn sky_class(class: u32) -> bool {
    (1..=8).contains(&class)
}

/// True when a draw with these facts takes the sun's shadow (`DrawData::extension` 5 and 7):
/// it writes depth, it does not add to the picture, and it is not of the sky, whose values have
/// those places ([`sky_shader`]).
fn takes_sun_shadow(facts: &DrawFacts) -> bool {
    facts.depth_write && !(facts.blend_enable && facts.destination_blend == 2) && !sky_class(facts.class)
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
            .chain(self.debug_view.fog().then(|| debug_view::FOG_VIEW_LINE.to_owned()))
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

    fn anisotropy(&self) -> u16 {
        self.anisotropy
    }

    fn sky_map_filter(&self) -> nirender_wgpu::SkyMapFilter {
        self.sky_map_filter
    }

    fn samples(&self) -> u32 {
        self.samples
    }

    fn texture_slots(&self) -> u32 {
        self.texture_slots
    }

    fn frame_latency(&self) -> u32 {
        self.frame_latency
    }

    fn table_order(&self) -> Option<nirender_wgpu::TableOrder> {
        Some(self.table_order)
    }

    fn made_levels_ms(&self) -> Option<f64> {
        Some(f64::from(self.mip_budget_ms))
    }

    fn vsync(&self) -> bool {
        self.vsync
    }

    fn tone_at_end(&self) -> bool {
        tones_at_end(self.tone_curve)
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
        debug_assert_eq!(scene.tone_at_end, self.tone_at_end(), "one tone mode in a session");
        // `before_world` of this frame chooses the glows and the smoke again.
        self.blend_glows = false;
        self.blend_smoke = false;
        // A scene in the frame has the count of the frames that ended before it.
        self.set_watch_frame(scene.frame + 1);
        self.stop_without_hello();
        if std::mem::take(&mut self.reload_wanted) {
            self.reload_core_mods(scene);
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
        // A tune's alpha to coverage, due since the end of the last frame: the pipelines of the pass of the game, with
        // the main view's samples, before the first draw that uses them.
        if let Some(coverage) = self.live_parts.take_coverage() {
            if let Some(statics) = self.statics.as_mut() {
                statics.set_alpha_to_coverage(scene, coverage);
            }
            self.changed = self.changed.or(Some(live_parts::CHANGE));
        }
        // The tests of the cull that the main view's statics leave out (the tune `nocull`); they
        // change only at the end of a frame.
        if let Some(statics) = self.statics.as_mut() {
            statics.set_no_cull(self.live_parts.nocull());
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
        let caching = self.settings.is_some_and(|s| s.flags & USE_MENU_CACHING != 0) && flags & 64 != 0;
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
            // The wave file at the first need: a missing file leaves the engine's own plane.
            let root = &self.root;
            if let Some(waves) = self.waves.get(|| wave_file(root)) {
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
        let in_volume = self.environment.is_some_and(|e| e.flags & 16 != 0);
        // The dynamic waves: the simulation of the frame, before a water surface reads it.
        // It runs in a cell without water too, as on the Direct3D 9 path, and with distant
        // land off: Direct3D 9 simulates the waves when `isDistantCell` is false, under
        // `DYNAMIC_RIPPLES` alone (`DistantLand::renderStage0`, its else branch). Here the
        // water is the only reader, so it follows the water.
        if !self.water_on {
            pass_report::note_skipped(part::DYNAMIC_WAVES, "the water is off");
        } else if !self.ripples_enabled {
            pass_report::note_skipped(part::DYNAMIC_WAVES, "the dynamic waves are off");
        } else {
            if let Some(e) = self.environment {
                let ripples = self
                    .ripples
                    .get_or_insert_with(|| timed("the dynamic waves' pipelines", || ripples::Ripples::new(scene)));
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
        }
        // The shaders that a mod loaded or changed since the last frame.
        if let Some(post) = self.post.as_mut() {
            post.set_debug(scene, self.debug_view.post_term());
            for name in std::mem::take(&mut self.shader_states_new) {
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
        // The glare of the sun of the game (class 8) goes when a shader draws its own sun.
        // This is apart from the engine's own glare (the jump at 0x4404FB): d3d8.dll asks MWSE
        // to turn it off when its chain at the start has such a shader
        // (`MWPatches::disableSunglare`).
        let no_glare = post && self.post.as_ref().is_some_and(|post| post.no_sun_glare);
        // The shadow map: its matrices from the camera and the sun of this frame.
        let mut values = [[0.0f32; 4]; 32];
        let mut texture = None;
        self.shadow_in_frame = false;
        if let Some(shadow) = self.shadow.as_mut() {
            shadow.set_debug(&self.debug_view);
        }
        if let Some(reason) = self.shadow_skip(distant) {
            Self::note_shadow_skipped(reason);
        } else {
            if self.shadow.is_none() {
                let mut shadow = timed("the shadow map's pipelines", || Shadow::new(scene, self.shadow_resolution));
                shadow.set_debug(&self.debug_view);
                self.shadow = Some(shadow);
            }
            let light_vec = shadow::light_vector(scene.sun_direction);
            match (self.shadow.as_mut(), self.environment, light_vec) {
                (Some(shadow), Some(e), Some(light_vec)) => {
                    let eye = scene.eye.map(|v| v as f32);
                    let eye_vec = [scene.view[2], scene.view[6], scene.view[10]];
                    shadow.set_frame(
                        eye,
                        eye_vec,
                        &scene.projection,
                        self.draw_distance,
                        e.near_view_range,
                        light_vec,
                    );
                    values = shadow.frame_values(
                        e.sun_vis,
                        &scene.view,
                        eye[2] > e.sea_plane(),
                        &self.core_mods.shadow_values(),
                    );
                    texture = Some(shadow.atlas_view.clone());
                    self.shadow_in_frame = true;
                }
                (_, None, _) => Self::note_shadow_skipped("no environment record"),
                _ => Self::note_shadow_skipped("the sun has no direction"),
            }
        }
        self.choose_light();
        values[11][0] = self.tunables.get(tunables::WATER_LIGHT_COLOUR);
        values[PARTICLE_TIME_SLOT][0] = game_time(self.environment, self.started);
        values[TONE_CURVE_SLOT][0] = tone_curve_value(self.tone_curve);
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
            clouds: sky.is_some() && self.core_mods.has_sky_hooks(),
            particles: self.core_mods.has_particle_hooks(),
            blend: distant,
            // The water plane of the game is class 10; the glare of the sun is class 8.
            watched: (if water { 1 << 10 } else { 0 }) | (if no_glare { 1 << 8 } else { 0 }),
            values,
            texture,
            // A global mode tones the picture at the end of each frame, with the chain or without.
            post: post || self.menu_keeping || self.picture_without_ui_wanted() || self.end_tone().is_some(),
            // The surface of the water (`Environment::mirror_level`): what blends on its far
            // side goes into the picture before the water, so the water shows it, and what
            // blends on the side of the camera goes over the water.
            class_plane: (water && !in_volume).then(|| {
                let level = self.environment.map_or(-1.0, |e| e.mirror_level()) as f64;
                (
                    10,
                    if self.under_water() {
                        [0.0, 0.0, -1.0, level]
                    } else {
                        [0.0, 0.0, 1.0, -level]
                    },
                )
            }),
            hold: self.volumes_ready || (self.water_on && self.water_enabled && self.water.is_none()),
            lights: (self.volume_point_lights && near_volumes && self.volumes_ready)
                || self.post.as_ref().is_some_and(Post::reads_lights),
            clustered_lights: self.clustered_lights,
            world_lights: self.world_lights,
            // What animates for the shadow map in the game: the reach of the outer layer before
            // the cascades (`shadow::ANIMATION_REACH`).
            shadow_reach: if self.shadow_in_frame { shadow::ANIMATION_REACH } else { 0.0 },
            full_tier_max: Some(self.full_tier_max),
            debug_view: self.debug_view.frame_id(self.shadow_in_frame),
            debug_lines: self.debug_view.lines,
        }
    }

    /// The shadow hooks of the session now. The marker of the world shader goes up only around the
    /// first build of a text ([`Extension::world_shader_building`]).
    fn draw_shader(&self) -> Option<String> {
        let hooks = self.core_mods.world_hooks();
        Some(draw_shader_text(&hooks.shadow, hooks.particles.as_deref()))
    }

    /// Packs the lights of a world draw for the light of a pixel. A point light stays as the
    /// game gives it, with the fade of MGE XE (bit 512 of `counts.w`). With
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
        // its class: MGE_LINK_CLASS_SKY_DOME (1) to MGE_LINK_CLASS_SUN_GLARE (8). The colour of
        // the ambient is no test: a cell can have a white ambient light.
        let sky = sky_class(facts.class);
        p.shade_lights(lights, camera_z, sky);
        draw.scene_ambient = if sky {
            [1.25, 1.25, 1.25, 1.0]
        } else {
            [
                draw.scene_ambient[0] * p.ambient,
                draw.scene_ambient[1] * p.ambient,
                draw.scene_ambient[2] * p.ambient,
                draw.scene_ambient[3],
            ]
        };
        DrawLights::WithWorld
    }

    fn shade_table(&mut self, view: &[f32; 16], lights: &mut [LightData], kinds: &[DrawFacts; 8]) -> TableShade {
        // The table's draws are of the world (class 12), never of the sky.
        let mut table = TableShade {
            flags: kinds.map(|facts| self.shade_flags(&facts)),
            ..TableShade::default()
        };
        let opaque = DrawFacts {
            class: 12,
            blend_enable: false,
            source_blend: 0,
            destination_blend: 0,
            depth_write: true,
            specular_power: 0.0,
            emissive: [0.0; 4],
            particles: false,
        };
        if let Some((direction, light)) = self.shadow_sun(&opaque) {
            table.extension5 = direction;
            table.extension7 = light;
        }
        if let Some(p) = self.shade {
            p.shade_lights(lights, [view[2], view[6], view[10]], false);
            table.ambient_scale = [p.ambient; 3];
            table.radial_fog = true;
        }
        table
    }

    fn sky_shader(&self) -> Option<String> {
        Some(sky_shader_text(self.core_mods.world_hooks().sky.as_deref()))
    }

    /// The list of W317: the text without each unit of the world shader alone, then without all
    /// of them. None under the plant's `:keep` (the null test), or when the list is done.
    fn shader_fallback(&mut self, attempt: u32, error: &str) -> Option<ShaderText> {
        if attempt == 1 {
            if self.core_mods.plant_keeps(core_mods::WORLD_HOME) {
                println!("core mods: the world shader failed ({error}); MGE_XE_CORE_MOD_FAULT keeps it");
                // The helper goes on with the failed text: the marker of the world goes.
                self.core_mods.world_held(&[], error);
                return None;
            }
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
            self.tone_at_end(),
        ))
    }

    /// The marker of the world shader goes up around the first build of the text of `attempt`,
    /// for the units in it: the build that a fault of the driver can end. The plant's `:exit`
    /// ends the helper here.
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
            self.tone_at_end(),
        ))
    }

    /// The fault is no core mod's: no unit is dropped, and the marker of the world goes.
    fn world_shader_kept(&mut self, error: &str) {
        self.core_mods.world_held(&[], error);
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

    /// A home dropped a unit of the world shader since the last frame: the world takes the
    /// hooks of the session now ([`Extension::world_shader_building`] puts up its marker).
    fn world_shader_changed(&mut self) -> Option<ShaderText> {
        if !self.core_mods.take_world_changed() {
            return None;
        }
        Some(world_shader_text(
            &self.core_mods.world_hooks(),
            "of the core mods now",
            self.tone_at_end(),
        ))
    }

    /// What the host still makes, before `after_frame` and `messages` of the same frame: ARRIVED
    /// waits for it (W640 part 3).
    fn host_readiness(&mut self, ready: &HostReadiness) {
        self.readiness = *ready;
    }

    /// The events of the distant land for MGE XE (`distantLandReady` of its Lua), at the end
    /// of a frame: [`LOADED`] one time when the data of the session is loaded; [`ARRIVED`] after a
    /// game load or a jump when the statics near the camera are there and the host has made its
    /// list of stage pipelines ([`arrival`]). A wait needs two world frames: the
    /// first one asks for the statics of the new place.
    fn messages(&mut self) -> Vec<(u32, Vec<u8>)> {
        let loading = self.loading();
        if let Some(seconds) = self.slow_step.as_mut().and_then(|slow| slow.due(loading)) {
            self.slow_step = None;
            timed("the slow step of MGE_XE_SLOW_STEP", || {
                thread::sleep(Duration::from_secs(seconds))
            });
            thread::sleep(SLOW_STEP_REST);
        }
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
        if let (Some(facts), Some(watch)) = (facts, self.arrival_watch.as_mut()) {
            watch.note(Instant::now(), self.ended_frame, &facts);
        }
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
                if let Some(watch) = self.arrival_watch.take() {
                    let now = Instant::now();
                    println!("{}", watch.line(now, self.ended_frame, self.arrival_serial));
                    self.watch_until = Some(now + load_watch::WINDOW_AFTER);
                }
                self.messages_out.push(say(ARRIVED, std::mem::take(&mut self.arrival_serial)));
            }
        }
        std::mem::take(&mut self.messages_out)
    }

    /// In a frame with no world (the loading screen of a wait), the statics stream for the
    /// place of the wait; each frame counts for the wait. In a frame with no wait (the main
    /// menu before the first game load), only the work that needs no place: the end of the
    /// start check, which starts the statics and the distant lights, and the terrain's GPU
    /// objects. Each of the two does its work one time. The statics' catalog is taken in the
    /// wait, after [`DistantLand::poll_lights`] gave the statics their view layout (W648 (b)).
    fn after_frame(&mut self, scene: &SceneView) {
        self.ended_frame = scene.frame;
        self.set_watch_frame(scene.frame);
        // The host calls this in every frame, also under a menu and in the loading bar, where
        // `before_world` returns before its own test of a lost device.
        if std::mem::take(&mut self.lose_device_now) {
            println!(
                "gpu: the device is destroyed at the end of frame {} for the test of a lost device (now)",
                scene.frame
            );
            nirender_wgpu::gpu::test_loss(scene.device);
        }
        let Some((world, eye)) = self.prefetch.clone() else {
            self.finish_generation();
            self.finish_load(scene);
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
        // New tests of the cull: the next frame can draw places that need buffers.
        if self.live_parts.take_nocull_change() {
            self.changed = Some(live_parts::CHANGE);
        }
        // The Lua shapes of this frame only go, and those whose seconds have passed.
        self.lua_shapes.end_frame(game_time(self.environment, self.started));
        change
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
                        println!(
                            "{}",
                            records.describe(self.light_records.as_deref(), bytes.len(), start.elapsed())
                        );
                        self.light_records = Some(Arc::new(records));
                        self.light_records_line_due = true;
                        // The lamps take the new values.
                        self.lamp_rebuilds.inputs_changed(self.frames_seen);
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
                _ => {}
            }
            // `crash panic` and `crash fault`: a panic, or an access violation, of this program
            // on purpose, for a test of its crash data (the backtrace, the minidump, the logs
            // kept). `crash stall` holds the frame thread for 60 s: the test of the watchdog,
            // or of the plugin's own limit with `MGE_XE_WATCHDOG=0`. `crash panic hold` is the
            // panic with its dump held for good (`nirender_wgpu::hold_next_dump`): the test of
            // the plugin's limit on a dump that hangs. The plugin takes `crash panic plugin`
            // the same way.
            if let Some(kind) = core::str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.trim().strip_prefix("crash "))
            {
                match kind.trim() {
                    "panic" => panic!("a panic asked by nirender.tune"),
                    "panic hold" => {
                        nirender_wgpu::hold_next_dump();
                        panic!("a panic asked by nirender.tune, its dump held");
                    }
                    // SAFETY: the write goes to an address that no page holds: the access
                    // violation that the command asks for, and nothing else.
                    "fault" => unsafe { core::ptr::write_volatile(0x10 as *mut u32, 0) },
                    "stall" => std::thread::sleep(Duration::from_secs(60)),
                    other => println!("tune: crash {other}: not panic, panic hold, fault or stall"),
                }
                return;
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
            // `debug view <name> [term]`, `debug view off`, `debug lines <name> on|off`: the
            // debug view of the frame (`debug_view.rs`).
            if let Some(text) = core::str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.trim().strip_prefix("debug "))
            {
                println!("{}", self.debug_view.tune(text.trim()));
                return;
            }
            // `statics report <label>`: the work of the distant statics since the last report.
            if let Some(label) = core::str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.trim().strip_prefix("statics report"))
            {
                if let Some(statics) = self.statics.as_mut() {
                    statics.report(label.trim());
                }
                return;
            }
            // `grass report <x> <y> <radius>`: the grass places near a point, by model.
            if let Some(rest) = core::str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.trim().strip_prefix("grass report"))
            {
                let numbers: Vec<f32> = rest.split_whitespace().filter_map(|word| word.parse().ok()).collect();
                if let (Some(statics), [x, y, radius]) = (self.statics.as_ref(), numbers.as_slice()) {
                    statics.grass_report(*x, *y, *radius);
                }
                return;
            }
            // `skip ...`, `a2c ...` and their resets: the parts left out for a test, from the end of this frame
            // (live_parts.rs). `reset all` goes on to the parameters too.
            let text = core::str::from_utf8(bytes).unwrap_or_default();
            if let Some(line) = self.live_parts.command(text) {
                println!("tune: {line}");
                if text.trim() != "reset all" {
                    return;
                }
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
            if environment.flags & 256 != 0 && self.prefetch.is_none() {
                self.start_arrival(0);
            }
            if self.environment_watch.note(environment.time, environment.wind) {
                println!(
                    "environment: simulation time {:.1} s, wind ({:.2}, {:.2})",
                    environment.time, environment.wind[0], environment.wind[1]
                );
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
        self.near_fog = None;
        self.write_game_view(scene);
        if std::mem::take(&mut self.lose_device) {
            println!("gpu: the device is destroyed for the test of a lost device");
            nirender_wgpu::gpu::test_loss(scene.device);
        }
        if self.synchronous && !self.gpu_time_made {
            self.gpu_time_made = true;
            self.gpu_time = gpu_time::GpuTime::new(scene.device, scene.queue);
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
        // The same for the main view's distant statics; 0 in w, as a set without the handoff has
        // it, leaves out their handoff to the near scene (the tune `nocull handoff`).
        let statics_eye = if self.live_parts.nocull() & live_parts::NOCULL_HANDOFF != 0 {
            [eye[0], eye[1], eye[2], 0.0]
        } else {
            eye_range
        };
        let range = [view_range, 0.0, 0.0, 0.0];
        let land = LandUniforms {
            terrain: gpu.terrain,
            atlas: gpu.atlas,
            atlas_more: gpu.atlas_more,
            patterns: gpu.patterns,
            range,
        };
        scene.queue.write_buffer(&gpu.uniforms, 0, bytemuck::bytes_of(&land));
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
        lamps.set_frame(
            scene.queue,
            lamp_strength,
            [scene.view[2], scene.view[6], scene.view[10]],
            haze,
            motion,
        );
        let source = if lamp_grid::haze_switch().is_some() {
            "MGE_XE_LAMP_HAZE at the start"
        } else {
            "the tunable"
        };
        if let Some(line) = self.haze_route.line(&haze, source) {
            println!("{line}");
        }
        let source = if lamp_grid::flicker_switch().is_some() {
            "MGE_XE_LAMP_FLICKER at the start"
        } else {
            "the tunable"
        };
        if let Some(line) = self.flicker_route.line(motion.depth, source) {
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
        let mut drawn = 0;
        // The terrain is for an exterior; an interior cell has the statics of its own world
        // space over the clear colour.
        match self.plan.terrain {
            None => {
                pass.push_debug_group("distant land");
                drawn = gpu.draw_meshes(scene, pass, main_group, &planes);
                pass.pop_debug_group();
                pass_report::note_ran(part::TERRAIN);
            }
            Some(reason) => pass_report::note_skipped(part::TERRAIN, reason),
        }
        self.meshes_drawn += drawn;
        self.near_fog = Some(near_fog);

        // The places of the distant statics for the sets of this frame (the main view, the
        // layers of the shadow map, the mirror), chosen on the GPU in one command buffer before
        // the passes that draw them.
        let water_frame = self.water_frame(scene);
        if let Some(statics) = self.statics.as_mut() {
            let eye = [eye[0], eye[1], eye[2], 0.0];
            let fog_end = self.environment.map_or(self.settings_fog.1, |e| e.fog_end);
            let mut sets = vec![statics::CullSet {
                set: 0,
                planes,
                eye: statics_eye,
                fog_end,
            }];
            if let Some(shadow) = self.shadow.as_ref().filter(|_| self.shadow_in_frame) {
                for (cascade, viewproj) in shadow.viewproj.iter().enumerate() {
                    sets.push(statics::CullSet {
                        set: statics::SHADOW_SETS[cascade],
                        planes: crate::renderer::planes(viewproj),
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
            pass_report::note_result(part::STATICS_CULL, statics.prepare(scene, &sets));
        } else {
            pass_report::note_skipped(part::STATICS_CULL, "no distant statics");
        }
        // The points of light of the distant lamps in the dark, from the game's blend on: those
        // in the blend draw after it (`draw_held`).
        let glows_skip = if self.debug_view.fog() {
            Some(debug_view::FOG_VIEW_OUT)
        } else {
            self.glows_skip()
        };
        let glows = glows_skip.is_none();
        if let Some(reason) = glows_skip {
            pass_report::note_skipped(part::GLOW_CULL, reason);
            pass_report::note_skipped(part::GLOWS, reason);
            pass_report::note_skipped(part::GLOWS_BLEND, reason);
        } else {
            let frame = self.glow_frame(scene, eye_range, planes, &projection);
            match (self.lights.as_mut(), self.lit_block.as_ref()) {
                (Some(lights), Some(block)) => {
                    pass_report::note_result(part::GLOW_CULL, lights.prepare(scene, &frame, 0, block));
                    self.blend_glows = true;
                }
                (None, _) => {
                    pass_report::note_skipped(part::GLOW_CULL, part::NO_LIGHTS);
                    pass_report::note_skipped(part::GLOWS_BLEND, part::NO_LIGHTS);
                }
                (Some(_), None) => {
                    pass_report::note_skipped(part::GLOW_CULL, part::NO_LAMPS_HERE);
                    pass_report::note_skipped(part::GLOWS_BLEND, part::NO_LAMPS_HERE);
                }
            }
        }
        // The smoke of the distant fires and smoke effects, at day and at night, from the
        // game's blend on: the columns in the blend draw after it (`draw_held`).
        let smoke_skip = if self.debug_view.fog() {
            Some(debug_view::FOG_VIEW_OUT)
        } else {
            self.smoke_skip()
        };
        let smoke = smoke_skip.is_none();
        if let Some(reason) = smoke_skip {
            pass_report::note_skipped(part::SMOKE_CULL, reason);
            pass_report::note_skipped(part::SMOKE, reason);
            pass_report::note_skipped(part::SMOKE_BLEND, reason);
        } else {
            let frame = self.smoke_frame(eye_range, planes, &projection);
            match (self.lights.as_mut(), self.lit_block.as_ref()) {
                (Some(lights), Some(block)) => {
                    pass_report::note_result(part::SMOKE_CULL, lights.prepare_smoke(scene, &frame, 0, block));
                    self.blend_smoke = true;
                }
                (None, _) => {
                    pass_report::note_skipped(part::SMOKE_CULL, part::NO_LIGHTS);
                    pass_report::note_skipped(part::SMOKE_BLEND, part::NO_LIGHTS);
                }
                (Some(_), None) => {
                    pass_report::note_skipped(part::SMOKE_CULL, part::NO_LAMPS_HERE);
                    pass_report::note_skipped(part::SMOKE_BLEND, part::NO_LAMPS_HERE);
                }
            }
        }

        // The shadow map: the land and the statics from the sun, in passes of their own
        // that go to the GPU before the frame.
        if let Some(shadow) = self.shadow.as_mut().filter(|_| self.shadow_in_frame) {
            let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("shadow map"),
            });
            if let Some(timer) = self.gpu_time.as_ref() {
                timer.start(&mut encoder);
            }
            // Each cascade in turn: its casters into the cast texture, then its blur into its
            // square of the atlas.
            for cascade in 0..shadow::CASCADES {
                let mut pass = shadow.begin(&mut encoder);
                let viewproj = shadow.viewproj[cascade];
                let layer_view = view::View {
                    view_projection: viewproj,
                    relative: view::relative_of_product(&viewproj, eye),
                    ..main_view
                };
                views.write(scene.queue, view::SHADOW[cascade], &layer_view);
                let layer_planes = crate::renderer::planes(&viewproj);
                // The terrain casts a shadow in an exterior, as `renderShadowLayerGeneric`
                // of the Direct3D 9 path has it.
                if !scene.interior {
                    pass.set_pipeline(&gpu.shadow_pipeline);
                    pass.set_bind_group(0, views.group(view::SHADOW[cascade]), &[]);
                    for mesh in &gpu.meshes {
                        let inside = layer_planes.iter().all(|p| {
                            p[0] * mesh.center[0] + p[1] * mesh.center[1] + p[2] * mesh.center[2] + p[3] >= -mesh.radius
                        });
                        if !inside {
                            continue;
                        }
                        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                        pass.set_index_buffer(mesh.indexes.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                    }
                }
                if let Some(statics) = self.statics.as_mut() {
                    let layer_frame = statics::Frame {
                        eye: [eye[0], eye[1], eye[2], 0.0],
                        planes: layer_planes,
                        fog_end: 1.0e9,
                        time: game_time(self.environment, self.started),
                    };
                    let drawn = statics.draw(scene, &mut pass, &layer_frame, statics::SHADOW_SETS[cascade]);
                    pass_report::note_result(part::SHADOW_STATICS, drawn);
                } else {
                    pass_report::note_skipped(part::SHADOW_STATICS, NO_STATICS);
                }
                drop(pass);
                shadow.blur(&mut encoder, cascade);
            }
            if let Some(timer) = self.gpu_time.as_ref() {
                timer.stop(&mut encoder);
            }
            // With the time stamps, the GPU does the part now and the time is read.
            match self.gpu_time.as_mut() {
                Some(timer) => {
                    scene.commands.submit_now(scene.queue, encoder.finish());
                    timer.add(scene.device, gpu_time::SHADOW);
                }
                None => scene.commands.defer(encoder.finish()),
            }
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
            if let Some(timer) = self.gpu_time.as_ref() {
                timer.start(&mut encoder);
            }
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
                mirror_pass.set_pipeline(gpu.mirror_pipeline_for(scene));
                mirror_pass.set_bind_group(0, views.group(view::MIRROR), &[]);
                mirror_pass.set_bind_group(1, &gpu.group, &[]);
                for mesh in &gpu.meshes {
                    let inside = mirror_planes.iter().all(|p| {
                        p[0] * mesh.center[0] + p[1] * mesh.center[1] + p[2] * mesh.center[2] + p[3] >= -mesh.radius
                    });
                    if !inside {
                        continue;
                    }
                    mirror_pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                    mirror_pass.set_index_buffer(mesh.indexes.slice(..), wgpu::IndexFormat::Uint32);
                    mirror_pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                }
            }
            // The statics of each tier to the end of the near statics and of the fog
            // (`renderReflectedStatics`), with `reflect_near_statics`. The game draws nothing in
            // the reflection, so there is no handoff (a view range of 0, as the Direct3D 9 path
            // has it).
            let reflect_statics = self.reflect_statics;
            let statics_end = self
                .environment
                .map_or(self.settings_fog.1, |e| e.fog_end)
                .min(self.near_static_end);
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
            if let Some(timer) = self.gpu_time.as_ref() {
                timer.stop(&mut encoder);
            }
            match self.gpu_time.as_mut() {
                Some(timer) => {
                    scene.commands.submit_now(scene.queue, encoder.finish());
                    timer.add(scene.device, gpu_time::REFLECTION);
                }
                None => scene.commands.defer(encoder.finish()),
            }
        }
        let far_water_wanted = self.volumes_ready && !scene.interior && !self.under_water();
        if skipped("statics") {
            pass_report::note_skipped(part::STATICS, "left out by MGE_XE_SKIP");
        } else if let Some(statics) = self.statics.as_mut() {
            let frame = statics::Frame {
                eye: statics_eye,
                planes,
                fog_end: self.environment.map_or(self.settings_fog.1, |e| e.fog_end),
                time: game_time(self.environment, self.started),
            };
            pass.push_debug_group("distant statics");
            let drawn = statics.draw(scene, pass, &frame, 0);
            pass.pop_debug_group();
            pass_report::note_result(part::STATICS, drawn);
            // The water among the distant statics, for `draw_held`: in an exterior, above the
            // water, as `flushWaterVolumes` of the Direct3D 9 path has it. The game has the
            // cells around the player (`Environment::loaded_cells`).
            if far_water_wanted {
                let loaded = self.environment.map_or([0.0; 4], |e| e.loaded_cells());
                self.far_water = statics.far_water(eye, &planes, loaded);
            }
        } else {
            pass_report::note_skipped(part::STATICS, NO_STATICS);
        }
        if glows {
            match self.lights.as_mut() {
                Some(lights) => {
                    // The clamp of the scene and the count of T4 (W766): the glows add, One with One.
                    replay.scene_blend(pass, "distant lights past the game", distant_lights::GLOW_BLEND, None);
                    pass.push_debug_group("distant lights");
                    let drawn = lights.draw(pass, main_group, 0, scene.samples, distant_lights::GlowPart::PastTheGame);
                    pass.pop_debug_group();
                    pass_report::note_result(part::GLOWS, drawn);
                }
                None => pass_report::note_skipped(part::GLOWS, part::NO_LIGHTS),
            }
        }
        if smoke {
            match self.lights.as_mut() {
                Some(lights) => {
                    // The smoke blends with SrcAlpha and OneMinusSrcAlpha.
                    replay.scene_blend(pass, "distant smoke past the game", distant_lights::SMOKE_BLEND, None);
                    pass.push_debug_group("distant smoke");
                    let drawn = lights.draw_smoke(pass, main_group, 0, scene.samples, distant_lights::GlowPart::PastTheGame);
                    pass.pop_debug_group();
                    pass_report::note_result(part::SMOKE, drawn);
                }
                None => pass_report::note_skipped(part::SMOKE, part::NO_LIGHTS),
            }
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
            self.tier_views.orthographic += 1;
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
                self.tier_views.unserved += u64::from(not_ready.is_some());
                Self::note_view_skipped(parts, reason);
                return false;
            }
        };
        self.note_place_holder(k, scene.view_key.slot);
        if let Err(reason) = self.ensure_view_groups(scene, k) {
            self.tier_views.unserved += 1;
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
        let set_skip = if plan.glows.is_none() || plan.smoke.is_none() {
            self.ensure_glow_set(scene, k).err()
        } else {
            None
        };
        let glows_skip = plan.glows.or(set_skip);
        let glows_ready = glows_skip.is_none();
        if let Some(reason) = glows_skip {
            pass_report::note_skipped(part::GLOW_CULL, reason);
            pass_report::note_skipped(part::GLOWS, reason);
        }
        let smoke_skip = plan.smoke.or(set_skip);
        let smoke_ready = smoke_skip.is_none();
        if let Some(reason) = smoke_skip {
            pass_report::note_skipped(part::SMOKE_CULL, reason);
            pass_report::note_skipped(part::SMOKE, reason);
        }
        let lights_ready = [glows_ready, smoke_ready];
        let (Some(gpu), Some(views)) = (self.gpu.as_ref(), self.view_binding.as_ref()) else {
            Self::note_view_drawn_skipped(parts, statics_ready, lights_ready, part::NOT_MADE);
            return false;
        };
        let group = view::tier(k);
        let Some(view_group) = views.group(group) else {
            Self::note_view_drawn_skipped(parts, statics_ready, lights_ready, part::NOT_MADE);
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
        match plan.terrain {
            None => {
                pass.push_debug_group("distant land (view of its own)");
                let drawn = gpu.draw_meshes(scene, pass, view_group, &planes);
                pass.pop_debug_group();
                self.tier_views.land_draws += drawn;
                drew |= drawn > 0;
                pass_report::note_ran(part::TERRAIN);
            }
            Some(reason) => pass_report::note_skipped(part::TERRAIN, reason),
        }
        if statics_ready {
            let fog_end = self.environment.map_or(self.settings_fog.1, |e| e.fog_end);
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
                        self.tier_views.static_calls += u64::from(calls);
                        drew |= calls > 0;
                    }
                    Err(reason) => {
                        pass_report::note_skipped(part::STATICS, reason);
                        self.tier_views.unserved += 1;
                    }
                }
            } else {
                pass_report::note_skipped(part::STATICS, NO_STATICS);
            }
        }
        // The glows of the distant lights at night, as the main view has them, from the set of
        // the call (set 0 is the main view's).
        if glows_ready {
            let frame = self.glow_frame(scene, eye_range, planes, &projection);
            let block = self.lit_block.as_ref();
            if let (Some(lights), Some(block)) = (self.lights.as_mut().filter(|lights| lights.has_glows()), block) {
                pass_report::note_result(part::GLOW_CULL, lights.prepare(scene, &frame, k + 1, block));
                pass.push_debug_group("distant lights (view of its own)");
                let glowed = lights.draw(pass, view_group, k + 1, scene.samples, distant_lights::GlowPart::All);
                pass.pop_debug_group();
                pass_report::note_result(part::GLOWS, glowed);
                self.tier_views.glow_calls += 1;
                drew = true;
            } else {
                pass_report::note_skipped(part::GLOW_CULL, part::NO_LIGHTS);
                pass_report::note_skipped(part::GLOWS, part::NO_LIGHTS);
            }
        }
        // The smoke as the main view has it, after the points, from the same set.
        if smoke_ready {
            let frame = self.smoke_frame(eye_range, planes, &projection);
            let block = self.lit_block.as_ref();
            if let (Some(lights), Some(block)) = (self.lights.as_mut(), block) {
                pass_report::note_result(part::SMOKE_CULL, lights.prepare_smoke(scene, &frame, k + 1, block));
                pass.push_debug_group("distant smoke (view of its own)");
                let drawn = lights.draw_smoke(pass, view_group, k + 1, scene.samples, distant_lights::GlowPart::All);
                pass.pop_debug_group();
                pass_report::note_result(part::SMOKE, drawn);
                drew = true;
            } else {
                pass_report::note_skipped(part::SMOKE_CULL, part::NO_LIGHTS);
                pass_report::note_skipped(part::SMOKE, part::NO_LIGHTS);
            }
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
        frame.shadow = None;
        let Some(statics) = self.statics.as_mut() else {
            pass_report::note_skipped(part::GRASS, NO_STATICS);
            return;
        };
        pass.push_debug_group("grass (view of its own)");
        let did = statics.draw_grass_view(scene, pass, &frame, k);
        pass.pop_debug_group();
        self.tier_views.grass_calls += u64::from(did.drawn > 0);
        self.tier_views.grass_places += did.drawn as u64;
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

    fn wants_held(&self) -> bool {
        !self.far_water.is_empty() || self.sea_caustics().is_none() || self.blend_glows || self.blend_smoke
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
        if let Some(shadow) = self.shadow.as_ref().filter(|shadow| shadow.debug) {
            shadow.draw_debug(pass, scene.samples);
        }
    }

    /// The draws of the game near the end of their view range go into the distant land.
    /// The shader chain on the picture of the frame.
    fn post(&mut self, scene: &SceneView, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        // Under a menu: the kept picture, until a click; the frame after it draws again.
        if self.answers == FrameAnswers::UnderMenu {
            pass_report::note_skipped(part::POST, part::UNDER_MENU);
            if let Some(keep) = self.menu_keep.as_ref() {
                keep.show(scene, encoder, target);
            }
            self.menu_kept &= self.environment.is_none_or(|e| e.flags & 128 == 0);
            return;
        }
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
            if !(chain && self.run_post(scene, encoder, &kept))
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
        if !self.run_post(scene, encoder, target) {
            self.tone_without_chain(scene, encoder, target);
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
    /// not: the retained table offers them to `hold` in each frame.
    fn claims(&self, facts: &DrawFacts) -> bool {
        water::volume_marked(facts.specular_power)
    }

    /// The points of light in the game's blend, after the blend and before the water. The
    /// surfaces of water volumes that do not blend, and those that the engine did not
    /// queue, at the end of the world scene: they show what is under them. A surface that
    /// blends draws at its place in the engine's sorted queue (`held_sorted`).
    fn draw_held(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        held: &[nirender_wgpu::HeldDraw],
        replay: &mut dyn Replay,
    ) {
        // The clamp of the scene and the count of T4 (W766) before each draw that blends: the
        // glows add (One with One), the smoke blends with SrcAlpha and OneMinusSrcAlpha, and the
        // caustics multiply (DestColor with SrcColor).
        if self.blend_glows {
            replay.scene_blend(pass, "distant lights in the blend", distant_lights::GLOW_BLEND, None);
            self.draw_blend_glows(scene, pass);
        }
        if self.blend_smoke {
            replay.scene_blend(pass, "distant smoke in the blend", distant_lights::SMOKE_BLEND, None);
            self.draw_blend_smoke(scene, pass);
        }
        pass_report::on_request(&[part::VOLUMES, part::SEA_CAUSTICS]);
        let frame = match self.volume_frame(scene) {
            Ok(frame) => frame,
            Err(reason) => {
                pass_report::note_skipped(part::VOLUMES, reason);
                pass_report::note_skipped(part::SEA_CAUSTICS, reason);
                return;
            }
        };
        // The caustics under the sea first, on the picture of the game: the surfaces of volumes
        // then go over them.
        if let Some(reason) = self.sea_caustics() {
            pass_report::note_skipped(part::SEA_CAUSTICS, reason);
        } else {
            // The caustics of the sea are under the sea: in a water volume the level of the
            // frame is the top of the volume, and the ground below it outside the volume
            // would take them. The volume's own caustics are on its surface.
            let sea = self.environment.map(|e| e.sea_plane());
            let caustics_frame = self.water_frame(scene).ok().zip(sea).map(|(w, sea)| caustics::CausticsFrame {
                water_level: sea,
                time: w.time,
                sun_vis: w.sun_vis,
                fog_color_far: w.fog_color_far,
                near_view_range: self.environment.map_or(7168.0, |e| e.near_view_range),
            });
            let views = self.view_binding.as_ref();
            if let (Some(water), Some(caustics_frame), Some(views)) = (self.water.as_mut(), caustics_frame, views) {
                let intensity = self.caustics_intensity;
                let session = &self.core_mods;
                let caustics = self.caustics.get_or_insert_with(|| {
                    timed("the caustics' pipeline", || {
                        session.first_build(
                            scene.device,
                            core_mods::CAUSTICS_HOME,
                            core_mods::ModFile::Caustics,
                            |hooks| caustics::Caustics::new(scene, intensity, Water::dry_cut(), &views.layout, hooks),
                        )
                    })
                });
                caustics.intensity = intensity;
                match views.group(view::GAME) {
                    Some(game_view) => {
                        replay.scene_blend(pass, "sea caustics", caustics::BLEND, None);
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
        let far = std::mem::take(&mut self.far_water);
        // The flag is for the near surfaces: the sea plane at the top of the volume of the
        // camera goes when one was drawn.
        let near_surfaces = self.draw_surfaces(scene, pass, &frame, held, &far, true) > far.len();
        self.volumes_drawn |= near_surfaces;
    }

    /// A surface that shows through a mask of its mesh (its own stencil test, as the water of
    /// a well) is drawn in its place in the order of the game: after the mask, which the
    /// shapes before it in the mesh write, and before the shapes after it that draw over it
    /// through the same mask (the shaft of a well).
    fn held_in_place(&self, held: &nirender_wgpu::HeldDraw) -> bool {
        water::volume_marked(held.facts.specular_power) && held.stencil[0] != 0
    }

    /// A surface of a water volume that blends draws among the blends of the game, far to
    /// near: the engine draws it in its sorted queue, so a blend behind it goes first and
    /// shows through it, and a blend before it goes over it. That place is after the sea
    /// plane, which must know now that the surface will be drawn.
    fn held_sorted(&mut self, held: &nirender_wgpu::HeldDraw) -> bool {
        let sorted = water::volume_marked(held.facts.specular_power);
        self.volumes_drawn |= sorted;
        sorted
    }

    fn draw_held_in_place(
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
    fn draw_class(&mut self, class: u32, scene: &SceneView, pass: &mut wgpu::RenderPass<'static>, _replay: &mut dyn Replay) {
        match class {
            10 => {}
            // The glare of the sun is watched only when a post shader draws its own sun
            // (`FrameParameters::watched`): its draws go, and nothing is drawn in their place.
            8 => {
                pass_report::on_request(&[part::SUN_GLARE]);
                pass_report::note_skipped(part::SUN_GLARE, "a post shader draws its own sun");
                return;
            }
            // No other class is watched.
            _ => return,
        }
        pass_report::on_request(&[part::WATER_PLANE]);
        if skipped("water") {
            pass_report::note_skipped(part::WATER_PLANE, "left out by MGE_XE_SKIP");
            return;
        }
        // In a water volume whose surface was drawn, that surface is the water: the plane at
        // the top of the volume is not drawn.
        let in_volume = self.environment.is_some_and(|e| e.flags & 16 != 0);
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
        if let Some(shadow) = self.shadow.as_ref().filter(|shadow| shadow.debug) {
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
        // The view `fog` leaves the blend out: it mixes the near scene into the distant land's colour.
        if skipped("blend") || self.debug_view.fog() {
            return;
        }
        // Without the view range from the game, 7168: the top of the game's "Render Distance",
        // as for the grass.
        let near_view_range = self.environment.map_or(7168.0, |e| e.near_view_range);
        self.blend
            .get_or_insert_with(|| timed("the blend's pipeline", || blend::Blend::new(scene)))
            .draw(scene, pass, before, depth, near_view_range);
    }

    /// The water refracts the picture and reads the depth; the sea caustics read the depth
    /// only (they multiply the picture by a blend); the blend reads its arguments only.
    fn reads(&self, call: ReadingCall) -> Reads {
        match call {
            ReadingCall::Blend => Reads::NONE,
            // A frame without the chain: in a global mode the tone step at the end reads the
            // picture (W766 commit 6); in "mge" the call reads nothing.
            ReadingCall::Post if self.answers != FrameAnswers::UnderMenu && self.chain().is_some() && !self.menu_keeping => {
                Reads {
                    picture: self.end_tone().is_some(),
                    depth: false,
                }
            }
            ReadingCall::Class(class) if class != 10 => Reads::NONE,
            ReadingCall::Held(held) if held.is_empty() && self.far_water.is_empty() => {
                if self.sea_caustics().is_none() {
                    Reads::DEPTH
                } else {
                    Reads::NONE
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

    /// The start of a wait for the statics (a game load or a teleport): with the load watch, its
    /// conditions are noted from now. The record of the wait comes before the frame ends.
    fn start_arrival(&mut self, serial: u32) {
        let now = Instant::now();
        self.arrival = Some((now, 0));
        self.arrival_serial = serial;
        self.arrival_times = arrival::Times::default();
        if self.load_watch {
            self.arrival_watch = Some(load_watch::ArrivalWatch::new(now, self.ended_frame + 1));
        }
    }

    /// The frame `frame` of the load watch starts or ends: while the window is open, the lines
    /// now name it, and the statics name it in their lines.
    fn set_watch_frame(&mut self, frame: u64) {
        let open = self.load_watch
            && (self.arrival_watch.is_some() || self.watch_until.is_some_and(|until| Instant::now() <= until));
        self.watch_now = open.then_some(frame);
        if let Some(statics) = self.statics.as_mut() {
            statics.set_watch_frame(self.watch_now);
        }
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
    /// is made again, with the dry spaces it had), the grass now. A file that fails on the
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
            statics.reload_grass(scene);
        }
        // A new shadow hook may read the reflection. A reason found before stays: a water shader
        // of a mod that reads it is not listed again until the new water names it.
        let readers = Self::reflection_readers(&self.root, &self.core_mods.shadow_hooks());
        self.reflection_kept = readers.or(self.reflection_kept.take());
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
        pass_report::note_skipped(part::GLOW_CULL, of(Additions::GLOWS));
        pass_report::note_skipped(part::GLOWS, of(Additions::GLOWS));
        pass_report::note_skipped(part::SMOKE_CULL, of(Additions::GLOWS));
        pass_report::note_skipped(part::SMOKE, of(Additions::GLOWS));
    }

    /// The draws of a view of its own did not run, for `reason`, after its glows and its smoke
    /// were chosen (`[glows_ready, smoke_ready]`) or said why not.
    fn note_view_drawn_skipped(parts: Additions, statics_ready: bool, lights_ready: [bool; 2], reason: Skip) {
        let [glows_ready, smoke_ready] = lights_ready;
        if smoke_ready {
            pass_report::note_skipped(part::SMOKE_CULL, reason);
            pass_report::note_skipped(part::SMOKE, reason);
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
        if glows_ready {
            pass_report::note_skipped(part::GLOW_CULL, reason);
            pass_report::note_skipped(part::GLOWS, reason);
        }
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
        let glows = of(Additions::GLOWS).or_else(|| self.glows_skip());
        let smoke = of(Additions::GLOWS).or_else(|| self.smoke_skip());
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
            glows,
            smoke,
            grass,
            post,
            water_asked: parts.contains(Additions::WATER),
        }
    }

    /// No shadow map in the frame, for `reason`: no statics in its layers either.
    fn note_shadow_skipped(reason: Skip) {
        pass_report::note_skipped(part::SHADOW_MAP, reason);
        pass_report::note_skipped(part::SHADOW_STATICS, reason);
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
        if self.debug_view.fog() {
            return Some(debug_view::FOG_VIEW_OUT);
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
    fn run_post(&mut self, scene: &SceneView, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) -> bool {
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
        let main = self.post_main.get_or_insert_with(|| post::PostView::main(scene.device));
        let ran = post.run(main, scene, encoder, target, &variables, flags, distant, [1.0; 4]);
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
        let made = self.post_places[place].is_none();
        let view = self.post_places[place].get_or_insert_with(|| post::PostView::place(scene.device));
        let ran = if wanted > 0 {
            let ran = view::within_scope(&mut view::DeviceScope::new(scene.device), || {
                post.run(view, scene, encoder, target, &variables, flags, distant, main_point)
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
            post.run(view, scene, encoder, target, &variables, flags, distant, main_point)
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
    /// the main view has no state yet, less what the state holds now.
    fn post_bytes_needed(&self, place: usize, size: (u32, u32)) -> u64 {
        let current = self.post_places.get(place).and_then(Option::as_ref);
        let fit = current.is_some_and(|state| state.has_textures_of(size));
        let estimate = self
            .post_main
            .as_ref()
            .map_or_else(|| post::PostView::bytes_bound(size), |main| main.bytes_at(size));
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
        // The flags of the environment, as `postProcess` of the Direct3D 9 path sets them: 1
        // an interior that is not like an exterior, 2 an exterior, 4 an interior that
        // behaves as an exterior, 8 under water, 16 above, 32 the sun visible, 64 not.
        let flags = (if like_exterior { 0 } else { 1 })
            | (if scene.interior { 0 } else { 2 })
            | (if scene.interior && like_exterior { 4 } else { 0 })
            | (if frame.under_water { 8 } else { 16 })
            | (if frame.sun_vis >= 0.001 { 32 } else { 64 });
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
        if self.debug_view.fog() {
            return Some(debug_view::FOG_VIEW_OUT);
        }
        if self.interior {
            return Some("an interior");
        }
        let has_intensity = self.caustics_intensity > 0.0;
        if !has_intensity && !self.core_mods.has_caustics_hooks() {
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

    /// Draws the surfaces of water volumes among `held` and the far water `far`, with the look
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
                (
                    &*shadow.atlas_view,
                    shadow.receiver(scene.eye, axis),
                    1.0 / shadow.resolution as f32,
                )
            });
        let outdoors = self.facts.like_exterior && !scene.interior;
        let light = water::VolumeLight {
            shadow,
            shadow_values: self.core_mods.shadow_values(),
            lights: scene.lights.as_ref().filter(|_| self.volume_point_lights),
            caustics: if self.volume_caustics && outdoors {
                water::caustic_strength(self.caustics_intensity, frame.sun_vis, frame.fog_color_far)
            } else {
                0.0
            },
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
                .filter(|h| water::volume_marked(h.facts.specular_power))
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
        let light = LightFacts::of(&SceneLight::of(scene), self.per_pixel());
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
            debug: view::fog_view_lane(self.debug_view.fog()),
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
        let underwater = e.flags & 2 != 0;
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
                mirror_level: e.mirror_level(),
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
                camera_dry: e.flags & 32 != 0,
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
            mirror_level: e.mirror_level(),
            underwater,
            like_exterior: true,
            time: e.time,
            sun_pos,
            sun_vis: e.sun_vis,
            sun_color: LightFacts::of(&SceneLight::of(scene), self.per_pixel()).grass_sun,
            sky_color: e.sky_col,
            fog_color_far,
            nice_weather: e.nice_weather,
            wind: e.wind,
            draw_distance: self.draw_distance,
            land_projection: self.land_projection(scene),
            camera_dry: e.flags & 32 != 0,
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
        let light = LightFacts::of(&SceneLight::of(scene), self.per_pixel());
        Some(environment.sky(&light, scene.eye.map(|v| v as f32)))
    }

    /// The light for each pixel, by the setting `distant_land.per_pixel_lighting` and its
    /// mode, with the numbers of the weather for the sun and the ambient light.
    /// Takes the settings record over the values of mgeXE.toml when a new one came: the
    /// feature flags, the lighting mode, the HDR reaction speed, the draw distance and the
    /// ends of the static tiers. The distant land stays off when its data was not loaded
    /// at the start. The sizes of the static tiers are for the load only, as on Direct3D 9
    /// (`classifyStaticComponent` runs when the statics load). The dynamic waves, their
    /// wave height, the strength of the caustics and the interior fog end (where the water
    /// plane ends in an interior and under the water) are followed too.
    fn apply_settings(&mut self) {
        let Some(settings) = self.settings else { return };
        if self.settings_applied == Some(settings) {
            return;
        }
        let before = self.settings_applied;
        self.settings_applied = Some(settings);
        let on = |flag: u32| settings.flags & flag != 0;
        // The lights view, as `mge.render.lightDebug` sets it.
        self.debug_view.settings_word(settings.debug);
        let loaded = self.gpu.is_some() || self.loading.is_some();
        self.enabled = on(USE_DISTANT_LAND) && loaded;
        self.water_on = on(USE_DISTANT_LAND) || on(USE_DISTANT_WATER);
        self.shadows_enabled = on(USE_SHADOWS);
        self.post_enabled = on(USE_HW_SHADER);
        self.per_pixel.0 = on(USE_FFESHADER);
        self.per_pixel.1 = settings.per_pixel_mode == 1;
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
        if before.is_some_and(|b| {
            (b.water_caustics, b.water_wave_height) != (settings.water_caustics, settings.water_wave_height)
        }) {
            changes.push(format!(
                "caustics {}, wave height {}",
                settings.water_caustics, settings.water_wave_height
            ));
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

    /// The camera is under the water in this frame.
    fn under_water(&self) -> bool {
        self.environment.is_some_and(|e| e.flags & 2 != 0)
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
        self.tier_views.sets_freed += 1;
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

    /// The smoke in the game's blend that `before_world` chose for the main view
    /// ([`distant_lights::GlowPart::InTheBlend`]), after the points in the blend: with the game
    /// view and the depth of the game.
    fn draw_blend_smoke(&self, scene: &SceneView, pass: &mut wgpu::RenderPass<'static>) {
        let Some(lights) = self.lights.as_ref() else {
            pass_report::note_skipped(part::SMOKE_BLEND, part::NO_LIGHTS);
            return;
        };
        let Some(game_view) = self.view_binding.as_ref().and_then(|views| views.group(view::GAME)) else {
            pass_report::note_skipped(part::SMOKE_BLEND, part::NOT_MADE);
            return;
        };
        pass.push_debug_group("distant smoke (in the blend)");
        let drawn = lights.draw_smoke(pass, game_view, 0, scene.samples, distant_lights::GlowPart::InTheBlend);
        pass.pop_debug_group();
        pass_report::note_result(part::SMOKE_BLEND, drawn);
    }

    /// The points of light in the game's blend that `before_world` chose for the main view
    /// ([`distant_lights::GlowPart::InTheBlend`]): with the game view and the depth of the game,
    /// so that a point goes over the game's lamp as the blend takes the lamp away.
    fn draw_blend_glows(&self, scene: &SceneView, pass: &mut wgpu::RenderPass<'static>) {
        let Some(lights) = self.lights.as_ref() else {
            pass_report::note_skipped(part::GLOWS_BLEND, part::NO_LIGHTS);
            return;
        };
        let Some(game_view) = self.view_binding.as_ref().and_then(|views| views.group(view::GAME)) else {
            pass_report::note_skipped(part::GLOWS_BLEND, part::NOT_MADE);
            return;
        };
        pass.push_debug_group("distant lights (in the blend)");
        let drawn = lights.draw(pass, game_view, 0, scene.samples, distant_lights::GlowPart::InTheBlend);
        pass.pop_debug_group();
        pass_report::note_result(part::GLOWS_BLEND, drawn);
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
        let light = LightFacts::of(&SceneLight::of(scene), self.per_pixel());
        let (sun_color, ambient) = (light.grass_sun, light.lit_ambient);
        statics::GrassFrame {
            // The view range of the game is the end of the grass. Without it from the game,
            // 7168 units: the top of the game's "Render Distance" (2500 to 7168, default 4834),
            // which the Direct3D 9 path sets at the load. This mode does not set it.
            eye: [eye[0], eye[1], eye[2], environment.map_or(7168.0, |e| e.near_view_range)],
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
            // The shadow map of the frame (an exterior or a cell like one, with shadows on),
            // as `renderGrassInst` of the Direct3D 9 path.
            shadow: self
                .shadow
                .as_ref()
                .filter(|_| self.shadow_in_frame)
                .map(|shadow| statics::GrassShadow {
                    atlas: shadow.atlas_view.clone(),
                    cascades: shadow.receiver(scene.eye, [scene.view[2], scene.view[6], scene.view[10]]),
                    rcp: 1.0 / shadow.resolution as f32,
                    sun_vis: environment.map_or(0.0, |e| e.sun_vis),
                    day: self.shadow_day,
                    above_sea: eye[2] > environment.map_or(-1.0, |e| e.sea_plane()),
                    edge: self.tunables.get(tunables::GRASS_SHADOW) > 1.5,
                })
                .filter(|_| self.tunables.get(tunables::GRASS_SHADOW) > 0.5),
            shadow_values: self.core_mods.shadow_values(),
        }
    }

    /// The bits of `counts.w` that `shade` sets for a draw with these facts: 1 the extension
    /// shades, 2 a draw that adds (no fog colour), 16 and 128 the light for each pixel, 32 the
    /// sun's shadow, 64 the shadow takes the alpha, 256 a draw that adds under water, 512 the
    /// game's lights with MGE XE's fade (not the original lights), 65536 the bright light of the
    /// PBR path ([`PBR_BRIGHT_BIT`]). A particle system with the
    /// light of the original engine ([`DistantLand::takes_engine_light`]) has none of 16, 128 and
    /// 512. The renderer adds its own [`nirender_wgpu::NO_LIGHTS_BIT`] (32768) after `shade` for a
    /// draw lit for each pixel with no lights.
    fn shade_flags(&self, facts: &DrawFacts) -> u32 {
        // A draw that adds to the picture (a glow, a spell, a bug) under water: its light goes
        // to the colour of the water with the distance, and the fog adds no colour to it.
        let adds = facts.adds_to_picture();
        let mut bits = 0;
        if adds && self.under_water() {
            bits |= 1 | 2 | 256;
        }
        if self.shade.is_none() && !(self.shadow.is_some() && self.shadow_in_frame) {
            return bits;
        }
        if self.shadow_sun(facts).is_some() {
            bits |= 1 | 32;
            if facts.blend_enable {
                bits |= 64;
            }
        }
        let Some(p) = self.shade.filter(|_| !self.takes_engine_light(facts)) else {
            return bits | 1;
        };
        bits |= 16 | 128;
        if !p.original {
            bits |= 512;
        }
        if p.bright {
            bits |= PBR_BRIGHT_BIT;
        }
        bits | 1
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
    /// direction and the light it gives, as shadowSunEstimate takes it (with the multiplier
    /// of the per-pixel light). The sun is the scene's (the weather's sky light), so the
    /// lights of a draw do not change the shadow. A scene without a sun gives no shadow.
    fn shadow_sun(&self, facts: &DrawFacts) -> Option<([f32; 4], [f32; 4])> {
        let shadows = self.shadow.is_some() && self.shadow_in_frame;
        if !shadows || !takes_sun_shadow(facts) {
            return None;
        }
        let (d, diffuse) = self.scene_sun?;
        let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-12);
        let mult = self.shade.map_or(1.0, |p| p.sun);
        let sun_vis = self.environment.map_or(0.0, |e| e.sun_vis);
        let light = shadow::sun_light([diffuse[0], diffuse[1], diffuse[2]], sun_vis, self.shadow_day) * mult;
        Some(([d[0] / length, d[1] / length, d[2] / length, 0.0], [light, 0.0, 0.0, 0.0]))
    }

    /// The fade of a near light in the cell, which a distant lamp takes too: the number of
    /// radii where a light ends, 0 when the light for each pixel is not on in the cell or the
    /// fade is off (the page, section 2.2).
    fn lamp_fade(&self, interior: bool) -> f32 {
        let (on, interiors_only, fade, _) = self.per_pixel;
        if on && (interior || !interiors_only) { fade } else { 0.0 }
    }

    /// A distant lamp is packed as MGE XE on Direct3D 9 packs a near light when the near lights
    /// of the cell are (`distant_land.per_pixel_original_lights`).
    fn lamp_original(&self, interior: bool) -> bool {
        let (on, interiors_only, _, original) = self.per_pixel;
        on && (interior || !interiors_only) && original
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
            match (self.lights.as_ref(), self.lit_block.as_ref()) {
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
        let (on, interiors_only, fade, original) = self.per_pixel;
        if !on || (interiors_only && !self.interior) {
            return None;
        }
        // The numbers of the environment packet: those of the weather in an exterior and in
        // an interior that is like one, and 1 in each other interior, as `adjustFog` of the
        // Direct3D 9 path has them.
        let (sun, ambient) = self.environment.map_or((1.0, 1.0), |e| (e.light_sun_mult, e.light_amb_mult));
        Some(PerPixel {
            sun,
            ambient,
            fade,
            original,
            bright: self.pbr_bright,
        })
    }
}

#[cfg(test)]
mod data_place_tests {
    use super::*;

    #[test]
    fn the_folder_of_the_program_as_the_root_is_one_place() {
        let exe = std::env::current_exe().unwrap();
        let folder = exe.parent().unwrap();
        // The root is the folder of this program: the root's place and the program's place
        // are one.
        let places = data_places(folder, "shaders/water");
        let in_folder = places.iter().filter(|place| place.starts_with(folder)).count();
        assert_eq!(in_folder, 1, "{places:?}");
    }

    #[test]
    fn a_place_has_one_kind_of_separator() {
        // Path equality ignores the kind of separator, so the test compares the texts.
        let places = data_places(Path::new("game"), "shaders/core/XE Common.wgsl");
        let expected = ["game", "Data Files", "shaders", "core", "XE Common.wgsl"]
            .iter()
            .collect::<PathBuf>();
        assert_eq!(shown(&places[0]), shown(&expected));
    }

    #[test]
    fn a_path_for_the_log_has_no_prefix() {
        assert_eq!(
            shown(Path::new(r"\\?\D:\Mods\a\shaders\water\x.wgsl")),
            r"D:\Mods\a\shaders\water\x.wgsl"
        );
        assert_eq!(shown(Path::new("Data Files/x.wgsl")), "Data Files/x.wgsl");
    }
}

#[cfg(test)]
mod land_near_tests {
    use super::*;

    /// The game's own near plane (1) leaves the land's near plane at 64, as for the main view; a
    /// mirror with its near plane at 300 moves it to 300, and a nearer one (4) does not move it.
    #[test]
    fn the_land_never_starts_before_the_near_plane_of_its_view() {
        assert_eq!(land_near(1.0), NEAR - 1e-2);
        assert_eq!(land_near(4.0), NEAR - 1e-2);
        assert_eq!(land_near(300.0), 300.0);
    }

    /// A perspective projection of Direct3D has 1 at m[2][3]; an orthographic one has 0.
    #[test]
    fn an_orthographic_projection_is_not_perspective() {
        let mut perspective = [0.0f32; 16];
        perspective[11] = 1.0;
        assert!(is_perspective(&perspective));
        assert!(!is_perspective(&[0.0; 16]));
    }
}

#[cfg(test)]
mod shader_tests {
    use super::*;

    /// The shaders of the land compile as the device checks them: the terrain of the main
    /// view and the mirror, and the caster of the shadow map.
    #[test]
    fn the_land_shaders_are_valid() {
        let land = land_source();
        shader_check::check("distant land", &land).unwrap();
        shader_check::assert_entry_returns_through_the_store("distant land", &land, core_files::STORED_FS);
        let shadow = land_shadow_source();
        shader_check::check("distant land shadow", &shadow).unwrap();
    }

    /// The land's shader takes no core mod (D498, test 7): its source names none of the hooks,
    /// so a core mod cannot replace a part of the lamps' haze in it.
    #[test]
    fn the_land_shader_names_no_hook() {
        let land = land_source();
        let hooks = core_mods::hook_names();
        assert_eq!(hooks.len(), 9);
        for hook in hooks {
            assert!(!land.contains(hook), "the land's shader names the hook {hook}");
        }
    }

    /// The world shader of the host with the text of this extension compiles as the device
    /// checks it: the sky part and the draw part joined as `extension_shaders` of
    /// `nirender_wgpu` joins them, through the host's own `world_shader_source`. Both texture
    /// tiers: tier A with the binding arrays of its request, tier C with the request of every
    /// adapter.
    #[test]
    fn the_world_shader_with_the_extension_is_valid() {
        check_world_source(core_mods::CoreMods::built_in().shadow_hooks(), None).unwrap();
    }

    /// Each home of the shadow hooks takes the built-in hooks, and the world shader has each
    /// hook once.
    /// Each home of the shadow hooks gives their library with the signatures of the interface.
    #[test]
    fn the_homes_of_the_shadow_hooks_give_their_library() {
        let hooks = core_mods::CoreMods::built_in();
        for (name, source) in [
            ("world", world_source(hooks.shadow_hooks(), None)),
            ("grass", statics::grass_source(hooks.shadow_hooks(), hooks.grass_hooks())),
            ("water volume", water::volume_source(hooks.shadow_hooks())),
        ] {
            assert_eq!(
                core_mods::library_differences(core_mods::SHADOW_LIBRARY, &source),
                Vec::<String>::new(),
                "{name}"
            );
        }
    }

    /// The interface of the clouds hook is the crate's: `CloudPixel` has the same members and
    /// `cloud_texture` the same signature in the world shader as in the stub that checks a file
    /// alone, and the world shader with a clouds hook gives the library of the interface.
    #[test]
    fn the_clouds_interface_is_the_world_shader_s() {
        use nirender_wgpu::wgpu::naga;
        let file = "//! interface: mge-xe-core 1\nfn clouds_color(p: CloudPixel) -> vec4f { return p.color * cloud_texture(p.texcoords) * sky_fog_color(p.direction); }\n";
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        let source = world_source(core_mods::CoreMods::built_in().shadow_hooks(), mods.sky_hooks());
        assert_eq!(
            core_mods::library_differences(core_mods::SKY_LIBRARY, &source),
            Vec::<String>::new()
        );
        assert_eq!(
            core_mods::library_differences(core_mods::SKY_INTERFACE, &source),
            Vec::<String>::new()
        );
        let members = |text: &str| {
            let module = naga::front::wgsl::parse_str(text).unwrap();
            module
                .types
                .iter()
                .find_map(|(_, kind)| match (&kind.inner, kind.name.as_deref()) {
                    (naga::TypeInner::Struct { members, .. }, Some("CloudPixel")) => Some(
                        members
                            .iter()
                            .map(|m| (m.name.clone(), format!("{:?}", module.types[m.ty].inner)))
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .expect("CloudPixel")
        };
        assert_eq!(members(core_mods::SKY_INTERFACE), members(&source));
    }

    /// The crate's rewrite for the stage shaders gives a text for each kind of stage key on the
    /// world shader of this helper: the crate's text joined with the sky part, the draw part and
    /// the built-in shadow hooks, alone and with the clouds hook of a Sky file, in both texture
    /// tiers and in each world variant of a debug view. The crate tests the rewrite on its own
    /// text; a part of this extension's text that the rewrite cannot take shows only here, with
    /// the kind of key, the part that refused and the count of its matches. A failed rewrite
    /// draws the same picture on the uber-shader, so no picture shows it.
    #[test]
    fn the_stage_rewrite_takes_the_world_shader_of_the_helper() {
        use nirender_wgpu::debug_lines::view_id;
        let shadow_hooks = core_mods::CoreMods::built_in();
        let file = "//! interface: mge-xe-core 1\nfn clouds_color(p: CloudPixel) -> vec4f { return p.color * cloud_texture(p.texcoords) * sky_fog_color(p.direction); }\n";
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        let clouds_hook = mods.sky_hooks().expect("the hook of the file");
        for (name, sky_hooks) in [("no Sky file", None), ("a clouds hook", Some(clouds_hook))] {
            let tier_a = world_source(shadow_hooks.shadow_hooks(), sky_hooks);
            let tier_c = nirender_wgpu::tier_c_shader_source(&tier_a);
            for (tier, source) in [("tier a", tier_a), ("tier c", tier_c)] {
                let no_refusal = Vec::<String>::new();
                assert_eq!(nirender_wgpu::stage_rewrite_refusals(&source), no_refusal, "{name}, {tier}");
                for id in [view_id::LIGHTS, view_id::SHADOW_LAYERS, view_id::FOG] {
                    let variant = nirender_wgpu::world_variant_source(&source, id).expect("the DEBUG_VIEW line");
                    assert_eq!(
                        nirender_wgpu::stage_rewrite_refusals(&variant),
                        no_refusal,
                        "{name}, {tier}, world variant {id}"
                    );
                }
            }
        }
        // The null: the same text without the end mark of the crate's stage facts gives a refusal.
        // When the crate changes the mark, change this text with it.
        let mark = "// STAGE FACTS END";
        let whole = world_source(shadow_hooks.shadow_hooks(), None);
        assert_eq!(whole.matches(mark).count(), 1, "the mark of the crate");
        let refusals = nirender_wgpu::stage_rewrite_refusals(&whole.replace(mark, "// no mark"));
        assert!(
            refusals
                .iter()
                .any(|refusal| refusal.contains("the end mark of the stage facts")),
            "{refusals:?}"
        );
    }

    /// The draws of the sky take no sun shadow: their values hold slots 5 and 7, also for a sky
    /// draw that writes depth.
    #[test]
    fn the_sky_takes_no_sun_shadow() {
        let mut facts = nirender_wgpu::TABLE_KINDS[1];
        facts.depth_write = true;
        facts.blend_enable = false;
        facts.class = 0;
        assert!(takes_sun_shadow(&facts));
        for class in 1..=8 {
            facts.class = class;
            assert!(!takes_sun_shadow(&facts), "class {class}");
        }
        facts.class = 9;
        assert!(takes_sun_shadow(&facts));
    }

    /// A Sky file joins the world shader only with its clouds hook; a file without the hook,
    /// and a file that breaks a rule, leave the clouds as the game draws them.
    #[test]
    fn a_sky_file_gives_the_clouds_hook() {
        let copy = "//! interface: mge-xe-core 1\nfn clouds_color(p: CloudPixel) -> vec4f { return p.color * cloud_texture(p.texcoords); }\n";
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", copy)], &[], &[], &sky_homes());
        let hooks = mods.sky_hooks().expect("the hook of the file");
        let source = world_source(core_mods::CoreMods::built_in().shadow_hooks(), Some(hooks));
        assert_eq!(source.matches("fn clouds_color(").count(), 1);
        assert_eq!(source.matches("fn extension_clouds_color(").count(), 1);
        for file in [
            "//! interface: mge-xe-core 1\nfn mod_nothing() -> f32 { return 1.0; }\n",
            "//! interface: mge-xe-core 1\nfn clouds_color(p: CloudPixel) -> vec3f { return p.color.rgb; }\n",
            "//! interface: mge-xe-core 1\nfn helper(p: CloudPixel) -> vec4f { return p.color; }\n",
            "fn clouds_color(p: CloudPixel) -> vec4f { return p.color; }\n",
        ] {
            let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
            assert!(mods.sky_hooks().is_none(), "{file}");
        }
        let plain = world_source(core_mods::CoreMods::built_in().shadow_hooks(), None);
        assert!(!plain.contains("fn clouds_color(") && !plain.contains("fn sky_time("));
    }

    /// A clouds hook may call each function of its library, and read the clouds' texture in a
    /// loop and in a branch, with constants and helpers of its own: the world shader takes it.
    #[test]
    fn a_clouds_hook_may_use_its_whole_library() {
        let file = "//! interface: mge-xe-core 1
const mod_reads: i32 = 3;
fn mod_light() -> vec3f {
    return sky_sun_color() * sky_sun_visibility() + sky_ambient_color() + sky_color_value() * 0.0 + sky_fog_far_color() * 0.0;
}
fn clouds_color(p: CloudPixel) -> vec4f {
    var sum = vec4f(0.0);
    for (var i = 0; i < mod_reads; i++) {
        sum += cloud_texture(p.texcoords + f32(i) * 0.01 * p.direction.xy + vec2f(sky_time() * 0.001));
    }
    if dot(p.direction, sky_sun_position()) > 0.9 {
        sum += cloud_texture(p.texcoords * 2.0);
    }
    let fog = sky_fog_color(p.direction);
    let light = mix(mod_light(), fog.rgb, 0.5);
    let shade = p.color.rgb * light * sum.rgb / f32(mod_reads + 1);
    return vec4f(shade + vec3f(p.pixel.x * 0.0), p.color.a * sum.a);
}
";
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        assert!(mods.sky_hooks().is_some());
    }

    /// The sky file of the pack "Watch the Skies - wgpu shaders" (W609): its clouds hook passes the
    /// check of its home, and the world shader takes it.
    #[test]
    fn the_watch_the_skies_pack_gives_the_clouds_hook() {
        let file = include_str!("../../ports/Watch the Skies - wgpu shaders/shaders/core-mods/XE Mod Sky.wgsl");
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        let hooks = mods.sky_hooks().expect("the hook of the pack's file");
        let source = world_source(core_mods::CoreMods::built_in().shadow_hooks(), Some(hooks));
        assert_eq!(source.matches("fn clouds_color(").count(), 1);
        assert_eq!(source.matches("fn extension_clouds_color(").count(), 1);
    }

    /// The core mods of a Particles file, checked with the home of the particle hook.
    fn particle_mods(file: &str) -> core_mods::CoreMods {
        core_mods::CoreMods::of_files_with_particles(&[("Particles.wgsl", file)], &[], &[], &[], &particle_homes())
    }

    /// The sky file of the pack of the older Watch the Skies (W609): its clouds hook passes the
    /// check of its home, and the world shader takes it.
    #[test]
    fn the_older_watch_the_skies_pack_gives_the_clouds_hook() {
        let file = include_str!(
            "../../ports/Watch the Skies (older, Morrowind Refreshed) - wgpu shaders/shaders/core-mods/XE Mod Sky.wgsl"
        );
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        let hooks = mods.sky_hooks().expect("the hook of the pack's file");
        let source = world_source(core_mods::CoreMods::built_in().shadow_hooks(), Some(hooks));
        assert_eq!(source.matches("fn clouds_color(").count(), 1);
        assert_eq!(source.matches("fn extension_clouds_color(").count(), 1);
    }

    /// The sample file of the mod authors' page (docs/core-mods.md, the particle hook): the
    /// first `wgsl` block after the section's heading.
    fn particle_sample() -> &'static str {
        let page = include_str!("../../docs/core-mods.md");
        let section = &page[page.find("## The particle hook").expect("the section")..];
        // The page's lines end in CRLF in a checkout with Windows line ends.
        let fence = &section[section.find("```wgsl").expect("the sample")..];
        let block = &fence[fence.find('\n').expect("the line of the fence") + 1..];
        &block[..block.find("```").expect("the end of the sample")]
    }

    /// The interface of the particle hook is the crate's: `ParticlePixel` has the same members and
    /// `particle_texture` and `particle_adds` the same signatures in the world shader as in the
    /// stub that checks a file alone, and the world shader with a particle hook gives the library
    /// of the interface; `particle_time` reads the slot of the frame that the frame writes.
    #[test]
    fn the_particle_interface_is_the_world_shader_s() {
        use nirender_wgpu::wgpu::naga;
        let mods = particle_mods(particle_sample());
        let hooks = mods.particle_hooks().expect("the hook of the sample");
        let source = world_source_with_particles(core_mods::CoreMods::built_in().shadow_hooks(), None, Some(hooks));
        for interface in [core_mods::PARTICLE_LIBRARY, core_mods::PARTICLE_INTERFACE] {
            assert_eq!(core_mods::library_differences(interface, &source), Vec::<String>::new());
        }
        let members = |text: &str| {
            let module = naga::front::wgsl::parse_str(text).unwrap();
            module
                .types
                .iter()
                .find_map(|(_, kind)| match (&kind.inner, kind.name.as_deref()) {
                    (naga::TypeInner::Struct { members, .. }, Some("ParticlePixel")) => Some(
                        members
                            .iter()
                            .map(|m| (m.name.clone(), format!("{:?}", module.types[m.ty].inner)))
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .expect("ParticlePixel")
        };
        assert_eq!(members(core_mods::PARTICLE_INTERFACE), members(&source));
        assert!(PARTICLE_LIBRARY_BODIES.contains(&format!("frame.values[{PARTICLE_TIME_SLOT}].x")));
    }

    /// A Particles file joins the world shader only with its particle hook; a file without the
    /// hook, and a file that breaks a rule, leave the particles as the game draws them. The
    /// sample of the mod authors' page passes.
    #[test]
    fn a_particles_file_gives_the_particle_hook() {
        let copy = "//! interface: mge-xe-core 1\nfn particle_color(p: ParticlePixel) -> vec4f { return p.color; }\n";
        let mods = particle_mods(copy);
        let hooks = mods.particle_hooks().expect("the hook of the file");
        let source = world_source_with_particles(core_mods::CoreMods::built_in().shadow_hooks(), None, Some(hooks));
        assert_eq!(source.matches("fn particle_color(").count(), 1);
        assert_eq!(source.matches("fn extension_particle_color(").count(), 1);
        assert!(source.contains("{ return particle_color(p); }"));
        for file in [
            "//! interface: mge-xe-core 1\nfn mod_nothing() -> f32 { return 1.0; }\n",
            "//! interface: mge-xe-core 1\nfn particle_color(p: ParticlePixel) -> vec3f { return p.color.rgb; }\n",
            "//! interface: mge-xe-core 1\nfn helper(p: ParticlePixel) -> vec4f { return p.color; }\n",
            "//! interface: mge-xe-core 2\nfn particle_color(p: ParticlePixel) -> vec4f { return p.color; }\n",
            "fn particle_color(p: ParticlePixel) -> vec4f { return p.color; }\n",
        ] {
            assert!(particle_mods(file).particle_hooks().is_none(), "{file}");
        }
        let plain = world_source(core_mods::CoreMods::built_in().shadow_hooks(), None);
        assert!(!plain.contains("fn particle_color(") && !plain.contains("fn particle_time("));
        assert_eq!(
            plain.matches("fn extension_particle_color(").count(),
            1,
            "the crate's plain one"
        );
        assert!(particle_mods(particle_sample()).particle_hooks().is_some(), "the sample");
        // The replay gate's fixture, in the sibling checkout of the crate (Cargo.toml's path).
        let fixture = include_str!("../../../nirender-plugin/tools/hook-fixtures/XE Mod Particles.wgsl");
        assert!(particle_mods(fixture).particle_hooks().is_some(), "the gate's fixture");
    }

    /// The crate's rewrite for the stage shaders takes the world shader with a particle hook, in
    /// both texture tiers.
    #[test]
    fn the_stage_rewrite_takes_the_world_shader_with_a_particle_hook() {
        let mods = particle_mods(particle_sample());
        let hooks = mods.particle_hooks().expect("the hook of the sample");
        let tier_a = world_source_with_particles(core_mods::CoreMods::built_in().shadow_hooks(), None, Some(hooks));
        let tier_c = nirender_wgpu::tier_c_shader_source(&tier_a);
        for (tier, source) in [("tier a", tier_a), ("tier c", tier_c)] {
            assert_eq!(nirender_wgpu::stage_rewrite_refusals(&source), Vec::<String>::new(), "{tier}");
        }
    }

    #[test]
    fn the_homes_of_the_shadow_hooks_take_the_built_ins() {
        let hooks = core_mods::CoreMods::built_in();
        for home in shadow_homes() {
            (home.check)(hooks.shadow_hooks()).unwrap_or_else(|problem| panic!("{}: {problem}", home.name));
        }
        let source = world_source(hooks.shadow_hooks(), None);
        assert_eq!(source.matches("fn shadow_delta(").count(), 0);
        assert_eq!(source.matches("fn shadow_esm(").count(), 1);
        assert_eq!(source.matches("fn shadow_of_cascades(").count(), 1);
        assert!(!DRAW_SHADER.contains("fn shadow_esm(") && !DRAW_SHADER.contains("fn shadow_of_cascades("));
    }

    /// The cone of a spot light has one home, `nirender_wgpu::spot`: the draw part calls it in
    /// both forms of `light_terms` (the game's lights and the original lights) and once in
    /// `pbr_light_terms` (W755), and has no cone of its own, and the world shader with the draw
    /// part has the crate's text once.
    #[test]
    fn the_draw_shader_takes_the_cone_of_the_crate() {
        assert_eq!(
            DRAW_SHADER.matches("spot_cone(light, ").count(),
            3,
            "one call in each form of light_terms, one in pbr_light_terms"
        );
        assert!(!DRAW_SHADER.contains("fn spot_cone") && !DRAW_SHADER.contains("light.cone.x"));
        let source = world_source(core_mods::CoreMods::built_in().shadow_hooks(), None);
        assert_eq!(source.matches(nirender_wgpu::spot::WGSL).count(), 1);
        assert_eq!(source.matches("fn spot_cone").count(), 1);
    }

    /// W587: in the mode `world` the draw's own list skips only its point lights with an end,
    /// which come from the world's clusters; its point lights with no end (the engine's own and
    /// the world's that meet its bound) stay. The null: the skip of every point light, the text
    /// before W587, that lost the engine's lights with no end.
    #[test]
    fn the_world_mode_keeps_the_draws_lights_with_no_end() {
        assert_eq!(
            DRAW_SHADER
                .matches("if world && light.position.w != 3.0 && light.cone.w > 0.0 {")
                .count(),
            1
        );
        assert!(!DRAW_SHADER.contains("if world && light.position.w != 3.0 {"));
    }

    /// The draw part reads the crate's bit of a draw with no lights by its number: the number
    /// in the WGSL is the crate's constant, and the bit is outside the extension's own bits.
    #[test]
    fn the_draw_shader_reads_the_crates_no_lights_bit() {
        let bit = format!("(draw.counts.w & {}u) != 0u", nirender_wgpu::NO_LIGHTS_BIT);
        assert_eq!(DRAW_SHADER.matches(bit.as_str()).count(), 1);
        let own = 1 | 2 | 16 | 32 | 64 | 128 | 256 | 512;
        assert_eq!(own & nirender_wgpu::NO_LIGHTS_BIT, 0);
        // The crate's PBR bit (W755) is outside them too: the crate sets it, and the draw part
        // reads it only through the crate's `draw_pbr`.
        assert_eq!(own & nirender_wgpu::PBR_BIT, 0);
        assert!(!DRAW_SHADER.contains(&format!("{}u", nirender_wgpu::PBR_BIT)));
        assert_eq!(DRAW_SHADER.matches("draw_pbr()").count(), 2);
    }

    /// W755 v3.4 A: "bright" divides the diffuse and the specular light of each light by pi, the
    /// sun too, as OpenMW's PBR shaders. The ambient light of a light does not take the factor.
    /// The null: the text of fa39c343, whose radiance had no factor.
    #[test]
    fn the_bright_pbr_light_divides_by_pi() {
        assert!((0.318_309_88_f32 - std::f32::consts::FRAC_1_PI).abs() < 1e-7);
        assert_eq!(
            DRAW_SHADER
                .matches("let brdf_scale = select(1.0, 0.31830988, bright);")
                .count(),
            1
        );
        assert_eq!(
            DRAW_SHADER
                .matches("let radiance = strength * brdf_scale * pbr_linear(colour_scale * light.diffuse.rgb);")
                .count(),
            1
        );
        assert!(!DRAW_SHADER.contains("let radiance = strength * pbr_linear("));
        assert_eq!(
            DRAW_SHADER
                .matches("terms.a = strength * pbr_linear(light.ambient.rgb);")
                .count(),
            1
        );
    }

    /// W755 v3.4 B: on a pixel with the PBR light, the sun's shadow takes the sun's diffuse light
    /// in `extension_shade` (the test of the cascades, with the fade in the fog), and the overlay
    /// of the shadow colour does not act. The null: the text of fa39c343, whose `d` had the sun
    /// and whose overlay acted on every draw. The fade before the stages takes the crate's
    /// `clear`: the crate's fragment stage has the same line.
    #[test]
    fn the_suns_shadow_takes_the_suns_light_of_a_pbr_pixel() {
        assert_eq!(DRAW_SHADER.matches("sun_diffuse += terms.d;").count(), 1);
        assert_eq!(
            DRAW_SHADER
                .matches("d += sun_diffuse * (1.0 - shadow_map_v * shadow_fog_fade(pixel_clear(in.fog)));")
                .count(),
            1
        );
        assert_eq!(DRAW_SHADER.matches("pbr_lit = true;").count(), 1);
        assert_eq!(DRAW_SHADER.matches("&& shadow_v > 0.0 && !pbr_lit {").count(), 1);
        assert!(!DRAW_SHADER.contains("&& shadow_v > 0.0 {"));

        let crate_shader = include_str!("../../../nirender-plugin/host/src/shader.wgsl");
        assert_eq!(
            crate_shader
                .matches("clear = clamp((fog.y - inp.fog) / max(fog.y - fog.x, 0.0001), 0.0, 1.0);")
                .count(),
            1
        );
        assert_eq!(
            DRAW_SHADER
                .matches("return clamp((fog.y - fog_distance) / max(fog.y - fog.x, 0.0001), 0.0, 1.0);")
                .count(),
            1
        );
    }

    /// W755 v3.5 A: the sun's specular light of a PBR pixel is multiplied by the draw's diffuse
    /// colour (the vertex colour or the material's), as its diffuse light is. The point lights'
    /// specular light does not change. The colour is clamped to 0..1 (Reviewer f603dce31, C2):
    /// with multisampling, an edge pixel reads the vertex colour outside its triangle, above 1.
    /// The null: the text of d34c9e8e, whose sun's specular light had no such colour, and of
    /// d09bf904, which had no clamp.
    #[test]
    fn the_suns_specular_light_takes_the_draws_diffuse_colour() {
        assert_eq!(
            DRAW_SHADER
                .matches("\nfn pbr_diffuse_color(vertex_color: vec4f) -> vec3f {")
                .count(),
            1
        );
        assert_eq!(
            DRAW_SHADER
                .matches("    return pbr_linear(clamp(color, vec3f(0.0), vec3f(1.0)));\n}")
                .count(),
            1
        );
        assert_eq!(
            DRAW_SHADER
                .matches("pbr_sun_specular = sun_specular * pbr_diffuse_color(in.vertex_color);")
                .count(),
            1
        );
        assert!(!DRAW_SHADER.contains("pbr_sun_specular = sun_specular;"));
        assert_eq!(DRAW_SHADER.matches("pbr_specular = specular;").count(), 1);
    }

    /// The draw part has the vertex stage's colour of a draw with no lights, so the crate does
    /// not add the one that keeps the vertex colour; `extension_shade` takes that colour only for
    /// a draw that is not flat-shaded, as the crate's vertex stage calls the function. The crate
    /// tests the flat bit by one function (W530): the test holds its name and its return, not a
    /// line of the crate's code. The crate's own test holds the line of its vertex stage. A PBR
    /// draw (W755) makes its ambient light at the pixel, with the occlusion of its spec map.
    #[test]
    fn the_draw_shader_makes_the_no_lights_colour_in_the_vertex_stage() {
        assert_eq!(DRAW_SHADER.matches("fn extension_no_lights_shade(").count(), 1);
        assert_eq!(
            DRAW_SHADER
                .matches("if no_lights && !pbr && (draw.light_range.w & 16u) == 0u {")
                .count(),
            1
        );
        let crate_shader = include_str!("../../../nirender-plugin/host/src/shader.wgsl");
        assert_eq!(crate_shader.matches("\nfn draw_flat() -> bool {").count(), 1);
    }

    /// Each read of a fact of a stage key in this extension's text (`draw.counts.w`,
    /// `draw.flags.x`, `draw.flags.y`, `draw.light_range.w`) goes through the crate's function
    /// in the world shader, where a stage pipeline gives the key's constant (W530). A read that
    /// stays a read of the record draws the same picture, only slower, so no picture shows it.
    #[test]
    fn the_draw_shader_reads_the_facts_of_a_stage_key_through_the_crates_functions() {
        let fields = ["counts.w", "flags.x", "flags.y", "light_range.w"];
        // The test can show a miss: the draw part reads each of the four.
        for field in fields {
            assert!(DRAW_SHADER.contains(format!("draw.{field}").as_str()), "{field}");
        }
        let world = world_source(core_mods::CoreMods::built_in().shadow_hooks(), None);
        let (_, after) = world
            .split_once("// EXTENSION TEXT BEGIN")
            .expect("the crate's line before the extension's text");
        let (extension, _) = after
            .split_once("// EXTENSION TEXT END")
            .expect("the crate's line after the extension's text");
        for field in fields {
            assert_eq!(
                extension.matches(format!("draws[record].{field}").as_str()).count(),
                0,
                "{field}"
            );
        }
    }

    /// The draw part tests a debug view if and only if the crate makes a world variant of it
    /// (`world_variant`), and it has no other test of `DEBUG_VIEW`; the one exception is the view
    /// `fog`, a variant whose test is in the crate's own shader, before `extension_finish`. The
    /// world shader with the extension compiles in each variant, in both texture tiers.
    #[test]
    fn the_draw_shader_tests_the_views_of_the_world_variants() {
        use nirender_wgpu::debug_lines::{view_id, world_variant};
        assert_eq!(world_variant(view_id::FOG), view_id::FOG);
        assert_eq!(DRAW_SHADER.matches("VIEW_FOG").count(), 0);
        let mut tests = 0;
        for (id, name) in [
            (view_id::LIGHTS, "VIEW_LIGHTS"),
            (view_id::SHADOW_LAYERS, "VIEW_SHADOW_LAYERS"),
            (view_id::SHADOW_MAP, "VIEW_SHADOW_MAP"),
            (view_id::WATER, "VIEW_WATER"),
            (view_id::POST, "VIEW_POST"),
        ] {
            let count = DRAW_SHADER.matches(&format!("DEBUG_VIEW == {name}")).count();
            assert_eq!(count != 0, world_variant(id) != view_id::NONE, "{name}");
            tests += count;
        }
        assert_eq!(DRAW_SHADER.matches("DEBUG_VIEW").count(), tests);

        let source = world_source(core_mods::CoreMods::built_in().shadow_hooks(), None);
        let tier_a = nirender_wgpu::required_features_of(nirender_wgpu::TextureTier::A);
        for id in [view_id::LIGHTS, view_id::SHADOW_LAYERS, view_id::FOG] {
            let variant = nirender_wgpu::world_variant_source(&source, id).expect("the DEBUG_VIEW line");
            shader_check::check_with(&format!("world variant {id}, tier a"), &variant, tier_a).unwrap();
            let tier_c = nirender_wgpu::tier_c_shader_source(&variant);
            shader_check::check(&format!("world variant {id}, tier c"), &tier_c).unwrap();
        }
    }
}

#[cfg(test)]
mod per_pixel_tests {
    use super::*;

    /// A spot light of the game with the radius 300 and the falloff exponent 2.
    fn spot_light() -> LightData {
        LightData {
            diffuse: [1.0, 0.5, 0.25, 0.0],
            ambient: [0.0; 4],
            position: [10.0, 20.0, 30.0, 2.0],
            direction: [0.0, 0.0, -1.0, 1000.0],
            attenuation: [0.0, 0.0, 1e-4, 2.0],
            cone: [0.88, 0.5, 300.0, 0.0],
        }
    }

    /// The light for each pixel keeps a spot light a spot light in both forms: its type, the
    /// cosines of its cone and its falloff exponent. The cut-off of the fade (2 times the
    /// radius) goes into `cone[3]`, and a point light stays a point light.
    #[test]
    fn a_spot_light_keeps_its_cone() {
        for original in [false, true] {
            let per_pixel = PerPixel {
                sun: 1.0,
                ambient: 1.0,
                fade: 2.0,
                original,
                bright: false,
            };
            let mut lights = [
                spot_light(),
                LightData {
                    position: [0.0, 0.0, 0.0, 1.0],
                    ..spot_light()
                },
            ];
            per_pixel.shade_lights(&mut lights, [0.0, 0.0, 1.0], false);

            let [spot, point] = lights;
            assert_eq!(spot.position[3], 2.0, "original {original}");
            assert_eq!(spot.cone, [0.88, 0.5, 300.0, 1.0 / 600.0], "original {original}");
            assert_eq!(spot.attenuation[3], 2.0, "original {original}");
            assert_eq!(point.position[3], 1.0, "original {original}");
            assert_eq!(point.cone[3], 1.0 / 600.0, "original {original}");
        }
    }
}

#[cfg(test)]
mod slow_step_tests {
    use super::*;

    /// The slow step waits for frames without a load, and a load starts the count again.
    #[test]
    fn the_slow_step_comes_after_quiet_frames_only() {
        let mut slow = SlowStep {
            seconds: 12,
            quiet_frames: 0,
        };
        for _ in 0..1000 {
            assert_eq!(slow.due(true), None);
        }
        for _ in 1..SLOW_STEP_QUIET_FRAMES {
            assert_eq!(slow.due(false), None);
        }
        assert_eq!(slow.due(true), None);
        for _ in 1..SLOW_STEP_QUIET_FRAMES {
            assert_eq!(slow.due(false), None);
        }
        assert_eq!(slow.due(false), Some(12));
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;
    use crate::abi::constants::MGE_DL_VERSION;

    #[test]
    fn only_the_version_of_this_build_loads() {
        assert_eq!(version_byte_problem(Some(&[MGE_DL_VERSION])), None);
        let old = version_byte_problem(Some(&[MGE_DL_VERSION - 1])).unwrap();
        assert!(
            old.contains(&format!("version {}", MGE_DL_VERSION - 1)) && old.contains("generate distant land again"),
            "{old}"
        );
        let newer = version_byte_problem(Some(&[MGE_DL_VERSION + 1])).unwrap();
        assert!(newer.contains("newer MGE XE") && newer.contains("update MGE XE"), "{newer}");
        assert!(version_byte_problem(None).unwrap().contains("missing"));
        assert!(version_byte_problem(Some(&[])).is_some());
        assert!(version_byte_problem(Some(&[MGE_DL_VERSION, 0])).is_some());
    }
}

#[cfg(test)]
mod dds_tests {
    use super::*;

    fn put(head: &mut [u8], at: usize, value: u32) {
        head[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// The first 128 bytes of a DDS file as the writers of DDS files make them: the sizes of
    /// the header (124) and of its pixel format (32), the flags of the fields that are set,
    /// and the pixel format: a block format by its four letters, else 32 bits, red first.
    pub(super) fn dds_head(width: u32, height: u32, levels: u32, block: Option<&[u8; 4]>) -> Vec<u8> {
        let mut head = vec![0u8; 128];
        head[0..4].copy_from_slice(b"DDS ");
        // The flags CAPS, HEIGHT, WIDTH, PIXELFORMAT and MIPMAPCOUNT.
        for (at, value) in [(4, 124), (8, 0x2_1007), (12, height), (16, width), (28, levels), (76, 32)] {
            put(&mut head, at, value);
        }
        if let Some(letters) = block {
            // The flag FOURCC.
            put(&mut head, 80, 0x4);
            head[84..88].copy_from_slice(letters);
        } else {
            // The flags RGB and ALPHAPIXELS, the bits of a pixel and the masks of R, G, B, A.
            for (at, value) in [
                (80, 0x41),
                (88, 32),
                (92, 0xFF),
                (96, 0xFF00),
                (100, 0xFF_0000),
                (104, 0xFF00_0000),
            ] {
                put(&mut head, at, value);
            }
        }
        head
    }

    /// A DXT1 file of 16 x 8 pixels with 3 levels (64, 16 and 8 bytes), each level's bytes
    /// the number of the level plus 1.
    fn dds() -> Vec<u8> {
        let mut bytes = dds_head(16, 8, 3, Some(b"DXT1"));
        for (level, size) in [64usize, 16, 8].into_iter().enumerate() {
            bytes.extend(std::iter::repeat_n(level as u8 + 1, size));
        }
        bytes
    }

    #[test]
    fn a_file_that_fits_is_taken_whole() {
        let layout = dds_layout("test.dds", &dds(), 16).unwrap();
        assert_eq!(
            layout,
            DdsLayout {
                format: wgpu::TextureFormat::Bc1RgbaUnorm,
                width: 16,
                height: 8,
                levels: 3,
                skipped: 0,
                offset: 128
            }
        );
    }

    #[test]
    fn a_file_above_the_limit_starts_at_its_first_level_that_fits() {
        let file = dds();
        let layout = dds_layout("test.dds", &file, 8).unwrap();
        assert_eq!(
            (layout.width, layout.height, layout.levels, layout.skipped, layout.offset),
            (8, 4, 2, 1, 128 + 64)
        );
        // The bytes from the offset are level 1, then level 2.
        assert!(file[layout.offset..layout.offset + 16].iter().all(|&byte| byte == 2));
        assert!(file[layout.offset + 16..].iter().all(|&byte| byte == 3));
    }

    #[test]
    fn a_file_without_the_flag_of_the_level_count_keeps_its_levels() {
        let mut file = dds();
        // The flags CAPS, HEIGHT, WIDTH and PIXELFORMAT, and not MIPMAPCOUNT.
        put(&mut file, 8, 0x1007);
        assert_eq!(dds_layout("test.dds", &file, 16).unwrap().levels, 3);
        // A field of 0 is 1 level.
        put(&mut file, 28, 0);
        assert_eq!(dds_layout("test.dds", &file, 16).unwrap().levels, 1);
    }

    #[test]
    fn the_wave_texture_is_a_volume_of_bgra_pixels() {
        use super::water::wave_size;
        // A volume of 2 x 2 x 3 pixels: the flag DEPTH, the depth at 24, blue first.
        let mut file = dds_head(2, 2, 1, None);
        put(&mut file, 8, 0x2_1007 | 0x80_0000);
        put(&mut file, 24, 3);
        put(&mut file, 92, 0xFF_0000);
        put(&mut file, 100, 0xFF);
        file.extend([0u8; 2 * 2 * 3 * 4]);
        assert_eq!(wave_size(&file), Ok((2, 2, 3)));
        assert!(wave_size(&file[..file.len() - 1]).unwrap_err().contains("too short"));
        // Red first, or no flag DEPTH: refused.
        let mut red_first = file.clone();
        put(&mut red_first, 92, 0xFF);
        put(&mut red_first, 100, 0xFF_0000);
        assert!(wave_size(&red_first).is_err());
        let mut flat = file.clone();
        put(&mut flat, 8, 0x2_1007);
        assert!(wave_size(&flat).is_err());
    }

    #[test]
    fn a_file_without_a_level_that_fits_is_refused() {
        // Level 2 (4 x 2) fits a limit of 4, but a block texture needs a multiple of 4.
        let problem = dds_layout("test.dds", &dds(), 4).unwrap_err();
        assert!(problem.contains("not a multiple of 4"), "{problem}");
        let problem = dds_layout("test.dds", &dds(), 2).unwrap_err();
        assert!(problem.contains("3 levels, and the GPU takes 2 at most"), "{problem}");
        // A file shorter than its levels.
        let mut short = dds();
        short.truncate(128 + 70);
        assert!(dds_layout("test.dds", &short, 16).unwrap_err().contains("ends before"));
    }
}

#[cfg(test)]
mod tga_tests {
    use super::*;

    /// The 18 bytes of a TGA head: the type, the size, the bits of a pixel and the byte of
    /// the image description (the alpha bits, and 0x20 for the top row first).
    fn head(kind: u8, width: u16, height: u16, bits: u8, description: u8) -> Vec<u8> {
        let mut head = vec![0u8; 18];
        head[2] = kind;
        head[12..14].copy_from_slice(&width.to_le_bytes());
        head[14..16].copy_from_slice(&height.to_le_bytes());
        head[16] = bits;
        head[17] = description;
        head
    }

    #[test]
    fn a_file_of_24_bits_with_the_bottom_row_first_is_read_top_row_first() {
        let mut file = head(2, 2, 2, 24, 0);
        // Blue, green, red: the bottom row (1, 2), then the top row (3, 4).
        for value in [1u8, 2, 3, 4] {
            file.extend([0, 0, value]);
        }
        let (width, height, pixels) = tga_pixels("test.tga", &file).unwrap();
        assert_eq!((width, height), (2, 2));
        assert_eq!(pixels, [3, 0, 0, 255, 4, 0, 0, 255, 1, 0, 0, 255, 2, 0, 0, 255]);
    }

    #[test]
    fn a_file_of_32_bits_with_run_lengths_is_read() {
        // The top row first, 8 bits of alpha; one packet of 3 pixels that repeat, one plain.
        let mut file = head(10, 2, 2, 32, 0x28);
        file.extend([0x82, 10, 20, 30, 40, 0x00, 50, 60, 70, 80]);
        let (_, _, pixels) = tga_pixels("test.tga", &file).unwrap();
        assert_eq!(pixels, [30, 20, 10, 40, 30, 20, 10, 40, 30, 20, 10, 40, 70, 60, 50, 80]);
    }

    #[test]
    fn other_kinds_of_tga_file_are_refused() {
        // A colour map, and 16 bits.
        for file in [head(1, 1, 1, 8, 0), head(2, 1, 1, 16, 0)] {
            let problem = tga_pixels("test.tga", &file).unwrap_err();
            assert!(problem.contains("does not read"), "{problem}");
        }
        assert!(tga_pixels("test.tga", &head(2, 1, 1, 24, 0)).is_err());
    }
}

#[cfg(test)]
mod environment_tests {
    use super::*;

    /// The record of this build's version is read whole; a short one and another version are
    /// not.
    #[test]
    fn only_the_environment_record_of_this_version_is_read() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.water_plane = 512.0;
        let bytes = bytemuck::bytes_of(&e).to_vec();
        assert_eq!(Environment::read(&bytes).map(|e| e.sea_plane()), Some(512.0));
        assert!(Environment::read(&bytes[..bytes.len() - 4]).is_none());
        for version in [0, 8, Environment::VERSION + 1] {
            let mut other = bytes.clone();
            other[..4].copy_from_slice(&version.to_le_bytes());
            assert!(Environment::read(&other).is_none(), "version {version}");
        }
    }

    /// The loaded cells are the player's cell and the eight around it, from the grid that the
    /// game sends; none without that grid (an interior).
    #[test]
    fn the_loaded_cells_are_around_the_players_grid() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.exterior_grid = [6, -14];
        e.exterior_grid_valid = 1;
        // The eye is not read: a camera in cell 4 leaves the cells of the player.
        e.eye = [38000.0, -107400.0, 1624.0];
        assert_eq!(e.loaded_cells(), [5.0 * CELL, -15.0 * CELL, 8.0 * CELL, -12.0 * CELL]);
        e.exterior_grid_valid = 0;
        assert_eq!(e.loaded_cells(), [0.0; 4]);
    }

    #[test]
    fn the_surface_and_its_mirror_are_the_engines_plane() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.water_level = 0.0;
        e.water_plane = -1.0;
        e.has_water = 1;
        assert_eq!((e.surface_level(), e.mirror_level()), (-1.0, -1.0));
        // In a water volume: its top. The sea stays at the engine's plane: the sea caustics
        // take that level, so the ground below the volume's top gets none (W69).
        e.flags = 16;
        e.water_level = 300.0;
        assert_eq!((e.surface_level(), e.mirror_level()), (300.0, 300.0));
        assert_eq!(e.sea_plane(), -1.0);
        // A cell without water: the record's level, never the plane's lowest float.
        e.flags = 0;
        e.has_water = 0;
        e.water_level = 0.0;
        e.water_plane = f32::MIN;
        assert_eq!((e.surface_level(), e.mirror_level()), (0.0, 0.0));
    }

    /// Of the record's flags, the sky needs the scattering (the flag 8) only. Since version 10 the
    /// record has no flag for "like an exterior" (W84): a gate on the flags 4 and 8 together lost
    /// the sky.
    #[test]
    fn the_sky_needs_the_scattering_flag_only() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.flags = 8;
        e.fog_col_far = [0.5, 0.6, 0.7];
        let light = LightFacts {
            land_sun: [0.75, 0.625, 0.5],
            grass_sun: [0.75, 0.625, 0.5],
            lit_ambient: [0.5, 0.5, 0.5],
        };
        let facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };
        assert!(sky_scattering(&e, facts), "a sky with the scattering");
        assert_eq!(e.sky(&light, [0.0; 3])[0], [0.5, 0.6, 0.7, 0.0]);
        e.flags = 0;
        assert!(!sky_scattering(&e, facts), "no sky without the scattering");
    }

    /// The values of the clouds hook in the free places of the sky's values: the sun colour
    /// and the time in slot 7, the sun's visibility in w of slot 0, the ambient light in w of
    /// slots 3 to 5. The sun is that of the land, also where that of the grass is another one, as
    /// without a sun direction. The dome's values keep their places.
    #[test]
    fn the_sky_values_carry_the_clouds_values() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.flags = 8;
        e.sun_pos = [0.0, 0.6, 0.8];
        e.outscatter = [0.125, 0.25, 0.375];
        e.inscatter = [0.5, 0.625, 0.75];
        e.time = 12.5;
        e.sun_vis = 0.75;
        let light = LightFacts {
            land_sun: [1.5, 1.25, 1.0],
            grass_sun: [3.0, 2.5, 2.0],
            lit_ambient: [0.25, 0.3125, 0.5],
        };
        let sky = e.sky(&light, [0.0; 3]);
        assert_eq!(sky[7], [1.5, 1.25, 1.0, 12.5]);
        assert_eq!(sky[0][3], 0.75);
        assert_eq!([sky[3][3], sky[4][3], sky[5][3]], [0.25, 0.3125, 0.5]);
        assert_eq!(&sky[3][..3], &[0.0, 0.6, 0.8]);
        assert_eq!(&sky[4][..3], &[0.125, 0.25, 0.375]);
        assert_eq!(&sky[5][..3], &[0.5, 0.625, 0.75]);
    }

    /// The sky is above the water only with the eye of the scene above the engine's plane, not on
    /// it. The eye of the record, on the other side of the plane, changes nothing. In a water
    /// volume, the plane stays the engine's, not the top of the volume.
    #[test]
    fn the_sky_is_above_the_water_by_the_eye_of_its_scene() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.water_plane = 64.0;
        e.water_level = 300.0;
        let light = LightFacts {
            land_sun: [0.0; 3],
            grass_sun: [0.0; 3],
            lit_ambient: [0.0; 3],
        };
        for flags in [8, 8 | 16] {
            e.flags = flags;
            for (height, record_height, above) in [(65.0, 63.0, 1.0), (64.0, 65.0, 0.0), (63.0, 65.0, 0.0)] {
                e.eye = [0.0, 0.0, record_height];
                let sky = e.sky(&light, [0.0, 0.0, height]);
                assert_eq!(sky[2][3], above, "flags {flags}, the scene's eye at {height}");
            }
        }
    }
}

#[cfg(test)]
mod settings_tests {
    use super::debug_view::SETTINGS_DEBUG_LIGHT;
    use super::*;

    #[test]
    fn the_settings_record_is_read() {
        let mut bytes = Vec::new();
        for word in [Settings::VERSION, USE_DISTANT_LAND | USE_SHADOWS, 1] {
            bytes.extend(word.to_le_bytes());
        }
        for number in [0.5f32, 5.0, 1.0, 2.0, 3.0, 150.0, 400.0, 50.0, 30.0, 0.8] {
            bytes.extend(number.to_le_bytes());
        }
        bytes.extend(SETTINGS_DEBUG_LIGHT.to_le_bytes());
        assert_eq!(bytes.len(), size_of::<Settings>());
        let settings = Settings::read(&bytes).unwrap();
        assert_eq!(settings.flags, USE_DISTANT_LAND | USE_SHADOWS);
        assert_eq!(settings.per_pixel_mode, 1);
        assert_eq!(settings.hdr_reaction_speed, 0.5);
        assert_eq!(settings.draw_distance, 5.0);
        assert_eq!(settings.interior_fog_end, 0.8);
        assert_eq!(settings.debug, SETTINGS_DEBUG_LIGHT);
        // A record without its last word, and a record of another version, are not read.
        assert!(Settings::read(&bytes[..size_of::<Settings>() - 4]).is_none());
        for version in [0, 1, Settings::VERSION + 1] {
            bytes[..4].copy_from_slice(&version.to_le_bytes());
            assert!(Settings::read(&bytes).is_none(), "version {version}");
        }
    }

    /// A picture without the interface gives its frame the post call, even with no chain.
    #[test]
    fn a_picture_without_the_interface_asks_for_the_post_call() {
        let root = std::env::temp_dir().join(format!("mge-picture-post-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        assert!(!land.picture_without_ui_wanted());
        land.pictures.push(PictureRequest {
            path: "with.png".to_string(),
            with_ui: true,
        });
        assert!(!land.picture_without_ui_wanted());
        land.pictures.push(PictureRequest {
            path: "without.png".to_string(),
            with_ui: false,
        });
        assert!(land.picture_without_ui_wanted());
        assert!(land.chain_skip().is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The view `fog` leaves out the post chain and the caustics of the sea with its reason, and
    /// names the passes that it leaves out on the overlay; without it, neither reason and no
    /// line.
    #[test]
    fn the_fog_view_leaves_out_its_passes_and_says_so() {
        let root = std::env::temp_dir().join(format!("mge-fog-view-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        assert_ne!(land.chain_skip(), Some(debug_view::FOG_VIEW_OUT));
        assert_ne!(land.sea_caustics_skip(), Some(debug_view::FOG_VIEW_OUT));
        assert!(!land.overlay_lines().iter().any(|line| line == debug_view::FOG_VIEW_LINE));
        land.debug_view.tune("view fog");
        assert_eq!(land.chain_skip(), Some(debug_view::FOG_VIEW_OUT));
        assert_eq!(land.sea_caustics_skip(), Some(debug_view::FOG_VIEW_OUT));
        assert!(land.overlay_lines().iter().any(|line| line == debug_view::FOG_VIEW_LINE));
        land.debug_view.tune("view off");
        assert_ne!(land.chain_skip(), Some(debug_view::FOG_VIEW_OUT));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `views.full_tier_max` is read from the file (default 1) and is the number of places of the
    /// views of their own. A value outside `FULL_TIER_MAX_RANGE` is replaced by the default when the
    /// document is read, as for every key with a range.
    #[test]
    fn the_full_tier_number_comes_from_the_file() {
        let root = std::env::temp_dir().join(format!("mge-full-tier-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(FILE_NAME),
            "[distant_land]
enabled = false
",
        )
        .unwrap();
        assert_eq!(DistantLand::start(&root, false).full_tier_max, 1);
        std::fs::write(
            root.join(FILE_NAME),
            "[views]
full_tier_max = 3
",
        )
        .unwrap();
        let land = DistantLand::start(&root, false);
        assert_eq!((land.full_tier_max, land.tier_views.places()), (3, 3));
        std::fs::write(
            root.join(FILE_NAME),
            "[views]
full_tier_max = 8
",
        )
        .unwrap();
        assert_eq!(DistantLand::start(&root, false).full_tier_max, 8);
        std::fs::write(
            root.join(FILE_NAME),
            "[views]
full_tier_max = 9
",
        )
        .unwrap();
        assert_eq!(DistantLand::start(&root, false).full_tier_max, 1);
        std::fs::write(
            root.join(FILE_NAME),
            "[views]
full_tier_max = 0
",
        )
        .unwrap();
        assert_eq!(DistantLand::start(&root, false).full_tier_max, 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The water follows distant land or distant water; the land follows distant land only.
    #[test]
    fn the_water_follows_distant_land_or_distant_water() {
        let root = std::env::temp_dir().join(format!("mge-water-flag-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        // A start with distant land on has the load under way.
        let (_sender, receiver) = channel();
        land.loading = Some(receiver);
        for (flags, enabled, water_on) in [
            (0, false, false),
            (USE_DISTANT_WATER, false, true),
            (USE_DISTANT_LAND, true, true),
            (USE_DISTANT_LAND | USE_DISTANT_WATER, true, true),
        ] {
            land.settings = Some(Settings {
                version: Settings::VERSION,
                flags,
                ..bytemuck::Zeroable::zeroed()
            });
            land.apply_settings();
            assert_eq!((land.enabled, land.water_on), (enabled, water_on), "flags {flags:#x}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// W581: "loaded" comes once when the load ends, also with the flag of distant land off
    /// at that time; a failed load (no data on the GPU) never says it.
    #[test]
    fn loaded_is_said_once_whatever_the_flag() {
        let root = std::env::temp_dir().join(format!("mge-loaded-flag-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        // No load starts here: the test sets the state of the load by hand.
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        // The player turned the land off during the load.
        land.settings = Some(Settings {
            version: Settings::VERSION,
            flags: 0,
            ..bytemuck::Zeroable::zeroed()
        });
        land.apply_settings();
        assert!(!land.enabled);
        // The load has not ended yet.
        let (_sender, receiver) = channel();
        land.loading = Some(receiver);
        assert!(!land.loaded_due(true, true));
        // The load ended.
        land.loading = None;
        assert!(!land.loaded_due(true, false), "the statics are still loading");
        assert!(!land.loaded_due(false, true), "a failed load has no data on the GPU");
        assert!(land.loaded_due(true, true));
        // Said one time.
        land.loaded_said = true;
        assert!(!land.loaded_due(true, true));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// W424: the water does not need a loaded land. A start with distant land off has the
    /// water by distant water alone, and a later settings record turns it on or off by the
    /// flags; the land itself stays off, as it was never loaded (the question of W425).
    #[test]
    fn the_water_needs_no_loaded_land() {
        let root = std::env::temp_dir().join(format!("mge-water-no-land-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(FILE_NAME),
            "[distant_land]\nenabled = false\nwater_without_land = true\n",
        )
        .unwrap();
        let mut land = DistantLand::start(&root, false);
        assert!(land.loading.is_none() && land.gpu.is_none());
        assert_eq!((land.enabled, land.water_on), (false, true));
        for (flags, water_on) in [
            (0, false),
            (USE_DISTANT_WATER, true),
            (USE_DISTANT_LAND, true),
            (USE_DISTANT_LAND | USE_DISTANT_WATER, true),
        ] {
            land.settings = Some(Settings {
                version: Settings::VERSION,
                flags,
                ..bytemuck::Zeroable::zeroed()
            });
            land.apply_settings();
            assert_eq!((land.enabled, land.water_on), (false, water_on), "flags {flags:#x}");
        }
        std::fs::write(
            root.join(FILE_NAME),
            "[distant_land]\nenabled = false\nwater_without_land = false\n",
        )
        .unwrap();
        assert!(!DistantLand::start(&root, false).water_on);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The wave file is read at the start when the settings want the water or the post chain,
    /// and not when they want neither.
    #[test]
    fn the_wave_file_is_read_at_the_start_when_wanted() {
        let root = std::env::temp_dir().join(format!("mge-wave-start-{}", std::process::id()));
        let waves = root.join("Data Files").join(water::WAVE_FILE);
        std::fs::create_dir_all(waves.parent().unwrap()).unwrap();
        std::fs::write(&waves, b"waves").unwrap();
        for (file, read) in [
            (
                "[distant_land]\nenabled = false\nwater_without_land = false\n[render]\nenable_shaders = false\n",
                false,
            ),
            (
                "[distant_land]\nenabled = false\nwater_without_land = true\n[render]\nenable_shaders = false\n",
                true,
            ),
            (
                "[distant_land]\nenabled = false\nwater_without_land = false\n[render]\nenable_shaders = true\n",
                true,
            ),
        ] {
            std::fs::write(root.join(FILE_NAME), file).unwrap();
            let land = DistantLand::start(&root, false);
            let expected = if read {
                water::WaveFile::Loaded(b"waves".to_vec())
            } else {
                water::WaveFile::NotTried
            };
            assert_eq!(land.waves, expected, "{file}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_changed_flags_are_named() {
        let a = Settings {
            version: Settings::VERSION,
            flags: USE_DISTANT_LAND | USE_SHADOWS | USE_GRASS,
            ..bytemuck::Zeroable::zeroed()
        };
        let b = Settings {
            flags: USE_DISTANT_LAND | USE_GRASS | USE_HDR,
            ..a
        };
        assert_eq!(
            Settings::changed_flags(Some(a), b),
            vec!["shadows off".to_string(), "HDR measure on".to_string()]
        );
        assert_eq!(Settings::changed_flags(None, a).len(), 14);
        let c = Settings {
            flags: a.flags | REFLECT_SKY,
            ..a
        };
        assert_eq!(
            Settings::changed_flags(Some(a), c),
            vec!["sky in the reflections on".to_string()]
        );
        let d = Settings {
            flags: a.flags | REFLECT_INTERIOR,
            ..a
        };
        assert_eq!(
            Settings::changed_flags(Some(a), d),
            vec!["reflections in interiors on".to_string()]
        );
    }
}

#[cfg(test)]
mod generation_tests {
    use super::*;

    /// A start check that found no usable output loads nothing, whatever the folder holds:
    /// the distant land goes off, as in the IPC host mode.
    #[test]
    fn a_failed_generation_loads_no_distant_land() {
        let folder = std::env::temp_dir().join("mge-xe-generation-test-no-files");
        let problem = load_after_generation(false, &folder)
            .err()
            .expect("no load after a failed start check");
        assert!(problem.contains("start check found no usable distant land"), "{problem}");
        // With a usable generation the folder decides: this one has no files.
        assert!(load_after_generation(true, &folder).is_err());
    }
}

#[cfg(test)]
mod weather_tests {
    use super::*;

    /// A weather record: the version, no flags, the weather now and next, the ratio.
    pub(super) fn record(version: u32, now: u32, next: u32, ratio: f32) -> Vec<u8> {
        let mut bytes: Vec<u8> = [version, 0, now, next].iter().flat_map(|word| word.to_le_bytes()).collect();
        bytes.extend_from_slice(&ratio.to_le_bytes());
        bytes
    }

    /// Version 1 needs its 20 bytes; a shorter record waits for them; another version needs
    /// its version word only, and the reader drops it.
    #[test]
    fn the_weather_record_needs_20_bytes_at_version_1_only() {
        let whole = record(1, 2, 6, 0.25);
        assert_eq!(whole.len(), Weather::BYTES);
        assert_eq!(extension_needed(WEATHER_ID, &whole), Some(20));
        assert_eq!(extension_needed(WEATHER_ID, &whole[..12]), Some(20));
        let other = record(2, 2, 6, 0.25);
        assert_eq!(extension_needed(WEATHER_ID, &other), Some(4));
        assert_eq!(Weather::read(&other), None);
        assert_eq!(Weather::read(&whole[..19]), None);
    }

    /// RECORD_VERSIONS (W241, W242): each id is in it once; a record of another version than its
    /// entry needs its version word only, and a record of its version needs more. The ids whose
    /// version is elsewhere (an `impl` block) or that have no version are not in it.
    #[test]
    fn a_record_of_another_version_than_its_table_entry_needs_its_version_word_only() {
        for (at, &(id, version)) in RECORD_VERSIONS.iter().enumerate() {
            assert!(
                !RECORD_VERSIONS[..at].iter().any(|&(other, _)| other == id),
                "the id {id} is in the table two times"
            );
            assert_eq!(extension_needed(id, &(version + 1).to_le_bytes()), Some(4), "the id {id}");
            let own = [version.to_le_bytes(), [0; 4]].concat();
            assert!(
                extension_needed(id, &own).is_some_and(|needed| needed > 4),
                "the id {id} at its version"
            );
            assert_eq!(version_of(id), version);
        }
        for id in [ENVIRONMENT_ID, SETTINGS_ID, TUNE_ID, HELLO_ID, DEBUG_SHAPES_ID] {
            assert_eq!(record_version(id), None, "the id {id}");
        }
    }

    /// A record gives the uniform's `weather`: the two indices, the ratio and 1. Without a
    /// record all four are 0, so `weather_known()` of the shaders is false.
    #[test]
    fn a_record_gives_the_weather_of_the_uniform_and_no_record_gives_0() {
        let weather = Weather::read(&record(1, 2, 6, 0.25));
        assert_eq!(Weather::uniform(weather), [2.0, 6.0, 0.25, 1.0]);
        assert_eq!(Weather::uniform(None), [0.0; 4]);
    }

    /// The twin in d3d8.dll: `Deviceless::Weather` has 20 bytes by its `static_assert`, and
    /// its id is this one.
    #[test]
    fn the_weather_record_of_the_cpp_is_the_one_of_this_build() {
        let source = include_str!("../../d3d8/cpp/mge/mged3d8device.cpp");
        let size = source
            .lines()
            .find_map(|line| line.trim().strip_prefix("static_assert(sizeof(Weather) == "))
            .and_then(|rest| rest.split([',', ')']).next())
            .expect("mged3d8device.cpp has the static_assert of the size of Weather");
        assert_eq!(size.trim().parse::<usize>().unwrap(), Weather::BYTES);
        assert_eq!(size_of::<Weather>(), Weather::BYTES);
        let id = source
            .lines()
            .find_map(|line| line.trim().strip_prefix("static const UINT WeatherId = "))
            .expect("mged3d8device.cpp has WeatherId");
        assert_eq!(id.trim_end_matches(';').trim().parse::<u32>().unwrap(), WEATHER_ID);
    }
}

#[cfg(test)]
mod extension_record_tests {
    use super::*;

    /// Every id with a layout.
    const IDS: [u32; 14] = [
        ENVIRONMENT_ID,
        SHADER_STATE_ID,
        PICTURE_ID,
        SETTINGS_ID,
        WATER_LOOKS_ID,
        WATER_MASKS_ID,
        VIS_GROUPS_ID,
        STATUS_ID,
        PREFETCH_ID,
        LIGHT_SETTINGS_ID,
        LIGHT_RECORDS_ID,
        RELOAD_ID,
        DEBUG_SHAPES_ID,
        WEATHER_ID,
    ];

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|value| value.to_le_bytes()).collect()
    }

    /// A record of the id with every part its reader takes: the fixed part, and variable
    /// parts with 1 or 2 elements, so that a cut inside any part is a short record.
    fn full_record(id: u32) -> Vec<u8> {
        match id {
            ENVIRONMENT_ID => {
                let mut record = vec![0u8; size_of::<Environment>()];
                record[..4].copy_from_slice(&Environment::VERSION.to_le_bytes());
                record
            }
            SHADER_STATE_ID => {
                // The version, the flags, the priority, one variable; the name; the variable:
                // its name, kind 0, two floats.
                let mut record = words(&[1, 1, 0, 1]);
                record.extend_from_slice(&[b'a'; 64]);
                record.extend_from_slice(&[b'v'; 64]);
                record.extend_from_slice(&words(&[0, 2]));
                record.extend_from_slice(&words(&[0, 0]));
                record
            }
            PICTURE_ID => {
                let mut record = words(&[1, 0]);
                record.extend_from_slice(b"shot.png\0");
                record
            }
            SETTINGS_ID => {
                let mut record = vec![0u8; size_of::<Settings>()];
                record[..4].copy_from_slice(&2u32.to_le_bytes());
                record
            }
            WATER_LOOKS_ID => {
                // Two slots, each its number, then `size` bytes of its look that start with the
                // size word itself (`Look::read_table`): one of 8 bytes, one of 144.
                let mut record = words(&[1, 2]);
                record.extend_from_slice(&words(&[3, 8, 0]));
                record.extend_from_slice(&words(&[4, 144]));
                record.extend_from_slice(&[0u8; 140]);
                record
            }
            WATER_MASKS_ID => {
                let mut record = words(&[1, 1]);
                record.extend_from_slice(&[0u8; 36]);
                record
            }
            VIS_GROUPS_ID => {
                let mut record = words(&[1, 2]);
                record.extend_from_slice(&[1, 0]);
                record
            }
            STATUS_ID => {
                let mut record = words(&[1, 0, 1000]);
                record.extend_from_slice(b"hello\0");
                record
            }
            PREFETCH_ID => {
                let mut record = words(&[1, 7, 0, 0, 0]);
                record.extend_from_slice(b"cell\0\0");
                record
            }
            LIGHT_SETTINGS_ID => {
                let mut record = words(&[1]);
                record.resize(lamp_values::LightSettings::BYTES, 0);
                record
            }
            LIGHT_RECORDS_ID => {
                // Two records: an id of 5 bytes, padded to 8, and an id of 4 bytes.
                let mut record = words(&[1, 2, 450, 0x0032_87F0, 0x13, 5]);
                record.extend_from_slice(b"lampa\0\0\0");
                record.extend_from_slice(&words(&[256, 0x00FF_FFFF, 0, 4]));
                record.extend_from_slice(b"lamp");
                record
            }
            RELOAD_ID => words(&[1, 3]),
            WEATHER_ID => weather_tests::record(1, 2, 6, 0.25),
            DEBUG_SHAPES_ID => nirender_wgpu::debug_shapes_format::Shape {
                kind: nirender_wgpu::debug_shapes_format::Kind::Line,
                on_top: false,
                tag: 0,
                seconds: 0.0,
                color: [1.0; 3],
                values: [0.0; 6],
            }
            .encode()
            .to_vec(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn every_cut_of_every_record_is_refused_and_the_whole_is_taken() {
        for id in IDS {
            let record = full_record(id);
            assert!(!record.is_empty(), "id {id}");
            let fixed = match id {
                PICTURE_ID => 8,
                STATUS_ID => 12,
                PREFETCH_ID => 20,
                _ => record.len(),
            };
            for cut in 0..fixed {
                let needed = extension_needed(id, &record[..cut]).expect("a layout");
                assert!(
                    needed > cut,
                    "id {id} ({}): a record of {cut} bytes passes with {needed} needed",
                    extension_name(id)
                );
                assert!(
                    needed <= record.len(),
                    "id {id} ({}): {needed} needed from a cut of {cut} bytes, more than the whole record of {}",
                    extension_name(id),
                    record.len()
                );
            }
            assert!(
                extension_needed(id, &record).expect("a layout") <= record.len(),
                "id {id} ({}): the whole record is refused",
                extension_name(id)
            );
        }
        // A version that the reader does not take needs its version word only: no refusal of
        // a layout this build does not read.
        for id in [
            SHADER_STATE_ID,
            PICTURE_ID,
            WATER_LOOKS_ID,
            WATER_MASKS_ID,
            VIS_GROUPS_ID,
            STATUS_ID,
            PREFETCH_ID,
            LIGHT_SETTINGS_ID,
            LIGHT_RECORDS_ID,
            RELOAD_ID,
            DEBUG_SHAPES_ID,
            WEATHER_ID,
        ] {
            assert_eq!(
                extension_needed(id, &words(&[2])),
                Some(4),
                "id {id} ({})",
                extension_name(id)
            );
        }
        assert_eq!(extension_needed(ENVIRONMENT_ID, &words(&[3])), Some(4));
        assert_eq!(extension_needed(SETTINGS_ID, &words(&[0])), Some(4));
        // The newest versions need the whole structs, which the C++ senders fill: the
        // settings of version 2 are 14 words (`Deviceless::Settings`).
        assert_eq!(size_of::<Settings>(), 14 * 4);
        assert_eq!(extension_needed(TUNE_ID, b"set x 1"), None);
        assert_eq!(extension_needed(HELLO_ID, &[1, 0, 0, 0]), None);
        assert_eq!(extension_needed(99, &[]), None);
    }

    #[test]
    fn a_count_that_does_not_fit_is_refused_without_an_overflow() {
        assert!(extension_needed(WATER_MASKS_ID, &words(&[1, u32::MAX])).unwrap() > 8);
        assert!(extension_needed(VIS_GROUPS_ID, &words(&[1, u32::MAX])).unwrap() > 8);
        assert!(extension_needed(LIGHT_RECORDS_ID, &words(&[1, u32::MAX])).unwrap() > 8);
        let mut long_id = words(&[1, 1, 0, 0, 0, u32::MAX]);
        long_id.extend_from_slice(&[0u8; 8]);
        assert!(extension_needed(LIGHT_RECORDS_ID, &long_id).unwrap() > long_id.len());
        let mut looks = words(&[1, 1, 5, u32::MAX]);
        looks.extend_from_slice(&[0u8; 8]);
        assert!(extension_needed(WATER_LOOKS_ID, &looks).unwrap() > looks.len());
    }

    #[test]
    fn the_reader_takes_every_cut_of_every_record_without_a_panic() {
        // A distant land with the land off: no thread, no device.
        let root = std::env::temp_dir().join(format!("mge-ext-reader-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        let mut refused = 0;
        for id in IDS {
            let record = full_record(id);
            for cut in 0..=record.len() {
                land.data(id, &record[..cut]);
                if extension_needed(id, &record[..cut]).is_some_and(|needed| cut < needed) {
                    refused += 1;
                }
            }
        }
        assert_eq!(land.extension_refused, refused);
        assert!(refused > 0);
        // The whole records were taken.
        assert_eq!(land.environment.map(|e| e.version), Some(Environment::VERSION));
        assert_eq!(land.settings.map(|s| s.version), Some(2));
        assert_eq!(land.vis_groups, vec![1, 0]);
        assert_eq!(land.water_masks.as_ref().map(Vec::len), Some(3));
        assert_eq!(land.water_looks.len(), 2);
        assert_eq!(land.shader_states.len(), 1);
        assert!(land.status.is_some());
        assert_eq!(land.arrival_serial, 7);
        assert_eq!(land.light_settings.map(|settings| settings.light_limit), Some(0));
        assert_eq!(land.light_records.as_deref().map(lamp_values::LightRecords::count), Some(2));
        assert_eq!(land.reloads_seen, 3);
        assert!(land.reload_wanted);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_reload_record_gives_its_count_only_with_version_1() {
        assert_eq!(reload_count(&words(&[1, 5])), Some(5));
        assert_eq!(reload_count(&words(&[2, 5])), None);
        assert_eq!(reload_count(&words(&[1])), None);
        assert_eq!(extension_needed(RELOAD_ID, &words(&[1])), Some(8));
    }

    #[test]
    fn a_higher_count_asks_for_one_reload_and_a_replay_asks_for_none() {
        let root = std::env::temp_dir().join(format!("mge-ext-reload-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        land.data(RELOAD_ID, &words(&[1, 1]));
        assert!(std::mem::take(&mut land.reload_wanted));
        // The same count again, and a lower one: the mod's call is done.
        land.data(RELOAD_ID, &words(&[1, 1]));
        land.data(RELOAD_ID, &words(&[1, 0]));
        assert!(!land.reload_wanted);
        land.data(RELOAD_ID, &words(&[1, 2]));
        assert!(std::mem::take(&mut land.reload_wanted));
        // A replay draws the capture as it was: a recorded reload is not done again.
        land.offline();
        land.data(RELOAD_ID, &words(&[1, 9]));
        assert!(!land.reload_wanted);
        assert_eq!(land.reloads_seen, 2);
        drop(land);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn each_tune_word_of_a_lost_device_sets_its_own_flag() {
        let root = std::env::temp_dir().join(format!("mge-ext-lose-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        land.data(TUNE_ID, b"gpu lose device");
        assert!(std::mem::take(&mut land.lose_device));
        assert!(!land.lose_device_now);
        // W729: the word for the end of this frame, also in the loading bar.
        land.data(TUNE_ID, b" gpu lose device now ");
        assert!(std::mem::take(&mut land.lose_device_now));
        assert!(!land.lose_device);
        // Another word sets neither flag.
        land.data(TUNE_ID, b"gpu lose device later");
        assert!(!land.lose_device && !land.lose_device_now);
        drop(land);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_water_of_a_reload_gets_the_dry_spaces_that_the_last_water_took() {
        let root = std::env::temp_dir().join(format!("mge-ext-reload-water-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        let taken = vec![[1.0, 2.0, 3.0]; 3];
        land.water_masks_given = Some(taken.clone());
        land.drop_water_for_reload();
        assert_eq!(land.water_masks, Some(taken));
        // Newer dry spaces that no water took yet stay.
        let newer = vec![[4.0, 5.0, 6.0]; 3];
        land.water_masks = Some(newer.clone());
        land.drop_water_for_reload();
        assert_eq!(land.water_masks, Some(newer));
        drop(land);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(test)]
mod hello_stop_tests {
    use super::*;

    /// The longest time that a stop may take in its child process.
    const CHILD_SECONDS: u64 = 60;

    /// The folder of the settings of a child: one per child process, which the parent removes
    /// (the child ends without its own clean-up).
    fn child_root(pid: u32) -> PathBuf {
        std::env::temp_dir().join(format!("mge-hello-stop-{pid}"))
    }

    /// A replay's distant land, with distant land off, in the folder of this process.
    fn replay_land() -> DistantLand {
        let root = child_root(std::process::id());
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        land.offline();
        land
    }

    /// The variable that makes a child entry of this module stop its process. Without it the
    /// entry returns at once, so that no other run of the tests (`--ignored` too) ends early.
    /// Not an `MGE_XE_` name: it is no switch of the helper.
    const CHILD: &str = "MGE_TEST_HELLO_STOP_CHILD";

    /// True in the child process that [`in_child`] starts.
    fn in_the_child() -> bool {
        std::env::var_os(CHILD).is_some()
    }

    /// Runs the test `name` of this module alone, in a child process of this test program with
    /// [`CHILD`] set and `MGE_XE_BOX_SECONDS=1` (a box that shows closes by itself), and gives
    /// its exit code and its output. The child is ended when it takes longer than
    /// [`CHILD_SECONDS`].
    fn in_child(name: &str) -> (Option<i32>, String) {
        let module = module_path!().split_once("::").map_or(module_path!(), |(_, rest)| rest);
        let test = format!("{module}::{name}");
        // The child's output goes to a file, not a pipe: a pipe that nobody reads while this
        // test waits would stop a child that writes more than the pipe holds.
        let log = std::env::temp_dir().join(format!("mge-hello-stop-{name}-{}.txt", std::process::id()));
        let file = std::fs::File::create(&log).unwrap();
        let program = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(program)
            .args([test.as_str(), "--exact", "--test-threads=1", "--nocapture"])
            .env(CHILD, "1")
            .env("MGE_XE_BOX_SECONDS", "1")
            .stdout(file.try_clone().unwrap())
            .stderr(file)
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if started.elapsed().as_secs() >= CHILD_SECONDS {
                child.kill().ok();
                child.wait().ok();
                panic!(
                    "{test} did not end in {CHILD_SECONDS} s in its child process (its output: {})",
                    log.display()
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        std::fs::remove_dir_all(child_root(child.id())).ok();
        let output = std::fs::read_to_string(&log).unwrap_or_default();
        std::fs::remove_file(&log).ok();
        (status.code(), output)
    }

    /// The child ended with the exit code of another extension format, after the lines of the
    /// refusal and with no box: a replay has no game.
    fn assert_replay_stop(code: Option<i32>, output: &str, reason: &str) {
        let expected = nirender_wgpu::stream_format::EXIT_EXTENSION_FORMAT as i32;
        assert_eq!(code, Some(expected), "the exit code of the child; its output:\n{output}");
        assert!(
            output.contains(reason),
            "the child did not name the reason '{reason}':\n{output}"
        );
        assert!(
            output.contains("make the capture again with this build"),
            "the child did not ask for a new capture:\n{output}"
        );
        let boxed = output
            .lines()
            .any(|line| line.starts_with("box:") || line.starts_with("refusal:"));
        assert!(!boxed, "the child showed the box of a live session:\n{output}");
    }

    #[test]
    fn a_replay_without_a_hello_stops_with_no_box() {
        let (code, output) = in_child("a_replay_without_a_hello_stops_in_this_process");
        assert_replay_stop(code, &output, "sent no hello record");
    }

    #[test]
    fn a_replay_with_a_hello_of_another_format_stops_with_no_box() {
        let (code, output) = in_child("a_replay_with_a_hello_of_another_format_stops_in_this_process");
        assert_replay_stop(
            code,
            &output,
            &format!("writes the extension format {}", EXTENSION_FORMAT + 1),
        );
    }

    /// The child entry of [`a_replay_without_a_hello_stops_with_no_box`]: it ends its process.
    #[test]
    fn a_replay_without_a_hello_stops_in_this_process() {
        if !in_the_child() {
            return;
        }
        let land = replay_land();
        land.stop_without_hello();
        panic!("the replay played on without a hello");
    }

    /// The child entry of [`a_replay_with_a_hello_of_another_format_stops_with_no_box`]: it
    /// ends its process.
    #[test]
    fn a_replay_with_a_hello_of_another_format_stops_in_this_process() {
        if !in_the_child() {
            return;
        }
        let mut land = replay_land();
        let mut hello = vec![0u8; HELLO_BUILD_ID_AT + HELLO_BUILD_ID_BYTES];
        hello[..4].copy_from_slice(&1u32.to_le_bytes());
        hello[4..8].copy_from_slice(&(EXTENSION_FORMAT + 1).to_le_bytes());
        hello[HELLO_BUILD_ID_AT..HELLO_BUILD_ID_AT + 4].copy_from_slice(b"test");
        land.data(HELLO_ID, &hello);
        panic!(
            "the replay played on with a hello of the extension format {}",
            EXTENSION_FORMAT + 1
        );
    }
}

/// The sets of the views of their own are freed whole (D82 caps, design B): every part of a set goes
/// at one free, the bytes that the views count include every part, and a free lets the views make
/// sets again after an out-of-memory error. The Reviewer planted four faults that the other tests
/// did not catch: a free without the grass, the bytes without the post states, a free that leaves
/// the views held, and the glows freed at the wrong number.
#[cfg(test)]
mod set_free_tests {
    use super::*;

    /// A distant land with distant land off, in a folder of this process, and that folder.
    pub(super) fn land_with_no_data(tag: &str) -> (DistantLand, PathBuf) {
        let root = std::env::temp_dir().join(format!("mge-set-free-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        land.offline();
        (land, root)
    }

    /// The free of a set calls the free of each part of it, and each call counts itself (a count of
    /// the calls to the statics: a free that leaves one out leaves its count at 0), and the views
    /// that an out-of-memory error held make sets again. No GPU: the statics have no GPU part, so
    /// what the test sees is the calls, not the memory.
    #[test]
    fn a_free_of_a_set_calls_the_free_of_every_part_and_ends_the_hold() {
        let (mut land, root) = land_with_no_data("calls");
        let document = ConfigDocument::open(root.join(FILE_NAME));
        land.statics = Some(statics::Statics::start(&document, root.join("no-statics"), &land.core_mods));
        land.tier_views.creation_failed();
        assert!(land.tier_views.held(), "an out-of-memory error holds the views");

        land.free_sets(3);

        let counts = land.statics.as_ref().unwrap().releases();
        assert_eq!(
            counts,
            statics::ReleaseCounts {
                view_groups: 1,
                view_set: 1,
                grass_set: 1
            },
            "each part of the set was freed once"
        );
        assert!(!land.tier_views.held(), "a free of a set ends the hold");
        std::fs::remove_dir_all(&root).ok();
    }

    /// Real GPU objects: the glows, the post state and the grass set of a spare, and the statics'
    /// GPU objects of a small catalog. The bytes that the views count are the sum of the three; a
    /// free of the set takes all three away (the glow set has the number of the set plus 1, since 0
    /// is the main view's) and gives back the bytes before the spare; and the hold of an error ends.
    /// `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_free_of_a_set_takes_its_glows_and_post_state_and_their_bytes() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        // The features and the limits that the helper asks for: the statics make their GPU objects too.
        let descriptor = wgpu::DeviceDescriptor {
            required_features: nirender_wgpu::required_features(),
            required_limits: nirender_wgpu::fixed_limits(),
            ..Default::default()
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&descriptor)).expect("a device with the helper's features and limits");
        let mut views = view::ViewBinding::new(&device);
        let commands = nirender_wgpu::FrameCommands::default();
        let scene = nirender_wgpu::SceneView {
            device: &device,
            queue: &queue,
            commands: &commands,
            target_format: wgpu::TextureFormat::Bgra8Unorm,
            depth_format: wgpu::TextureFormat::Depth32Float,
            target_size: (64, 64),
            frame: 0,
            view_key: nirender_wgpu::ViewKey::MAIN,
            samples: 1,
            tone_at_end: false,
            view: [0.0; 16],
            projection: [0.0; 16],
            eye: [0.0; 3],
            interior: false,
            like_exterior: true,
            wireframe: false,
            fog_on: false,
            fog_color: [0.0; 4],
            fog_start: 0.0,
            fog_end: 0.0,
            sun_direction: None,
            sun_color: [0.0; 3],
            sun_ambient: [0.0; 3],
            ambient: [0.0; 3],
            picture: None,
            depth: None,
            before_depth: None,
            lights: None,
        };

        let (mut land, root) = land_with_no_data("gpu");
        land.lights = Some(distant_lights::DistantLights::with_glows(&scene, &views.layout, 4));
        let light = lamp_grid::LampBinding::new(&device);
        views.refresh(&device, &light);
        // The statics with the GPU objects of a catalog of one place, as after the load (W215: N5, N6).
        let document = ConfigDocument::open(root.join(FILE_NAME));
        let (mut statics, late) = statics::Statics::with_late_catalog(&document, b"W215 set free");
        statics.set_views(&views);
        late.arrive();
        statics.finish_load(&scene);
        land.statics = Some(statics);
        let before = land.views_live_bytes();
        assert_eq!(before, 0, "no spare: the main view's own sets are not counted");

        // Every part that this land can have for the spare 2: its glow set (number 3), its post state and its grass set.
        let spare = 2;
        assert!(land.lights.as_mut().unwrap().ensure_set(&device, spare + 1) > 0);
        land.post_places.resize_with(spare + 1, || None);
        land.post_places[spare] = Some(post::PostView::place_with_textures(&device, (64, 64)));
        let statics = land.statics.as_mut().unwrap();
        let grass_wanted = statics.grass_set_bytes_needed(spare);
        assert!(
            grass_wanted > 0,
            "the statics have their GPU objects, and the spare has no grass set yet"
        );
        assert_eq!(
            statics.ensure_grass_set(&device, spare),
            grass_wanted,
            "the grass set of the spare is made"
        );
        assert_eq!(
            statics.grass_set_bytes_needed(spare),
            0,
            "the grass set of the spare is there"
        );
        // The view binding of the land holds the two view groups of the spare, as the first frame of a view of its own makes them.
        assert!(views.ensure_set(&device, &light, spare));
        assert!(views.group(view::tier(spare)).is_some() && views.group(view::tier_game(spare)).is_some());
        land.view_binding = Some(views);
        let glow_bytes = land.lights.as_ref().unwrap().views_bytes();
        let post_bytes = land.post_places[spare].as_ref().unwrap().bytes();
        let statics_bytes = land.statics.as_ref().unwrap().views_bytes();
        assert!(
            glow_bytes > 0 && post_bytes > 0 && statics_bytes == grass_wanted,
            "the three parts have bytes: {glow_bytes}, {post_bytes} and {statics_bytes} (the grass set {grass_wanted})"
        );
        assert_eq!(
            land.views_live_bytes(),
            glow_bytes + post_bytes + statics_bytes,
            "the bytes of the views count the glows, the post states and the statics"
        );

        land.tier_views.creation_failed();
        assert!(land.tier_views.held());
        land.free_sets(spare);

        assert!(
            !land.lights.as_ref().unwrap().has_set(spare + 1),
            "the glow set of the spare is gone"
        );
        assert!(land.post_places[spare].is_none(), "the post state of the spare is gone");
        let statics = land.statics.as_ref().unwrap();
        assert_eq!(
            statics.grass_set_bytes_needed(spare),
            grass_wanted,
            "the grass set of the spare is gone"
        );
        assert_eq!(
            statics.views_bytes(),
            0,
            "the statics have no bytes of the views after the free"
        );
        let views = land.view_binding.as_ref().unwrap();
        assert!(
            views.group(view::tier(spare)).is_none() && views.group(view::tier_game(spare)).is_none(),
            "the view groups of the spare are gone"
        );
        assert!(views.group(view::MAIN).is_some(), "the main view's group stays");
        assert_eq!(
            land.views_live_bytes(),
            before,
            "the bytes are back to what they were before the spare"
        );
        assert!(!land.tier_views.held(), "a free of a set ends the hold");
        std::fs::remove_dir_all(&root).ok();
    }
}

#[cfg(test)]
mod interior_start_tests {
    use super::*;

    /// An interior cell of the distant land data, by the name the game has for it.
    const INTERIOR: &[u8] = b"Mournhold, Godsreach";

    /// A session that starts in an interior cell with statics, whose catalog comes after the
    /// first world frame (W234): the frame takes the catalog, and the cell is a distant cell from
    /// then on. With the catalog taken only in the distant path (behind the `distant_cell` gate
    /// of `before_world`) or in a wait on the loading screen, the cell never became one.
    /// `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn an_interior_start_takes_a_late_catalog_and_becomes_a_distant_cell() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        // The features and the limits that the helper asks for: the frame makes the post chain too.
        let descriptor = wgpu::DeviceDescriptor {
            required_features: nirender_wgpu::required_features(),
            required_limits: nirender_wgpu::fixed_limits(),
            ..Default::default()
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&descriptor)).expect("a device with the helper's features and limits");
        let commands = nirender_wgpu::FrameCommands::default();
        let scene = nirender_wgpu::SceneView {
            device: &device,
            queue: &queue,
            commands: &commands,
            target_format: wgpu::TextureFormat::Bgra8Unorm,
            depth_format: wgpu::TextureFormat::Depth32Float,
            target_size: (64, 64),
            frame: 0,
            view_key: nirender_wgpu::ViewKey::MAIN,
            samples: 1,
            tone_at_end: false,
            view: [0.0; 16],
            projection: [0.0; 16],
            eye: [0.0; 3],
            interior: true,
            like_exterior: false,
            wireframe: false,
            fog_on: false,
            fog_color: [0.0; 4],
            fog_start: 0.0,
            fog_end: 0.0,
            sun_direction: None,
            sun_color: [0.0; 3],
            sun_ambient: [0.0; 3],
            ambient: [0.0; 3],
            picture: None,
            depth: None,
            before_depth: None,
            lights: None,
        };

        let (mut land, root) = super::set_free_tests::land_with_no_data("late-catalog");
        // The game side has said hello: a frame without one stops the helper.
        land.hello = Some("test".to_string());
        let document = ConfigDocument::open(root.join(FILE_NAME));
        let (statics, late) = statics::Statics::with_late_catalog(&document, INTERIOR);
        land.statics = Some(statics);
        let mut environment: Environment = bytemuck::Zeroable::zeroed();
        environment.version = Environment::VERSION;
        environment.interior_name[..INTERIOR.len()].copy_from_slice(INTERIOR);
        land.environment = Some(environment);

        land.frame(&scene);
        assert!(
            !land.distant_cell,
            "before the catalog the interior cell is not a distant cell"
        );

        late.arrive();
        land.frame(&scene);
        assert!(
            land.distant_cell,
            "the frame after the catalog came takes it, and the interior cell is a distant cell"
        );

        // Another interior cell, not in the data, is not one.
        environment.interior_name = [0; 64];
        environment.interior_name[..4].copy_from_slice(b"Cell");
        land.environment = Some(environment);
        land.frame(&scene);
        assert!(
            !land.distant_cell,
            "an interior cell that the data does not have is not a distant cell"
        );
        std::fs::remove_dir_all(&root).ok();
    }
}

#[cfg(test)]
mod frame_value_tests {
    use super::*;

    /// A device with the helper's features and limits: the frame makes the post chain too.
    struct TestDevice {
        device: wgpu::Device,
        queue: wgpu::Queue,
        commands: nirender_wgpu::FrameCommands,
    }

    impl TestDevice {
        fn new() -> TestDevice {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let adapter =
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
            let descriptor = wgpu::DeviceDescriptor {
                required_features: nirender_wgpu::required_features(),
                required_limits: nirender_wgpu::fixed_limits(),
                ..Default::default()
            };
            let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))
                .expect("a device with the helper's features and limits");
            TestDevice {
                device,
                queue,
                commands: nirender_wgpu::FrameCommands::default(),
            }
        }

        /// The world scene of an exterior cell, 64 x 64 pixels.
        fn scene(&self) -> SceneView<'_> {
            nirender_wgpu::SceneView {
                device: &self.device,
                queue: &self.queue,
                commands: &self.commands,
                target_format: wgpu::TextureFormat::Bgra8Unorm,
                depth_format: wgpu::TextureFormat::Depth32Float,
                target_size: (64, 64),
                frame: 0,
                view_key: nirender_wgpu::ViewKey::MAIN,
                samples: 1,
                tone_at_end: false,
                view: [0.0; 16],
                projection: [0.0; 16],
                eye: [0.0; 3],
                interior: false,
                like_exterior: false,
                wireframe: false,
                fog_on: false,
                fog_color: [0.0; 4],
                fog_start: 0.0,
                fog_end: 0.0,
                sun_direction: None,
                sun_color: [0.0; 3],
                sun_ambient: [0.0; 3],
                ambient: [0.0; 3],
                picture: None,
                depth: None,
                before_depth: None,
                lights: None,
            }
        }
    }

    /// The game's draws of a test: none.
    struct NoDraws;

    impl Replay for NoDraws {
        fn replay(&mut self, _pass: &mut wgpu::RenderPass<'static>, _view: &nirender_wgpu::ReplayView) {}

        fn count(&self) -> usize {
            0
        }
    }

    /// A DDS file of one RGBA pixel, as `dds_layout` reads it.
    fn one_pixel_dds() -> Vec<u8> {
        let mut dds = super::dds_tests::dds_head(1, 1, 1, None);
        dds.extend([0u8; 4]);
        dds
    }

    /// A load of the terrain with no mesh: enough for the terrain's GPU objects.
    fn loaded_terrain() -> Loaded {
        Loaded {
            terrain: TerrainFile::default(),
            atlas: one_pixel_dds(),
            material: one_pixel_dds(),
            material_flags: one_pixel_dds(),
            patch_albedo: one_pixel_dds(),
            blend_patterns: one_pixel_dds(),
        }
    }

    /// A live session with distant land on in the settings and the load of the terrain under
    /// way: the load ends when the sender sends it, as the loader thread does.
    fn land_with_a_load(tag: &str) -> (DistantLand, PathBuf, std::sync::mpsc::Sender<Result<Loaded, String>>) {
        let (mut land, root) = super::set_free_tests::land_with_no_data(tag);
        // The game side has said hello: a frame without one stops the helper.
        land.hello = Some("test".to_string());
        land.synchronous = false;
        let (sender, receiver) = channel();
        land.loading = Some(receiver);
        land.settings = Some(Settings {
            version: Settings::VERSION,
            flags: USE_DISTANT_LAND,
            ..bytemuck::Zeroable::zeroed()
        });
        (land, root, sender)
    }

    /// `before_world` in a pass of its own: true when it drew the distant land.
    fn before_world(land: &mut DistantLand, scene: &SceneView) -> bool {
        let size = wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        };
        let attachment = |format| {
            scene
                .device
                .counted_texture(&wgpu::TextureDescriptor {
                    label: Some("a test's target"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .counted_view(&wgpu::TextureViewDescriptor::default())
        };
        let color = attachment(scene.target_format);
        let depth = attachment(scene.depth_format);
        let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("a test's frame"),
        });
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("a test's world"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        let drew = land.before_world(scene, &mut pass, &mut NoDraws);
        drop(pass);
        scene.queue.submit([encoder.finish()]);
        drew
    }

    /// W576: the post chain gets the night of the environment in `switches.y`, for a port that
    /// sets a look by the hour (Ultra Bloom's exposure). The null: a day gives 0.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_gets_the_night() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root) = super::set_free_tests::land_with_no_data("night");
        for night in [0.7, 0.0] {
            land.environment = Some(Environment {
                version: Environment::VERSION,
                night,
                ..bytemuck::Zeroable::zeroed()
            });
            match land.post_inputs(&scene) {
                Ok((variables, _, _)) => assert_eq!(variables.switches[1], night),
                Err(_) => panic!("no inputs of the post chain with an environment"),
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// W341 step B, acceptance 1: a load of the terrain that ends between `frame` and
    /// `before_world` draws no land in that frame. The frame's answers said "no terrain", so its
    /// blend, fog and sky are those of a frame without the land. The next frame draws it. On the
    /// code before step B, `before_world` asks again, finishes the load, and draws the land: this
    /// test fails there. `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_load_that_ends_after_the_frame_counts_from_the_next_frame() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root, sender) = land_with_a_load("load-after-frame");

        let parameters = land.frame(&scene);
        assert!(!parameters.blend, "the load has not ended: the frame has no distant land");
        sender.send(Ok(loaded_terrain())).unwrap();
        assert!(
            !before_world(&mut land, &scene),
            "the load ended after the frame: the land waits for the next frame"
        );

        let parameters = land.frame(&scene);
        assert!(parameters.blend, "the next frame has the terrain");
        assert!(before_world(&mut land, &scene), "and draws it");
        std::fs::remove_dir_all(&root).ok();
    }

    /// W341 step B, acceptance 1: distant land that goes off after `frame` (a rejection of the
    /// statics, a settings record that `after_frame` applies) is still drawn by that frame's
    /// `before_world`: the frame's blend, fog and sky were made for the land. It is off from the
    /// next frame. On the code before step B, `before_world` reads the field again and leaves the
    /// land out: this test fails there.
    #[test]
    #[ignore = "needs a GPU"]
    fn distant_land_that_goes_off_after_the_frame_counts_from_the_next_frame() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root, sender) = land_with_a_load("off-after-frame");
        sender.send(Ok(loaded_terrain())).unwrap();

        let parameters = land.frame(&scene);
        assert!(
            parameters.blend,
            "the load ended before the frame: the frame has distant land"
        );
        land.enabled = false;
        assert!(
            before_world(&mut land, &scene),
            "the frame said distant land: its before_world draws the land"
        );

        let parameters = land.frame(&scene);
        assert!(!parameters.blend, "the next frame has distant land off");
        assert!(!before_world(&mut land, &scene), "and draws no land");
        std::fs::remove_dir_all(&root).ok();
    }

    /// W341 step B, acceptance 1, the second case: a frame under a menu after a world frame. Its
    /// `before_world` takes "under a menu", and not the answers of the world frame before it: the
    /// frame's value is written on each path of `frame`, the early return of a menu too. It passes
    /// on the code before step B, where `before_world` reads `menu_reuse`.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_frame_under_a_menu_after_a_world_frame_draws_no_land() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root, sender) = land_with_a_load("menu-after-world");
        sender.send(Ok(loaded_terrain())).unwrap();
        assert!(land.frame(&scene).blend, "the world frame has distant land");
        assert!(before_world(&mut land, &scene), "and draws it");

        // A menu that shows the picture kept under it (`menu_caching`).
        land.settings = Some(Settings {
            version: Settings::VERSION,
            flags: USE_DISTANT_LAND | USE_MENU_CACHING,
            ..bytemuck::Zeroable::zeroed()
        });
        let mut environment: Environment = bytemuck::Zeroable::zeroed();
        environment.version = Environment::VERSION;
        environment.flags = 64;
        land.environment = Some(environment);
        land.menu_kept = true;
        let parameters = land.frame(&scene);
        assert!(parameters.post && !parameters.blend, "the menu frame shows the kept picture");
        assert!(!before_world(&mut land, &scene), "under a menu: no land");
        std::fs::remove_dir_all(&root).ok();
    }

    /// W648 (b) step 1: a frame with no world and no wait (the main menu) puts the terrain on
    /// the GPU when the loader thread is done, one time. Before the end of the load it does
    /// nothing. On the code before step 1, `after_frame` returns at once with no wait, and the
    /// terrain stays off the GPU until a world frame or a wait: this test fails there.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_menu_frame_puts_the_terrain_on_the_gpu() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root, sender) = land_with_a_load("menu-frame-load");
        assert!(land.prefetch.is_none(), "no wait: a menu frame");

        land.after_frame(&scene);
        assert!(
            land.loading.is_some() && land.gpu.is_none(),
            "the load has not ended: nothing to do"
        );

        sender.send(Ok(loaded_terrain())).unwrap();
        land.after_frame(&scene);
        assert!(land.loading.is_none(), "the menu frame took the end of the load");
        assert!(land.gpu.is_some(), "and made the terrain's GPU objects");

        land.after_frame(&scene);
        assert!(
            land.loading.is_none() && land.gpu.is_some(),
            "a later menu frame changes nothing"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// W319: the weather's multipliers (sun 2, ambient 1/2) reach the land and the view's
    /// ambient light (`frame_view`), the clouds values of the sky (`sky`), the sun of the water
    /// (`water_frame_of`) and the grass only while the light for each pixel is on in the cell, as
    /// `isPPLActive` of Direct3D 9 gates them. With it off, and with "interiors only" in an
    /// exterior, they are 1 and 1. Binary fractions: exact in f32.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_weather_multipliers_need_the_light_for_each_pixel() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.like_exterior = true;
        scene.projection = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, -1.0, 0.0,
        ];
        scene.sun_direction = Some([0.0, 0.6, -0.8]);
        scene.sun_color = [0.75, 0.625, 0.5];
        scene.sun_ambient = [0.25, 0.375, 0.5];
        scene.ambient = [0.25, 0.125, 0.0];
        let (mut land, root) = super::set_free_tests::land_with_no_data("w319-multipliers");
        let mut environment: Environment = bytemuck::Zeroable::zeroed();
        environment.version = Environment::VERSION;
        environment.flags = 8;
        environment.light_sun_mult = 2.0;
        environment.light_amb_mult = 0.5;
        land.environment = Some(environment);
        land.interior = false;
        land.facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };

        // The sun colour and the ambient light (red, green, blue) of each part. The water has
        // no ambient light of its own.
        let parts = |land: &mut DistantLand| {
            let view = land.frame_view(&scene, &scene.projection);
            let sky = land.sky(&scene).expect("a sky with the scattering");
            let water = land.water_frame_of(&scene, None).expect("a water frame");
            let grass = land.grass_frame(&scene);
            let rgb = |v: [f32; 4]| [v[0], v[1], v[2]];
            [
                ("land", rgb(view.sun_color), Some(rgb(view.ambient))),
                ("sky", rgb(sky[7]), Some([sky[3][3], sky[4][3], sky[5][3]])),
                ("water", water.sun_color, None),
                ("grass", rgb(grass.sun_color), Some(rgb(grass.ambient))),
            ]
        };
        let without = ([0.75, 0.625, 0.5], [0.5, 0.5, 0.5]);
        let with = ([1.5, 1.25, 1.0], [0.25, 0.25, 0.25]);
        let cases = [
            ("per-pixel light off", (false, false), without),
            ("per-pixel light in interiors only, in an exterior", (true, true), without),
            ("per-pixel light on", (true, false), with),
        ];
        for (case, (on, interiors_only), (sun, ambient)) in cases {
            land.per_pixel = (on, interiors_only, 0.0, false);
            for (part, part_sun, part_ambient) in parts(&mut land) {
                assert_eq!(part_sun, sun, "{case}: the sun of the {part}");
                if let Some(part_ambient) = part_ambient {
                    assert_eq!(part_ambient, ambient, "{case}: the ambient light of the {part}");
                }
            }
        }
        std::fs::remove_dir_all(&root).ok();
    }

    // W341 step C, piece C1: which values the post chain takes, and when. The numbers are binary
    // fractions or whole numbers, so the checks are exact.

    /// A camera of the game with its near plane at 1.
    const GAME_PROJECTION: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, -1.0, 0.0,
    ];

    /// A record above the water, with the sun visible and the linear fog.
    fn day_record() -> Environment {
        Environment {
            version: Environment::VERSION,
            fog_start: 100.0,
            fog_end: 200.0,
            fog_exp_start: 300.0,
            fog_exp_divisor: 400.0,
            fog_near_start: 500.0,
            fog_near_end: 600.0,
            nice_weather: 0.5,
            sun_pos: [0.5, 0.25, 0.75],
            fog_col_far: [0.125, 0.25, 0.375],
            time: 10.0,
            sun_vis: 1.0,
            has_water: 1,
            water_plane: 64.0,
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// A record under water, with the sun not visible and the exponential fog, in a cell without
    /// water. Each value of [`RecordValues`] differs from that of [`day_record`].
    fn night_record() -> Environment {
        Environment {
            version: Environment::VERSION,
            flags: 1 | 2,
            fog_start: 1100.0,
            fog_end: 1200.0,
            fog_exp_start: 1300.0,
            fog_exp_divisor: 1400.0,
            fog_near_start: 1500.0,
            fog_near_end: 1600.0,
            nice_weather: 1.0,
            sun_pos: [0.25, 0.5, 0.125],
            fog_col_far: [0.5, 0.625, 0.75],
            time: 20.0,
            night: 1.0,
            precipitation: 1.5,
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// What the post chain takes from the record, for a scene without a sun direction, with
    /// distant land on in a cell that has it.
    #[derive(Debug, PartialEq)]
    struct RecordValues {
        sun_vis: f32,
        sun_vector: [f32; 3],
        time: f32,
        water_level: f32,
        sun_pos: [f32; 3],
        under_water: f32,
        far_fog: [f32; 3],
        fog: [f32; 4],
        /// The exponential fog, the night and the precipitation.
        switches: [f32; 3],
        /// The flags of the water and of the sun.
        flags: u32,
        /// The chain has the depth of the distant land.
        distant: bool,
    }

    const DAY_VALUES: RecordValues = RecordValues {
        sun_vis: 1.0,
        sun_vector: [-0.5, -0.25, -0.75],
        time: 10.0,
        water_level: 64.0,
        sun_pos: [0.5, 0.25, 0.75],
        under_water: 0.0,
        far_fog: [0.125, 0.25, 0.375],
        fog: [100.0, 200.0, 500.0, 600.0],
        switches: [0.0, 0.0, 0.0],
        flags: 16 | 32,
        distant: true,
    };

    const NIGHT_VALUES: RecordValues = RecordValues {
        sun_vis: 0.333,
        // The direction of the light is the one before the turn at the horizon.
        sun_vector: [-0.25, -0.5, 0.125],
        time: 20.0,
        water_level: -1.0e9,
        sun_pos: [0.25, 0.5, 0.125],
        under_water: 1.0,
        far_fog: [0.5, 0.625, 0.75],
        fog: [1300.0, 1400.0, 1500.0, 1600.0],
        switches: [1.0, 1.0, 1.5],
        flags: 8 | 64,
        distant: false,
    };

    /// A record comes as the game's stream brings it.
    fn feed(land: &mut DistantLand, record: &Environment) {
        land.data(ENVIRONMENT_ID, bytemuck::bytes_of(record));
    }

    fn post_values(land: &DistantLand, scene: &SceneView) -> (post::Variables, u32, Option<[f32; 2]>) {
        land.post_inputs(scene)
            .unwrap_or_else(|reason| panic!("no inputs of the post chain: {reason}"))
    }

    /// The four fog distances of the post chain: the start and the end (with the exponential fog,
    /// its start and its divisor), then the near start and the near end.
    fn fog_values(variables: &post::Variables) -> [f32; 4] {
        [
            variables.fogcol[3],
            variables.fognearcol[3],
            variables.fog_near[0],
            variables.fog_near[1],
        ]
    }

    fn record_values(land: &DistantLand, scene: &SceneView) -> RecordValues {
        let (variables, flags, distant) = post_values(land, scene);
        let xyz = |v: [f32; 4]| [v[0], v[1], v[2]];
        RecordValues {
            sun_vis: variables.eyevec[3],
            sun_vector: xyz(variables.sunvec),
            time: variables.sunvec[3],
            water_level: variables.suncol[3],
            sun_pos: xyz(variables.sunpos),
            under_water: variables.sunpos[3],
            far_fog: xyz(variables.fogcol),
            fog: fog_values(&variables),
            switches: xyz(variables.switches),
            flags: flags & (8 | 16 | 32 | 64),
            distant: distant.is_some(),
        }
    }

    /// Each call of the post chain takes the newest record, also one that came after `frame`: a
    /// second world scene in one frame brings a new record and no new `frame`.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_takes_the_newest_record_at_each_call() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root, _load) = land_with_a_load("w341-newest-record");
        feed(&mut land, &day_record());
        land.frame(&scene);
        assert!(land.facts.on && land.facts.cell, "distant land is on in the frame");
        assert_eq!(record_values(&land, &scene), DAY_VALUES, "the record of the frame");

        feed(&mut land, &night_record());
        assert_eq!(record_values(&land, &scene), NIGHT_VALUES, "a record after the frame");

        feed(&mut land, &day_record());
        assert_eq!(record_values(&land, &scene), DAY_VALUES, "one more record");
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The newest record goes with the facts of the last `frame`, not with the settings as they
    /// are at the call: a view of its own can come before the `frame` of its frame.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_takes_the_facts_of_the_last_frame() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_on = true;
        scene.fog_start = 44.0;
        scene.fog_end = 54.0;
        let (mut land, root, _load) = land_with_a_load("w341-facts-of-the-frame");
        let without_distant_land = RecordValues {
            fog: [44.0, 54.0, 44.0, 54.0],
            distant: false,
            ..DAY_VALUES
        };
        for (on, expected) in [(true, DAY_VALUES), (false, without_distant_land)] {
            land.settings = Some(Settings {
                version: Settings::VERSION,
                flags: if on { USE_DISTANT_LAND } else { 0 },
                ..bytemuck::Zeroable::zeroed()
            });
            feed(&mut land, &night_record());
            land.frame(&scene);
            assert_eq!((land.facts.on, land.facts.cell), (on, true), "the facts of the frame");

            land.enabled = !on;
            feed(&mut land, &day_record());
            assert_eq!(record_values(&land, &scene), expected, "distant land on in the frame: {on}");
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Each call of the post chain takes the fog distances of its own scene when distant land is
    /// off or the cell has none, and those of the record otherwise. With the fog of the game off,
    /// no pixel reaches them. No `frame` comes before the calls.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_takes_the_fog_distances_of_its_scene_without_distant_land() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = |fog: Option<(f32, f32)>| {
            let mut scene = gpu.scene();
            scene.projection = GAME_PROJECTION;
            scene.fog_on = fog.is_some();
            // Not 0 with the fog off: these values must not show.
            (scene.fog_start, scene.fog_end) = fog.unwrap_or((7.0, 9.0));
            scene
        };
        let exp_start_off = 1.0e9 / 4.4;
        // Each scene with its distances for the linear and for the exponential fog.
        let scenes = [
            (
                "the first scene",
                scene(Some((44.0, 54.0))),
                [44.0, 54.0, 44.0, 54.0],
                [10.0, 10.0, 44.0, 54.0],
            ),
            (
                "the second scene",
                scene(Some((88.0, 108.0))),
                [88.0, 108.0, 88.0, 108.0],
                [20.0, 20.0, 88.0, 108.0],
            ),
            (
                "the fog off",
                scene(None),
                [1.0e9, 2.0e9, 1.0e9, 2.0e9],
                [exp_start_off, (2.0e9 - exp_start_off) / 4.4, 1.0e9, 2.0e9],
            ),
        ];
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-fog-of-the-scene");
        for (on, cell) in [(false, false), (false, true), (true, false), (true, true)] {
            land.facts = DistantFacts {
                on,
                cell,
                terrain: true,
                like_exterior: true,
            };
            for (name, scene, linear, exponential) in &scenes {
                for (record, of_record, of_scene) in [
                    (day_record(), DAY_VALUES.fog, *linear),
                    (night_record(), NIGHT_VALUES.fog, *exponential),
                ] {
                    feed(&mut land, &record);
                    let (variables, _, _) = post_values(&land, scene);
                    let expected = if on && cell { of_record } else { of_scene };
                    assert_eq!(
                        fog_values(&variables),
                        expected,
                        "{name}, distant land on: {on}, a cell with it: {cell}, flags {}",
                        record.flags
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Two calls of the post chain with the same record: each takes the eye, the light, the fog
    /// colour, the size and the kind of place of its own scene, and the sun of the scene without
    /// the multipliers of the weather. After a scene with a sun direction, one without it takes
    /// the direction from the record. The depth terms are those of the scene's own projection.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_takes_the_values_of_its_scene_at_each_call() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut main = gpu.scene();
        main.projection = GAME_PROJECTION;
        main.eye = [1.0, 2.0, 3.0];
        main.like_exterior = true;
        main.fog_color = [0.125, 0.25, 0.375, 1.0];
        main.sun_direction = Some([0.0, 0.5, -0.5]);
        main.sun_color = [0.75, 0.625, 0.5];
        main.sun_ambient = [0.25, 0.375, 0.5];
        main.ambient = [0.25, 0.125, 0.0];
        let mut view = gpu.scene();
        view.projection = GAME_PROJECTION;
        // A near plane at 128. One below 64 gives the land the same near plane as that of `main`.
        view.projection[14] = -128.0;
        view.target_size = (32, 16);
        view.eye = [4.0, 5.0, 6.0];
        view.interior = true;
        view.fog_color = [0.5, 0.625, 0.75, 1.0];
        view.sun_color = [0.25, 0.125, 0.0625];
        view.ambient = [0.125, 0.0625, 0.03125];

        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-values-of-the-scene");
        land.facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };
        land.per_pixel = (true, false, 0.0, false);
        let mut record = day_record();
        // The record's eye and multipliers: the post chain takes none of them.
        record.eye = [7.0, 8.0, 9.0];
        record.light_sun_mult = 2.0;
        record.light_amb_mult = 0.5;
        feed(&mut land, &record);

        let xyz = |v: [f32; 4]| [v[0], v[1], v[2]];
        let values = |scene: &SceneView| {
            let (variables, flags, distant) = post_values(&land, scene);
            assert_eq!(
                distant,
                Some(nirender_wgpu::depth::terms(&land.land_projection(scene))),
                "the depth terms of the scene"
            );
            (
                [
                    xyz(variables.eyepos),
                    xyz(variables.fognearcol),
                    xyz(variables.sunvec),
                    xyz(variables.suncol),
                    xyz(variables.sunamb),
                ],
                variables.sunamb[3],
                [variables.fog_near[2], variables.fog_near[3]],
                flags & (1 | 2 | 4),
            )
        };
        let of_main = (
            [
                [1.0, 2.0, 3.0],
                [0.125, 0.25, 0.375],
                [0.0, 0.5, -0.5],
                [0.75, 0.625, 0.5],
                [0.5, 0.5, 0.5],
            ],
            0.0,
            [1.0 / 64.0, 1.0 / 64.0],
            2,
        );
        let of_view = (
            [
                [4.0, 5.0, 6.0],
                [0.5, 0.625, 0.75],
                DAY_VALUES.sun_vector,
                [0.25, 0.125, 0.0625],
                [0.125, 0.0625, 0.03125],
            ],
            1.0,
            [1.0 / 32.0, 1.0 / 16.0],
            1,
        );
        assert_eq!(values(&main), of_main, "the main view");
        assert_eq!(values(&view), of_view, "a view of its own");
        assert_eq!(values(&main), of_main, "the main view again");
        assert_ne!(
            land.land_projection(&main),
            land.land_projection(&view),
            "the two scenes have different depth terms"
        );
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Two rules of the post chain are not those of a view of the land. The far fog colour of the
    /// post chain is always that of the record, and the view has the colour of the scene in a
    /// plain interior. The post chain has the exponential fog with flag 1 alone. The view also
    /// needs a camera above the water (no flag 2) and a frame in a place like an exterior.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_has_its_own_far_fog_and_exponential_rules() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_color = [0.5, 0.625, 0.75, 1.0];
        let [red, green, blue] = DAY_VALUES.far_fog;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-post-and-view");
        for scene_like_exterior in [true, false] {
            scene.like_exterior = scene_like_exterior;
            scene.interior = !scene_like_exterior;
            for frame_like_exterior in [true, false] {
                land.facts.like_exterior = frame_like_exterior;
                for flags in 0..4 {
                    feed(&mut land, &Environment { flags, ..day_record() });
                    let (variables, _, _) = post_values(&land, &scene);
                    let view = land.frame_view(&scene, &scene.projection);
                    let case = format!("scene {scene_like_exterior}, frame {frame_like_exterior}, flags {flags}");

                    assert_eq!(variables.fogcol[..3], [red, green, blue], "{case}: the far fog of the post");
                    let of_view = if scene_like_exterior {
                        [red, green, blue, 1.0]
                    } else {
                        scene.fog_color
                    };
                    assert_eq!(view.fog_color, of_view, "{case}: the far fog of the view");

                    let exponential = |on: bool| if on { 1.0 } else { 0.0 };
                    assert_eq!(
                        variables.switches[0],
                        exponential(flags & 1 != 0),
                        "{case}: the exponential fog of the post"
                    );
                    assert_eq!(
                        view.flags[0],
                        exponential(flags == 1 && frame_like_exterior),
                        "{case}: the exponential fog of the view"
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// `run_post` gives false when the chain gave an error (W766 commit 6, the Reviewer's C3 of
    /// verdict 1154): the chain wrote nothing, so the callers tone or copy the picture. The frame
    /// has the inputs of the chain (a record) and a post state, but the chain has no shader and the
    /// scene no copy of the picture: `Post::run` gives an error before its first pass.
    #[test]
    #[ignore = "needs a GPU"]
    fn run_post_gives_false_when_the_chain_gave_an_error() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w766-run-post");
        feed(&mut land, &day_record());
        post_values(&land, &scene);
        let waves = water::flat_wave_texture(&scene);
        land.post = Some(Post::new(&scene, &[], waves, &|_| None, 1.0, None));
        let target = gpu.device.counted_texture(&wgpu::TextureDescriptor {
            label: Some("run post test"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: scene.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = target.counted_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        assert!(!land.run_post(&scene, &mut encoder, &view), "a chain that gave an error ran");
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// `hdrframe` (W766 commit 7, the design's 3.3): a shader of the chain reads the float scene
    /// before the tone step, with its light above 1, where `lastshader` has it clamped to 1. The
    /// scene's copy holds 2.0 in red. The test shader writes `hdrframe` / 4 into red and
    /// `lastshader` / 4 into green: 0.5 and 0.25 in the 8-bit target. The null: `hdrframe` bound
    /// to `lastshader` gives 0.25 in red.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_shader_of_the_chain_reads_the_light_above_1_in_hdrframe() {
        const FILE: &str = "//! interface: mge-xe-wgsl 1
//! passes: main
//! category: tone

@fragment fn main(in: Quad) -> @location(0) vec4f {
    let scene = textureSampleLevel(hdrframe, point_clamp, in.tex, 0.0).r;
    let clamped = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0).r;
    return vec4f(scene / 4.0, clamped / 4.0, 0.0, 1.0);
}
";
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let (width, height) = (64u32, 64u32);
        let texture = |format, usage| {
            gpu.device.counted_texture(&wgpu::TextureDescriptor {
                label: Some("hdrframe test"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        // The scene's copy of the picture: (2, 0.5, 0, 1) in each pixel.
        let picture = texture(
            wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let texel: Vec<u8> = [2.0f32, 0.5, 0.0, 1.0]
            .into_iter()
            .flat_map(|value| half::f16::from_f32(value).to_le_bytes())
            .collect();
        gpu.queue.write_texture(
            picture.as_image_copy(),
            &texel.repeat((width * height) as usize),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 8),
                rows_per_image: Some(height),
            },
            picture.size(),
        );
        let picture_view = picture.counted_view(&Default::default());
        let depth = texture(
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth_view = depth.counted_view(&Default::default());
        let target = texture(
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let target_view = target.counted_view(&Default::default());
        let mut scene = gpu.scene();
        assert_eq!(scene.target_format, target.format(), "the target has the scene's format");
        scene.projection = GAME_PROJECTION;
        scene.picture = Some(&picture_view);
        scene.depth = Some(&depth_view);
        let (mut land, root) = super::set_free_tests::land_with_no_data("w766-hdrframe");
        feed(&mut land, &day_record());
        post_values(&land, &scene);
        let waves = water::flat_wave_texture(&scene);
        let read = |path: &str| (path == "shaders/XEshaders/w766 hdrframe.wgsl").then(|| FILE.as_bytes().to_vec());
        land.post = Some(Post::new(&scene, &["w766 hdrframe".to_string()], waves, &read, 1.0, None));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        assert!(land.run_post(&scene, &mut encoder, &target_view), "the chain ran");
        let readback = gpu.device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("hdrframe test read"),
            size: u64::from(width * height * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
            },
            target.size(),
        );
        gpu.queue.submit([encoder.finish()]);
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, |result| result.expect("the readback maps"));
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the device waits");
        let bytes = readback.slice(..).get_mapped_range().expect("the readback").to_vec();
        // Bgra8Unorm: blue, green, red, alpha. 0.5 is 127.5 levels and 0.25 is 63.75.
        let wrong: Vec<[u8; 4]> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|[_, green, red, _]| !(127..=128).contains(red) || !(63..=64).contains(green))
            .copied()
            .collect();
        assert!(
            wrong.is_empty(),
            "{} pixels without hdrframe / 4 in red and lastshader / 4 in green; the first (BGRA) {:?}",
            wrong.len(),
            wrong.first()
        );
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Without a record the post chain has no inputs, before the first `frame` and after it. A
    /// record of another version is no record, and it does not replace one.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_has_no_inputs_without_a_record() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root, _load) = land_with_a_load("w341-no-record");
        let other_version = Environment {
            version: Environment::VERSION + 1,
            ..night_record()
        };
        let no_record = |land: &DistantLand| land.post_inputs(&scene).err() == Some(part::NO_ENVIRONMENT);
        assert!(no_record(&land), "before the first frame");
        feed(&mut land, &other_version);
        assert!(no_record(&land), "with a record of another version");
        land.frame(&scene);
        assert!(no_record(&land), "after a frame");

        feed(&mut land, &day_record());
        feed(&mut land, &other_version);
        assert_eq!(record_values(&land, &scene), DAY_VALUES, "the last record that counts stays");
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    // W341 step C, piece C2: which fog each other reader takes. Each reader has its own rules,
    // and its own values without a record.

    /// The fog colour of the scene in the tests of C2. Its alpha is not 1, and none of its values
    /// is one of [`day_record`].
    const SCENE_FOG: [f32; 4] = [0.5, 0.625, 0.75, 0.25];

    /// A view of the land has the far fog colour of the record, with an alpha of 1, in a scene
    /// like an exterior. In a plain interior, and without a record, it has the four values of the
    /// scene. The facts of the frame do not count.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_view_takes_the_far_fog_of_the_record_in_a_scene_like_an_exterior() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_color = SCENE_FOG;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-view-far-fog");
        let [red, green, blue] = DAY_VALUES.far_fog;
        for record in [None, Some(day_record())] {
            land.environment = record;
            for scene_like_exterior in [true, false] {
                scene.like_exterior = scene_like_exterior;
                for frame_like_exterior in [true, false] {
                    land.facts.like_exterior = frame_like_exterior;
                    let expected = if record.is_some() && scene_like_exterior {
                        [red, green, blue, 1.0]
                    } else {
                        SCENE_FOG
                    };
                    assert_eq!(
                        land.frame_view(&scene, &scene.projection).fog_color,
                        expected,
                        "a record: {}, scene {scene_like_exterior}, frame {frame_like_exterior}",
                        record.is_some()
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// A view of the land has the start and the divisor of the exponential curve, and the near
    /// distances: those of the newest record with distant land on in a cell that has it, else
    /// those of its own scene. Without a record it has 0, 1 and the fog of the settings in each
    /// case, and no exponential fog.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_view_takes_the_fog_distances_of_its_call() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-view-distances");
        land.settings_fog = (7.0, 9.0);
        let exp_start_off = 1.0e9 / 4.4;
        let fog_off = [exp_start_off, (2.0e9 - exp_start_off) / 4.4, 1.0e9, 2.0e9];
        let records = [
            ("the first record", day_record(), [300.0, 400.0, 500.0, 600.0]),
            ("a newer record", night_record(), [1300.0, 1400.0, 1500.0, 1600.0]),
        ];
        for (on, cell) in [(false, false), (false, true), (true, false), (true, true)] {
            land.facts = DistantFacts {
                on,
                cell,
                terrain: true,
                like_exterior: true,
            };
            for (game_fog, of_scene) in [
                (Some((44.0, 54.0)), [10.0, 10.0, 44.0, 54.0]),
                (Some((88.0, 108.0)), [20.0, 20.0, 88.0, 108.0]),
                (None, fog_off),
            ] {
                scene.fog_on = game_fog.is_some();
                // With the fog off, its distances do not count.
                (scene.fog_start, scene.fog_end) = game_fog.unwrap_or((11.0, 13.0));
                let case = format!("distant land on: {on}, a cell with it: {cell}, the game's fog {game_fog:?}");
                land.environment = None;
                let view = land.frame_view(&scene, &scene.projection);
                assert_eq!(view.fog, [0.0, 1.0, 7.0, 9.0], "{case}: without a record");
                assert_eq!(view.flags[0], 0.0, "{case}: the exponential fog without a record");
                for (name, record, of_record) in &records {
                    feed(&mut land, record);
                    assert_eq!(
                        land.frame_view(&scene, &scene.projection).fog,
                        if on && cell { *of_record } else { of_scene },
                        "{case}: {name}"
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The grass has the four values of the scene's fog colour in each place, also without a
    /// record, and never the far fog colour of the record.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_grass_takes_the_four_values_of_the_fog_of_its_scene() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-grass-fog");
        for record in [None, Some(day_record())] {
            land.environment = record;
            for like_exterior in [true, false] {
                scene.like_exterior = like_exterior;
                for fog in [SCENE_FOG, [0.25, 0.5, 0.0, 0.75]] {
                    scene.fog_color = fog;
                    assert_eq!(
                        land.grass_frame(&scene).fog_color,
                        fog,
                        "a record: {}, like an exterior: {like_exterior}",
                        record.is_some()
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The water has the far fog colour and the sky colour of the record in a scene like an
    /// exterior. In a plain interior both are the first three values of the scene's fog colour.
    /// The facts of the frame do not count, and without a record there is no water.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_water_takes_its_far_fog_by_its_scene() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_color = SCENE_FOG;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-water-fog");
        let sky_col = [0.0625, 0.1875, 0.3125];
        let of_scene = [0.5, 0.625, 0.75];
        for scene_like_exterior in [true, false] {
            scene.like_exterior = scene_like_exterior;
            for frame_like_exterior in [true, false] {
                land.facts.like_exterior = frame_like_exterior;
                let case = format!("scene {scene_like_exterior}, frame {frame_like_exterior}");
                land.environment = None;
                assert_eq!(
                    land.water_frame_of(&scene, None).err(),
                    Some(part::NO_ENVIRONMENT),
                    "{case}: without a record"
                );
                feed(&mut land, &Environment { sky_col, ..day_record() });
                let water = land.water_frame_of(&scene, None).expect("a water frame");
                let (far, sky) = if scene_like_exterior {
                    (DAY_VALUES.far_fog, sky_col)
                } else {
                    (of_scene, of_scene)
                };
                assert_eq!(water.fog_color_far, far, "{case}: the far fog");
                assert_eq!(water.sky_color, sky, "{case}: the sky colour");
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The sky has the far fog colour of the record, whatever the fog colour of its scene is and
    /// also in a scene that is not like an exterior: its own test reads the facts of the frame.
    /// There is no sky without flag 8, without a record, or in a frame in a plain interior.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_sky_takes_the_far_fog_of_the_record_after_its_own_test() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_color = SCENE_FOG;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-sky-fog");
        let scattering = Environment {
            flags: 8,
            ..day_record()
        };
        for scene_like_exterior in [true, false] {
            scene.like_exterior = scene_like_exterior;
            let case = format!("scene {scene_like_exterior}");
            land.facts = DistantFacts {
                on: true,
                cell: true,
                terrain: true,
                like_exterior: true,
            };
            land.environment = None;
            assert!(land.sky(&scene).is_none(), "{case}: without a record");
            feed(&mut land, &day_record());
            assert!(land.sky(&scene).is_none(), "{case}: without flag 8");
            feed(&mut land, &scattering);
            let sky = land.sky(&scene).expect("a sky with the scattering");
            assert_eq!(sky[0][..3], DAY_VALUES.far_fog, "{case}: the far fog");
            land.facts.like_exterior = false;
            assert!(land.sky(&scene).is_none(), "{case}: a frame in a plain interior");
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// W341 step C, piece C4: the view and the sky each take their own answer for the scattering,
    /// also where only one of them is on. Where both are on, they have the same numbers. With the
    /// scattering off, the view has only zeros in its five values.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_view_and_the_sky_take_their_own_scattering_answers() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-scattering");
        // The scene is like an exterior, the terrain is on the GPU, the frame is like an exterior.
        let cases = [
            (true, true, true),
            (true, false, true),
            (true, true, false),
            (false, true, true),
        ];
        for flags in [0, 8] {
            feed(
                &mut land,
                &Environment {
                    flags,
                    sky_col: [0.25, 0.5, 0.75],
                    sky_scatter_far: [0.75, 0.25, 0.5, 0.5],
                    outscatter: [0.125, 0.25, 0.375],
                    inscatter: [0.5, 0.625, 0.75],
                    ..day_record()
                },
            );
            for (scene_like_exterior, terrain, frame_like_exterior) in cases {
                scene.like_exterior = scene_like_exterior;
                land.facts = DistantFacts {
                    on: true,
                    cell: true,
                    terrain,
                    like_exterior: frame_like_exterior,
                };
                let case =
                    format!("flags {flags}, scene {scene_like_exterior}, terrain {terrain}, frame {frame_like_exterior}");
                let view = land.frame_view(&scene, &scene.projection);
                let values = [view.sun_pos, view.sky, view.outscatter, view.inscatter, view.sun_altitude];
                let sky = land.sky(&scene);
                let view_on = flags == 8 && scene_like_exterior;
                let sky_on = flags == 8 && terrain && frame_like_exterior;
                assert_eq!(view.sky[3], if view_on { 1.0 } else { 0.0 }, "{case}: the view");
                assert_eq!(sky.is_some(), sky_on, "{case}: the sky");
                if !view_on {
                    assert_eq!(values, [[0.0; 4]; 5], "{case}: the values of the view");
                }
                if let Some(sky) = sky.filter(|_| view_on) {
                    assert_eq!(view.sky[..3], sky[2][..3], "{case}: the sky colour");
                    assert_eq!(view.sun_pos[..3], sky[3][..3], "{case}: the sun");
                    assert_eq!(view.outscatter[..3], sky[4][..3], "{case}: the first scatter colour");
                    assert_eq!(view.inscatter[..3], sky[5][..3], "{case}: the second scatter colour");
                    assert_eq!(view.sun_altitude, sky[6], "{case}: the altitude");
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// W341 step C, piece C5: the sky is above the water by the eye of its scene, also with the
    /// eye of the record on the other side of the plane. The next scene, with the same record, has
    /// its own answer: nothing is stored.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_sky_takes_the_eye_of_its_scene_for_the_water() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-sky-eye");
        land.facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };
        // The plane of the record is at 64.
        for (record_height, heights) in [(63.0, [(65.0, 1.0), (64.5, 1.0)]), (65.0, [(64.0, 0.0), (63.0, 0.0)])] {
            feed(
                &mut land,
                &Environment {
                    flags: 8,
                    eye: [1.0, 2.0, record_height],
                    ..day_record()
                },
            );
            for (height, above) in heights {
                scene.eye = [4.0, 5.0, height];
                let sky = land.sky(&scene).expect("a sky with the scattering");
                assert_eq!(
                    sky[2][3], above,
                    "the record's eye at {record_height}, the scene's eye at {height}"
                );
            }
        }
        // One record, and scenes on both sides of the plane.
        for (height, above) in [(65.0, 1.0), (63.0, 0.0), (65.0, 1.0)] {
            scene.eye = [4.0, 5.0, height];
            let sky = land.sky(&scene).expect("a sky with the scattering");
            assert_eq!(sky[2][3], above, "one record, the scene's eye at {height}");
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    // W341 step C, piece C3: which sun and which ambient light each reader takes. With a sun
    // direction, the rule of the land and the rule of the grass give the same sun. Without one,
    // the game's scenes have no sun colour, and both give 0. So only these tests, with a scene
    // that the game does not make, show that the two rules differ.

    /// The sun and the ambient light of [`lit_scene`] without the multipliers of the weather.
    const RAW_SUN: [f32; 3] = [0.75, 0.625, 0.5];
    const RAW_AMBIENT: [f32; 3] = [0.5, 0.625, 1.0];

    /// The same light times the multipliers of [`lit_land`]: 2 for the sun, 1/2 for the ambient.
    const LIT_SUN: [f32; 3] = [1.5, 1.25, 1.0];
    const LIT_AMBIENT: [f32; 3] = [0.25, 0.3125, 0.5];

    const SUN_DIRECTION: [f32; 3] = [0.0, 0.6, -0.8];

    /// Another light for each pixel than that of [`lit_land`], in both numbers.
    const OTHER_LIGHT: PerPixel = PerPixel {
        sun: 4.0,
        ambient: 0.25,
        fade: 0.0,
        original: false,
        bright: false,
    };

    /// A scene like an exterior with a sun colour and both parts of the ambient light. It has no
    /// sun direction.
    fn lit_scene(gpu: &TestDevice) -> SceneView<'_> {
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.like_exterior = true;
        scene.sun_color = RAW_SUN;
        scene.sun_ambient = [0.25, 0.375, 0.5];
        scene.ambient = [0.25, 0.25, 0.5];
        scene
    }

    /// Distant land in a frame like an exterior, with the light for each pixel on. Its record has
    /// the scattering, which the sky needs, and two multipliers that are not 1 and not equal.
    fn lit_land(tag: &str) -> (DistantLand, PathBuf) {
        let (mut land, root) = super::set_free_tests::land_with_no_data(tag);
        land.facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };
        land.per_pixel = (true, false, 0.0, false);
        feed(
            &mut land,
            &Environment {
                flags: 8,
                light_sun_mult: 2.0,
                light_amb_mult: 0.5,
                ..day_record()
            },
        );
        (land, root)
    }

    /// The name of a reader, its sun colour and its ambient light. The water has no ambient light
    /// of its own.
    type ReaderLight = (&'static str, [f32; 3], Option<[f32; 3]>);

    /// What the four readers take for `scene`.
    fn taken_light(land: &mut DistantLand, scene: &SceneView) -> [ReaderLight; 4] {
        let rgb = |[red, green, blue, _]: [f32; 4]| [red, green, blue];
        let view = land.frame_view(scene, &scene.projection);
        let sky = land.sky(scene).expect("a sky with the scattering");
        let water = land.water_frame_of(scene, None).expect("a water frame");
        let grass = land.grass_frame(scene);
        [
            ("view", rgb(view.sun_color), Some(rgb(view.ambient))),
            ("sky", rgb(sky[7]), Some([sky[3][3], sky[4][3], sky[5][3]])),
            ("water", water.sun_color, None),
            ("grass", rgb(grass.sun_color), Some(rgb(grass.ambient))),
        ]
    }

    /// The light by the rules of the readers: the sun of the land for the view and the sky, the
    /// sun of the grass for the water and the grass.
    fn expected_light(land_sun: [f32; 3], grass_sun: [f32; 3], ambient: [f32; 3]) -> [ReaderLight; 4] {
        [
            ("view", land_sun, Some(ambient)),
            ("sky", land_sun, Some(ambient)),
            ("water", grass_sun, None),
            ("grass", grass_sun, Some(ambient)),
        ]
    }

    /// One line for each reader whose light is not the expected one. A test collects the lines of
    /// its cases, so that each wrong reader has its name in the result.
    fn wrong_readers(case: &str, taken: [ReaderLight; 4], expected: [ReaderLight; 4]) -> Vec<String> {
        taken
            .into_iter()
            .zip(expected)
            .filter(|(taken, expected)| taken != expected)
            .map(|((reader, sun, ambient), (_, expected_sun, expected_ambient))| {
                format!("{case}: the {reader}: {sun:?} and {ambient:?}, expected {expected_sun:?} and {expected_ambient:?}")
            })
            .collect()
    }

    /// Without a sun direction, the view and the sky have no sun, and the water in a scene like an
    /// exterior and the grass keep the sun colour. Each has the multiplier of the sun on its sun
    /// and the other one on its ambient light, with and without a direction. With a direction, all
    /// four have the same sun. Without the light for each pixel, both multipliers are 1.
    #[test]
    #[ignore = "needs a GPU"]
    fn each_reader_keeps_its_rule_for_a_scene_without_a_sun_direction() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = lit_scene(&gpu);
        let (mut land, root) = lit_land("w341-sun-rules");
        let mut failures = Vec::new();
        for (on, sun, ambient) in [(true, LIT_SUN, LIT_AMBIENT), (false, RAW_SUN, RAW_AMBIENT)] {
            land.per_pixel.0 = on;
            for (direction, land_sun) in [(None, [0.0; 3]), (Some(SUN_DIRECTION), sun)] {
                scene.sun_direction = direction;
                let case = format!("per-pixel light {on}, direction {direction:?}");
                let taken = taken_light(&mut land, &scene);
                failures.extend(wrong_readers(&case, taken, expected_light(land_sun, sun, ambient)));
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
        assert!(failures.is_empty(), "wrong light:\n{}", failures.join("\n"));
    }

    /// The facts of a smoke: a particle system with alpha blending.
    const SMOKE: DrawFacts = DrawFacts {
        class: 12,
        blend_enable: true,
        source_blend: 5,
        destination_blend: 6,
        depth_write: false,
        specular_power: 0.0,
        emissive: [0.0; 4],
        particles: true,
    };

    /// A fire: a particle system that adds to the picture.
    const FIRE: DrawFacts = DrawFacts {
        destination_blend: 2,
        ..SMOKE
    };

    /// What `shade` makes of a draw with a sun and a point light: its record, its lights and its
    /// answer.
    struct Shaded {
        record: DrawData,
        lights: [LightData; 2],
        answer: DrawLights,
    }

    /// The draw of [`shaded`] before `shade`. The sun's direction is not of unit length, so that a
    /// changed direction shows.
    fn game_draw(lit: bool) -> (DrawData, [LightData; 2]) {
        use bytemuck::Zeroable;
        let record = DrawData {
            flags: [u32::from(lit), 1, 0, 0],
            scene_ambient: [0.5, 0.25, 0.125, 1.0],
            ..DrawData::zeroed()
        };
        let sun = LightData {
            diffuse: [1.0, 0.5, 0.25, 0.0],
            ambient: [0.5, 0.25, 0.125, 0.0],
            position: [0.0, 0.0, 0.0, 3.0],
            direction: [0.0, 0.0, -2.0, 0.0],
            ..LightData::zeroed()
        };
        let lamp = LightData {
            diffuse: [1.0, 0.75, 0.5, 0.0],
            position: [10.0, 20.0, 30.0, 1.0],
            attenuation: [0.0, 0.01, 0.0, 0.0],
            cone: [0.0, 0.0, 300.0, 0.0],
            ..LightData::zeroed()
        };
        (record, [sun, lamp])
    }

    fn shaded(land: &mut DistantLand, facts: &DrawFacts, lit: bool) -> Shaded {
        let (mut record, mut lights) = game_draw(lit);
        let answer = land.shade(&mut record, &mut lights, facts);
        Shaded { record, lights, answer }
    }

    /// Distant land that starts with `text` in `[distant_land]`.
    fn land_with_settings(tag: &str, text: &str) -> (DistantLand, PathBuf) {
        let root = std::env::temp_dir().join(format!("mge-w712-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), format!("[distant_land]\nenabled = false\n{text}")).unwrap();
        let mut land = DistantLand::start(&root, false);
        land.offline();
        (land, root)
    }

    /// The light of a frame: the light for each pixel with its fade on, and two multipliers of the
    /// weather that are not 1. `particles` is the tune, and `flags` those of the environment.
    fn choose_light(land: &mut DistantLand, original: bool, particles: f32, flags: u32) {
        land.per_pixel = (true, false, 1.75, original);
        let multipliers = Environment {
            flags,
            light_sun_mult: 4.0,
            light_amb_mult: 0.25,
            ..day_record()
        };
        feed(land, &multipliers);
        land.tunables.start_at(tunables::PARTICLES, particles);
        land.choose_light();
    }

    /// The rule of the light of a particle, with the setting true, false and not in the file: only
    /// a particle system that is not of a sky class takes the light of the original engine, lit or
    /// not and with any blend, and only in a frame with the light for each pixel.
    #[test]
    fn the_settings_choose_the_light_of_the_particles() {
        let sky: Vec<DrawFacts> = (1..=8).map(|class| DrawFacts { class, ..SMOKE }).collect();
        let weather = DrawFacts { class: 9, ..SMOKE };
        let mesh = DrawFacts {
            particles: false,
            ..SMOKE
        };
        let mut engine_light = 0;
        for (tag, text, engine) in [
            ("true", "per_pixel_particles = true\n", false),
            ("false", "per_pixel_particles = false\n", true),
            ("missing", "", true),
        ] {
            let (mut land, root) = land_with_settings(tag, text);
            // The light for each pixel: on, only in interiors, and the cell is an interior.
            for (on, interiors_only, interior, in_frame) in [
                (true, false, false, true),
                (true, false, true, true),
                (true, true, false, false),
                (true, true, true, true),
                (false, false, false, false),
                (false, true, true, false),
            ] {
                land.per_pixel = (on, interiors_only, 1.75, false);
                land.interior = interior;
                land.choose_light();
                assert_eq!(land.shade.is_some(), in_frame);
                assert_eq!(land.engine_particles, engine && in_frame, "setting {tag}");
                let other = sky.iter().chain([&mesh]).map(|facts| (facts, false));
                for (facts, particle) in [(&SMOKE, true), (&FIRE, true), (&weather, true)].into_iter().chain(other) {
                    for lit in [false, true] {
                        let own_only = engine && in_frame && particle;
                        let expected = if own_only {
                            DrawLights::OwnOnly
                        } else {
                            DrawLights::WithWorld
                        };
                        assert_eq!(
                            shaded(&mut land, facts, lit).answer,
                            expected,
                            "setting {tag}, per-pixel light {on}, interiors only {interiors_only}, interior {interior}, \
                             lit {lit}, {facts:?}"
                        );
                        engine_light += u32::from(own_only);
                    }
                }
            }
            drop(land);
            std::fs::remove_dir_all(&root).ok();
        }
        // 2 settings, 3 frames, 3 particle systems, lit and not.
        assert_eq!(engine_light, 2 * 3 * 3 * 2);
    }

    /// The live tune changes the light of the particles from the next frame on, and its reset gives
    /// the setting back.
    #[test]
    fn the_tune_changes_the_light_of_the_particles_in_play() {
        for (tag, text, at_start) in [
            ("tune-true", "per_pixel_particles = true\n", DrawLights::WithWorld),
            ("tune-missing", "", DrawLights::OwnOnly),
        ] {
            let (mut land, root) = land_with_settings(tag, text);
            land.per_pixel = (true, false, 0.0, false);
            for (command, answer) in [
                ("set lights.particles 1", DrawLights::WithWorld),
                ("set lights.particles 0", DrawLights::OwnOnly),
                ("reset lights.particles", at_start),
            ] {
                assert!(land.tunables.command(command).is_some(), "{command}");
                land.choose_light();
                assert_eq!(shaded(&mut land, &SMOKE, true).answer, answer, "{tag}, {command}");
            }
            drop(land);
            std::fs::remove_dir_all(&root).ok();
        }
    }

    /// The light of the original engine: a particle system, lit or not and with any blend, keeps
    /// the game's lights and ambient light, and it has none of the bits 16, 128 and 512. Under
    /// water it keeps its other bits.
    #[test]
    fn a_particle_with_the_engines_light_keeps_the_lights_of_the_game() {
        let (mut land, root) = land_with_settings("engine", "");
        for original in [false, true] {
            for (name, facts, water_bits) in [("smoke", SMOKE, 0), ("fire", FIRE, 2 | 256)] {
                for lit in [false, true] {
                    for flags in [0, 2] {
                        choose_light(&mut land, original, 0.0, flags);
                        let case = format!("{name}, lit {lit}, original {original}, environment flags {flags}");
                        let (game_record, game_lights) = game_draw(lit);
                        let Shaded { record, lights, answer } = shaded(&mut land, &facts, lit);

                        assert_eq!(answer, DrawLights::OwnOnly, "{case}");
                        assert_eq!(bytemuck::bytes_of(&lights), bytemuck::bytes_of(&game_lights), "{case}");
                        // The bits and the fog on the distance from the camera, and nothing more.
                        let mut expected = game_record;
                        expected.counts[3] = 1 | if flags == 2 { water_bits } else { 0 };
                        expected.fog[3] = 1.0;
                        assert_eq!(bytemuck::bytes_of(&record), bytemuck::bytes_of(&expected), "{case}");
                    }
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// With the tune 1, a particle system takes its light for each pixel as a draw of the world
    /// that is none does. With the tune 0, that stays for a draw that is no particle system, as
    /// the copies for the extension's lights are, and for a particle system of a sky class.
    #[test]
    fn each_other_draw_keeps_the_light_for_each_pixel() {
        let (mut land, root) = land_with_settings("pixel", "");
        let mesh = DrawFacts {
            particles: false,
            ..SMOKE
        };
        let mut cases = vec![(1.0, SMOKE), (1.0, FIRE), (0.0, mesh)];
        cases.extend((1..=8).map(|class| (0.0, DrawFacts { class, ..SMOKE })));
        for original in [false, true] {
            let light_bits = 1 | 16 | 128 | if original { 0 } else { 512 };
            for &(particles, facts) in &cases {
                choose_light(&mut land, original, particles, 0);
                let drawn = shaded(&mut land, &facts, true);
                let no_particles = DrawFacts {
                    particles: false,
                    ..facts
                };
                choose_light(&mut land, original, 1.0, 0);
                let expected = shaded(&mut land, &no_particles, true);

                let case = format!("tune {particles}, original {original}, {facts:?}");
                assert_eq!(drawn.answer, DrawLights::WithWorld, "{case}");
                assert_eq!(drawn.record.counts[3], light_bits, "{case}");
                let game_lights = game_draw(true).1;
                for (light, game_light) in drawn.lights.iter().zip(&game_lights) {
                    assert_ne!(bytemuck::bytes_of(light), bytemuck::bytes_of(game_light), "{case}");
                }
                assert_eq!(
                    bytemuck::bytes_of(&drawn.record),
                    bytemuck::bytes_of(&expected.record),
                    "{case}"
                );
                assert_eq!(
                    bytemuck::bytes_of(&drawn.lights),
                    bytemuck::bytes_of(&expected.lights),
                    "{case}"
                );
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// `distant_land.pbr_lights` "bright" adds [`PBR_BRIGHT_BIT`] to a draw lit for each pixel,
    /// with the game's lights and with the original ones. "game", and no key in the file, add
    /// nothing, so the draws are as without the key.
    #[test]
    fn the_bright_pbr_light_has_its_own_bit() {
        let facts = DrawFacts {
            particles: false,
            ..SMOKE
        };
        let files = [
            ("", false),
            ("pbr_lights = \"game\"", false),
            ("pbr_lights = \"bright\"", true),
        ];
        for (text, bright) in files {
            let (mut land, root) = land_with_settings("pbr-lights", text);
            for original in [false, true] {
                choose_light(&mut land, original, 1.0, 0);
                let drawn = shaded(&mut land, &facts, true);

                let light_bits = 1 | 16 | 128 | if original { 0 } else { 512 };
                let expected = if bright { light_bits | PBR_BRIGHT_BIT } else { light_bits };
                assert_eq!(drawn.record.counts[3], expected, "{text:?}, original {original}");
            }
            drop(land);
            std::fs::remove_dir_all(&root).ok();
        }
    }

    /// `render.tone_curve` reaches the row [`TONE_CURVE_SLOT`] of the frame values: 1 for
    /// "khronos_pbr_neutral" and 2 for "none"; 0 for "mge" and for a file without the key.
    /// `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_tone_curve_of_the_settings_is_in_its_row_of_the_frame_values() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let files = [
            ("", 0.0),
            ("[render]\ntone_curve = \"mge\"", 0.0),
            ("[render]\ntone_curve = \"khronos_pbr_neutral\"", 1.0),
            ("[render]\ntone_curve = \"none\"", 2.0),
        ];
        for (text, value) in files {
            let (mut land, root) = land_with_settings("tone-curve", text);
            // A frame before the start check's hello stops the helper.
            land.hello = Some("test".to_string());
            let parameters = land.frame(&scene);
            assert_eq!(parameters.values[TONE_CURVE_SLOT][0], value, "{text:?}");
            drop(land);
            std::fs::remove_dir_all(&root).ok();
        }
    }

    /// Without the light for each pixel, the tune changes nothing: the record and the lights of a
    /// particle stay as they are.
    #[test]
    fn the_particles_tune_acts_only_with_the_light_for_each_pixel() {
        let (mut land, root) = land_with_settings("off", "");
        for particles in [0.0, 1.0] {
            land.tunables.start_at(tunables::PARTICLES, particles);
            land.per_pixel = (false, false, 1.75, false);
            land.choose_light();
            let (game_record, game_lights) = game_draw(true);
            let Shaded { record, lights, answer } = shaded(&mut land, &SMOKE, true);
            assert_eq!(answer, DrawLights::WithWorld, "tune {particles}");
            assert_eq!(
                bytemuck::bytes_of(&record),
                bytemuck::bytes_of(&game_record),
                "tune {particles}"
            );
            assert_eq!(
                bytemuck::bytes_of(&lights),
                bytemuck::bytes_of(&game_lights),
                "tune {particles}"
            );
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// A particle that writes depth takes the sun's shadow with both lights: the same bits 32 and
    /// 64 and the same values.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_particle_with_the_engines_light_keeps_the_suns_shadow() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let (mut land, root) = land_with_settings("shadow", "");
        choose_light(&mut land, false, 0.0, 0);
        land.shadow = Some(Shadow::new(&gpu.scene(), 256));
        land.shadow_in_frame = true;
        land.scene_sun = Some((SUN_DIRECTION, RAW_SUN));
        let facts = DrawFacts {
            depth_write: true,
            ..SMOKE
        };
        let engine = shaded(&mut land, &facts, true);
        choose_light(&mut land, false, 1.0, 0);
        let pixel = shaded(&mut land, &facts, true);
        drop(land);
        std::fs::remove_dir_all(&root).ok();

        assert_eq!(engine.record.counts[3], 1 | 32 | 64);
        assert_eq!(pixel.record.counts[3], 1 | 16 | 32 | 64 | 128 | 512);
        assert_eq!(engine.record.extension, pixel.record.extension);
        assert_ne!(engine.record.extension[5], [0.0; 4]);
    }

    /// The water in a plain interior has the sun colour of its scene without a multiplier, also
    /// without a sun direction and with the light for each pixel on.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_water_in_a_plain_interior_takes_the_sun_without_a_multiplier() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = lit_scene(&gpu);
        scene.like_exterior = false;
        scene.interior = true;
        let (mut land, root) = lit_land("w341-interior-water");
        land.shade = Some(OTHER_LIGHT);
        assert_eq!(
            land.per_pixel().map(|p| (p.sun, p.ambient)),
            Some((2.0, 0.5)),
            "the multipliers are in force"
        );
        for direction in [None, Some(SUN_DIRECTION)] {
            scene.sun_direction = direction;
            let water = land.water_frame_of(&scene, None).expect("a water frame");
            assert_eq!(water.sun_color, RAW_SUN, "direction {direction:?}");
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Without a record, the view and the grass have the light of their scene with both
    /// multipliers at 1, also with the light for each pixel on. Each keeps its rule for a scene
    /// without a sun direction. The sky and the water need a record.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_view_and_the_grass_have_the_light_of_their_scene_without_a_record() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = lit_scene(&gpu);
        let (mut land, root) = lit_land("w341-light-without-a-record");
        land.environment = None;
        let rgb = |[red, green, blue, _]: [f32; 4]| [red, green, blue];
        let mut failures = Vec::new();
        for (on, direction, land_sun) in [
            (true, None, [0.0; 3]),
            (true, Some(SUN_DIRECTION), RAW_SUN),
            (false, None, [0.0; 3]),
            (false, Some(SUN_DIRECTION), RAW_SUN),
        ] {
            land.per_pixel.0 = on;
            scene.sun_direction = direction;
            let view = land.frame_view(&scene, &scene.projection);
            let grass = land.grass_frame(&scene);
            for (reader, taken, expected) in [
                ("view", (rgb(view.sun_color), rgb(view.ambient)), (land_sun, RAW_AMBIENT)),
                ("grass", (rgb(grass.sun_color), rgb(grass.ambient)), (RAW_SUN, RAW_AMBIENT)),
            ] {
                if taken != expected {
                    failures.push(format!(
                        "per-pixel light {on}, direction {direction:?}: the {reader}: {taken:?}, expected {expected:?}"
                    ));
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
        assert!(failures.is_empty(), "wrong light without a record:\n{}", failures.join("\n"));
    }

    /// Each reader takes the light for each pixel as it is at its call, and never the `shade` that
    /// `frame` stored: a newer record can come after `frame`, and a view can come before it. The
    /// two differ in both numbers, or only one of them is there.
    #[test]
    #[ignore = "needs a GPU"]
    fn each_reader_takes_the_per_pixel_light_of_its_call() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = lit_scene(&gpu);
        scene.sun_direction = Some(SUN_DIRECTION);
        let (mut land, root) = lit_land("w341-live-light");
        let mut failures = Vec::new();
        for (case, on, shade, sun, ambient) in [
            ("another light stored", true, Some(OTHER_LIGHT), LIT_SUN, LIT_AMBIENT),
            ("no light stored", true, None, LIT_SUN, LIT_AMBIENT),
            ("only a stored light", false, Some(OTHER_LIGHT), RAW_SUN, RAW_AMBIENT),
        ] {
            land.per_pixel.0 = on;
            land.shade = shade;
            let taken = taken_light(&mut land, &scene);
            failures.extend(wrong_readers(case, taken, expected_light(sun, sun, ambient)));
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
        assert!(failures.is_empty(), "wrong light:\n{}", failures.join("\n"));
    }
}

#[cfg(test)]
mod tone_curve_tests {
    use super::*;
    use mge_config::ToneCurve;

    /// The CPU's copy of `tone_curve` of [`TONE_CURVES`], in f64.
    fn tone_curve(choice: f32, c: [f64; 3]) -> [f64; 3] {
        if choice < 0.5 {
            return c.map(|v| {
                let x = v.clamp(0.0, 2.2);
                (((0.0548303 * x - 0.189786) * x - 0.154732) * x + 1.12969) * x
            });
        }
        if choice < 1.5 {
            let linear = c.map(|v| v.max(0.0).powf(2.2));
            return pbr_neutral(linear).map(|v| v.powf(1.0 / 2.2));
        }
        c.map(|v| v.clamp(0.0, 1.0))
    }

    /// The CPU's copy of `tone_pbr_neutral`: PBRNeutralToneMapping of the Khronos reference.
    fn pbr_neutral(color: [f64; 3]) -> [f64; 3] {
        let start_compression = 0.8 - 0.04;
        let desaturation = 0.15;

        let x = color[0].min(color[1]).min(color[2]);
        let offset = if x < 0.08 { x - 6.25 * x * x } else { 0.04 };
        let color = color.map(|v| v - offset);

        let peak = color[0].max(color[1]).max(color[2]);
        if peak < start_compression {
            return color;
        }

        let d = 1.0 - start_compression;
        let new_peak = 1.0 - d * d / (peak + d - start_compression);
        let color = color.map(|v| v * new_peak / peak);

        let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
        color.map(|v| v + (new_peak - v) * g)
    }

    /// The CPU's copy of `tone_step` of [`TONE_CURVES`], in f64, with its `TONE_EXPOSURE` of 1.
    fn tone_step(choice: f32, c: [f64; 3]) -> [f64; 3] {
        tone_step_with(choice, c, AGX_OUTSET)
    }

    /// [`tone_step`] with the outset matrix `outset` of AgX (the null puts the identity there).
    fn tone_step_with(choice: f32, c: [f64; 3], outset: [[f64; 3]; 3]) -> [f64; 3] {
        let linear = c.map(|v| v.max(0.0).powf(2.2));
        let toned = if choice < 1.5 {
            pbr_neutral(linear)
        } else if choice > 2.5 {
            agx(linear, outset)
        } else {
            linear
        };
        toned.map(|v| v.max(0.0).powf(1.0 / 2.2).clamp(0.0, 1.0))
    }

    /// A matrix of 3 x 3 given column by column, as `mat3x3f`, times `v`.
    fn times(columns: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|row| (0..3).map(|column| columns[column][row] * v[column]).sum())
    }

    /// The outset matrix of `tone_agx`, column by column.
    const AGX_OUTSET: [[f64; 3]; 3] = [
        [1.1271005818144368, -0.1413297634984383, -0.14132976349843826],
        [-0.11060664309660323, 1.157823702216272, -0.11060664309660294],
        [-0.016493938717834573, -0.016493938717834257, 1.2519364065950405],
    ];

    /// The CPU's copy of `tone_agx` of [`TONE_CURVES`], in f64, with the outset matrix `outset`.
    fn agx(linear: [f64; 3], outset: [[f64; 3]; 3]) -> [f64; 3] {
        let srgb_to_rec2020 = [[0.6274, 0.0691, 0.0164], [0.3293, 0.9195, 0.0880], [0.0433, 0.0113, 0.8956]];
        let rec2020_to_srgb = [
            [1.6605, -0.1246, -0.0182],
            [-0.5876, 1.1329, -0.1006],
            [-0.0728, -0.0083, 1.1187],
        ];
        let inset = [
            [0.856627153315983, 0.137318972929847, 0.11189821299995],
            [0.0951212405381588, 0.761241990602591, 0.0767994186031903],
            [0.0482516061458583, 0.101439036467562, 0.811302368396859],
        ];
        let (min_ev, max_ev) = (-12.47393, 4.026069);
        let v = times(inset, times(srgb_to_rec2020, linear.map(|x| x.max(0.0))));
        let v = v.map(|x| ((x.max(1e-10).log2() - min_ev) / (max_ev - min_ev)).clamp(0.0, 1.0));
        let v = v.map(|x| {
            -17.86 * x.powi(7) + 78.01 * x.powi(6) - 126.7 * x.powi(5) + 92.06 * x.powi(4) - 28.72 * x.powi(3)
                + 4.361 * x.powi(2)
                - 0.1718 * x
                + 0.002857
        });
        let v = times(outset, v).map(|x| x.max(0.0).powf(2.2));
        times(rec2020_to_srgb, v).map(|x| x.clamp(0.0, 1.0))
    }

    fn near(out: [f64; 3], expected: [f64; 3]) -> bool {
        out.iter().zip(expected).all(|(v, e)| (v - e).abs() < 1e-6)
    }

    /// The tone step at the end of a global mode (W766 commit 6) at the greys 0, 0.5, 1, 2 and 4
    /// and at two colours, against numbers that a separate Python script worked out from
    /// pbrNeutral.glsl of the Khronos reference. A value below 0 counts as 0; the result is from
    /// 0 to 1. The null: Khronos PBR Neutral and no curve differ at 0.5, 1 and 2.
    #[test]
    fn the_tone_step_at_the_end_gives_its_numbers() {
        assert_eq!(TONE_CURVES.matches("const TONE_EXPOSURE: f32 = 1.0;").count(), 1);
        let greys = [0.0, 0.5, 1.0, 2.0, 4.0];
        let numbers = [
            (ToneCurve::KhronosPbrNeutral, [0.0, 0.455910, 0.938215, 0.993486, 0.998725]),
            (ToneCurve::None, [0.0, 0.5, 1.0, 1.0, 1.0]),
        ];
        for (curve, expected) in numbers {
            for (grey, number) in greys.into_iter().zip(expected) {
                let out = tone_step(tone_curve_value(curve), [grey; 3]);
                assert!(near(out, [number; 3]), "{curve:?} at {grey}: {out:?}, not {number}");
            }
        }

        let neutral = tone_curve_value(ToneCurve::KhronosPbrNeutral);
        let none = tone_curve_value(ToneCurve::None);
        let out = tone_step(neutral, [2.0, 1.0, 0.3]);
        assert!(near(out, [0.993486, 0.715721, 0.619031]), "{out:?}");
        let out = tone_step(neutral, [-0.5, 0.5, 3.0]);
        assert!(near(out, [0.793921, 0.798476, 0.997548]), "{out:?}");
        let out = tone_step(none, [-0.5, 0.5, 3.0]);
        assert!(near(out, [0.0, 0.5, 1.0]), "{out:?}");

        for grey in [0.5, 1.0, 2.0] {
            let toned = tone_step(neutral, [grey; 3])[0];
            let plain = tone_step(none, [grey; 3])[0];
            assert!((toned - plain).abs() > 0.005, "at {grey}: {toned} and {plain}");
        }
    }

    /// `extension_finish` gives the curve in "mge" only: the one call of `tone_curve` is behind
    /// `!MGE_XE_TONE_AT_END`, and a global mode passes the shaded colour on (W766 commit 6).
    #[test]
    fn the_draws_take_the_curve_in_the_mode_mge_only() {
        let call =
            format!("if !MGE_XE_TONE_AT_END {{\n            lit = tone_curve(frame.values[{TONE_CURVE_SLOT}].x, shaded);");
        assert_eq!(DRAW_SHADER.matches(call.as_str()).count(), 1);
        assert_eq!(DRAW_SHADER.matches("var lit = shaded;").count(), 1);
    }

    /// The tone step "agx" (W766 commit 8) at the greys 0, 0.18, 0.5, 1, 2, 4 and 16 and at two
    /// colours with one channel high, against numbers that a separate Python script worked out
    /// in float64 from the formulas of Filament's ToneMapper.cpp and three.js's order
    /// (agx_numbers.py of the commit's checks), within 1e-5. The null: the outset matrix replaced
    /// with the identity changes the two colours.
    #[test]
    fn the_tone_step_agx_gives_its_numbers() {
        let agx_choice = tone_curve_value(ToneCurve::Agx);
        let numbers: [([f64; 3], [f64; 3]); 9] = [
            ([0.0; 3], [0.002857, 0.002857, 0.002857]),
            ([0.18; 3], [0.176043, 0.176018, 0.176022]),
            ([0.5; 3], [0.531134, 0.531084, 0.531079]),
            ([1.0; 3], [0.782497, 0.782441, 0.782420]),
            ([2.0; 3], [0.937433, 0.937382, 0.937346]),
            ([4.0; 3], [0.982102, 0.982057, 0.982012]),
            ([16.0; 3], [0.982102, 0.982057, 0.982012]),
            ([2.0, 1.0, 0.3], [0.979037, 0.806867, 0.654890]),
            ([0.2, 0.5, 4.0], [0.816768, 0.891768, 1.0]),
        ];
        for (colour, expected) in numbers {
            let out = tone_step(agx_choice, colour);
            let close = out.iter().zip(expected).all(|(v, e)| (v - e).abs() < 1e-5);
            assert!(close, "agx at {colour:?}: {out:?}, not {expected:?}");
        }
        let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for colour in [[2.0, 1.0, 0.3], [0.2, 0.5, 4.0]] {
            let out = tone_step(agx_choice, colour);
            let null = tone_step_with(agx_choice, colour, identity);
            let moved = out.iter().zip(null).any(|(v, n)| (v - n).abs() > 1e-3);
            assert!(moved, "the identity outset at {colour:?}: {null:?} against {out:?}");
        }
    }

    /// The mode of the session: the three global modes tone at the end with their curve, "mge"
    /// does not.
    #[test]
    fn the_global_modes_tone_at_the_end() {
        assert!(!tones_at_end(ToneCurve::Mge));
        assert!(tones_at_end(ToneCurve::KhronosPbrNeutral));
        assert!(tones_at_end(ToneCurve::None));
        assert!(tones_at_end(ToneCurve::Agx));
    }

    /// A frame without the chain: in a global mode the post call reads the picture (not the
    /// depth) for the tone step at the end, with the curve of the mode; in "mge" it reads nothing
    /// and has no tone step.
    #[test]
    fn a_frame_without_the_chain_reads_the_picture_in_a_global_mode_only() {
        let (mut land, root) = super::set_free_tests::land_with_no_data("w766-tone-reads");
        land.answers = FrameAnswers::World(WorldAnswers {
            chain: Some("no shader"),
            sea_caustics: None,
        });
        land.menu_keeping = false;
        let picture_only = Reads {
            picture: true,
            depth: false,
        };
        for (curve, reads, tone) in [
            (ToneCurve::Mge, Reads::NONE, None),
            (ToneCurve::KhronosPbrNeutral, picture_only, Some(1.0)),
            (ToneCurve::None, picture_only, Some(2.0)),
            (ToneCurve::Agx, picture_only, Some(3.0)),
        ] {
            land.tone_curve = curve;
            assert_eq!(land.reads(ReadingCall::Post), reads, "{curve:?}");
            assert_eq!(land.end_tone(), tone, "{curve:?}");
        }
        std::fs::remove_dir_all(&root).ok();
    }

    /// The three curves at the greys 0, 0.5, 1, 2.2 and 3 and at one colour, against numbers
    /// that a separate Python script worked out from the cubic of MGE XE and from
    /// pbrNeutral.glsl of the Khronos reference. The null: "mge" and "khronos_pbr_neutral"
    /// differ at 0.5, 1 and 2.2.
    #[test]
    fn each_tone_curve_gives_its_numbers() {
        let greys = [0.0, 0.5, 1.0, 2.2, 3.0];
        let numbers = [
            (ToneCurve::Mge, [0.0, 0.505866, 0.840002, 1.000006, 1.000006]),
            (ToneCurve::KhronosPbrNeutral, [0.0, 0.455910, 0.938215, 0.994857, 0.997538]),
            (ToneCurve::None, [0.0, 0.5, 1.0, 1.0, 1.0]),
        ];
        for (curve, expected) in numbers {
            for (grey, number) in greys.into_iter().zip(expected) {
                let out = tone_curve(tone_curve_value(curve), [grey; 3]);
                assert!(near(out, [number; 3]), "{curve:?} at {grey}: {out:?}, not {number}");
            }
        }

        // A colour above 1 in one channel: the neutral curve moves the three channels toward one
        // another; the curve of MGE XE takes each channel alone.
        let colour = [2.0, 1.0, 0.3];
        let neutral = tone_curve(tone_curve_value(ToneCurve::KhronosPbrNeutral), colour);
        assert!(near(neutral, [0.993486, 0.715721, 0.619031]), "{neutral:?}");
        let mge = tone_curve(tone_curve_value(ToneCurve::Mge), colour);
        assert!(near(mge, [0.999449, 0.840002, 0.320301]), "{mge:?}");

        for grey in [0.5, 1.0, 2.2] {
            let mge = tone_curve(tone_curve_value(ToneCurve::Mge), [grey; 3])[0];
            let neutral = tone_curve(tone_curve_value(ToneCurve::KhronosPbrNeutral), [grey; 3])[0];
            assert!((mge - neutral).abs() > 0.005, "at {grey}: {mge} and {neutral}");
        }
    }

    /// The draws read the curve from the row that the frame writes, and the world shader holds
    /// the curves.
    #[test]
    fn the_draws_read_the_tone_curve_from_its_row() {
        let call = format!("tone_curve(frame.values[{TONE_CURVE_SLOT}].x, shaded)");
        assert_eq!(DRAW_SHADER.matches(call.as_str()).count(), 1);
        assert!(draw_shader_text("", None).contains(TONE_CURVES));
    }

    /// The GPU's `tone_curve` and `tone_step` ([`TONE_CURVES`]) give the CPU's copies for the four
    /// values, at the greys from 0 to 3 in steps of 0.05 and at three colours, within 1e-4: a
    /// twentieth of a level of 8 bits. `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_gpu_and_the_cpu_give_one_tone_curve() {
        let mut cases: Vec<[f32; 4]> = Vec::new();
        for curve in [ToneCurve::Mge, ToneCurve::KhronosPbrNeutral, ToneCurve::None, ToneCurve::Agx] {
            let choice = tone_curve_value(curve);
            for step in 0..=60 {
                let grey = step as f32 * 0.05;
                cases.push([grey, grey, grey, choice]);
            }
            for [r, g, b] in [[2.0, 1.0, 0.3], [0.05, 0.6, 1.4], [0.9, 0.85, 0.07]] {
                cases.push([r, g, b, choice]);
            }
        }
        let code = format!(
            "{TONE_CURVES}
@group(0) @binding(0) var<storage, read> cases: array<vec4f>;
@group(0) @binding(1) var<storage, read_write> curves: array<vec4f>;
@compute @workgroup_size(64) fn main(@builtin(global_invocation_id) id: vec3u) {{
    if id.x >= arrayLength(&cases) {{ return; }}
    let c = cases[id.x];
    curves[2u * id.x] = vec4f(tone_curve(c.w, c.xyz), 0.0);
    curves[2u * id.x + 1u] = vec4f(tone_step(c.w, c.xyz), 0.0);
}}"
        );

        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tone curve test"),
            source: wgpu::ShaderSource::Wgsl(code.into()),
        });
        let pipeline = device.counted_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("tone curve test"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        // Two results for each case: the curve, then the step.
        let bytes = (cases.len() * size_of::<[f32; 4]>()) as u64;
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| {
            device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let input = buffer("cases", bytes, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let output = buffer(
            "curves",
            2 * bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let readback = buffer(
            "readback",
            2 * bytes,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        queue.write_buffer(&input, 0, bytemuck::cast_slice(&cases));
        let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tone curve test"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups((cases.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, 2 * bytes);
        queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).expect("the readback");
        let mapped = readback.slice(..).get_mapped_range().expect("the curves mapped");
        let gpu: Vec<[f32; 4]> = bytemuck::cast_slice(&mapped[..]).to_vec();

        let mut largest = 0.0f64;
        for (case, gpu) in cases.iter().zip(gpu.chunks_exact(2)) {
            let colour = [case[0], case[1], case[2]].map(f64::from);
            for (name, gpu, cpu) in [
                ("curve", gpu[0], tone_curve(case[3], colour)),
                ("step", gpu[1], tone_step(case[3], colour)),
            ] {
                for (gpu, cpu) in gpu.iter().zip(cpu) {
                    let difference = (f64::from(*gpu) - cpu).abs();
                    largest = largest.max(difference);
                    assert!(difference <= 1e-4, "{name}, case {case:?}: GPU {gpu}, CPU {cpu}");
                }
            }
        }
        println!(
            "the GPU and the CPU agree on {} cases; the largest difference {largest}",
            cases.len()
        );
    }
}

#[cfg(test)]
mod core_mod_file_tests {
    use super::*;

    /// With the folder of `MGE_XE_CORE_MODS_DIR` a core mod comes only from it: the plant, a file
    /// in the game folder, is not read, and a folder that is missing reads nothing. The null:
    /// without the folder the game folder's file is read.
    #[test]
    fn the_folder_of_the_switch_is_the_only_place_of_the_core_mods() {
        let root = std::env::temp_dir().join(format!("mge-core-mods-dir-{}", std::process::id()));
        let game = root.join("Data Files/shaders/core-mods");
        let folder = root.join("fixtures");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(game.join("XE Mod Shadow.wgsl"), "game").unwrap();
        std::fs::write(folder.join("XE Mod Water.wgsl"), "fixture").unwrap();
        let shadow = "shaders/core-mods/XE Mod Shadow.wgsl";
        let water = "shaders/core-mods/XE Mod Water.wgsl";

        assert_eq!(
            core_mod_file(&root, Some(&folder), shadow),
            None,
            "the game folder's file is read"
        );
        assert_eq!(core_mod_file(&root, Some(&folder), water), Some(b"fixture".to_vec()));
        assert_eq!(core_mod_file(&root, Some(&root.join("missing")), shadow), None);
        assert_eq!(core_mod_file(&root, None, shadow), Some(b"game".to_vec()));

        std::fs::remove_dir_all(&root).unwrap();
    }
}
