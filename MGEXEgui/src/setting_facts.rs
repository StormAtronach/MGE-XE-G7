//! The facts of each setting: which renderer reads it, where the player sets it (its place,
//! D1195 to D1197) and, for a setting with a control in a tab, that control.
//!
//! Each key of mge-config's default.toml has exactly one row (a test checks it), so a new key
//! cannot merge without a place. A row with `*` in its key covers one name in that part of
//! the path, for example each weather.
//!
//! A row is `Direct3D9` only when no part of a wgpu session reads the setting:
//! Morrowind.exe, d3d8.dll (its wgpu start and its input side), MWSE and its
//! Lua mods, akulakhan.dll, numidium.exe and the distant land generator. Each
//! Morrowind.ini key is `Both`, because the game reads it. A setting whose
//! reader is not clear stays `Both`. The comment of a row names the reader on
//! the wgpu path (files of render-link unless marked).
//!
//! No setting of the tabs is read by the generator alone (it reads only the
//! `[generation]` table), so every option acts at the next start of the game.

use eframe::egui::Ui;
use rust_i18n::t;

use crate::style;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Renderer {
    /// Read in a wgpu session and on the Direct3D 9 path, or by the game.
    Both,
    /// Read only in a wgpu session.
    Wgpu,
    /// No part of a wgpu session reads it.
    Direct3D9,
}

/// Where the player sets a setting (the owner's D1195).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Place {
    /// MGEXEgui only: the game reads it at its next start.
    Gui,
    /// MGEXEgui and the in-game menu: it acts at once, and both save it.
    GuiAndGameMenu,
    /// Only in mgeXE.toml: the default fits almost every player (D1196).
    TomlOnly,
    /// No place: only the Direct3D 9 renderer read it. Its control is hidden (Q4).
    Direct3D9Only,
}

#[derive(Clone, Copy, Debug)]
pub struct Fact {
    /// The mgeXE.toml path, or `Morrowind.ini [Section] Key`.
    pub key: &'static str,
    /// The tab's file below `src/ui/`, or empty for a setting with no control in a tab.
    /// The tests tie each row with a file to its control.
    #[cfg_attr(not(test), allow(dead_code))]
    pub file: &'static str,
    /// The field that the control edits (its last name in the code).
    #[cfg_attr(not(test), allow(dead_code))]
    pub field: &'static str,
    pub renderer: Renderer,
    pub place: Place,
}

const fn fact(key: &'static str, file: &'static str, field: &'static str, renderer: Renderer, place: Place) -> Fact {
    Fact {
        key,
        file,
        field,
        renderer,
        place,
    }
}

/// A setting with no control in a tab.
const fn setting(key: &'static str, renderer: Renderer, place: Place) -> Fact {
    fact(key, NO_CONTROL, "", renderer, place)
}

use Place::{Direct3D9Only, Gui, GuiAndGameMenu, TomlOnly};
use Renderer::{Both, Direct3D9, Wgpu};

const NO_CONTROL: &str = "";

const GRAPHICS: &str = "graphics.rs";
const DISTANT: &str = "distant/page.rs";
const LIGHTING: &str = "distant/lighting.rs";
const WEATHER: &str = "distant/weather.rs";
const INPUT: &str = "input/page.rs";

pub const FACTS: &[Fact] = &[
    // Graphics tab.
    // The resolution dialog: Morrowind.exe, through MWSE's [Application] read.
    fact(
        "Morrowind.ini [Application] Screen Width, Screen Height, Refresh Rate",
        GRAPHICS,
        "resolution_editor",
        Both,
        Gui,
    ),
    fact("Morrowind.ini [Application] Screen Width", GRAPHICS, "width", Both, Gui),
    fact("Morrowind.ini [Application] Screen Height", GRAPHICS, "height", Both, Gui),
    // mgeHost64 renderer.rs:2106 (samples).
    fact("graphics.anti_aliasing", GRAPHICS, "anti_aliasing", Both, Gui),
    // mgeHost64 renderer/statics.rs:2077; d3d8 inidata.h:58.
    fact(
        "graphics.transparency_antialiasing",
        GRAPHICS,
        "transparency_antialiasing",
        Both,
        Gui,
    ),
    // mgeHost64 renderer.rs:2223 (read when numidium.exe starts).
    fact(
        "runtime.renderer_frame_latency",
        GRAPHICS,
        "renderer_frame_latency",
        Wgpu,
        Gui,
    ),
    // mgeHost64 renderer.rs:2101 (anisotropy).
    fact("graphics.anisotropy", GRAPHICS, "anisotropy", Both, Gui),
    // mgeHost64 renderer.rs:2113 (vsync).
    fact("graphics.vsync", GRAPHICS, "vsync", Both, Gui),
    fact("Morrowind.ini [Application] Fullscreen", GRAPHICS, "windowed", Both, Gui),
    // d3d8 mwinitpatch.cpp:18-24 (setupBorderlessWindow, from patchWgpu).
    fact("graphics.borderless", GRAPHICS, "borderless", Both, Gui),
    // d3d8 mwinitpatch.cpp:19-20, with a borderless window.
    fact("render.window_align_x", GRAPHICS, "window_align_x", Both, Gui),
    fact("render.window_align_y", GRAPHICS, "window_align_y", Both, Gui),
    // Morrowind.exe, through MWSE's [Application] read (MWSE TES3Game.cpp:76); the plugin's
    // CreateDevice takes it (nirender-plugin src/own_device.rs, the adapter's monitor).
    fact("Morrowind.ini [Application] Adapter", GRAPHICS, "adapter", Both, Gui),
    // mgeHost64 renderer.rs:2119 (USE_HW_SHADER, renderer.rs:6565).
    fact("render.enable_shaders", GRAPHICS, "enable_shaders", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:2120-2121 (the post chain).
    fact("shaders.chain", GRAPHICS, "open_shader_setup", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:3715 (FPS_COUNTER, abi/constants.rs:50-53), only with render.messages.
    fact("render.fps_counter", GRAPHICS, "fps_counter", Both, GuiAndGameMenu),
    // d3d8 mged3d8device.cpp:2266-2267 (Deviceless::present), camerafov.cpp:190-195.
    fact("render.fov", GRAPHICS, "fov", Both, GuiAndGameMenu),
    // Not clear: no part of the game reads it; the GUI derives render.fov from it.
    fact(
        "gui.match_fov_to_aspect_ratio",
        GRAPHICS,
        "match_fov_to_aspect_ratio",
        Both,
        Gui,
    ),
    fact("Morrowind.ini [General] Max FPS", GRAPHICS, "fps_limit", Both, Gui),
    // d3d8 mwinitpatch.cpp:84 (requestUIScale), mged3d8device.cpp:2250-2251.
    fact("render.ui_scale", GRAPHICS, "ui_scale", Both, GuiAndGameMenu),
    // Only the old Direct3D 9 device read it. d3d8 still loads it with its settings
    // (inidata.h), and no other code of d3d8 uses it. The host's own fog_mode is the game's
    // draw state (nirender host/src/material.rs:182), not this setting.
    fact("render.fog_mode", GRAPHICS, "fog_mode", Direct3D9, Direct3D9Only),
    // d3d8 macrofunctions.cpp:38-45, 108-170 (the screenshot path of the wgpu branch).
    fact("render.screenshot_name", GRAPHICS, "screenshot_name", Both, Gui),
    fact("render.screenshot_format", GRAPHICS, "screenshot_format", Both, Gui),
    fact("render.screenshot_suffix", GRAPHICS, "screenshot_suffix", Both, Gui),
    fact("render.screenshot_directory", GRAPHICS, "screenshot_directory", Both, Gui),
    // Distant Land tab.
    // mgeHost64 renderer.rs:2007, statics.rs:2080.
    fact("distant_land.draw_distance", DISTANT, "draw_distance", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:2127-2132 (the water flags, renderer.rs:6570-6574).
    fact("distant_land.water.reflect_sky", DISTANT, "reflect_sky", Both, GuiAndGameMenu),
    fact(
        "distant_land.water.reflect_land",
        DISTANT,
        "reflect_land",
        Both,
        GuiAndGameMenu,
    ),
    fact(
        "distant_land.water.blur_reflections",
        DISTANT,
        "blur_reflections",
        Both,
        GuiAndGameMenu,
    ),
    // mgeHost64 renderer.rs:2128; not in d3d8's inidata.h.
    fact(
        "distant_land.water.blur_contact_hardening",
        DISTANT,
        "blur_contact_hardening",
        Wgpu,
        Gui,
    ),
    // mgeHost64 renderer.rs (DistantLand::start); not in d3d8's inidata.h.
    fact(
        "distant_land.water.reflection_resolution",
        DISTANT,
        "reflection_resolution",
        Wgpu,
        Gui,
    ),
    fact(
        "distant_land.water.reflect_near_statics",
        DISTANT,
        "reflect_near_statics",
        Both,
        GuiAndGameMenu,
    ),
    fact(
        "distant_land.water.reflect_interiors",
        DISTANT,
        "reflect_interiors",
        Both,
        GuiAndGameMenu,
    ),
    // mgeHost64 renderer.rs:2124; d3d8 mged3d8device.cpp:1695-1700.
    fact("distant_land.water.dynamic_ripples", DISTANT, "dynamic_ripples", Both, Gui),
    // mgeHost64 renderer.rs:2125.
    fact("distant_land.water.wave_height", DISTANT, "wave_height", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:2048.
    fact(
        "distant_land.water.caustics_intensity",
        DISTANT,
        "caustics_intensity",
        Both,
        GuiAndGameMenu,
    ),
    // mgeHost64 renderer.rs:2151-2161.
    fact(
        "distant_land.water.volume_reflection_cells",
        DISTANT,
        "volume_reflection_cells",
        Both,
        Gui,
    ),
    fact("distant_land.water.volume_shadows", DISTANT, "volume_shadows", Both, Gui),
    fact(
        "distant_land.water.volume_point_lights",
        DISTANT,
        "volume_point_lights",
        Both,
        Gui,
    ),
    fact("distant_land.water.volume_caustics", DISTANT, "volume_caustics", Both, Gui),
    // mgeHost64 renderer.rs:2099 (USE_SHADOWS) and 2100 (the map size).
    fact("distant_land.shadows.enabled", DISTANT, "enabled", Both, GuiAndGameMenu),
    fact("distant_land.shadows.map_resolution", DISTANT, "map_resolution", Both, Gui),
    // mgeHost64 renderer.rs:2017-2020; d3d8 mged3d8device.cpp:2245-2246, ffeshader.cpp:400-431.
    fact(
        "distant_land.per_pixel_lighting",
        DISTANT,
        "per_pixel_lighting",
        Both,
        GuiAndGameMenu,
    ),
    fact("distant_land.per_pixel_mode", DISTANT, "per_pixel_mode", Both, GuiAndGameMenu),
    fact(
        "distant_land.per_pixel_light_fade",
        DISTANT,
        "per_pixel_light_fade",
        Both,
        Gui,
    ),
    fact(
        "distant_land.per_pixel_light_fade_radius",
        DISTANT,
        "per_pixel_light_fade_radius",
        Both,
        Gui,
    ),
    // Not clear: no part of the game reads them; the GUI derives the distances from them.
    fact("gui.auto_distances", DISTANT, "auto_distances", Both, Gui),
    fact("gui.auto_distance_mode", DISTANT, "auto_distance_mode", Both, Gui),
    // mgeHost64 renderer.rs:2215, statics.rs:2071-2079.
    fact("distant_land.statics", DISTANT, "statics", Both, GuiAndGameMenu),
    fact(
        "distant_land.near_static_end",
        DISTANT,
        "near_static_end",
        Both,
        GuiAndGameMenu,
    ),
    fact("distant_land.far_static_min_size", DISTANT, "far_static_min_size", Both, Gui),
    fact("distant_land.far_static_end", DISTANT, "far_static_end", Both, GuiAndGameMenu),
    fact(
        "distant_land.very_far_static_min_size",
        DISTANT,
        "very_far_static_min_size",
        Both,
        Gui,
    ),
    fact(
        "distant_land.very_far_static_end",
        DISTANT,
        "very_far_static_end",
        Both,
        GuiAndGameMenu,
    ),
    // d3d8 sendEnvironment, mged3d8device.cpp:1349-1362.
    fact(
        "distant_land.fog.above_water_start",
        DISTANT,
        "above_water_start",
        Both,
        GuiAndGameMenu,
    ),
    fact(
        "distant_land.fog.above_water_end",
        DISTANT,
        "above_water_end",
        Both,
        GuiAndGameMenu,
    ),
    fact(
        "distant_land.fog.below_water_start",
        DISTANT,
        "below_water_start",
        Both,
        GuiAndGameMenu,
    ),
    fact(
        "distant_land.fog.below_water_end",
        DISTANT,
        "below_water_end",
        Both,
        GuiAndGameMenu,
    ),
    fact(
        "distant_land.fog.interior_start",
        DISTANT,
        "interior_start",
        Both,
        GuiAndGameMenu,
    ),
    fact("distant_land.fog.interior_end", DISTANT, "interior_end", Both, GuiAndGameMenu),
    // d3d8 mged3d8device.cpp:1316, 1416 (the environment flags).
    fact("distant_land.fog.exponential", DISTANT, "exponential", Both, GuiAndGameMenu),
    fact(
        "distant_land.fog.atmosphere_scattering",
        DISTANT,
        "atmosphere_scattering",
        Both,
        GuiAndGameMenu,
    ),
    // mgeHost64 renderer.rs:2004, config.rs:85.
    fact("distant_land.enabled", DISTANT, "enabled", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:2117 (`water_on`); d3d8 inidata.h:34.
    fact("distant_land.water_without_land", DISTANT, "water_without_land", Both, Gui),
    // mgeHost64 renderer.rs:2328, 6953; d3d8 inidata.h:43.
    fact("distant_land.render_grass", DISTANT, "render_grass", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:2207, config.rs:86.
    fact("distant_land.automatic_rebuild", DISTANT, "automatic_rebuild", Both, Gui),
    // d3d8 mged3d8device.cpp:2026, 2074 (namespace Deviceless).
    fact("distant_land.wait_on_load", DISTANT, "wait_on_load", Wgpu, Gui),
    // mgeHost64 renderer.rs (`tone_curve`, written into TONE_CURVE_SLOT of each frame).
    fact("render.tone_curve", DISTANT, "tone_curve", Wgpu, Gui),
    // The lighting dialog: d3d8 sendEnvironment mged3d8device.cpp:1335-1343.
    fact("lighting.weather.*.sun", LIGHTING, "sun", Both, GuiAndGameMenu),
    fact("lighting.weather.*.ambient", LIGHTING, "ambient", Both, GuiAndGameMenu),
    // The weather dialog: d3d8 mged3d8device.cpp:1330-1340, 1498-1499.
    fact(
        "distant_land.grass.interior_wind",
        WEATHER,
        "interior_wind",
        Both,
        GuiAndGameMenu,
    ),
    fact("distant_land.weather.*.wind", WEATHER, "wind", Both, GuiAndGameMenu),
    fact("distant_land.weather.*.fog_ratio", WEATHER, "fog_ratio", Both, GuiAndGameMenu),
    fact(
        "distant_land.weather.*.fog_offset",
        WEATHER,
        "fog_offset",
        Both,
        GuiAndGameMenu,
    ),
    // In-game tab.
    // d3d8 main.cpp:161 (DllMain).
    fact("runtime.disabled", INPUT, "disabled", Both, Gui),
    // d3d8 main.cpp:33, 81 (loadMwse, startWgpu).
    fact("runtime.mwse_disabled", INPUT, "mwse_disabled", Both, Gui),
    // d3d8 mwinitpatch.cpp:68 (patchWgpu).
    fact("runtime.skip_intro", INPUT, "skip_intro", Both, Gui),
    // mgeHost64 renderer.rs:3815 (USE_MENU_CACHING).
    fact("runtime.menu_caching", INPUT, "menu_caching", Both, GuiAndGameMenu),
    // d3d8 mged3d8device.cpp:239 (updateFrameLogic, from Deviceless::present).
    fact(
        "runtime.crosshair_autohide",
        INPUT,
        "crosshair_autohide",
        Both,
        GuiAndGameMenu,
    ),
    // mgeHost64 renderer.rs:3705 (DISPLAY_MESSAGES).
    fact("render.messages", INPUT, "messages", Both, Gui),
    // d3d8 statusoverlay.cpp:81-116 (sent to the helper).
    fact("render.message_timeout_ms", INPUT, "message_timeout_ms", Both, Gui),
    fact("Morrowind.ini [General] AllowYesToAll", INPUT, "yes_to_all", Both, Gui),
    fact("Morrowind.ini [General] DontThreadLoad", INPUT, "thread_loading", Both, Gui),
    fact("Morrowind.ini [General] Subtitles", INPUT, "subtitles", Both, Gui),
    fact("Morrowind.ini [General] Screen Shot Enable", INPUT, "screenshots", Both, Gui),
    fact(
        "Morrowind.ini [General] High Detail Shadows",
        INPUT,
        "high_detail_shadows",
        Both,
        Gui,
    ),
    fact("Morrowind.ini [General] Disable Audio", INPUT, "disable_audio", Both, Gui),
    fact("Morrowind.ini [General] ShowHitFader", INPUT, "hit_fader", Both, Gui),
    // d3d8 mged3d8device.cpp:229-235 (updateFrameLogic, the Deviceless arm).
    fact("runtime.custom_camera", INPUT, "custom_camera", Both, GuiAndGameMenu),
    fact("runtime.camera_x", INPUT, "camera_x", Both, GuiAndGameMenu),
    fact("runtime.camera_y", INPUT, "camera_y", Both, GuiAndGameMenu),
    fact("runtime.camera_z", INPUT, "camera_z", Both, GuiAndGameMenu),
    // The game, and d3d8 sendLightSettings mged3d8device.cpp:1807-1840.
    fact(
        "Morrowind.ini [LightAttenuation] ConstantValue",
        INPUT,
        "light_constant",
        Both,
        Gui,
    ),
    fact(
        "Morrowind.ini [LightAttenuation] LinearValue",
        INPUT,
        "light_linear",
        Both,
        Gui,
    ),
    fact(
        "Morrowind.ini [LightAttenuation] QuadraticValue",
        INPUT,
        "light_quadratic",
        Both,
        Gui,
    ),
    // d3d8 mgedinput.cpp:444-560 (the input wrapper of the wgpu start, main.cpp:385-389).
    fact("input.macros, input.triggers", INPUT, "macro_editor", Both, Gui),
    fact("input.remap", INPUT, "remap_editor", Both, Gui),
    // The settings with no control in a tab. The places are the Q60 table's (D1195 to D1197).
    // The control is in ui/config.rs.
    setting("gui.language", Both, Gui),
    // The control is in ui/config.rs and in the close question of ui/save_bar.rs.
    setting("gui.save_on_exit", Both, Gui),
    // The control is in ui/shaders.rs.
    setting("render.hdr_reaction_time", Both, GuiAndGameMenu),
    // Only in mgeXE.toml (D1196).
    setting("schema_version", Both, TomlOnly),
    // mgeHost64 renderer.rs:2000. Its control went with D1196.
    setting("views.full_tier_max", Wgpu, TomlOnly),
    setting("render.mip_budget_ms", Both, TomlOnly),
    setting("runtime.renderer_backend", Both, TomlOnly),
    setting("runtime.renderer_texture_slots", Both, TomlOnly),
    setting("distant_land.statics_fallback_cap_mb", Both, TomlOnly),
    setting("distant_land.statics_residency", Both, TomlOnly),
    setting("distant_land.statics_resident_mb", Both, TomlOnly),
    setting("distant_land.expanded_light_limit", Both, TomlOnly),
    setting("distant_land.clustered_lights", Both, TomlOnly),
    // mgeHost64 renderer.rs, LandBlend::of (W811).
    setting("distant_land.land_blend", Wgpu, TomlOnly),
    setting("distant_land.pbr_lights", Both, TomlOnly),
    setting("render.table_order", Both, TomlOnly),
    setting("distant_land.per_pixel_original_lights", Both, TomlOnly),
    setting("graphics.sky_map_filter", Both, TomlOnly),
    setting("distant_land.per_pixel_particles", Both, TomlOnly),
    setting("gui.exponential_distance_multiplier", Both, TomlOnly),
    // Read only by the Direct3D 9 renderer (Q60 section 6, the Architect's facts).
    setting("distant_land.horizon.*", Direct3D9, Direct3D9Only),
    setting("graphics.z_buffer_format", Direct3D9, Direct3D9Only),
    setting("graphics.refresh_rate", Direct3D9, Direct3D9Only),
    setting("render.indexed_skinning", Direct3D9, Direct3D9Only),
    setting("render.camera_relative", Direct3D9, Direct3D9Only),
    setting("distant_land.native_depth_capture", Direct3D9, Direct3D9Only),
    setting("distant_land.native_ppl_packets", Direct3D9, Direct3D9Only),
];

/// The facts of a setting; `None` for a key with no row.
pub fn of(key: &str) -> Option<&'static Fact> {
    FACTS.iter().find(|fact| fact.key == key)
}

/// The controls of one section: which are drawn, and how many are hidden. The
/// controls of `Direct3D9` rows are always hidden: MGE XE has no Direct3D 9
/// renderer (W327). No line names the count: the player cannot act on it.
pub struct Shown {
    #[cfg_attr(not(test), allow(dead_code))]
    hidden: usize,
}

impl Shown {
    pub fn new() -> Self {
        Self { hidden: 0 }
    }

    /// True when the control of `key` is drawn; a hidden control is counted.
    /// The value of a hidden control stays in its file as it is.
    pub fn show(&mut self, key: &str) -> bool {
        let renderer = of(key).map_or(Both, |fact| fact.renderer);
        debug_assert!(of(key).is_some(), "no fact for the key {key}");
        if renderer == Direct3D9 {
            self.hidden += 1;
            return false;
        }
        true
    }
}

/// The last line of a tab.
pub fn next_start_line(ui: &mut Ui) {
    ui.add_space(4.0);
    style::hint(ui, t!("facts.next_start").as_ref());
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use regex::Regex;

    use super::*;
    use crate::last_start::{LastRenderer, LastStart};

    const SOURCES: &[(&str, &str)] = &[
        (GRAPHICS, include_str!("ui/graphics.rs")),
        (DISTANT, include_str!("ui/distant/page.rs")),
        (LIGHTING, include_str!("ui/distant/lighting.rs")),
        (WEATHER, include_str!("ui/distant/weather.rs")),
        (INPUT, include_str!("ui/input/page.rs")),
    ];

    /// The fields that hold a group of settings, not one setting.
    const GROUPS: &[&str] = &[
        "mge",
        "registry",
        "render",
        "draft",
        "distant_land",
        "fog",
        "grass",
        "gui",
        "ini",
        "water",
    ];

    #[test]
    fn every_control_of_the_tabs_has_a_row() {
        let edited = Regex::new(r"&mut [a-z_]+(?:\.[a-z_0-9]+)+").unwrap();
        for (file, source) in SOURCES {
            let fields: BTreeSet<&str> = edited
                .find_iter(source)
                .filter_map(|found| found.as_str().rsplit('.').next())
                .filter(|field| !GROUPS.contains(field))
                .collect();
            for field in fields {
                assert!(
                    FACTS.iter().any(|fact| fact.file == *file && fact.field == field),
                    "{file}: the control of the field {field} has no row"
                );
            }
        }
    }

    #[test]
    fn every_row_names_a_control() {
        for fact in FACTS.iter().filter(|fact| fact.file != NO_CONTROL) {
            let (_, source) = SOURCES.iter().find(|(file, _)| *file == fact.file).unwrap();
            let word = Regex::new(&format!(r"\b{}\b", fact.field)).unwrap();
            assert!(
                word.is_match(source),
                "the row {} names the field {}, which {} does not use",
                fact.key,
                fact.field,
                fact.file
            );
        }
    }

    #[test]
    fn keys_are_unique() {
        let keys: BTreeSet<&str> = FACTS.iter().map(|fact| fact.key).collect();
        assert_eq!(keys.len(), FACTS.len());
    }

    /// The paths of default.toml's values. An empty table (`input.remap = {}`) is one value.
    fn schema_keys() -> Vec<String> {
        fn walk(prefix: &str, table: &toml::Table, keys: &mut Vec<String>) {
            for (name, value) in table {
                let path = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}.{name}")
                };
                match value {
                    toml::Value::Table(inner) if !inner.is_empty() => walk(&path, inner, keys),
                    _ => keys.push(path),
                }
            }
        }
        let document: toml::Table = toml::from_str(mge_config::DEFAULT_DOCUMENT).unwrap();
        let mut keys = Vec::new();
        walk("", &document, &mut keys);
        keys
    }

    /// True when the row's key covers `path`. A row key can list paths, split by ", ".
    fn covers(row_key: &str, path: &str) -> bool {
        row_key.split(", ").any(|pattern| {
            let names: Vec<&str> = pattern.split('.').collect();
            let parts: Vec<&str> = path.split('.').collect();
            names.len() == parts.len() && names.iter().zip(&parts).all(|(name, part)| *name == "*" || name == part)
        })
    }

    fn is_ini(row_key: &str) -> bool {
        row_key.starts_with("Morrowind.ini ")
    }

    #[test]
    fn each_key_of_the_schema_has_exactly_one_row() {
        let keys = schema_keys();
        assert!(keys.len() > 150, "default.toml gave only {} keys", keys.len());
        for key in &keys {
            let rows: Vec<&str> = FACTS
                .iter()
                .filter(|fact| !is_ini(fact.key) && covers(fact.key, key))
                .map(|fact| fact.key)
                .collect();
            assert_eq!(
                rows.len(),
                1,
                "the key {key} has the rows {rows:?}; it needs exactly one, with its place"
            );
        }
        for fact in FACTS.iter().filter(|fact| !is_ini(fact.key)) {
            assert!(
                keys.iter().any(|key| covers(fact.key, key)),
                "the row {} names no key of default.toml",
                fact.key
            );
        }
    }

    #[test]
    fn only_the_direct3d9_rows_have_no_place() {
        for fact in FACTS {
            assert_eq!(
                fact.renderer == Direct3D9,
                fact.place == Direct3D9Only,
                "the row {} is {:?} and {:?}",
                fact.key,
                fact.renderer,
                fact.place
            );
        }
    }

    #[test]
    fn the_morrowind_ini_rows_are_set_only_in_the_gui() {
        for fact in FACTS.iter().filter(|fact| is_ini(fact.key)) {
            assert_eq!(fact.place, Gui, "{}", fact.key);
        }
    }

    /// The Direct3D 9 controls are hidden in each case that could show them before W327's part C.
    /// `Shown` takes no settings and no last start: the old values are read, and change nothing.
    #[test]
    fn hiding_follows_the_settings_the_build_and_the_last_start() {
        let old_settings: mge_config::Settings =
            toml::from_str("[runtime]\nproxy_only = true\nrenderer_wgpu = false\n").unwrap();
        assert_eq!(old_settings, mge_config::Settings::default());
        let last = |renderer: &str, build: &str| {
            let start = LastStart::parse(&format!(
                "renderer = \"{renderer}\"\nreason = \"\"\nbuild = \"{build}\"\ntime = \"2026-11-28 18:00:00\"\n"
            ));
            Some(start.expect("an old last-start file reads").renderer)
        };
        // Each case is with the old settings: no last-start file, and the old words of one.
        for (last_start, expected) in [
            (None, None),
            (last("direct3d9", "developer"), Some(LastRenderer::Direct3D9)),
            (last("plain", "developer"), Some(LastRenderer::Plain)),
            (last("plain", "player"), Some(LastRenderer::Plain)),
            (last("wgpu", "player"), Some(LastRenderer::Wgpu)),
        ] {
            assert_eq!(last_start, expected);
            let mut shown = Shown::new();
            assert!(!shown.show("render.fog_mode"), "{last_start:?}");
            assert!(shown.show("render.fps_counter"), "{last_start:?}");
            assert_eq!(shown.hidden, 1, "{last_start:?}");
        }
        assert!(of("runtime.proxy_only").is_none());
    }

    /// The rows of the game menu (the mod's `bindings.lua`), one text for each row: from its
    /// `{ key = "` to the next.
    const GAME_MENU: &str = include_str!("../../assets/Data Files/mwse/mods/MGE XE Options/bindings.lua");

    fn game_menu_rows() -> Vec<&'static str> {
        let starts: Vec<usize> = GAME_MENU.match_indices("{ key = \"").map(|(at, _)| at).collect();
        assert!(starts.len() > 30, "bindings.lua gave only {} rows", starts.len());
        starts
            .iter()
            .enumerate()
            .map(|(index, &start)| &GAME_MENU[start..starts.get(index + 1).copied().unwrap_or(GAME_MENU.len())])
            .collect()
    }

    /// Each key of the place "setup program and in-game menu" has a row in the game menu, and
    /// the game menu has no other key (D1195; the plan of W336 piece 5).
    #[test]
    fn game_menu_keys() {
        let named = Regex::new(r#"\b(?:key|also) = "([^"]+)""#).unwrap();
        let mut menu = Vec::new();
        for row in game_menu_rows() {
            menu.extend(named.captures_iter(row).map(|found| found[1].to_owned()));
        }
        let unique: BTreeSet<&str> = menu.iter().map(String::as_str).collect();
        assert_eq!(unique.len(), menu.len(), "bindings.lua names a key twice: {menu:?}");

        let placed: BTreeSet<&str> = FACTS
            .iter()
            .filter(|fact| fact.place == GuiAndGameMenu)
            .flat_map(|fact| fact.key.split(", "))
            .collect();
        let missing: Vec<&&str> = placed.difference(&unique).collect();
        let extra: Vec<&&str> = unique.difference(&placed).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "the game menu (bindings.lua) lacks the keys {missing:?} and has the keys {extra:?} \
             that are not of the place GuiAndGameMenu"
        );
    }

    /// Each slider of the game menu whose key has a range in the schema has that range.
    #[test]
    fn game_menu_ranges_are_the_schemas() {
        let ranges: &[(&str, (f32, f32))] = &[
            ("render.fov", mge_config::FOV_RANGE),
            ("distant_land.draw_distance", mge_config::DRAW_DISTANCE_RANGE),
            ("distant_land.near_static_end", mge_config::NEAR_STATIC_END_RANGE),
            ("distant_land.far_static_end", mge_config::FAR_STATIC_END_RANGE),
            ("distant_land.very_far_static_end", mge_config::VERY_FAR_STATIC_END_RANGE),
            ("distant_land.fog.above_water_start", mge_config::FOG_ABOVE_START_RANGE),
            ("distant_land.fog.above_water_end", mge_config::FOG_ABOVE_END_RANGE),
            ("distant_land.fog.below_water_start", mge_config::FOG_BELOW_START_RANGE),
            ("distant_land.fog.below_water_end", mge_config::FOG_BELOW_END_RANGE),
            ("distant_land.fog.interior_start", mge_config::FOG_INTERIOR_START_RANGE),
            ("distant_land.fog.interior_end", mge_config::FOG_INTERIOR_END_RANGE),
            ("distant_land.grass.interior_wind", mge_config::GRASS_INTERIOR_WIND_RANGE),
        ];
        let key = Regex::new(r#"\{ key = "([^"]+)""#).unwrap();
        let bound = |row: &str, name: &str| -> f32 {
            let pattern = Regex::new(&format!(r"\b{name} = (-?[0-9.]+)")).unwrap();
            let found = pattern.captures(row).unwrap_or_else(|| panic!("no {name} in the row {row}"));
            found[1].parse().unwrap()
        };
        let rows = game_menu_rows();
        for (name, (min, max)) in ranges {
            let row = rows
                .iter()
                .find(|row| &key.captures(row).unwrap()[1] == *name)
                .unwrap_or_else(|| panic!("bindings.lua has no row {name}"));
            assert_eq!((bound(row, "min"), bound(row, "max")), (*min, *max), "the range of {name}");
        }
    }
}
