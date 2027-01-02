//! The facts of each setting: where the player sets it (its place, D1195 to D1197).
//!
//! Each key of mge-config's default.toml has exactly one row (a test checks it), so a new key
//! cannot merge without a place. A row with `*` in its key covers one name in that part of
//! the path, for example each weather.
//!
//! The comment of a row names the code that reads the setting.
//!
//! No setting of the tabs is read by the generator alone (it reads only the
//! `[generation]` table), so every option acts at the next start of the game.

use eframe::egui::Ui;
use rust_i18n::t;

use crate::style;

/// Where the player sets a setting (the owner's D1195).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Place {
    /// MGEXEgui only: the game reads it at its next start.
    Gui,
    /// MGEXEgui and the in-game menu: it acts at once, and both save it.
    GuiAndGameMenu,
    /// The in-game menu only: the look, which the player tunes where it shows (D1494).
    GameMenu,
    /// Only in mgeXE.toml: the default fits almost every player (D1196).
    TomlOnly,
}

#[derive(Clone, Copy, Debug)]
pub struct Fact {
    /// The mgeXE.toml path, or `Morrowind.ini [Section] Key`.
    pub key: &'static str,
    pub place: Place,
}

const fn setting(key: &'static str, place: Place) -> Fact {
    Fact { key, place }
}

use Place::{GameMenu, Gui, GuiAndGameMenu, TomlOnly};

pub const FACTS: &[Fact] = &[
    // Graphics tab.
    // The resolution dialog: Morrowind.exe, through MWSE's [Application] read.
    setting("Morrowind.ini [Application] Screen Width, Screen Height, Refresh Rate", Gui),
    setting("Morrowind.ini [Application] Screen Width", Gui),
    setting("Morrowind.ini [Application] Screen Height", Gui),
    // mgeHost64 renderer.rs:2106 (samples).
    setting("graphics.anti_aliasing", Gui),
    // mgeHost64 renderer/statics.rs:2077; d3d8 inidata.h:58.
    setting("graphics.transparency_antialiasing", Gui),
    // mgeHost64 renderer.rs:2223 (read when numidium.exe starts).
    setting("runtime.renderer_frame_latency", Gui),
    // mgeHost64 renderer.rs:2101 (anisotropy).
    setting("graphics.anisotropy", Gui),
    // mgeHost64 renderer.rs:2113 (vsync).
    setting("graphics.vsync", Gui),
    setting("Morrowind.ini [Application] Fullscreen", Gui),
    // d3d8 mwinitpatch.cpp:18-24 (setupBorderlessWindow, from patchWgpu).
    setting("graphics.borderless", Gui),
    // d3d8 main.cpp (createStreamedD3D), for the plugin's window procedure.
    setting("graphics.minimize_on_alt_tab", Gui),
    // d3d8 mwinitpatch.cpp:19-20, with a borderless window.
    setting("render.window_align_x", Gui),
    setting("render.window_align_y", Gui),
    // Morrowind.exe, through MWSE's [Application] read (MWSE TES3Game.cpp:76); the plugin's
    // CreateDevice takes it (nirender-plugin src/own_device.rs, the adapter's monitor).
    setting("Morrowind.ini [Application] Adapter", Gui),
    // mgeHost64 renderer.rs:2119 (USE_HW_SHADER, renderer.rs:6565).
    setting("render.enable_shaders", GuiAndGameMenu),
    setting("render.bloom_ignores_weather", GuiAndGameMenu),
    // mgeHost64 renderer.rs:2120-2121 (the post chain).
    setting("shaders.chain", GuiAndGameMenu),
    // mgeHost64 renderer.rs:3715 (FPS_COUNTER, abi/constants.rs:50-53), only with render.messages.
    setting("render.fps_counter", GuiAndGameMenu),
    // d3d8 mged3d8device.cpp:2266-2267 (Deviceless::present), camerafov.cpp:190-195.
    setting("render.fov", GuiAndGameMenu),
    // Not clear: no part of the game reads it; the GUI derives render.fov from it.
    setting("gui.match_fov_to_aspect_ratio", Gui),
    setting("Morrowind.ini [General] Max FPS", Gui),
    // d3d8 mwinitpatch.cpp:84 (requestUIScale), mged3d8device.cpp:2250-2251.
    setting("render.ui_scale", GuiAndGameMenu),
    // d3d8 macrofunctions.cpp:38-45, 108-170 (the screenshot path of the wgpu branch).
    setting("render.screenshot_name", Gui),
    setting("render.screenshot_format", Gui),
    setting("render.screenshot_suffix", Gui),
    setting("render.screenshot_directory", Gui),
    // Distant Land tab.
    // mgeHost64 renderer.rs:2007, statics.rs:2080.
    setting("distant_land.draw_distance", GuiAndGameMenu),
    // mgeHost64 renderer.rs:2127-2132 (the water flags, renderer.rs:6570-6574).
    setting("distant_land.water.reflect_sky", GameMenu),
    setting("distant_land.water.reflect_land", GameMenu),
    setting("distant_land.water.blur_reflections", GameMenu),
    // mgeHost64 renderer.rs:2128; not in d3d8's inidata.h.
    setting("distant_land.water.blur_contact_hardening", GameMenu),
    // mgeHost64 renderer.rs (DistantLand::start); not in d3d8's inidata.h.
    setting("distant_land.water.reflection_resolution", Gui),
    setting("distant_land.water.reflect_near_statics", GameMenu),
    setting("distant_land.water.reflect_interiors", GameMenu),
    // mgeHost64 renderer.rs:2124; d3d8 mged3d8device.cpp:1695-1700.
    setting("distant_land.water.dynamic_ripples", GameMenu),
    // mgeHost64 renderer.rs:2125.
    setting("distant_land.water.wave_height", GameMenu),
    // mgeHost64 renderer.rs:2048.
    setting("distant_land.water.caustics_intensity", GameMenu),
    // mgeHost64 renderer.rs:2151-2161.
    setting("distant_land.water.volume_reflection_cells", GameMenu),
    setting("distant_land.water.volume_shadows", GameMenu),
    setting("distant_land.water.volume_point_lights", GameMenu),
    setting("distant_land.water.volume_caustics", GameMenu),
    // mgeHost64 renderer.rs:2063 and 6640 (USE_SHADOWS), 2065 (the map size).
    setting("distant_land.shadows.enabled", GuiAndGameMenu),
    setting("distant_land.shadows.map_resolution", Gui),
    // mgeHost64 renderer.rs:2064 and 6641 (the cast mask of the settings record, d3d8
    // mged3d8device.cpp sendSettings); the game menu sets them through d3d8 apiffi.cpp. The
    // Direct3D 9 path does not read them.
    setting("distant_land.shadows.cast_characters", GameMenu),
    setting("distant_land.shadows.cast_objects", GameMenu),
    setting("distant_land.shadows.cast_terrain", GameMenu),
    // The settings record too (version 4).
    setting("distant_land.shadows.actor_distance", GameMenu),
    // mgeHost64 renderer.rs:2017-2020; d3d8 mged3d8device.cpp:2245-2246, ffeshader.cpp:400-431.
    setting("distant_land.per_pixel_lighting", GuiAndGameMenu),
    setting("distant_land.per_pixel_mode", GuiAndGameMenu),
    setting("distant_land.per_pixel_light_fade", GameMenu),
    setting("distant_land.per_pixel_light_fade_radius", GameMenu),
    // Not clear: no part of the game reads them; the GUI derives the distances from them.
    setting("gui.auto_distances", Gui),
    setting("gui.auto_distance_mode", Gui),
    // mgeHost64 renderer.rs:2215, statics.rs:2071-2079.
    setting("distant_land.statics", GuiAndGameMenu),
    setting("distant_land.near_static_end", GameMenu),
    setting("distant_land.far_static_min_size", Gui),
    setting("distant_land.far_static_end", GameMenu),
    setting("distant_land.very_far_static_min_size", Gui),
    setting("distant_land.very_far_static_end", GameMenu),
    // d3d8 sendEnvironment, mged3d8device.cpp:1349-1362.
    setting("distant_land.fog.above_water_start", GameMenu),
    setting("distant_land.fog.above_water_end", GameMenu),
    setting("distant_land.fog.below_water_start", GameMenu),
    setting("distant_land.fog.below_water_end", GameMenu),
    setting("distant_land.fog.interior_start", GameMenu),
    setting("distant_land.fog.interior_end", GameMenu),
    // d3d8 mged3d8device.cpp:1316, 1416 (the environment flags).
    setting("distant_land.fog.exponential", GameMenu),
    setting("distant_land.fog.atmosphere_scattering", GameMenu),
    // mgeHost64 renderer.rs:2004, config.rs:85.
    setting("distant_land.enabled", GuiAndGameMenu),
    // mgeHost64 renderer.rs:2117 (`water_on`); d3d8 inidata.h:34.
    setting("distant_land.water_without_land", Gui),
    // mgeHost64 renderer.rs:2328, 6953; d3d8 inidata.h:43.
    setting("distant_land.render_grass", GuiAndGameMenu),
    // mgeHost64 renderer.rs:2207, config.rs:86.
    setting("distant_land.automatic_rebuild", Gui),
    // d3d8 mged3d8device.cpp:2026, 2074 (namespace Deviceless).
    setting("distant_land.wait_on_load", Gui),
    // mgeHost64 renderer.rs (`tone_curve`, written into TONE_CURVE_SLOT of each frame).
    setting("render.tone_curve", GameMenu),
    // The weather dialog: d3d8 mged3d8device.cpp:1330-1340, 1498-1499.
    setting("distant_land.grass.interior_wind", GameMenu),
    // The settings record (version 6).
    setting("distant_land.grass.distance", GameMenu),
    // The settings record (version 7).
    setting("distant_land.grass.clearance", GameMenu),
    // The settings record (version 8).
    setting("distant_land.grass.clearance_variation", GameMenu),
    setting("distant_land.weather.*.wind", GameMenu),
    setting("distant_land.weather.*.fog_ratio", GameMenu),
    setting("distant_land.weather.*.fog_offset", GameMenu),
    // In-game tab.
    // d3d8 main.cpp:161 (DllMain).
    setting("runtime.disabled", Gui),
    // d3d8 main.cpp:33, 81 (loadMwse, startWgpu).
    setting("runtime.mwse_disabled", Gui),
    // d3d8 mwinitpatch.cpp:68 (patchWgpu).
    setting("runtime.skip_intro", Gui),
    // mgeHost64 renderer.rs:3815 (USE_MENU_CACHING).
    setting("runtime.menu_caching", GuiAndGameMenu),
    // d3d8 mged3d8device.cpp:239 (updateFrameLogic, from Deviceless::present).
    setting("runtime.crosshair_autohide", GuiAndGameMenu),
    // mgeHost64 renderer.rs:3705 (DISPLAY_MESSAGES).
    setting("render.messages", Gui),
    // d3d8 statusoverlay.cpp:81-116 (sent to the helper).
    setting("render.message_timeout_ms", Gui),
    setting("Morrowind.ini [General] AllowYesToAll", Gui),
    setting("Morrowind.ini [General] DontThreadLoad", Gui),
    setting("Morrowind.ini [General] Subtitles", Gui),
    setting("Morrowind.ini [General] Screen Shot Enable", Gui),
    setting("Morrowind.ini [General] High Detail Shadows", Gui),
    setting("Morrowind.ini [General] Disable Audio", Gui),
    setting("Morrowind.ini [General] ShowHitFader", Gui),
    // d3d8 mged3d8device.cpp:229-235 (updateFrameLogic, the Deviceless arm).
    setting("runtime.custom_camera", GuiAndGameMenu),
    setting("runtime.camera_x", GuiAndGameMenu),
    setting("runtime.camera_y", GuiAndGameMenu),
    setting("runtime.camera_z", GuiAndGameMenu),
    // The game, and d3d8 sendLightSettings mged3d8device.cpp:1807-1840.
    setting("Morrowind.ini [LightAttenuation] ConstantValue", Gui),
    setting("Morrowind.ini [LightAttenuation] LinearValue", Gui),
    setting("Morrowind.ini [LightAttenuation] QuadraticValue", Gui),
    // d3d8 mgedinput.cpp:444-560 (the input wrapper of the wgpu start, main.cpp:385-389).
    setting("input.macros, input.triggers", Gui),
    setting("input.remap", Gui),
    // The settings with no control in a tab. The places are the Q60 table's (D1195 to D1197).
    // The control is in ui/config.rs.
    setting("gui.language", Gui),
    // The control is in ui/config.rs and in the close question of ui/save_bar.rs.
    setting("gui.save_on_exit", Gui),
    // The control is in ui/shaders.rs.
    setting("render.hdr_reaction_time", GuiAndGameMenu),
    // Only in mgeXE.toml (D1196).
    setting("schema_version", TomlOnly),
    // mgeHost64 renderer.rs:2000. Its control went with D1196.
    setting("views.full_tier_max", TomlOnly),
    setting("render.mip_budget_ms", TomlOnly),
    setting("runtime.renderer_backend", TomlOnly),
    setting("runtime.renderer_texture_slots", TomlOnly),
    setting("distant_land.statics_fallback_cap_mb", TomlOnly),
    setting("distant_land.statics_residency", TomlOnly),
    setting("distant_land.statics_resident_mb", TomlOnly),
    setting("distant_land.expanded_light_limit", TomlOnly),
    setting("distant_land.clustered_lights", TomlOnly),
    // mgeHost64 renderer.rs, LandBlend::of (W811).
    setting("distant_land.land_blend", TomlOnly),
    setting("distant_land.pbr_lights", TomlOnly),
    setting("render.table_order", TomlOnly),
    // d3d8 MGE_PbrMaterials for the plugin, and mgeHost64 renderer.rs (W755).
    setting("render.pbr_materials", Gui),
    setting("render.pbr_green", Gui),
    // mgeHost64 renderer.rs, the tunable lights.particles.soft.
    setting("render.soft_particles", TomlOnly),
    setting("distant_land.per_pixel_original_lights", TomlOnly),
    setting("graphics.sky_map_filter", TomlOnly),
    setting("distant_land.per_pixel_particles", TomlOnly),
    setting("gui.exponential_distance_multiplier", TomlOnly),
];

/// The facts of a setting; `None` for a key with no row.
pub fn of(key: &str) -> Option<&'static Fact> {
    FACTS.iter().find(|fact| fact.key == key)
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
        assert!(keys.len() > 130, "default.toml gave only {} keys", keys.len());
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
    fn the_morrowind_ini_rows_are_set_only_in_the_gui() {
        for fact in FACTS.iter().filter(|fact| is_ini(fact.key)) {
            assert_eq!(fact.place, Gui, "{}", fact.key);
        }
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

    /// Each key of the places with the in-game menu has a row in the game menu, and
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
            .filter(|fact| matches!(fact.place, GuiAndGameMenu | GameMenu))
            .flat_map(|fact| fact.key.split(", "))
            .collect();
        let missing: Vec<&&str> = placed.difference(&unique).collect();
        let extra: Vec<&&str> = unique.difference(&placed).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "the game menu (bindings.lua) lacks the keys {missing:?} and has the keys {extra:?} \
             that have no place in the game menu"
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
            ("distant_land.grass.distance", mge_config::GRASS_DISTANCE_RANGE),
            ("distant_land.grass.clearance", mge_config::GRASS_CLEARANCE_RANGE),
            (
                "distant_land.grass.clearance_variation",
                mge_config::GRASS_CLEARANCE_VARIATION_RANGE,
            ),
            ("distant_land.shadows.actor_distance", mge_config::SHADOW_ACTOR_DISTANCE_RANGE),
            (
                "distant_land.water.volume_reflection_cells",
                mge_config::VOLUME_REFLECTION_CELLS_RANGE,
            ),
            (
                "distant_land.per_pixel_light_fade_radius",
                mge_config::PER_PIXEL_LIGHT_FADE_RADIUS_RANGE,
            ),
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
