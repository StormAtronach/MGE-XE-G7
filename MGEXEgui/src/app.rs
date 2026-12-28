use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail};
use eframe::egui::{self, Color32, Stroke};
use rust_i18n::t;

use distantland::GenerationJob;

use crate::{
    config::{self, AppSettings, SettingsStore},
    distant::DistantLandStatus,
    job,
    last_start::LastStart,
    localization,
    platform::{self, DisplayMode, Monitor, RegistrySettings},
    shaders::ShaderCatalog,
    style,
    ui::UiState,
};

/// The name of the generator's changes in the save bar: the `[generation]` table.
const GENERATOR_CHANGES: &str = "generation";

/// How long a non-error status message stays on screen.
const STATUS_LIFETIME: Duration = Duration::from_secs(5);

/// The settings as the files have them after the last load or save. The save bar compares the
/// live settings with them, and Undo puts them back.
#[derive(Clone)]
pub(crate) struct SavedSettings {
    pub(crate) settings: AppSettings,
    pub(crate) registry: RegistrySettings,
}

/// What a request to close the window does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseAction {
    Close,
    /// Save the changes, then close; a failed save keeps the window open.
    SaveAndClose,
    /// Ask Save, Don't save or Cancel. While the game runs, Save is off.
    Ask {
        save_allowed: bool,
    },
}

/// The owner's close rules (W336): a close with changes asks Save, Don't save or Cancel
/// (D1189). With "Always save on exit" (D1209), it saves and asks nothing. While the game runs,
/// nothing can be saved, so the close asks.
pub(crate) fn close_action(has_changes: bool, game_running: bool, save_on_exit: bool) -> CloseAction {
    if !has_changes {
        CloseAction::Close
    } else if save_on_exit && !game_running {
        CloseAction::SaveAndClose
    } else {
        CloseAction::Ask {
            save_allowed: !game_running,
        }
    }
}

/// The facts of the machine that the window reads at its start. The GUI reads them from
/// Windows ([`WindowsMachine`]); the snapshot tests give fixed values, so that a picture does
/// not depend on the machine that runs the test.
pub(crate) trait Machine {
    /// The game's display settings in the registry, before the profile's values.
    fn registry(&self) -> RegistrySettings;
    /// The monitors in the order of the game's adapters.
    fn monitors(&self) -> Vec<Monitor>;
    /// The display modes of the monitor `device`, or of the primary monitor for `None`.
    fn display_modes(&self, device: Option<&str>) -> Vec<DisplayMode>;
    /// The renderer of the game's last start.
    fn last_start(&self) -> Option<LastStart>;
    /// Whether Morrowind runs. The GUI writes no file while it runs.
    fn game_running(&self) -> bool;
    /// The largest square texture of the adapter, in texels. `None` when it cannot be queried.
    fn max_texture_dimension(&self) -> Option<u32>;
    /// Writes the registry's `Pixelshader` flag, the part of a save outside the files.
    fn save_pixel_shader(&self, disable_mge: bool) -> Result<()>;
}

/// The machine that the GUI runs on.
pub(crate) struct WindowsMachine;

impl Machine for WindowsMachine {
    fn registry(&self) -> RegistrySettings {
        RegistrySettings::load_registry()
    }

    fn monitors(&self) -> Vec<Monitor> {
        platform::monitors()
    }

    fn display_modes(&self, device: Option<&str>) -> Vec<DisplayMode> {
        platform::display_modes(device)
    }

    fn last_start(&self) -> Option<LastStart> {
        LastStart::load()
    }

    fn game_running(&self) -> bool {
        platform::morrowind_is_running()
    }

    fn max_texture_dimension(&self) -> Option<u32> {
        platform::max_texture_dimension()
    }

    fn save_pixel_shader(&self, disable_mge: bool) -> Result<()> {
        platform::save_pixel_shader(disable_mge)
    }
}

pub struct GuiApp {
    pub store: SettingsStore,
    pub settings: AppSettings,
    pub registry: RegistrySettings,
    pub(crate) saved: SavedSettings,
    /// The renderer of the game's last start, read at the start and at a reload.
    pub last_start: Option<LastStart>,
    /// Distant-land generation settings, in the form they are persisted in:
    /// paths relative as written, never rebased. The Distant land page seeds its
    /// editable copy from this; consumers resolve against `store.root()` at the
    /// point of use, and a resolved job is never written back because absolute
    /// paths would make the file valid on one install only.
    pub job: GenerationJob,
    /// Malformed TOML must not be overwritten by an implicit default job.
    pub(crate) job_writes_disabled: bool,
    pub(crate) ui: UiState,
    /// The machine's facts. The window asks it again whether the game runs.
    pub(crate) machine: Box<dyn Machine>,
}

impl GuiApp {
    pub fn new(creation: &eframe::CreationContext<'_>, root: PathBuf) -> Result<Self> {
        Self::with_machine(&creation.egui_ctx, root, Box::new(WindowsMachine))
    }

    /// [`Self::new`] with the machine's facts from `machine`.
    pub(crate) fn with_machine(egui_ctx: &egui::Context, root: PathBuf, machine: Box<dyn Machine>) -> Result<Self> {
        style::install(egui_ctx);
        let (store, mut settings, shader_catalog) = load_settings(&root)?;
        let config_diagnostic = store.diagnostic().map(str::to_owned);
        let mut load_warnings = store
            .warnings()
            .iter()
            .map(|warning| format!("{}: {}", warning.path, warning.message))
            .collect::<Vec<_>>();
        localization::apply_saved_locale(&mut settings.mge.gui.language);

        // The stored tick is only meaningful when the generated set is usable:
        // without this the tab opens fully enabled over data the runtime will
        // refuse, and the first click on the checkbox bounces back. The file keeps
        // its value until the player saves: with no usable data distant land is
        // off in game whatever the configuration says, and a successful
        // generation run turns it straight back on.
        let distant_status = DistantLandStatus::inspect(&root);
        settings.mge.distant_land.enabled &= distant_status.complete;

        let registry = machine.registry().with_profile_values(store.morrowind());
        // The resolution dialog offers the modes of the monitor that the game's Adapter chooses.
        let monitors = machine.monitors();
        let display_modes = machine
            .display_modes(platform::adapter_monitor(&monitors, registry.adapter).map(|monitor| monitor.device.as_str()));
        let job_load = job::load(&root);
        let job_error = job_load.error;
        let legacy_job_present = job_load.legacy_present;
        load_warnings.extend(job_load.warnings);

        let mut app = Self {
            store,
            saved: SavedSettings {
                settings: settings.clone(),
                registry,
            },
            settings,
            registry,
            last_start: machine.last_start(),
            job: job_load.job,
            job_writes_disabled: job_error.is_some(),
            ui: UiState::new(
                monitors,
                display_modes,
                shader_catalog,
                distant_status,
                Instant::now() + STATUS_LIFETIME,
            ),
            machine,
        };
        app.sync_derived_settings();
        app.refresh_plugin_changes();
        // The values that the load derives are no change of the player: the save bar does not
        // count them. A save writes them with the player's changes.
        app.mark_saved();
        if let Some(error) = config_diagnostic {
            app.set_error(error);
        } else if let Some(error) = job_error {
            // Sticky, and deliberately louder than the routine load message it
            // replaces: the host reads this same file at game launch and stops
            // at `JobInvalid`, so the damage is not confined to the GUI.
            app.set_error(error);
        } else {
            if legacy_job_present {
                load_warnings.push(t!("generator.messages.legacy_job_notice").into_owned());
            }
            if !load_warnings.is_empty() {
                app.set_warning(load_warnings.join("\n"));
            }
        }
        Ok(app)
    }

    /// Re-derive the settings that are computed from state living outside
    /// `mgeXE.toml`. Call after any load that replaces `self.settings`: the
    /// screen resolution lives in Morrowind.ini and can change without the GUI,
    /// so a stored Auto FOV value is only as good as the resolution it was
    /// written for.
    pub fn sync_derived_settings(&mut self) {
        localization::apply_saved_locale(&mut self.settings.mge.gui.language);
        config::refresh_auto_fov(&mut self.settings.mge, self.registry.width, self.registry.height);
        self.derive_distant_settings();
    }

    /// Takes the live settings as the saved ones.
    fn mark_saved(&mut self) {
        self.saved = SavedSettings {
            settings: self.settings.clone(),
            registry: self.registry,
        };
    }

    /// Takes the live settings as the saved ones after a load of the files. The registry
    /// settings stay: the load does not read them again.
    pub(crate) fn mark_settings_loaded(&mut self) {
        self.saved.settings = self.settings.clone();
    }

    /// The changes that are not saved, by the names that the save bar shows.
    pub(crate) fn unsaved_changes(&self) -> Vec<String> {
        let mut changes = self.settings.changed_paths(&self.saved.settings);
        changes.extend(
            self.registry
                .changed_keys(&self.saved.registry)
                .into_iter()
                .map(str::to_owned),
        );
        if self.generator_changed() {
            changes.push(GENERATOR_CHANGES.to_owned());
        }
        changes
    }

    /// The guard of each write. While the game runs, the GUI writes nothing: the game's own
    /// save refuses an mgeXE.toml that changed after the game read it.
    pub(crate) fn allow_persistence(&mut self) -> bool {
        if self.machine.game_running() {
            self.set_error(t!("messages.morrowind_running"));
            return false;
        }
        true
    }

    /// Saves all changes. Returns true when all files and the registry took them.
    pub(crate) fn save_now(&mut self) -> bool {
        if !self.allow_persistence() {
            return false;
        }
        let file_results = self.store.save(&self.settings, &self.saved.settings);
        let disable_mge = self.settings.mge.runtime.disabled;
        let registry_result = self
            .registry
            .save_to_profile(self.store.morrowind(), disable_mge)
            .context("write the display settings to Morrowind.ini")
            .and_then(|()| self.machine.save_pixel_shader(disable_mge));

        // Each part that a file took is saved, also when another part failed.
        if file_results.toml.is_ok() {
            self.saved.settings.mge = self.settings.mge.clone();
            self.saved.settings.input = self.settings.input.clone();
        }
        if file_results.morrowind_ini.is_ok() {
            self.saved.settings.ini = self.settings.ini.clone();
        }
        if file_results.shader_values.is_ok() {
            self.saved.settings.shader_values = self.settings.shader_values.clone();
        }
        if registry_result.is_ok() {
            self.saved.registry = self.registry;
        }

        let mut errors = Vec::new();
        if let Err(error) = file_results.toml {
            errors.push(format!("mgeXE.toml: {error:#}"));
        }
        if let Err(error) = file_results.morrowind_ini {
            errors.push(format!("Morrowind.ini: {error:#}"));
        }
        if let Err(error) = file_results.shader_values {
            errors.push(format!("{error:#}"));
        }
        if let Err(error) = self.save_changed_generator() {
            errors.push(format!("{}: {error:#}", t!("setting.generation")));
        }
        match (errors.is_empty(), registry_result) {
            (true, Ok(())) => {
                self.set_success(t!("messages.settings_saved"));
                true
            }
            // Every MGE setting made it to disk; name the display mode and
            // the registry's Pixelshader flag, which did not.
            (true, Err(error)) => {
                self.set_error(t!("messages.registry_save_failed", error = format!("{error:#}")));
                false
            }
            (false, registry_result) => {
                if let Err(error) = registry_result {
                    errors.push(format!("Morrowind display settings: {error:#}"));
                }
                self.set_error(t!("messages.config_save_failed", error = errors.join("\n")));
                false
            }
        }
    }

    /// Puts back the settings of the last load or save.
    pub(crate) fn undo_changes(&mut self) {
        let adapter_changed = self.registry.adapter != self.saved.registry.adapter;
        self.settings = self.saved.settings.clone();
        self.registry = self.saved.registry;
        self.close_tool();
        self.reset_generator();
        if adapter_changed {
            let monitor = platform::adapter_monitor(&self.ui.graphics.monitors, self.registry.adapter);
            self.ui.graphics.display_modes = platform::display_modes(monitor.map(|monitor| monitor.device.as_str()));
        }
        // The language of the window follows the setting.
        localization::apply_saved_locale(&mut self.settings.mge.gui.language);
    }

    /// Reads the generated distant-land set again and saves the changes of the generation at
    /// once, with no question (the owner's rule for W336). Only these changes go to
    /// mgeXE.toml: the player's other changes stay unsaved. Call it after a successful run
    /// only.
    ///
    /// While the game runs, the changes stay in the live settings, and the save bar shows them.
    pub(crate) fn save_generation_result(&mut self) -> Result<()> {
        self.ui.distant.status = DistantLandStatus::inspect(self.store.root());
        self.refresh_plugin_changes();
        let status = &self.ui.distant.status;
        config::apply_generation_result(&mut self.settings.mge, status);
        if self.machine.game_running() {
            bail!("{}", t!("messages.morrowind_running"));
        }

        self.store
            .save_mge_change(|file| config::apply_generation_result(file, status))
            .context("save the distant-land settings of the generation")?;
        config::apply_generation_result(&mut self.saved.settings.mge, status);
        Ok(())
    }

    pub(crate) fn reset_now(&mut self, clear: bool) {
        if !self.allow_persistence() {
            return;
        }
        match self.store.reset(clear) {
            Ok(settings) => {
                self.settings = settings;
                self.sync_derived_settings();
                self.mark_settings_loaded();
                self.set_success(t!("messages.defaults_restored"));
            }
            Err(error) => self.set_error(t!("messages.reset_failed", error = format!("{error:#}"))),
        }
    }

    pub(crate) fn import_now(&mut self) {
        if !self.allow_persistence() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter(t!("config.file_filter").as_ref(), &["toml"])
            .pick_file()
        else {
            return;
        };
        match self.store.import_mge(&path) {
            Ok(settings) => {
                self.settings = settings;
                self.sync_derived_settings();
                self.mark_settings_loaded();
                self.set_success(t!("messages.config_imported", path = path.display()));
            }
            Err(error) => self.set_error(t!("messages.import_failed", error = format!("{error:#}"))),
        }
    }

    pub(crate) fn export_now(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("mgeXE.toml")
            .add_filter(t!("config.file_filter").as_ref(), &["toml"])
            .save_file()
        else {
            return;
        };
        match self.store.export_mge(&path, &self.settings) {
            Ok(()) => self.set_success(t!("messages.config_exported", path = path.display())),
            Err(error) => self.set_error(t!("messages.export_failed", error = format!("{error:#}"))),
        }
    }

    fn set_status(&mut self, title: impl Into<String>, text: impl Into<String>, color: Color32, lifetime: Option<Duration>) {
        self.ui.feedback.title = title.into();
        self.ui.feedback.text = text.into();
        self.ui.feedback.color = color;
        self.ui.feedback.expiry = lifetime.map(|lifetime| Instant::now() + lifetime);
    }

    pub fn set_error(&mut self, error: impl Into<String>) {
        // Sticky: a failed import or save must not scroll past unnoticed.
        self.set_status(t!("feedback.error"), error, style::BAD, None);
    }

    pub fn set_success(&mut self, message: impl Into<String>) {
        self.set_status(t!("feedback.success"), message, style::GOOD, Some(STATUS_LIFETIME));
    }

    pub fn set_warning(&mut self, message: impl Into<String>) {
        self.set_status(t!("feedback.warning"), message, style::WARN, None);
    }

    /// Renders the UI feedback message as a floating toast in the bottom-right corner.
    ///
    /// Deliberately not a status strip along the bottom: every tab is laid out to
    /// fit the window exactly, so a permanent strip would put the tightest tabs
    /// into a scrollbar. An `Area` floats over the panels and costs no layout.
    fn show_status_toast(&mut self, ctx: &egui::Context) {
        if self.ui.feedback.text.is_empty() {
            return;
        }
        if let Some(expiry) = self.ui.feedback.expiry {
            let Some(remaining) = expiry.checked_duration_since(Instant::now()) else {
                self.ui.feedback.text.clear();
                return;
            };
            // Nothing else is animating once the UI settles, so without this the
            // toast would sit there until the next unrelated repaint.
            ctx.request_repaint_after(remaining);
        }

        let viewport = ctx.content_rect();
        let max_width = (viewport.width() * 0.6).min(480.0);
        let max_height = viewport.height() * 0.35;
        let mut dismiss_clicked = false;
        let toast = egui::Area::new(egui::Id::new("mge_status_toast"))
            // Above the save bar, so that it does not cover Save.
            .anchor(
                egui::Align2::RIGHT_BOTTOM,
                egui::vec2(-8.0, -8.0 - crate::ui::SAVE_BAR_HEIGHT),
            )
            .movable(false)
            .sense(egui::Sense::click())
            .show(ctx, |ui| {
                ui.set_max_width(max_width);
                egui::Frame::new()
                    .fill(style::CARD_HEADER)
                    .stroke(Stroke::new(1.0, style::BORDER))
                    .corner_radius(2.0)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        let close_size = ui.spacing().interact_size.y;
                        let header = ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&self.ui.feedback.title)
                                    .color(self.ui.feedback.color)
                                    .strong(),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let close = ui.add_sized(egui::vec2(close_size, close_size), egui::Button::new(""));
                                close.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        ui.is_enabled(),
                                        t!("messages.dismiss"),
                                    )
                                });
                                let visuals = ui.style().interact(&close);
                                let icon_rect = close.rect.shrink(5.0).expand(visuals.expansion);
                                let icon_rect = egui::Rect::from_center_size(icon_rect.center(), icon_rect.size() * 0.5);
                                ui.painter()
                                    .line_segment([icon_rect.left_top(), icon_rect.right_bottom()], visuals.fg_stroke);
                                ui.painter()
                                    .line_segment([icon_rect.right_top(), icon_rect.left_bottom()], visuals.fg_stroke);
                                dismiss_clicked = close.on_hover_text(t!("messages.dismiss")).clicked();
                            });
                        });

                        let header_height = header.response.rect.height() + ui.spacing().item_spacing.y;
                        egui::ScrollArea::vertical()
                            .max_height(max_height - header_height)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&self.ui.feedback.text).color(self.ui.feedback.color),
                                    )
                                    .wrap(),
                                );
                            });
                    });
            })
            .response;

        if dismiss_clicked || toast.on_hover_text(t!("messages.dismiss")).clicked() {
            self.ui.feedback.text.clear();
        }
    }
}

/// Loads the settings and scans the shaders for the window.
///
/// The shader chain stays as it is in the file. The catalog has the `.wgsl` files of the shader
/// folder. Outside Mod Organizer, it does not have the files of its mods. So a shader that is not
/// in the catalog can still work.
fn load_settings(root: &Path) -> Result<(SettingsStore, AppSettings, ShaderCatalog)> {
    let (store, settings) = SettingsStore::load(root)?;
    let shader_catalog = ShaderCatalog::scan(root);
    Ok((store, settings, shader_catalog))
}

impl eframe::App for GuiApp {
    // No `logic` pass: `pump_generator` reads the worker channel of a generation run on every
    // page, and the key remapper polls its own `KeyCapture` from
    // `show_remap_dialog`. Nothing is left to pump centrally.

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.pump_generator(ui.ctx());
        self.handle_close_request(ui.ctx());
        self.show_save_bar(ui);
        self.show_main_ui(ui);
        self.show_dialogs(ui.ctx(), frame);
        self.show_status_toast(ui.ctx());
    }

    // No `on_exit` save: a close with changes asks first (`handle_close_request`).

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        style::APP_BG.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        process::Command,
        time::{SystemTime, UNIX_EPOCH},
    };

    use mge_config::{ConfigDocument, DEFAULT_DOCUMENT, FILE_NAME};

    use super::*;

    const CHAIN_ROOT_VARIABLE: &str = "MGE_XE_TEST_SHADER_CHAIN_ROOT";
    const DEFAULT_CHAIN: &str = r#"chain = ["SSAO S_A", "Sunshafts", "Bloom"]"#;

    /// W699: the chain has a shader with no file and a shader with only an `.fx` file. Both stay
    /// in their places when the settings load, the player adds a shader and the settings are
    /// saved. W700: a shader with only a `.wgsl` file is in the catalog.
    #[test]
    fn shaders_without_a_wgsl_file_stay_in_the_saved_chain() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = env::temp_dir().join(format!("mge-gui-shader-chain-{nonce}"));
        let shaders = root.join("Data Files").join("shaders").join("XEshaders");
        fs::create_dir_all(&shaders).unwrap();
        for (name, category) in [
            ("Only Wgsl", "scene"),
            ("Sunshafts", "atmosphere"),
            ("Depth of Field", "lens"),
            ("Bloom", "sensor"),
        ] {
            let source = format!("//! interface: mge-xe-wgsl 1\n//! passes: main\n//! category: {category}");
            fs::write(shaders.join(format!("{name}.wgsl")), source).unwrap();
        }
        fs::write(shaders.join("Only Fx.fx"), "technique T0 { }").unwrap();

        let chain = r#"chain = ["Only Fx", "Only Wgsl", "Sunshafts", "No File", "Bloom"]"#;
        assert!(DEFAULT_DOCUMENT.contains(DEFAULT_CHAIN));
        let config_path = root.join(FILE_NAME);
        fs::write(&config_path, DEFAULT_DOCUMENT.replace(DEFAULT_CHAIN, chain)).unwrap();
        fs::write(root.join("Morrowind.ini"), "[General]\n").unwrap();

        // The save writes `.\Morrowind.ini`, so it runs in a process of its own in `root`.
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "app::tests::shaders_without_a_wgsl_file_stay_in_the_saved_chain_child",
            ])
            .arg("--nocapture")
            .env(CHAIN_ROOT_VARIABLE, &root)
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );

        // The child adds "Depth of Field", so this also shows that the child ran.
        assert_eq!(
            ConfigDocument::open(&config_path).settings().shaders.chain,
            ["Only Fx", "Only Wgsl", "Sunshafts", "No File", "Depth of Field", "Bloom"]
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shaders_without_a_wgsl_file_stay_in_the_saved_chain_child() {
        let Some(root) = env::var_os(CHAIN_ROOT_VARIABLE).map(PathBuf::from) else {
            return;
        };
        let (mut store, mut settings, shader_catalog) = load_settings(&root).unwrap();
        let saved = settings.clone();
        let chain = &mut settings.mge.shaders.chain;
        assert_eq!(*chain, ["Only Fx", "Only Wgsl", "Sunshafts", "No File", "Bloom"]);
        assert!(shader_catalog.get("Only Wgsl").is_some());
        assert!(shader_catalog.get("Only Fx").is_none());
        assert!(shader_catalog.get("No File").is_none());

        shader_catalog.insert_sorted(chain, "Depth of Field");
        store.save(&settings, &saved).toml.unwrap();
    }

    #[test]
    fn a_close_asks_only_when_there_are_changes() {
        for save_on_exit in [false, true] {
            assert_eq!(close_action(false, false, save_on_exit), CloseAction::Close);
            assert_eq!(close_action(false, true, save_on_exit), CloseAction::Close);
            assert_eq!(
                close_action(true, true, save_on_exit),
                CloseAction::Ask { save_allowed: false }
            );
        }
        assert_eq!(close_action(true, false, false), CloseAction::Ask { save_allowed: true });
        assert_eq!(close_action(true, false, true), CloseAction::SaveAndClose);
    }
}
