use std::io;

use tracing::Level;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::format::FmtSpan;
use tracing_subscriber::prelude::*;

use crate::error::HostError;

/// The log of the wgpu renderer mode: the tracing lines (the startup generation check of the
/// distant land) go to this program's standard output, which `--log` sends into the helper's
/// own log, so that a wgpu start writes one log of this program. No panic hook: the crate of
/// the renderer reports a panic in that log.
pub fn init_stdout_logger() -> Result<(), HostError> {
    let stdout_layer = tracing_subscriber::fmt::layer()
        .with_writer(io::stdout)
        .with_ansi(false)
        .with_target(false)
        .with_span_events(FmtSpan::CLOSE);
    tracing_subscriber::registry()
        .with(level_filter())
        .with(stdout_layer)
        .with(distantland::TraceReportLayer::with_handle(distantland::trace_report_handle()))
        .try_init()
        .map_err(|e| HostError::init(format!("Failed to initialize logger: {e:?}")))
}

/// INFO and above, unless RUST_LOG says otherwise.
fn level_filter() -> EnvFilter {
    EnvFilter::builder()
        .with_default_directive(Level::INFO.into())
        .with_regex(false)
        .from_env_lossy()
}
