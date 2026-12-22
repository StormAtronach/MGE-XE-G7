//! The save bar under every tab and the question at a close with changes (W336 piece 3).

use std::time::{Duration, Instant};

use eframe::egui::{Align, Button, Context, Id, Label, Layout, Modal, Panel, RichText, Ui, ViewportCommand};
use rust_i18n::t;

use crate::{
    app::{CloseAction, GuiApp, close_action},
    setting_labels::label_of,
    style,
};

/// The height of the save bar. main.rs makes the window this much taller, so that the tabs
/// keep their room.
pub(crate) const SAVE_BAR_HEIGHT: f32 = 30.0;
/// How many changed settings the bar names before "and N more".
const NAMED_CHANGES: usize = 3;
/// The width of the close question, the width of the About modal.
pub(crate) const QUESTION_W: f32 = 370.0;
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CloseAnswer {
    Save,
    DontSave,
    Cancel,
}

/// The buttons of a close question, right to left: Cancel, Don't save, and Save, which is off
/// while the game runs.
pub(crate) fn close_buttons(ui: &mut Ui, save_allowed: bool) -> Option<CloseAnswer> {
    let mut answer = None;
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
    answer
}

/// "Not saved (5): a, b, c and 2 more", with the labels of the changed settings.
pub(crate) fn change_summary(changes: &[String]) -> String {
    let named = changes
        .iter()
        .take(NAMED_CHANGES)
        .map(|path| label_of(path))
        .collect::<Vec<_>>()
        .join(", ");
    let names = if changes.len() > NAMED_CHANGES {
        t!("save_bar.more", names = named, count = changes.len() - NAMED_CHANGES).into_owned()
    } else {
        named
    };
    t!("save_bar.not_saved", count = changes.len(), names = names).into_owned()
}

/// The tip of the summary: "label: path", a line for each change. A path with no label is
/// alone on its line.
pub(crate) fn change_lines(changes: &[String]) -> String {
    changes
        .iter()
        .map(|path| match label_of(path) {
            label if label == *path => label,
            label => format!("{label}: {path}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl GuiApp {
    /// Whether Morrowind runs, from a check of the last second.
    pub(crate) fn game_running(&mut self) -> bool {
        let now = Instant::now();
        match self.ui.save_bar.game_check {
            Some((checked, running)) if now.duration_since(checked) < GAME_CHECK_LIFETIME => running,
            _ => {
                let running = self.machine.game_running();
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
                                .on_hover_text(change_lines(&changes));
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

    pub(crate) fn handle_close_request(&mut self, ctx: &Context) {
        if self.ui.save_bar.close_confirmed || !ctx.input(|input| input.viewport().close_requested()) {
            return;
        }
        if !self.close_request() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
    }

    /// Answers a request to close the main window, by the owner's close rules
    /// (`close_action`). Returns true when the window may close now. A run of the generator keeps
    /// it open.
    pub(crate) fn close_request(&mut self) -> bool {
        if self.generator_running() {
            self.set_warning(t!("generator.generating.hint"));
            return false;
        }
        let has_changes = !self.unsaved_changes().is_empty();
        // A fresh check, not the bar's cached one: it decides whether a save may run.
        let game_running = has_changes && self.machine.game_running();
        match close_action(has_changes, game_running, self.settings.mge.gui.save_on_exit) {
            CloseAction::Close => true,
            // A failed save shows its error, and the window stays open.
            CloseAction::SaveAndClose => self.save_now(),
            CloseAction::Ask { .. } => {
                self.ui.save_bar.close_question = true;
                false
            }
        }
    }

    /// Sets "Always save on exit" (D1209). It is a preference of this program, not a change of
    /// the game's settings: it goes to mgeXE.toml at once and alone, so that "Don't save" in the
    /// close question does not lose it. While the game runs, it stays in the save bar until a
    /// save.
    pub(crate) fn set_save_on_exit(&mut self, on: bool) {
        self.settings.mge.gui.save_on_exit = on;
        if self.machine.game_running() {
            return;
        }
        match self.store.save_mge_change(|file| file.gui.save_on_exit = on) {
            Ok(()) => self.saved.settings.mge.gui.save_on_exit = on,
            Err(error) => self.set_error(t!("messages.config_save_failed", error = format!("{error:#}"))),
        }
    }

    pub(crate) fn show_close_question(&mut self, ctx: &Context) {
        if !self.ui.save_bar.close_question {
            return;
        }
        let changes = self.unsaved_changes();
        let save_allowed = !self.game_running();
        let mut save_on_exit = self.settings.mge.gui.save_on_exit;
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
            ui.add_space(8.0);
            ui.checkbox(&mut save_on_exit, t!("save_bar.save_on_exit"))
                .on_hover_text(t!("save_bar.save_on_exit_tip"));
            ui.add_space(10.0);
            answer = close_buttons(ui, save_allowed);
        });
        if response.should_close() && answer.is_none() {
            answer = Some(CloseAnswer::Cancel);
        }
        if save_on_exit != self.settings.mge.gui.save_on_exit {
            self.set_save_on_exit(save_on_exit);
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
    use std::{
        env, fs,
        path::{Path, PathBuf},
        process::Command,
    };

    use eframe::egui;
    use mge_config::{ConfigDocument, FILE_NAME};

    use super::*;
    use crate::snapshots::{FixedMachine, Fixture};

    const CLOSE_ROOT_VARIABLE: &str = "MGE_XE_TEST_SAVE_ON_EXIT_ROOT";

    fn files(root: &Path) -> (Vec<u8>, Vec<u8>) {
        (
            fs::read(root.join(FILE_NAME)).unwrap(),
            fs::read(root.join("Morrowind.ini")).unwrap(),
        )
    }

    /// The null of D1209: with no change, a close closes, asks nothing and writes nothing, with
    /// "Always save on exit" on and off.
    #[test]
    fn a_close_with_no_changes_writes_nothing_in_both_states() {
        for save_on_exit in [false, true] {
            let fixture = Fixture::new("close-null");
            let ctx = egui::Context::default();
            let mut app = fixture.app(&ctx);
            app.settings.mge.gui.save_on_exit = save_on_exit;
            app.saved.settings.mge.gui.save_on_exit = save_on_exit;
            let before = files(&fixture.root);

            assert!(app.close_request());
            assert!(!app.ui.save_bar.close_question);
            assert_eq!(files(&fixture.root), before);
        }
    }

    /// D1209 off (the default): a close with changes asks, and writes nothing.
    #[test]
    fn a_close_with_changes_asks_when_save_on_exit_is_off() {
        let fixture = Fixture::new("close-off");
        let ctx = egui::Context::default();
        let mut app = fixture.app(&ctx);
        assert!(!app.settings.mge.gui.save_on_exit);
        app.settings.mge.render.fov += 5.0;
        let before = files(&fixture.root);

        assert!(!app.close_request());
        assert!(app.ui.save_bar.close_question);
        assert_eq!(files(&fixture.root), before);
    }

    /// D1209 on: a close with changes saves them and asks nothing. The save writes
    /// `.\Morrowind.ini`, so it runs in a process of its own in the fixture's folder.
    #[test]
    fn a_close_with_changes_saves_when_save_on_exit_is_on() {
        let fixture = Fixture::new("close-on");
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "ui::save_bar::tests::a_close_with_changes_saves_when_save_on_exit_is_on_child",
            ])
            .arg("--nocapture")
            .env(CLOSE_ROOT_VARIABLE, &fixture.root)
            .current_dir(&fixture.root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        // The child sets the FOV to 100, so this also shows that the child ran.
        let written = ConfigDocument::open(fixture.root.join(FILE_NAME));
        assert_eq!(written.settings().render.fov, 100.0);
        assert!(written.settings().gui.save_on_exit);
    }

    #[test]
    fn a_close_with_changes_saves_when_save_on_exit_is_on_child() {
        let Some(root) = env::var_os(CLOSE_ROOT_VARIABLE).map(PathBuf::from) else {
            return;
        };
        // Not a Fixture: its drop would remove the parent's folder.
        let ctx = egui::Context::default();
        let mut app = GuiApp::with_machine(&ctx, root, Box::new(FixedMachine)).unwrap();
        app.set_save_on_exit(true);
        app.settings.mge.render.fov = 100.0;

        assert!(app.close_request());
        assert!(!app.ui.save_bar.close_question);
        assert!(app.unsaved_changes().is_empty());
    }

    /// The tick writes its own key at once and nothing else (D284): the player's other changes
    /// stay unsaved.
    #[test]
    fn the_save_on_exit_tick_writes_only_its_own_key() {
        let fixture = Fixture::new("save-on-exit-tick");
        let ctx = egui::Context::default();
        let mut app = fixture.app(&ctx);
        app.settings.mge.render.fov += 5.0;
        let path = fixture.root.join(FILE_NAME);
        let before = fs::read_to_string(&path).unwrap();

        app.set_save_on_exit(true);

        let after = fs::read_to_string(&path).unwrap();
        let changed: Vec<(&str, &str)> = before.lines().zip(after.lines()).filter(|(old, new)| old != new).collect();
        assert_eq!(changed, [("save_on_exit = false", "save_on_exit = true")]);
        assert_eq!(before.lines().count(), after.lines().count());
        assert_eq!(app.unsaved_changes(), ["render.fov"]);
    }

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

    /// The bar names the labels, and its tip names the paths too (the Reviewer's N4).
    #[test]
    fn the_summary_names_labels_and_the_tip_names_the_paths() {
        rust_i18n::set_locale("en");
        let changes = [
            "render.fov",
            "distant_land.weather.rain.wind",
            "Morrowind.ini [General] Disable Audio",
            "mgeXE.toml",
        ]
        .map(str::to_owned);
        assert_eq!(
            change_summary(&changes),
            "Not saved (4): Horizontal field of view, Wind speed factor (Rain), Disable audio and 1 more"
        );
        assert_eq!(
            change_lines(&changes),
            "Horizontal field of view: render.fov\n\
             Wind speed factor (Rain): distant_land.weather.rain.wind\n\
             Disable audio: Morrowind.ini [General] Disable Audio\n\
             mgeXE.toml"
        );
    }
}
