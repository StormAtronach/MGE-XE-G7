//! In-process distant-land generation for the configuration viewport.
//!
//! Runs `distantland::ensure_generated` on a detached worker thread and
//! streams progress back to the UI via an `mpsc` channel. The workspace
//! release profile is `panic = "abort"` so a worker panic takes the whole
//! process, so a `catch_unwind` guard would be dead code.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use distantland::{
    DistantLandGpuMemoryEstimate, GenerationCancelled, GenerationJob, GenerationOutcome, GenerationStage, ProgressReporter,
    ensure_generated, load_generation_report_data, output_has_live_session,
};

/// Number of `GenerationStage` variants, the denominator for the progress bar.
pub const NUM_STAGES: u32 = 14;

/// Worker → UI messages. Progress events arrive in pipeline order; exactly one
/// `Done` is sent, last, after which the sender is dropped.
pub enum Message {
    /// A generation stage began. The UI maps this value to localized text.
    Progress(GenerationStage),
    /// The run began to write to the live tree. From here on a cancel request
    /// has no effect, so the UI takes its Cancel button away.
    WritesBegun,
    /// Generation finished, the terminal message.
    Done(Outcome),
}

/// Terminal result of a generation run, handed to the UI on the channel.
pub enum Outcome {
    /// Generation left a valid committed tree. `warnings` are `code: message`
    /// lines from the generation report.
    ///
    /// `gpu_memory` is `None` when the tree was already valid and its advisory report is
    /// missing, unreadable, or written by an older schema. The report is advisory, so that
    /// only costs the finished page its estimate. The output itself is still good.
    Success {
        /// False when the tree was already up to date, and the run wrote nothing.
        made: bool,
        warnings: Vec<String>,
        gpu_memory: Option<DistantLandGpuMemoryEstimate>,
    },
    /// The live output is locked, normally because Morrowind is running.
    OutputInUse,
    /// The run stopped on a cancel request before it wrote anything. The
    /// distant land is as it was before the run.
    Cancelled,
    /// Generation failed or was refused; `message` is the human-readable reason.
    Failure { message: String },
}

/// One run of the worker, as the viewport holds it.
pub struct Run {
    /// The worker's messages, polled each frame. Dropping the receiver (closing
    /// the viewport) makes the worker's sends fail silently.
    pub receiver: Receiver<Message>,
    /// The cancel request of this run only. Each run gets a new flag, so a
    /// cancel of an earlier run cannot stop a later one.
    cancel: Arc<AtomicBool>,
}

impl Run {
    /// Asks the run to stop at the start of its next stage. The run stops only
    /// if it has not begun to write; else it goes on to the end.
    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancel_requested(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// A run with no worker, for the snapshot tests of the progress view. Its channel stays
    /// open, as while a worker runs.
    #[cfg(test)]
    pub fn without_worker() -> Self {
        let (sender, receiver) = mpsc::channel();
        std::mem::forget(sender);
        Self {
            receiver,
            cancel: Arc::default(),
        }
    }

    /// A run whose worker ended with `outcome`.
    #[cfg(test)]
    pub fn ended(outcome: Outcome) -> Self {
        let (sender, receiver) = mpsc::channel();
        sender.send(Message::Done(outcome)).unwrap();
        Self {
            receiver,
            cancel: Arc::default(),
        }
    }
}

/// Spawn the detached generation worker for `job`.
pub fn spawn(job: GenerationJob) -> Run {
    let cancel = Arc::new(AtomicBool::new(false));
    Run {
        receiver: spawn_with_cancel(job, Arc::clone(&cancel)),
        cancel,
    }
}

/// Spawn the worker with a given cancel flag: the run's own in [`spawn`], and a
/// flag set before the start in the tests.
fn spawn_with_cancel(job: GenerationJob, cancel: Arc<AtomicBool>) -> Receiver<Message> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let outcome = run_worker(&sender, job, cancel);
        let _ = sender.send(Message::Done(outcome));
    });
    receiver
}

fn run_worker(sender: &Sender<Message>, job: GenerationJob, cancel: Arc<AtomicBool>) -> Outcome {
    // Advisory pre-check: the real exclusive lock inside `ensure_generated` is
    // authoritative, so a probe error is not fatal. A held lock, though, is the
    // everyday "Morrowind is open" case and deserves the clear message.
    if let Some(output_root) = job.output_root.as_deref() {
        match output_has_live_session(output_root) {
            Ok(true) => {
                return Outcome::OutputInUse;
            }
            Ok(false) => {}
            Err(_error) => {}
        }
    }

    let mut reporter = ChannelReporter {
        sender: sender.clone(),
        cancel,
    };
    match ensure_generated(&job, &mut reporter) {
        Ok(GenerationOutcome::Generated { report, .. }) => {
            let warnings = report
                .warnings
                .iter()
                .map(|warning| format!("{}: {}", warning.code, warning.message))
                .collect();
            Outcome::Success {
                made: true,
                warnings,
                gpu_memory: Some(report.report.metrics.gpu_memory),
            }
        }
        Ok(GenerationOutcome::AlreadyValid { status }) => Outcome::Success {
            made: false,
            warnings: Vec::new(),
            // Nothing was generated, so the estimate has to come off disk. A decode failure
            // here is not an error worth surfacing: it means an older or hand-edited report,
            // and the finished page says so.
            gpu_memory: load_generation_report_data(&status.details().generation_report_path)
                .ok()
                .map(|report| report.metrics.gpu_memory),
        },
        Err(error) if error.downcast_ref::<GenerationCancelled>().is_some() => Outcome::Cancelled,
        Err(error) => Outcome::Failure {
            message: format!("{error:#}"),
        },
    }
}

struct ChannelReporter {
    sender: Sender<Message>,
    cancel: Arc<AtomicBool>,
}

impl ProgressReporter for ChannelReporter {
    fn begin_stage(&mut self, stage: GenerationStage) {
        let _ = self.sender.send(Message::Progress(stage));
    }

    fn cancel_requested(&mut self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn writes_begin(&mut self) {
        let _ = self.sender.send(Message::WritesBegun);
    }
}

/// Map a stage to its progress-bar index and localization key. The indices are
/// the order in which a run begins the stages (distantland's `run_generation`),
/// not the enum's declaration order, so the bar only moves forward.
pub fn stage_progress(stage: GenerationStage) -> (u32, &'static str) {
    use GenerationStage::*;
    match stage {
        InitializeVfs => (0, "generator.stages.initialize_vfs"),
        ParseOverrides => (1, "generator.stages.parse_overrides"),
        ParsePlugins => (2, "generator.stages.parse_plugins"),
        GenerateStatics => (3, "generator.stages.generate_statics"),
        AnalyzeTextureDensity => (4, "generator.stages.analyze_texture_density"),
        ComputeUnitDiff => (5, "generator.stages.compute_unit_diff"),
        CreateTextureAtlas => (6, "generator.stages.create_texture_atlas"),
        OptimizeMeshes => (7, "generator.stages.optimize_meshes"),
        ConvertStatics => (8, "generator.stages.convert_statics"),
        WriteVersionFile => (9, "generator.stages.write_version"),
        WriteStaticMeshes => (10, "generator.stages.write_statics"),
        WriteUsageData => (11, "generator.stages.write_usage"),
        WriteTerrainPackage => (12, "generator.stages.write_terrain"),
        WriteGenerationReport => (13, "generator.stages.write_generation_report"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every stage the pipeline can emit. Kept explicit rather than derived so a
    /// new `GenerationStage` variant fails to compile here, forcing a decision
    /// about its label and index instead of silently falling through.
    const ALL_STAGES: [GenerationStage; NUM_STAGES as usize] = [
        GenerationStage::InitializeVfs,
        GenerationStage::ParseOverrides,
        GenerationStage::ParsePlugins,
        GenerationStage::GenerateStatics,
        GenerationStage::AnalyzeTextureDensity,
        GenerationStage::CreateTextureAtlas,
        GenerationStage::ComputeUnitDiff,
        GenerationStage::OptimizeMeshes,
        GenerationStage::ConvertStatics,
        GenerationStage::WriteVersionFile,
        GenerationStage::WriteStaticMeshes,
        GenerationStage::WriteUsageData,
        GenerationStage::WriteTerrainPackage,
        GenerationStage::WriteGenerationReport,
    ];

    #[test]
    fn every_stage_maps_to_a_distinct_index_and_a_label() {
        let mut seen = [false; NUM_STAGES as usize];
        for stage in ALL_STAGES {
            let (index, label) = stage_progress(stage);
            assert!(index < NUM_STAGES, "{stage:?} index {index} out of range");
            assert!(!label.is_empty(), "{stage:?} has an empty label");
            assert!(
                !std::mem::replace(&mut seen[index as usize], true),
                "index {index} is used by more than one stage"
            );
        }
        // Every slot in the progress range is claimed, so the bar has no gaps.
        assert!(seen.iter().all(|&used| used));
    }

    fn drain(receiver: Receiver<Message>) -> Outcome {
        let mut outcome = None;
        for message in receiver {
            if let Message::Done(done) = message {
                outcome = Some(done);
            }
        }
        outcome.expect("the worker always sends exactly one Done")
    }

    /// A new folder with the hermetic fixture's inputs, and a job that generates
    /// into the folder's `Data Files`.
    fn fixture_job(name: &str) -> (std::path::PathBuf, GenerationJob) {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("mge-gui-{name}-{nonce}"));
        std::fs::create_dir_all(&root).unwrap();
        let inputs = distantland_test_support::build_hermetic_fixture(
            distantland_test_support::BASELINE_WORLD_V1,
            &root.join("inputs"),
        )
        .unwrap();
        let job = distantland_test_support::hermetic_generation_job(&inputs, &root.join("Data Files"));
        (root, job)
    }

    /// C1 of verdict 1066: a cancel belongs to its own run. A run cancelled
    /// before its first stage writes nothing, and the next run completes.
    #[test]
    fn a_cancelled_run_writes_nothing_and_the_next_run_completes() {
        let (root, job) = fixture_job("cancel");
        let state_path = distantland::OutputPaths::new(job.output_root.as_ref().unwrap()).generation_state_path;

        let cancelled = drain(spawn_with_cancel(job.clone(), Arc::new(AtomicBool::new(true))));
        assert!(matches!(cancelled, Outcome::Cancelled));
        assert!(!state_path.exists(), "a cancelled run must not publish");

        let next = drain(spawn(job).receiver);
        assert!(
            matches!(next, Outcome::Success { .. }),
            "the next run must not inherit the cancel"
        );
        assert!(state_path.exists());

        std::fs::remove_dir_all(&root).ok();
    }

    /// A cancel that comes after the run began to write does not stop it, and
    /// the run ends as a success, not as "cancelled".
    #[test]
    fn a_cancel_after_the_writes_begin_ends_as_a_success() {
        let (root, job) = fixture_job("late-cancel");

        let run = spawn(job);
        let mut writes_begun = false;
        let mut outcome = None;
        for message in &run.receiver {
            match message {
                Message::WritesBegun => {
                    writes_begun = true;
                    run.request_cancel();
                }
                Message::Done(done) => outcome = Some(done),
                Message::Progress(_) => {}
            }
        }

        assert!(writes_begun, "a first run must write");
        assert!(run.cancel_requested());
        assert!(matches!(outcome, Some(Outcome::Success { .. })));

        std::fs::remove_dir_all(&root).ok();
    }

    /// The bar never moves back: the stages of a full run arrive in the order of
    /// their indices.
    #[test]
    fn the_progress_bar_follows_the_order_of_the_run() {
        let (root, job) = fixture_job("bar-order");

        let indices: Vec<u32> = spawn(job)
            .receiver
            .iter()
            .filter_map(|message| match message {
                Message::Progress(stage) => Some(stage_progress(stage).0),
                _ => None,
            })
            .collect();

        assert!(indices.len() > 1);
        assert!(
            indices.windows(2).all(|pair| pair[0] <= pair[1]),
            "the bar moves back: {indices:?}"
        );

        std::fs::remove_dir_all(&root).ok();
    }

    /// Covers all three ways the finished page can be reached: a fresh run, a no-op
    /// run reading the report back off disk, and a no-op run whose advisory report is
    /// gone. The last one must still be a success, because the output is valid either way.
    #[test]
    fn a_successful_run_carries_the_estimate_when_a_current_report_exists() {
        let root = std::env::temp_dir().join(format!(
            "mge-gui-gen-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let inputs = distantland_test_support::build_hermetic_fixture(
            distantland_test_support::BASELINE_WORLD_V1,
            &root.join("inputs"),
        )
        .unwrap();
        let output_root = root.join("Data Files");
        let job = distantland_test_support::hermetic_generation_job(&inputs, &output_root);

        let generated = drain(spawn(job.clone()).receiver);
        let Outcome::Success { gpu_memory, .. } = generated else {
            panic!("a hermetic fixture must generate successfully");
        };
        let generated_estimate = gpu_memory.expect("a fresh run reports its own metrics");
        assert!(generated_estimate.total_bytes() > 0);

        let already_valid = drain(spawn(job.clone()).receiver);
        let Outcome::Success { gpu_memory, .. } = already_valid else {
            panic!("an unchanged tree must stay valid");
        };
        assert_eq!(
            gpu_memory,
            Some(generated_estimate),
            "the report read off disk must match the one just written"
        );

        let report_path = distantland::OutputPaths::new(&output_root).generation_report_path;
        std::fs::write(&report_path, b"not a generation report").unwrap();
        let without_report = drain(spawn(job).receiver);
        let Outcome::Success { gpu_memory, .. } = without_report else {
            panic!("an unreadable advisory report must not fail the run");
        };
        assert_eq!(gpu_memory, None);

        std::fs::remove_dir_all(&root).ok();
    }
}
