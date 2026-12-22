use std::path::Path;

use mge_config::{ConfigDocument, FILE_NAME};

use crate::abi::USE_DISTANT_LAND;

/// The setting of `mgeXE.toml` that the startup generation of the distant land takes. The
/// `distant_land.horizon` settings fed the horizon cull of the IPC host mode, which is gone: no
/// field here reads them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Configuration {
    pub mge_flags: u32,
}

impl Configuration {
    /// Missing or invalid files fall back to the shared crate's in-memory defaults.
    pub fn load_at(root: &Path) -> Self {
        let document = ConfigDocument::open(root.join(FILE_NAME));
        if let Some(diagnostic) = document.diagnostic() {
            tracing::error!(
                path = %document.path().display(),
                %diagnostic,
                "invalid Numidium configuration; using built-in defaults"
            );
        }
        for warning in document.warnings() {
            tracing::warn!(
                path = %document.path().display(),
                setting = %warning.path,
                message = %warning.message,
                "Numidium configuration value had a warning"
            );
        }
        let distant = &document.settings().distant_land;
        Self {
            mge_flags: if distant.enabled { USE_DISTANT_LAND } else { 0 },
        }
    }

    pub fn distant_land_enabled(&self) -> bool {
        (self.mge_flags & USE_DISTANT_LAND) != 0
    }

    pub fn disable_distant_land(&mut self) {
        self.mge_flags &= !USE_DISTANT_LAND;
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::Configuration;

    struct TestRoot {
        path: PathBuf,
    }

    impl TestRoot {
        fn with_toml(name: &str, toml: &str) -> Self {
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let path = std::env::temp_dir().join(format!("mgehost64_config_{name}_{}_{}", std::process::id(), nanos));
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join(mge_config::FILE_NAME), toml).unwrap();
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn missing_keys_use_shared_defaults() {
        let root = TestRoot::with_toml("missing", "schema_version = 1\n");
        let configuration = Configuration::load_at(root.path());
        // The default of a new file: distant land on.
        assert!(configuration.distant_land_enabled());
    }

    #[test]
    fn host_fields_load_from_shared_toml_schema() {
        let root = TestRoot::with_toml(
            "host_fields",
            "schema_version = 1\n\
             [distant_land]\n\
             enabled = false\n",
        );
        let configuration = Configuration::load_at(root.path());
        assert!(!configuration.distant_land_enabled());
    }

    #[test]
    fn invalid_toml_uses_built_in_defaults() {
        let root = TestRoot::with_toml(
            "invalid",
            "schema_version = 1\n[distant_land]\nautomatic_rebuild = \"maybe\"\n",
        );
        let configuration = Configuration::load_at(root.path());
        assert!(configuration.distant_land_enabled());
    }
}
