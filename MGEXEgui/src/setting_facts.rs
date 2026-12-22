//! The facts of each setting: which renderer reads it and where the player sets it (its place,
//! D1195 to D1197).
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
    /// The in-game menu only: the look, which the player tunes where it shows (D1494).
    GameMenu,
    /// Only in mgeXE.toml: the default fits almost every player (D1196).
    TomlOnly,
    /// No place: only the Direct3D 9 renderer read it. Its control is hidden (Q4).
    Direct3D9Only,
}

#[derive(Clone, Copy, Debug)]
pub struct Fact {
    /// The mgeXE.toml path, or `Morrowind.ini [Section] Key`.
    pub key: &'static str,
    pub renderer: Renderer,
    pub place: Place,
}

const fn setting(key: &'static str, renderer: Renderer, place: Place) -> Fact {
    Fact { key, renderer, place }
}

use Place::{Direct3D9Only, GameMenu, Gui, GuiAndGameMenu, TomlOnly};
use Renderer::{Both, Direct3D9, Wgpu};

pub const FACTS: &[Fact] = &[
    // Graphics tab.
    // The resolution dialog: Morrowind.exe, through MWSE's [Application] read.
    setting(
        "Morrowind.ini [Application] Screen Width, Screen Height, Refresh Rate",
        Both,
        Gui,
    ),
    setting("Morrowind.ini [Application] Screen Width", Both, Gui),
    setting("Morrowind.ini [Application] Screen Height", Both, Gui),
    // mgeHost64 renderer.rs:2106 (samples).
    setting("graphics.anti_aliasing", Both, Gui),
    // mgeHost64 renderer/statics.rs:2077; d3d8 inidata.h:58.
    setting("graphics.transparency_antialiasing", Both, Gui),
    // mgeHost64 renderer.rs:2223 (read when numidium.exe starts).
    setting("runtime.renderer_frame_latency", Wgpu, Gui),
    // mgeHost64 renderer.rs:2101 (anisotropy).
    setting("graphics.anisotropy", Both, Gui),
    // mgeHost64 renderer.rs:2113 (vsync).
    setting("graphics.vsync", Both, Gui),
    setting("Morrowind.ini [Application] Fullscreen", Both, Gui),
    // d3d8 mwinitpatch.cpp:18-24 (setupBorderlessWindow, from patchWgpu).
    setting("graphics.borderless", Both, Gui),
    // d3d8 mwinitpatch.cpp:19-20, with a borderless window.
    setting("render.window_align_x", Both, Gui),
    setting("render.window_align_y", Both, Gui),
    // Morrowind.exe, through MWSE's [Application] read (MWSE TES3Game.cpp:76); the plugin's
    // CreateDevice takes it (nirender-plugin src/own_device.rs, the adapter's monitor).
    setting("Morrowind.ini [Application] Adapter", Both, Gui),
    // mgeHost64 renderer.rs:2119 (USE_HW_SHADER, renderer.rs:6565).
    setting("render.enable_shaders", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:2120-2121 (the post chain).
    setting("shaders.chain", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:3715 (FPS_COUNTER, abi/constants.rs:50-53), only with render.messages.
    setting("render.fps_counter", Both, GuiAndGameMenu),
    // d3d8 mged3d8device.cpp:2266-2267 (Deviceless::present), camerafov.cpp:190-195.
    setting("render.fov", Both, GuiAndGameMenu),
    // Not clear: no part of the game reads it; the GUI derives render.fov from it.
    setting("gui.match_fov_to_aspect_ratio", Both, Gui),
    setting("Morrowind.ini [General] Max FPS", Both, Gui),
    // d3d8 mwinitpatch.cpp:84 (requestUIScale), mged3d8device.cpp:2250-2251.
    setting("render.ui_scale", Both, GuiAndGameMenu),
    // d3d8 macrofunctions.cpp:38-45, 108-170 (the screenshot path of the wgpu branch).
    setting("render.screenshot_name", Both, Gui),
    setting("render.screenshot_format", Both, Gui),
    setting("render.screenshot_suffix", Both, Gui),
    setting("render.screenshot_directory", Both, Gui),
    // Distant Land tab.
    // mgeHost64 renderer.rs:2007, statics.rs:2080.
    setting("distant_land.draw_distance", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:2127-2132 (the water flags, renderer.rs:6570-6574).
    setting("distant_land.water.reflect_sky", Both, GameMenu),
    setting("distant_land.water.reflect_land", Both, GameMenu),
    setting("distant_land.water.blur_reflections", Both, GameMenu),
    // mgeHost64 renderer.rs:2128; not in d3d8's inidata.h.
    setting("distant_land.water.blur_contact_hardening", Wgpu, GameMenu),
    // mgeHost64 renderer.rs (DistantLand::start); not in d3d8's inidata.h.
    setting("distant_land.water.reflection_resolution", Wgpu, Gui),
    setting("distant_land.water.reflect_near_statics", Both, GameMenu),
    setting("distant_land.water.reflect_interiors", Both, GameMenu),
    // mgeHost64 renderer.rs:2124; d3d8 mged3d8device.cpp:1695-1700.
    setting("distant_land.water.dynamic_ripples", Both, GameMenu),
    // mgeHost64 renderer.rs:2125.
    setting("distant_land.water.wave_height", Both, GameMenu),
    // mgeHost64 renderer.rs:2048.
    setting("distant_land.water.caustics_intensity", Both, GameMenu),
    // mgeHost64 renderer.rs:2151-2161.
    setting("distant_land.water.volume_reflection_cells", Both, GameMenu),
    setting("distant_land.water.volume_shadows", Both, GameMenu),
    setting("distant_land.water.volume_point_lights", Both, GameMenu),
    setting("distant_land.water.volume_caustics", Both, GameMenu),
    // mgeHost64 renderer.rs:2063 and 6640 (USE_SHADOWS), 2065 (the map size).
    setting("distant_land.shadows.enabled", Both, GuiAndGameMenu),
    setting("distant_land.shadows.map_resolution", Both, Gui),
    // mgeHost64 renderer.rs:2064 and 6641 (the cast mask of the settings record, d3d8
    // mged3d8device.cpp sendSettings); the game menu sets them through d3d8 apiffi.cpp. The
    // Direct3D 9 path does not read them.
    setting("distant_land.shadows.cast_characters", Wgpu, GameMenu),
    setting("distant_land.shadows.cast_objects", Wgpu, GameMenu),
    setting("distant_land.shadows.cast_terrain", Wgpu, GameMenu),
    // The settings record too (version 4).
    setting("distant_land.shadows.actor_distance", Wgpu, GameMenu),
    // mgeHost64 renderer.rs:2017-2020; d3d8 mged3d8device.cpp:2245-2246, ffeshader.cpp:400-431.
    setting("distant_land.per_pixel_lighting", Both, GuiAndGameMenu),
    setting("distant_land.per_pixel_mode", Both, GuiAndGameMenu),
    setting("distant_land.per_pixel_light_fade", Both, GameMenu),
    setting("distant_land.per_pixel_light_fade_radius", Both, GameMenu),
    // Not clear: no part of the game reads them; the GUI derives the distances from them.
    setting("gui.auto_distances", Both, Gui),
    setting("gui.auto_distance_mode", Both, Gui),
    // mgeHost64 renderer.rs:2215, statics.rs:2071-2079.
    setting("distant_land.statics", Both, GuiAndGameMenu),
    setting("distant_land.near_static_end", Both, GameMenu),
    setting("distant_land.far_static_min_size", Both, Gui),
    setting("distant_land.far_static_end", Both, GameMenu),
    setting("distant_land.very_far_static_min_size", Both, Gui),
    setting("distant_land.very_far_static_end", Both, GameMenu),
    // d3d8 sendEnvironment, mged3d8device.cpp:1349-1362.
    setting("distant_land.fog.above_water_start", Both, GameMenu),
    setting("distant_land.fog.above_water_end", Both, GameMenu),
    setting("distant_land.fog.below_water_start", Both, GameMenu),
    setting("distant_land.fog.below_water_end", Both, GameMenu),
    setting("distant_land.fog.interior_start", Both, GameMenu),
    setting("distant_land.fog.interior_end", Both, GameMenu),
    // d3d8 mged3d8device.cpp:1316, 1416 (the environment flags).
    setting("distant_land.fog.exponential", Both, GameMenu),
    setting("distant_land.fog.atmosphere_scattering", Both, GameMenu),
    // mgeHost64 renderer.rs:2004, config.rs:85.
    setting("distant_land.enabled", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:2117 (`water_on`); d3d8 inidata.h:34.
    setting("distant_land.water_without_land", Both, Gui),
    // mgeHost64 renderer.rs:2328, 6953; d3d8 inidata.h:43.
    setting("distant_land.render_grass", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:2207, config.rs:86.
    setting("distant_land.automatic_rebuild", Both, Gui),
    // d3d8 mged3d8device.cpp:2026, 2074 (namespace Deviceless).
    setting("distant_land.wait_on_load", Wgpu, Gui),
    // mgeHost64 renderer.rs (`tone_curve`, written into TONE_CURVE_SLOT of each frame).
    setting("render.tone_curve", Wgpu, GameMenu),
    // The weather dialog: d3d8 mged3d8device.cpp:1330-1340, 1498-1499.
    setting("distant_land.grass.interior_wind", Both, GameMenu),
    // The settings record (version 6).
    setting("distant_land.grass.distance", Wgpu, GameMenu),
    setting("distant_land.weather.*.wind", Both, GameMenu),
    setting("distant_land.weather.*.fog_ratio", Both, GameMenu),
    setting("distant_land.weather.*.fog_offset", Both, GameMenu),
    // In-game tab.
    // d3d8 main.cpp:161 (DllMain).
    setting("runtime.disabled", Both, Gui),
    // d3d8 main.cpp:33, 81 (loadMwse, startWgpu).
    setting("runtime.mwse_disabled", Both, Gui),
    // d3d8 mwinitpatch.cpp:68 (patchWgpu).
    setting("runtime.skip_intro", Both, Gui),
    // mgeHost64 renderer.rs:3815 (USE_MENU_CACHING).
    setting("runtime.menu_caching", Both, GuiAndGameMenu),
    // d3d8 mged3d8device.cpp:239 (updateFrameLogic, from Deviceless::present).
    setting("runtime.crosshair_autohide", Both, GuiAndGameMenu),
    // mgeHost64 renderer.rs:3705 (DISPLAY_MESSAGES).
    setting("render.messages", Both, Gui),
    // d3d8 statusoverlay.cpp:81-116 (sent to the helper).
    setting("render.message_timeout_ms", Both, Gui),
    setting("Morrowind.ini [General] AllowYesToAll", Both, Gui),
    setting("Morrowind.ini [General] DontThreadLoad", Both, Gui),
    setting("Morrowind.ini [General] Subtitles", Both, Gui),
    setting("Morrowind.ini [General] Screen Shot Enable", Both, Gui),
    setting("Morrowind.ini [General] High Detail Shadows", Both, Gui),
    setting("Morrowind.ini [General] Disable Audio", Both, Gui),
    setting("Morrowind.ini [General] ShowHitFader", Both, Gui),
    // d3d8 mged3d8device.cpp:229-235 (updateFrameLogic, the Deviceless arm).
    setting("runtime.custom_camera", Both, GuiAndGameMenu),
    setting("runtime.camera_x", Both, GuiAndGameMenu),
    setting("runtime.camera_y", Both, GuiAndGameMenu),
    setting("runtime.camera_z", Both, GuiAndGameMenu),
    // The game, and d3d8 sendLightSettings mged3d8device.cpp:1807-1840.
    setting("Morrowind.ini [LightAttenuation] ConstantValue", Both, Gui),
    setting("Morrowind.ini [LightAttenuation] LinearValue", Both, Gui),
    setting("Morrowind.ini [LightAttenuation] QuadraticValue", Both, Gui),
    // d3d8 mgedinput.cpp:444-560 (the input wrapper of the wgpu start, main.cpp:385-389).
    setting("input.macros, input.triggers", Both, Gui),
    setting("input.remap", Both, Gui),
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
    // d3d8 MGE_PbrMaterials for the plugin, and mgeHost64 renderer.rs (W755).
    setting("render.pbr_materials", Wgpu, Gui),
    setting("render.pbr_green", Wgpu, Gui),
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
    // d3d8 still loads it with its settings (inidata.h), and no other code of d3d8 uses it. The
    // host's own fog_mode is the game's draw state (nirender host/src/material.rs:182), not this
    // setting.
    setting("render.fog_mode", Direct3D9, Direct3D9Only),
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
