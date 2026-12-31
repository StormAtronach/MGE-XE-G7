use std::path::Path;

use eframe::egui::{self, Align, Button, ComboBox, Context, Id, Key, Layout, Modal, RichText, Ui};
use mge_config::{Alignment, FRAME_LATENCY_RANGE, RenderSettings, Settings, VSync};
use rust_i18n::t;

use crate::{
    app::GuiApp,
    config::{self, FOV_MAX, FOV_MIN, SS_FORMAT_VALUES, SS_SUFFIX_PREVIEWS, SS_SUFFIX_VALUES, VSYNC_VALUES},
    morrowind_profile::{FPS_LIMIT_RANGE, IniSettings, NO_FPS_LIMIT},
    platform::{self, DisplayMode, Monitor, RegistrySettings},
    setting_facts, style,
};

use super::{
    combo_value_localized_sized, combo_value_preview_localized, combo_value_sized, input::screenshot_switch, labeled_row,
    selectable_label, selectable_value, spinner_width, tooltip,
};

pub(crate) struct GraphicsUiState {
    /// The monitors in the order of the game's adapters (`platform::monitors`).
    pub(crate) monitors: Vec<Monitor>,
    /// The display modes of the monitor that the game's Adapter chooses.
    pub(crate) display_modes: Vec<DisplayMode>,
    pub(crate) resolution_editor: Option<ResolutionState>,
}

pub struct ResolutionState {
    pub draft: RegistrySettings,
}

/// Legacy `ResolutionForm` geometry, read straight off its designer block.
/// `ClientSize` `394 × 186` with a 12 px client margin, Segoe UI 9 pt at 96 DPI.
/// `TextStyle::Body` at 12.0 reproduces that font.
const RES_DIALOG_W: f32 = 370.0;
/// `cmbRes`: `(12, 12)`, `104 × 23`.
const RES_COMBO_W: f32 = 104.0;
/// `tbWidth` / `tbHeight`: `(46, 48)` and `(46, 74)`, `70 × 23`. They end on
/// `cmbRes`'s right edge rather than starting on its left one.
const RES_FIELD_W: f32 = 70.0;
const RES_FIELD_INDENT: f32 = RES_COMBO_W - RES_FIELD_W;
/// `lResolution`, `lScrWdth`, and `lScrHght` all start at x = 122.
const RES_LABEL_X: f32 = 110.0;
/// `bOK` / `bCancel`: `85 × 23`, the same width the shader dialogs use.
const RES_BTN_W: f32 = 85.0;

/// The monitor choice: the game's `Adapter`, with the entries in the adapters' order. A saved
/// adapter past the monitors shows as not connected; the game then uses the primary monitor
/// (`platform::adapter_monitor`).
fn monitor_combo(ui: &mut Ui, monitors: &[Monitor], adapter: &mut u32, width: f32) -> egui::Response {
    let entry = |monitor: &Monitor| {
        let text = t!(
            "graphics.display.monitor_entry",
            name = monitor.label(),
            width = monitor.width,
            height = monitor.height
        );
        if monitor.primary {
            t!("graphics.display.monitor_primary", entry = text).into_owned()
        } else {
            text.into_owned()
        }
    };
    let selected = usize::try_from(*adapter)
        .ok()
        .and_then(|index| monitors.get(index))
        .map_or_else(
            || t!("graphics.display.monitor_missing", adapter = *adapter).into_owned(),
            entry,
        );

    let response = ComboBox::from_id_salt("monitor")
        .selected_text(selected.clone())
        .icon(style::combo_arrow_icon)
        .width(width)
        .truncate()
        .show_ui(ui, |ui| {
            for (index, monitor) in (0u32..).zip(monitors) {
                selectable_value(ui, adapter, index, entry(monitor));
            }
        })
        .response;
    // The box can cut a long name: the tooltip has it whole.
    tooltip(response, format!("{selected}\n\n{}", t!("graphics.display.monitor_tip")))
}

/// The width of a control of the Settings page: the controls of a card share both edges.
pub(super) const CONTROL_W: f32 = 132.0;

/// A row of the Settings page: the label at the left, the control at the right edge.
pub(super) fn setting_row(ui: &mut Ui, label: &str, tip: &str, control: impl FnOnce(&mut Ui)) {
    tooltip(labeled_row(ui, t!(label).as_ref(), control), t!(tip));
}

/// The three ways that the game takes the screen, from two settings.
#[derive(Clone, Copy, Eq, PartialEq)]
enum WindowMode {
    Fullscreen,
    Borderless,
    Framed,
}

const WINDOW_MODES: [(WindowMode, &str); 3] = [
    (WindowMode::Fullscreen, "graphics.display.fullscreen"),
    (WindowMode::Borderless, "graphics.display.borderless"),
    (WindowMode::Framed, "graphics.display.framed"),
];

impl WindowMode {
    fn of(windowed: bool, borderless: bool) -> Self {
        match (windowed, borderless) {
            (false, _) => Self::Fullscreen,
            (true, true) => Self::Borderless,
            (true, false) => Self::Framed,
        }
    }
}

/// The screen and the window.
fn screen_rows(
    ui: &mut Ui,
    settings: &mut Settings,
    registry: &mut RegistrySettings,
    monitors: &[Monitor],
    resolution_editor: &mut Option<ResolutionState>,
) {
    style::group(ui, t!("graphics.groups.display"));
    labeled_row(ui, t!("graphics.display.monitor").as_ref(), |ui| {
        monitor_combo(ui, monitors, &mut registry.adapter, CONTROL_W);
    });
    let shown = WindowMode::of(registry.windowed, settings.graphics.borderless);
    let mut mode = shown;
    setting_row(ui, "graphics.display.window", "graphics.display.window_tip", |ui| {
        combo_value_localized_sized(ui, "window_mode", &mut mode, &WINDOW_MODES, Some(CONTROL_W));
    });
    if mode != shown {
        registry.windowed = mode != WindowMode::Fullscreen;
        // Fullscreen leaves the frame setting as it is, for the next window.
        if registry.windowed {
            settings.graphics.borderless = mode == WindowMode::Borderless;
        }
    }
    setting_row(ui, "graphics.display.resolution", "graphics.display.resolution_tip", |ui| {
        let text = t!(
            "graphics.display.resolution_value",
            width = registry.width,
            height = registry.height
        );
        if ui.add_sized([CONTROL_W, ROW_H], Button::new(format!("{text}…"))).clicked() {
            *resolution_editor = Some(ResolutionState { draft: *registry });
        }
    });
    setting_row(
        ui,
        "graphics.display.window_location",
        "graphics.display.window_location_tip",
        |ui| {
            ui.add_enabled_ui(registry.windowed, |ui| window_location(ui, &mut settings.render));
        },
    );
    ui.add_enabled_ui(mode != WindowMode::Framed, |ui| {
        tooltip(
            ui.checkbox(&mut settings.graphics.minimize_on_alt_tab, t!("graphics.display.minimize")),
            t!("graphics.display.minimize_tip"),
        );
    });
}

/// The height of a row's control.
const ROW_H: f32 = 20.0;

/// The place of the window on the screen: a button with the arrow of the place, which opens the
/// nine places.
fn window_location(ui: &mut Ui, render: &mut RenderSettings) {
    const ARROWS: [[&str; 3]; 3] = [["↖", "↑", "↗"], ["←", "▪", "→"], ["↙", "↓", "↘"]];
    const ALIGNMENTS: [Alignment; 3] = [Alignment::Left, Alignment::Center, Alignment::Right];
    let arrow = |symbol: &str| RichText::new(symbol).font(style::symbol_font(12.0));
    let index = |alignment| ALIGNMENTS.iter().position(|&entry| entry == alignment).unwrap_or(1);
    let shown = ARROWS[index(render.window_align_y)][index(render.window_align_x)];

    ui.menu_button(arrow(shown), |ui| {
        egui::Grid::new("window_location_grid").spacing([2.0, 2.0]).show(ui, |ui| {
            for (align_y, row) in ALIGNMENTS.into_iter().zip(ARROWS) {
                for (align_x, symbol) in ALIGNMENTS.into_iter().zip(row) {
                    let selected = render.window_align_x == align_x && render.window_align_y == align_y;
                    if ui
                        .add_sized([24.0, 20.0], Button::new(arrow(symbol)).selected(selected))
                        .clicked()
                    {
                        render.window_align_x = align_x;
                        render.window_align_y = align_y;
                        ui.close();
                    }
                }
                ui.end_row();
            }
        });
    });
}

/// The text of the Max FPS field: "No limit" for [`NO_FPS_LIMIT`], else the number.
fn fps_limit_text(value: f64, decimals: std::ops::RangeInclusive<usize>) -> String {
    if value == f64::from(NO_FPS_LIMIT) {
        t!("graphics.renderer.fps_no_limit").to_string()
    } else {
        egui::emath::format_with_decimals_in_range(value, decimals)
    }
}

/// The frame rate, and the view of the game: the FOV and the menu scale.
fn view_rows(ui: &mut Ui, settings: &mut Settings, fps_limit: &mut u32, screen: (u32, u32)) {
    style::group(ui, t!("graphics.groups.frame_rate"));
    setting_row(ui, "graphics.display.vsync", "graphics.display.vsync_tip", |ui| {
        let shown = if settings.graphics.vsync.waits_for_screen() {
            VSync::One
        } else {
            VSync::Immediate
        };
        let mut chosen = shown;
        combo_value_localized_sized(ui, "vsync", &mut chosen, &VSYNC_VALUES, Some(CONTROL_W));
        // Only a choice writes: a file with `two` keeps its text until then.
        if chosen != shown {
            settings.graphics.vsync = chosen;
        }
    });
    setting_row(
        ui,
        "graphics.renderer.fps_limiter",
        "graphics.renderer.fps_limiter_tip",
        |ui| {
            spinner_width(ui, CONTROL_W);
            // Without clamp_existing_to_range(false), egui clamps the stored
            // value into the range at each draw, and the next save writes it.
            ui.add(
                egui::DragValue::new(&mut *fps_limit)
                    .range(FPS_LIMIT_RANGE)
                    .clamp_existing_to_range(false)
                    .custom_formatter(fps_limit_text)
                    .speed(1),
            );
        },
    );
    setting_row(ui, "graphics.view.frame_latency", "graphics.view.frame_latency_tip", |ui| {
        spinner_width(ui, CONTROL_W);
        ui.add(
            egui::DragValue::new(&mut settings.runtime.renderer_frame_latency)
                .range(FRAME_LATENCY_RANGE.0..=FRAME_LATENCY_RANGE.1)
                .speed(0.05),
        );
    });
    tooltip(
        ui.checkbox(&mut settings.render.fps_counter, t!("graphics.renderer.display_fps")),
        t!("graphics.renderer.display_fps_tip"),
    );
    style::group(ui, t!("graphics.groups.view"));
    setting_row(
        ui,
        "graphics.renderer.horizontal_fov",
        "graphics.renderer.horizontal_fov_tip",
        |ui| {
            ui.scope(|ui| {
                spinner_width(ui, 60.0);
                ui.add_enabled(
                    !settings.gui.match_fov_to_aspect_ratio,
                    egui::DragValue::new(&mut settings.render.fov)
                        .range(FOV_MIN..=FOV_MAX)
                        .speed(0.1)
                        .fixed_decimals(1),
                );
            });
            if tooltip(
                ui.checkbox(&mut settings.gui.match_fov_to_aspect_ratio, t!("graphics.renderer.auto_fov")),
                t!("graphics.renderer.auto_fov_tip"),
            )
            .changed()
            {
                // Ticking it derives the value immediately; unticking leaves the derived value
                // in place as the starting point for manual editing.
                config::refresh_auto_fov(settings, screen.0, screen.1);
            }
        },
    );
    setting_row(ui, "graphics.renderer.ui_scaling", "graphics.renderer.ui_scaling_tip", |ui| {
        spinner_width(ui, CONTROL_W);
        ui.add(
            egui::DragValue::new(&mut settings.render.ui_scale)
                .range(0.5..=5.0)
                .speed(0.05)
                .fixed_decimals(2),
        );
    });
}

/// The screenshots of MGE XE, and the game's own switch for them.
fn screenshots_card(ui: &mut Ui, render: &mut RenderSettings, root: &Path, ini: &mut IniSettings) {
    style::card(ui, t!("graphics.screenshots.title"), |ui| {
        setting_row(ui, "graphics.screenshots.format", "graphics.screenshots.format_tip", |ui| {
            combo_value_sized(
                ui,
                "screenshot_format",
                &mut render.screenshot_format,
                &SS_FORMAT_VALUES,
                Some(CONTROL_W),
            );
        });
        setting_row(
            ui,
            "graphics.screenshots.file_prefix",
            "graphics.screenshots.file_prefix_tip",
            |ui| {
                ui.add_sized([200.0, ROW_H], egui::TextEdit::singleline(&mut render.screenshot_name));
            },
        );
        setting_row(
            ui,
            "graphics.screenshots.file_format",
            "graphics.screenshots.file_format_tip",
            |ui| {
                combo_value_preview_localized(
                    ui,
                    "screenshot_suffix",
                    &mut render.screenshot_suffix,
                    &SS_SUFFIX_VALUES,
                    &SS_SUFFIX_PREVIEWS,
                    200.0,
                );
            },
        );
        setting_row(
            ui,
            "graphics.screenshots.output_directory",
            "graphics.screenshots.output_directory_tip",
            |ui| {
                if ui.button(t!("common.actions.browse")).clicked()
                    && let Some(path) = rfd::FileDialog::new().set_directory(root).pick_folder()
                {
                    render.screenshot_directory = path.to_string_lossy().into_owned();
                }
                // An empty field is the Screenshots folder of the game.
                ui.add_sized(
                    [ui.available_width().clamp(80.0, 200.0), ROW_H],
                    egui::TextEdit::singleline(&mut render.screenshot_directory)
                        .hint_text(t!("graphics.screenshots.directory_hint")),
                );
            },
        );
        style::hint(ui, t!("graphics.screenshots.hint").as_ref());
        // Last, for it does not act on the settings above.
        screenshot_switch(ui, ini);
    });
}

impl GuiApp {
    /// The Settings page: the screen and the screenshots at the left, the quality and the
    /// distant land at the right.
    pub(crate) fn show_settings(&mut self, ui: &mut Ui) {
        style::columns(ui, |columns| {
            let layout = Layout::top_down(Align::Min);
            columns[0].with_layout(layout, |ui| self.show_screen(ui));
            columns[1].with_layout(layout, |ui| {
                self.show_quality(ui);
                ui.add_space(style::CARD_GAP);
                self.show_distance(ui);
            });
        });
        setting_facts::next_start_line(ui);
        style::hint(ui, t!("pages.look_in_game").as_ref());
    }

    fn show_screen(&mut self, ui: &mut Ui) {
        let adapter = self.registry.adapter;
        style::card(ui, t!("graphics.display.title"), |ui| {
            screen_rows(
                ui,
                &mut self.settings.mge,
                &mut self.registry,
                &self.ui.graphics.monitors,
                &mut self.ui.graphics.resolution_editor,
            );
            view_rows(
                ui,
                &mut self.settings.mge,
                &mut self.settings.ini.fps_limit,
                (self.registry.width, self.registry.height),
            );
        });
        if self.registry.adapter != adapter {
            // Another monitor: the resolution dialog offers its modes. The saved size stays; the
            // dialog shows a size that is no mode of the new monitor with no entry selected.
            let monitor = platform::adapter_monitor(&self.ui.graphics.monitors, self.registry.adapter);
            self.ui.graphics.display_modes = platform::display_modes(monitor.map(|monitor| monitor.device.as_str()));
        }
        ui.add_space(style::CARD_GAP);
        screenshots_card(ui, &mut self.settings.mge.render, self.store.root(), &mut self.settings.ini);
    }

    /// The **Select Resolution** overlay: a fixed, centred modal reproducing the
    /// legacy `ResolutionForm`, with the resolution combo,
    /// `Screen Width` / `Screen Height` indented under it, and
    /// `OK` / `Cancel` on the bottom right. Only `OK` writes. `Cancel`, Escape,
    /// and a backdrop click discard the draft.
    pub(super) fn show_resolution_dialog(&mut self, ctx: &Context) {
        let Some(mut state) = self.ui.graphics.resolution_editor.take() else {
            return;
        };
        // `Windowed mode` is on the Settings page, exactly as the legacy tab
        // carried it outside this form. The dialog only *reads* it, to gate the
        // arbitrary-dimension fields the way `Fullscreen` gated the text boxes.
        let windowed = self.registry.windowed;
        let modes = &self.ui.graphics.display_modes;
        let resolutions = distinct_resolutions(modes);
        let mut accepted = false;
        let mut cancelled = false;

        let response = Modal::new(Id::new("resolution_modal")).show(ctx, |ui| {
            ui.set_width(RES_DIALOG_W);
            // Sampled before the fields are drawn: a `DragValue` surrenders focus
            // on the same Enter that commits its text, so asking afterwards always
            // reports nothing focused.
            let editing = ui.memory(|m| m.focused().is_some());
            ui.label(style::title(t!("graphics.resolution.title")));
            ui.add_space(6.0);

            let draft = &mut state.draft;

            ui.horizontal(|ui| {
                // Cell widths are the legacy control origins, so the spacing token
                // must not add a gap on top of them.
                ui.spacing_mut().item_spacing.x = 0.0;
                res_cell(ui, RES_LABEL_X, |ui| {
                    ComboBox::from_id_salt("resolution_mode")
                        .icon(style::combo_arrow_icon)
                        .selected_text(format!("{} × {}", draft.width, draft.height))
                        .width(RES_COMBO_W)
                        .show_ui(ui, |ui| {
                            for (width, height) in &resolutions {
                                let selected = draft.width == *width && draft.height == *height;
                                if selectable_label(ui, selected, format!("{width} × {height}")).clicked() {
                                    draft.width = *width;
                                    draft.height = *height;
                                    // The renderer uses no refresh rate, so no control shows
                                    // it. The saved rate stays while the resolution offers it.
                                    if draft.refresh != 0 && !refresh_rates(modes, *width, *height).contains(&draft.refresh)
                                    {
                                        draft.refresh = 0;
                                    }
                                }
                            }
                        });
                });
                ui.label(t!("graphics.display.resolution"));
            });

            ui.add_space(10.0);
            let dimension_row = |ui: &mut Ui, label: &str, value: &mut u32| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    res_cell(ui, RES_LABEL_X, |ui| {
                        // `tbWidth`/`tbHeight` are narrower than the combo above and
                        // share its right edge, so they start indented.
                        ui.add_space(RES_FIELD_INDENT);
                        spinner_width(ui, RES_FIELD_W);
                        ui.add_enabled(windowed, egui::DragValue::new(value).range(1..=u32::MAX).speed(1));
                    });
                    ui.label(label);
                });
            };
            dimension_row(ui, t!("graphics.resolution.screen_width").as_ref(), &mut draft.width);
            dimension_row(ui, t!("graphics.resolution.screen_height").as_ref(), &mut draft.height);

            if !windowed {
                ui.add_space(8.0);
                style::hint(ui, t!("graphics.resolution.windowed_only").as_ref());
            }

            ui.add_space(10.0);
            let height = ui.spacing().interact_size.y;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_sized([RES_BTN_W, height], Button::new(t!("common.actions.cancel")))
                        .clicked()
                    {
                        cancelled = true;
                    }
                    if ui
                        .add_sized([RES_BTN_W, height], Button::new(t!("common.actions.ok")))
                        .clicked()
                    {
                        accepted = true;
                    }
                });
            });
            // Enter accepts, as the shader dialogs do, but not while a dimension
            // field is being typed into, where Enter means "commit this number".
            // Unguarded, it closed the dialog on the first of the two dimensions.
            if !editing && ui.input(|i| i.key_pressed(Key::Enter)) {
                accepted = true;
            }
        });

        // `should_close` is Escape or a click on the dimmed backdrop; both cancel.
        if response.should_close() {
            cancelled = true;
        }

        if accepted {
            // `ShowDialog` wrote back only Screen Width / Height / Refresh Rate.
            // `Fullscreen` and `Adapter` are not this dialog's to change: the
            // Settings page has them.
            self.registry.width = state.draft.width;
            self.registry.height = state.draft.height;
            self.registry.refresh = state.draft.refresh;
            config::refresh_auto_fov(&mut self.settings.mge, state.draft.width, state.draft.height);
            self.set_success(t!("messages.display_mode_applied"));
        } else if !cancelled {
            self.ui.graphics.resolution_editor = Some(state);
        }
    }
}

/// The distinct resolutions offered by the enumerated display modes, largest
/// first: `DXMain.GetResolutions()` followed by the legacy `Resolutions.Reverse()`.
fn distinct_resolutions(modes: &[DisplayMode]) -> Vec<(u32, u32)> {
    let mut list: Vec<(u32, u32)> = modes.iter().map(|m| (m.width, m.height)).collect();
    list.sort_unstable();
    list.dedup();
    list.reverse();
    list
}

/// The refresh rates one resolution supports, per `DXMain.GetRefreshRates(w, h)`.
fn refresh_rates(modes: &[DisplayMode], width: u32, height: u32) -> Vec<u32> {
    let mut list: Vec<u32> = modes
        .iter()
        .filter(|m| m.width == width && m.height == height)
        .map(|m| m.refresh)
        .collect();
    list.sort_unstable();
    list.dedup();
    list
}

/// A fixed-width column in one of the dialog's rows.
fn res_cell(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    let height = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(egui::vec2(width, height), Layout::left_to_right(Align::Center), |ui| {
        // `allocate_ui_with_layout` allocates the child's `min_rect`, so a cell
        // holding short content shrinks and the next column edge drifts
        // (pitfall 21).
        ui.set_min_width(width);
        add(ui);
    });
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    use eframe::egui::{Context, RawInput};
    use mge_config::Settings;
    use rust_i18n::{available_locales, t};

    use super::{fps_limit_text, view_rows};
    use crate::morrowind_profile::{IniSettings, MorrowindProfile, NO_FPS_LIMIT};

    /// Draws the view's rows for a few frames with no input, as an open
    /// Settings page does.
    fn draw_view_rows(settings: &mut Settings, fps_limit: &mut u32) {
        let ctx = Context::default();
        crate::style::install(&ctx);
        for _ in 0..3 {
            let _ = ctx.run_ui(RawInput::default(), |ui| {
                view_rows(ui, settings, fps_limit, (1920, 1080));
            });
        }
    }

    #[test]
    fn drawing_the_view_rows_changes_no_stored_value() {
        // Values inside the range and outside it: a draw with no input must
        // leave each one as it was.
        for stored in [0, 1, 240, 300, 301, 1000, 2000] {
            let mut settings = Settings::default();
            let mut fps_limit = stored;

            draw_view_rows(&mut settings, &mut fps_limit);

            assert_eq!(fps_limit, stored, "the draw changed Max FPS {stored}");
            assert_eq!(settings, Settings::default(), "the draw changed a setting");
        }
    }

    #[test]
    fn the_field_shows_no_limit_for_0_and_the_number_otherwise() {
        assert_eq!(
            fps_limit_text(f64::from(NO_FPS_LIMIT), 0..=0),
            t!("graphics.renderer.fps_no_limit")
        );
        assert_eq!(fps_limit_text(240.0, 0..=0), "240");
        assert_eq!(fps_limit_text(2000.0, 0..=0), "2000");
    }

    #[test]
    fn each_locale_has_the_no_limit_text() {
        for locale in available_locales!() {
            let text = t!("graphics.renderer.fps_no_limit", locale = locale);
            assert!(!text.contains("fps_no_limit"), "{locale} has no text for fps_no_limit");
        }
    }

    #[test]
    fn a_max_fps_above_the_range_loads_draws_and_saves_unchanged() {
        round_trip(2000);
    }

    #[test]
    fn a_max_fps_of_0_no_limit_loads_draws_and_saves_unchanged() {
        round_trip(NO_FPS_LIMIT);
    }

    /// A profile with `Max FPS=stored`: the child process loads it, draws the
    /// card and saves it, and the value must stay `stored` at each step.
    fn round_trip(stored: u32) {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("mge-fps-limit-{stored}-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("Morrowind.ini"), format!("[General]\nMax FPS={stored}\n")).unwrap();

        // The profile reads the relative game path, so the check runs in a
        // child process with the test folder as its current folder.
        let output = Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("ui::graphics::tests::fps_limit_round_trip_child")
            .arg("--nocapture")
            .env("MGE_XE_TEST_FPS_ROOT", &root)
            .env("MGE_XE_TEST_FPS_VALUE", stored.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child failed for Max FPS {stored}:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "the child test did not run:\n{}",
            String::from_utf8_lossy(&output.stdout)
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fps_limit_round_trip_child() {
        let Some(root) = std::env::var_os("MGE_XE_TEST_FPS_ROOT") else {
            return;
        };
        let stored: u32 = std::env::var("MGE_XE_TEST_FPS_VALUE").unwrap().parse().unwrap();
        let root = PathBuf::from(root);
        std::env::set_current_dir(&root).unwrap();
        let profile = MorrowindProfile::open(&root).unwrap();

        let mut ini = IniSettings::default();
        profile.load(&mut ini).unwrap();
        assert_eq!(ini.fps_limit, stored, "the load changed the stored value");

        let mut settings = Settings::default();
        draw_view_rows(&mut settings, &mut ini.fps_limit);
        assert_eq!(ini.fps_limit, stored, "the draw changed the loaded value");

        profile.save(&ini).unwrap();
        assert_eq!(profile.get_i32("General", "Max FPS", 240).unwrap(), stored as i32);
    }
}
