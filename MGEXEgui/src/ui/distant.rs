//! Distant Land UI: the settings tab and the two dialog windows (`weather`,
//! `lighting`) which share the layout vocabulary in `dialog_layout`.

mod dialog_layout;
mod lighting;
mod page;
mod weather;

use crate::{
    distant::{DistantLandStatus, PluginChanges},
    ui::generate::GeneratorState,
};

pub(crate) struct DistantUiState {
    /// Written back after every generation run (`ui/generate.rs`), read by the
    /// settings tab.
    pub(crate) status: DistantLandStatus,
    /// The change of the load order since the last run, for Home: `None` when there is no run
    /// or its report has no plugin list; an error when the load order cannot be read. It reads
    /// Morrowind.ini, so it is kept, not made in each frame (`GuiApp::refresh_plugin_changes`).
    pub(crate) plugin_changes: Option<Result<PluginChanges, String>>,
    /// The weather fog/wind window, when open. `None` while closed.
    weather: Option<weather::WeatherEditorState>,
    /// The per-pixel lighting window, when open. `None` while closed.
    lighting: Option<lighting::LightingEditorState>,
    /// The distant-land generation window, when open. `None` while closed.
    /// Owned by `ui/generate.rs`.
    pub(crate) generator: Option<GeneratorState>,
}

impl DistantUiState {
    pub(crate) fn new(status: DistantLandStatus) -> Self {
        Self {
            status,
            plugin_changes: None,
            weather: None,
            lighting: None,
            generator: None,
        }
    }
}
