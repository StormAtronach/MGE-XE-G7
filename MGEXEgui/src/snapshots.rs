//! Off-screen snapshot tests of the main window (the owner's D1204).
//!
//! egui_kittest draws each view with egui-wgpu into a texture in memory and compares it with the
//! PNG of the same name in `tests/snapshots`. Nothing reads the screen and no window opens. A view
//! that differs fails its test, and kittest writes `<name>.new.png` and `<name>.diff.png` beside
//! the reference. `UPDATE_SNAPSHOTS=1 cargo test -p MGEXEgui` makes the references again after a
//! wanted change.
//!
//! The GUI itself draws with glow, so text pixels of the real window can differ from these
//! pictures. The pictures show the layout.

use std::path::PathBuf;

use eframe::egui;
use egui_kittest::{Harness, SnapshotError, SnapshotResults, try_image_snapshot_options};
use mge_config::{DEFAULT_DOCUMENT, FILE_NAME};

use crate::{
    app::{GuiApp, Machine},
    last_start::LastStart,
    platform::{DisplayMode, Monitor, RegistrySettings},
    ui::Pane,
};

/// The start size of the main window (main.rs).
const MAIN_WINDOW_SIZE: egui::Vec2 = egui::vec2(724.0, 524.0);

/// A window height that holds the whole Distant Land page without a scroll bar.
const DISTANT_LAND_PAGE_HEIGHT: f32 = 800.0;

/// Fixed machine facts, so that a picture does not depend on the machine that runs the test.
pub(crate) struct FixedMachine;

impl Machine for FixedMachine {
    fn registry(&self) -> RegistrySettings {
        RegistrySettings::default()
    }

    fn monitors(&self) -> Vec<Monitor> {
        vec![Monitor {
            device: r"\\.\DISPLAY1".to_owned(),
            friendly_name: "Test Monitor".to_owned(),
            width: 1920,
            height: 1080,
            primary: true,
        }]
    }

    fn display_modes(&self, _device: Option<&str>) -> Vec<DisplayMode> {
        [(1280, 720), (1600, 900), (1920, 1080)]
            .into_iter()
            .map(|(width, height)| DisplayMode {
                width,
                height,
                refresh: 60,
            })
            .collect()
    }

    fn last_start(&self) -> Option<LastStart> {
        None
    }
}

/// A Morrowind folder in temp: the default mgeXE.toml with the English locale, an empty
/// Morrowind.ini, an empty `Data Files`, and no distant land. Removed at the end of the test.
pub(crate) struct Fixture {
    pub(crate) root: PathBuf,
}

impl Fixture {
    pub(crate) fn new(name: &str) -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("mge-gui-snapshot-{name}-{nonce}"));
        std::fs::create_dir_all(root.join("Data Files")).unwrap();

        let auto_locale = "language = \"auto\"";
        assert!(DEFAULT_DOCUMENT.contains(auto_locale));
        let document = DEFAULT_DOCUMENT.replace(auto_locale, "language = \"en\"");
        std::fs::write(root.join(FILE_NAME), document).unwrap();
        std::fs::write(root.join("Morrowind.ini"), "[General]\n").unwrap();
        Self { root }
    }

    /// The GUI of this folder, with the fixed machine and no status toast: the toast lives
    /// 5 seconds from the start, so whether a picture shows it would depend on time.
    ///
    /// A debug build of egui marks a rect whose widget id changed since the frame before, as a
    /// change of tab does; the release build that players get has no such marks, so they are
    /// off here. The marks of an id used twice in one frame stay on.
    pub(crate) fn app(&self, egui_ctx: &egui::Context) -> GuiApp {
        let mut app = GuiApp::with_machine(egui_ctx, self.root.clone(), &FixedMachine).unwrap();
        app.ui.feedback.text.clear();
        egui_ctx.all_styles_mut(|style| style.debug.warn_if_rect_changes_id = false);
        app
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Draws the current frame and compares it with the reference `name`.
///
/// kittest clears its texture to transparent and does not call [`eframe::App::clear_color`].
/// eframe clears the window with that colour and blends egui's premultiplied colours over it, so
/// the picture is put over the same colour here.
fn snapshot<App: eframe::App>(harness: &mut Harness<'_, App>, results: &mut SnapshotResults, name: &str) {
    let visuals = harness.ctx.global_style().visuals.clone();
    let clear = harness.state().clear_color(&visuals).map(|channel| channel * 255.0);

    let mut picture = match harness.render() {
        Ok(picture) => picture,
        Err(err) => {
            results.add(Err(SnapshotError::RenderError { err }));
            return;
        }
    };
    for pixel in picture.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        let uncovered = 1.0 - f32::from(alpha) / 255.0;
        let over = |premultiplied: u8, background: f32| {
            (f32::from(premultiplied) + background * uncovered).round().min(255.0) as u8
        };
        pixel.0 = [over(red, clear[0]), over(green, clear[1]), over(blue, clear[2]), 255];
    }

    results.add(try_image_snapshot_options(&picture, name, harness.options()));
}

#[test]
fn the_panes_of_the_main_window() {
    let fixture = Fixture::new("main");
    let mut harness = Harness::builder()
        .with_size(MAIN_WINDOW_SIZE)
        .build_eframe(|creation| fixture.app(&creation.egui_ctx));
    let mut results = SnapshotResults::new();

    for (pane, name) in [
        (Pane::Graphics, "main_graphics"),
        (Pane::DistantLand, "main_distant_land"),
        (Pane::InGame, "main_in_game"),
        (Pane::Config, "main_config"),
        (Pane::Instructions, "main_instructions"),
    ] {
        harness.state_mut().ui.selected_pane = pane;
        harness.run();
        snapshot(&mut harness, &mut results, name);
    }

    // The Distant Land page scrolls in the window: a tall window shows all of it.
    harness.state_mut().ui.selected_pane = Pane::DistantLand;
    harness.set_size(egui::vec2(MAIN_WINDOW_SIZE.x, DISTANT_LAND_PAGE_HEIGHT));
    harness.run();
    snapshot(&mut harness, &mut results, "main_distant_land_whole");

    results.unwrap();
}
