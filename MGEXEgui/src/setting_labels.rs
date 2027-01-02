//! The label and the place of each setting, by its key (W336 piece 6). The save bar and the close
//! question name a change by its label, and "Find a setting" finds a setting by its label or its
//! key.
//!
//! A key is an mgeXE.toml path or `Morrowind.ini [Section] Key`, as `Settings::changed_paths`
//! names it. A row with `*` in its key covers one name in that part of the path: each weather.

use rust_i18n::t;

use crate::{
    setting_facts,
    ui::{Pane, Section, Spot},
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct SettingLabel {
    pub(crate) key: &'static str,
    /// The locale key of the label. Most labels are the text of the control.
    pub(crate) label: &'static str,
    /// The page or the part of a page that has the control. `None` for a setting with no
    /// control here: Find lists it only when the game's menu has it.
    pub(crate) spot: Option<Spot>,
}

impl SettingLabel {
    pub(crate) fn text(&self) -> String {
        t!(self.label).into_owned()
    }
}

const fn row(key: &'static str, label: &'static str, spot: Spot) -> SettingLabel {
    SettingLabel {
        key,
        label,
        spot: Some(spot),
    }
}

const fn no_control(key: &'static str, label: &'static str) -> SettingLabel {
    SettingLabel { key, label, spot: None }
}

/// A setting of the game's menu alone ([`setting_facts::Place::GameMenu`]). The save bar can name
/// it: the automatic distances set some of them.
const fn in_game(key: &'static str, label: &'static str) -> SettingLabel {
    SettingLabel { key, label, spot: None }
}

const DISTANT_LAND: Spot = Spot::page(Pane::DistantLand);
const SETTINGS: Spot = Spot::page(Pane::Settings);
const SHADERS: Spot = Spot::page(Pane::Shaders);
const KEYS: Spot = Spot::section(Pane::Game, Section::Keys);
const GAME: Spot = Spot::section(Pane::Game, Section::Game);
const REPAIR: Spot = Spot::section(Pane::Game, Section::Repair);
const HELP: Spot = Spot::section(Pane::Game, Section::Help);

pub(crate) const LABELS: &[SettingLabel] = &[
    // The generator: one name for the whole `[generation]` table.
    no_control("generation", "setting.generation"),
    // Display.
    row("Morrowind.ini [Application] Screen Width", "setting.screen_width", SETTINGS),
    row("Morrowind.ini [Application] Screen Height", "setting.screen_height", SETTINGS),
    row(
        "Morrowind.ini [Application] Refresh Rate",
        "graphics.display.refresh_rate",
        SETTINGS,
    ),
    row("Morrowind.ini [Application] Fullscreen", "graphics.display.window", SETTINGS),
    row("Morrowind.ini [Application] Adapter", "graphics.display.monitor", SETTINGS),
    row("graphics.anti_aliasing", "graphics.display.antialiasing", SETTINGS),
    row(
        "graphics.transparency_antialiasing",
        "graphics.display.transparency_antialiasing",
        SETTINGS,
    ),
    row("graphics.anisotropy", "graphics.display.anisotropic_filtering", SETTINGS),
    row("graphics.vsync", "graphics.display.vsync", SETTINGS),
    row("graphics.borderless", "graphics.display.borderless", SETTINGS),
    row("graphics.minimize_on_alt_tab", "graphics.display.minimize", SETTINGS),
    row("render.window_align_x", "setting.window_x", SETTINGS),
    row("render.window_align_y", "setting.window_y", SETTINGS),
    row("render.fps_counter", "graphics.renderer.display_fps", SETTINGS),
    row("runtime.renderer_frame_latency", "graphics.view.frame_latency", SETTINGS),
    row("render.fov", "setting.fov", SETTINGS),
    row("gui.match_fov_to_aspect_ratio", "graphics.renderer.auto_fov", SETTINGS),
    row("Morrowind.ini [General] Max FPS", "graphics.renderer.fps_limiter", SETTINGS),
    row("render.ui_scale", "graphics.renderer.ui_scaling", SETTINGS),
    row(
        "Morrowind.ini [General] Screen Shot Enable",
        "input.morrowind.screenshots",
        SETTINGS,
    ),
    row("render.screenshot_name", "graphics.screenshots.file_prefix", SETTINGS),
    row("render.screenshot_format", "graphics.screenshots.format", SETTINGS),
    row("render.screenshot_suffix", "graphics.screenshots.file_format", SETTINGS),
    row(
        "render.screenshot_directory",
        "graphics.screenshots.output_directory",
        SETTINGS,
    ),
    no_control("Morrowind.ini [General] Show FPS", "setting.morrowind_fps"),
    // Distant land.
    row("distant_land.enabled", "distant.enabled", SETTINGS),
    row("distant_land.water_without_land", "distant.water_without_land", SETTINGS),
    row("distant_land.render_grass", "distant.render_grass", SETTINGS),
    row("distant_land.automatic_rebuild", "distant.auto_rebuild", DISTANT_LAND),
    row("distant_land.wait_on_load", "distant.wait_on_load", DISTANT_LAND),
    row("distant_land.draw_distance", "distant.draw_distance.cells", SETTINGS),
    row("gui.auto_distances", "distant.automatic.enabled", SETTINGS),
    row("gui.auto_distance_mode", "setting.auto_distance_mode", SETTINGS),
    row("distant_land.statics", "distant.statics.enabled", SETTINGS),
    in_game("distant_land.near_static_end", "setting.near_static_end"),
    row("distant_land.far_static_min_size", "setting.far_static_min_size", SETTINGS),
    in_game("distant_land.far_static_end", "setting.far_static_end"),
    row(
        "distant_land.very_far_static_min_size",
        "setting.very_far_static_min_size",
        SETTINGS,
    ),
    in_game("distant_land.very_far_static_end", "setting.very_far_static_end"),
    // Water.
    in_game("distant_land.water.reflect_sky", "setting.reflect_sky"),
    in_game("distant_land.water.reflect_land", "setting.reflect_land"),
    in_game("distant_land.water.reflect_near_statics", "setting.reflect_near_statics"),
    in_game("distant_land.water.reflect_interiors", "setting.reflect_interiors"),
    in_game("distant_land.water.blur_reflections", "distant.water.blur_reflections"),
    in_game(
        "distant_land.water.blur_contact_hardening",
        "distant.water.blur_contact_hardening",
    ),
    row(
        "distant_land.water.reflection_resolution",
        "distant.water.reflection_resolution",
        SETTINGS,
    ),
    in_game("distant_land.water.dynamic_ripples", "distant.water.dynamic_ripples"),
    in_game("distant_land.water.wave_height", "distant.water.wave_height"),
    in_game("distant_land.water.caustics_intensity", "distant.water.caustics"),
    in_game(
        "distant_land.water.volume_reflection_cells",
        "distant.water.volume_reflection",
    ),
    in_game("distant_land.water.volume_shadows", "setting.volume_shadows"),
    in_game("distant_land.water.volume_point_lights", "setting.volume_point_lights"),
    in_game("distant_land.water.volume_caustics", "setting.volume_caustics"),
    // Light and shadow.
    row("distant_land.shadows.enabled", "distant.lighting.solar_shadows", SETTINGS),
    row("distant_land.shadows.map_resolution", "setting.shadow_detail", SETTINGS),
    in_game("distant_land.shadows.cast_characters", "distant.lighting.cast_characters"),
    in_game("distant_land.shadows.cast_objects", "distant.lighting.cast_objects"),
    in_game("distant_land.shadows.cast_terrain", "distant.lighting.cast_terrain"),
    in_game("distant_land.shadows.actor_distance", "distant.lighting.actor_distance"),
    row("distant_land.per_pixel_lighting", "distant.lighting.per_pixel", SETTINGS),
    row("distant_land.per_pixel_mode", "setting.per_pixel_mode", SETTINGS),
    in_game("distant_land.per_pixel_light_fade", "distant.lighting.light_fade"),
    in_game("distant_land.per_pixel_light_fade_radius", "setting.light_fade_radius"),
    in_game("render.tone_curve", "distant.lighting.tone_curve"),
    row(
        "Morrowind.ini [LightAttenuation] ConstantValue",
        "setting.light_constant",
        GAME,
    ),
    row("Morrowind.ini [LightAttenuation] LinearValue", "setting.light_linear", GAME),
    row(
        "Morrowind.ini [LightAttenuation] QuadraticValue",
        "setting.light_quadratic",
        GAME,
    ),
    row(
        "Morrowind.ini [General] High Detail Shadows",
        "input.morrowind.actor_shadows",
        GAME,
    ),
    // Sky and weather.
    in_game("distant_land.fog.above_water_start", "setting.fog_above_start"),
    in_game("distant_land.fog.above_water_end", "setting.fog_above_end"),
    in_game("distant_land.fog.below_water_start", "setting.fog_below_start"),
    in_game("distant_land.fog.below_water_end", "setting.fog_below_end"),
    in_game("distant_land.fog.interior_start", "setting.fog_interior_start"),
    in_game("distant_land.fog.interior_end", "setting.fog_interior_end"),
    in_game("distant_land.fog.exponential", "distant.fog.exponential"),
    in_game("distant_land.fog.atmosphere_scattering", "distant.fog.scattering"),
    in_game("distant_land.weather.*.wind", "distant.weather.wind_factor"),
    in_game("distant_land.weather.*.fog_ratio", "distant.weather.fog_range_factor"),
    in_game("distant_land.weather.*.fog_offset", "distant.weather.fog_offset"),
    in_game("distant_land.grass.interior_wind", "setting.interior_wind"),
    in_game("distant_land.grass.distance", "setting.grass_distance"),
    in_game("distant_land.grass.clearance", "setting.grass_clearance"),
    in_game("distant_land.grass.clearance_variation", "setting.grass_clearance_variation"),
    // Effects.
    row("render.enable_shaders", "graphics.renderer.enable_shaders", SHADERS),
    row(
        "render.bloom_ignores_weather",
        "graphics.renderer.bloom_ignores_weather",
        SHADERS,
    ),
    row("shaders.chain", "setting.shader_chain", SHADERS),
    row("render.hdr_reaction_time", "shaders.setup.exposure_time", SHADERS),
    // PBR textures.
    row("render.pbr_materials", "pbr.materials", SETTINGS),
    row("render.pbr_green", "pbr.green", SETTINGS),
    // Controls.
    row("input.macros", "setting.macros", KEYS),
    row("input.triggers", "setting.triggers", KEYS),
    row("input.remap", "setting.key_remap", KEYS),
    row("runtime.custom_camera", "input.camera.custom", GAME),
    row("runtime.camera_x", "setting.camera_x", GAME),
    row("runtime.camera_y", "setting.camera_y", GAME),
    row("runtime.camera_z", "setting.camera_z", GAME),
    row("runtime.skip_intro", "input.mge.skip_intro", GAME),
    row("Morrowind.ini [General] AllowYesToAll", "input.morrowind.yes_to_all", GAME),
    row("Morrowind.ini [General] Subtitles", "input.morrowind.subtitles", GAME),
    row("Morrowind.ini [General] ShowHitFader", "input.morrowind.hit_fader", GAME),
    row("runtime.menu_caching", "input.mge.pause_menus", GAME),
    row("runtime.crosshair_autohide", "input.mge.crosshair_autohide", GAME),
    row("render.messages", "input.mge.messages", GAME),
    row("render.message_timeout_ms", "input.mge.message_duration", GAME),
    // Advanced.
    row("runtime.disabled", "input.mge.disable_mge", REPAIR),
    row("runtime.mwse_disabled", "input.mge.disable_mwse", REPAIR),
    row(
        "Morrowind.ini [General] DontThreadLoad",
        "input.morrowind.thread_loading",
        REPAIR,
    ),
    row(
        "Morrowind.ini [General] Disable Audio",
        "input.morrowind.disable_audio",
        REPAIR,
    ),
    // Help.
    row("gui.language", "config.language", HELP),
    row("gui.save_on_exit", "save_bar.save_on_exit", HELP),
];

fn row_of(key: &str) -> Option<&'static SettingLabel> {
    LABELS.iter().find(|row| row.key == key)
}

/// The label of a changed setting, for the save bar:
/// - the label of the key's row;
/// - for a path of one weather, the label of the `*` row and the weather's name
///   (`distant_land.weather.rain.wind`: "Wind speed factor (Rain)");
/// - for a path below a row's key, the row's label (`input.remap.30`: "Key remap");
/// - else the path itself.
pub(crate) fn label_of(path: &str) -> String {
    if let Some(row) = row_of(path) {
        return row.text();
    }
    let parts: Vec<&str> = path.split('.').collect();
    if let [table @ .., weather, setting] = parts.as_slice()
        && let Some(row) = row_of(&format!("{}.*.{setting}", table.join(".")))
    {
        return format!("{} ({})", row.text(), t!(format!("weather.{weather}")));
    }
    let below = LABELS
        .iter()
        .find(|row| path.strip_prefix(row.key).is_some_and(|rest| rest.starts_with('.')));
    match below {
        Some(row) => row.text(),
        None => path.to_owned(),
    }
}

/// The settings that "Find a setting" lists for `text`: each row with a place here or in the
/// game's menu whose label or key holds the text, case ignored.
pub(crate) fn find(text: &str) -> Vec<&'static SettingLabel> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return Vec::new();
    }
    LABELS
        .iter()
        .filter(|row| {
            row.spot.is_some() || setting_facts::of(row.key).is_some_and(|fact| fact.place == setting_facts::Place::GameMenu)
        })
        .filter(|row| row.text().to_lowercase().contains(&text) || row.key.to_lowercase().contains(&text))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use regex::Regex;

    use super::*;
    use crate::setting_facts::{FACTS, Fact, Place};

    /// The keys of a facts row. A row of a dialog names several keys of one section:
    /// "Morrowind.ini [Application] Screen Width, Screen Height, Refresh Rate".
    fn keys_of(fact_key: &str) -> Vec<String> {
        let mut parts = fact_key.split(", ");
        let first = parts.next().unwrap();
        let section = first.find("] ").map_or("", |end| &first[..end + 2]);
        std::iter::once(first.to_owned())
            .chain(parts.map(|part| format!("{section}{part}")))
            .collect()
    }

    fn assert_english_label(key: &str) {
        let row = row_of(key).unwrap_or_else(|| panic!("the key {key} has no label row"));
        let text = t!(row.label, locale = "en");
        assert!(
            !text.is_empty() && text != row.label,
            "the label {} of {key} has no English text",
            row.label
        );
    }

    /// Each setting that the player sets in the GUI or in the game's menu has a label, and a control
    /// here only when the GUI sets it. A setting only in mgeXE.toml, or only for Direct3D 9, has none.
    #[test]
    fn every_setting_of_the_gui_has_a_label() {
        let in_the_gui = |fact: &&Fact| matches!(fact.place, Place::Gui | Place::GuiAndGameMenu | Place::GameMenu);
        for fact in FACTS.iter().filter(in_the_gui) {
            for key in keys_of(fact.key) {
                assert_english_label(&key);
                let here = row_of(&key).unwrap().spot.is_some();
                assert!(!here || fact.place != Place::GameMenu, "{key} has a control here");
                assert!(here || fact.place != Place::GuiAndGameMenu, "{key} has no control here");
            }
        }
    }

    /// The save bar names each Morrowind.ini key that the GUI writes (C2 of verdict 1074).
    #[test]
    fn every_morrowind_ini_key_of_the_save_bar_has_a_label() {
        let literal = Regex::new(r#""(Morrowind\.ini \[[A-Za-z]+\] [A-Za-z ]+)""#).unwrap();
        let mut keys = BTreeSet::new();
        for source in [include_str!("morrowind_profile.rs"), include_str!("platform.rs")] {
            keys.extend(literal.captures_iter(source).map(|found| found[1].to_owned()));
        }
        assert_eq!(keys.len(), 17, "{keys:?}");
        for key in keys {
            assert_english_label(&key);
        }
    }

    #[test]
    fn keys_are_unique_and_their_labels_exist() {
        let keys: BTreeSet<&str> = LABELS.iter().map(|row| row.key).collect();
        assert_eq!(keys.len(), LABELS.len());
        for row in LABELS {
            assert_english_label(row.key);
        }
    }

    #[test]
    fn each_place_of_the_table_is_on_a_page() {
        for spot in LABELS.iter().filter_map(|row| row.spot) {
            assert!(Pane::ALL.contains(&spot.pane));
            if let Some(section) = spot.section {
                assert!(spot.pane.sections().contains(&section), "{section:?}");
            }
        }
    }

    #[test]
    fn label_of_names_a_key_a_weather_a_remap_and_an_unknown_path() {
        rust_i18n::set_locale("en");
        assert_eq!(label_of("render.fov"), "Horizontal field of view");
        assert_eq!(label_of("distant_land.weather.ashstorm.wind"), "Wind speed factor (Ashstorm)");
        assert_eq!(label_of("input.remap.30"), "Key remap");
        assert_eq!(label_of("Morrowind.ini [General] Disable Audio"), "Disable audio");
        assert_eq!(label_of("render.no_such_key"), "render.no_such_key");
        assert_eq!(label_of("mgeXE.toml"), "mgeXE.toml");
    }

    #[test]
    fn find_matches_by_label_and_by_key() {
        rust_i18n::set_locale("en");
        let keys = |text: &str| find(text).iter().map(|row| row.key).collect::<Vec<_>>();

        // By the label, case ignored.
        assert!(keys("FIELD OF VIEW").contains(&"render.fov"));
        // By the key.
        assert!(keys("message_timeout").contains(&"render.message_timeout_ms"));
        assert!(keys("Disable Audio").contains(&"Morrowind.ini [General] Disable Audio"));
        // A setting with no control is not listed.
        assert!(!keys("show fps").contains(&"Morrowind.ini [General] Show FPS"));
        assert!(keys("  ").is_empty());
        assert!(keys("no such setting").is_empty());
        assert!(keys("fog").contains(&"distant_land.fog.exponential"));
        assert_eq!(keys("save_on_exit"), ["gui.save_on_exit"]);
    }
}
