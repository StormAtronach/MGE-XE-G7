//! The settings of the generator: the state of the distant land, the plugins beside the grass,
//! the folded advanced options, and Generate, which stays in view under them.

use eframe::egui::{
    Align, Button, CollapsingHeader, Frame, Label, Layout, Margin, Panel, RichText, ScrollArea, Stroke, Ui, vec2,
};
use rust_i18n::t;

use crate::{
    app::GuiApp,
    distant::{LastRun, PluginChanges},
    precheck::{ExistingTree, MSG_NEWER_FORMAT},
    style,
    ui::tooltip,
};

use super::{Act, GeneratorState, advanced, dirs, grass, landscape, plugins, statics};

/// The least height of the two lists. They have it while the advanced options are open;
/// otherwise they fill the page.
const LIST_MIN_H: f32 = 160.0;
/// The width of the coloured edge of the state line.
const STATE_EDGE_W: f32 = 4.0;

impl GuiApp {
    pub(super) fn show_generator_settings(&mut self, ui: &mut Ui, generator: &mut GeneratorState) -> Option<Act> {
        let act = generate_footer(ui, generator);
        let page_height = ui.available_height();
        ScrollArea::vertical()
            .id_salt("generator_page")
            .content_margin(Margin::symmetric(6, 6))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let top = ui.cursor().top();
                self.state_line(ui, generator.existing);
                ui.add_space(4.0);

                // Under the lists: their row of controls, and the header of the advanced options.
                let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
                let captions = ui.cursor().top() - top + row;
                let rows_below = if generator.universe.sync { 2.0 } else { 3.0 };
                let list_height = if generator.advanced_open {
                    LIST_MIN_H
                } else {
                    (page_height - captions - rows_below * row - 24.0).max(LIST_MIN_H)
                };
                let added = match &self.ui.distant.plugin_changes {
                    Some(Ok(changes)) => changes.added.as_slice(),
                    _ => &[],
                };
                style::columns(ui, |columns| {
                    let layout = Layout::top_down(Align::Min);
                    columns[0].with_layout(layout, |ui| plugins::column(ui, generator, added, list_height));
                    columns[1].with_layout(layout, |ui| grass::column(ui, generator, list_height));
                });
                ui.add_space(4.0);
                self.advanced_options(ui, generator);
            });
        dirs::dialog(ui, generator);
        act
    }

    /// One line for the state of the distant land: missing, out of date or ready, and when it
    /// was made. "What changed?" names the plugins.
    fn state_line(&self, ui: &mut Ui, existing: ExistingTree) {
        let status = &self.ui.distant.status;
        let changes = self.ui.distant.plugin_changes.as_ref();
        let made = status.last_run.as_ref().map(made_line);
        let (color, title, text) = if existing == ExistingTree::RefuseNewer {
            (style::BAD, "generator.state.blocked", t!(MSG_NEWER_FORMAT).into_owned())
        } else if status.version.is_none() {
            (
                style::WARN,
                "generator.state.none",
                t!("generator.state.none_hint").into_owned(),
            )
        } else if let Some(reason) = self.distant_land_blocked_reason() {
            (style::WARN, "generator.state.missing", reason)
        } else {
            let made = made.unwrap_or_default();
            match changes {
                Some(Err(error)) => (
                    style::WARN,
                    "generator.state.unknown",
                    t!("generator.state.load_order_unreadable", error = error).into_owned(),
                ),
                Some(Ok(changes)) if !changes.is_empty() => (
                    style::WARN,
                    "generator.state.out_of_date",
                    format!("{made} {}", changes_line(changes)),
                ),
                Some(Ok(_)) if self.settings.mge.distant_land.enabled => (style::GOOD, "generator.state.ready", made),
                Some(Ok(_)) => (style::MUTED, "generator.state.ready_off", made),
                None => (
                    style::MUTED,
                    "generator.state.unknown",
                    format!("{made} {}", t!("generator.state.no_plugin_list")),
                ),
            }
        };

        let frame = Frame::new()
            .fill(style::CARD)
            .inner_margin(Margin {
                left: 12,
                right: 8,
                top: 6,
                bottom: 6,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(Ok(changes)) = changes
                            && !changes.is_empty()
                        {
                            ui.menu_button(t!("generator.state.what_changed"), |ui| changed_plugins(ui, changes));
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
                            ui.label(RichText::new(t!(title)).color(color).strong());
                            tooltip(ui.add(Label::new(text).wrap()), t!("generator.state.changes_tip"));
                        });
                    });
                });
            });
        let mut edge = frame.response.rect;
        edge.set_width(STATE_EDGE_W);
        ui.painter().rect_filled(edge, 0.0, color);
    }

    fn advanced_options(&mut self, ui: &mut Ui, generator: &mut GeneratorState) {
        let header = CollapsingHeader::new(style::title(t!("generator.options.title")))
            .id_salt("generator_advanced_options")
            .open(Some(generator.advanced_open))
            .show_unindented(ui, |ui| {
                ui.add_space(2.0);
                self.rebuild_card(ui, &mut generator.force_rebuild);
                ui.add_space(style::CARD_GAP);
                landscape::section(ui, generator);
                ui.add_space(style::CARD_GAP);
                statics::section(ui, generator);
                ui.add_space(style::CARD_GAP);
                advanced::section(ui, generator);
            })
            .header_response;
        if tooltip(header, t!("generator.options.tip")).clicked() {
            generator.advanced_open = !generator.advanced_open;
        }
    }

    /// When the distant land is made again: in full by the next run, and at the start of the
    /// game. The last two are settings of the game.
    fn rebuild_card(&mut self, ui: &mut Ui, force_rebuild: &mut bool) {
        let settings = &mut self.settings.mge.distant_land;
        style::card(ui, t!("generator.options.rebuild"), |ui| {
            tooltip(
                ui.checkbox(force_rebuild, t!("generator.actions.force_rebuild")),
                t!("generator.actions.force_rebuild_tip"),
            );
            tooltip(
                ui.checkbox(&mut settings.automatic_rebuild, t!("distant.auto_rebuild")),
                t!("distant.auto_rebuild_tip"),
            );
            tooltip(
                ui.checkbox(&mut settings.wait_on_load, t!("distant.wait_on_load")),
                t!("distant.wait_on_load_tip"),
            );
        });
    }
}

/// Generate, the reason of a refused one, and what to do first.
fn generate_footer(ui: &mut Ui, generator: &GeneratorState) -> Option<Act> {
    let mut act = None;
    Panel::bottom("generator_footer").show_separator_line(true).show(ui, |ui| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = Button::new(RichText::new(t!("generator.actions.generate")).strong().color(style::TEXT))
                    .fill(style::GO)
                    .stroke(Stroke::new(1.0, style::GOOD))
                    .min_size(vec2(116.0, 34.0));
                if ui
                    .add_enabled(generator.existing != ExistingTree::RefuseNewer, button)
                    .clicked()
                {
                    act = Some(Act::Generate);
                }
                let (text, color) = if !generator.error.is_empty() {
                    (generator.error.clone(), style::BAD)
                } else if !generator.notice.is_empty() {
                    (generator.notice.clone(), style::TEXT)
                } else {
                    (t!("generator.actions.game_closed").into_owned(), style::MUTED)
                };
                ui.with_layout(Layout::left_to_right(Align::Center).with_main_wrap(true), |ui| {
                    ui.add(Label::new(RichText::new(text).color(color)).wrap());
                });
            });
        });
        ui.add_space(4.0);
    });
    act
}

/// When the last run made the distant land, and from how many plugins.
fn made_line(run: &LastRun) -> String {
    let time_unknown = t!("generator.state.time_unknown");
    let date = run.made.as_deref().unwrap_or(&time_unknown);
    match &run.plugins {
        Some(plugins) if plugins.len() == 1 => t!("generator.state.made_one", date = date),
        Some(plugins) => t!("generator.state.made_other", date = date, count = plugins.len()),
        None => t!("generator.state.made", date = date),
    }
    .into_owned()
}

/// How many plugins changed since the last run, and a change of their order.
fn changes_line(changes: &PluginChanges) -> String {
    let mut parts = Vec::new();
    match changes.added.len() + changes.removed.len() {
        0 => {}
        1 => parts.push(t!("generator.state.changed_one")),
        count => parts.push(t!("generator.state.changed_other", count = count)),
    }
    if changes.order_changed {
        parts.push(t!("generator.state.order_changed"));
    }
    parts.join(" ")
}

/// The list of "What changed?".
fn changed_plugins(ui: &mut Ui, changes: &PluginChanges) {
    ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
        for (key, names) in [
            ("generator.state.added", &changes.added),
            ("generator.state.removed", &changes.removed),
        ] {
            if names.is_empty() {
                continue;
            }
            ui.label(RichText::new(t!(key)).strong());
            for name in names {
                ui.label(name);
            }
        }
        if changes.order_changed {
            ui.label(t!("generator.state.order_changed"));
        }
    });
}

/// Two controls in one row: the first at the left, the second at the right edge.
pub(super) fn ends(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        left(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_of_the_plugin_changes() {
        rust_i18n::set_locale("en");
        let names = |count: usize| (0..count).map(|index| format!("{index}.esp")).collect::<Vec<_>>();
        let line = |added, removed, order_changed| {
            changes_line(&PluginChanges {
                added: names(added),
                removed: names(removed),
                order_changed,
            })
        };

        assert_eq!(line(1, 0, false), "1 plugin added or removed since then.");
        assert_eq!(line(0, 0, true), "The plugin order has changed since then.");
        assert_eq!(
            line(1, 1, true),
            "2 plugins added or removed since then. The plugin order has changed since then."
        );
    }
}
