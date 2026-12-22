//! The part "PBR textures": the maps of an installed PBR texture set (W755).

use eframe::egui::{self, RichText, Ui};
use mge_config::PbrGreen;
use rust_i18n::t;

use crate::{app::GuiApp, setting_facts, style};

use super::{combo_value_localized_sized, labeled_row, tooltip};

/// One texture set is installed at a time, and its files do not tell its layout.
const LAYOUTS: [(PbrGreen, &str); 2] = [
    (PbrGreen::Roughness, "pbr.roughness"),
    (PbrGreen::Smoothness, "pbr.smoothness"),
];

impl GuiApp {
    pub(crate) fn show_pbr(&mut self, ui: &mut Ui) {
        let render = &mut self.settings.mge.render;
        style::card(ui, t!("pbr.title"), |ui| {
            tooltip(
                ui.checkbox(&mut render.pbr_materials, t!("pbr.materials")),
                t!("pbr.materials_tip"),
            );
            ui.add_enabled_ui(render.pbr_materials, |ui| {
                tooltip(
                    labeled_row(ui, t!("pbr.green").as_ref(), |ui| {
                        combo_value_localized_sized(ui, "pbr_green", &mut render.pbr_green, &LAYOUTS, Some(240.0));
                    }),
                    t!("pbr.green_tip"),
                );
            });
            ui.add(egui::Label::new(RichText::new(t!("pbr.warning")).color(style::WARN)).wrap());
        });
        setting_facts::next_start_line(ui);
    }
}
