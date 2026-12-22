//! The plugins whose grass the distant land has.
//!
//! The list is **filtered**, not complete: it shows what [`super::grass_scan`]
//! classified as groundcover, plus whatever the user has already picked. Keeping the user's own
//! picks in the filter is what lets the heuristic be wrong without the selection
//! vanishing, and it costs no persisted state.
//!
//! A pick here takes the plugin out of the load order (`enforce_grass_wins`), and nothing is
//! picked at first.

use distantland::GenerationSettings;
use eframe::egui::{Button, DragValue, Ui};
use rust_i18n::t;

use crate::{
    style,
    ui::{SPIN_W, spinner_width, tooltip},
};

use super::{
    GeneratorState,
    page::ends,
    plugins::{caption, list_frame},
};

/// The list and its controls.
pub(super) fn column(ui: &mut Ui, generator: &mut GeneratorState, height: f32) {
    // "Classified as groundcover or already picked". The second term keeps a selection visible
    // when the heuristic disagrees with it.
    let visible: Vec<usize> = (0..generator.universe.entries.len())
        .filter(|&index| {
            let entry = &generator.universe.entries[index];
            entry.grass || generator.grass_scan.is_grass(&entry.full_path)
        })
        .collect();

    // Counted against the filtered list, not the whole universe: "3 of
    // 900 selected" says nothing, and the other 897 are not offered here.
    caption(
        ui,
        &t!("generator.grass.title"),
        &t!(
            "generator.grass.selected_count",
            selected = generator.universe.grass_count(),
            total = visible.len()
        ),
    );
    list_frame(ui, "generator_grass_list", height, |ui| rows(ui, generator, &visible));

    let scanning = generator.grass_scan.is_running();
    let mut rescan = false;
    ends(
        ui,
        |ui| density(ui, &mut generator.job.settings),
        |ui| {
            let button = ui.add_enabled(!scanning, Button::new(t!("generator.grass.rescan")));
            rescan = tooltip(button, t!("generator.grass.rescan_tip")).clicked();
        },
    );
    if rescan {
        generator.rescan();
    }
}

/// The amount of the grass, for all plugins of the list. The setting is a `0.0..=1.0` fraction,
/// edited as a percentage. Its texts keep their keys under `generator.statics`, so that the
/// other languages keep their translations.
fn density(ui: &mut Ui, settings: &mut GenerationSettings) {
    ui.label(t!("generator.statics.grass_density"));
    spinner_width(ui, SPIN_W);
    let mut percent = (settings.grass_density * 100.0).round();
    let spinner = DragValue::new(&mut percent)
        .range(0.0..=100.0)
        .speed(1.0)
        .fixed_decimals(0)
        .suffix(" %");
    if tooltip(ui.add(spinner), t!("generator.statics.grass_density_hint")).changed() {
        settings.grass_density = percent / 100.0;
    }
}

/// Always live, also for a plugin of the load order: a pick here takes it out of the load order.
fn rows(ui: &mut Ui, generator: &mut GeneratorState, visible: &[usize]) {
    if visible.is_empty() {
        if generator.grass_scan.is_running() {
            ui.horizontal(|ui| {
                ui.spinner();
                style::hint(ui, t!("generator.grass.scanning"));
            });
        } else {
            // Names the way out: groundcover normally lives outside `Data Files`.
            style::hint(ui, t!("generator.grass.none_found"));
        }
        return;
    }
    let mut changed = false;
    for &index in visible {
        let entry = &mut generator.universe.entries[index];
        let path = entry.full_path.display().to_string();
        changed |= tooltip(ui.checkbox(&mut entry.grass, &entry.file_name), path).changed();
    }
    if changed {
        generator.universe.refresh_enabled();
    }
}
