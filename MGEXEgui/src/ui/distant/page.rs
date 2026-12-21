//! The pages of the distant land and its looks: Distant land, Water, Light and shadow, and
//! Sky and weather.

use eframe::egui::{self, Align, DragValue, Layout, RichText, Ui};
use mge_config::{
    AutoDistanceMode, DRAW_DISTANCE_RANGE, DistantLandSettings, FAR_STATIC_END_RANGE, FOG_ABOVE_END_RANGE,
    FOG_ABOVE_START_RANGE, FOG_BELOW_END_RANGE, FOG_BELOW_START_RANGE, FOG_INTERIOR_END_RANGE, FOG_INTERIOR_START_RANGE,
    FogSettings, GuiSettings, NEAR_STATIC_END_RANGE, PER_PIXEL_LIGHT_FADE_RADIUS_RANGE, STATIC_MIN_SIZE_RANGE, Settings,
    ToneCurve, VERY_FAR_STATIC_END_RANGE, WaterSettings,
};
use rust_i18n::t;

use crate::{app::GuiApp, config, distant::DistantLandStatus, morrowind_profile::IniSettings, style};

use crate::ui::{
    SPIN_W, caption_row, check_row, combo_index_localized_sized, combo_value_localized_sized, input::light_attenuation_card,
    labeled_row, range_header, range_row, spin_row, spinner_width, split, tooltip, value_field,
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
    manual: bool,
    statics: bool,
    draw_distance: bool,
    fog_above: bool,
    fog_interior: bool,
    reflect_land: bool,
    ripples: bool,
    exponential_fog: bool,
    sun_shadows: bool,
    per_pixel: bool,
    light_fade: bool,
    /// The locale key of the derived values' source while the automatic distances are on.
    derived_from: Option<&'static str>,
}

impl DistantEnablement {
    fn from_settings(settings: &Settings) -> Self {
        let distant = &settings.distant_land;
        let auto_distances = settings.gui.auto_distances;
        let mode = config::auto_distance_mode(settings);
        // Both fog-based modes leave the fog spinners live and derive draw distance from them.
        let by_fog_end = mode.is_some_and(AutoDistanceMode::follows_fog_end);
        let manual = !auto_distances;
        let statics = distant.statics;
        let derived_from = mode.map(|mode| {
            if mode.follows_fog_end() {
                "distant.automatic.derived_from_fog_end"
            } else {
                "distant.automatic.derived_from_draw_distance"
            }
        });
        Self {
            distant_land: distant.enabled,
            water: distant.enabled || distant.water_without_land,
            auto_distances,
            manual,
            statics,
            draw_distance: manual || !by_fog_end,
            fog_above: manual || by_fog_end,
            fog_interior: manual && statics,
            reflect_land: distant.water.reflect_land,
            ripples: distant.water.dynamic_ripples,
            exponential_fog: distant.fog.exponential,
            sun_shadows: distant.shadows.enabled,
            per_pixel: distant.per_pixel_lighting,
            light_fade: distant.per_pixel_lighting && distant.per_pixel_light_fade,
            derived_from,
        }
    }
}

/// The last line of a card with values that the automatic distances set: their source, and a
/// button that turns the automatic distances off, so that the player sets each value.
fn derived_line(ui: &mut Ui, enablement: DistantEnablement, set_by_hand: &mut bool) {
    let Some(source) = enablement.derived_from else {
        return;
    };
    ui.horizontal(|ui| {
        tooltip(
            ui.label(RichText::new(t!(source)).color(style::MUTED)),
            t!("distant.automatic.derived_tip"),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if tooltip(
                ui.small_button(t!("distant.automatic.set_by_hand")),
                t!("distant.automatic.set_by_hand_tip"),
            )
            .clicked()
            {
                *set_by_hand = true;
            }
        });
    });
}

/// A cell-distance spinner. The range constants are the schema's, so a bound
/// can never drift between this control and what `mge-config` will accept.
fn distance(value: &mut f32, range: (f32, f32)) -> DragValue<'_> {
    DragValue::new(value).range(range.0..=range.1).speed(0.1).fixed_decimals(1)
}

fn draw_distance_card(
    ui: &mut Ui,
    settings: &mut DistantLandSettings,
    enablement: DistantEnablement,
    generator_open: bool,
    set_by_hand: &mut bool,
) -> bool {
    let mut open_generator = false;
    style::card(ui, t!("distant.draw_distance.title"), |ui| {
        // On its own row the card is two rows deep like `Automatic distances`
        // opposite, so the two columns start on a common line.
        //
        // Deliberately outside every distant-land enablement gate: you need the
        // generator exactly when distant land is not generated yet, which is
        // also when the rest of the tab is disabled. Disabled while the
        // generator window is open (it is non-modal, so the tab stays readable
        // behind it); the window being open is not the same as a run being in
        // flight.
        if tooltip(
            ui.add_enabled(!generator_open, egui::Button::new(t!("distant.draw_distance.generator"))),
            t!("distant.draw_distance.generator_tip"),
        )
        .clicked()
        {
            open_generator = true;
        }
        // Gate the whole row rather than just the spinner, so the caption
        // greys out with it. The other cards get this from the card-wide
        // `add_enabled_ui`, which this one cannot use because the generator
        // button must stay enabled when distant land is off.
        ui.add_enabled_ui(enablement.distant_land && enablement.draw_distance, |ui| {
            let row = ui.horizontal(|ui| {
                spinner_width(ui, SPIN_W);
                ui.add(distance(&mut settings.draw_distance, DRAW_DISTANCE_RANGE));
                ui.label(t!("distant.draw_distance.cells"));
            });
            tooltip(row.response, t!("distant.draw_distance.distance_tip"));
        });
        // In the fog modes, the draw distance is the derived value of this card.
        if !enablement.draw_distance {
            ui.add_enabled_ui(enablement.distant_land, |ui| derived_line(ui, enablement, set_by_hand));
        }
    });

    open_generator
}

fn water_card(ui: &mut Ui, settings: &mut WaterSettings, enablement: DistantEnablement) {
    style::card_enabled(ui, enablement.water, t!("distant.water.title"), |ui| {
        caption_row(ui, t!("distant.water.reflections").as_ref());
        split(
            ui,
            |ui| {
                tooltip(
                    ui.checkbox(&mut settings.reflect_sky, t!("distant.water.sky")),
                    t!("distant.water.sky_tip"),
                );
                tooltip(
                    ui.checkbox(&mut settings.reflect_land, t!("distant.water.landscape")),
                    t!("distant.water.landscape_tip"),
                );
                tooltip(
                    ui.checkbox(&mut settings.blur_reflections, t!("distant.water.blur_reflections")),
                    t!("distant.water.blur_reflections_tip"),
                );
                tooltip(
                    ui.add_enabled(
                        settings.blur_reflections,
                        egui::Checkbox::new(
                            &mut settings.blur_contact_hardening,
                            t!("distant.water.blur_contact_hardening"),
                        ),
                    ),
                    t!("distant.water.blur_contact_hardening_tip"),
                );
            },
            |ui| {
                tooltip(
                    ui.add_enabled(
                        enablement.reflect_land && enablement.statics,
                        egui::Checkbox::new(&mut settings.reflect_near_statics, t!("distant.water.nearby_statics")),
                    ),
                    t!("distant.water.nearby_statics_tip"),
                );
                tooltip(
                    ui.add_enabled(
                        enablement.statics,
                        egui::Checkbox::new(&mut settings.reflect_interiors, t!("distant.water.interiors")),
                    ),
                    t!("distant.water.interiors_tip"),
                );
            },
        );
        tooltip(
            labeled_row(ui, t!("distant.water.reflection_resolution").as_ref(), |ui| {
                combo_value_localized_sized(
                    ui,
                    "reflection_resolution",
                    &mut settings.reflection_resolution,
                    &config::REFLECTION_RESOLUTION_VALUES,
                    Some(110.0),
                );
            }),
            t!("distant.water.reflection_resolution_tip"),
        );
        ui.separator();
        tooltip(
            ui.checkbox(&mut settings.dynamic_ripples, t!("distant.water.dynamic_ripples")),
            t!("distant.water.dynamic_ripples_tip"),
        );
        tooltip(
            spin_row(
                ui,
                t!("distant.water.wave_height").as_ref(),
                enablement.ripples,
                egui::DragValue::new(&mut settings.wave_height).range(0..=250),
            ),
            t!("distant.water.wave_height_tip"),
        );
        tooltip(
            spin_row(
                ui,
                t!("distant.water.caustics").as_ref(),
                true,
                egui::DragValue::new(&mut settings.caustics_intensity)
                    .range(0..=100)
                    .suffix(" %"),
            ),
            t!("distant.water.caustics_tip"),
        );
        tooltip(
            spin_row(
                ui,
                t!("distant.water.volume_reflection").as_ref(),
                true,
                egui::DragValue::new(&mut settings.volume_reflection_cells)
                    .range(0.0..=64.0)
                    .speed(0.25),
            ),
            t!("distant.water.volume_reflection_tip"),
        );
        caption_row(ui, t!("distant.water.volume_light").as_ref());
        tooltip(
            ui.checkbox(&mut settings.volume_shadows, t!("distant.water.volume_shadows")),
            t!("distant.water.volume_shadows_tip"),
        );
        tooltip(
            ui.checkbox(&mut settings.volume_point_lights, t!("distant.water.volume_point_lights")),
            t!("distant.water.volume_point_lights_tip"),
        );
        tooltip(
            ui.checkbox(&mut settings.volume_caustics, t!("distant.water.volume_caustics")),
            t!("distant.water.volume_caustics_tip"),
        );
    });
}

fn apply_per_pixel_light_attenuation(settings: &mut IniSettings, enabled: bool) {
    let (constant, linear, quadratic) = if enabled { (0.36, 0.0, 3.25) } else { (0.0, 3.0, 0.0) };
    settings.light_constant = constant;
    settings.light_linear = linear;
    settings.light_quadratic = quadratic;
}

fn lighting_and_shadows_card(
    ui: &mut Ui,
    settings: &mut DistantLandSettings,
    tone_curve: &mut ToneCurve,
    ini_settings: &mut IniSettings,
    enablement: DistantEnablement,
) {
    // Only the sun shadows need distant land. The per-pixel light
    // does not: the renderer reads it from its own flag (renderer.rs `per_pixel`, verdict 1074 C1).
    style::card(ui, t!("distant.lighting.title"), |ui| {
        ui.add_enabled_ui(enablement.distant_land, |ui| {
            // The schema stores a resolution; this control offers three.
            let mut detail = SHADOW_RESOLUTIONS
                .iter()
                .rposition(|&resolution| settings.shadows.map_resolution >= resolution)
                .unwrap_or(0);
            let (shadow_checkbox, shadow_combo) = check_row(
                ui,
                &mut settings.shadows.enabled,
                t!("distant.lighting.solar_shadows").as_ref(),
                |ui| {
                    ui.add_enabled_ui(enablement.sun_shadows, |ui| {
                        combo_index_localized_sized(ui, "shadow_map_resolution", &mut detail, SHADOW_DETAIL, Some(110.0))
                    })
                    .inner
                },
            );
            settings.shadows.map_resolution = SHADOW_RESOLUTIONS[detail];
            tooltip(shadow_checkbox, t!("distant.lighting.solar_shadows_tip"));
            if let Some(response) = shadow_combo {
                tooltip(response, t!("distant.lighting.shadow_detail_tip"));
            }
            // The classes that cast sun shadows. With the three off, the renderer makes no
            // shadow map.
            ui.add_enabled_ui(enablement.sun_shadows, |ui| {
                let shadows = &mut settings.shadows;
                let casters = [
                    (&mut shadows.cast_characters, "distant.lighting.cast_characters"),
                    (&mut shadows.cast_objects, "distant.lighting.cast_objects"),
                    (&mut shadows.cast_terrain, "distant.lighting.cast_terrain"),
                ];
                for (on, label) in casters {
                    tooltip(ui.checkbox(on, t!(label)), t!(format!("{label}_tip")));
                }
                let (min, max) = mge_config::SHADOW_ACTOR_DISTANCE_RANGE;
                tooltip(
                    labeled_row(ui, t!("distant.lighting.actor_distance").as_ref(), |ui| {
                        spinner_width(ui, SPIN_W);
                        ui.add_enabled(
                            shadows.cast_characters,
                            DragValue::new(&mut shadows.actor_distance)
                                .range(min..=max)
                                .speed(16.0)
                                .fixed_decimals(0),
                        );
                    }),
                    t!("distant.lighting.actor_distance_tip"),
                );
            });
        });
        if !enablement.distant_land {
            style::hint(ui, t!("distant.lighting.needs_distant_land").as_ref());
        }
        let (per_pixel_checkbox, mode_combo) = check_row(
            ui,
            &mut settings.per_pixel_lighting,
            t!("distant.lighting.per_pixel").as_ref(),
            |ui| {
                ui.add_enabled_ui(enablement.per_pixel, |ui| {
                    combo_value_localized_sized(
                        ui,
                        "ppl_mode",
                        &mut settings.per_pixel_mode,
                        &config::PPL_VALUES,
                        Some(110.0),
                    )
                })
                .inner
            },
        );
        if per_pixel_checkbox.changed() {
            apply_per_pixel_light_attenuation(ini_settings, settings.per_pixel_lighting);
        }
        tooltip(per_pixel_checkbox, t!("distant.lighting.per_pixel_tip"));
        if let Some(response) = mode_combo {
            tooltip(response, t!("distant.lighting.mode_tip"));
        }
        // The fade only exists inside the per-pixel shader, so the whole row
        // follows that checkbox; the multiplier additionally follows its own.
        ui.add_enabled_ui(enablement.per_pixel, |ui| {
            let (fade_checkbox, fade_spinner) = check_row(
                ui,
                &mut settings.per_pixel_light_fade,
                t!("distant.lighting.light_fade").as_ref(),
                |ui| {
                    spinner_width(ui, SPIN_W);
                    ui.add_enabled(
                        enablement.light_fade,
                        DragValue::new(&mut settings.per_pixel_light_fade_radius)
                            .range(PER_PIXEL_LIGHT_FADE_RADIUS_RANGE.0..=PER_PIXEL_LIGHT_FADE_RADIUS_RANGE.1)
                            .speed(0.05)
                            .fixed_decimals(2),
                    )
                },
            );
            tooltip(fade_checkbox, t!("distant.lighting.light_fade_tip"));
            tooltip(fade_spinner, t!("distant.lighting.light_fade_radius_tip"));
            // The curve acts only on the draws that the per-pixel shader lights.
            tooltip(
                labeled_row(ui, t!("distant.lighting.tone_curve").as_ref(), |ui| {
                    combo_value_localized_sized(ui, "tone_curve", tone_curve, &config::TONE_CURVE_VALUES, Some(150.0));
                }),
                t!("distant.lighting.tone_curve_tip"),
            );
        });
    });
}

fn automatic_distances_card(ui: &mut Ui, settings: &mut GuiSettings, enablement: DistantEnablement) {
    style::card_enabled(ui, enablement.distant_land, t!("distant.automatic.title"), |ui| {
        tooltip(
            ui.checkbox(&mut settings.auto_distances, t!("distant.automatic.enabled")),
            t!("distant.automatic.enabled_tip"),
        );
        // The combo indexes by position; the schema stores the same index as a `u8`.
        let mut mode = usize::from(settings.auto_distance_mode);
        ui.add_enabled_ui(enablement.auto_distances, |ui| {
            let width = ui.available_width();
            if let Some(response) =
                combo_index_localized_sized(ui, "auto_distance_mode", &mut mode, AUTO_DISTANCE_MODES, Some(width))
            {
                // A combo cannot carry per-item tooltips, so describe the current mode.
                tooltip(response, t!(AUTO_DISTANCE_MODE_TIPS[mode]));
            }
        });
        settings.auto_distance_mode = mode.min(2) as u8;
    });
}

fn distant_statics_card(
    ui: &mut Ui,
    settings: &mut DistantLandSettings,
    enablement: DistantEnablement,
    status: &DistantLandStatus,
    set_by_hand: &mut bool,
) {
    // The near-static minimum size is baked into the generated data, so the
    // original showed it in a read-only text box rather than a spinner.
    let near_size = status
        .min_static_size
        .map_or_else(|| "—".to_owned(), |size| format!("{size:.0}"));
    style::card_enabled(ui, enablement.distant_land, t!("distant.statics.title"), |ui| {
        // The column captions share the row with the group's own
        // checkbox; as their own row they cost height the tab has
        // no room for.
        ui.horizontal(|ui| {
            tooltip(
                ui.checkbox(&mut settings.statics, t!("distant.statics.enabled")),
                t!("distant.statics.enabled_tip"),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let height = ui.spacing().interact_size.y;
                for caption in [t!("distant.statics.end_distance"), t!("distant.statics.minimum_size")] {
                    ui.add_sized([SPIN_W, height], egui::Label::new(RichText::new(caption).color(style::MUTED)));
                }
            });
        });
        ui.add_enabled_ui(enablement.statics, |ui| {
            tooltip(
                labeled_row(ui, t!("distant.statics.near").as_ref(), |ui| {
                    spinner_width(ui, SPIN_W);
                    ui.add_enabled(
                        enablement.manual,
                        distance(&mut settings.near_static_end, NEAR_STATIC_END_RANGE),
                    );
                    value_field(ui, near_size.as_str(), SPIN_W);
                }),
                t!("distant.statics.near_tip"),
            );
            // Not `range_row`: auto distances leaves the minimum
            // sizes editable while disabling the end distances.
            // Not `labeled_row` either: its right-to-left layout
            // reverses egui's creation-order tab traversal.
            tooltip(
                ui.horizontal(|ui| {
                    ui.label(t!("distant.statics.far").as_ref());
                    let avail = ui.available_width();
                    let needed = SPIN_W * 2.0 + ui.spacing().item_spacing.x;
                    ui.add_space((avail - needed).max(0.0));
                    spinner_width(ui, SPIN_W);
                    ui.add(
                        egui::DragValue::new(&mut settings.far_static_min_size)
                            .range(STATIC_MIN_SIZE_RANGE.0..=STATIC_MIN_SIZE_RANGE.1)
                            .speed(1.0),
                    );
                    ui.add_enabled(
                        enablement.manual,
                        distance(&mut settings.far_static_end, FAR_STATIC_END_RANGE),
                    );
                })
                .response,
                t!("distant.statics.far_tip"),
            );
            tooltip(
                ui.horizontal(|ui| {
                    ui.label(t!("distant.statics.very_far").as_ref());
                    let avail = ui.available_width();
                    let needed = SPIN_W * 2.0 + ui.spacing().item_spacing.x;
                    ui.add_space((avail - needed).max(0.0));
                    spinner_width(ui, SPIN_W);
                    ui.add(
                        egui::DragValue::new(&mut settings.very_far_static_min_size)
                            .range(STATIC_MIN_SIZE_RANGE.0..=STATIC_MIN_SIZE_RANGE.1)
                            .speed(1.0),
                    );
                    ui.add_enabled(
                        enablement.manual,
                        distance(&mut settings.very_far_static_end, VERY_FAR_STATIC_END_RANGE),
                    );
                })
                .response,
                t!("distant.statics.very_far_tip"),
            );
            derived_line(ui, enablement, set_by_hand);
        });
    });
}

fn fog_card(
    ui: &mut Ui,
    settings: &mut FogSettings,
    enablement: DistantEnablement,
    open_weather: &mut bool,
    set_by_hand: &mut bool,
) {
    style::card_enabled(ui, enablement.distant_land, t!("distant.fog.title"), |ui| {
        range_header(ui, t!("distant.fog.start").as_ref(), t!("distant.fog.end").as_ref());
        tooltip(
            range_row(
                ui,
                t!("distant.fog.above_water").as_ref(),
                enablement.fog_above,
                distance(&mut settings.above_water_start, FOG_ABOVE_START_RANGE),
                distance(&mut settings.above_water_end, FOG_ABOVE_END_RANGE),
            ),
            t!("distant.fog.above_water_tip"),
        );
        tooltip(
            range_row(
                ui,
                t!("distant.fog.below_water").as_ref(),
                enablement.manual,
                distance(&mut settings.below_water_start, FOG_BELOW_START_RANGE),
                distance(&mut settings.below_water_end, FOG_BELOW_END_RANGE),
            ),
            t!("distant.fog.below_water_tip"),
        );
        tooltip(
            range_row(
                ui,
                t!("distant.fog.interiors").as_ref(),
                enablement.fog_interior,
                // Two decimals: interior fog starts at fractions of a cell.
                distance(&mut settings.interior_start, FOG_INTERIOR_START_RANGE).fixed_decimals(2),
                distance(&mut settings.interior_end, FOG_INTERIOR_END_RANGE),
            ),
            t!("distant.fog.interiors_tip"),
        );
        derived_line(ui, enablement, set_by_hand);
        ui.separator();
        tooltip(
            ui.checkbox(&mut settings.exponential, t!("distant.fog.exponential").as_ref()),
            t!("distant.fog.exponential_tip"),
        );
        ui.horizontal(|ui| {
            tooltip(
                ui.add_enabled(
                    enablement.exponential_fog,
                    egui::Checkbox::new(&mut settings.atmosphere_scattering, t!("distant.fog.scattering")),
                ),
                t!("distant.fog.scattering_tip"),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if tooltip(
                    ui.button(t!("distant.fog.weather_settings")),
                    t!("distant.fog.weather_settings_tip"),
                )
                .clicked()
                {
                    *open_weather = true;
                }
            });
        });
    });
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

    /// The Distant land page: the switch, the loading, the generator, the distances and the
    /// distant statics.
    pub(crate) fn show_distant_land(&mut self, ui: &mut Ui) {
        // Why an unusable generated set cannot be turned on, carried twice: as
        // a hover tooltip, so the reason is legible before the click, and
        // through `set_error` on the bounced tick.
        let blocked_reason = self.distant_land_blocked_reason();

        // The enabled checkbox stays interactive even when the generated set is
        // unusable: unticking must never be refused, and a bounced tick explains
        // itself through `blocked_reason`.
        ui.horizontal(|ui| {
            let mut response = ui.checkbox(&mut self.settings.mge.distant_land.enabled, t!("distant.enabled"));
            if let Some(blocked_reason) = blocked_reason {
                response = response.on_hover_text(blocked_reason.as_str());
                if response.changed() && self.settings.mge.distant_land.enabled {
                    self.settings.mge.distant_land.enabled = false;
                    self.set_error(blocked_reason);
                }
            } else {
                tooltip(response, t!("distant.enabled_tip"));
            }
            // The water of MGE XE also without distant land: so it is not under the switch.
            tooltip(
                ui.checkbox(
                    &mut self.settings.mge.distant_land.water_without_land,
                    t!("distant.water_without_land"),
                ),
                t!("distant.water_without_land_tip"),
            );
        });
        tooltip(
            ui.add_enabled(
                self.settings.mge.distant_land.enabled,
                egui::Checkbox::new(
                    &mut self.settings.mge.distant_land.automatic_rebuild,
                    t!("distant.auto_rebuild"),
                ),
            ),
            t!("distant.auto_rebuild_tip"),
        );
        tooltip(
            ui.add_enabled(
                self.settings.mge.distant_land.enabled,
                egui::Checkbox::new(&mut self.settings.mge.distant_land.wait_on_load, t!("distant.wait_on_load")),
            ),
            t!("distant.wait_on_load_tip"),
        );
        tooltip(
            ui.add_enabled(
                self.settings.mge.distant_land.enabled,
                egui::Checkbox::new(&mut self.settings.mge.distant_land.render_grass, t!("distant.render_grass")),
            ),
            t!("distant.render_grass_tip"),
        );
        // The looks of the grass of Remiros' Groundcover are a core mod: the helper records the
        // core mods of a start in the last-start file.
        let grass_line = crate::last_start::LastStart::grass_line(self.last_start.as_ref());
        ui.label(egui::RichText::new(grass_line).color(style::MUTED))
            .on_hover_text(t!("distant.grass_core_mod_tip"));
        ui.add_space(6.0);

        // Enable rules, matching the legacy grey-out behaviour:
        //  - auto distances drives the fog and static end distances, but never
        //    the two static minimum sizes, and which of draw distance /
        //    above-water fog is the free variable depends on the radio mode;
        //  - statics gate the interior fog and the two reflection options;
        //  - exponential fog gates the multiplier and scattering.
        let enablement = DistantEnablement::from_settings(&self.settings.mge);

        let mut set_by_hand = false;
        if draw_distance_card(
            ui,
            &mut self.settings.mge.distant_land,
            enablement,
            self.ui.distant.generator.is_some(),
            &mut set_by_hand,
        ) {
            self.open_generator();
        }
        ui.add_space(3.0);
        automatic_distances_card(ui, &mut self.settings.mge.gui, enablement);
        ui.add_space(3.0);
        distant_statics_card(
            ui,
            &mut self.settings.mge.distant_land,
            enablement,
            &self.ui.distant.status,
            &mut set_by_hand,
        );
        crate::setting_facts::next_start_line(ui);

        if set_by_hand {
            // The derived values stay; from now on they are the player's.
            self.settings.mge.gui.auto_distances = false;
        }
        self.derive_distant_settings();
    }

    /// The Water page.
    pub(crate) fn show_water(&mut self, ui: &mut Ui) {
        let enablement = DistantEnablement::from_settings(&self.settings.mge);
        water_card(ui, &mut self.settings.mge.distant_land.water, enablement);
        crate::setting_facts::next_start_line(ui);
    }

    /// The Light and shadow page: MGE XE's light and shadows, then the game's own.
    pub(crate) fn show_light_and_shadow(&mut self, ui: &mut Ui) {
        let enablement = DistantEnablement::from_settings(&self.settings.mge);
        lighting_and_shadows_card(
            ui,
            &mut self.settings.mge.distant_land,
            &mut self.settings.mge.render.tone_curve,
            &mut self.settings.ini,
            enablement,
        );
        ui.add_space(3.0);
        light_attenuation_card(ui, &mut self.settings.ini);
        crate::setting_facts::next_start_line(ui);
    }

    /// The Sky and weather page: the fog and the weathers.
    pub(crate) fn show_sky_and_weather(&mut self, ui: &mut Ui) {
        let enablement = DistantEnablement::from_settings(&self.settings.mge);
        let mut open_weather = false;
        let mut set_by_hand = false;
        fog_card(
            ui,
            &mut self.settings.mge.distant_land.fog,
            enablement,
            &mut open_weather,
            &mut set_by_hand,
        );
        crate::setting_facts::next_start_line(ui);

        if open_weather {
            self.open_weather_settings();
        }
        if set_by_hand {
            // The derived values stay; from now on they are the player's.
            self.settings.mge.gui.auto_distances = false;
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

    /// W336 piece 6: in a fog mode of the automatic distances, the fog card is the source of the
    /// derived distances. An edit on the Sky and weather page sets them in the same frame, as the
    /// Distant land page did when the fog card was on it.
    #[test]
    fn the_sky_and_weather_page_derives_the_distances_in_its_frame() {
        let fixture = crate::snapshots::Fixture::new("sky-derive");
        let ctx = egui::Context::default();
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
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| page.show_sky_and_weather(ui));
        assert_eq!(page.settings.mge, direct.settings.mge);
    }
}
