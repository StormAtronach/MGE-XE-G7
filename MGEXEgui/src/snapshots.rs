//! Off-screen snapshot tests of the main window and the generator window (the owner's D1204).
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

use distantland::{DistantLandGpuMemoryEstimate, GenerationStage};
use eframe::egui;
use egui_kittest::{Harness, SnapshotError, SnapshotResults, kittest::Queryable, try_image_snapshot_options};
use mge_config::{DEFAULT_DOCUMENT, FILE_NAME};
use rust_i18n::t;

use crate::{
    app::{GuiApp, Machine},
    distant::{LastRun, PluginChanges},
    generate::{self, Run},
    last_start::LastStart,
    localization::LOCALE_OVERRIDE,
    platform::{DisplayMode, Monitor, RegistrySettings},
    precheck,
    ui::{GenTab, GeneratorState, Pane, Phase, SAVE_BAR_HEIGHT, SIDE_LIST_W, generator_close_question, render_for_snapshot},
};

/// The start size of the main window (main.rs), with the side list and the save bar.
const MAIN_WINDOW_SIZE: egui::Vec2 = egui::vec2(724.0 + SIDE_LIST_W, 524.0 + SAVE_BAR_HEIGHT);

/// The start size of the generator window (`GuiApp::show_generator`).
const GENERATOR_WINDOW_SIZE: egui::Vec2 = egui::vec2(580.0, 500.0);

/// The texture limit of the generator's size pickers, in place of the GPU's.
const MAX_TEXTURE_DIMENSION: u32 = 16384;

const MIB: u64 = 1024 * 1024;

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

    fn game_running(&self) -> bool {
        false
    }

    fn save_pixel_shader(&self, _disable_mge: bool) -> anyhow::Result<()> {
        Ok(())
    }
}

/// The fixed machine while Morrowind runs.
pub(crate) struct RunningGame;

impl Machine for RunningGame {
    fn registry(&self) -> RegistrySettings {
        FixedMachine.registry()
    }

    fn monitors(&self) -> Vec<Monitor> {
        FixedMachine.monitors()
    }

    fn display_modes(&self, device: Option<&str>) -> Vec<DisplayMode> {
        FixedMachine.display_modes(device)
    }

    fn last_start(&self) -> Option<LastStart> {
        FixedMachine.last_start()
    }

    fn game_running(&self) -> bool {
        true
    }

    fn save_pixel_shader(&self, disable_mge: bool) -> anyhow::Result<()> {
        FixedMachine.save_pixel_shader(disable_mge)
    }
}

/// A Morrowind folder in temp: the default mgeXE.toml with the English locale, an empty
/// Morrowind.ini, an empty `Data Files`, and no distant land. Removed at the end of the test.
pub(crate) struct Fixture {
    pub(crate) root: PathBuf,
}

impl Fixture {
    pub(crate) fn new(name: &str) -> Self {
        // The variable wins over the file's language, and the pictures are of the English text.
        assert!(
            std::env::var_os(LOCALE_OVERRIDE).is_none(),
            "{LOCALE_OVERRIDE} is set: the snapshot tests need the English text"
        );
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
        self.app_with(egui_ctx, Box::new(FixedMachine))
    }

    /// [`Self::app`] with another machine.
    pub(crate) fn app_with(&self, egui_ctx: &egui::Context, machine: Box<dyn Machine>) -> GuiApp {
        let mut app = GuiApp::with_machine(egui_ctx, self.root.clone(), machine).unwrap();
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

/// The picture name of each page: `main_` and the page's text key.
fn page_picture(pane: Pane) -> String {
    let key = pane.translation_key();
    format!("main_{}", key.strip_prefix("pages.").unwrap_or(key))
}

#[test]
fn the_pages_of_the_main_window() {
    let fixture = Fixture::new("main");
    let mut harness = Harness::builder()
        .with_size(MAIN_WINDOW_SIZE)
        .build_eframe(|creation| fixture.app(&creation.egui_ctx));
    let mut results = SnapshotResults::new();

    // The window opens on Home.
    assert_eq!(harness.state().ui.selected_pane, Pane::Home);
    for pane in Pane::ALL {
        let name = page_picture(pane);
        harness.state_mut().ui.selected_pane = pane;
        harness.run();
        snapshot(&mut harness, &mut results, &name);
        // A page that only shows the settings makes no change: the save bar stays empty.
        assert_eq!(harness.state().unsaved_changes(), Vec::<String>::new(), "{name}");
    }

    // Home after a run of the generator: its time, its plugins, and the changes since. The
    // fixture has no distant land, so the state is set here and put back after the picture.
    let pane = harness.state().ui.selected_pane;
    let status = harness.state().ui.distant.status.clone();
    let distant = &mut harness.state_mut().ui.distant;
    distant.status.complete = true;
    distant.status.missing.clear();
    distant.status.last_run = Some(LastRun {
        made: Some("2026-12-10 23:40".to_owned()),
        plugins: Some(["Morrowind.esm", "Tribunal.esm", "Bloodmoon.esm"].map(str::to_owned).to_vec()),
    });
    distant.plugin_changes = Some(Ok(PluginChanges {
        added_or_removed: 1,
        order_changed: true,
    }));
    harness.state_mut().ui.selected_pane = Pane::Home;
    harness.run();
    snapshot(&mut harness, &mut results, "main_home_last_run");
    harness.state_mut().ui.distant.status = status;
    harness.state_mut().ui.distant.plugin_changes = None;
    harness.state_mut().ui.selected_pane = pane;

    // "Find a setting" lists the settings that match, over the page; a click opens the page of
    // the setting and empties the field.
    harness.state_mut().ui.find = "fog".to_owned();
    harness.run();
    snapshot(&mut harness, &mut results, "main_find");
    harness.get_by_label(&t!("setting.fog_above_start")).click();
    harness.run();
    assert_eq!(harness.state().ui.selected_pane, Pane::SkyAndWeather);
    assert!(harness.state().ui.find.is_empty());

    // The close question (D1189) with "Always save on exit" (D1209), over one change.
    harness.state_mut().ui.selected_pane = Pane::Help;
    harness.state_mut().settings.mge.render.fov += 5.0;
    harness.state_mut().ui.save_bar.close_question = true;
    harness.run();
    snapshot(&mut harness, &mut results, "main_close_question");

    results.unwrap();
}

/// The generator window alone, drawn as eframe draws its viewport. The app is there for its
/// clear colour: eframe clears every viewport of the GUI with it.
struct GeneratorWindow {
    app: GuiApp,
    generator: GeneratorState,
}

impl eframe::App for GeneratorWindow {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        render_for_snapshot(ui, &mut self.generator);
        if self.generator.close_question {
            generator_close_question(ui.ctx(), true);
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }
}

/// The progress view at `stage`.
fn generating(stage: GenerationStage, cancel_requested: bool, writing: bool) -> Phase {
    let (index, key) = generate::stage_progress(stage);
    let run = Run::without_worker();
    if cancel_requested {
        run.request_cancel();
    }
    Phase::Generating {
        run,
        index,
        label: t!(key).into_owned(),
        writing,
    }
}

#[test]
fn the_views_of_the_generator_window() {
    let fixture = Fixture::new("generator");
    let mut harness = Harness::builder().with_size(GENERATOR_WINDOW_SIZE).build_eframe(|creation| {
        // The app installs the style and the locale, and loads the job, as before a real open.
        let app = fixture.app(&creation.egui_ctx);
        let mut generator = GeneratorState::new(&fixture.root, &app.job, Phase::Editing);
        generator.max_texture_dimension = Some(MAX_TEXTURE_DIMENSION);
        GeneratorWindow { app, generator }
    });
    let mut results = SnapshotResults::new();

    for (tab, name) in [
        (GenTab::Plugins, "generator_plugins"),
        (GenTab::Grass, "generator_grass"),
        (GenTab::Landscape, "generator_landscape"),
        (GenTab::Statics, "generator_statics"),
        (GenTab::Advanced, "generator_advanced"),
    ] {
        harness.state_mut().generator.tab = tab;
        harness.run();
        snapshot(&mut harness, &mut results, name);
    }

    // The question at a close with unsaved generator settings.
    harness.state_mut().generator.tab = GenTab::Plugins;
    harness.state_mut().generator.close_question = true;
    harness.run();
    snapshot(&mut harness, &mut results, "generator_close_question");
    harness.state_mut().generator.close_question = false;

    let estimate = DistantLandGpuMemoryEstimate {
        static_geometry_bytes: 1536 * MIB,
        static_texture_bytes: 640 * MIB,
        terrain_geometry_bytes: 96 * MIB,
        terrain_texture_bytes: 256 * MIB,
    };
    for (phase, name) in [
        (
            generating(GenerationStage::ParsePlugins, false, false),
            "generator_generating",
        ),
        (generating(GenerationStage::ParsePlugins, true, false), "generator_cancelling"),
        (
            generating(GenerationStage::WriteStaticMeshes, false, true),
            "generator_writing",
        ),
        (
            Phase::Finished {
                warnings: Vec::new(),
                gpu_memory: Some(estimate),
                vram_bytes: Some(8 * 1024 * MIB),
            },
            "generator_finished",
        ),
        (
            Phase::Failed {
                message: t!("generator.messages.output_in_use").into_owned(),
            },
            "generator_failed",
        ),
        (
            Phase::Consent {
                message: precheck::MSG_OLD_OR_CORRUPT,
            },
            "generator_consent",
        ),
        (
            Phase::Blocked {
                message: precheck::MSG_NEWER_FORMAT,
            },
            "generator_blocked",
        ),
    ] {
        harness.state_mut().generator.phase = phase;
        harness.run();
        snapshot(&mut harness, &mut results, name);
    }

    results.unwrap();
}
