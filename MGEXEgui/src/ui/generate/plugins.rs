//! The plugins that the distant land is made from, in the game's load order.
//!
//! While the page follows the load order, the list is a read-out of it, and a tick would be
//! lost at the save. The rows carry groundcover annotations from [`super::grass_scan`]: leaving
//! a groundcover plugin in the load order loses most of its placements.

use eframe::egui::{Button, Checkbox, Frame, RichText, ScrollArea, Ui};
use rust_i18n::t;

use crate::{style, ui::tooltip};

use super::{GeneratorState, dirs::PluginDirsEditor, page::ends};

/// The list and its controls. `added` names the plugins that the last run did not have.
pub(super) fn column(ui: &mut Ui, generator: &mut GeneratorState, added: &[String], height: f32) {
    caption(
        ui,
        &t!("generator.plugins.title"),
        &t!(
            "generator.plugins.selected_count",
            selected = generator.universe.enabled_count(),
            total = generator.universe.entries.len()
        ),
    );
    list_frame(ui, "generator_plugin_list", height, |ui| rows(ui, generator, added));

    let mut open_dirs = false;
    ends(
        ui,
        |ui| {
            let mut sync = generator.universe.sync;
            if tooltip(
                ui.checkbox(&mut sync, t!("generator.plugins.auto_sync")),
                t!("generator.plugins.auto_sync_tip"),
            )
            .changed()
            {
                generator.job.auto_sync_plugins = sync;
                generator.universe.set_sync(sync);
            }
        },
        |ui| {
            open_dirs = tooltip(ui.button(t!("generator.dirs.button")), t!("generator.dirs.hint")).clicked();
        },
    );
    if open_dirs {
        generator.dirs_editor = Some(PluginDirsEditor::open(&generator.universe.extra_dirs));
    }
    if !generator.universe.sync {
        ui.horizontal(|ui| {
            if ui.add(Button::new(t!("common.actions.select_all"))).clicked() {
                generator.universe.set_all(true);
            }
            if ui.add(Button::new(t!("common.actions.clear_all"))).clicked() {
                generator.universe.set_all(false);
            }
        });
    }
}

fn rows(ui: &mut Ui, generator: &mut GeneratorState, added: &[String]) {
    if generator.universe.entries.is_empty() {
        style::hint(ui, t!("generator.plugins.none_found"));
        return;
    }
    let sync = generator.universe.sync;
    for entry in &mut generator.universe.entries {
        ui.horizontal(|ui| {
            let path = entry.full_path.display().to_string();
            // A plugin in the grass list stays here as an unticked row that says where it went.
            let checkbox = Checkbox::new(&mut entry.enabled, &entry.file_name);
            tooltip(ui.add_enabled(!sync && !entry.grass, checkbox), path);
            if entry.grass {
                ui.label(RichText::new(t!("generator.plugins.in_grass_list")).color(style::MUTED));
            } else if generator.grass_scan.is_grass(&entry.full_path) {
                tooltip(
                    ui.label(RichText::new(t!("generator.plugins.looks_like_grass")).color(style::WARN)),
                    t!("generator.plugins.looks_like_grass_tip"),
                );
            } else if entry.enabled && added.iter().any(|name| name.eq_ignore_ascii_case(&entry.file_name)) {
                ui.label(RichText::new(t!("generator.plugins.new")).color(style::WARN));
            }
        });
    }
}

/// The name of a list, and its count at the right.
pub(super) fn caption(ui: &mut Ui, title: &str, count: &str) {
    ends(
        ui,
        |ui| {
            ui.label(RichText::new(title).strong());
        },
        |ui| {
            ui.label(RichText::new(count).color(style::MUTED));
        },
    );
}

/// A framed list of `height` that scrolls.
pub(super) fn list_frame(ui: &mut Ui, id: &str, height: f32, rows: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.inactive.bg_stroke)
        .inner_margin(4)
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink([false, false])
                .min_scrolled_height(height)
                .max_height(height)
                .show(ui, rows);
        });
}
