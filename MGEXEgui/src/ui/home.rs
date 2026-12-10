//! The Home page: the state of the install and the first-time path (W336 piece 6; the drawing
//! of designs/mgexegui-session-addendum-1-2026-11-29.md section 2). No Launch button (D283).

use eframe::egui::{Button, Color32, Label, RichText, Ui};
use rust_i18n::t;

use crate::{app::GuiApp, distant::PluginChanges, last_start::LastStart, style};

use super::{Pane, widgets::tooltip};

/// The steps of the first-time path, each with its page. The renderer is no step: there is no
/// choice to make (D1217).
const FIRST_TIME_STEPS: [(&str, Pane); 3] = [
    ("home.first_time.display", Pane::Display),
    ("home.first_time.distant_land", Pane::DistantLand),
    ("home.first_time.shader_mods", Pane::ShaderMods),
];

/// The last line of the first-time card. It claims only what the card checks: the distant land
/// (D1217).
fn first_time_last_line(distant_land_blocked: bool) -> &'static str {
    if distant_land_blocked {
        "home.first_time.generate"
    } else {
        "home.first_time.start"
    }
}

impl GuiApp {
    pub(crate) fn show_home(&mut self, ui: &mut Ui) {
        style::card(ui, t!("graphics.renderer.title"), |ui| {
            tooltip(
                ui.label(LastStart::summary(self.last_start.as_ref())),
                t!("graphics.renderer.last_start_tip"),
            );
        });

        ui.add_space(3.0);
        let mut open_generator = false;
        let blocked_reason = self.distant_land_blocked_reason();
        let distant_land_blocked = blocked_reason.is_some();
        style::card(ui, t!("home.distant.title"), |ui| {
            let (state, color) = match blocked_reason {
                Some(reason) => (reason, style::WARN),
                None if self.settings.mge.distant_land.enabled => (t!("home.distant.on").into_owned(), style::TEXT),
                None => (t!("home.distant.off").into_owned(), style::MUTED),
            };
            ui.add(Label::new(RichText::new(state).color(color)).wrap());
            self.show_generation_report(ui);
            open_generator = tooltip(
                ui.add_enabled(
                    self.ui.distant.generator.is_none(),
                    Button::new(t!("distant.draw_distance.generator")),
                ),
                t!("distant.draw_distance.generator_tip"),
            )
            .clicked();
        });
        if open_generator {
            self.open_generator();
        }

        ui.add_space(3.0);
        style::card(ui, t!("home.mods.title"), |ui| {
            ui.label(LastStart::core_mods_line(self.last_start.as_ref()));
        });

        // The first time is until the game starts once with MGE XE: then the last-start file is
        // there.
        if self.last_start.is_none() {
            ui.add_space(3.0);
            first_time_card(ui, &mut self.ui.selected_pane, distant_land_blocked);
        }
    }

    /// The last run: when it was made, from how many plugins, and the plugins added or removed
    /// since and a change of their order. Nothing when the files are not complete: the state
    /// line above says why.
    fn show_generation_report(&self, ui: &mut Ui) {
        let Some(last_run) = &self.ui.distant.status.last_run else {
            return;
        };
        let time_unknown = t!("home.distant.time_unknown");
        let date = last_run.made.as_deref().unwrap_or(&time_unknown);
        let made = match &last_run.plugins {
            Some(plugins) if plugins.len() == 1 => t!("home.distant.made_one", date = date),
            Some(plugins) => t!("home.distant.made_other", date = date, count = plugins.len()),
            None => t!("home.distant.made", date = date),
        };
        ui.label(made);

        let (line, color) = plugin_changes_line(self.ui.distant.plugin_changes.as_ref());
        tooltip(
            ui.add(Label::new(RichText::new(line).color(color)).wrap()),
            t!("home.distant.changes_tip"),
        );
    }
}

/// The line of the plugin changes since the last run, and its colour.
fn plugin_changes_line(changes: Option<&Result<PluginChanges, String>>) -> (String, Color32) {
    let changes = match changes {
        None => return (t!("home.distant.no_plugin_list").into_owned(), style::MUTED),
        Some(Err(error)) => {
            return (
                t!("home.distant.load_order_unreadable", error = error).into_owned(),
                style::WARN,
            );
        }
        Some(Ok(changes)) => *changes,
    };

    let mut parts = Vec::new();
    match changes.added_or_removed {
        0 => {}
        1 => parts.push(t!("home.distant.changed_one")),
        count => parts.push(t!("home.distant.changed_other", count = count)),
    }
    if changes.order_changed {
        parts.push(t!("home.distant.order_changed"));
    }
    if parts.is_empty() {
        (t!("home.distant.unchanged").into_owned(), style::TEXT)
    } else {
        (parts.join(" "), style::WARN)
    }
}

fn first_time_card(ui: &mut Ui, selected_pane: &mut Pane, distant_land_blocked: bool) {
    style::card(ui, t!("home.first_time.title"), |ui| {
        ui.horizontal_wrapped(|ui| {
            for (key, pane) in FIRST_TIME_STEPS {
                if ui.button(t!(key)).clicked() {
                    *selected_pane = pane;
                }
            }
        });
        ui.label(t!(first_time_last_line(distant_land_blocked)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The last line never says to start the game beside a Distant land card that asks for the
    /// generator.
    #[test]
    fn the_set_up_is_complete_only_when_distant_land_asks_for_nothing() {
        assert_eq!(first_time_last_line(true), "home.first_time.generate");
        assert_eq!(first_time_last_line(false), "home.first_time.start");
    }

    #[test]
    fn the_line_of_the_plugin_changes() {
        let line = |changes: Option<Result<PluginChanges, String>>| plugin_changes_line(changes.as_ref());
        let changes = |added_or_removed, order_changed| {
            Some(Ok(PluginChanges {
                added_or_removed,
                order_changed,
            }))
        };

        assert_eq!(line(None).1, style::MUTED);
        assert_eq!(line(Some(Err("no file".to_owned()))).1, style::WARN);
        assert_eq!(line(changes(0, false)).1, style::TEXT);
        assert_eq!(line(changes(1, false)).0, "1 plugin added or removed since then.");
        assert_eq!(
            line(changes(2, true)),
            (
                "2 plugins added or removed since then. The order of the plugins changed since then.".to_owned(),
                style::WARN
            )
        );
    }
}
