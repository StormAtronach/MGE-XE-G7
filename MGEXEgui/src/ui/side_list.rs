//! The side list of the main window and its pages: the pages are by task, never by file
//! (design A of designs/ui-redesign-2026-11-11.md, W336 piece 6).

use eframe::egui::{self, Align, Layout, Panel};
use rust_i18n::t;

use crate::app::GuiApp;

use super::widgets::selectable_value;

/// The width of the side list. The window is this much wider than the five tabs were, so that
/// the cards keep their room.
pub(crate) const SIDE_LIST_W: f32 = 140.0;
/// The height of one entry of the side list.
const ENTRY_H: f32 = 24.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Pane {
    Home,
    Display,
    DistantLand,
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
        Self::Home,
        Self::Display,
        Self::DistantLand,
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
            Self::Home => "pages.home",
            Self::Display => "pages.display",
            Self::DistantLand => "pages.distant_land",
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
                ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                    ui.spacing_mut().interact_size.y = ENTRY_H;
                    ui.spacing_mut().button_padding.x = 10.0;
                    for pane in Pane::ALL {
                        selectable_value(ui, &mut self.ui.selected_pane, pane, t!(pane.translation_key()));
                    }
                });
            });

        let selected_pane = self.ui.selected_pane;
        egui::ScrollArea::vertical()
            .content_margin(egui::Margin::symmetric(6, 6))
            .auto_shrink([false, false])
            .show(ui, |ui| match selected_pane {
                Pane::Home => self.show_home(ui),
                Pane::Display => self.show_display(ui),
                Pane::DistantLand => self.show_distant_land(ui),
                Pane::Water => self.show_water(ui),
                Pane::LightAndShadow => self.show_light_and_shadow(ui),
                Pane::SkyAndWeather => self.show_sky_and_weather(ui),
                Pane::Effects => self.show_effects(ui),
                Pane::Controls => self.show_controls(ui),
                Pane::ShaderMods => self.show_shader_mods(ui),
                Pane::Advanced => self.show_advanced(ui),
                Pane::Help => self.show_help(ui),
            });
    }
}
