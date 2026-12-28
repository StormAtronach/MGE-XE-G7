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
    ui::{GeneratorState, Pane, Phase, Section, WINDOW_SIZE},
};

/// The start size of the main window (main.rs).
const MAIN_WINDOW_SIZE: egui::Vec2 = egui::vec2(WINDOW_SIZE[0], WINDOW_SIZE[1]);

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

    fn max_texture_dimension(&self) -> Option<u32> {
        Some(MAX_TEXTURE_DIMENSION)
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

    fn max_texture_dimension(&self) -> Option<u32> {
        FixedMachine.max_texture_dimension()
    }

    fn save_pixel_shader(&self, disable_mge: bool) -> anyhow::Result<()> {
        FixedMachine.save_pixel_shader(disable_mge)
    }
}

/// A Morrowind folder in temp: the default mgeXE.toml with the English locale, an empty
/// Morrowind.ini, a `Data Files` with only the shaders of the package, and no distant land. Removed at the end of the test.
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
        // The shaders of the package, for the lists of the Shaders page.
        let folder = "Data Files/shaders/XEshaders";
        std::fs::create_dir_all(root.join(folder)).unwrap();
        let package = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../assets")
            .join(folder);
        for file in std::fs::read_dir(package).unwrap() {
            let file = file.unwrap();
            std::fs::copy(file.path(), root.join(folder).join(file.file_name())).unwrap();
        }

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

    // The window opens on the generator (D1495).
    assert_eq!(harness.state().ui.selected_pane, Pane::DistantLand);
    wait_for_grass_scan(&mut harness);
    for pane in Pane::ALL {
        let name = page_picture(pane);
        harness.state_mut().ui.selected_pane = pane;
        harness.run();
        snapshot(&mut harness, &mut results, &name);
        // A page that only shows the settings makes no change: the save bar stays empty.
        assert_eq!(harness.state().unsaved_changes(), Vec::<String>::new(), "{name}");
    }

    // Each folding part, open alone, and each editor that takes the place of the page.
    for pane in Pane::ALL {
        for &section in pane.sections() {
            let ui = &mut harness.state_mut().ui;
            ui.selected_pane = pane;
            ui.open_sections = [section].into();
            harness.run();
            let name = format!("part_{section:?}").to_lowercase();
            snapshot(&mut harness, &mut results, &name);
            assert_eq!(harness.state().unsaved_changes(), Vec::<String>::new(), "{name}");
        }
    }
    // The choice of the layout shows with the PBR maps on.
    harness.state_mut().ui.selected_pane = Pane::Settings;
    harness.state_mut().settings.mge.render.pbr_materials = true;
    harness.run();
    snapshot(&mut harness, &mut results, "settings_pbr");
    harness.state_mut().settings.mge.render.pbr_materials = false;

    harness.state_mut().ui.selected_pane = Pane::Game;
    harness.state_mut().ui.open_sections = [Section::Keys].into();
    harness.run();
    for (button, name) in [
        ("input.card.macro_editor", "tool_macro_editor"),
        ("input.card.key_remapper", "tool_key_remapper"),
    ] {
        harness.get_by_label(&t!(button)).click();
        harness.run();
        snapshot(&mut harness, &mut results, name);
        harness.get_by_label(&t!("sections.back")).click();
        harness.run();
    }
    harness.state_mut().ui.open_sections.clear();

    // "Find a setting" lists the settings that match, over the page; a click opens the page of
    // the setting and empties the field.
    harness.state_mut().ui.find = "fog".to_owned();
    harness.run();
    snapshot(&mut harness, &mut results, "main_find");
    harness.state_mut().ui.find = "subtitles".to_owned();
    harness.run();
    harness.get_by_label(&t!("input.morrowind.subtitles")).click();
    harness.run();
    assert_eq!(harness.state().ui.selected_pane, Pane::Game);
    assert!(harness.state().ui.open_sections.contains(&Section::Game));
    assert!(harness.state().ui.find.is_empty());

    // The close question (D1189) with "Always save on exit" (D1209), over one change.
    harness.state_mut().ui.selected_pane = Pane::Settings;
    harness.state_mut().settings.mge.render.fov += 5.0;
    harness.state_mut().ui.save_bar.close_question = true;
    harness.run();
    snapshot(&mut harness, &mut results, "main_close_question");

    results.unwrap();
}

/// A shader without a `settings` line is in the list of the shaders that mods control. The list is
/// closed until the player opens it, and a package without such a shader has no list.
#[test]
fn the_shaders_that_mods_control() {
    let fixture = Fixture::new("mod-shaders");
    let folder = fixture.root.join("Data Files/shaders/XEshaders");
    for name in ["heathaze", "tew_fogbox", "zz of a mod"] {
        let text = "//! interface: mge-xe-wgsl 1\n//! passes: main\n//! variables: strength f32 = 0\n";
        std::fs::write(folder.join(format!("{name}.wgsl")), text).unwrap();
    }
    let mut harness = Harness::builder()
        .with_size(MAIN_WINDOW_SIZE)
        .build_eframe(|creation| fixture.app(&creation.egui_ctx));
    let mut results = SnapshotResults::new();
    wait_for_grass_scan(&mut harness);

    harness.state_mut().ui.selected_pane = Pane::Shaders;
    harness.run();
    assert!(harness.query_by_label(&t!("shaders.setup.mods_count", count = 3)).is_some());
    assert!(harness.query_by_label_contains("heathaze").is_none());
    harness.get_by_label(&t!("shaders.setup.mods_show")).click();
    harness.run();
    assert!(harness.query_by_label_contains("heathaze").is_some());
    snapshot(&mut harness, &mut results, "shaders_of_mods");
    harness.get_by_label(&t!("shaders.setup.mods_hide")).click();
    harness.run();
    assert!(harness.query_by_label_contains("heathaze").is_none());
    assert_eq!(harness.state().unsaved_changes(), Vec::<String>::new());
    results.unwrap();
}

/// The parameters of a shader, in the window that the button of its row opens.
#[test]
fn the_parameters_of_a_shader() {
    let fixture = Fixture::new("shader-parameters");
    let mut harness = Harness::builder()
        .with_size(MAIN_WINDOW_SIZE)
        .build_eframe(|creation| fixture.app(&creation.egui_ctx));
    let mut results = SnapshotResults::new();
    wait_for_grass_scan(&mut harness);

    harness.state_mut().ui.selected_pane = Pane::Shaders;
    harness.run();
    // The last button is the one of the last row of the active list: Bloom.
    let parameters = t!("shaders.setup.parameters");
    harness.get_all_by_label(&parameters).last().unwrap().click();
    harness.run();
    let app = harness.state_mut();
    let editor = app.ui.shaders.editor.as_ref().unwrap();
    assert_eq!(editor.parameters_of.as_deref(), Some("Bloom"));
    app.settings.shader_values.set("Bloom", "intensity", 0.2);
    harness.run();
    snapshot(&mut harness, &mut results, "shader_parameters");
    assert_eq!(harness.state().unsaved_changes(), ["Bloom: intensity"]);
    harness.get_by_label(&t!("shaders.setup.parameters_reset")).click();
    harness.run();
    let bloom = harness.state().ui.shaders.catalog.get("Bloom").unwrap().options[0].clone();
    assert_eq!((bloom.name.as_str(), bloom.default), ("intensity", 0.12));
    assert_eq!(harness.state().settings.shader_values.get("Bloom", &bloom), bloom.default);
    harness.get_by_label(&t!("common.actions.close")).click();
    harness.run();
    assert!(harness.state().ui.shaders.editor.as_ref().unwrap().parameters_of.is_none());
    harness.state_mut().undo_changes();
    assert_eq!(harness.state().unsaved_changes(), Vec::<String>::new());

    results.unwrap();
}

/// The first frames of the window, up to the end of the scan for grass. The scan runs in a
/// thread, and the page shows a spinner meanwhile: `run` waits for a page that is still.
fn wait_for_grass_scan(harness: &mut Harness<'_, GuiApp>) {
    harness.step();
    while generator(harness).grass_scan.is_running() {
        std::thread::sleep(std::time::Duration::from_millis(5));
        harness.step();
    }
    harness.run();
}

/// The state of the Distant land page, which the harness shows.
fn generator<'a>(harness: &'a mut Harness<'_, GuiApp>) -> &'a mut GeneratorState {
    harness.state_mut().ui.distant.generator.as_mut().unwrap()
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

/// The plugins of [`the_views_of_the_generator`], in load order.
const PLUGINS: [&str; 7] = [
    "Morrowind.esm",
    "Tribunal.esm",
    "Bloodmoon.esm",
    "Example Land.esm",
    "Example Town.esp",
    "Example Trees.esp",
    "Example Grass.esp",
];

#[test]
fn the_views_of_the_generator() {
    let fixture = Fixture::new("generator");
    let mut ini = "[Game Files]\n".to_owned();
    for (index, plugin) in PLUGINS.iter().enumerate() {
        // The load order is the masters, then the plugins, each by the time of the file.
        let file = std::fs::File::create(fixture.root.join("Data Files").join(plugin)).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 + index as u64))
            .unwrap();
        ini += &format!("GameFile{index}={plugin}\n");
    }
    std::fs::write(fixture.root.join("Morrowind.ini"), ini).unwrap();

    let mut harness = Harness::builder()
        .with_size(MAIN_WINDOW_SIZE)
        .build_eframe(|creation| fixture.app(&creation.egui_ctx));
    let mut results = SnapshotResults::new();
    wait_for_grass_scan(&mut harness);

    // Out of date after a run, with a grass plugin that the player picked.
    let distant = &mut harness.state_mut().ui.distant;
    distant.status.complete = true;
    distant.status.version = Some(distantland::MGE_DL_VERSION);
    distant.status.missing.clear();
    distant.status.last_run = Some(LastRun {
        made: Some("2026-12-10 23:40".to_owned()),
        plugins: Some(PLUGINS[..5].iter().map(|&name| name.to_owned()).collect()),
    });
    distant.plugin_changes = Some(Ok(PluginChanges {
        added: vec!["Example Trees.esp".to_owned()],
        removed: vec!["Example Old Town.esp".to_owned()],
        order_changed: true,
    }));
    let universe = &mut generator(&mut harness).universe;
    universe.entries.last_mut().unwrap().grass = true;
    universe.refresh_enabled();
    harness.run();
    snapshot(&mut harness, &mut results, "generator_out_of_date");
    // The pick is a change of the generator, and only that.
    assert_eq!(harness.state().unsaved_changes(), ["generation"]);

    harness.get_by_label(&t!("generator.state.what_changed")).click();
    harness.run();
    snapshot(&mut harness, &mut results, "generator_what_changed");
    harness.key_press(egui::Key::Escape);
    harness.run();

    // Ready, with the plugins picked by hand.
    harness.state_mut().ui.distant.plugin_changes = Some(Ok(PluginChanges::default()));
    harness.state_mut().settings.mge.distant_land.enabled = true;
    harness.get_by_label(&t!("generator.plugins.auto_sync")).click();
    harness.run();
    snapshot(&mut harness, &mut results, "generator_by_hand");

    // The advanced options, in a window that is tall enough for all of them.
    harness.get_by_label(&t!("generator.options.title")).click();
    harness.run();
    harness.set_size(egui::vec2(MAIN_WINDOW_SIZE.x, 1700.0));
    harness.run();
    snapshot(&mut harness, &mut results, "generator_advanced_options");
    harness.set_size(MAIN_WINDOW_SIZE);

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
                made: true,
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
    ] {
        generator(&mut harness).phase = phase;
        // Not `run`: the page draws again all the time while a run is in flight.
        harness.run_steps(8);
        snapshot(&mut harness, &mut results, name);
    }

    results.unwrap();
}
