//! The cards "Quality and speed" and "Distant land and water" of the Settings page. The look is
//! tuned in the game (D1494).

use eframe::egui::{self, DragValue, RichText, Ui};
use mge_config::{
    AntiAliasing, AutoDistanceMode, DRAW_DISTANCE_RANGE, GuiSettings, STATIC_MIN_SIZE_RANGE, Settings, ShadowSettings,
};
use rust_i18n::t;

use crate::{
    app::GuiApp,
    config::{self, AA_VALUES, ANISO_VALUES},
    last_start::LastStart,
    morrowind_profile::IniSettings,
    style,
};

use crate::ui::{
    check_row, combo_index_localized_sized, combo_value_localized_sized,
    graphics::{CONTROL_W, setting_row},
    pbr::pbr_rows,
    spinner_width, tooltip,
};

// Display-only labels; both settings are persisted by index/enum rather than caption.
const SHADOW_DETAIL: [&str; 3] = [
    "distant.lighting.medium_detail",
    "distant.lighting.high_detail",
    "distant.lighting.very_high_detail",
];
/// The map resolution of each entry of [`SHADOW_DETAIL`].
const SHADOW_RESOLUTIONS: [u32; 3] = [1024, 2048, 4096];

// Index is `gui.auto_distance_mode`; the two arrays must stay in step.
const AUTO_DISTANCE_MODES: [&str; 3] = [
    "distant.automatic.by_draw_distance",
    "distant.automatic.by_fog_end",
    "distant.automatic.by_no_pop",
];
const AUTO_DISTANCE_MODE_TIPS: [&str; 3] = [
    "distant.automatic.by_draw_distance_tip",
    "distant.automatic.by_fog_end_tip",
    "distant.automatic.by_no_pop_tip",
];

#[derive(Clone, Copy)]
struct DistantEnablement {
    distant_land: bool,
    /// MGE XE draws its water with distant land, or alone (renderer.rs `water_on`).
    water: bool,
    auto_distances: bool,
    /// The two fog rules of the automatic distances set the draw distance.
    draw_distance: bool,
    statics: bool,
}

impl DistantEnablement {
    fn from_settings(settings: &Settings) -> Self {
        let distant = &settings.distant_land;
        Self {
            distant_land: distant.enabled,
            water: distant.enabled || distant.water_without_land,
            auto_distances: settings.gui.auto_distances,
            draw_distance: !config::auto_distance_mode(settings).is_some_and(AutoDistanceMode::follows_fog_end),
            statics: distant.statics,
        }
    }
}

/// The switch and the rule of the automatic distances. The game's menu follows the rule too.
fn automatic_distances_row(ui: &mut Ui, settings: &mut GuiSettings, enablement: DistantEnablement) {
    // The combo indexes by position; the schema stores the same index as a `u8`.
    let mut mode = usize::from(settings.auto_distance_mode).min(AUTO_DISTANCE_MODES.len() - 1);
    let (checkbox, combo) = check_row(
        ui,
        &mut settings.auto_distances,
        t!("distant.automatic.enabled").as_ref(),
        |ui| {
            ui.add_enabled_ui(enablement.auto_distances, |ui| {
                combo_index_localized_sized(ui, "auto_distance_mode", &mut mode, AUTO_DISTANCE_MODES, Some(CONTROL_W))
            })
            .inner
        },
    );
    settings.auto_distance_mode = mode as u8;
    tooltip(checkbox, t!("distant.automatic.enabled_tip"));
    if let Some(combo) = combo {
        // A combo cannot carry per-item tooltips, so describe the current mode.
        tooltip(combo, t!(AUTO_DISTANCE_MODE_TIPS[mode]));
    }
}

/// A cell-distance spinner. The range constants are the schema's, so a bound
/// can never drift between this control and what `mge-config` will accept.
fn distance(value: &mut f32, range: (f32, f32)) -> DragValue<'_> {
    DragValue::new(value).range(range.0..=range.1).speed(0.1).fixed_decimals(1)
}

fn apply_per_pixel_light_attenuation(settings: &mut IniSettings, enabled: bool) {
    let (constant, linear, quadratic) = if enabled { (0.36, 0.0, 3.25) } else { (0.0, 3.0, 0.0) };
    settings.light_constant = constant;
    settings.light_linear = linear;
    settings.light_quadratic = quadratic;
}

/// The sun shadows and the size of their maps.
fn shadow_row(ui: &mut Ui, shadows: &mut ShadowSettings) {
    // The schema stores a resolution; this control offers three.
    let shown = SHADOW_RESOLUTIONS
        .iter()
        .rposition(|&resolution| shadows.map_resolution >= resolution)
        .unwrap_or(0);
    let mut detail = shown;
    let live = shadows.enabled;
    let (checkbox, combo) = check_row(
        ui,
        &mut shadows.enabled,
        t!("distant.lighting.solar_shadows").as_ref(),
        |ui| {
            ui.add_enabled_ui(live, |ui| {
                combo_index_localized_sized(ui, "shadow_map_resolution", &mut detail, SHADOW_DETAIL, Some(CONTROL_W))
            })
            .inner
        },
    );
    if detail != shown {
        shadows.map_resolution = SHADOW_RESOLUTIONS[detail];
    }
    tooltip(checkbox, t!("distant.lighting.solar_shadows_tip"));
    if let Some(combo) = combo {
        tooltip(combo, t!("distant.lighting.shadow_detail_tip"));
    }
}

impl GuiApp {
    /// Why the generated distant land cannot be used; `None` when it is complete.
    pub(crate) fn distant_land_blocked_reason(&self) -> Option<String> {
        let status = &self.ui.distant.status;
        if status.complete {
            return None;
        }
        let count = status.missing.len();
        let items = status.missing.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let key = match (status.supported_version, status.version, count) {
            (false, Some(_), 0) => "distant.blocked.format",
            (false, Some(_), 1) => "distant.blocked.format_missing_one",
            (false, Some(_), _) => "distant.blocked.format_missing_other",
            (false, None, 0) => "distant.blocked.not_found",
            (false, None, 1) => "distant.blocked.not_found_missing_one",
            (false, None, _) => "distant.blocked.not_found_missing_other",
            (true, _, 1) => "distant.blocked.missing_one",
            (true, _, _) => "distant.blocked.missing_other",
        };
        Some(
            t!(
                key,
                version = status.version.unwrap_or_default(),
                count = count,
                items = items
            )
            .into_owned(),
        )
    }

    /// The card "Quality and speed" of the Settings page: the choices for the whole picture that
    /// cost speed (D1494).
    pub(crate) fn show_quality(&mut self, ui: &mut Ui) {
        let ini = &mut self.settings.ini;
        let Settings {
            graphics,
            distant_land,
            render,
            ..
        } = &mut self.settings.mge;
        let per_pixel = distant_land.per_pixel_lighting;
        style::card(ui, t!("graphics.quality.title"), |ui| {
            setting_row(
                ui,
                "graphics.display.antialiasing",
                "graphics.display.antialiasing_tip",
                |ui| {
                    combo_value_localized_sized(ui, "anti_alias", &mut graphics.anti_aliasing, &AA_VALUES, Some(CONTROL_W));
                },
            );
            // Alpha to coverage needs the samples of the anti-aliasing.
            tooltip(
                ui.add_enabled(
                    graphics.anti_aliasing != AntiAliasing::None,
                    egui::Checkbox::new(
                        &mut graphics.transparency_antialiasing,
                        t!("graphics.display.transparency_antialiasing"),
                    ),
                ),
                t!("graphics.display.transparency_antialiasing_tip"),
            );
            setting_row(
                ui,
                "graphics.display.anisotropic_filtering",
                "graphics.display.anisotropic_filtering_tip",
                |ui| {
                    combo_value_localized_sized(ui, "anisotropy", &mut graphics.anisotropy, &ANISO_VALUES, Some(CONTROL_W));
                },
            );
            let ppl = &mut distant_land.per_pixel_lighting;
            let mode = &mut distant_land.per_pixel_mode;
            let (checkbox, combo) = check_row(ui, ppl, t!("distant.lighting.per_pixel").as_ref(), |ui| {
                ui.add_enabled_ui(per_pixel, |ui| {
                    combo_value_localized_sized(ui, "ppl_mode", mode, &config::PPL_VALUES, Some(CONTROL_W))
                })
                .inner
            });
            if checkbox.changed() {
                apply_per_pixel_light_attenuation(ini, *ppl);
            }
            tooltip(checkbox, t!("distant.lighting.per_pixel_tip"));
            if let Some(combo) = combo {
                tooltip(combo, t!("distant.lighting.mode_tip"));
            }
            pbr_rows(ui, render);
        });
    }

    /// The card "Distant land and water" of the Settings page: how far the game draws, and the
    /// shadows and the water that come with it.
    pub(crate) fn show_distance(&mut self, ui: &mut Ui) {
        // Why an unusable generated set cannot be turned on, carried twice: as
        // a hover tooltip, so the reason is legible before the click, and
        // through `set_error` on the bounced tick.
        let blocked_reason = self.distant_land_blocked_reason();
        let mut refused = false;
        // The looks of the grass of Remiros' Groundcover are a core mod: the helper records the
        // core mods of a start in the last-start file.
        let grass_line = LastStart::grass_line(self.last_start.as_ref());
        let enablement = DistantEnablement::from_settings(&self.settings.mge);
        let Settings { distant_land, gui, .. } = &mut self.settings.mge;
        style::card(ui, t!("graphics.distance.title"), |ui| {
            style::group(ui, t!("graphics.groups.distance"));
            // The enabled checkbox stays interactive even when the generated set is
            // unusable: unticking must never be refused, and a bounced tick explains
            // itself through `blocked_reason`.
            let switch = ui.checkbox(&mut distant_land.enabled, t!("distant.enabled"));
            if let Some(reason) = &blocked_reason {
                refused = switch.on_hover_text(reason.as_str()).changed() && distant_land.enabled;
                distant_land.enabled &= !refused;
            } else {
                tooltip(switch, t!("distant.enabled_tip"));
            }
            ui.add_enabled_ui(enablement.distant_land, |ui| {
                setting_row(
                    ui,
                    "distant.draw_distance.cells",
                    "distant.draw_distance.distance_tip",
                    |ui| {
                        spinner_width(ui, CONTROL_W);
                        ui.add_enabled(
                            enablement.draw_distance,
                            distance(&mut distant_land.draw_distance, DRAW_DISTANCE_RANGE),
                        );
                    },
                );
                automatic_distances_row(ui, gui, enablement);
                style::group(ui, t!("graphics.groups.objects"));
                tooltip(
                    ui.checkbox(&mut distant_land.statics, t!("distant.statics.enabled")),
                    t!("distant.statics.enabled_tip"),
                );
                // The sizes choose the objects of the far tiers, so they cost speed; the ends
                // are in the game's menu.
                ui.add_enabled_ui(enablement.statics, |ui| {
                    for (size, label, tip) in [
                        (
                            &mut distant_land.far_static_min_size,
                            "setting.far_static_min_size",
                            "distant.statics.far_tip",
                        ),
                        (
                            &mut distant_land.very_far_static_min_size,
                            "setting.very_far_static_min_size",
                            "distant.statics.very_far_tip",
                        ),
                    ] {
                        setting_row(ui, label, tip, |ui| {
                            spinner_width(ui, CONTROL_W);
                            ui.add(
                                DragValue::new(size)
                                    .range(STATIC_MIN_SIZE_RANGE.0..=STATIC_MIN_SIZE_RANGE.1)
                                    .speed(1.0),
                            );
                        });
                    }
                });
                tooltip(
                    ui.checkbox(&mut distant_land.render_grass, t!("distant.render_grass")),
                    t!("distant.render_grass_tip"),
                );
                tooltip(
                    ui.label(RichText::new(grass_line).color(style::MUTED)),
                    t!("distant.grass_core_mod_tip"),
                );
                style::group(ui, t!("graphics.groups.shadows"));
                shadow_row(ui, &mut distant_land.shadows);
            });
            style::group(ui, t!("graphics.groups.water"));
            if !distant_land.enabled {
                // The water of MGE XE also without distant land.
                tooltip(
                    ui.checkbox(&mut distant_land.water_without_land, t!("distant.water_without_land")),
                    t!("distant.water_without_land_tip"),
                );
            }
            ui.add_enabled_ui(enablement.water, |ui| {
                setting_row(
                    ui,
                    "distant.water.reflection_resolution",
                    "distant.water.reflection_resolution_tip",
                    |ui| {
                        combo_value_localized_sized(
                            ui,
                            "reflection_resolution",
                            &mut distant_land.water.reflection_resolution,
                            &config::REFLECTION_RESOLUTION_VALUES,
                            Some(CONTROL_W),
                        );
                    },
                );
            });
        });
        if refused && let Some(reason) = blocked_reason {
            self.set_error(reason);
        }
        self.derive_distant_settings();
    }

    /// Sets the distant-land values that follow from other settings: the automatic distances
    /// and fog, and the scattering tick. The page calls it after each edit; each load calls it
    /// too (`sync_derived_settings`), so that these values are no unsaved change of the player.
    pub(crate) fn derive_distant_settings(&mut self) {
        if !self.settings.mge.distant_land.fog.exponential {
            // Clear scattering along with the fog mode rather than leaving a
            // disabled tick behind.
            self.settings.mge.distant_land.fog.atmosphere_scattering = false;
        }
        config::update_auto_distances(&mut self.settings.mge, self.ui.distant.status.min_static_size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_pixel_lighting_toggle_applies_matching_attenuation() {
        let mut settings = IniSettings::default();

        apply_per_pixel_light_attenuation(&mut settings, true);
        assert_eq!(
            (settings.light_constant, settings.light_linear, settings.light_quadratic),
            (0.36, 0.0, 3.25)
        );

        apply_per_pixel_light_attenuation(&mut settings, false);
        assert_eq!(
            (settings.light_constant, settings.light_linear, settings.light_quadratic),
            (0.0, 3.0, 0.0)
        );
    }

    /// The Settings page derives the distances in the frame of an edit: here from the fog end, as
    /// the game's menu saved it.
    #[test]
    fn the_settings_page_derives_the_distances_in_its_frame() {
        let fixture = crate::snapshots::Fixture::new("quality-derive");
        let ctx = egui::Context::default();
        style::install(&ctx);
        let edit = |app: &mut GuiApp| {
            app.settings.mge.gui.auto_distances = true;
            app.settings.mge.gui.auto_distance_mode = 1;
            app.settings.mge.distant_land.fog.above_water_end += 2.0;
        };
        let mut direct = fixture.app(&ctx);
        let draw_distance_before = direct.settings.mge.distant_land.draw_distance;
        edit(&mut direct);
        direct.derive_distant_settings();
        // The null: the edit moves the draw distance, so the page's frame has a change to make.
        assert_ne!(direct.settings.mge.distant_land.draw_distance, draw_distance_before);

        let mut page = fixture.app(&ctx);
        edit(&mut page);
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| page.show_distance(ui));
        assert_eq!(page.settings.mge, direct.settings.mge);
    }
}
