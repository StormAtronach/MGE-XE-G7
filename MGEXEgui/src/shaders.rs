use std::{fs, path::Path};

use mge_config::post_header::{self, Header};

/// The folder of the post shaders, in the game folder.
const SHADER_FOLDER: &str = "Data Files/shaders/XEshaders";

/// Category shown for a shader whose header has no category.
pub const UNCATEGORIZED: &str = "custom";

#[derive(Clone, Debug)]
pub struct ShaderInfo {
    pub name: String,
    pub category: String,
    /// The place in the order of the chain, as the game computes it ([`Header::priority`]).
    pub priority: i64,
}

impl ShaderInfo {
    fn new(name: String, header: &Header) -> Self {
        let category = if header.category.is_empty() {
            UNCATEGORIZED
        } else {
            &header.category
        };
        Self {
            name,
            category: category.to_owned(),
            priority: header.priority(),
        }
    }

    /// The game reads exactly this priority as "no category": it does not sort the shader, which
    /// keeps its place behind the one before it. With a `priority_adjust`, a shader without a
    /// category is sorted too.
    fn is_uncategorized(&self) -> bool {
        self.priority == Header::default().priority()
    }
}

/// Reads the header of a shader file. As in the game and the renderer, the file does not have to
/// be valid UTF-8.
fn read_header(path: &Path) -> Result<Header, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    post_header::parse(&String::from_utf8_lossy(&bytes))
}

#[derive(Clone, Debug, Default)]
pub struct ShaderCatalog {
    pub shaders: Vec<ShaderInfo>,
}

impl ShaderCatalog {
    /// Lists the `.wgsl` files that are directly in the shader folder and have a valid header.
    pub fn scan(root: &Path) -> Self {
        let mut shaders = Vec::new();
        if let Ok(entries) = fs::read_dir(root.join(SHADER_FOLDER)) {
            for entry in entries.flatten() {
                let path = entry.path();
                let is_wgsl = path
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("wgsl"));
                if !is_wgsl || !path.is_file() {
                    continue;
                }
                let name = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default().to_owned();
                if let Ok(header) = read_header(&path) {
                    shaders.push(ShaderInfo::new(name, &header));
                }
            }
        }
        shaders.sort_by(|left, right| left.name.cmp(&right.name));
        Self { shaders }
    }

    pub fn get(&self, name: &str) -> Option<&ShaderInfo> {
        self.shaders.iter().find(|shader| shader.name == name)
    }

    /// Category shown beside a chain entry; empty when the shader is not in the catalog.
    pub fn category_of(&self, name: &str) -> &str {
        self.get(name).map_or("", |shader| shader.category.as_str())
    }

    /// Add `name` to `active` at its sorted position.
    ///
    /// Categorized shaders land before the first categorized entry of a higher
    /// priority; uncategorized ones are appended, and are skipped over while
    /// searching for that position. Deliberately not a full sort: it leaves any
    /// manual ordering of same-priority entries alone, which the runtime's
    /// `stable_sort` then preserves.
    ///
    /// A `name` that is not in the catalog is not added. Entries of `active` that
    /// are not in the catalog stay in their order, and the search for the
    /// position skips them.
    pub fn insert_sorted(&self, active: &mut Vec<String>, name: &str) {
        if active.iter().any(|entry| entry == name) {
            return;
        }
        let Some(shader) = self.get(name) else {
            return;
        };
        if shader.is_uncategorized() {
            active.push(name.to_owned());
            return;
        }

        let mut insert_at = active.len();
        for (index, entry) in active.iter().enumerate() {
            let Some(other) = self.get(entry) else {
                continue;
            };
            if other.is_uncategorized() {
                continue;
            }
            if shader.priority < other.priority {
                insert_at = index;
                break;
            }
        }
        active.insert(insert_at, name.to_owned());
    }

    /// The chain a quality preset produces, in sorted order.
    pub fn preset_chain(&self, preset: usize) -> Vec<String> {
        let mut active = Vec::new();
        if let Some((_, names)) = PRESETS.get(preset) {
            for name in *names {
                self.insert_sorted(&mut active, name);
            }
        }
        active
    }

    /// The chain the seven feature dropdowns describe, rebuilt from scratch.
    ///
    /// The rebuild order is the legacy handler's and is load-bearing for one
    /// pair: "Underwater Interior Effects" and "Underwater Effects" are both
    /// `scene`, so only insertion order separates them.
    pub fn chain_from_effects(&self, selections: &[usize]) -> Vec<String> {
        let mut active = Vec::new();
        for &index in EFFECT_REBUILD_ORDER {
            let Some(effect) = EFFECT_OPTIONS.get(index) else {
                continue;
            };
            let Some(&selected) = selections.get(index) else {
                continue;
            };
            if selected > 0
                && let Some(name) = effect.shaders.get(selected - 1)
            {
                self.insert_sorted(&mut active, name);
            }
        }
        active
    }
}

/// One feature dropdown on the left pane: a caption, its option captions, and
/// the shader each non-`Off` option contributes. `options` is always one longer
/// than `shaders`, because option 0 is "Off".
pub struct EffectOption {
    pub label: &'static str,
    pub options: &'static [&'static str],
    pub shaders: &'static [&'static str],
}

pub const EFFECT_OPTIONS: &[EffectOption] = &[
    EffectOption {
        label: "shaders.effects.hdr",
        options: &["common.choices.off", "common.choices.on"],
        shaders: &["Eye Adaptation (HDR)"],
    },
    EffectOption {
        label: "shaders.effects.ssao",
        options: &["common.choices.off", "shaders.quality.medium", "shaders.quality.high"],
        shaders: &["SSAO Fast", "SSAO HQ"],
    },
    EffectOption {
        label: "shaders.effects.bloom",
        options: &["common.choices.off", "shaders.quality.fine", "shaders.quality.soft"],
        shaders: &["Bloom Fine", "Bloom Soft"],
    },
    EffectOption {
        label: "shaders.effects.sunshafts",
        options: &["common.choices.off", "common.choices.on"],
        shaders: &["Sunshafts"],
    },
    EffectOption {
        label: "shaders.effects.depth_of_field",
        options: &["common.choices.off", "common.choices.on"],
        shaders: &["Depth of Field"],
    },
    EffectOption {
        label: "shaders.effects.underwater_sunshafts",
        options: &["common.choices.off", "common.choices.on"],
        shaders: &["Underwater Effects"],
    },
    EffectOption {
        label: "shaders.effects.interior_caustics",
        options: &["common.choices.off", "common.choices.on"],
        shaders: &["Underwater Interior Effects"],
    },
];

/// Indices into [`EFFECT_OPTIONS`] in the order the legacy handler added them:
/// SSAO, interior caustics, underwater sunshafts, depth of field, sunshafts,
/// bloom, HDR. See [`ShaderCatalog::chain_from_effects`].
const EFFECT_REBUILD_ORDER: &[usize] = &[1, 6, 5, 4, 3, 2, 0];

/// Which option a feature dropdown shows for the current chain: 0 for "Off",
/// otherwise one past the index of whichever of its shaders is active.
pub fn effect_selection(active: &[String], effect: &EffectOption) -> usize {
    for name in active {
        if let Some(index) = effect.shaders.iter().position(|shader| shader == name) {
            return index + 1;
        }
    }
    0
}

/// Index of the preset this chain reproduces exactly, or [`CUSTOM_PRESET`].
pub fn matching_preset(active: &[String]) -> usize {
    PRESETS
        .iter()
        .position(|(_, names)| {
            names.len() == active.len() && names.iter().zip(active).all(|(name, entry)| *name == entry.as_str())
        })
        .unwrap_or(CUSTOM_PRESET)
}

/// Sentinel index of the trailing "Custom" entry in the preset dropdown. It is
/// not a preset: selecting it changes nothing, and it is what the dropdown shows
/// whenever the chain matches no preset.
pub const CUSTOM_PRESET: usize = PRESETS.len();

/// Captions for the preset dropdown, including the trailing "Custom" sentinel.
pub fn preset_labels() -> Vec<&'static str> {
    PRESETS
        .iter()
        .map(|(name, _)| *name)
        .chain(std::iter::once("shaders.presets.custom"))
        .collect()
}

pub const PRESETS: &[(&str, &[&str])] = &[
    ("shaders.presets.lowest", &["Bloom Fine"]),
    ("shaders.presets.low", &["Sunshafts", "Bloom Fine", "Eye Adaptation (HDR)"]),
    (
        "shaders.presets.medium",
        &["SSAO Fast", "Sunshafts", "Bloom Fine", "Eye Adaptation (HDR)"],
    ),
    (
        "shaders.presets.high",
        &[
            "SSAO Fast",
            "Underwater Interior Effects",
            "Underwater Effects",
            "Sunshafts",
            "Bloom Soft",
            "Eye Adaptation (HDR)",
        ],
    ),
    (
        "shaders.presets.very_high",
        &[
            "SSAO HQ",
            "Underwater Interior Effects",
            "Underwater Effects",
            "Sunshafts",
            "Bloom Soft",
            "Eye Adaptation (HDR)",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use std::{
        env,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    /// The catalog of the shader files that ship with MGE XE.
    fn stock_catalog() -> ShaderCatalog {
        ShaderCatalog::scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets"))
    }

    /// The text of a shader file: the two lines that each file needs, then `lines`.
    fn shader_text(lines: &str) -> String {
        format!("//! interface: mge-xe-wgsl 1\n//! passes: main\n{lines}")
    }

    /// A shader whose header has `lines` after the two lines that each file needs.
    fn shader(name: &str, lines: &str) -> ShaderInfo {
        ShaderInfo::new(name.to_owned(), &post_header::parse(&shader_text(lines)).unwrap())
    }

    /// A new game folder with `files` in its shader folder. The test removes it.
    fn game_folder(test: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = env::temp_dir().join(format!("mge-gui-{test}-{nonce}"));
        for (name, contents) in files {
            let path = root.join(SHADER_FOLDER).join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        root
    }

    /// W700: the list has the `.wgsl` files that are directly in the folder, with the category
    /// and the place of their headers. An `.fx` does not count, also not one with the same name.
    /// A file that is not valid UTF-8 is read as in the game. A file with a wrong header is not
    /// in the list.
    #[test]
    fn the_scan_lists_the_wgsl_files_of_the_folder() {
        let tone = shader_text("//! category: tone\n//! priority_adjust: 5\n");
        let lens = shader_text("//! category: lens\n");
        let not_utf8 = [lens.as_bytes(), b"// caf\xE9\n"].concat();
        let effect = b"technique T0 < string category = \"scene\"; > { }";
        let root = game_folder(
            "shader-scan",
            &[
                ("Tone.wgsl", tone.as_bytes()),
                ("Tone.fx", effect),
                ("Only Fx.fx", effect),
                ("Not UTF-8.WGSL", &not_utf8),
                ("Plain.wgsl", shader_text("").as_bytes()),
                ("Wrong.wgsl", shader_text("//! category: sky\n").as_bytes()),
                ("pack/Inside.wgsl", lens.as_bytes()),
            ],
        );
        let catalog = ShaderCatalog::scan(&root);
        fs::remove_dir_all(root).unwrap();

        let listed: Vec<(&str, &str, i64)> = catalog
            .shaders
            .iter()
            .map(|shader| (shader.name.as_str(), shader.category.as_str(), shader.priority))
            .collect();
        assert_eq!(
            listed,
            [
                ("Not UTF-8", "lens", 3_000_000),
                ("Plain", UNCATEGORIZED, 6_000_000),
                ("Tone", "tone", 5_000_005),
            ]
        );
    }

    /// W700: MGE XE ships a `.wgsl` file for each name of the presets, the effect choices and
    /// the default chain. The catalog has all 12 files that it ships.
    #[test]
    fn the_shipped_files_have_each_name_of_the_presets_and_choices() {
        let catalog = stock_catalog();
        let names: Vec<&str> = catalog.shaders.iter().map(|shader| shader.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Bloom Fine",
                "Bloom S_A",
                "Bloom Soft",
                "Depth of Field",
                "Depth of Field S_A",
                "Eye Adaptation (HDR)",
                "SSAO Fast",
                "SSAO HQ",
                "SSAO S_A",
                "Sunshafts",
                "Underwater Effects",
                "Underwater Interior Effects",
            ]
        );

        let has = |name: &str| assert!(catalog.get(name).is_some(), "{name}");
        for name in PRESETS.iter().flat_map(|(_, names)| *names) {
            has(name);
        }
        for name in EFFECT_OPTIONS.iter().flat_map(|effect| effect.shaders) {
            has(name);
        }
        for name in &mge_config::Settings::default().shaders.chain {
            has(name);
        }
    }

    /// W700: as in the game, only the priority 6,000,000 means "no category". So a shader
    /// without a category is sorted when it has a `priority_adjust`.
    #[test]
    fn a_shader_without_a_category_is_sorted_by_its_priority_adjust() {
        let catalog = ShaderCatalog {
            shaders: vec![
                shader("Adjusted", "//! priority_adjust: -1\n"),
                shader("Final", "//! category: final\n"),
                shader("None", "//! category: none\n"),
                shader("Plain", ""),
                shader("Tone", "//! category: tone\n"),
            ],
        };
        let mut active = Vec::new();
        for name in ["Final", "Plain", "None", "Adjusted", "Tone"] {
            catalog.insert_sorted(&mut active, name);
        }
        assert_eq!(active, ["Tone", "Adjusted", "Final", "Plain", "None"]);
        for name in ["Adjusted", "None", "Plain"] {
            assert_eq!(catalog.category_of(name), UNCATEGORIZED, "{name}");
        }
    }

    #[test]
    fn sorted_insert_orders_by_category() {
        let catalog = stock_catalog();
        let mut active = Vec::new();
        for name in ["Eye Adaptation (HDR)", "Bloom Soft", "Sunshafts", "SSAO Fast"] {
            catalog.insert_sorted(&mut active, name);
        }
        assert_eq!(active, vec!["SSAO Fast", "Sunshafts", "Bloom Soft", "Eye Adaptation (HDR)"]);
    }

    #[test]
    fn sorted_insert_ignores_duplicates_and_unknown_names() {
        let catalog = stock_catalog();
        let mut active = vec!["Sunshafts".to_owned()];
        catalog.insert_sorted(&mut active, "Sunshafts");
        catalog.insert_sorted(&mut active, "Not A Shader");
        assert_eq!(active, vec!["Sunshafts"]);
    }

    /// W699: a chain can have names that the catalog does not list. They stay in their places
    /// when a shader is added, and they do not change where it goes.
    #[test]
    fn sorted_insert_keeps_unlisted_names_in_place() {
        let catalog = stock_catalog();
        let mut active = ["First", "Sunshafts", "Middle", "Eye Adaptation (HDR)", "Last"]
            .map(str::to_owned)
            .to_vec();
        for name in ["Bloom Fine", "SSAO Fast"] {
            catalog.insert_sorted(&mut active, name);
        }
        assert_eq!(
            active,
            [
                "First",
                "SSAO Fast",
                "Sunshafts",
                "Middle",
                "Bloom Fine",
                "Eye Adaptation (HDR)",
                "Last"
            ]
        );

        let mut only_unlisted = vec!["First".to_owned()];
        catalog.insert_sorted(&mut only_unlisted, "Sunshafts");
        assert_eq!(only_unlisted, ["First", "Sunshafts"]);
    }

    /// W699: a name that the catalog does not list has no category. It makes the preset
    /// "Custom", and the effect choices still show the other shaders of the chain.
    #[test]
    fn an_unlisted_name_reads_as_custom_and_keeps_the_effect_choices() {
        let catalog = stock_catalog();
        let selections = |active: &[String]| -> Vec<usize> {
            EFFECT_OPTIONS.iter().map(|effect| effect_selection(active, effect)).collect()
        };
        let preset = catalog.preset_chain(1);
        let mut active = preset.clone();
        active.insert(1, "Unlisted".to_owned());

        assert_eq!(catalog.category_of("Unlisted"), "");
        assert_eq!(matching_preset(&active), CUSTOM_PRESET);
        assert_eq!(selections(&active), selections(&preset));
    }

    #[test]
    fn presets_survive_the_sorted_insert_unchanged() {
        let catalog = stock_catalog();
        for (index, (_, names)) in PRESETS.iter().enumerate() {
            assert_eq!(catalog.preset_chain(index), *names, "preset {index}");
        }
    }

    #[test]
    fn effect_selections_round_trip_through_the_chain() {
        let catalog = stock_catalog();
        for (index, (_, _)) in PRESETS.iter().enumerate() {
            let chain = catalog.preset_chain(index);
            let selections: Vec<usize> = EFFECT_OPTIONS.iter().map(|effect| effect_selection(&chain, effect)).collect();
            assert_eq!(catalog.chain_from_effects(&selections), chain, "preset {index}");
            assert_eq!(matching_preset(&chain), index);
        }
    }

    #[test]
    fn an_unrecognised_chain_reads_as_custom() {
        assert_eq!(matching_preset(&["Sunshafts".to_owned()]), CUSTOM_PRESET);
        assert_eq!(preset_labels().len(), CUSTOM_PRESET + 1);
        assert_eq!(preset_labels()[CUSTOM_PRESET], "shaders.presets.custom");
    }
}
