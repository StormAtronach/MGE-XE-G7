//! The core shader files of the package, `Data Files/shaders/core/<name>.wgsl` (D652): the
//! renderer's own shaders, under the names of MGE XE's core `.fx` files.
//!
//! Each file is built in from `assets/Data Files/shaders/core` of the repo. The package has the
//! same files, each with a build line first, `//! core: <build id>` (xtask writes it). At the
//! start of a session, before the first pipeline, the helper reads the file of each name from
//! the places of `Data Files` ([`use_files`]) and chooses for each:
//!
//! - no file, no build line, or the build line of another build: the built-in;
//! - the file of this build with the text of the built-in: the file, which costs no check;
//! - the file of this build with another text (a user edited it): the parts of its list, each
//!   once, each entry that draws the scene once in a form that the host wraps with the store of
//!   "mge" ([`STORED_ENTRIES`], W766), and then every shader that a core file is part of, checked as the device checks it,
//!   with the edited text. A fault gives the built-in, and the log names it.
//!
//! One log line names the choice of each file. A build id with `-dirty` is of the build of the
//! same id without it: the build line of a tree with changes is not the program's when the
//! program was built before the changes (xtask's release check). The session keeps its choice:
//! `mge.reloadDistantLand` does not read the files again.
//!
//! A file is one text, or a list of parts. A part starts after its marker line
//! `//! part: <name>` and ends at the next marker line or at the end of the file. No text may
//! stand before the first marker. Every text has LF line ends, whatever the checkout has.
//!
//! The composition stays in the modules that use the texts: they join the parts as they joined
//! the constants before, and the core mods put their hooks in.

use std::cell::RefCell;
use std::sync::OnceLock;

/// The marker line of a part, before its name.
const MARKER: &str = "//! part: ";

/// The start of the build line, the first line of each core file of the package: the build id
/// follows (`stamp_core_files` of xtask).
const BUILD_LINE: &str = "//! core: ";

/// The folder of the core files under `Data Files`.
pub(crate) const FOLDER: &str = "shaders/core";

/// A core file, built in.
pub(crate) struct CoreFile {
    /// The name in `Data Files/shaders/core`.
    pub name: &'static str,
    /// The text as the build read it: CRLF where the checkout has CRLF.
    source: &'static str,
    /// The names of the parts, in their order. Empty for a file that is one text.
    parts: &'static [&'static str],
    /// The text with LF line ends, made at the first use.
    text: OnceLock<String>,
    /// The edited text of the package's file that the session uses ([`use_files`]).
    chosen: OnceLock<&'static str>,
}

/// A core file of `assets/Data Files/shaders/core`, built in, with the names of its parts.
macro_rules! core_file {
    ($name:literal, $parts:expr) => {
        CoreFile {
            name: $name,
            source: include_str!(concat!("../../../assets/Data Files/shaders/core/", $name)),
            parts: $parts,
            text: OnceLock::new(),
            chosen: OnceLock::new(),
        }
    };
}

/// `GrassInstVS` and `GrassPS` of `XE Mod Grass.fx`, with the looks of Remiros' Groundcover.
pub(crate) static GRASS: CoreFile = core_file!("XE Mod Grass.wgsl", &[]);

/// The built-in of the shadow hook `shadow_filter` (the filter of `XE Mod Shadow.fx`), and the
/// shadow of the cascades that each home of the shadow hooks gets (`cascades`, not a hook), and
/// the values and the library of a home that has its points less the eye (`receiver`).
pub(crate) static SHADOW: CoreFile = core_file!("XE Mod Shadow.wgsl", &["shadow_filter", "cascades", "receiver"]);

/// The shadow map (`XE Shadowmap.fx`): the casters of the land and of the distant statics.
pub(crate) static SHADOWMAP: CoreFile = core_file!("XE Shadowmap.wgsl", &["land", "statics"]);

/// The water (`XE Mod Water.fx` and `XE Water Shaders.fx`): the shading that each surface of
/// water shares, the caustics function, the built-ins of the water hooks, the plane, and a level
/// of the reflection.
pub(crate) static WATER: CoreFile = core_file!(
    "XE Mod Water.wgsl",
    &[
        "common",
        "caustics",
        "water_normal",
        "water_vertex",
        "water_color",
        "underwater_color",
        "plane",
        "library",
        "level"
    ]
);

/// The passes of the dynamic waves (`XE Water Shader Passes.fx`): the ripples.
pub(crate) static WATER_PASSES: CoreFile = core_file!("XE Water Shader Passes.wgsl", &["ripples"]);

/// The surfaces of the water volumes (`XE Mod Water Volume.fx`): the entry points of a surface,
/// the ripples and the light on the bed of the standard look, each built in (`ripple`, `bed`) and
/// with the hook of a sea mod (`ripple_hook`, `bed_hook`), and the draws that mark the dry spaces.
pub(crate) static WATER_VOLUME: CoreFile = core_file!(
    "XE Mod Water Volume.wgsl",
    &["volume", "ripple", "ripple_hook", "bed", "bed_hook", "dry"]
);

/// The standard look of a water volume (`XE Mod Water Standard.fx`).
pub(crate) static WATER_STANDARD: CoreFile = core_file!("XE Mod Water Standard.wgsl", &["standard"]);

/// The caustics of the sea floor (`XE Mod Caustics.fx`).
pub(crate) static CAUSTICS: CoreFile = core_file!("XE Mod Caustics.wgsl", &["caustics"]);

/// The distant statics (`XE Mod Statics.fx`): the values of a set, and the statics in a view.
pub(crate) static STATICS: CoreFile = core_file!("XE Mod Statics.wgsl", &["set", "statics"]);

/// The distant land (`XE Mod Landscape.fx`).
pub(crate) static LANDSCAPE: CoreFile = core_file!("XE Mod Landscape.wgsl", &["landscape"]);

/// The sky (`XE Mod Sky.fx`): the sky dome, and the built-in clouds hook.
pub(crate) static SKY: CoreFile = core_file!("XE Mod Sky.wgsl", &["sky", "clouds_color"]);

/// The light of the game's own draws (`PerPixelPS` of `XE FixedFuncEmu.fx`): the falloff of a
/// light, which the distant lamps share; the built-ins of the lighting hooks; the tone curves, which the tone step at the end of the
/// frame shares; and the draw part of the world shader.
pub(crate) static WORLD: CoreFile = core_file!(
    "XE Mod World.wgsl",
    &[
        "lights",
        "point_light_falloff",
        "material_color",
        "sun_shadow_color",
        "tone",
        "shade"
    ]
);

/// The parts that the other core files share (`XE Common.fx`): the view group, the formula of
/// the scattering, and the fog.
pub(crate) static COMMON: CoreFile = core_file!("XE Common.wgsl", &["view", "texture_shift", "scattering", "fog"]);

/// Every core file.
static FILES: [&CoreFile; 13] = [
    &GRASS,
    &SHADOW,
    &SHADOWMAP,
    &WATER,
    &WATER_PASSES,
    &WATER_VOLUME,
    &WATER_STANDARD,
    &CAUSTICS,
    &STATICS,
    &LANDSCAPE,
    &SKY,
    &WORLD,
    &COMMON,
];

thread_local! {
    /// The edited text of a file under its check ([`with_candidate`]): the name of the file and
    /// the text. Only the thread of the check sees it.
    static CANDIDATE: RefCell<Option<(&'static str, &'static str)>> = const { RefCell::new(None) };
}

impl CoreFile {
    /// The whole text, with LF line ends: the candidate of a check, else the session's file,
    /// else the built-in.
    pub fn text(&self) -> &str {
        #[cfg(test)]
        note_read(self.name, "");
        let candidate = CANDIDATE.with(|candidate| *candidate.borrow());
        if let Some((_, text)) = candidate.filter(|(name, _)| *name == self.name) {
            return text;
        }
        if let Some(text) = self.chosen.get() {
            return text;
        }
        self.built_in()
    }

    /// The built-in text, with LF line ends.
    fn built_in(&self) -> &str {
        self.text.get_or_init(|| lf(self.source))
    }

    /// The text of the part `name`. A name that the file does not give is a fault of the
    /// build, which the tests find; an edited file gives every part of its list
    /// ([`parts_rule`]).
    pub fn part(&self, name: &str) -> &str {
        #[cfg(test)]
        note_read(self.name, name);
        debug_assert!(
            self.parts.contains(&name),
            "{}: the part {name} is not named in its list",
            self.name
        );
        match parts_of(self.text()) {
            Ok(parts) => match parts.into_iter().find(|(part, _)| *part == name) {
                Some((_, text)) => text,
                None => panic!("{}: no part {name}", self.name),
            },
            Err(fault) => panic!("{}: {fault}", self.name),
        }
    }
}

impl CoreFile {
    /// The text of `part` (the whole text for [`None`]) with its fragment entry wrapped by the
    /// store of "mge" ([`stored_entry`], [`STORED_ENTRIES`]). The entry rule of [`choose`] took
    /// only a text whose entry wraps, and the tests check the built-ins.
    pub fn stored(&self, part: Option<&str>) -> String {
        let entry = STORED_ENTRIES
            .iter()
            .find(|entry| entry.file == self.name && entry.part == part)
            .unwrap_or_else(|| panic!("{}: no stored entry of the part {part:?}", self.name));
        let text = match part {
            Some(part) => self.part(part),
            None => self.text(),
        };
        stored_entry(text, entry.entry, entry.form, entry.keeps_above_1)
            .unwrap_or_else(|fault| panic!("{}: {fault}", self.name))
    }
}

/// The return of a fragment entry that the host wraps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EntryForm {
    /// `-> @location(0) vec4f`: the colour of the scene.
    Colour,
    /// `-> <struct>`: a struct whose member `color` is the colour of the scene (the water plane,
    /// which also writes its depth).
    Pixel,
}

/// A fragment entry of a core file that draws into the scene: the host wraps it with the store
/// of "mge" (W766), so that an edited file cannot drop the clamp.
pub(crate) struct StoredEntry {
    pub file: &'static str,
    /// The part that has the entry; [`None`] for a file that is one text.
    pub part: Option<&'static str>,
    pub entry: &'static str,
    pub form: EntryForm,
    /// The entry keeps its values above 1 in a global tone mode (W766 commit 6, the design's 3.2
    /// list): its store is `nirender_wgpu::store_keeping_wgsl`, and its pipeline sets the
    /// constant `mge_xe_keeps_above_1` from the session's mode
    /// (`nirender_wgpu::keeps_above_1_constant`). False: the store of "mge" in every mode.
    pub keeps_above_1: bool,
}

/// The entries of the core files that draw the colour of the scene. The other core files give
/// hooks that a wrapped entry or the world shader's entry calls (the sky, the clouds, the water
/// hooks, the standard look of a water volume, the shadow and the common parts), or data (the
/// shadow map and the dynamic waves), which take no clamp.
pub(crate) const STORED_ENTRIES: [StoredEntry; 6] = [
    StoredEntry {
        file: "XE Mod Grass.wgsl",
        part: None,
        entry: "fs",
        form: EntryForm::Colour,
        keeps_above_1: true,
    },
    StoredEntry {
        file: "XE Mod Water.wgsl",
        part: Some("plane"),
        entry: "fs",
        form: EntryForm::Pixel,
        keeps_above_1: true,
    },
    StoredEntry {
        file: "XE Mod Water Volume.wgsl",
        part: Some("volume"),
        entry: "fs",
        form: EntryForm::Colour,
        keeps_above_1: true,
    },
    StoredEntry {
        file: "XE Mod Caustics.wgsl",
        part: Some("caustics"),
        entry: "fs",
        form: EntryForm::Colour,
        keeps_above_1: false,
    },
    StoredEntry {
        file: "XE Mod Statics.wgsl",
        part: Some("statics"),
        entry: "fs",
        form: EntryForm::Colour,
        keeps_above_1: true,
    },
    StoredEntry {
        file: "XE Mod Landscape.wgsl",
        part: Some("landscape"),
        entry: "fs",
        form: EntryForm::Colour,
        keeps_above_1: true,
    },
];

/// The name of the host's entry that wraps the entry `fs` of a core file ([`stored_entry`]).
pub(crate) const STORED_FS: &str = "mge_xe_stored_fs";

/// `text` with its fragment entry `entry` made a plain function, and a host entry
/// `mge_xe_stored_<entry>` after the text that returns its colour through `mge_xe_store`
/// (`nirender_wgpu::store_wgsl`, which follows it; with `keeps_above_1`,
/// `nirender_wgpu::store_keeping_wgsl`, whose constant the pipeline sets). The header `@fragment fn <entry>(...) -> ...
/// {` may have any white space and line breaks; it must be there once. The plain function keeps
/// the line count of the text, and its parameters lose their attributes.
pub(crate) fn stored_entry(text: &str, entry: &str, form: EntryForm, keeps_above_1: bool) -> Result<String, String> {
    let starts: Vec<usize> = text
        .match_indices("@fragment")
        .map(|(at, _)| at)
        .filter(|&at| {
            let after = text[at + "@fragment".len()..].trim_start();
            after
                .strip_prefix("fn")
                .filter(|rest| rest.starts_with(char::is_whitespace))
                .and_then(|rest| rest.trim_start().strip_prefix(entry))
                .is_some_and(|rest| rest.trim_start().starts_with('('))
        })
        .collect();
    let [start] = starts[..] else {
        return Err(format!(
            "its entry `@fragment fn {entry}(` is there {} times, not once",
            starts.len()
        ));
    };
    let open = start + text[start..].find('(').expect("the header has its parenthesis");
    let close = open + closing_parenthesis(&text[open..]).ok_or("the parameters of the entry do not close")?;
    let brace = close + text[close..].find('{').ok_or("the entry has no body")?;
    let parameters = &text[open + 1..close];
    let result = text[close + 1..brace].trim();
    let result = result.strip_prefix("->").ok_or("the entry returns nothing")?.trim();
    let plain_result = match form {
        EntryForm::Colour => {
            let compact: String = result.chars().filter(|c| !c.is_whitespace()).collect();
            if compact != "@location(0)vec4f" && compact != "@location(0)vec4<f32>" {
                return Err(format!("the entry returns `{result}`, not `@location(0) vec4f`"));
            }
            "vec4f"
        }
        EntryForm::Pixel => {
            if result.is_empty() || !result.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(format!("the entry returns `{result}`, not a struct"));
            }
            result
        }
    };
    let pieces = top_level_pieces(parameters);
    let names: Vec<&str> = pieces
        .iter()
        .map(|piece| parameter_name(piece))
        .collect::<Option<_>>()
        .ok_or("a parameter of the entry has no name")?;
    let plain_parameters: Vec<String> = pieces.iter().map(|piece| without_attributes(piece)).collect();
    let lines = text[start..brace].matches('\n').count();
    let header = format!(
        "fn {entry}({}) -> {plain_result} {{{}",
        plain_parameters.join(", "),
        "\n".repeat(lines)
    );
    let call = format!("{entry}({})", names.join(", "));
    let wrapper = match form {
        EntryForm::Colour => format!(
            "@fragment fn mge_xe_stored_{entry}({parameters}) -> @location(0) vec4f {{\n    return mge_xe_store({call});\n}}\n"
        ),
        EntryForm::Pixel => format!(
            "@fragment fn mge_xe_stored_{entry}({parameters}) -> {result} {{\n    var pixel = {call};\n    pixel.color = mge_xe_store(pixel.color);\n    return pixel;\n}}\n"
        ),
    };
    let store = if keeps_above_1 {
        nirender_wgpu::store_keeping_wgsl()
    } else {
        nirender_wgpu::store_wgsl()
    };
    Ok(format!("{}{header}{}\n{wrapper}{store}", &text[..start], &text[brace + 1..]))
}

/// The place of the parenthesis that closes the one at the start of `text`.
fn closing_parenthesis(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// The pieces of a list of parameters, split at the commas outside parentheses and angle
/// brackets, without the empty ones (a comma at the end).
fn top_level_pieces(list: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let (mut depth, mut from) = (0i32, 0);
    for (at, c) in list.char_indices() {
        match c {
            '(' | '<' => depth += 1,
            ')' | '>' => depth -= 1,
            ',' if depth == 0 => {
                pieces.push(list[from..at].trim());
                from = at + 1;
            }
            _ => {}
        }
    }
    pieces.push(list[from..].trim());
    pieces.into_iter().filter(|piece| !piece.is_empty()).collect()
}

/// The name of a parameter `@attr(...) name: type`: the last word before its colon.
fn parameter_name(piece: &str) -> Option<&str> {
    let (before, _) = piece.split_once(':')?;
    before
        .rsplit(|c: char| c.is_whitespace() || c == ')')
        .find(|word| !word.is_empty())
        .filter(|word| !word.starts_with('@'))
}

/// A parameter without its attributes (`@location(0)`, `@builtin(position)`, `@interpolate(flat)`).
fn without_attributes(piece: &str) -> String {
    let mut rest = piece.trim_start();
    while let Some(attribute) = rest.strip_prefix('@') {
        let name_end = attribute
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(attribute.len());
        let mut after = attribute[name_end..].trim_start();
        if after.starts_with('(') {
            match closing_parenthesis(after) {
                Some(close) => after = &after[close + 1..],
                None => break,
            }
        }
        rest = after.trim_start();
    }
    rest.to_string()
}

/// The entry rule of an edited core file: each entry of [`STORED_ENTRIES`] in the file wraps.
fn entry_rule(file: &CoreFile, text: &str) -> Result<(), String> {
    let parts = parts_of(text)?;
    for entry in STORED_ENTRIES.iter().filter(|entry| entry.file == file.name) {
        let part_text = match entry.part {
            Some(name) => parts
                .iter()
                .find(|(part, _)| *part == name)
                .map(|(_, text)| *text)
                .ok_or_else(|| format!("the part {name} is missing"))?,
            None => text,
        };
        stored_entry(part_text, entry.entry, entry.form, entry.keeps_above_1).map_err(|fault| match entry.part {
            Some(name) => format!("the part {name}: {fault}"),
            None => fault,
        })?;
    }
    Ok(())
}

/// The file of a core file that a place of `Data Files` has: its place for the log, and its
/// bytes or why they cannot be read.
pub(crate) type Found = (String, Result<Vec<u8>, String>);

/// The check of an edited text of a core file in every shader that a core file is part of.
pub(crate) type Check<'a> = &'a dyn Fn(&CoreFile, &'static str) -> Result<(), String>;

/// What the session takes for a core file, and the log line that says why.
#[derive(Debug, PartialEq)]
pub(crate) struct Choice {
    /// The edited text of the package's file; `None` for the built-in, or for a file of this
    /// build with the built-in's text.
    pub edited: Option<&'static str>,
    pub line: String,
}

/// Chooses the text of each core file for the session, before the first pipeline, and prints
/// the line of each. `read` gives the file of a name in `Data Files/shaders/core`, `id` is the
/// build id of this helper, and `check` checks an edited text ([`with_candidate`]). The check of
/// a file has the edited files chosen before it.
pub(crate) fn use_files(read: &dyn Fn(&str) -> Option<Found>, id: &str, check: Check) {
    for file in FILES {
        let choice = choose(file, read(file.name), id, check);
        println!("{}", choice.line);
        if let Some(text) = choice.edited {
            // The first choice stays: the session reads the files once.
            let _ = file.chosen.set(text);
        }
    }
}

/// The choice for `file` from `found`, its file in the package, for the helper of the build id
/// `id`. `check` runs only for a file of this build whose text is not the built-in's.
pub(crate) fn choose(file: &CoreFile, found: Option<Found>, id: &str, check: Check) -> Choice {
    let name = file.name;
    let built_in = |why: String| Choice {
        edited: None,
        line: format!("core file {name} {why}: the built-in is used"),
    };
    let Some((place, bytes)) = found else {
        return built_in("is missing".to_string());
    };
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(error) => return built_in(format!("({place}) cannot be read ({error})")),
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return built_in(format!("({place}) is not UTF-8"));
    };
    let text = lf(&text);
    let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
    let Some(file_id) = first.strip_prefix(BUILD_LINE).map(str::trim) else {
        return built_in(format!("({place}) has no build line"));
    };
    if !same_build(file_id, id) {
        return built_in(format!("({place}) is of build {file_id}, and this helper is {id}"));
    }
    if rest == file.built_in() {
        return Choice {
            edited: None,
            line: format!("core file {name} ({place}): the file, of this build"),
        };
    }
    if let Err(fault) = parts_rule(file, rest) {
        return built_in(format!("({place}) is edited, and {fault}"));
    }
    // A file whose entry the host cannot wrap would drop the store of "mge" (W766).
    if let Err(fault) = entry_rule(file, rest) {
        return built_in(format!("({place}) is edited, and {fault}"));
    }
    // The text must live as long as the session: a candidate that passes becomes its text.
    let rest: &'static str = Box::leak(rest.to_string().into_boxed_str());
    match check(file, rest) {
        Ok(()) => Choice {
            edited: Some(rest),
            line: format!("core file {name} ({place}): the file, of this build, edited: it is used"),
        },
        Err(error) => built_in(format!("({place}) is edited, and a shader fails with it: {error}")),
    }
}

/// Runs `run` with `text` as the text of `file` on this thread: the check of an edited file in
/// the shaders that it is part of. The other threads keep the session's texts.
pub(crate) fn with_candidate<T>(file: &CoreFile, text: &'static str, run: impl FnOnce() -> T) -> T {
    /// Clears the candidate, also when `run` panics.
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            CANDIDATE.with(|candidate| candidate.borrow_mut().take());
        }
    }
    CANDIDATE.with(|candidate| *candidate.borrow_mut() = Some((file.name, text)));
    let _clear = Clear;
    run()
}

/// The two build ids are of one build: equal, without the mark `-dirty` of either.
fn same_build(a: &str, b: &str) -> bool {
    a.strip_suffix("-dirty").unwrap_or(a) == b.strip_suffix("-dirty").unwrap_or(b)
}

/// The rule of the parts of an edited file: the parts of the file's list, each once, and no
/// other part. A file that is one text has no marker line.
fn parts_rule(file: &CoreFile, text: &str) -> Result<(), String> {
    let parts = parts_of(text)?;
    let names: Vec<&str> = parts.iter().map(|(name, _)| *name).collect();
    if let Some(missing) = file.parts.iter().find(|part| !names.contains(part)) {
        return Err(format!("the part {missing} is missing"));
    }
    if let Some(other) = names.iter().find(|name| !file.parts.contains(name)) {
        return Err(format!("the part {other} is not one of the file's"));
    }
    Ok(())
}

/// `text` with LF line ends.
fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// The parts of a text with LF line ends: each name with its text, in the order of the file.
/// Empty for a text with no marker line. A fault: text before the first marker, a marker with
/// no name, or a name given twice.
fn parts_of(text: &str) -> Result<Vec<(&str, &str)>, String> {
    let mut parts: Vec<(&str, &str)> = Vec::new();
    // The name of the open part and the place where its text starts.
    let mut open: Option<(&str, usize)> = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if let Some(name) = line.strip_prefix(MARKER) {
            let name = name.trim();
            if name.is_empty() {
                return Err(format!("a marker with no name at byte {at}"));
            }
            match open {
                Some((previous, start)) => parts.push((previous, &text[start..at])),
                None if at > 0 => return Err("text before the first part".to_string()),
                None => {}
            }
            if parts.iter().any(|(part, _)| *part == name) {
                return Err(format!("the part {name} is given twice"));
            }
            open = Some((name, at + line.len()));
        }
        at += line.len();
    }
    if let Some((name, start)) = open {
        parts.push((name, &text[start..]));
    }
    Ok(parts)
}

#[cfg(test)]
thread_local! {
    /// The files and parts that this thread read while [`reads_during`] runs; "" names a whole
    /// text.
    static READS: RefCell<Option<Vec<(&'static str, String)>>> = const { RefCell::new(None) };
}

#[cfg(test)]
fn note_read(file: &'static str, part: &str) {
    READS.with(|reads| {
        if let Some(reads) = reads.borrow_mut().as_mut() {
            reads.push((file, part.to_string()));
        }
    });
}

/// The files and parts that `run` reads on this thread.
#[cfg(test)]
fn reads_during(run: impl FnOnce()) -> Vec<(&'static str, String)> {
    READS.with(|reads| *reads.borrow_mut() = Some(Vec::new()));
    run();
    READS.with(|reads| reads.borrow_mut().take().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::{
        BUILD_LINE, CAUSTICS, COMMON, Choice, CoreFile, EntryForm, FILES, Found, GRASS, LANDSCAPE, SHADOW, SHADOWMAP, SKY,
        STATICS, STORED_ENTRIES, WATER, WATER_PASSES, WATER_STANDARD, WATER_VOLUME, WORLD, choose, lf, parts_of,
        reads_during, stored_entry, with_candidate,
    };
    use nirender_wgpu::wgpu::naga;
    use std::cell::Cell;

    /// FNV-1a, 64 bits.
    fn fnv(text: &str) -> u64 {
        text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    #[test]
    fn each_file_has_the_parts_of_its_list() {
        for file in FILES {
            let parts = parts_of(file.text()).unwrap_or_else(|fault| panic!("{}: {fault}", file.name));
            let names: Vec<&str> = parts.iter().map(|(name, _)| *name).collect();
            assert_eq!(names, file.parts, "{}", file.name);
            assert!(!file.text().contains('\r'), "{}", file.name);
        }
    }

    /// The band of the cascades in the shader is the band of the fit of shadow.rs, which fits
    /// the spheres (addendum 7): the shader reads it from the home (`shadow_band`).
    #[test]
    fn the_band_of_the_cascades_is_the_band_of_the_fit() {
        let band = "let band = end - shadow_band() * (end - start);";
        assert!(SHADOW.part("cascades").contains(band), "{band}");
    }

    /// The texts at their move from the constants of the Rust code (W609 step 3b): the FNV-1a of
    /// each old constant's text with LF line ends. A change of a shader changes its number here.
    #[test]
    fn the_texts_are_those_of_the_old_constants() {
        // W666: the looks of Remiros' Groundcover left the grass for the grass hooks.
        // The temporal history of the shadow (2026-12-21): the grass reads the history of the
        // frame before (`shadow_history`), the water volumes keep their own shadow, and the part
        // `cascades` has `shadow_of_cascades_temporal` and its two helpers.
        // The lighting hooks: the grass calls `sun_shadow_color`, the water volumes
        // `point_light_falloff` (audit D1, part 2).
        // W878: the grass past the view range of the game has the fog of the distant land.
        // W893: the light of a pixel stops at 1 (`light_within_limit`): the world, the landscape, the
        // statics and the grass.
        assert_eq!(fnv(GRASS.text()), 0xae03_58b1_d191_b41f);
        // W874: the depth map with a comparison sampler, the PCF filter, the normal offset and
        // the depth-only casters; the grass and the water volumes read the map with the filter.
        assert_eq!(fnv(SHADOW.part("cascades")), 0x5bf8_5ac6_4870_f435);
        assert_eq!(fnv(SHADOW.part("shadow_filter")), 0x994a_96b9_cf31_269c);
        // The values and the library of the grass and of the water volumes (audit D4).
        assert_eq!(fnv(SHADOW.part("receiver")), 0x7121_229e_5def_3cfa);
        assert_eq!(fnv(SHADOWMAP.part("land")), 0x59d8_03cc_c950_7e28);
        assert_eq!(fnv(SHADOWMAP.part("statics")), 0x17b7_2b00_7132_8acb);
        // W299: the last level of the reflection is `water.projection.w`, not 5.0.
        // W341 C4: the water, the sky and the fog call the one formula of the scattering.
        assert_eq!(fnv(WATER.part("common")), 0x1e0e_ee15_2ebf_18fb);
        assert_eq!(fnv(WATER.part("caustics")), 0x7c9f_798d_fb1b_82ac);
        assert_eq!(fnv(WATER.part("water_normal")), 0xc7fa_1ed7_c273_59f8);
        assert_eq!(fnv(WATER.part("water_vertex")), 0xa00b_e822_b195_6596);
        assert_eq!(fnv(WATER.part("water_color")), 0x503c_9872_6fa2_1c2a);
        assert_eq!(fnv(WATER.part("underwater_color")), 0xcc0f_7200_b15b_69aa);
        assert_eq!(fnv(WATER.part("plane")), 0x510d_5ef3_e659_fc00);
        assert_eq!(fnv(WATER.part("library")), 0x816c_883e_b713_32f2);
        assert_eq!(fnv(WATER.part("level")), 0xa891_3b38_8e63_f3aa);
        assert_eq!(fnv(WATER_PASSES.part("ripples")), 0xf92d_65d2_3f52_5c72);
        // The ripples and the light on the bed are parts, each also with the hook of a sea mod
        // (audit D3).
        assert_eq!(fnv(WATER_VOLUME.part("volume")), 0x9e9b_6a04_6c7d_c79d);
        assert_eq!(fnv(WATER_VOLUME.part("ripple")), 0xbd2e_270f_efef_2d2d);
        assert_eq!(fnv(WATER_VOLUME.part("ripple_hook")), 0xce06_2ffd_319f_478a);
        assert_eq!(fnv(WATER_VOLUME.part("bed")), 0xc945_e7e9_58aa_9617);
        assert_eq!(fnv(WATER_VOLUME.part("bed_hook")), 0x74fe_dda6_30b7_0935);
        assert_eq!(fnv(WATER_VOLUME.part("dry")), 0x9952_e2ec_0483_7dec);
        assert_eq!(fnv(WATER_STANDARD.part("standard")), 0x383f_896b_efb8_a08b);
        // W788: the caustics hooks, their library and the factor for each channel; the sun of the
        // engine and the colour of the water with its weight in the library. W814: a comment of
        // the sun's colour no longer names the removed multipliers.
        assert_eq!(fnv(CAUSTICS.part("caustics")), 0x9672_cfff_3a82_4187);
        assert_eq!(fnv(STATICS.part("set")), 0xda48_a194_f44d_ea42);
        // W841: the statics and the landscape no longer read the lamp switches (`values.w`).
        assert_eq!(fnv(STATICS.part("statics")), 0x68cc_2dd7_a8e4_9bc5);
        // W811: the 4-texture ground blend behind land.range.y. Step 5b: one read for the squares
        // that share the own texture.
        assert_eq!(fnv(LANDSCAPE.part("landscape")), 0x9e72_5123_fdeb_cd88);
        assert_eq!(fnv(SKY.part("sky")), 0xba41_e35b_24d1_f153);
        assert_eq!(fnv(SKY.part("clouds_color")), 0x39ba_a84c_0d98_ddff);
        // The constants `LIGHT_FUNCTIONS`, `TONE_CURVES` and `DRAW_SHADER` of renderer.rs (audit
        // D1), then with the calls of the lighting hooks, whose built-ins are parts.
        assert_eq!(fnv(WORLD.part("lights")), 0x37f9_f220_6716_075c);
        assert_eq!(fnv(WORLD.part("point_light_falloff")), 0x86b9_b20d_5ada_0ec8);
        assert_eq!(fnv(WORLD.part("material_color")), 0xf9fc_ca4b_1e99_2990);
        assert_eq!(fnv(WORLD.part("sun_shadow_color")), 0xdf43_4f8c_ad6b_1a7b);
        assert_eq!(fnv(WORLD.part("tone")), 0x78ce_e251_3bf6_1651);
        assert_eq!(fnv(WORLD.part("shade")), 0x6ec6_bbc4_2be9_29ff);
        // The z axis of the camera of each view (`camera_z`, audit C7).
        assert_eq!(fnv(COMMON.part("view")), 0xd9a0_6718_36c2_3e36);
        assert_eq!(fnv(COMMON.part("scattering")), 0xa495_cf96_89b8_2ccf);
        assert_eq!(fnv(COMMON.part("fog")), 0x7522_f966_3db1_99ae);
        // The smoothing over time: the texture reads of the world, the landscape, the statics and the
        // grass move by `texture_shift_at`, and the view has the 4 rows for it.
        assert_eq!(fnv(COMMON.part("texture_shift")), 0x4b94_529c_f7bd_99b0);
    }

    #[test]
    fn a_part_is_the_text_between_its_marker_and_the_next() {
        let text = "//! part: a\n\nfn a() {}\n//! part: b\nfn b() {}\n";
        assert_eq!(parts_of(text).unwrap(), [("a", "\nfn a() {}\n"), ("b", "fn b() {}\n")]);
        assert_eq!(parts_of("fn whole() {}\n").unwrap(), []);
        assert_eq!(parts_of(&lf("//! part: a\r\nfn a() {}\r\n")).unwrap(), [("a", "fn a() {}\n")]);
    }

    #[test]
    fn a_faulty_list_of_parts_is_refused() {
        for (text, fault) in [
            ("fn x() {}\n//! part: a\n", "text before the first part"),
            ("//! part: a\n//! part: a\n", "the part a is given twice"),
            ("//! part: a\n//! part: b\n//! part: a\n", "the part a is given twice"),
            ("//! part: a\n//! part:  \n", "a marker with no name at byte 12"),
        ] {
            assert_eq!(parts_of(text), Err(fault.to_string()), "{text:?}");
        }
    }

    /// Every part of every core file is in a shader of the check of an edited file
    /// (`core_file_compositions` of the renderer), and each of those shaders passes with the
    /// built-ins.
    #[test]
    fn each_part_is_in_a_checked_shader() {
        let reads = reads_during(|| {
            for (name, check) in crate::renderer::core_file_compositions() {
                check().unwrap_or_else(|error| panic!("{name}: {error}"));
            }
        });
        for file in FILES {
            let names: Vec<&str> = if file.parts.is_empty() {
                vec![""]
            } else {
                file.parts.to_vec()
            };
            for part in names {
                assert!(
                    reads.iter().any(|(read, name)| *read == file.name && name == part),
                    "{} {part:?} is in no checked shader",
                    file.name
                );
            }
        }
    }

    const ID: &str = "numidium v0.21.0 0123abc";

    /// The file of `file` in the package with the build line of `id` and `text`.
    fn package(id: &str, text: &str) -> Option<Found> {
        Some((
            "Data Files/shaders/core/x.wgsl".to_string(),
            Ok(format!("{BUILD_LINE}{id}\n{text}").into_bytes()),
        ))
    }

    /// The check of the renderer, and how many times it ran.
    fn checked(count: &Cell<u32>) -> impl Fn(&CoreFile, &'static str) -> Result<(), String> + '_ {
        move |file, text| {
            count.set(count.get() + 1);
            with_candidate(file, text, || {
                for (_, check) in crate::renderer::core_file_compositions() {
                    check()?;
                }
                Ok(())
            })
        }
    }

    /// The null: a stamped file of this build with the built-in's text runs no check, and the
    /// log says that the file is used. A CRLF copy and the id with `-dirty` are the same file.
    #[test]
    fn an_unedited_file_of_this_build_costs_no_check() {
        let count = Cell::new(0);
        for (id, text) in [
            (ID, LANDSCAPE.text().to_string()),
            ("numidium v0.21.0 0123abc-dirty", LANDSCAPE.text().replace('\n', "\r\n")),
        ] {
            let choice = choose(&LANDSCAPE, package(id, &text), ID, &checked(&count));
            assert_eq!(choice.edited, None);
            assert!(choice.line.ends_with("the file, of this build"), "{}", choice.line);
        }
        assert_eq!(count.get(), 0);
    }

    #[test]
    fn a_valid_edited_file_is_used() {
        let count = Cell::new(0);
        let text = format!("{}\n// An edit.\nfn an_edit() -> f32 {{ return 1.0; }}\n", LANDSCAPE.text());
        let choice = choose(&LANDSCAPE, package(ID, &text), ID, &checked(&count));
        assert_eq!(choice.edited, Some(text.as_str()));
        assert!(choice.line.ends_with("edited: it is used"), "{}", choice.line);
        assert_eq!(count.get(), 1);
        // The edit is seen only on the thread of the check.
        assert_eq!(
            with_candidate(&LANDSCAPE, choice.edited.unwrap(), || LANDSCAPE.text().len()),
            text.len()
        );
        assert_eq!(LANDSCAPE.text(), LANDSCAPE.built_in());
    }

    #[test]
    fn an_edited_file_with_a_wgsl_fault_gives_the_built_in() {
        let count = Cell::new(0);
        let text = format!("{}\nfn broken( {{\n", LANDSCAPE.text());
        let choice = choose(&LANDSCAPE, package(ID, &text), ID, &checked(&count));
        assert_eq!(choice.edited, None);
        assert!(
            choice.line.contains("is edited, and a shader fails with it: distant land")
                && choice.line.ends_with("the built-in is used"),
            "{}",
            choice.line
        );
        assert_eq!(count.get(), 1);
    }

    /// W766: each entry of the core files that draws the scene wraps with the store of "mge":
    /// the text has the host's entry once, and no `@fragment` of the core file's entry.
    #[test]
    fn each_entry_that_draws_the_scene_wraps_with_the_store() {
        for entry in &STORED_ENTRIES {
            let file = FILES.iter().find(|file| file.name == entry.file).expect("a core file");
            let stored = file.stored(entry.part);
            assert_eq!(stored.matches("@fragment fn mge_xe_stored_fs(").count(), 1, "{}", entry.file);
            assert_eq!(stored.matches("fn mge_xe_store(").count(), 1, "{}", entry.file);
            let plain = format!("fn {}(", entry.entry);
            assert!(stored.contains(&plain), "{}", entry.file);
            let original = match entry.part {
                Some(part) => file.part(part),
                None => file.text(),
            };
            // The plain function keeps the lines of the file in front of the host's entry.
            let before_wrapper = &stored[..stored.find("@fragment fn mge_xe_stored_fs(").unwrap()];
            assert_eq!(
                before_wrapper.matches('\n').count(),
                original.matches('\n').count() + 1,
                "{}",
                entry.file
            );
        }
    }

    /// Parses and validates `source` as naga does, and panics with the error.
    fn assert_valid_wgsl(source: &str) {
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
    }

    #[test]
    fn a_header_with_other_white_space_wraps() {
        let text = "struct Out { @location(0) c: vec4f }\n@fragment\n  fn   fs ( @builtin(position) p: vec4f,\n in : Out, )\n ->  @location( 0 ) vec4f\n{\n    return in.c;\n}\n";
        let stored = stored_entry(text, "fs", EntryForm::Colour, false).unwrap();
        assert!(stored.contains("fn fs(p: vec4f, in : Out) -> vec4f {\n\n\n"), "{stored}");
        assert!(
            stored.contains(
                "@fragment fn mge_xe_stored_fs( @builtin(position) p: vec4f,\n in : Out, ) -> @location(0) vec4f {\n    return mge_xe_store(fs(p, in));\n}\n"
            ),
            "{stored}"
        );
        assert_valid_wgsl(&stored);
        let pixel = "struct Pixel { @location(0) color: vec4f, @builtin(frag_depth) depth: f32 }\n@fragment fn fs(@builtin(position) p: vec4f) -> Pixel { return Pixel(vec4f(2.0), 0.5); }\n";
        let stored = stored_entry(pixel, "fs", EntryForm::Pixel, false).unwrap();
        assert!(stored.contains("pixel.color = mge_xe_store(pixel.color);"), "{stored}");
        assert_valid_wgsl(&stored);
    }

    #[test]
    fn an_entry_that_is_missing_twice_or_of_another_form_does_not_wrap() {
        let colour = "@fragment fn fs(in: Out) -> @location(0) vec4f { return in.c; }\n";
        for (text, form, fault) in [
            (
                "@fragment fn fs_other(in: Out) -> @location(0) vec4f { return in.c; }\n",
                EntryForm::Colour,
                "is there 0 times",
            ),
            (&*format!("{colour}{colour}"), EntryForm::Colour, "is there 2 times"),
            (
                "@fragment fn fs(in: Out) -> @location(1) vec4f { return in.c; }\n",
                EntryForm::Colour,
                "not `@location(0) vec4f`",
            ),
            (colour, EntryForm::Pixel, "not a struct"),
        ] {
            let error = stored_entry(text, "fs", form, false).unwrap_err();
            assert!(error.contains(fault), "{error}");
        }
    }

    /// C2 of verdict 1093: an edited file whose entry the host cannot wrap gives the built-in,
    /// before any check, and the log line names the file and the reason.
    #[test]
    fn an_edited_file_whose_entry_does_not_wrap_gives_the_built_in() {
        let count = Cell::new(0);
        let text = LANDSCAPE.text().replacen("@fragment", "", 1);
        assert_ne!(text, LANDSCAPE.text());
        let choice = choose(&LANDSCAPE, package(ID, &text), ID, &checked(&count));
        assert_eq!(choice.edited, None);
        assert!(
            choice.line.starts_with("core file XE Mod Landscape.wgsl (")
                && choice
                    .line
                    .contains("is edited, and the part landscape: its entry `@fragment fn fs(` is there 0 times")
                && choice.line.ends_with("the built-in is used"),
            "{}",
            choice.line
        );
        assert_eq!(count.get(), 0);
    }

    /// A part that is missing, given twice or not of the list refuses the whole file, before
    /// any check.
    #[test]
    fn a_fault_of_the_parts_refuses_the_whole_file() {
        let count = Cell::new(0);
        let sky = SKY.text();
        let clouds = sky.find("//! part: clouds_color").unwrap();
        for (file, text, fault) in [
            (&SKY, sky[..clouds].to_string(), "the part clouds_color is missing"),
            (&SKY, format!("{sky}//! part: sky\n"), "the part sky is given twice"),
            (
                &SKY,
                format!("{sky}//! part: more\n"),
                "the part more is not one of the file's",
            ),
            (
                &GRASS,
                format!("//! part: grass\n{}", GRASS.text()),
                "the part grass is not one of the file's",
            ),
            (
                &GRASS,
                format!("{}//! part: grass\n", GRASS.text()),
                "text before the first part",
            ),
        ] {
            let choice = choose(file, package(ID, &text), ID, &checked(&count));
            assert_eq!(choice.edited, None);
            assert!(choice.line.contains(fault), "{}", choice.line);
        }
        assert_eq!(count.get(), 0);
    }

    /// A file that is missing, cannot be read, has no build line or is of another build gives the
    /// built-in, and the line says why; a file of another build names both ids.
    #[test]
    fn a_file_of_no_build_or_of_another_build_gives_the_built_in() {
        let count = Cell::new(0);
        let check = checked(&count);
        let text = LANDSCAPE.text();
        let choose = |found| choose(&LANDSCAPE, found, ID, &check);
        let built_in = |line: &str| Choice {
            edited: None,
            line: format!("core file XE Mod Landscape.wgsl {line}: the built-in is used"),
        };
        assert_eq!(choose(None), built_in("is missing"));
        assert_eq!(
            choose(Some(("p".to_string(), Err("denied".to_string())))),
            built_in("(p) cannot be read (denied)")
        );
        assert_eq!(
            choose(Some(("p".to_string(), Ok(text.as_bytes().to_vec())))),
            built_in("(p) has no build line")
        );
        assert_eq!(
            choose(package("numidium v0.20.0 0123abc", text)),
            built_in(
                "(Data Files/shaders/core/x.wgsl) is of build numidium v0.20.0 0123abc, and this helper is numidium v0.21.0 0123abc"
            )
        );
        assert_eq!(choose(package("numidium v0.21.0 4567def", "fn x() {}\n")).edited, None);
        assert_eq!(count.get(), 0);
    }
}
