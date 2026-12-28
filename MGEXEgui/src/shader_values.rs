//! The values of the post shaders' options (`<shader>.values.toml` beside the shader file). The game
//! reads these files at its start and the menu in the game writes them, so the two places show the
//! same values.

use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{Result, anyhow, bail};
use mge_config::{
    post_options::PostOption,
    post_values::{self, VALUES_SUFFIX},
};

use crate::shaders::{SHADER_FOLDER, ShaderInfo};

/// The values by the name of the shader, then by the name of the option. An option that no file
/// and no player gave a value is not in here: it has its default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShaderValues(BTreeMap<String, BTreeMap<String, f32>>);

impl ShaderValues {
    /// Reads the values files of the shader folder. A file with no shader beside it is left out.
    pub fn load(root: &Path) -> Self {
        let folder = root.join(SHADER_FOLDER);
        let mut values = Self::default();
        for file in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let file = file.file_name();
            let Some(name) = file.to_str().and_then(|file| file.strip_suffix(VALUES_SUFFIX)) else {
                continue;
            };
            let options = ShaderInfo::read(root, name).options;
            let names: Vec<&str> = options.iter().map(|option| option.name.as_str()).collect();
            let read = post_values::read_values(&post_values::values_path(&folder, name), &names);
            for (option, value) in names.iter().zip(read.values) {
                if let Some(value) = value {
                    values.set(name, option, value);
                }
            }
        }
        values
    }

    pub fn get(&self, shader: &str, option: &PostOption) -> f32 {
        let given = self.0.get(shader).and_then(|values| values.get(&option.name));
        given.copied().unwrap_or(option.default)
    }

    pub fn set(&mut self, shader: &str, option: &str, value: f32) {
        self.0.entry(shader.to_owned()).or_default().insert(option.to_owned(), value);
    }

    /// The options that do not have the value of `saved`, as `Bloom: intensity`.
    pub fn changed(&self, saved: &Self) -> Vec<String> {
        let mut changed = Vec::new();
        for (shader, values) in &self.0 {
            let before = saved.0.get(shader);
            for (option, value) in values {
                if before.and_then(|before| before.get(option)) != Some(value) {
                    changed.push(format!("{shader}: {option}"));
                }
            }
        }
        changed
    }

    /// Writes the file of each shader whose values are not those of `saved`, with all its options, as
    /// the game does. The files of the other shaders stay as they are.
    pub fn save(&self, root: &Path, saved: &Self) -> Result<()> {
        let folder = root.join(SHADER_FOLDER);
        let mut errors = Vec::new();
        for shader in self.0.keys().filter(|shader| self.0.get(*shader) != saved.0.get(*shader)) {
            let options = ShaderInfo::read(root, shader).options;
            let names: Vec<&str> = options.iter().map(|option| option.name.as_str()).collect();
            let values: Vec<f32> = options.iter().map(|option| self.get(shader, option)).collect();
            let path = post_values::values_path(&folder, shader);
            let written = if names.is_empty() {
                Err(anyhow!("the shader has no options now"))
            } else {
                post_values::write_values(&path, &post_values::values_text(shader, &names, &values))
                    .map_err(|error| anyhow!(error))
            };
            if let Err(error) = written {
                errors.push(format!("{shader}{VALUES_SUFFIX}: {error:#}"));
            }
        }
        if !errors.is_empty() {
            bail!("{}", errors.join("\n"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHADER: &str = "//! interface: mge-xe-wgsl 1\n//! passes: a\n\
                          //! variables: x f32 = 0.5, y f32 = 2\n//! settings: x, y\n";

    fn game(name: &str) -> std::path::PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("mge-gui-values-{name}-{nonce}"));
        fs::create_dir_all(root.join(SHADER_FOLDER)).unwrap();
        for shader in ["One", "Two"] {
            fs::write(root.join(SHADER_FOLDER).join(format!("{shader}.wgsl")), SHADER).unwrap();
        }
        root
    }

    #[test]
    fn a_change_writes_the_file_of_its_shader_alone_and_reads_back() {
        let root = game("write");
        let file = |shader: &str| post_values::values_path(&root.join(SHADER_FOLDER), shader);
        let saved = ShaderValues::load(&root);
        assert_eq!(saved, ShaderValues::default());

        let mut values = saved.clone();
        values.set("One", "x", 0.75);
        assert_eq!(values.changed(&saved), ["One: x"]);
        values.save(&root, &saved).unwrap();
        assert!(file("One").exists() && !file("Two").exists());

        // The file has all the options, so the one with its default reads back too.
        let read = ShaderValues::load(&root);
        let options = ShaderInfo::read(&root, "One").options;
        assert_eq!([read.get("One", &options[0]), read.get("One", &options[1])], [0.75, 2.0]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_values_file_with_no_shader_is_left_out_and_a_failed_write_is_named() {
        let root = game("missing");
        fs::write(root.join(SHADER_FOLDER).join("Gone.values.toml"), "x = 1.0\n").unwrap();
        let saved = ShaderValues::load(&root);
        assert_eq!(saved, ShaderValues::default());

        let mut values = saved.clone();
        values.set("Gone", "x", 3.0);
        values.set("Two", "y", 4.0);
        let error = values.save(&root, &saved).unwrap_err().to_string();
        assert!(error.contains("Gone.values.toml"), "{error}");
        assert_eq!(ShaderValues::load(&root).changed(&saved), ["Two: x", "Two: y"]);
        fs::remove_dir_all(root).unwrap();
    }
}
