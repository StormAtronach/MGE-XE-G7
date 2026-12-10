//! The save bar under every tab and the question at a close with changes (W336 piece 3).

use std::time::{Duration, Instant};

use eframe::egui::{Align, Button, Context, Id, Label, Layout, Modal, Panel, RichText, Ui, ViewportCommand};
use rust_i18n::t;

use crate::{
    app::{CloseAction, GuiApp, close_action},
    platform, style,
};

/// The height of the save bar. main.rs makes the window this much taller, so that the tabs
/// keep their room.
pub(crate) const SAVE_BAR_HEIGHT: f32 = 30.0;
/// How many changed settings the bar names before "and N more".
const NAMED_CHANGES: usize = 3;
/// The width of the close question, the width of the About modal.
const QUESTION_W: f32 = 370.0;
const BUTTON_W: f32 = 85.0;
/// How long a check for a running game stays good. The check reads the process list, which
/// is too slow for each frame.
const GAME_CHECK_LIFETIME: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct SaveBarState {
    /// The close question is open.
    pub(crate) close_question: bool,
    /// The player answered the close question: the next close goes through.
    pub(crate) close_confirmed: bool,
    game_check: Option<(Instant, bool)>,
}

#[derive(Clone, Copy)]
enum CloseAnswer {
    Save,
    DontSave,
    Cancel,
}

/// "Not saved (5): a, b, c and 2 more".
pub(crate) fn change_summary(changes: &[String]) -> String {
    let named = changes
        .iter()
        .take(NAMED_CHANGES)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let names = if changes.len() > NAMED_CHANGES {
        t!("save_bar.more", names = named, count = changes.len() - NAMED_CHANGES).into_owned()
    } else {
        named
    };
    t!("save_bar.not_saved", count = changes.len(), names = names).into_owned()
}

impl GuiApp {
    /// Whether Morrowind runs, from a check of the last second.
    pub(crate) fn game_running(&mut self) -> bool {
        let now = Instant::now();
        match self.ui.save_bar.game_check {
            Some((checked, running)) if now.duration_since(checked) < GAME_CHECK_LIFETIME => running,
            _ => {
                let running = platform::morrowind_is_running();
                self.ui.save_bar.game_check = Some((now, running));
                running
            }
        }
    }

    pub(crate) fn show_save_bar(&mut self, ui: &mut Ui) {
        let changes = self.unsaved_changes();
        let game_running = !changes.is_empty() && self.game_running();
        let mut save = false;
        let mut undo = false;

        Panel::bottom("save_bar")
            .exact_size(SAVE_BAR_HEIGHT)
            .show_separator_line(true)
            .show(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let save_button = ui.add_enabled(
                        !changes.is_empty() && !game_running,
                        Button::new(t!("common.actions.save")).min_size([BUTTON_W, 0.0].into()),
                    );
                    save = save_button
                        .on_hover_text(t!("save_bar.save_tip"))
                        .on_disabled_hover_text(if game_running {
                            t!("save_bar.game_running")
                        } else {
                            t!("save_bar.all_saved")
                        })
                        .clicked();
                    undo = ui
                        .add_enabled(
                            !changes.is_empty(),
                            Button::new(t!("save_bar.undo")).min_size([BUTTON_W, 0.0].into()),
                        )
                        .on_hover_text(t!("save_bar.undo_tip"))
                        .clicked();

                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        if changes.is_empty() {
                            ui.label(RichText::new(t!("save_bar.all_saved")).color(style::MUTED));
                        } else {
                            let color = if game_running { style::WARN } else { style::TEXT };
                            ui.add(Label::new(RichText::new(change_summary(&changes)).color(color)).truncate())
                                .on_hover_text(changes.join("\n"));
                        }
                    });
                });
            });

        if save {
            self.save_now();
        } else if undo {
            self.undo_changes();
        }
    }

    /// The owner's close rule: a close with changes asks Save, Don't save or Cancel.
    pub(crate) fn handle_close_request(&mut self, ctx: &Context) {
        if self.ui.save_bar.close_confirmed || !ctx.input(|input| input.viewport().close_requested()) {
            return;
        }
        let has_changes = !self.unsaved_changes().is_empty();
        if has_changes {
            // A fresh check: the answer decides whether Save is on.
            self.ui.save_bar.game_check = None;
        }
        let game_running = has_changes && self.game_running();
        if let CloseAction::Ask { .. } = close_action(has_changes, game_running) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.ui.save_bar.close_question = true;
        }
    }

    pub(crate) fn show_close_question(&mut self, ctx: &Context) {
        if !self.ui.save_bar.close_question {
            return;
        }
        let changes = self.unsaved_changes();
        let save_allowed = match close_action(!changes.is_empty(), self.game_running()) {
            CloseAction::Close => true,
            CloseAction::Ask { save_allowed } => save_allowed,
        };
        let mut answer = None;

        let response = Modal::new(Id::new("close_question")).show(ctx, |ui| {
            ui.set_width(QUESTION_W);
            ui.label(RichText::new(t!("save_bar.close_title")).strong());
            ui.add_space(6.0);
            ui.add(Label::new(change_summary(&changes)).wrap());
            if !save_allowed {
                ui.add_space(4.0);
                ui.label(RichText::new(t!("save_bar.game_running")).color(style::WARN));
            }
            ui.add_space(10.0);
            let height = ui.spacing().interact_size.y;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_sized([BUTTON_W, height], Button::new(t!("common.actions.cancel")))
                        .clicked()
                    {
                        answer = Some(CloseAnswer::Cancel);
                    }
                    if ui
                        .add_sized([BUTTON_W, height], Button::new(t!("save_bar.dont_save")))
                        .clicked()
                    {
                        answer = Some(CloseAnswer::DontSave);
                    }
                    let save = ui.add_enabled_ui(save_allowed, |ui| {
                        ui.add_sized([BUTTON_W, height], Button::new(t!("common.actions.save")))
                    });
                    if save.inner.clicked() {
                        answer = Some(CloseAnswer::Save);
                    }
                });
            });
        });
        if response.should_close() && answer.is_none() {
            answer = Some(CloseAnswer::Cancel);
        }

        let close = match answer {
            None => return,
            Some(CloseAnswer::Cancel) => false,
            Some(CloseAnswer::DontSave) => true,
            // A failed save keeps the window open, with the error on screen.
            Some(CloseAnswer::Save) => self.save_now(),
        };
        self.ui.save_bar.close_question = false;
        if close {
            self.ui.save_bar.close_confirmed = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(count: usize) -> Vec<String> {
        (1..=count).map(|index| format!("key{index}")).collect()
    }

    #[test]
    fn the_summary_names_three_changes_and_counts_the_rest() {
        rust_i18n::set_locale("en");
        assert_eq!(change_summary(&names(1)), "Not saved (1): key1");
        assert_eq!(change_summary(&names(3)), "Not saved (3): key1, key2, key3");
        assert_eq!(change_summary(&names(5)), "Not saved (5): key1, key2, key3 and 2 more");
    }
}
