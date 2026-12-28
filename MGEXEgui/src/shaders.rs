use std::{collections::BTreeMap, fs, path::Path};

use mge_config::{
    post_header::{self, Header, NO_CATEGORY},
    post_options::{self, PostOption},
};

/// The folder of the post shaders, in the game folder.
pub(crate) const SHADER_FOLDER: &str = "Data Files/shaders/XEshaders";

/// Category shown for a shader whose header has no category.
pub const UNCATEGORIZED: &str = "custom";

/// What is wrong with the file of a shader. A shader without a problem can still fail: only the
/// game compiles it.
#[derive(Clone, Debug, PartialEq)]
pub enum ShaderProblem {
    /// There is no file here that can be read. Outside Mod Organizer, this is also so for a file
    /// of its mods.
    NotFound,
    /// The game does not accept the header, for this reason.
    BadHeader(String),
}

#[derive(Clone, Debug)]
pub struct ShaderInfo {
    /// The file name, which the chain has.
    pub name: String,
    /// The name for the player: the `title` of the header, else the file name.
    pub title: String,
    pub category: String,
    /// The place in the order of the chain, as the game computes it ([`Header::priority`]).
    pub priority: i64,
    /// The `priority_adjust` of the header, a part of `priority`.
    pub priority_adjust: i64,
    /// A shader with a problem is listed, but it cannot be added to the chain.
    pub problem: Option<ShaderProblem>,
    /// What a player can adjust in the shader: its settings.
    pub options: Vec<PostOption>,
    /// The header has no `settings` line, so a mod controls the shader. The game menu has the
    /// same rule.
    pub of_mod: bool,
}

/// Why Move up or Move down cannot swap two entries ([`ShaderCatalog::swap_blocker`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SwapBlock<'a> {
    /// The game sorts the two by their categories, in this order. Neither has a
    /// `priority_adjust`.
    Categories(&'a str, &'a str),
    /// A `priority_adjust` is a part of the order of the two, so their categories do not explain it.
    Adjust,
}

impl ShaderInfo {
    fn new(name: String, header: Result<Header, ShaderProblem>) -> Self {
        let (header, problem) = match header {
            Ok(header) => (header, None),
            Err(problem) => (Header::default(), Some(problem)),
        };
        let category = if header.category.is_empty() {
            UNCATEGORIZED
        } else {
            &header.category
        };
        let title = if header.title.is_empty() { &name } else { &header.title };
        Self {
            title: title.clone(),
            category: category.to_owned(),
            priority: header.priority(),
            priority_adjust: header.priority_adjust,
            of_mod: problem.is_none() && header.settings.is_empty(),
            problem,
            options: Vec::new(),
            name,
        }
    }

    /// Reads the shader `name` with its options from its files.
    pub(crate) fn read(root: &Path, name: &str) -> Self {
        let header = read_header(root, name);
        let options = header.as_ref().map_or_else(
            |_| Vec::new(),
            |header| post_options::read_options(&root.join(SHADER_FOLDER), name, header),
        );
        Self {
            options,
            ..Self::new(name.to_owned(), header)
        }
    }

    /// The game reads exactly this priority as "no category": it does not sort the shader, which
    /// keeps its place behind the one before it. With a `priority_adjust`, a shader without a
    /// category is sorted too.
    fn is_uncategorized(&self) -> bool {
        self.priority == NO_CATEGORY
    }
}

/// Reads the header of the shader `name`. As in the game and the renderer, the name is a part of
/// the path, so it can have a subfolder. The file does not have to be valid UTF-8.
fn read_header(root: &Path, name: &str) -> Result<Header, ShaderProblem> {
    let path = root.join(format!("{SHADER_FOLDER}/{name}.wgsl"));
    let bytes = fs::read(path).map_err(|_| ShaderProblem::NotFound)?;
    post_header::parse(&String::from_utf8_lossy(&bytes)).map_err(ShaderProblem::BadHeader)
}

/// The problems of the shaders of `chain`, by name. This reads their files, so do not call it in
/// each frame.
///
/// It does not use the catalog. The catalog does not have the files of subfolders, and it needs
/// the exact upper and lower case of a name, but the game does not.
pub fn chain_problems(root: &Path, chain: &[String]) -> BTreeMap<String, ShaderProblem> {
    chain
        .iter()
        .filter_map(|name| Some((name.clone(), read_header(root, name).err()?)))
        .collect()
}

/// The shaders of `chain` whose files the game reads, by name. As [`chain_problems`], this reads
/// their files, and it does not use the catalog. The window uses it for the names that the
/// catalog does not list, to put them in the order of the game.
pub fn chain_shaders(root: &Path, chain: &[String]) -> BTreeMap<String, ShaderInfo> {
    chain
        .iter()
        .filter_map(|name| {
            let shader = ShaderInfo::read(root, name);
            shader.problem.is_none().then(|| (name.clone(), shader))
        })
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct ShaderCatalog {
    pub shaders: Vec<ShaderInfo>,
    /// The `.fx` files of the folder with no `.wgsl` of the same name: shaders of Direct3D 9,
    /// which do nothing on wgpu.
    pub fx_only: Vec<String>,
}

impl ShaderCatalog {
    /// Lists the `.wgsl` files that are directly in the shader folder, and the `.fx` files there
    /// that have no `.wgsl`.
    pub fn scan(root: &Path) -> Self {
        let mut shaders = Vec::new();
        let mut fx_files = Vec::new();
        if let Ok(entries) = fs::read_dir(root.join(SHADER_FOLDER)) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let has_extension = |wanted: &str| {
                    path.extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case(wanted))
                };
                let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
                    continue;
                };
                if has_extension("wgsl") {
                    shaders.push(ShaderInfo::read(root, name));
                } else if has_extension("fx") {
                    fx_files.push(name.to_owned());
                }
            }
        }
        // In the order of the names that the page shows.
        shaders.sort_by_cached_key(|shader| (shader.title.to_lowercase(), shader.name.clone()));
        // Windows compares file names without case, so `Tone.fx` has its `TONE.wgsl`.
        let mut fx_only: Vec<String> = fx_files
            .into_iter()
            .filter(|fx| !shaders.iter().any(|shader| shader.name.eq_ignore_ascii_case(fx)))
            .collect();
        fx_only.sort();
        Self { shaders, fx_only }
    }

    /// The shader `name`, if it has no problem.
    pub fn get(&self, name: &str) -> Option<&ShaderInfo> {
        self.shaders
            .iter()
            .find(|shader| shader.name == name && shader.problem.is_none())
    }

    /// Category shown beside a chain entry; empty when the shader is not in the catalog.
    pub fn category_of(&self, name: &str) -> &str {
        self.get(name).map_or("", |shader| shader.category.as_str())
    }

    /// The name to show for the chain entry `name`: its title, else the entry itself.
    pub fn title_of<'a>(&'a self, name: &'a str, others: &'a BTreeMap<String, ShaderInfo>) -> &'a str {
        self.chain_shader(name, others).map_or(name, |shader| shader.title.as_str())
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
    ///
    /// When `active` is in the order of the game, the result is too: [`Self::sort_chain`] leaves
    /// it as it is. A push and then [`Self::sort_chain`] gives the game's order as well, but it
    /// moves a shader without a category at the start of the chain behind a new shader of a lower
    /// priority. This insert leaves such entries in their places (W699).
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

    /// The shader of the chain entry `name`: from the catalog, else from `others`
    /// ([`chain_shaders`]).
    pub fn chain_shader<'a>(&'a self, name: &str, others: &'a BTreeMap<String, ShaderInfo>) -> Option<&'a ShaderInfo> {
        self.get(name).or_else(|| others.get(name))
    }

    /// Puts `active` in the order that the game uses for it ([`post_header::chain_priorities`]).
    /// An entry with no shader (no file, or a header that the game does not accept) does not
    /// load in the game; here it has no category, so it stays behind the entry before it.
    pub fn sort_chain(&self, active: &mut Vec<String>, others: &BTreeMap<String, ShaderInfo>) {
        let own: Vec<i64> = active
            .iter()
            .map(|name| self.chain_shader(name, others).map_or(NO_CATEGORY, |shader| shader.priority))
            .collect();
        let priorities = post_header::chain_priorities(&own);
        let mut order: Vec<usize> = (0..active.len()).collect();
        order.sort_by_key(|&index| priorities[index]);
        *active = order.into_iter().map(|index| active[index].clone()).collect();
    }

    /// Why the entries `upper` and `upper + 1` of `active` cannot change places: the game would
    /// sort them back. `None` when the swap keeps the game's order. `active` is in the game's
    /// order.
    pub fn swap_blocker<'a>(
        &'a self,
        active: &[String],
        upper: usize,
        others: &'a BTreeMap<String, ShaderInfo>,
    ) -> Option<SwapBlock<'a>> {
        let lower = upper + 1;
        if lower >= active.len() {
            return None;
        }
        let mut swapped = active.to_vec();
        swapped.swap(upper, lower);
        let mut sorted = swapped.clone();
        self.sort_chain(&mut sorted, others);
        if sorted == swapped {
            return None;
        }

        let shader = |name: &str| self.chain_shader(name, others);
        match (shader(&active[upper]), shader(&active[lower])) {
            (Some(first), Some(second)) if first.priority_adjust == 0 && second.priority_adjust == 0 => {
                Some(SwapBlock::Categories(&first.category, &second.category))
            }
            _ => Some(SwapBlock::Adjust),
        }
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

    /// Changes one feature dropdown to `selected` (0 is "Off") in the chain `active`.
    ///
    /// Only the shaders of this effect change. "Off" removes them. A new shader takes the place
    /// of the first one, and the others go. If the effect has no shader in the chain, the new
    /// one goes next to the same shader as in the chain that the dropdowns describe: directly
    /// before the next one of that chain that is active, else directly after the previous one.
    /// If neither is active, it goes where [`Self::insert_sorted`] puts it.
    ///
    /// A shader that is not in the catalog cannot be selected: then nothing changes.
    pub fn set_effect(&self, active: &mut Vec<String>, index: usize, selected: usize) {
        let Some(effect) = EFFECT_OPTIONS.get(index) else {
            return;
        };
        let is_of_effect = |entry: &str| effect.shaders.contains(&entry);
        if selected == 0 {
            active.retain(|entry| !is_of_effect(entry));
            return;
        }
        let Some(&name) = effect.shaders.get(selected - 1) else {
            return;
        };
        if self.get(name).is_none() {
            return;
        }

        if let Some(first) = active.iter().position(|entry| is_of_effect(entry)) {
            let mut rest = active.split_off(first + 1);
            rest.retain(|entry| !is_of_effect(entry));
            active[first] = name.to_owned();
            active.append(&mut rest);
            return;
        }

        let mut selections = effect_selections(active);
        selections[index] = selected;
        let described = self.chain_from_effects(&selections);
        let place_of = |entry: &String| active.iter().position(|other| other == entry);
        let place = described.iter().position(|entry| entry == name).and_then(|at| {
            let next = described[at + 1..].iter().find_map(place_of);
            next.or_else(|| {
                let previous = described[..at].iter().rev().find_map(place_of);
                previous.map(|previous| previous + 1)
            })
        });
        match place {
            Some(place) => active.insert(place, name.to_owned()),
            None => self.insert_sorted(active, name),
        }
    }

    /// The chain the seven feature dropdowns describe, built from scratch.
    /// [`Self::set_effect`] takes the place of a new shader from it.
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
        options: &["common.choices.off", "common.choices.on"],
        shaders: &["SSAO S_A"],
    },
    EffectOption {
        label: "shaders.effects.bloom",
        options: &["common.choices.off", "common.choices.on"],
        shaders: &["Bloom"],
    },
    EffectOption {
        label: "shaders.effects.sunshafts",
        options: &["common.choices.off", "common.choices.on"],
        shaders: &["Sunshafts"],
    },
    EffectOption {
        label: "shaders.effects.depth_of_field",
        options: &["common.choices.off", "shaders.quality.classic", "shaders.quality.lens"],
        shaders: &["Depth of Field", "Depth of Field S_A"],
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
fn effect_selection(active: &[String], effect: &EffectOption) -> usize {
    for name in active {
        if let Some(index) = effect.shaders.iter().position(|shader| shader == name) {
            return index + 1;
        }
    }
    0
}

/// The option that each feature dropdown shows for the current chain, in the order of
/// [`EFFECT_OPTIONS`].
pub fn effect_selections(active: &[String]) -> Vec<usize> {
    EFFECT_OPTIONS.iter().map(|effect| effect_selection(active, effect)).collect()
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

/// The first one is the chain of a new `mgeXE.toml`.
pub const PRESETS: &[(&str, &[&str])] = &[
    ("shaders.presets.recommended", &["SSAO S_A", "Sunshafts", "Bloom"]),
    ("shaders.presets.lowest", &["Bloom"]),
    ("shaders.presets.low", &["Sunshafts", "Bloom", "Eye Adaptation (HDR)"]),
    (
        "shaders.presets.medium",
        &["SSAO S_A", "Sunshafts", "Bloom", "Eye Adaptation (HDR)"],
    ),
    (
        "shaders.presets.high",
        &[
            "SSAO S_A",
            "Underwater Interior Effects",
            "Underwater Effects",
            "Sunshafts",
            "Bloom",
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
        ShaderInfo::new(name.to_owned(), Ok(post_header::parse(&shader_text(lines)).unwrap()))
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
    /// A file that is not valid UTF-8 is read as in the game. A file with a wrong header is in
    /// the list with a warning, but it cannot be added to the chain.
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

        let (wrong, usable): (Vec<&ShaderInfo>, Vec<&ShaderInfo>) =
            catalog.shaders.iter().partition(|shader| shader.problem.is_some());
        let listed: Vec<(&str, &str, i64)> = usable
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

        assert_eq!(wrong.len(), 1);
        assert_eq!(wrong[0].name, "Wrong");
        let reason = "the category `sky` is not known".to_owned();
        assert_eq!(wrong[0].problem, Some(ShaderProblem::BadHeader(reason)));
        assert!(catalog.get("Wrong").is_none());
        assert_eq!(catalog.category_of("Wrong"), "");
        let mut active = vec!["Tone".to_owned()];
        catalog.insert_sorted(&mut active, "Wrong");
        assert_eq!(active, ["Tone"]);

        // W336 piece 6: the Shaders part names the `.fx` files that have no `.wgsl`.
        assert_eq!(catalog.fx_only, ["Only Fx"]);
    }

    /// W700: the warnings of the chain. A shader with a good file has none, also when its name
    /// has a subfolder or another upper and lower case, as in the game. The others have their
    /// reason. A full path as a name does not leave the shader folder.
    #[test]
    fn the_chain_warnings_follow_the_paths_of_the_files() {
        let good = shader_text("");
        let root = game_folder(
            "shader-warnings",
            &[
                ("Good.wgsl", good.as_bytes()),
                ("Only Fx.fx", b"technique T0 { }"),
                ("Wrong.wgsl", b"// no header\n"),
                ("pack/Inside.wgsl", good.as_bytes()),
                ("pack/Wrong.wgsl", shader_text("//! category: sky\n").as_bytes()),
            ],
        );
        let outside = root.join("Outside");
        fs::write(outside.with_extension("wgsl"), &good).unwrap();
        let outside = outside.to_str().unwrap().to_owned();
        let chain = [
            "Good",
            "gOOD",
            "pack/Inside",
            "pack\\inside",
            "Wrong",
            "pack/Wrong",
            "Missing",
            "pack/Missing",
            "Only Fx",
            &outside,
        ]
        .map(str::to_owned);
        let problems = chain_problems(&root, &chain);
        fs::remove_dir_all(root).unwrap();

        let bad_header = |reason: &str| ShaderProblem::BadHeader(reason.to_owned());
        let no_interface = format!("no line `//! interface: {}` at its start", post_header::INTERFACE);
        let expected = BTreeMap::from([
            ("Wrong".to_owned(), bad_header(&no_interface)),
            ("pack/Wrong".to_owned(), bad_header("the category `sky` is not known")),
            ("Missing".to_owned(), ShaderProblem::NotFound),
            ("pack/Missing".to_owned(), ShaderProblem::NotFound),
            ("Only Fx".to_owned(), ShaderProblem::NotFound),
            (outside, ShaderProblem::NotFound),
        ]);
        assert_eq!(problems, expected);
    }

    /// W700: MGE XE ships a `.wgsl` file for each name of the presets, the effect choices and
    /// the default chain. The catalog has all 8 files that it ships.
    #[test]
    fn the_shipped_files_have_each_name_of_the_presets_and_choices() {
        let catalog = stock_catalog();
        let names: Vec<&str> = catalog.shaders.iter().map(|shader| shader.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "SSAO S_A",
                "Bloom",
                "Depth of Field",
                "Depth of Field S_A",
                "Eye Adaptation (HDR)",
                "Underwater Interior Effects",
                "Sunshafts",
                "Underwater Effects",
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
            fx_only: Vec::new(),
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
        for name in ["Eye Adaptation (HDR)", "Bloom", "Sunshafts", "SSAO S_A"] {
            catalog.insert_sorted(&mut active, name);
        }
        assert_eq!(active, vec!["SSAO S_A", "Sunshafts", "Bloom", "Eye Adaptation (HDR)"]);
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
        for name in ["Bloom", "SSAO S_A"] {
            catalog.insert_sorted(&mut active, name);
        }
        assert_eq!(
            active,
            [
                "First",
                "SSAO S_A",
                "Sunshafts",
                "Middle",
                "Bloom",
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
        let preset = catalog.preset_chain(2);
        let mut active = preset.clone();
        active.insert(1, "Unlisted".to_owned());

        assert_eq!(catalog.category_of("Unlisted"), "");
        assert_eq!(matching_preset(&active), CUSTOM_PRESET);
        assert_eq!(effect_selections(&active), effect_selections(&preset));
    }

    /// The place in [`EFFECT_OPTIONS`] and the option of an effect's shader.
    fn option_of(name: &str) -> (usize, usize) {
        EFFECT_OPTIONS
            .iter()
            .enumerate()
            .find_map(|(index, effect)| {
                let at = effect.shaders.iter().position(|shader| *shader == name)?;
                Some((index, at + 1))
            })
            .unwrap()
    }

    /// W700: an effect choice changes only the shaders of its own effect. All the other names
    /// stay in their order, also the names that are not in the catalog.
    #[test]
    fn an_effect_choice_keeps_the_other_shaders_in_order() {
        // A shader of a mod pack: in the catalog, but no effect choice. It sorts like the bloom
        // shaders.
        let mut catalog = stock_catalog();
        catalog.shaders.push(shader("Pack Glow", "//! category: sensor\n"));
        let choose = |catalog: &ShaderCatalog, chain: &[&str], name: &str| {
            let mut active: Vec<String> = chain.iter().map(|entry| (*entry).to_owned()).collect();
            let (index, selected) = option_of(name);
            catalog.set_effect(&mut active, index, selected);
            active
        };
        let turn_off = |catalog: &ShaderCatalog, chain: &[&str], name: &str| {
            let mut active: Vec<String> = chain.iter().map(|entry| (*entry).to_owned()).collect();
            catalog.set_effect(&mut active, option_of(name).0, 0);
            active
        };

        // This is not the order of the game.
        let chain = ["Eye Adaptation (HDR)", "Unlisted", "Depth of Field", "Pack Glow", "Sunshafts"];
        // Another shader of the effect takes the place of the old one.
        assert_eq!(
            choose(&catalog, &chain, "Depth of Field S_A"),
            [
                "Eye Adaptation (HDR)",
                "Unlisted",
                "Depth of Field S_A",
                "Pack Glow",
                "Sunshafts"
            ]
        );
        assert_eq!(
            turn_off(&catalog, &chain, "Depth of Field S_A"),
            ["Eye Adaptation (HDR)", "Unlisted", "Pack Glow", "Sunshafts"]
        );
        // A new effect goes directly before the next active shader of the choices.
        let chain = ["Eye Adaptation (HDR)", "Unlisted", "Bloom", "Pack Glow", "Sunshafts"];
        assert_eq!(
            choose(&catalog, &chain, "Depth of Field"),
            [
                "Eye Adaptation (HDR)",
                "Unlisted",
                "Depth of Field",
                "Bloom",
                "Pack Glow",
                "Sunshafts",
            ]
        );
        // Without a next one, it goes directly after the previous one.
        assert_eq!(
            choose(&catalog, &["Sunshafts", "Unlisted"], "Bloom"),
            ["Sunshafts", "Bloom", "Unlisted"]
        );
        // Without both, it goes where the sorted insert puts it.
        assert_eq!(
            choose(&catalog, &["Unlisted", "Pack Glow", "Other"], "Sunshafts"),
            ["Unlisted", "Sunshafts", "Pack Glow", "Other"]
        );

        // With two shaders of one effect, only a choice of that effect changes them.
        let two = ["Depth of Field S_A", "Unlisted", "Depth of Field", "Other"];
        assert_eq!(
            choose(&catalog, &two, "Depth of Field"),
            ["Depth of Field", "Unlisted", "Other"]
        );
        assert_eq!(turn_off(&catalog, &two, "Depth of Field"), ["Unlisted", "Other"]);
        assert_eq!(
            choose(&catalog, &two, "Sunshafts"),
            ["Sunshafts", "Depth of Field S_A", "Unlisted", "Depth of Field", "Other"]
        );

        // A shader without a file cannot be chosen, but it can be turned off.
        let mut without_lens = catalog.clone();
        without_lens.shaders.retain(|listed| listed.name != "Depth of Field S_A");
        for chain in [&["Depth of Field", "Unlisted"][..], &["Unlisted", "Sunshafts"]] {
            assert_eq!(choose(&without_lens, chain, "Depth of Field S_A"), chain);
        }
        assert_eq!(
            turn_off(&without_lens, &["Depth of Field S_A", "Unlisted"], "Depth of Field S_A"),
            ["Unlisted"]
        );
    }

    /// Q73: the S_A shaders are choices of their effects. The default chain shows them, and
    /// Depth of field shows "Off". A choice of an S_A shader takes the place of the other
    /// shader of its effect, and Depth of Field S_A goes into a chain without depth of field.
    #[test]
    fn the_s_a_shaders_are_choices_of_their_effects() {
        let catalog = stock_catalog();
        let default_chain = mge_config::Settings::default().shaders.chain;
        let selections = effect_selections(&default_chain);
        let (ssao, ssao_s_a) = option_of("SSAO S_A");
        let (bloom, bloom_on) = option_of("Bloom");
        let (depth_of_field, depth_of_field_s_a) = option_of("Depth of Field S_A");
        assert_eq!(selections[ssao], ssao_s_a);
        assert_eq!(selections[bloom], bloom_on);
        assert_eq!(selections[depth_of_field], 0);

        let mut active: Vec<String> = vec!["Sunshafts".to_owned()];
        catalog.set_effect(&mut active, ssao, ssao_s_a);
        catalog.set_effect(&mut active, bloom, bloom_on);
        assert_eq!(active, default_chain);

        let mut changed = selections.clone();
        changed[depth_of_field] = depth_of_field_s_a;
        catalog.set_effect(&mut active, depth_of_field, depth_of_field_s_a);
        assert_eq!(active, catalog.chain_from_effects(&changed));
        assert_eq!(effect_selections(&active), changed);
        let others: Vec<&String> = active.iter().filter(|name| *name != "Depth of Field S_A").collect();
        assert_eq!(others, default_chain.iter().collect::<Vec<_>>());
    }

    /// W700: with only the shaders of the choices in the chain, each change of one choice gives
    /// the chain that a rebuild from all seven choices gives. This is so from each of the 192
    /// combinations, so it is also so for many changes in any order. It is shown for the files
    /// that ship with MGE XE, and for four shaders of mod packs that have no category.
    #[test]
    fn one_effect_choice_at_a_time_gives_the_chain_of_all_the_choices() {
        let stock = stock_catalog();
        let mut packs = stock_catalog();
        for name in ["Sunshafts", "SSAO S_A", "Eye Adaptation (HDR)", "Underwater Effects"] {
            let listed = packs.shaders.iter_mut().find(|listed| listed.name == name).unwrap();
            *listed = shader(name, "");
        }

        let mut combinations: Vec<Vec<usize>> = vec![Vec::new()];
        for effect in EFFECT_OPTIONS {
            combinations = combinations
                .iter()
                .flat_map(|start| (0..effect.options.len()).map(move |option| [start.as_slice(), &[option]].concat()))
                .collect();
        }
        assert_eq!(combinations.len(), 192);

        for (files, catalog) in [("stock", stock), ("packs", packs)] {
            for selections in &combinations {
                let chain = catalog.chain_from_effects(selections);
                assert_eq!(effect_selections(&chain), *selections, "{files}");
                for (index, effect) in EFFECT_OPTIONS.iter().enumerate() {
                    for option in 0..effect.options.len() {
                        let mut changed = selections.clone();
                        changed[index] = option;
                        let mut active = chain.clone();
                        catalog.set_effect(&mut active, index, option);
                        assert_eq!(
                            active,
                            catalog.chain_from_effects(&changed),
                            "{files}: {selections:?} to {changed:?}"
                        );
                    }
                }
            }
        }
    }

    /// The chain of a new `mgeXE.toml` is the first preset, so a new install does not show "Custom".
    #[test]
    fn a_new_install_shows_the_recommended_preset() {
        assert_eq!(PRESETS[0].0, "shaders.presets.recommended");
        assert_eq!(matching_preset(&mge_config::Settings::default().shaders.chain), 0);
    }

    /// No two presets have the same chain: the page could show only the first one of them.
    #[test]
    fn each_preset_has_its_own_chain() {
        for (index, (name, chain)) in PRESETS.iter().enumerate() {
            assert!(PRESETS[..index].iter().all(|(_, other)| other != chain), "{name}");
        }
    }

    /// Each shader of the package has a title, and no two are equal. A file without the key, and
    /// an entry with no file, show their names.
    #[test]
    fn the_titles_are_the_names_for_the_player() {
        let catalog = stock_catalog();
        let none = BTreeMap::new();
        let titles: std::collections::BTreeSet<&str> = catalog.shaders.iter().map(|shader| shader.title.as_str()).collect();
        assert_eq!(titles.len(), catalog.shaders.len());
        assert_eq!(catalog.title_of("SSAO S_A", &none), "Ambient occlusion");
        assert!(titles.iter().all(|title| !title.contains("S_A")));
        assert_eq!(shader("Plain", "").title, "Plain");
        assert_eq!(catalog.title_of("No File", &none), "No File");
        let others = BTreeMap::from([("sub/Lens".to_owned(), shader("sub/Lens", "//! title: Lens blur\n"))]);
        assert_eq!(catalog.title_of("sub/Lens", &others), "Lens blur");
    }

    #[test]
    fn presets_survive_the_sorted_insert_unchanged() {
        let catalog = stock_catalog();
        for (index, (_, names)) in PRESETS.iter().enumerate() {
            assert_eq!(catalog.preset_chain(index), *names, "preset {index}");
        }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    /// W805: the sort gives the order that the renderer uses, with the same rule
    /// ([`post_header::chain_priorities`]); the chains of the presets are in that order already.
    #[test]
    fn the_sort_gives_the_order_of_the_game() {
        let catalog = stock_catalog();
        let none = BTreeMap::new();

        let mut active = names(&["Eye Adaptation (HDR)", "Bloom", "Sunshafts", "SSAO S_A"]);
        catalog.sort_chain(&mut active, &none);
        assert_eq!(active, ["SSAO S_A", "Sunshafts", "Bloom", "Eye Adaptation (HDR)"]);

        // The helper's side: a stable sort of the chain by chain_priorities over the priorities
        // of the files, as Post::order does.
        let chain = names(&["Bloom", "Depth of Field", "Sunshafts", "SSAO S_A", "Underwater Effects"]);
        let own: Vec<i64> = chain.iter().map(|name| catalog.get(name).unwrap().priority).collect();
        let priorities = post_header::chain_priorities(&own);
        let mut helper: Vec<(i64, &String)> = priorities.into_iter().zip(&chain).collect();
        helper.sort_by_key(|(priority, _)| *priority);
        let mut sorted = chain.clone();
        catalog.sort_chain(&mut sorted, &none);
        assert_eq!(sorted, helper.into_iter().map(|(_, name)| name.clone()).collect::<Vec<_>>());

        for (index, (_, preset)) in PRESETS.iter().enumerate() {
            let mut chain = catalog.preset_chain(index);
            catalog.sort_chain(&mut chain, &none);
            assert_eq!(chain, *preset, "preset {index}");
        }
    }

    /// W805: an entry that the catalog does not list sorts by the shader of `others` (a file that
    /// the game reads, in a subfolder); with none, it stays behind the entry before it. On a
    /// chain in the game's order, the sort keeps the result of `insert_sorted`.
    #[test]
    fn the_sort_reads_names_outside_the_catalog_from_others() {
        let catalog = stock_catalog();
        let none = BTreeMap::new();

        let mut active = names(&["Eye Adaptation (HDR)", "No File", "Sunshafts"]);
        catalog.sort_chain(&mut active, &none);
        assert_eq!(active, ["Sunshafts", "Eye Adaptation (HDR)", "No File"]);

        let others = BTreeMap::from([("sub/Lens".to_owned(), shader("sub/Lens", "//! category: lens\n"))]);
        let mut active = names(&["Eye Adaptation (HDR)", "sub/Lens", "Sunshafts"]);
        catalog.sort_chain(&mut active, &others);
        assert_eq!(active, ["Sunshafts", "sub/Lens", "Eye Adaptation (HDR)"]);

        let mut active = names(&["First", "Sunshafts", "Middle", "Eye Adaptation (HDR)", "Last"]);
        for name in ["Bloom", "SSAO S_A"] {
            catalog.insert_sorted(&mut active, name);
        }
        let inserted = active.clone();
        catalog.sort_chain(&mut active, &none);
        assert_eq!(active, inserted);
    }

    /// W805: Move up and Move down can swap two shaders only where the game keeps the order: two
    /// shaders of the same priority, or a shader without a category and any other.
    #[test]
    fn a_swap_is_blocked_where_the_game_sorts_back() {
        let catalog = ShaderCatalog {
            shaders: vec![
                shader("Scene A", "//! category: scene\n"),
                shader("Scene B", "//! category: scene\n"),
                shader("Scene C", "//! category: scene\n//! priority_adjust: 5\n"),
                shader("Lens", "//! category: lens\n"),
                shader("Plain", ""),
                shader("Scene Late", "//! category: scene\n//! priority_adjust: 2500000\n"),
                shader("Plain Early", "//! priority_adjust: -2000000\n"),
            ],
            fx_only: Vec::new(),
        };
        let none = BTreeMap::new();
        let active = names(&["Scene A", "Scene B", "Scene C", "Plain", "Lens"]);

        assert_eq!(catalog.swap_blocker(&active, 0, &none), None);
        assert_eq!(catalog.swap_blocker(&active, 1, &none), Some(SwapBlock::Adjust));
        assert_eq!(catalog.swap_blocker(&active, 2, &none), None);
        assert_eq!(catalog.swap_blocker(&active, 3, &none), None);
        assert_eq!(catalog.swap_blocker(&active, 4, &none), None);

        let active = names(&["Scene A", "Lens"]);
        assert_eq!(
            catalog.swap_blocker(&active, 0, &none),
            Some(SwapBlock::Categories("scene", "lens"))
        );

        // Verdict 1244 f1 C1: an adjust puts a scene shader after a lens shader, and a shader with
        // no category before the lens and after it; the categories do not explain these blocks.
        let active = names(&["Lens", "Scene Late"]);
        assert_eq!(catalog.swap_blocker(&active, 0, &none), Some(SwapBlock::Adjust));
        let active = names(&["Lens", "Plain Early"]);
        assert_eq!(catalog.swap_blocker(&active, 0, &none), Some(SwapBlock::Adjust));
    }

    #[test]
    fn effect_selections_round_trip_through_the_chain() {
        let catalog = stock_catalog();
        for (index, (_, _)) in PRESETS.iter().enumerate() {
            let chain = catalog.preset_chain(index);
            let selections = effect_selections(&chain);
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
