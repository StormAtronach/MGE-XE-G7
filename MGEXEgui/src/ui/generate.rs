//! The Distant land page: the distant land generator. It is the page that the window opens on
//! (D1495). The settings, the progress and the result of a run show in the page.

mod advanced;
mod dirs;
mod grass;
mod grass_scan;
mod landscape;
mod page;
mod plugins;
mod statics;
mod widgets;

use std::path::Path;
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use distantland::{
    DistantLandGpuMemoryEstimate, GenerationJob, OutputPaths, morrowind_data_dirs,
    parse_morrowind_game_files_with_data_dirs, resolve_generation_job_paths, sync_plugins_from_load_order,
};
use eframe::egui::{Align, Button, CentralPanel, Color32, Context, Layout, Panel, ProgressBar, RichText, ScrollArea, Ui};
use rust_i18n::t;

use crate::{
    app::GuiApp,
    distant::PluginChanges,
    generate::{self, Message, Outcome},
    job,
    plugins::PluginUniverse,
    precheck::{self, ExistingTree},
    style,
};

use dirs::PluginDirsEditor;
use grass_scan::GrassScan;

pub(crate) enum Phase {
    /// The settings of the generator.
    Editing,
    /// A run is in flight: the settings are gone and a close of the window is refused. Until
    /// the run writes, a Cancel stops it at the start of its next stage.
    Generating {
        run: generate::Run,
        index: u32,
        label: String,
        /// The run began to write, so a cancel no longer acts.
        writing: bool,
    },
    /// A run finished and left a valid tree.
    Finished {
        /// False when the distant land was already up to date.
        made: bool,
        warnings: Vec<String>,
        gpu_memory: Option<DistantLandGpuMemoryEstimate>,
        /// Dedicated VRAM of the detected GPU, for the memory-pressure warning.
        /// `None` when no adapter could be enumerated (rare, e.g. some virtual
        /// machines); the warning then falls back to fixed byte thresholds.
        vram_bytes: Option<u64>,
    },
    /// A run failed; the page explains why and offers a way back to the settings.
    Failed { message: String },
}

pub(crate) struct GeneratorState {
    /// The working copy that the page edits, in persisted (relative-path) form. The run
    /// form (absolute `output_root`, pinned `Morrowind.ini`, `force_rebuild`) is
    /// derived at Generate time and never written back.
    pub(crate) job: GenerationJob,
    /// The plugins on disk and the live selection, folded back into
    /// `job.plugins`/`job.data_dirs` by `committed_job` on the way to a save or a run. The job
    /// carries only the chosen subset, while the page needs every plugin.
    pub(crate) universe: PluginUniverse,
    /// The settings and picks of the last load or save, as [`Self::edits`] gives them.
    saved_edits: String,
    /// The `Plugin folders…` dialog's working copy, when open.
    pub(crate) dirs_editor: Option<PluginDirsEditor>,
    /// Background groundcover classification of the whole universe, feeding the
    /// Grass list's filter and the Plugins list's annotations.
    pub(crate) grass_scan: GrassScan,
    /// Selected row of the override-file list. Purely a view
    /// concern: the files themselves live in `job.settings.override_files`,
    /// and the index is re-bounds-checked on use rather than kept in step.
    pub(crate) override_selected: Option<usize>,
    /// "Force rebuild": a run-only modifier, never persisted. Cleared from
    /// the saved file by `job::save`'s `finalize_for_persist`.
    pub(crate) force_rebuild: bool,
    /// The distant land that is installed, as the page opened or as the last run left it. Only
    /// a tree of this version may serve as a cache of a run, and a newer one is never replaced.
    pub(crate) existing: ExistingTree,
    /// The "Advanced options" are unfolded.
    pub(crate) advanced_open: bool,
    pub(crate) phase: Phase,
    /// The error line over Generate (validation / save failure). Empty means none.
    pub(crate) error: String,
    /// The information line over Generate (a cancelled run). Empty means none.
    pub(crate) notice: String,
    /// Largest square texture the default adapter can create, queried once. `None` when it
    /// could not be queried (rare). Caps the atlas/control-map size pickers.
    /// See [`crate::platform::max_texture_dimension`].
    max_texture_dimension: Option<u32>,
}

impl GeneratorState {
    /// The page's state from the app's loaded job.
    ///
    /// Both the classification of the installed distant land and the plugin scan happen here,
    /// once rather than once per frame. The scan is also where the job's saved
    /// selection is reconciled against what is actually installed.
    pub(crate) fn open(root: &Path, job: &GenerationJob, max_texture_dimension: Option<u32>) -> Self {
        let universe = PluginUniverse::load(root, job);
        let mut grass_scan = GrassScan::default();
        grass_scan.start(universe.plugin_paths(), universe.data_dirs());
        let mut generator = Self {
            job: job.clone(),
            universe,
            saved_edits: String::new(),
            dirs_editor: None,
            grass_scan,
            override_selected: None,
            force_rebuild: false,
            existing: precheck::classify(&OutputPaths::new(root.join(job::RUNTIME_OUTPUT_ROOT))),
            advanced_open: false,
            phase: Phase::Editing,
            error: String::new(),
            notice: String::new(),
            max_texture_dimension,
        };
        generator.saved_edits = generator.edits();
        generator
    }

    /// Takes the settings and the picks of `job` again, and drops the player's changes.
    fn reset(&mut self, root: &Path, job: &GenerationJob) {
        self.job = job.clone();
        self.universe = PluginUniverse::load(root, job);
        self.grass_scan.start(self.universe.plugin_paths(), self.universe.data_dirs());
        self.dirs_editor = None;
        self.override_selected = None;
        self.error.clear();
        self.saved_edits = self.edits();
    }

    /// The settings and the player's picks as text, to find a change of them. It reads no file:
    /// the save bar asks for it in each frame.
    fn edits(&self) -> String {
        let mut job = self.job.clone();
        self.universe.write_picks(&mut job);
        job::saved_form(&job).unwrap_or_default()
    }

    /// Looks for plugins and for grass again.
    fn rescan(&mut self) {
        self.universe.rescan();
        self.grass_scan
            .rescan(self.universe.plugin_paths(), self.universe.data_dirs());
    }

    /// The job that a save writes, with the live plugin selection in it.
    ///
    /// Under `auto_sync_plugins` the plugin list is re-derived from the live
    /// `Morrowind.ini`, discarding the list `write_into` just produced. That keeps
    /// **one producer** of a synced list: `mgeHost64` calls the same helper with
    /// the same `data_dirs`, and the two must agree byte-for-byte or their cache
    /// fingerprints diverge and each launch regenerates over the other's output.
    ///
    /// `data_dirs` is read back off the job rather than recomputed, so the layers
    /// fed to the helper are exactly the ones just written to the file, the same
    /// value the host will load.
    ///
    /// # Errors
    ///
    /// Returns an error if the load order cannot be read. Save and Generate both
    /// abort: silently generating from an empty or stale selection is worse than
    /// refusing, and `seed_from_active`'s quiet fallback to an empty set is only
    /// appropriate for the page's opening state.
    fn committed_job(&self, root: &Path) -> Result<GenerationJob> {
        let mut job = self.job.clone();
        self.universe.write_into(&mut job);
        sync_plugins(&mut job, root).map_err(|error| {
            anyhow!(
                "{}",
                t!("generator.messages.plugin_sync_failed", error = format!("{error:#}"))
            )
        })?;
        Ok(job)
    }

    fn is_running(&self) -> bool {
        matches!(self.phase, Phase::Generating { .. })
    }
}

/// An outcome bubbled out of the render helpers so the
/// `&mut self` actions (save, generate) run after the page is drawn.
enum Act {
    /// Save the generator settings, then run (D1199: no run without a save).
    Generate,
    /// Ask the run in flight to stop at the start of its next stage.
    CancelRun,
    /// Return from the result of a run to the settings.
    Back,
}

impl GuiApp {
    /// The Distant land page.
    pub(crate) fn show_generator(&mut self, ui: &mut Ui) {
        // Out of `self` while the page draws, because the page also reads and edits the app.
        let mut generator = match self.ui.distant.generator.take() {
            Some(generator) => generator,
            None => GeneratorState::open(self.store.root(), &self.job, self.machine.max_texture_dimension()),
        };

        let act = match &mut generator.phase {
            Phase::Editing => self.show_generator_settings(ui, &mut generator),
            Phase::Generating {
                run,
                index,
                label,
                writing,
            } => render_generating(ui, *index, label, run.cancel_requested(), *writing),
            Phase::Finished {
                made,
                warnings,
                gpu_memory,
                vram_bytes,
            } => render_finished(ui, *made, warnings, *gpu_memory, *vram_bytes),
            Phase::Failed { message } => render_failed(ui, message),
        };
        match act {
            None => {}
            Some(Act::Back) => generator.phase = Phase::Editing,
            Some(Act::Generate) => self.save_and_generate(&mut generator),
            Some(Act::CancelRun) => {
                if let Phase::Generating { run, .. } = &generator.phase {
                    run.request_cancel();
                }
            }
        }
        self.ui.distant.generator = Some(generator);
    }

    /// Reads the results of the background work: the grass scan and the worker of a run. Called
    /// in every frame, on every page.
    pub(crate) fn pump_generator(&mut self, ctx: &Context) {
        let mut result: Option<Outcome> = None;
        {
            let Some(generator) = self.ui.distant.generator.as_mut() else {
                return;
            };
            if generator.grass_scan.poll() {
                // Nothing else drives a repaint while the user is only reading, so
                // without this the annotations would wait for the next input event.
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            let Phase::Generating {
                run,
                index,
                label,
                writing,
            } = &mut generator.phase
            else {
                return;
            };
            loop {
                match run.receiver.try_recv() {
                    Ok(Message::Progress(stage)) => {
                        let (stage_index, key) = generate::stage_progress(stage);
                        *index = stage_index;
                        *label = t!(key).into_owned();
                    }
                    Ok(Message::WritesBegun) => *writing = true,
                    Ok(Message::Done(outcome)) => {
                        result = Some(outcome);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        result = Some(Outcome::Failure {
                            message: t!("generator.messages.worker_stopped").into_owned(),
                        });
                        break;
                    }
                }
            }
        }

        let phase = match result {
            // Still running: keep the loop alive so progress advances without input.
            None => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            Some(Outcome::Success {
                made,
                warnings,
                gpu_memory,
            }) => {
                match self.save_generation_result() {
                    Ok(()) if made => self.set_success(t!("generator.messages.generated").into_owned()),
                    Ok(()) => self.set_success(t!("generator.finished.unchanged_title").into_owned()),
                    Err(error) => self.set_error(t!("generator.messages.result_save_failed", error = format!("{error:#}"))),
                }
                Phase::Finished {
                    made,
                    warnings,
                    gpu_memory,
                    vram_bytes: crate::platform::gpu_dedicated_video_memory_bytes(),
                }
            }
            // The run wrote nothing: back to the settings, and nothing to reconcile.
            Some(Outcome::Cancelled) => Phase::Editing,
            Some(Outcome::OutputInUse) => Phase::Failed {
                message: t!("generator.messages.output_in_use").into_owned(),
            },
            Some(Outcome::Failure { message }) => Phase::Failed { message },
        };
        if let Some(generator) = self.ui.distant.generator.as_mut() {
            match &phase {
                Phase::Finished { .. } => {
                    generator.existing = ExistingTree::Reuse;
                    // The tick is for one run.
                    generator.force_rebuild = false;
                }
                Phase::Editing => generator.notice = t!("generator.messages.cancelled").into_owned(),
                _ => {}
            }
            generator.phase = phase;
        }
    }

    /// Whether a run is in flight: the window must stay open until it ends.
    pub(crate) fn generator_running(&self) -> bool {
        self.ui.distant.generator.as_ref().is_some_and(GeneratorState::is_running)
    }

    /// Whether the generator has changes that are not saved.
    pub(crate) fn generator_changed(&self) -> bool {
        let generator = self.ui.distant.generator.as_ref();
        generator.is_some_and(|generator| generator.edits() != generator.saved_edits)
    }

    /// Saves the generator settings when they have changes: the generator's part of a save.
    pub(crate) fn save_changed_generator(&mut self) -> Result<()> {
        if !self.generator_changed() {
            return Ok(());
        }
        let Some(mut generator) = self.ui.distant.generator.take() else {
            return Ok(());
        };
        let result = self.save_generator_settings(&mut generator);
        self.ui.distant.generator = Some(generator);
        result
    }

    /// Takes the settings of the loaded job again: the generator's part of Undo and Reload.
    pub(crate) fn reset_generator(&mut self) {
        if let Some(generator) = self.ui.distant.generator.as_mut() {
            generator.reset(self.store.root(), &self.job);
        }
    }

    /// Saves the generator settings to the `[generation]` table of mgeXE.toml. The caller
    /// checks that the game does not run.
    fn save_generator_settings(&mut self, generator: &mut GeneratorState) -> Result<()> {
        if self.job_writes_disabled {
            bail!("{}", t!("generator.messages.job_save_blocked_invalid"));
        }
        let job = generator.committed_job(self.store.root())?;
        self.store.save_generation_job(&job::serialize_for_persist(&job)?)?;
        generator.job = job.clone();
        generator.saved_edits = generator.edits();
        self.job = job;
        self.refresh_plugin_changes();
        if let Err(error) = job::remove_legacy(self.store.root()) {
            self.set_warning(t!("generator.messages.legacy_cleanup_failed", error = format!("{error:#}")));
        }
        Ok(())
    }

    /// Generate: saves the generator settings, then starts the run. The reason of a refusal
    /// shows over the button.
    fn save_and_generate(&mut self, generator: &mut GeneratorState) {
        generator.notice.clear();
        generator.error.clear();
        // The game reads the files that a run writes, and its own save refuses an mgeXE.toml
        // that another program wrote after the game read it.
        if self.machine.game_running() {
            generator.error = t!("messages.morrowind_running").into_owned();
            return;
        }
        // D1199: no run without a save, and a failed save stops the run.
        if let Err(error) = self.save_generator_settings(generator) {
            generator.error = t!("generator.messages.settings_save_blocked", error = format!("{error:#}")).into_owned();
            return;
        }
        if let Err(error) = self.begin_generation(generator) {
            generator.error = t!("generator.messages.invalid_settings", error = format!("{error:#}")).into_owned();
        }
    }

    /// Derives the run job from the saved settings and spawns the worker. The
    /// persisted file keeps relative paths and no `force_rebuild`, while the
    /// in-memory run job gets the absolute output root, the discovered
    /// `Morrowind.ini`, and the page's `force_rebuild`.
    fn begin_generation(&mut self, generator: &mut GeneratorState) -> Result<()> {
        let root = self.store.root().to_owned();

        // Pin generation to the install the GUI is editing so the VFS resolves the
        // same load order and data dirs, and generate straight into the live
        // `Data Files` root (publication is guarded by the writer lock).
        let mut run = generator.job.clone();
        let ini = root.join("Morrowind.ini");
        if ini.is_file() {
            run.morrowind_ini = Some(ini);
        }
        run.output_root = Some(root.join(job::RUNTIME_OUTPUT_ROOT));
        resolve_generation_job_paths(&mut run, &root);
        // The player's checkbox, plus the precheck's verdict: a tree of another version must
        // not be read back as a cache.
        // Both apply to the run job only, because `finalize_for_persist` already
        // stripped `force_rebuild` from the file, so startup generation never
        // inherits either.
        run.settings.force_rebuild = generator.force_rebuild || generator.existing != ExistingTree::Reuse;
        run.validate_for_generation()?;

        generator.phase = Phase::Generating {
            run: generate::spawn(run),
            index: 0,
            label: t!("generator.stages.starting").into_owned(),
            writing: false,
        };
        Ok(())
    }
}

/// Under `auto_sync_plugins`, takes the job's plugin list from the live `Morrowind.ini`, as
/// mgeHost64 does (see [`GeneratorState::committed_job`]).
fn sync_plugins(job: &mut GenerationJob, root: &Path) -> Result<()> {
    if job.auto_sync_plugins {
        let data_dirs = job.data_dirs.clone();
        sync_plugins_from_load_order(job, &root.join("Morrowind.ini"), data_dirs.as_deref())?;
    }
    Ok(())
}

/// The file names of the plugins that a run of `job` takes now, in load order: the job's list
/// after [`sync_plugins`], or with no list the load order of `Morrowind.ini`, as the run's VFS
/// does.
fn planned_plugin_names(job: &GenerationJob, root: &Path) -> Result<Vec<String>> {
    let mut job = job.clone();
    sync_plugins(&mut job, root)?;
    let plugins = match job.plugins {
        Some(plugins) => plugins,
        None => {
            let ini = root.join("Morrowind.ini");
            let data_dirs = match job.data_dirs {
                Some(data_dirs) => data_dirs,
                None => morrowind_data_dirs(&ini)?,
            };
            parse_morrowind_game_files_with_data_dirs(&ini, &data_dirs)?
        }
    };
    Ok(plugins
        .iter()
        .filter_map(|plugin| plugin.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect())
}

impl GuiApp {
    /// Compares the plugins of the last run with the plugins that a run takes now, for the state line.
    /// It reads Morrowind.ini, so it runs at the start, at a reload, after a run and after a
    /// save of the generator settings, not in each frame.
    pub(crate) fn refresh_plugin_changes(&mut self) {
        let last_run = self.ui.distant.status.last_run.as_ref();
        let run_plugins = last_run.and_then(|run| run.plugins.as_deref());
        self.ui.distant.plugin_changes = run_plugins.map(|run_plugins| {
            planned_plugin_names(&self.job, self.store.root())
                .map(|current| PluginChanges::between(run_plugins, &current))
                .map_err(|error| format!("{error:#}"))
        });
    }
}

/// The footer used by every phase whose controls are a single right-aligned
/// button row. The settings page builds its own because it also carries
/// left-aligned text and the error line.
///
/// The `ui.horizontal` wrapper is load-bearing: a bare
/// `right_to_left(Align::Center)` layout placed straight into the panel expands
/// to the panel's full height, and a bottom panel sized from its own content
/// then feeds that height back in, so the footer grows every frame. Wrapping in
/// a horizontal row makes the height content-driven and therefore stable.
fn button_footer(ui: &mut Ui, buttons: impl FnOnce(&mut Ui)) {
    Panel::bottom("gen_footer").show(ui, |ui| {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), buttons);
        });
        ui.add_space(4.0);
    });
}

/// The run's progress, and its Cancel until the run begins to write.
fn render_generating(ui: &mut Ui, index: u32, label: &str, cancel_requested: bool, writing: bool) -> Option<Act> {
    let mut act = None;
    button_footer(ui, |ui| {
        if writing {
            ui.label(t!("generator.generating.writing"));
        } else if cancel_requested {
            ui.add_enabled(false, Button::new(t!("generator.generating.cancelling")));
        } else if ui.button(t!("generator.actions.cancel_run")).clicked() {
            act = Some(Act::CancelRun);
        }
    });
    CentralPanel::default().show(ui, |ui| {
        ui.add_space(12.0);
        ui.heading(t!("generator.generating.title"));
        ui.add_space(8.0);
        // "stage N started" reads as that fraction complete; the bar reaches full
        // on the last stage and is pinned there on success.
        let fraction = (index as f32 + 1.0) / generate::NUM_STAGES as f32;
        ui.scope(|ui| {
            // egui draws the bar's empty part in `extreme_bg_color`, which is the
            // panel's own colour in this style: the track would not show.
            ui.visuals_mut().extreme_bg_color = style::CARD;
            ui.add(ProgressBar::new(fraction.min(1.0)).text(label));
        });
        ui.add_space(8.0);
        ui.label(t!("generator.generating.hint"));
    });
    act
}

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

/// Fallback thresholds for when no GPU could be detected (rare, such as some
/// virtual machines). Otherwise at risk of running low once Morrowind's own resources,
/// MGE's render targets, and driver overhead are added on top of the always-resident
/// part of the generated set; picked to roughly match a 4 GB / 6 GB card, the low end
/// still in use.
const HIGH_MEMORY_BYTES: u64 = 5 * GIB / 2;
const VERY_HIGH_MEMORY_BYTES: u64 = 4 * GIB;

/// How much the always-resident part of the generated set is likely to strain
/// the detected GPU. The thresholds are GUI policy: `distantland` reports bytes
/// and takes no view on hardware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MemoryPressure {
    Normal,
    High,
    VeryHigh,
}

impl MemoryPressure {
    /// Fraction of detected VRAM the always-resident part of the generated set
    /// should stay under, leaving room for Morrowind itself, MGE's render
    /// targets, and driver overhead.
    const HIGH_VRAM_FRACTION: f64 = 0.5;
    const VERY_HIGH_VRAM_FRACTION: f64 = 0.75;

    /// Bytes that stay in VRAM for the whole session.
    ///
    /// Static geometry is excluded: the runtime streams merged statics in and
    /// out under its own VRAM cap, so that row is elastic and cannot cause the
    /// shortfall this warns about. The ordinary (unmerged) statics inside it do
    /// stay resident, but they are a small remainder — 107 MiB against 3.15 GiB
    /// of merged geometry on the largest set measured — far below the
    /// resolution of these thresholds, and `distantland` does not report the
    /// split here.
    fn resident_bytes(estimate: DistantLandGpuMemoryEstimate) -> u64 {
        estimate
            .static_texture_bytes
            .saturating_add(estimate.terrain_geometry_bytes)
            .saturating_add(estimate.terrain_texture_bytes)
    }

    fn classify(estimate: DistantLandGpuMemoryEstimate, vram_bytes: Option<u64>) -> Self {
        let (high, very_high) = match vram_bytes {
            Some(vram) if vram > 0 => (
                (vram as f64 * Self::HIGH_VRAM_FRACTION) as u64,
                (vram as f64 * Self::VERY_HIGH_VRAM_FRACTION) as u64,
            ),
            _ => (HIGH_MEMORY_BYTES, VERY_HIGH_MEMORY_BYTES),
        };
        let resident_bytes = Self::resident_bytes(estimate);
        if resident_bytes >= very_high {
            Self::VeryHigh
        } else if resident_bytes >= high {
            Self::High
        } else {
            Self::Normal
        }
    }

    /// Colour and localized warning line, or `None` to show none. Cites the
    /// detected VRAM size when known, otherwise falls back to generic wording.
    fn warning(self, vram_bytes: Option<u64>) -> Option<(Color32, String)> {
        let (color, known_key, generic_key) = match self {
            Self::Normal => return None,
            Self::High => (
                style::WARN,
                "generator.finished.memory_high",
                "generator.finished.memory_high_generic",
            ),
            Self::VeryHigh => (
                style::BAD,
                "generator.finished.memory_very_high",
                "generator.finished.memory_very_high_generic",
            ),
        };
        let message = match vram_bytes {
            Some(vram) if vram > 0 => t!(known_key, vram = format_binary_size(vram)).into_owned(),
            _ => t!(generic_key).into_owned(),
        };
        Some((color, message))
    }
}

/// Binary units, matching DXVK's own reporting so the two can be compared directly.
/// Sub-MiB values round up rather than to `0 MiB`, which would read as "nothing".
fn format_binary_size(bytes: u64) -> String {
    if bytes >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    } else if bytes == 0 {
        "0 MiB".to_string()
    } else {
        format!("{} MiB", bytes.div_ceil(MIB))
    }
}

/// One label/value row, value flush against the right edge.
fn memory_row(ui: &mut Ui, label: RichText, value: RichText) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(value);
        });
    });
}

fn render_memory_report(ui: &mut Ui, gpu_memory: Option<DistantLandGpuMemoryEstimate>, vram_bytes: Option<u64>) {
    let Some(estimate) = gpu_memory else {
        style::hint(ui, t!("generator.finished.memory_unavailable"));
        return;
    };

    ui.group(|ui| {
        memory_row(
            ui,
            RichText::new(t!("generator.finished.memory_title")).strong(),
            RichText::new(format_binary_size(estimate.total_bytes())).strong(),
        );
        ui.add_space(4.0);
        for (key, bytes) in [
            ("generator.finished.memory_static_geometry", estimate.static_geometry_bytes),
            ("generator.finished.memory_static_textures", estimate.static_texture_bytes),
            ("generator.finished.memory_terrain_geometry", estimate.terrain_geometry_bytes),
            ("generator.finished.memory_terrain_textures", estimate.terrain_texture_bytes),
        ] {
            memory_row(ui, RichText::new(t!(key)), RichText::new(format_binary_size(bytes)));
        }
    });

    if let Some((color, message)) = MemoryPressure::classify(estimate, vram_bytes).warning(vram_bytes) {
        ui.add_space(8.0);
        ui.colored_label(color, message);
    }
    ui.add_space(4.0);
    style::hint(ui, t!("generator.finished.memory_note"));
}

fn render_finished(
    ui: &mut Ui,
    made: bool,
    warnings: &[String],
    gpu_memory: Option<DistantLandGpuMemoryEstimate>,
    vram_bytes: Option<u64>,
) -> Option<Act> {
    let mut act = None;
    button_footer(ui, |ui| {
        if ui.button(t!("generator.actions.back_to_settings")).clicked() {
            act = Some(Act::Back);
        }
    });
    CentralPanel::default().show(ui, |ui| {
        ui.add_space(12.0);
        let (title, message) = if made {
            (t!("generator.finished.title"), t!("generator.finished.message"))
        } else {
            (
                t!("generator.finished.unchanged_title"),
                t!("generator.finished.unchanged_message"),
            )
        };
        ui.heading(title);
        ui.add_space(8.0);
        ui.label(message);
        ui.add_space(8.0);
        // One scroll area for everything below the message. The memory card is a fixed
        // few rows but the warning list is unbounded, and nesting two vertical scroll
        // areas makes both awkward to drive.
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            render_memory_report(ui, gpu_memory, vram_bytes);
            if !warnings.is_empty() {
                ui.add_space(8.0);
                ui.label(t!("generator.finished.warnings", count = warnings.len()));
                for warning in warnings {
                    ui.colored_label(style::WARN, warning);
                }
            }
        });
    });
    act
}

fn render_failed(ui: &mut Ui, message: &str) -> Option<Act> {
    let mut act = None;
    button_footer(ui, |ui| {
        if ui.button(t!("generator.actions.back_to_settings")).clicked() {
            act = Some(Act::Back);
        }
    });
    CentralPanel::default().show(ui, |ui| {
        ui.add_space(12.0);
        ui.heading(t!("generator.failed.title"));
        ui.add_space(8.0);
        ScrollArea::vertical().show(ui, |ui| {
            ui.colored_label(style::BAD, message);
        });
    });
    act
}

#[cfg(test)]
mod tests {
    use std::fs;

    use eframe::egui;
    use mge_config::FILE_NAME;

    use super::*;
    use crate::snapshots::{Fixture, RunningGame};

    /// The app with the generator open, as after the first frame of the page.
    fn open(app: &mut GuiApp) -> &mut GeneratorState {
        let state = GeneratorState::open(app.store.root(), &app.job, None);
        app.ui.distant.generator.insert(state)
    }

    fn file(fixture: &Fixture) -> Vec<u8> {
        fs::read(fixture.root.join(FILE_NAME)).unwrap()
    }

    /// Halves the grass density: a change of the generator settings.
    fn change(generator: &mut GeneratorState) -> f32 {
        let saved = generator.job.settings.grass_density;
        assert!(saved > 0.0);
        generator.job.settings.grass_density = saved / 2.0;
        saved
    }

    /// Gives the fixture a load order of one plugin. A save refuses a job with no plugins, and
    /// the fixture has none.
    fn add_load_order(fixture: &Fixture) {
        fs::write(fixture.root.join("Data Files").join("Morrowind.esm"), b"").unwrap();
        fs::write(fixture.root.join("Morrowind.ini"), "[Game Files]\nGameFile0=Morrowind.esm\n").unwrap();
    }

    /// The null: a page that only opened has no change, so a close asks nothing and writes
    /// nothing.
    #[test]
    fn a_close_with_no_change_of_the_generator_writes_nothing() {
        let fixture = Fixture::new("generator-close-null");
        let mut app = fixture.app(&egui::Context::default());
        open(&mut app);
        let before = file(&fixture);

        assert!(app.unsaved_changes().is_empty());
        assert!(app.close_request());
        assert_eq!(file(&fixture), before);
    }

    /// The save bar names a change of the settings and of the picks, and no longer when the
    /// change is undone by hand or by Undo.
    #[test]
    fn a_change_of_the_generator_and_its_undo_are_seen() {
        let fixture = Fixture::new("generator-change");
        add_load_order(&fixture);
        let mut app = fixture.app(&egui::Context::default());

        let saved = change(open(&mut app));
        assert_eq!(app.unsaved_changes(), ["generation"]);
        assert!(!app.close_request());
        assert!(app.ui.save_bar.close_question);

        let generator = app.ui.distant.generator.as_mut().unwrap();
        generator.job.settings.grass_density = saved;
        assert!(app.unsaved_changes().is_empty());

        let generator = app.ui.distant.generator.as_mut().unwrap();
        generator.universe.entries[0].grass = true;
        change(generator);
        assert_eq!(app.unsaved_changes(), ["generation"]);
        app.undo_changes();
        assert!(app.unsaved_changes().is_empty());
        let generator = app.ui.distant.generator.as_ref().unwrap();
        assert_eq!(generator.job.settings.grass_density, saved);
        assert!(!generator.universe.entries[0].grass);
    }

    #[test]
    fn a_save_writes_the_change_of_the_generator() {
        let fixture = Fixture::new("generator-save");
        add_load_order(&fixture);
        let mut app = fixture.app(&egui::Context::default());
        let saved = change(open(&mut app));

        app.save_changed_generator().unwrap();
        assert!(app.unsaved_changes().is_empty());
        assert_eq!(job::load(&fixture.root).job.settings.grass_density, saved / 2.0);

        // With no change, a save writes nothing more.
        let before = file(&fixture);
        app.save_changed_generator().unwrap();
        assert_eq!(file(&fixture), before);
    }

    /// A save that fails keeps the change: here the load order has no plugin.
    #[test]
    fn a_failed_save_keeps_the_change_of_the_generator() {
        let fixture = Fixture::new("generator-save-fails");
        let mut app = fixture.app(&egui::Context::default());
        change(open(&mut app));
        let before = file(&fixture);

        assert!(app.save_changed_generator().is_err());
        assert_eq!(app.unsaved_changes(), ["generation"]);
        assert_eq!(file(&fixture), before);
    }

    /// While the game runs, Generate writes nothing, starts no run, and says why.
    #[test]
    fn with_the_game_running_generate_does_nothing() {
        let fixture = Fixture::new("generator-running-game");
        add_load_order(&fixture);
        let mut app = fixture.app_with(&egui::Context::default(), Box::new(RunningGame));
        change(open(&mut app));
        let before = file(&fixture);

        let mut generator = app.ui.distant.generator.take().unwrap();
        app.save_and_generate(&mut generator);
        assert!(!generator.is_running());
        assert!(!generator.error.is_empty());
        assert_eq!(file(&fixture), before);
    }

    /// The window stays open while a run is in flight, and asks nothing.
    /// "Force rebuild" is for one run: a finished run clears it. A failed run keeps it for the
    /// next try.
    #[test]
    fn a_finished_run_clears_force_rebuild() {
        let ended = |name: &str, outcome: Outcome| {
            let fixture = Fixture::new(name);
            let ctx = egui::Context::default();
            let mut app = fixture.app(&ctx);
            let generator = open(&mut app);
            generator.force_rebuild = true;
            generator.phase = Phase::Generating {
                run: generate::Run::ended(outcome),
                index: 0,
                label: String::new(),
                writing: false,
            };
            app.pump_generator(&ctx);
            app.ui.distant.generator.unwrap().force_rebuild
        };
        let success = Outcome::Success {
            made: true,
            warnings: Vec::new(),
            gpu_memory: None,
        };
        assert!(!ended("generator-force-done", success));
        assert!(ended("generator-force-failed", Outcome::OutputInUse));
    }

    #[test]
    fn a_close_during_a_run_is_refused() {
        let fixture = Fixture::new("generator-close-run");
        let mut app = fixture.app(&egui::Context::default());
        open(&mut app).phase = Phase::Generating {
            run: generate::Run::without_worker(),
            index: 0,
            label: String::new(),
            writing: false,
        };

        assert!(!app.close_request());
        assert!(!app.ui.save_bar.close_question);
        assert!(!app.ui.feedback.text.is_empty());
    }

    #[test]
    fn binary_sizes_switch_units_at_one_gibibyte() {
        assert_eq!(format_binary_size(0), "0 MiB");
        assert_eq!(format_binary_size(1), "1 MiB");
        assert_eq!(format_binary_size(MIB), "1 MiB");
        assert_eq!(format_binary_size(MIB + 1), "2 MiB");
        assert_eq!(format_binary_size(231 * MIB), "231 MiB");
        assert_eq!(format_binary_size(GIB - 1), "1024 MiB");
        assert_eq!(format_binary_size(GIB), "1.00 GiB");
        assert_eq!(format_binary_size(GIB + GIB / 4), "1.25 GiB");
        assert_eq!(format_binary_size(u64::MAX), "17179869184.00 GiB");
    }

    /// An estimate whose always-resident part is exactly `resident`, with a
    /// large streamed static-geometry row that must not affect the outcome.
    fn resident(resident: u64) -> DistantLandGpuMemoryEstimate {
        DistantLandGpuMemoryEstimate {
            static_geometry_bytes: 8 * GIB,
            static_texture_bytes: resident,
            terrain_geometry_bytes: 0,
            terrain_texture_bytes: 0,
        }
    }

    #[test]
    fn memory_pressure_falls_back_to_fixed_bytes_without_a_detected_gpu() {
        assert_eq!(MemoryPressure::classify(resident(0), None), MemoryPressure::Normal);
        assert_eq!(
            MemoryPressure::classify(resident(HIGH_MEMORY_BYTES - 1), None),
            MemoryPressure::Normal
        );
        assert_eq!(
            MemoryPressure::classify(resident(HIGH_MEMORY_BYTES), None),
            MemoryPressure::High
        );
        assert_eq!(
            MemoryPressure::classify(resident(VERY_HIGH_MEMORY_BYTES - 1), None),
            MemoryPressure::High
        );
        assert_eq!(
            MemoryPressure::classify(resident(VERY_HIGH_MEMORY_BYTES), None),
            MemoryPressure::VeryHigh
        );
        assert_eq!(MemoryPressure::classify(resident(u64::MAX), None), MemoryPressure::VeryHigh);
        // A GPU report of exactly zero bytes is treated the same as "unknown"
        // rather than making every generated set look infinitely oversized.
        assert_eq!(MemoryPressure::classify(resident(1), Some(0)), MemoryPressure::Normal);
    }

    #[test]
    fn memory_pressure_thresholds_scale_with_detected_vram() {
        let vram = 8 * GIB;
        assert_eq!(MemoryPressure::classify(resident(0), Some(vram)), MemoryPressure::Normal);
        assert_eq!(
            MemoryPressure::classify(resident(vram / 2 - 1), Some(vram)),
            MemoryPressure::Normal
        );
        assert_eq!(MemoryPressure::classify(resident(vram / 2), Some(vram)), MemoryPressure::High);
        assert_eq!(
            MemoryPressure::classify(resident(vram * 3 / 4 - 1), Some(vram)),
            MemoryPressure::High
        );
        assert_eq!(
            MemoryPressure::classify(resident(vram * 3 / 4), Some(vram)),
            MemoryPressure::VeryHigh
        );
    }

    /// Streamed static geometry is the largest row in a big generated set and
    /// must not decide the warning on its own.
    #[test]
    fn static_geometry_alone_never_raises_the_pressure() {
        let estimate = DistantLandGpuMemoryEstimate {
            static_geometry_bytes: u64::MAX,
            ..Default::default()
        };
        assert_eq!(MemoryPressure::classify(estimate, Some(4 * GIB)), MemoryPressure::Normal);
        assert_eq!(MemoryPressure::classify(estimate, None), MemoryPressure::Normal);
    }

    #[test]
    fn only_the_pressured_classifications_show_a_warning() {
        assert!(MemoryPressure::Normal.warning(Some(6 * GIB)).is_none());
        let (color, message) = MemoryPressure::High.warning(Some(6 * GIB)).unwrap();
        assert_eq!(color, style::WARN);
        assert!(message.contains("6.00 GiB"));
        let (color, message) = MemoryPressure::VeryHigh.warning(None).unwrap();
        assert_eq!(color, style::BAD);
        assert!(!message.is_empty());
    }

    /// A concrete worked example, and the regression this classification
    /// exists to prevent: a 4.33 GiB set is 108% of a 4 GiB card and used to
    /// raise the red warning there, but 89% of it is static geometry the
    /// runtime streams. Only 726 MiB has to stay resident, which that card
    /// takes comfortably. A 1 GiB card is where the resident part starts to
    /// crowd out the game.
    #[test]
    fn a_four_gibibyte_set_is_judged_by_the_part_that_stays_resident() {
        let estimate = DistantLandGpuMemoryEstimate {
            static_geometry_bytes: 3_886_192_000,
            static_texture_bytes: 242_221_056,
            terrain_geometry_bytes: 456_130_560,
            terrain_texture_bytes: 62_914_560,
        };

        assert_eq!(format_binary_size(estimate.total_bytes()), "4.33 GiB");
        assert_eq!(format_binary_size(MemoryPressure::resident_bytes(estimate)), "726 MiB");
        assert_eq!(MemoryPressure::classify(estimate, Some(6 * GIB)), MemoryPressure::Normal);
        assert_eq!(MemoryPressure::classify(estimate, Some(4 * GIB)), MemoryPressure::Normal);
        assert_eq!(MemoryPressure::classify(estimate, Some(GIB)), MemoryPressure::High);
    }
}
