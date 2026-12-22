//! The PBR rows of the card "Quality and speed": the maps of an installed PBR texture set (W755).

use eframe::egui::{self, RichText, Ui};
use mge_config::{PbrGreen, RenderSettings};
use rust_i18n::t;

use crate::style;

use super::{combo_value_localized_sized, labeled_row, tooltip};

/// One texture set is installed at a time, and its files do not tell its layout.
const LAYOUTS: [(PbrGreen, &str); 2] = [
    (PbrGreen::Roughness, "pbr.roughness"),
    (PbrGreen::Smoothness, "pbr.smoothness"),
];

pub(super) fn pbr_rows(ui: &mut Ui, render: &mut RenderSettings) {
    tooltip(
        ui.checkbox(&mut render.pbr_materials, t!("pbr.materials")),
        t!("pbr.materials_tip"),
    );
    if !render.pbr_materials {
        return;
    }
    tooltip(
        labeled_row(ui, t!("pbr.green").as_ref(), |ui| {
            combo_value_localized_sized(ui, "pbr_green", &mut render.pbr_green, &LAYOUTS, Some(200.0));
        }),
        t!("pbr.green_tip"),
    );
    ui.add(egui::Label::new(RichText::new(t!("pbr.warning")).color(style::WARN)).wrap());
}
