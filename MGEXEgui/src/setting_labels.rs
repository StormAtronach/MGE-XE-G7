//! The label and the page of each setting, by its key (W336 piece 6). The save bar and the close
//! question name a change by its label, and "Find a setting" finds a setting by its label or its
//! key.
//!
//! A key is an mgeXE.toml path or `Morrowind.ini [Section] Key`, as `Settings::changed_paths`
//! names it. A row with `*` in its key covers one name in that part of the path: each weather.

use rust_i18n::t;

use crate::{
    setting_facts::{self, Renderer},
    ui::Pane,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct SettingLabel {
    pub(crate) key: &'static str,
    /// The locale key of the label. Most labels are the text of the control.
    pub(crate) label: &'static str,
    /// The page that has the control. `None` for a setting with no control: Find skips it.
    pub(crate) page: Option<Pane>,
}

impl SettingLabel {
    pub(crate) fn text(&self) -> String {
        t!(self.label).into_owned()
    }
}

const fn row(key: &'static str, label: &'static str, page: Pane) -> SettingLabel {
    SettingLabel {
        key,
        label,
        page: Some(page),
    }
}

const fn no_control(key: &'static str, label: &'static str) -> SettingLabel {
    SettingLabel { key, label, page: None }
}

use Pane::{Advanced, Controls, Display, Distances, DistantLand, Effects, Help, LightAndShadow, SkyAndWeather, Water};

pub(crate) const LABELS: &[SettingLabel] = &[
    // The generator: one name for the whole `[generation]` table.
    no_control("generation", "setting.generation"),
    // Display.
    row("Morrowind.ini [Application] Screen Width", "setting.screen_width", Display),
    row("Morrowind.ini [Application] Screen Height", "setting.screen_height", Display),
    row(
        "Morrowind.ini [Application] Refresh Rate",
        "graphics.display.refresh_rate",
        Display,
    ),
    row("Morrowind.ini [Application] Fullscreen", "graphics.display.windowed", Display),
    row("Morrowind.ini [Application] Adapter", "graphics.display.monitor", Display),
    row("graphics.anti_aliasing", "graphics.display.antialiasing", Display),
    row(
        "graphics.transparency_antialiasing",
        "graphics.display.transparency_antialiasing",
        Display,
    ),
    row("graphics.anisotropy", "graphics.display.anisotropic_filtering", Display),
    row("graphics.vsync", "graphics.display.vsync", Display),
    row("graphics.borderless", "graphics.display.borderless", Display),
    row("render.window_align_x", "setting.window_x", Display),
    row("render.window_align_y", "setting.window_y", Display),
    row("render.fps_counter", "graphics.renderer.display_fps", Display),
    row("runtime.renderer_frame_latency", "graphics.view.frame_latency", Display),
    row("render.fov", "setting.fov", Display),
    row("gui.match_fov_to_aspect_ratio", "graphics.renderer.auto_fov", Display),
    row("Morrowind.ini [General] Max FPS", "graphics.renderer.fps_limiter", Display),
    row("render.ui_scale", "graphics.renderer.ui_scaling", Display),
    row(
        "Morrowind.ini [General] Screen Shot Enable",
        "input.morrowind.screenshots",
        Display,
    ),
    row("render.screenshot_name", "graphics.screenshots.file_prefix", Display),
    row("render.screenshot_format", "graphics.screenshots.format", Display),
    row("render.screenshot_suffix", "graphics.screenshots.file_format", Display),
    row(
        "render.screenshot_directory",
        "graphics.screenshots.output_directory",
        Display,
    ),
    no_control("Morrowind.ini [General] Show FPS", "setting.morrowind_fps"),
    // Distant land.
    row("distant_land.enabled", "distant.enabled", Distances),
    row("distant_land.water_without_land", "distant.water_without_land", Distances),
    row("distant_land.render_grass", "distant.render_grass", Distances),
    row("distant_land.automatic_rebuild", "distant.auto_rebuild", DistantLand),
    row("distant_land.wait_on_load", "distant.wait_on_load", DistantLand),
    row("distant_land.draw_distance", "distant.draw_distance.cells", Distances),
    row("gui.auto_distances", "distant.automatic.enabled", Distances),
    row("gui.auto_distance_mode", "setting.auto_distance_mode", Distances),
    row("distant_land.statics", "distant.statics.enabled", Distances),
    row("distant_land.near_static_end", "setting.near_static_end", Distances),
    row("distant_land.far_static_min_size", "setting.far_static_min_size", Distances),
    row("distant_land.far_static_end", "setting.far_static_end", Distances),
    row(
        "distant_land.very_far_static_min_size",
        "setting.very_far_static_min_size",
        Distances,
    ),
    row("distant_land.very_far_static_end", "setting.very_far_static_end", Distances),
    // Water.
    row("distant_land.water.reflect_sky", "setting.reflect_sky", Water),
    row("distant_land.water.reflect_land", "setting.reflect_land", Water),
    row(
        "distant_land.water.reflect_near_statics",
        "setting.reflect_near_statics",
        Water,
    ),
    row("distant_land.water.reflect_interiors", "setting.reflect_interiors", Water),
    row("distant_land.water.blur_reflections", "distant.water.blur_reflections", Water),
    row(
        "distant_land.water.blur_contact_hardening",
        "distant.water.blur_contact_hardening",
        Water,
    ),
    row(
        "distant_land.water.reflection_resolution",
        "distant.water.reflection_resolution",
        Water,
    ),
    row("distant_land.water.dynamic_ripples", "distant.water.dynamic_ripples", Water),
    row("distant_land.water.wave_height", "distant.water.wave_height", Water),
    row("distant_land.water.caustics_intensity", "distant.water.caustics", Water),
    row(
        "distant_land.water.volume_reflection_cells",
        "distant.water.volume_reflection",
        Water,
    ),
    row("distant_land.water.volume_shadows", "setting.volume_shadows", Water),
    row("distant_land.water.volume_point_lights", "setting.volume_point_lights", Water),
    row("distant_land.water.volume_caustics", "setting.volume_caustics", Water),
    // Light and shadow.
    row(
        "distant_land.shadows.enabled",
        "distant.lighting.solar_shadows",
        LightAndShadow,
    ),
    row("distant_land.shadows.map_resolution", "setting.shadow_detail", LightAndShadow),
    row(
        "distant_land.shadows.cast_characters",
        "distant.lighting.cast_characters",
        LightAndShadow,
    ),
    row(
        "distant_land.shadows.cast_objects",
        "distant.lighting.cast_objects",
        LightAndShadow,
    ),
    row(
        "distant_land.shadows.cast_terrain",
        "distant.lighting.cast_terrain",
        LightAndShadow,
    ),
    row(
        "distant_land.shadows.actor_distance",
        "distant.lighting.actor_distance",
        LightAndShadow,
    ),
    row(
        "distant_land.per_pixel_lighting",
        "distant.lighting.per_pixel",
        LightAndShadow,
    ),
    row("distant_land.per_pixel_mode", "setting.per_pixel_mode", LightAndShadow),
    row(
        "distant_land.per_pixel_light_fade",
        "distant.lighting.light_fade",
        LightAndShadow,
    ),
    row(
        "distant_land.per_pixel_light_fade_radius",
        "setting.light_fade_radius",
        LightAndShadow,
    ),
    row("render.tone_curve", "distant.lighting.tone_curve", LightAndShadow),
    row(
        "Morrowind.ini [LightAttenuation] ConstantValue",
        "setting.light_constant",
        LightAndShadow,
    ),
    row(
        "Morrowind.ini [LightAttenuation] LinearValue",
        "setting.light_linear",
        LightAndShadow,
    ),
    row(
        "Morrowind.ini [LightAttenuation] QuadraticValue",
        "setting.light_quadratic",
        LightAndShadow,
    ),
    row(
        "Morrowind.ini [General] High Detail Shadows",
        "input.morrowind.actor_shadows",
        LightAndShadow,
    ),
    // Sky and weather.
    row("distant_land.fog.above_water_start", "setting.fog_above_start", SkyAndWeather),
    row("distant_land.fog.above_water_end", "setting.fog_above_end", SkyAndWeather),
    row("distant_land.fog.below_water_start", "setting.fog_below_start", SkyAndWeather),
    row("distant_land.fog.below_water_end", "setting.fog_below_end", SkyAndWeather),
    row("distant_land.fog.interior_start", "setting.fog_interior_start", SkyAndWeather),
    row("distant_land.fog.interior_end", "setting.fog_interior_end", SkyAndWeather),
    row("distant_land.fog.exponential", "distant.fog.exponential", SkyAndWeather),
    row(
        "distant_land.fog.atmosphere_scattering",
        "distant.fog.scattering",
        SkyAndWeather,
    ),
    row("distant_land.weather.*.wind", "distant.weather.wind_factor", SkyAndWeather),
    row(
        "distant_land.weather.*.fog_ratio",
        "distant.weather.fog_range_factor",
        SkyAndWeather,
    ),
    row(
        "distant_land.weather.*.fog_offset",
        "distant.weather.fog_offset",
        SkyAndWeather,
    ),
    row("distant_land.grass.interior_wind", "setting.interior_wind", SkyAndWeather),
    // Effects.
    row("render.enable_shaders", "graphics.renderer.enable_shaders", Effects),
    row("shaders.chain", "setting.shader_chain", Effects),
    row("render.hdr_reaction_time", "shaders.setup.exposure_time", Effects),
    // Controls.
    row("input.macros", "setting.macros", Controls),
    row("input.triggers", "setting.triggers", Controls),
    row("input.remap", "setting.key_remap", Controls),
    row("runtime.custom_camera", "input.camera.custom", Controls),
    row("runtime.camera_x", "setting.camera_x", Controls),
    row("runtime.camera_y", "setting.camera_y", Controls),
    row("runtime.camera_z", "setting.camera_z", Controls),
    row("runtime.skip_intro", "input.mge.skip_intro", Controls),
    row(
        "Morrowind.ini [General] AllowYesToAll",
        "input.morrowind.yes_to_all",
        Controls,
    ),
    row("Morrowind.ini [General] Subtitles", "input.morrowind.subtitles", Controls),
    row("Morrowind.ini [General] ShowHitFader", "input.morrowind.hit_fader", Controls),
    row("runtime.menu_caching", "input.mge.pause_menus", Controls),
    row("runtime.crosshair_autohide", "input.mge.crosshair_autohide", Controls),
    row("render.messages", "input.mge.messages", Controls),
    row("render.message_timeout_ms", "input.mge.message_duration", Controls),
    // Advanced.
    row("runtime.disabled", "input.mge.disable_mge", Advanced),
    row("runtime.mwse_disabled", "input.mge.disable_mwse", Advanced),
    row(
        "Morrowind.ini [General] DontThreadLoad",
        "input.morrowind.thread_loading",
        Advanced,
    ),
    row(
        "Morrowind.ini [General] Disable Audio",
        "input.morrowind.disable_audio",
        Advanced,
    ),
    // Help.
    row("gui.language", "config.language", Help),
    row("gui.save_on_exit", "save_bar.save_on_exit", Help),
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

/// The settings that "Find a setting" lists for `text`: each row with a page whose label or key
/// holds the text, case ignored. A control that only the Direct3D 9 renderer read is hidden on
/// its page (Q4), so Find skips it too.
pub(crate) fn find(text: &str) -> Vec<&'static SettingLabel> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return Vec::new();
    }
    LABELS
        .iter()
        .filter(|row| row.page.is_some())
        .filter(|row| setting_facts::of(row.key).is_none_or(|fact| fact.renderer != Renderer::Direct3D9))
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

    /// Each setting that the player sets in the GUI (its place is Gui or GuiAndGameMenu) has a
    /// label. A setting only in mgeXE.toml, or only for Direct3D 9, has none.
    #[test]
    fn every_setting_of_the_gui_has_a_label() {
        let in_the_gui = |fact: &&Fact| matches!(fact.place, Place::Gui | Place::GuiAndGameMenu);
        for fact in FACTS.iter().filter(in_the_gui) {
            for key in keys_of(fact.key) {
                assert_english_label(&key);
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
    fn each_page_of_the_table_is_in_the_side_list() {
        for row in LABELS {
            if let Some(page) = row.page {
                assert!(Pane::ALL.contains(&page), "{}", row.key);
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
