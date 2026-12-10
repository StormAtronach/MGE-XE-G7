//! Generation stage enum, progress-reporter trait, and the null reporter.

use serde::Serialize;

/// High-level phases emitted by the generation pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationStage {
    /// Resolve the Morrowind installation, data directories, and archives.
    InitializeVfs,
    /// Parse static override files and classifier rules.
    ParseOverrides,
    /// Read plugins and build usage information.
    ParsePlugins,
    /// Build the intermediate distant-static set.
    GenerateStatics,
    /// Measure texel density and plan per-texture atlas dimensions.
    AnalyzeTextureDensity,
    /// Pack static textures into atlas pages.
    CreateTextureAtlas,
    /// Simplify mesh data before conversion. An incremental run also builds its dirty cells' merged
    /// geometry before the next stage begins.
    OptimizeMeshes,
    /// Convert intermediate statics into the final binary format.
    ConvertStatics,
    /// Write the `distantland\version` marker file.
    WriteVersionFile,
    /// Serialize `distantland\statics\usage.data`.
    WriteUsageData,
    /// Serialize dirty static-mesh shards for this build's fixed shard count. A full rebuild builds
    /// its merged geometry here, shard by shard, handing each shard to the writer as it completes.
    WriteStaticMeshes,
    /// Generate and serialize the terrain runtime package.
    WriteTerrainPackage,
    /// Compare the immutable current unit state with the previously committed one.
    ComputeUnitDiff,
    /// Write `distantland\generation_report.toml`.
    WriteGenerationReport,
}

/// Receives coarse generation lifecycle events.
pub trait ProgressReporter {
    fn begin_stage(&mut self, _stage: GenerationStage) {}
    fn finish_stage(&mut self, _stage: GenerationStage, _elapsed_ms: f64) {}

    /// Asked at the start of each stage until the run first writes to the output tree. A `true`
    /// stops the run with [`GenerationCancelled`] and leaves the tree as it was.
    fn cancel_requested(&mut self) -> bool {
        false
    }

    /// Called once, just before the run's first write to the output tree. From here on the run
    /// does not ask [`Self::cancel_requested`]: a stop would leave the tree without valid state.
    fn writes_begin(&mut self) {}
}

/// Progress reporter that discards all events.
#[derive(Default)]
pub struct NullProgressReporter;

impl ProgressReporter for NullProgressReporter {}

/// The error of a run that a [`ProgressReporter`] cancelled. The run wrote nothing, and the
/// output tree is as it was before the run.
#[derive(Debug)]
pub struct GenerationCancelled;

impl std::fmt::Display for GenerationCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("generation cancelled before it wrote to the output")
    }
}

impl std::error::Error for GenerationCancelled {}

/// Forwards the stage events of a run that has begun to write, and never cancels.
pub(crate) struct WritingReporter<'r> {
    reporter: &'r mut dyn ProgressReporter,
}

impl<'r> WritingReporter<'r> {
    /// Tells `reporter` that the writes begin and wraps it for the rest of the run.
    pub(crate) fn begin(reporter: &'r mut dyn ProgressReporter) -> Self {
        reporter.writes_begin();
        Self { reporter }
    }
}

impl ProgressReporter for WritingReporter<'_> {
    fn begin_stage(&mut self, stage: GenerationStage) {
        self.reporter.begin_stage(stage);
    }

    fn finish_stage(&mut self, stage: GenerationStage, elapsed_ms: f64) {
        self.reporter.finish_stage(stage, elapsed_ms);
    }
}
