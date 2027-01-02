//! Static override data model and merge builder for `.ovr` and plugin metadata inputs.

mod parse;
mod report;

use std::fs;
use std::io::{self, Cursor};
use std::path::Path;

use hashbrown::HashMap;
use uncased::Uncased;

pub use crate::usage::{DynamicVisData, DynamicVisGroup, DynamicVisKind, StaticOverride, StaticOverrides, WaterNames};
use distantland_foundation::identity::FileIdentity;
use distantland_usage::info::MOST_SWITCH_STATES;
use tracing::warn;

use parse::parse_override_reader;
pub use report::{OverrideReport, ReportLevel, ReportSource, SourceKind};

/// Maximum dynamic-visibility ranges per group, fixed by the `usage.data` format.
pub(crate) const MAX_RANGES: usize = 8;

/// Deduplication key for a dynamic-visibility group: `(kind tag, id, ranges)`.
type DedupKey = (u8, String, Vec<(i32, i32)>);

/// Incrementally merges override sources into one [`StaticOverrides`].
///
/// Sources are `.ovr` override files and plugin `-metadata.toml` sections
/// (see `statics::metadata`). Later sources override earlier sources for scalar
/// settings; dynamic-visibility groups are deduplicated across all sources. When a
/// source replaces a *different* source's directive for the same key with a different
/// value, a warning naming both sources is logged. The water names are one such directive:
/// a later source replaces the whole table.
#[derive(Default)]
pub struct OverridesBuilder {
    result: StaticOverrides,
    dedup: HashMap<DedupKey, usize>,
    sources: Vec<String>,
    /// The kind of each source, in the order of `sources`.
    source_kinds: Vec<SourceKind>,
    /// The mesh keys that each source gave, in the order of `sources`.
    source_mesh_keys: Vec<Vec<String>>,
    mesh_sources: HashMap<String, usize>,
    name_sources: HashMap<String, usize>,
    interior_sources: HashMap<Uncased<'static>, usize>,
    water_names_source: Option<usize>,
}

impl OverridesBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a source of a global list: a list that the settings name, an `.ovr` file, text.
    pub(crate) fn begin_source(&mut self, label: impl Into<String>) {
        self.begin_source_of(label, SourceKind::GlobalList);
    }

    /// Starts the source of a plugin's `-metadata.toml`.
    pub(crate) fn begin_plugin_source(&mut self, label: impl Into<String>) {
        self.begin_source_of(label, SourceKind::PluginMetadata);
    }

    fn begin_source_of(&mut self, label: impl Into<String>, kind: SourceKind) {
        self.sources.push(label.into());
        self.source_kinds.push(kind);
        self.source_mesh_keys.push(Vec::new());
    }

    pub(crate) fn current_source_label(&self) -> &str {
        self.sources.last().map_or("<unknown>", String::as_str)
    }

    /// Parses one override file and returns the identity of the same bytes supplied to the parser.
    pub fn add_override_file_with_identity(&mut self, path: &Path) -> io::Result<FileIdentity> {
        self.begin_source(path.display().to_string());
        let bytes = fs::read(path)?;
        let identity = FileIdentity::from_bytes(path, &bytes);
        let mut reader = Cursor::new(bytes.as_slice());
        parse_override_reader(&mut reader, self)?;
        Ok(identity)
    }

    /// Parses and merges `.ovr` override content supplied in memory.
    ///
    /// # Errors
    ///
    /// Returns any buffered-read error encountered while parsing `text`.
    pub fn add_override_text(&mut self, text: &[u8]) -> io::Result<()> {
        self.begin_source(format!("<override text {}>", self.sources.len() + 1));
        let mut reader = Cursor::new(text);
        parse_override_reader(&mut reader, self)
    }

    /// Finalizes the merge.
    ///
    /// MGE-XE uses 1-based dynamic-visibility indices, with 0 reserved for ordinary
    /// statics, so indices are assigned here once all sources are merged.
    pub fn finish(self) -> StaticOverrides {
        self.finish_with_report().0
    }

    /// [`OverridesBuilder::finish`], with the report of the sources and of the source that won
    /// for each mesh key, for the log of the run ([`OverrideReport::write_log`]).
    pub fn finish_with_report(mut self) -> (StaticOverrides, OverrideReport) {
        for (i, group) in self.result.dynamic_vis.groups.iter_mut().enumerate() {
            group.index = (i + 1) as u16;
        }
        let sources = self
            .sources
            .into_iter()
            .zip(self.source_kinds)
            .zip(self.source_mesh_keys)
            .map(|((label, kind), keys)| {
                // A key that a source gives twice counts once.
                let mut seen = hashbrown::HashSet::new();
                let mesh_keys = keys.into_iter().filter(|key| seen.insert(key.clone())).collect();
                ReportSource { label, kind, mesh_keys }
            })
            .collect();
        let report = OverrideReport {
            sources,
            winners: self.mesh_sources,
        };
        (self.result, report)
    }

    fn current_source_index(&self) -> usize {
        self.sources.len().saturating_sub(1)
    }

    fn source_label(&self, index: usize) -> &str {
        self.sources.get(index).map_or("<unknown>", String::as_str)
    }

    /// Inserts a per-mesh override and warns on conflicting cross-source replacement.
    pub(crate) fn insert_mesh_override(&mut self, key: String, value: StaticOverride) {
        let source = self.current_source_index();
        if let (Some(prev), Some(&prev_source)) = (self.result.mesh_overrides.get(&key), self.mesh_sources.get(&key))
            && prev_source != source
            && *prev != value
        {
            warn!(
                "Mesh override '{key}' from {} replaces conflicting value from {}",
                self.source_label(source),
                self.source_label(prev_source)
            );
        }
        if let Some(keys) = self.source_mesh_keys.last_mut() {
            keys.push(key.clone());
        }
        self.mesh_sources.insert(key.clone(), source);
        self.result.mesh_overrides.insert(key, value);
    }

    /// Adds a mesh that a mod adds while the game runs. The sources add up.
    pub(crate) fn insert_addable_mesh(&mut self, key: String) {
        self.result.addable_meshes.insert(key);
    }

    /// Adds a pair of meshes that a mod switches between. The sources add up.
    pub(crate) fn insert_switch_mesh(&mut self, old: String, new: String) {
        self.result.switch_meshes.insert((old, new));
    }

    /// Adds a switch node with the names of its children. A later source replaces an earlier one with the
    /// same node, and a warning is logged when the states are others.
    pub(crate) fn insert_switch_node(&mut self, node: &str, states: &[String]) {
        let source = self.source_label(self.current_source_index()).to_owned();
        if node.is_empty() || !(2..=MOST_SWITCH_STATES).contains(&states.len()) {
            warn!("Switch node '{node}' from {source} is left out: it needs a name and 2 to {MOST_SWITCH_STATES} states");
            return;
        }
        let nodes = &mut self.result.switch_nodes;
        if let Some(name) = nodes.keys().find(|name| name.eq_ignore_ascii_case(node)).cloned()
            && nodes.remove(&name).is_some_and(|other| other != states)
        {
            warn!("Switch node '{node}' from {source} replaces one with other states");
        }
        nodes.insert(node.to_owned(), states.to_vec());
    }

    /// Sets the names that mark water meshes. A later source replaces an earlier one whole, and
    /// a warning is logged when it replaces different names from another source.
    pub(crate) fn set_water_names(&mut self, names: WaterNames) {
        let source = self.current_source_index();
        if let Some(prev_source) = self.water_names_source
            && prev_source != source
            && self.result.water_names != names
        {
            warn!(
                "Water names from {} replace conflicting names from {}",
                self.source_label(source),
                self.source_label(prev_source)
            );
        }
        self.water_names_source = Some(source);
        self.result.water_names = names;
    }

    /// Inserts an object-name override and warns on conflicting cross-source replacement.
    pub(crate) fn insert_name(&mut self, key: String, enabled: bool) {
        let source = self.current_source_index();
        if let (Some(&prev), Some(&prev_source)) = (self.result.names.get(&key), self.name_sources.get(&key))
            && prev_source != source
            && prev != enabled
        {
            warn!(
                "Object override '{key}' from {} replaces conflicting value from {}",
                self.source_label(source),
                self.source_label(prev_source)
            );
        }
        self.name_sources.insert(key.clone(), source);
        self.result.names.insert(key, enabled);
    }

    /// Inserts an interior-cell override and warns on conflicting cross-source replacement.
    pub(crate) fn insert_interior(&mut self, key: Uncased<'static>, enabled: bool) {
        let source = self.current_source_index();
        if let (Some(&prev), Some(&prev_source)) = (self.result.interiors.get(&key), self.interior_sources.get(&key))
            && prev_source != source
            && prev != enabled
        {
            warn!(
                "Interior override '{key}' from {} replaces conflicting value from {}",
                self.source_label(source),
                self.source_label(prev_source)
            );
        }
        self.interior_sources.insert(key.clone(), source);
        self.result.interiors.insert(key, enabled);
    }

    /// Inserts or merges a dynamic-visibility group.
    ///
    /// `key` is the script ID for journal/global groups and the controlling object ID
    /// for unique-object groups. Duplicate groups (same kind, id, and ranges) are merged
    /// rather than inserted again; script and unique-object lookup tables are kept in sync.
    pub(crate) fn insert_dynamic_vis(&mut self, key: String, kind: DynamicVisKind) {
        let data = &mut self.result.dynamic_vis;
        let dk = dedup_key(&kind);

        let group_idx = if let Some(&idx) = self.dedup.get(&dk) {
            if let DynamicVisKind::UniqueObject { linked_ids, .. } = &kind
                && let DynamicVisKind::UniqueObject {
                    linked_ids: existing, ..
                } = &mut data.groups[idx].kind
            {
                for id in linked_ids {
                    if !existing.contains(id) {
                        existing.push(id.clone());
                    }
                }
            }
            idx
        } else {
            let idx = data.groups.len();
            self.dedup.insert(dk, idx);
            data.groups.push(DynamicVisGroup { index: 0, kind });
            idx
        };

        let group_index_u16 = (group_idx + 1) as u16;

        match &data.groups[group_idx].kind {
            DynamicVisKind::Journal { .. } | DynamicVisKind::Global { .. } => {
                data.scripts.insert(key, group_index_u16);
            }
            DynamicVisKind::UniqueObject { linked_ids, .. } => {
                for id in linked_ids {
                    data.unique_objects.insert(id.clone(), group_index_u16);
                }
            }
        }
    }
}

/// Parses override file contents supplied in memory.
///
/// # Errors
///
/// Returns any buffered-read error encountered while parsing the provided byte slices.
pub fn parse_overrides_texts(texts: &[impl AsRef<[u8]>]) -> io::Result<StaticOverrides> {
    let mut builder = OverridesBuilder::new();
    for text in texts {
        builder.add_override_text(text.as_ref())?;
    }
    Ok(builder.finish())
}

/// Produces a deduplication key for a [`DynamicVisKind`].
///
/// Journal groups are keyed by `(1, journal_id, ranges)`, global groups by
/// `(2, global_id, ranges)`, and unique-object groups by `(3, source_id, [(1,2)])`.
/// The fixed range `[(1, 2)]` means unique-object groups with the same source ID are always
/// merged regardless of how many linked IDs are listed.
fn dedup_key(kind: &DynamicVisKind) -> DedupKey {
    match kind {
        DynamicVisKind::Journal { journal_id, ranges, .. } => (1, journal_id.clone(), ranges.to_vec()),
        DynamicVisKind::Global { global_id, ranges, .. } => (2, global_id.clone(), ranges.to_vec()),
        DynamicVisKind::UniqueObject { source_id, .. } => (3, source_id.clone(), vec![(1, 2)]),
    }
}

#[cfg(test)]
mod tests;
