use std::{collections::HashSet, fs, path::Path, time::SystemTime};

use distantland::{MGE_DL_VERSION, OutputPaths, load_generation_report_data, mge_xe::usage_data::load_usage_data};
use time::{OffsetDateTime, UtcOffset};

/// Advisory view of a generated distant-land tree: what the GUI shows in the
/// Distant Land tab, and the source of the generated values that render
/// settings reconcile against.
///
/// This uses the generator's *advisory* contract check rather than its
/// authoritative inventory check. The advisory one needs no `GenerationJob` and
/// takes no writer lock, which is what makes it safe to call from the UI thread;
/// the authoritative check is what the runtime and startup generation use.
///
/// Note the contract does **not** require the terrain package. A tree
/// generated with `generate_terrain = false` is legitimately complete.
#[derive(Clone, Debug, Default)]
pub struct DistantLandStatus {
    pub version: Option<u8>,
    pub supported_version: bool,
    pub complete: bool,
    /// Smallest static size the tree was generated with, read back from the
    /// generated data. Named for the generator's `GenerationSettings` field.
    pub min_static_size: Option<f32>,
    pub missing: Vec<String>,
    /// The run that made the files. `None` when the files are not complete.
    pub last_run: Option<LastRun>,
}

/// The last generation run, as the Distant land page shows it.
#[derive(Clone, Debug, Default)]
pub struct LastRun {
    /// The local time of `generation_state.bin`, as "2026-11-28 18:00". `None` when it cannot
    /// be read. A run that changed nothing writes neither this file nor the report.
    pub made: Option<String>,
    /// The file names of the run's plugins, in load order, from `generation_report.toml`.
    /// `None` when the report cannot be read, as a report of an older generator.
    pub plugins: Option<Vec<String>>,
}

/// The change of the load order since a run, by the file names of the plugins. The case of a
/// name does not count, as on Windows. A change in the content of a plugin does not show here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginChanges {
    /// The names in the current list only, in its order.
    pub added: Vec<String>,
    /// The names in the run's list only, in its order.
    pub removed: Vec<String>,
    /// The names in both lists are in another order.
    pub order_changed: bool,
}

impl PluginChanges {
    pub fn between(run: &[String], current: &[String]) -> Self {
        let lower = |names: &[String]| -> Vec<String> { names.iter().map(|name| name.to_ascii_lowercase()).collect() };
        let (run_lower, current_lower) = (lower(run), lower(current));
        // The names of `list` that `other` has, in lower case, and the ones that it has not.
        let split = |list: &[String], other: &[String]| -> (Vec<String>, Vec<String>) {
            let other: HashSet<&String> = other.iter().collect();
            let (kept, only): (Vec<_>, Vec<_>) = list
                .iter()
                .map(|name| (name.to_ascii_lowercase(), name))
                .partition(|(lower, _)| other.contains(lower));
            (
                kept.into_iter().map(|(lower, _)| lower).collect(),
                only.into_iter().map(|(_, name)| name.clone()).collect(),
            )
        };
        let (kept_in_run_order, removed) = split(run, &current_lower);
        let (kept_in_current_order, added) = split(current, &run_lower);

        Self {
            added,
            removed,
            order_changed: kept_in_run_order != kept_in_current_order,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && !self.order_changed
    }
}

impl DistantLandStatus {
    pub fn inspect(root: &Path) -> Self {
        let paths = OutputPaths::new(root.join("Data Files"));
        let version = read_version(&paths.version_path);
        let validation = paths.validate_mge_xe_contract();

        // `complete` already accounts for a wrong version byte; `missing` stays
        // a pure file list so the UI can report the two failures separately.
        let missing = validation
            .required_files
            .iter()
            .filter(|file| !file.exists)
            .map(|file| file.relative_path.clone())
            .collect();

        let min_static_size = load_usage_data(&paths.usage_data_path)
            .ok()
            .map(|usage| usage.min_static_size);

        let last_run = validation.complete.then(|| LastRun {
            made: fs::metadata(&paths.generation_state_path)
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(local_time),
            plugins: load_generation_report_data(&paths.generation_report_path)
                .ok()
                .map(|report| report.plugins),
        });

        Self {
            version,
            supported_version: version == Some(MGE_DL_VERSION),
            complete: validation.complete,
            min_static_size,
            missing,
            last_run,
        }
    }
}

/// `time` in the local time of that date, as "2026-11-28 18:00": the form of the last-start
/// line. `None` when the offset of the local time cannot be read.
fn local_time(time: SystemTime) -> Option<String> {
    let utc = OffsetDateTime::from(time);
    let local = utc.to_offset(UtcOffset::local_offset_at(utc).ok()?);
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.year(),
        u8::from(local.month()),
        local.day(),
        local.hour(),
        local.minute()
    ))
}

fn read_version(path: &Path) -> Option<u8> {
    let bytes = fs::read(path).ok()?;
    (bytes.len() == 1).then_some(bytes[0])
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, time::SystemTime};

    use super::*;

    /// Builds a real generated tree rather than a hand-written set of empty
    /// files. The whole point of `inspect` is to agree with what the generator
    /// actually writes, so a mock fixture would only test itself.
    struct GeneratedTree {
        root: PathBuf,
        min_static_size: f32,
        plugins: Vec<String>,
    }

    impl GeneratedTree {
        fn new() -> Self {
            let unique = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
            let root = std::env::temp_dir().join(format!("mge-gui-dl-{unique}"));
            fs::create_dir_all(&root).unwrap();

            let inputs = distantland_test_support::build_hermetic_fixture(
                distantland_test_support::BASELINE_WORLD_V1,
                &root.join("inputs"),
            )
            .unwrap();
            let output_root = root.join("Data Files");
            let job = distantland_test_support::hermetic_generation_job(&inputs, &output_root);
            distantland::generate(&job, &mut distantland::NullProgressReporter).unwrap();

            let plugins = job
                .plugins
                .iter()
                .flatten()
                .map(|plugin| plugin.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            Self {
                root,
                min_static_size: job.settings.min_static_size,
                plugins,
            }
        }

        fn distantland(&self) -> PathBuf {
            self.root.join("Data Files").join("distantland")
        }
    }

    impl Drop for GeneratedTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_generated_tree_is_complete_and_reports_its_min_static_size() {
        let tree = GeneratedTree::new();
        let status = DistantLandStatus::inspect(&tree.root);

        assert!(status.complete, "missing: {:?}", status.missing);
        assert!(status.missing.is_empty());
        assert_eq!(status.version, Some(MGE_DL_VERSION));
        assert!(status.supported_version);
        assert_eq!(status.min_static_size, Some(tree.min_static_size));

        let last_run = status.last_run.unwrap();
        assert!(last_run.made.is_some());
        assert!(!tree.plugins.is_empty());
        assert_eq!(last_run.plugins, Some(tree.plugins.clone()));
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn the_plugin_changes_name_the_plugins_and_see_the_order() {
        let run = names(&["Morrowind.esm", "Tribunal.esm", "A.esp"]);
        let between = |current: &[&str]| PluginChanges::between(&run, &names(current));
        let changes = |added: &[&str], removed: &[&str], order_changed| PluginChanges {
            added: names(added),
            removed: names(removed),
            order_changed,
        };

        assert!(between(&["Morrowind.esm", "Tribunal.esm", "A.esp"]).is_empty());
        // The case of a name does not count.
        assert!(between(&["morrowind.ESM", "Tribunal.esm", "a.esp"]).is_empty());
        assert_eq!(
            between(&["Morrowind.esm", "Tribunal.esm", "A.esp", "B.esp"]),
            changes(&["B.esp"], &[], false)
        );
        assert_eq!(between(&["Morrowind.esm", "A.esp"]), changes(&[], &["Tribunal.esm"], false));
        // A rename is one removed and one added.
        assert_eq!(
            between(&["Morrowind.esm", "Tribunal.esm", "B.esp"]),
            changes(&["B.esp"], &["A.esp"], false)
        );
        assert_eq!(between(&["Morrowind.esm", "A.esp", "Tribunal.esm"]), changes(&[], &[], true));
        assert_eq!(
            between(&["A.esp", "Morrowind.esm", "B.esp"]),
            changes(&["B.esp"], &["Tribunal.esm"], true)
        );
    }

    #[test]
    fn incomplete_files_have_no_last_run() {
        let tree = GeneratedTree::new();
        fs::remove_file(tree.distantland().join("statics").join("static_meshes_017")).unwrap();

        assert!(DistantLandStatus::inspect(&tree.root).last_run.is_none());
    }

    /// A report of an older generator does not decode: the run shows with no plugin list.
    #[test]
    fn a_report_that_cannot_be_read_gives_no_plugin_list() {
        let tree = GeneratedTree::new();
        fs::write(tree.distantland().join("generation_report.toml"), "report_version = 3\n").unwrap();

        let last_run = DistantLandStatus::inspect(&tree.root).last_run.unwrap();
        assert!(last_run.made.is_some());
        assert_eq!(last_run.plugins, None);
    }

    #[test]
    fn a_removed_shard_is_reported_as_missing() {
        let tree = GeneratedTree::new();
        fs::remove_file(tree.distantland().join("statics").join("static_meshes_017")).unwrap();

        let status = DistantLandStatus::inspect(&tree.root);

        assert!(!status.complete);
        assert!(
            status.missing.iter().any(|item| item.ends_with("static_meshes_017")),
            "missing: {:?}",
            status.missing
        );
    }

    #[test]
    fn a_wrong_version_byte_is_incomplete_without_reporting_missing_files() {
        let tree = GeneratedTree::new();
        fs::write(tree.distantland().join("version"), [MGE_DL_VERSION - 1]).unwrap();

        let status = DistantLandStatus::inspect(&tree.root);

        assert!(!status.complete);
        assert!(!status.supported_version);
        assert_eq!(status.version, Some(MGE_DL_VERSION - 1));
        // Nothing is absent, so the UI reports the format mismatch rather than
        // a file list.
        assert!(status.missing.is_empty(), "missing: {:?}", status.missing);
    }

    #[test]
    fn an_absent_tree_is_incomplete_with_no_version() {
        let root = std::env::temp_dir().join(format!(
            "mge-gui-dl-absent-{}",
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let status = DistantLandStatus::inspect(&root);

        assert!(!status.complete);
        assert_eq!(status.version, None);
        assert!(!status.supported_version);
        assert_eq!(status.min_static_size, None);
        assert!(!status.missing.is_empty());
    }
}
