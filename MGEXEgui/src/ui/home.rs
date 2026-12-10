//! The Home page: the state of the install and the first-time path (W336 piece 6; the drawing
//! of designs/mgexegui-session-addendum-1-2026-11-29.md section 2). No Launch button (D283).

use eframe::egui::{Button, Label, RichText, Ui};
use rust_i18n::t;

use crate::{
    app::GuiApp,
    last_start::LastStart,
    setting_facts::{FACTS, Renderer},
    style,
};

use super::{Pane, widgets::tooltip};

/// The steps of the first-time path after the renderer, each with its page.
const FIRST_TIME_STEPS: [(&str, Pane); 3] = [
    ("home.first_time.display", Pane::Display),
    ("home.first_time.distant_land", Pane::DistantLand),
    ("home.first_time.mods", Pane::ShaderMods),
];

/// The options that the pages hide because only Direct3D 9 read them.
fn hidden_option_count() -> usize {
    FACTS.iter().filter(|fact| fact.renderer == Renderer::Direct3D9).count()
}

impl GuiApp {
    pub(crate) fn show_home(&mut self, ui: &mut Ui) {
        style::card(ui, t!("graphics.renderer.title"), |ui| {
            tooltip(
                ui.label(LastStart::summary(self.last_start.as_ref())),
                t!("graphics.renderer.last_start_tip"),
            );
            // MGE XE has no Direct3D 9 renderer (W327): the hidden options are not shown on
            // request.
            let hidden = hidden_option_count();
            if hidden > 0 {
                tooltip(
                    ui.label(RichText::new(t!("facts.hidden", count = hidden)).color(style::MUTED)),
                    t!("facts.hidden_tip"),
                );
            }
        });

        ui.add_space(3.0);
        let mut open_generator = false;
        style::card(ui, t!("home.distant.title"), |ui| {
            let (state, color) = match self.distant_land_blocked_reason() {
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
            first_time_card(ui, &mut self.ui.selected_pane);
        }
    }

    /// The report of the last generation. Piece 7 of W336 fills it: the plugins added or removed
    /// since, and a change of their order.
    fn show_generation_report(&self, _ui: &mut Ui) {}
}

fn first_time_card(ui: &mut Ui, selected_pane: &mut Pane) {
    style::card(ui, t!("home.first_time.title"), |ui| {
        ui.horizontal_wrapped(|ui| {
            // The renderer has no choice: there is only wgpu. Its state is the line above.
            tooltip(ui.label(t!("home.first_time.renderer")), t!("home.first_time.renderer_tip"));
            for (key, pane) in FIRST_TIME_STEPS {
                if ui.button(t!(key)).clicked() {
                    *selected_pane = pane;
                }
            }
        });
        ui.label(t!("home.first_time.done"));
    });
}
