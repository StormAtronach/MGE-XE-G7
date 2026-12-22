//! The side list of the main window and its pages: the pages are by task, never by file
//! (design A of designs/ui-redesign-2026-11-11.md, W336 piece 6).

use eframe::egui::{self, Align, Grid, Layout, Panel, RichText, TextEdit};
use rust_i18n::t;

use crate::{app::GuiApp, setting_labels, style};

use super::widgets::selectable_label;

/// The width of the side list. The window is this much wider than the five tabs were, so that
/// the cards keep their room.
pub(crate) const SIDE_LIST_W: f32 = 140.0;
/// The height of one entry of the side list.
const ENTRY_H: f32 = 24.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pane {
    /// The generator: the page that the window opens on (D1495).
    DistantLand,
    Display,
    Distances,
    Water,
    LightAndShadow,
    SkyAndWeather,
    Effects,
    Controls,
    ShaderMods,
    Advanced,
    Help,
}

impl Pane {
    /// The pages in the order of the side list.
    pub(crate) const ALL: [Self; 11] = [
        Self::DistantLand,
        Self::Display,
        Self::Distances,
        Self::Water,
        Self::LightAndShadow,
        Self::SkyAndWeather,
        Self::Effects,
        Self::Controls,
        Self::ShaderMods,
        Self::Advanced,
        Self::Help,
    ];

    pub(crate) fn translation_key(self) -> &'static str {
        match self {
            Self::DistantLand => "pages.distant_land",
            Self::Display => "pages.display",
            Self::Distances => "pages.distances",
            Self::Water => "pages.water",
            Self::LightAndShadow => "pages.light_and_shadow",
            Self::SkyAndWeather => "pages.sky_and_weather",
            Self::Effects => "pages.effects",
            Self::Controls => "pages.controls",
            Self::ShaderMods => "pages.shader_mods",
            Self::Advanced => "pages.advanced",
            Self::Help => "pages.help",
        }
    }
}

impl GuiApp {
    pub(crate) fn show_main_ui(&mut self, ui: &mut egui::Ui) {
        Panel::left("side_list")
            .exact_size(SIDE_LIST_W)
            .resizable(false)
            .show_separator_line(true)
            .show(ui, |ui| {
                ui.add_space(6.0);
                ui.add(
                    TextEdit::singleline(&mut self.ui.find)
                        .hint_text(t!("find.hint"))
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                // While the results of Find show, no page is selected.
                let finding = !self.ui.find.trim().is_empty();
                ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                    ui.spacing_mut().interact_size.y = ENTRY_H;
                    ui.spacing_mut().button_padding.x = 10.0;
                    for pane in Pane::ALL {
                        let selected = !finding && self.ui.selected_pane == pane;
                        if selectable_label(ui, selected, t!(pane.translation_key())).clicked() {
                            self.ui.selected_pane = pane;
                            self.ui.find.clear();
                        }
                    }
                });
            });

        let selected_pane = self.ui.selected_pane;
        let finding = !self.ui.find.trim().is_empty();
        // Its Generate button stays in view, so the page scrolls its own part.
        if selected_pane == Pane::DistantLand && !finding {
            self.show_generator(ui);
            return;
        }
        egui::ScrollArea::vertical()
            .content_margin(egui::Margin::symmetric(6, 6))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if finding {
                    self.show_find_results(ui);
                    return;
                }
                match selected_pane {
                    Pane::Display => self.show_display(ui),
                    // Drawn above, with its own scrolling.
                    Pane::DistantLand => {}
                    Pane::Distances => self.show_distances(ui),
                    Pane::Water => self.show_water(ui),
                    Pane::LightAndShadow => self.show_light_and_shadow(ui),
                    Pane::SkyAndWeather => self.show_sky_and_weather(ui),
                    Pane::Effects => self.show_effects(ui),
                    Pane::Controls => self.show_controls(ui),
                    Pane::ShaderMods => self.show_shader_mods(ui),
                    Pane::Advanced => self.show_advanced(ui),
                    Pane::Help => self.show_help(ui),
                }
            });
    }

    /// The settings that match the text of "Find a setting": label, page and key. A click on a
    /// label opens its page.
    fn show_find_results(&mut self, ui: &mut egui::Ui) {
        let rows = setting_labels::find(&self.ui.find);
        let mut opened = None;
        style::card(ui, t!("find.title"), |ui| {
            if rows.is_empty() {
                style::hint(ui, t!("find.none"));
                return;
            }
            Grid::new("find_results").num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
                for row in &rows {
                    let Some(page) = row.page else {
                        continue;
                    };
                    // The look of a side-list entry: the theme's link colour is the card's.
                    if selectable_label(ui, false, row.text())
                        .on_hover_text(t!("find.open_tip"))
                        .clicked()
                    {
                        opened = Some(page);
                    }
                    ui.label(RichText::new(t!(page.translation_key())).color(style::MUTED));
                    ui.label(RichText::new(row.key).color(style::MUTED));
                    ui.end_row();
                }
            });
        });
        if let Some(page) = opened {
            self.ui.selected_pane = page;
            self.ui.find.clear();
        }
    }
}
