use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 3;
pub const WEATHER_NAMES: [&str; 10] = [
    "clear",
    "cloudy",
    "foggy",
    "overcast",
    "rain",
    "thunderstorm",
    "ashstorm",
    "blight",
    "snow",
    "blizzard",
];
pub const INPUT_COUNT: usize = 266;
pub const TRIGGER_COUNT: usize = 4;
pub const GRAPHICS_FUNCTION_COUNT: u8 = 54;
pub const HORIZON_BIAS_Z_RANGE: (f32, f32) = (0.0, 32768.0);
pub const HORIZON_OBJECT_BIAS_Z_RANGE: (f32, f32) = (0.0, 32768.0);
pub const HORIZON_NEAR_UNITS_RANGE: (f32, f32) = (0.0, 65536.0);
pub const HORIZON_RING_STEP_RANGE: (f32, f32) = (1.0, 65536.0);
pub const HORIZON_MAX_RANGE_RANGE: (f32, f32) = (1.0, 1_048_576.0);
pub const HORIZON_BINS_RANGE: (u32, u32) = (64, 4096);
pub const HORIZON_SAMPLE_SPACING_RANGE: (f32, f32) = (1.0, 8192.0);
pub const HORIZON_REBUILD_EYE_THRESHOLD_RANGE: (f32, f32) = (0.0, 8192.0);
pub const FULL_TIER_MAX_RANGE: (u8, u8) = (0, 8);
pub const FRAME_LATENCY_RANGE: (u32, u32) = (1, 3);

// Bounds shared with the GUI controls that edit these fields. Validation and
// the widgets must agree, or a value the user just picked is clamped on save.
pub const FOV_RANGE: (f32, f32) = (5.0, 150.0);
pub const DRAW_DISTANCE_RANGE: (f32, f32) = (1.0, 300.0);
pub const NEAR_STATIC_END_RANGE: (f32, f32) = (2.0, 299.8);
pub const FAR_STATIC_END_RANGE: (f32, f32) = (2.1, 299.9);
pub const VERY_FAR_STATIC_END_RANGE: (f32, f32) = (2.2, 300.0);
pub const STATIC_MIN_SIZE_RANGE: (f32, f32) = (0.0, 9999.0);
pub const FOG_ABOVE_START_RANGE: (f32, f32) = (0.0, 299.9);
pub const FOG_ABOVE_END_RANGE: (f32, f32) = (0.1, 300.0);
pub const FOG_BELOW_START_RANGE: (f32, f32) = (-99.9, 299.9);
pub const FOG_BELOW_END_RANGE: (f32, f32) = (0.1, 300.0);
pub const FOG_INTERIOR_START_RANGE: (f32, f32) = (-0.9, 299.9);
pub const FOG_INTERIOR_END_RANGE: (f32, f32) = (0.1, 300.0);
// Same span as the per-weather wind factors it stands in for.
pub const GRASS_INTERIOR_WIND_RANGE: (f32, f32) = (0.0, 1.0);
/// `distant_land.grass.distance`, in view ranges of the game (its Render Distance, at most 7168 units).
pub const GRASS_DISTANCE_RANGE: (f32, f32) = (1.0, 4.0);
/// `distant_land.shadows.actor_distance`, in game units: 8192 is one cell.
pub const SHADOW_ACTOR_DISTANCE_RANGE: (f32, f32) = (0.0, 8192.0);
/// `distant_land.water.volume_reflection_cells`, in cells.
pub const VOLUME_REFLECTION_CELLS_RANGE: (f32, f32) = (0.0, 64.0);
// Multiples of a light's radius; below 1 a light would reach zero inside its own radius.
pub const PER_PIXEL_LIGHT_FADE_RADIUS_RANGE: (f32, f32) = (1.0, 5.0);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    pub graphics: GraphicsSettings,
    pub render: RenderSettings,
    pub runtime: RuntimeSettings,
    pub distant_land: DistantLandSettings,
    pub views: ViewsSettings,
    pub shaders: ShaderSettings,
    pub input: InputSettings,
    pub gui: GuiSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            graphics: GraphicsSettings::default(),
            render: RenderSettings::default(),
            runtime: RuntimeSettings::default(),
            distant_land: DistantLandSettings::default(),
            views: ViewsSettings::default(),
            shaders: ShaderSettings::default(),
            input: InputSettings::default(),
            gui: GuiSettings::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntiAliasing {
    #[default]
    None,
    X2,
    X4,
    X8,
}

impl AntiAliasing {
    pub fn runtime_value(self) -> u8 {
        match self {
            Self::None => 0,
            Self::X2 => 2,
            Self::X4 => 4,
            Self::X8 => 8,
        }
    }

    pub fn from_runtime(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::None,
            2 => Self::X2,
            4 => Self::X4,
            8 => Self::X8,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZBufferFormat {
    #[default]
    D24s8,
    D24x8,
    D32,
    D16,
    D16l,
    D32fl,
    Intz,
    Rawz,
    Df16,
    Df24,
}

impl ZBufferFormat {
    pub fn runtime_value(self) -> u8 {
        match self {
            Self::D24s8 => 75,
            Self::D24x8 => 77,
            Self::D32 => 71,
            Self::D16 => 80,
            Self::D16l => 70,
            Self::D32fl => 82,
            Self::Intz => 1,
            Self::Rawz => 2,
            Self::Df16 => 3,
            Self::Df24 => 4,
        }
    }

    pub fn from_runtime(value: u8) -> Option<Self> {
        Some(match value {
            75 => Self::D24s8,
            77 => Self::D24x8,
            71 => Self::D32,
            80 => Self::D16,
            70 => Self::D16l,
            82 => Self::D32fl,
            1 => Self::Intz,
            2 => Self::Rawz,
            3 => Self::Df16,
            4 => Self::Df24,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VSync {
    #[default]
    Immediate,
    One,
    Two,
    Three,
    Four,
}

impl VSync {
    /// Whether a frame waits for the refresh of the screen: every interval but `immediate`.
    /// The wgpu renderer has no interval of 2 or more: each of them is a wait for the next
    /// refresh.
    pub fn waits_for_screen(self) -> bool {
        self != Self::Immediate
    }

    pub fn runtime_value(self) -> u8 {
        match self {
            Self::Immediate => 255,
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 4,
            Self::Four => 8,
        }
    }

    pub fn from_runtime(value: u8) -> Option<Self> {
        Some(match value {
            255 => Self::Immediate,
            1 => Self::One,
            2 => Self::Two,
            4 => Self::Three,
            8 => Self::Four,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anisotropy {
    Off,
    X2,
    X4,
    X8,
    #[default]
    X16,
}

impl Anisotropy {
    pub fn runtime_value(self) -> u8 {
        match self {
            Self::Off => 1,
            Self::X2 => 2,
            Self::X4 => 4,
            Self::X8 => 8,
            Self::X16 => 16,
        }
    }

    pub fn from_runtime(value: u8) -> Option<Self> {
        Some(match value {
            1 => Self::Off,
            2 => Self::X2,
            4 => Self::X4,
            8 => Self::X8,
            16 => Self::X16,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FogMode {
    DepthPixel,
    DepthVertex,
    #[default]
    RangeVertex,
}

impl FogMode {
    pub fn runtime_value(self) -> u8 {
        self as u8
    }

    pub fn from_runtime(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::DepthPixel,
            1 => Self::DepthVertex,
            2 => Self::RangeVertex,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotFormat {
    Bmp,
    Jpeg,
    Dds,
    #[default]
    Png,
    Tga,
}

impl ScreenshotFormat {
    pub fn runtime_value(self) -> u8 {
        self as u8
    }

    pub fn from_runtime(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Bmp,
            1 => Self::Jpeg,
            2 => Self::Dds,
            3 => Self::Png,
            4 => Self::Tga,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotSuffix {
    #[default]
    Timestamp,
    Ordinal,
    CharacterOrdinal,
    CharacterGameTimeOrdinal,
}

impl ScreenshotSuffix {
    pub fn runtime_value(self) -> u8 {
        self as u8
    }

    pub fn from_runtime(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Timestamp,
            1 => Self::Ordinal,
            2 => Self::CharacterOrdinal,
            3 => Self::CharacterGameTimeOrdinal,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    Left,
    #[default]
    Center,
    Right,
}

impl Alignment {
    pub fn runtime_value(self) -> i32 {
        self as i32
    }

    pub fn from_runtime(value: i32) -> Option<Self> {
        Some(match value {
            0 => Self::Left,
            1 => Self::Center,
            2 => Self::Right,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerPixelMode {
    #[default]
    Always,
    InteriorsOnly,
}

impl PerPixelMode {
    pub fn runtime_value(self) -> u32 {
        self as u32
    }

    pub fn from_runtime(value: u32) -> Option<Self> {
        Some(match value {
            0 => Self::Always,
            1 => Self::InteriorsOnly,
            _ => return None,
        })
    }
}

/// The wgpu renderer: the light of the PBR path (`render.pbr_materials`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PbrLights {
    /// Each light with the strength and the falloff of the game.
    #[default]
    Game,
    /// Lights and the sun 2.4 times as strong, and a falloff with the square of the distance.
    Bright,
}

/// The wgpu renderer: which merged distant statics stay on the GPU.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaticsResidency {
    /// They stay until their bytes pass the high mark (`statics_resident_mb`); then the ones
    /// wanted least recently go.
    #[default]
    Auto,
    /// They go when the camera is farther than the draw distance and two cells.
    Near,
    /// All of a world space go to the GPU when they fit under the high mark; else `Auto`.
    All,
}

/// How the wgpu renderer reads the sky's bilinear maps (`graphics.sky_map_filter`, W632).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkyMapFilter {
    /// Level 0 with a bilinear filter, as the engine reads them.
    Engine,
    /// The mean of the texels under each pixel, from a level that is still sharper than the pixel: the
    /// default, by the owner's choice (W632).
    #[default]
    Area,
}

/// The wgpu renderer: the size of the reflection in the water
/// (`distant_land.water.reflection_resolution`, W299). A change acts at the next start of the game.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReflectionResolution {
    /// 1024 x 1024 pixels, the size of the Direct3D 9 path.
    #[default]
    Full,
    /// 512 x 512 pixels.
    Half,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphicsSettings {
    pub anti_aliasing: AntiAliasing,
    pub z_buffer_format: ZBufferFormat,
    pub vsync: VSync,
    pub refresh_rate: u8,
    pub borderless: bool,
    pub anisotropy: Anisotropy,
    /// How the wgpu renderer reads the sky's bilinear maps: the moons, the glare (W632).
    pub sky_map_filter: SkyMapFilter,
    pub transparency_antialiasing: bool,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            anti_aliasing: AntiAliasing::None,
            z_buffer_format: ZBufferFormat::D24s8,
            vsync: VSync::Immediate,
            refresh_rate: 0,
            borderless: true,
            anisotropy: Anisotropy::X8,
            sky_map_filter: SkyMapFilter::Area,
            transparency_antialiasing: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderSettings {
    pub fov: f32,
    pub fog_mode: FogMode,
    pub enable_shaders: bool,
    pub indexed_skinning: bool,
    pub camera_relative: bool,
    pub hdr_reaction_time: f32,
    pub fps_counter: bool,
    pub messages: bool,
    pub message_timeout_ms: i32,
    pub screenshot_format: ScreenshotFormat,
    pub screenshot_directory: String,
    pub screenshot_name: String,
    pub screenshot_suffix: ScreenshotSuffix,
    pub ui_scale: f32,
    pub window_align_x: Alignment,
    pub window_align_y: Alignment,
    /// The order of the wgpu renderer's draws that the engine does not sort. Read by
    /// numidium.exe when it starts.
    pub table_order: TableOrder,
    /// The tone curve of the wgpu renderer's draws lit for each pixel. Read by numidium.exe
    /// when it starts.
    pub tone_curve: ToneCurve,
    /// The GPU time in milliseconds of each frame's made mip levels (W770, the owner's
    /// D1183): 0.1 to 4.0, or 0 for the fixed budget of blocks in each frame. Read by
    /// numidium.exe when it starts.
    pub mip_budget_ms: f32,
    /// The wgpu renderer lights a texture that has PBR maps with them (W755, the owner's D1123).
    /// Read at the start of the game, by d3d8.dll for the plugin and by numidium.exe.
    pub pbr_materials: bool,
    /// What the green of the spec maps of the installed PBR texture set holds. Read by
    /// numidium.exe when it starts.
    pub pbr_green: PbrGreen,
}

/// The two layouts of the PBR texture sets. Both have the metal in the red; their files have the
/// same names, so the file of a map does not tell its layout.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PbrGreen {
    /// The sets for wareya's OpenMW-PBR: green the roughness, blue the ambient occlusion.
    #[default]
    Roughness,
    /// The sets for zesterer's shaders: green the smoothness, blue not the ambient occlusion.
    Smoothness,
}

/// The tone curve of the wgpu renderer (W765, the owner's D1134). "mge": the curve that a colour
/// lit for each pixel goes through before the frame cuts it at 1. The other values are global
/// modes (W766): the scene keeps its light above 1, and one tone step at the end of the frame,
/// before the post chain, takes the curve. The key names the curve, not the step that applies it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToneCurve {
    /// The curve of MGE XE: 0 stays 0, 1 becomes 0.84, and 2.2 and more become 1.
    #[default]
    Mge,
    /// Khronos PBR Neutral, on the linear values of the colour.
    KhronosPbrNeutral,
    /// No curve: the colour cut at 0 and 1.
    None,
    /// AgX (W766 commit 8): Blender's AgX with Rec. 2020 primaries, in the form of three.js and
    /// Filament, on the linear values of the colour.
    Agx,
}

impl ToneCurve {
    pub fn runtime_value(self) -> u32 {
        self as u32
    }

    pub fn from_runtime(value: u32) -> Option<Self> {
        Some(match value {
            0 => Self::Mge,
            1 => Self::KhronosPbrNeutral,
            2 => Self::None,
            3 => Self::Agx,
            _ => return None,
        })
    }

    /// The curve acts on the whole picture at the end of the frame. The renderer takes the kind of
    /// its curve, at the end or not, for the whole session.
    pub fn at_end(self) -> bool {
        self != Self::Mge
    }
}

/// The order of the draws of the wgpu renderer that the engine does not sort (W563, the
/// owner's D528 and D584). Both values are the engine's order.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TableOrder {
    /// The draws whose order cannot show go together in groups, so that fewer calls draw them.
    #[default]
    Grouped,
    /// Each draw at its place in the engine's order, with no group.
    Engine,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            fov: 75.0,
            fog_mode: FogMode::RangeVertex,
            // On in a new file, with the chain of `ShaderSettings::default` (2026-10-18).
            enable_shaders: true,
            indexed_skinning: false,
            camera_relative: true,
            hdr_reaction_time: 2.0,
            fps_counter: false,
            messages: true,
            message_timeout_ms: 2_000,
            screenshot_format: ScreenshotFormat::Png,
            screenshot_directory: String::new(),
            screenshot_name: "Morrowind".into(),
            screenshot_suffix: ScreenshotSuffix::Timestamp,
            ui_scale: 1.0,
            window_align_x: Alignment::Center,
            window_align_y: Alignment::Center,
            table_order: TableOrder::Grouped,
            tone_curve: ToneCurve::Mge,
            mip_budget_ms: 0.5,
            pbr_materials: false,
            pbr_green: PbrGreen::Roughness,
        }
    }
}

/// The graphics API that the wgpu renderer of the helper draws with.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RendererBackend {
    /// The first choice of wgpu for the machine.
    #[default]
    Auto,
    Vulkan,
    Dx12,
}

impl RendererBackend {
    /// The value of the `--backend` argument of the helper, or `None` for the first choice.
    pub fn argument(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::Vulkan => Some("vulkan"),
            Self::Dx12 => Some("dx12"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeSettings {
    pub disabled: bool,
    pub mwse_disabled: bool,
    pub renderer_backend: RendererBackend,
    /// The room of the texture arrays of the wgpu renderer: 0 automatic (the adapter's room,
    /// at most 16320), or the most slots, 256 to 1048576 (at most the adapter's room). Read
    /// by numidium.exe when it starts.
    pub renderer_texture_slots: u32,
    /// The frames of the wgpu renderer that may wait for the GPU, 1 to 3: the least lag of
    /// the mouse with 1, more frames with 2. Read by numidium.exe when it starts.
    pub renderer_frame_latency: u32,
    pub skip_intro: bool,
    pub menu_caching: bool,
    pub custom_camera: bool,
    pub camera_x: f32,
    pub camera_y: f32,
    pub camera_z: f32,
    pub crosshair_autohide: bool,
}

impl Default for RuntimeSettings {
    fn default() -> Self {
        Self {
            disabled: false,
            mwse_disabled: false,
            renderer_backend: RendererBackend::Auto,
            renderer_texture_slots: 0,
            renderer_frame_latency: 2,
            skip_intro: true,
            menu_caching: false,
            custom_camera: false,
            camera_x: 0.0,
            camera_y: -160.0,
            camera_z: 0.0,
            crosshair_autohide: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DistantLandSettings {
    pub enabled: bool,
    pub automatic_rebuild: bool,
    /// The wgpu renderer: in a game load (MWSE's native event 3) the loading screen stays
    /// until the distant statics around the player are there, or 5 s. A move in play does not
    /// wait.
    pub wait_on_load: bool,
    pub native_depth_capture: bool,
    pub native_ppl_packets: bool,
    pub expanded_light_limit: bool,
    pub statics: bool,
    pub water_without_land: bool,
    pub render_grass: bool,
    pub draw_distance: f32,
    pub near_static_end: f32,
    pub far_static_end: f32,
    pub very_far_static_end: f32,
    pub far_static_min_size: f32,
    pub very_far_static_min_size: f32,
    /// The wgpu renderer: the most megabytes of merged distant statics on the GPU when the
    /// GPU does not give its memory budget. 0: no limit.
    pub statics_fallback_cap_mb: u32,
    /// The wgpu renderer: which merged distant statics stay on the GPU.
    pub statics_residency: StaticsResidency,
    /// The wgpu renderer: the high mark of the merged distant statics on the GPU, in
    /// megabytes. 0: half of the room that the memory budget of the GPU leaves.
    pub statics_resident_mb: u32,
    pub water: WaterSettings,
    pub fog: FogSettings,
    pub grass: GrassSettings,
    pub shadows: ShadowSettings,
    pub per_pixel_lighting: bool,
    pub per_pixel_mode: PerPixelMode,
    pub per_pixel_light_fade: bool,
    pub per_pixel_light_fade_radius: f32,
    /// The light for each pixel takes the lights of the game as MGE XE on Direct3D 9 decodes
    /// them (one falloff number of each light dropped, some lights grey): the look before the
    /// wgpu renderer. Off: each light with its own colour and its whole falloff.
    pub per_pixel_original_lights: bool,
    /// The light of the PBR path of the wgpu renderer. It acts only with
    /// `render.pbr_materials`.
    pub pbr_lights: PbrLights,
    /// The wgpu renderer lights each pixel of a particle (true, as MGE XE on Direct3D 9).
    /// False (the default) lights a particle as the original engine does: at its four corners,
    /// with the light kept between 0 and 1 and no tone curve. It acts only with
    /// `per_pixel_lighting`.
    pub per_pixel_particles: bool,
    /// The wgpu renderer: a pixel takes its lights from the clusters of the view, with the
    /// mask of the lights of its draw. The same picture as without them; the cost moves
    /// from the GPU to the CPU of the renderer.
    pub clustered_lights: bool,
    /// The wgpu renderer blends 4 land textures for each pixel, with the weights of the
    /// prototype grass_expirements (W811, the owner's D1316), in the distant land. Off: the
    /// engine's base texture and one decal. Off by default until the owner accepts the look.
    /// Read by numidium.exe when it starts.
    pub land_blend: bool,
    pub horizon: HorizonSettings,
    pub weather: WeatherSet,
}

impl Default for DistantLandSettings {
    fn default() -> Self {
        Self {
            // The settings of the tests of the wgpu renderer for a new file (the owner,
            // 2026-10-18); a file that has a key keeps its value.
            enabled: true,
            automatic_rebuild: true,
            wait_on_load: true,
            native_depth_capture: true,
            native_ppl_packets: true,
            expanded_light_limit: true,
            statics: true,
            water_without_land: true,
            render_grass: true,
            draw_distance: 7.0,
            near_static_end: 4.0,
            far_static_end: 4.69,
            very_far_static_end: 6.86,
            far_static_min_size: 600.0,
            very_far_static_min_size: 800.0,
            statics_fallback_cap_mb: 1024,
            statics_residency: StaticsResidency::Auto,
            statics_resident_mb: 0,
            water: WaterSettings::default(),
            fog: FogSettings::default(),
            grass: GrassSettings::default(),
            shadows: ShadowSettings::default(),
            per_pixel_lighting: true,
            per_pixel_mode: PerPixelMode::Always,
            per_pixel_light_fade: false,
            per_pixel_light_fade_radius: 1.75,
            per_pixel_original_lights: false,
            pbr_lights: PbrLights::Game,
            per_pixel_particles: false,
            clustered_lights: false,
            land_blend: false,
            horizon: HorizonSettings::default(),
            weather: WeatherSet::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WaterSettings {
    pub reflect_land: bool,
    pub reflect_near_statics: bool,
    pub reflect_interiors: bool,
    pub reflect_sky: bool,
    pub dynamic_ripples: bool,
    pub blur_reflections: bool,
    /// With `blur_reflections`, in the wgpu renderer: a reflection is sharp where the thing
    /// meets the water, and its blur grows with the distance of the thing from the water.
    /// Off gives the even blur of the Direct3D 9 path.
    pub blur_contact_hardening: bool,
    pub reflection_resolution: ReflectionResolution,
    pub wave_height: u8,
    pub caustics_intensity: u8,
    /// How far from the eye, in cells, distant water volumes reflect what is on screen.
    pub volume_reflection_cells: f32,
    /// The shadows of the shadow map fall on water volumes.
    pub volume_shadows: bool,
    /// The point lights of the game show on water volumes.
    pub volume_point_lights: bool,
    /// Caustics on what is under the surface of a water volume.
    pub volume_caustics: bool,
}

impl Default for WaterSettings {
    fn default() -> Self {
        Self {
            reflect_land: true,
            reflect_near_statics: true,
            reflect_interiors: true,
            reflect_sky: true,
            dynamic_ripples: false,
            blur_reflections: false,
            blur_contact_hardening: true,
            reflection_resolution: ReflectionResolution::Full,
            wave_height: 50,
            caustics_intensity: 50,
            volume_reflection_cells: 8.0,
            volume_shadows: true,
            volume_point_lights: true,
            volume_caustics: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FogSettings {
    pub exponential: bool,
    pub atmosphere_scattering: bool,
    pub above_water_start: f32,
    pub above_water_end: f32,
    pub below_water_start: f32,
    pub below_water_end: f32,
    pub interior_start: f32,
    pub interior_end: f32,
}

impl Default for FogSettings {
    fn default() -> Self {
        Self {
            exponential: true,
            atmosphere_scattering: true,
            above_water_start: 2.0,
            above_water_end: 5.0,
            below_water_start: -0.5,
            below_water_end: 0.3,
            interior_start: 0.0,
            interior_end: 2.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GrassSettings {
    /// Constant wind applied to grass in interiors, which have no weather to drive the
    /// per-weather wind factors. In the same units as the exterior wind vector those factors
    /// scale, so `0.0` leaves interior grass with only the shader's faint idle shimmer.
    pub interior_wind: f32,
    /// How far the grass goes, in view ranges of the game: 1 ends it with the near cells. Past
    /// them it thins out with the distance.
    pub distance: f32,
}

impl Default for GrassSettings {
    fn default() -> Self {
        Self {
            interior_wind: 0.075,
            distance: 3.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShadowSettings {
    pub enabled: bool,
    pub map_resolution: u32,
    /// The characters and the loose objects cast sun shadows.
    pub cast_characters: bool,
    /// The other objects of the game and the distant statics cast sun shadows.
    pub cast_objects: bool,
    /// The distant terrain casts sun shadows. Its meshes cover the loaded cells too; the
    /// game's own land shapes do not cast.
    pub cast_terrain: bool,
    /// How far from the camera the characters and the loose objects cast sun shadows, in game
    /// units, and keep their animation out of the view when their shadow can be in it.
    pub actor_distance: f32,
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            map_resolution: 2048,
            cast_characters: true,
            cast_objects: true,
            cast_terrain: true,
            actor_distance: 4000.0,
        }
    }
}

/// `distant_land.horizon`: the settings of the horizon cull of mgeHost64's IPC host mode. They
/// feed nothing since that mode went (simplification audit C1, 2026-12-21; the wgpu renderer has
/// no horizon cull). They stay so that a settings file and the FFI of d3d8 that name them still
/// work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HorizonSettings {
    pub culling: bool,
    pub height_bias: f32,
    pub object_bias: f32,
    pub near_exclude: f32,
    pub ring_step: f32,
    pub max_range: f32,
    pub azimuth_bins: u32,
    pub sample_spacing: f32,
    pub adaptive_gate: bool,
    pub rebuild_eye_threshold: f32,
    pub hierarchical_march: bool,
}

impl Default for HorizonSettings {
    fn default() -> Self {
        Self {
            culling: true,
            height_bias: 512.0,
            object_bias: 256.0,
            near_exclude: 2048.0,
            ring_step: 4096.0,
            max_range: 49152.0,
            azimuth_bins: 512,
            sample_spacing: 512.0,
            adaptive_gate: true,
            rebuild_eye_threshold: 16.0,
            hierarchical_march: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherSettings {
    pub wind: f32,
    pub fog_ratio: f32,
    pub fog_offset: f32,
}

impl Default for WeatherSettings {
    fn default() -> Self {
        Self {
            wind: 0.0,
            fog_ratio: 1.0,
            fog_offset: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherSet {
    pub clear: WeatherSettings,
    pub cloudy: WeatherSettings,
    pub foggy: WeatherSettings,
    pub overcast: WeatherSettings,
    pub rain: WeatherSettings,
    pub thunderstorm: WeatherSettings,
    pub ashstorm: WeatherSettings,
    pub blight: WeatherSettings,
    pub snow: WeatherSettings,
    pub blizzard: WeatherSettings,
}

impl Default for WeatherSet {
    fn default() -> Self {
        let values = [
            (0.1, 1.0, 0.0),
            (0.2, 0.9, 0.0),
            (0.0, 0.2, 30.0),
            (0.2, 0.7, 0.0),
            (0.3, 0.5, 10.0),
            (0.5, 0.5, 20.0),
            (0.8, 0.25, 45.0),
            (0.9, 0.25, 50.0),
            (0.0, 0.5, 40.0),
            (0.9, 0.16, 100.0),
        ]
        .map(|(wind, fog_ratio, fog_offset)| WeatherSettings {
            wind,
            fog_ratio,
            fog_offset,
        });
        Self {
            clear: values[0],
            cloudy: values[1],
            foggy: values[2],
            overcast: values[3],
            rain: values[4],
            thunderstorm: values[5],
            ashstorm: values[6],
            blight: values[7],
            snow: values[8],
            blizzard: values[9],
        }
    }
}

impl WeatherSet {
    pub fn as_array(&self) -> [&WeatherSettings; 10] {
        [
            &self.clear,
            &self.cloudy,
            &self.foggy,
            &self.overcast,
            &self.rain,
            &self.thunderstorm,
            &self.ashstorm,
            &self.blight,
            &self.snow,
            &self.blizzard,
        ]
    }

    pub fn as_mut_array(&mut self) -> [&mut WeatherSettings; 10] {
        [
            &mut self.clear,
            &mut self.cloudy,
            &mut self.foggy,
            &mut self.overcast,
            &mut self.rain,
            &mut self.thunderstorm,
            &mut self.ashstorm,
            &mut self.blight,
            &mut self.snow,
            &mut self.blizzard,
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShaderSettings {
    pub chain: Vec<String>,
}

impl Default for ShaderSettings {
    /// A new file starts with SSAO S_A, Sunshafts and Bloom S_A (the owner's D863 and Q73);
    /// Depth of Field S_A is off. A file with a chain keeps it; a file without the chain key
    /// gets this default. The shaders are in the archive of MGE XE.
    fn default() -> Self {
        Self {
            chain: ["SSAO S_A", "Sunshafts", "Bloom S_A"].map(String::from).to_vec(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MacroKind {
    #[default]
    Unused,
    Console1,
    Console2,
    Hammer1,
    Hammer2,
    Unhammer,
    AlternateHammer1,
    AlternateHammer2,
    AlternateUnhammer,
    Press1,
    Press2,
    Unpress,
    BeginTimer,
    EndTimer,
    Graphics,
}

impl MacroKind {
    pub fn legacy_name(self) -> &'static str {
        match self {
            Self::Unused => "Unused",
            Self::Console1 => "Console1",
            Self::Console2 => "Console2",
            Self::Hammer1 => "Hammer1",
            Self::Hammer2 => "Hammer2",
            Self::Unhammer => "Unhammer",
            Self::AlternateHammer1 => "AHammer1",
            Self::AlternateHammer2 => "AHammer2",
            Self::AlternateUnhammer => "AUnhammer",
            Self::Press1 => "Press1",
            Self::Press2 => "Press2",
            Self::Unpress => "Unpress",
            Self::BeginTimer => "BeginTimer",
            Self::EndTimer => "EndTimer",
            Self::Graphics => "Graphics",
        }
    }

    pub fn is_console(self) -> bool {
        matches!(self, Self::Console1 | Self::Console2)
    }

    pub fn is_press(self) -> bool {
        matches!(
            self,
            Self::Hammer1
                | Self::Hammer2
                | Self::Unhammer
                | Self::AlternateHammer1
                | Self::AlternateHammer2
                | Self::AlternateUnhammer
                | Self::Press1
                | Self::Press2
                | Self::Unpress
        )
    }

    pub fn is_timer(self) -> bool {
        matches!(self, Self::BeginTimer | Self::EndTimer)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyEvent {
    pub code: u16,
    pub down: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroSettings {
    pub index: u16,
    #[serde(rename = "type")]
    pub kind: MacroKind,
    pub key_events: Vec<KeyEvent>,
    pub description: String,
    pub keys: Vec<u16>,
    pub timer_id: u8,
    pub function: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerSettings {
    pub index: u8,
    pub active: bool,
    pub interval_ms: u32,
    pub keys: Vec<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputSettings {
    pub macros: Vec<MacroSettings>,
    pub triggers: Vec<TriggerSettings>,
    pub remap: BTreeMap<u16, u8>,
}

fn decimal_len(value: u32) -> usize {
    if value == 0 { 1 } else { value.ilog10() as usize + 1 }
}

fn bool_len(value: bool) -> usize {
    if value { "True" } else { "False" }.len()
}

impl InputSettings {
    pub fn render_macros(&self) -> Vec<String> {
        self.macros
            .iter()
            .filter(|item| item.kind != MacroKind::Unused)
            .map(|item| {
                let mut line = format!("M{}={}", item.index, item.kind.legacy_name());
                match item.kind {
                    MacroKind::Console1 | MacroKind::Console2 => {
                        for event in &item.key_events {
                            line.push_str(&format!(",{},{}", event.code, if event.down { "True" } else { "False" }));
                        }
                    }
                    MacroKind::Hammer1
                    | MacroKind::Hammer2
                    | MacroKind::Unhammer
                    | MacroKind::AlternateHammer1
                    | MacroKind::AlternateHammer2
                    | MacroKind::AlternateUnhammer
                    | MacroKind::Press1
                    | MacroKind::Press2
                    | MacroKind::Unpress => {
                        for key in &item.keys {
                            line.push_str(&format!(",{key}"));
                        }
                    }
                    MacroKind::BeginTimer | MacroKind::EndTimer => {
                        line.push_str(&format!(",{}", item.timer_id));
                    }
                    MacroKind::Graphics => line.push_str(&format!(",{}", item.function)),
                    MacroKind::Unused => {}
                }
                line
            })
            .collect()
    }

    pub fn render_triggers(&self) -> Vec<String> {
        self.triggers
            .iter()
            .filter(|item| !item.keys.is_empty())
            .map(|item| {
                let keys = item.keys.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
                format!(
                    "T{}={},{}{}{}",
                    item.index,
                    if item.active { "True" } else { "False" },
                    item.interval_ms,
                    if keys.is_empty() { "" } else { "," },
                    keys
                )
            })
            .collect()
    }

    pub fn render_remap(&self) -> Vec<String> {
        self.remap
            .iter()
            .filter(|(_, target)| **target != 0)
            .map(|(source, target)| format!("R{source}={target}"))
            .collect()
    }

    pub(crate) fn rendered_macro_line_lengths(&self) -> impl Iterator<Item = usize> + '_ {
        self.macros.iter().filter(|item| item.kind != MacroKind::Unused).map(|item| {
            let mut len = 2 + decimal_len(item.index.into()) + item.kind.legacy_name().len();
            match item.kind {
                MacroKind::Console1 | MacroKind::Console2 => {
                    len += item
                        .key_events
                        .iter()
                        .map(|event| 2 + decimal_len(event.code.into()) + bool_len(event.down))
                        .sum::<usize>();
                }
                MacroKind::Hammer1
                | MacroKind::Hammer2
                | MacroKind::Unhammer
                | MacroKind::AlternateHammer1
                | MacroKind::AlternateHammer2
                | MacroKind::AlternateUnhammer
                | MacroKind::Press1
                | MacroKind::Press2
                | MacroKind::Unpress => {
                    len += item.keys.iter().map(|key| 1 + decimal_len((*key).into())).sum::<usize>();
                }
                MacroKind::BeginTimer | MacroKind::EndTimer => {
                    len += 1 + decimal_len(item.timer_id.into());
                }
                MacroKind::Graphics => {
                    len += 1 + decimal_len(item.function.into());
                }
                MacroKind::Unused => {}
            }
            len
        })
    }

    pub(crate) fn rendered_trigger_line_lengths(&self) -> impl Iterator<Item = usize> + '_ {
        self.triggers.iter().filter(|item| !item.keys.is_empty()).map(|item| {
            3 + decimal_len(item.index.into())
                + bool_len(item.active)
                + decimal_len(item.interval_ms)
                + item.keys.iter().map(|key| 1 + decimal_len((*key).into())).sum::<usize>()
        })
    }

    pub(crate) fn rendered_remap_line_lengths(&self) -> impl Iterator<Item = usize> + '_ {
        self.remap
            .iter()
            .filter(|(_, target)| **target != 0)
            .map(|(source, target)| 2 + decimal_len((*source).into()) + decimal_len((*target).into()))
    }
}

/// The wgpu renderer: the views that a mod draws itself (a mirror, a second camera).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewsSettings {
    /// How many views of a frame may get the parts of MGE XE that a mod asks for with
    /// `mge.camera.setViewOptions`: 0 refuses every request.
    pub full_tier_max: u8,
}

impl Default for ViewsSettings {
    fn default() -> Self {
        Self { full_tier_max: 1 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuiSettings {
    pub language: String,
    pub match_fov_to_aspect_ratio: bool,
    pub auto_distances: bool,
    pub auto_distance_mode: u8,
    pub exponential_distance_multiplier: f32,
    /// MGEXEgui saves the changes when its window closes and asks nothing (D1209).
    pub save_on_exit: bool,
}

impl Default for GuiSettings {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            match_fov_to_aspect_ratio: true,
            auto_distances: true,
            auto_distance_mode: 0,
            exponential_distance_multiplier: 4.0,
            save_on_exit: false,
        }
    }
}
