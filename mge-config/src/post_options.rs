//! The options of a post shader as the setup program and the menu in the game show them: the
//! settings of its WGSL file ([`crate::post_header`]) with the texts and the ranges of the file
//! `<shader>.toml` beside it.
//!
//! The WGSL file has the names and the defaults. The description file is optional, and so is each
//! key of it but `name`:
//!
//! ```toml
//! [[parameter]]
//! name = "intensity"
//! label = "Strength"
//! about = "How strong the glow is."
//! least = 0.0
//! most = 1.0
//! step = 0.01
//! ```
//!
//! `switch = true`, in place of a range, is for a setting that is 0 or 1. The menu in the game reads
//! the same file (`shaderparams.lua`).

use std::path::Path;

use crate::post_header::Header;

/// One option of a shader.
#[derive(Clone, Debug, PartialEq)]
pub struct PostOption {
    /// The name of the setting in the WGSL file and in the values file.
    pub name: String,
    /// The text for the player; the name without one.
    pub label: String,
    /// What the option does; empty without a text.
    pub about: String,
    /// The value of the line `variables`.
    pub default: f32,
    /// The least and the most value; `None` for no range.
    pub range: Option<(f32, f32)>,
    /// The step of one click; `None` for no own step.
    pub step: Option<f32>,
    /// The option is 0 or 1.
    pub switch: bool,
}

/// The options of the shader `shader` in `folder`, whose header is `header`: those that the
/// description file names in its order, then the others in the order of the line `settings`. A
/// description file that is missing or not TOML gives the names and the defaults alone. An entry
/// that is no setting of the shader is skipped: another mod can replace the WGSL file only.
pub fn read_options(folder: &Path, shader: &str, header: &Header) -> Vec<PostOption> {
    if header.settings.is_empty() {
        return Vec::new();
    }
    let text = std::fs::read(folder.join(format!("{shader}.toml"))).unwrap_or_default();
    options(header, &String::from_utf8_lossy(&text))
}

/// [`read_options`] with the text of the description file.
pub fn options(header: &Header, text: &str) -> Vec<PostOption> {
    let document = text.parse::<toml_edit::DocumentMut>().unwrap_or_default();
    let mut options: Vec<PostOption> = Vec::new();
    for entry in document
        .get("parameter")
        .and_then(toml_edit::Item::as_array_of_tables)
        .into_iter()
        .flatten()
    {
        let word = |key: &str| entry.get(key).and_then(toml_edit::Item::as_str);
        let number = |key: &str| {
            let item = entry.get(key)?;
            let value = item.as_float().or_else(|| item.as_integer().map(|value| value as f64))? as f32;
            value.is_finite().then_some(value)
        };
        let Some(name) = word("name").filter(|name| header.settings.iter().any(|setting| setting == name)) else {
            continue;
        };
        if options.iter().any(|option| option.name == name) {
            continue;
        }
        let mut option = plain(header, name);
        if let Some(label) = word("label").filter(|label| !label.is_empty()) {
            option.label = label.to_owned();
        }
        option.about = word("about").unwrap_or_default().to_owned();
        option.range = number("least").zip(number("most")).filter(|(least, most)| least < most);
        option.step = number("step").filter(|step| *step > 0.0);
        option.switch = entry.get("switch").and_then(toml_edit::Item::as_bool).unwrap_or(false);
        options.push(option);
    }
    for name in &header.settings {
        if !options.iter().any(|option| option.name == *name) {
            options.push(plain(header, name));
        }
    }
    options
}

/// The option of the setting `name` without a description.
fn plain(header: &Header, name: &str) -> PostOption {
    let default = header.variable(name).and_then(|variable| variable.default.first().copied());
    PostOption {
        name: name.to_owned(),
        label: name.to_owned(),
        about: String::new(),
        default: default.unwrap_or(0.0),
        range: None,
        step: None,
        switch: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post_header;

    fn header() -> Header {
        post_header::parse(
            "//! interface: mge-xe-wgsl 1\n//! passes: a\n\
             //! variables: x f32 = 0.5, y f32, z f32 = 1, driven f32 = 3\n//! settings: x, y, z\n",
        )
        .unwrap()
    }

    #[test]
    fn the_file_gives_the_texts_and_the_order_and_the_header_the_defaults() {
        let text = "[[parameter]]\nname = \"z\"\nlabel = \"Zed\"\nswitch = true\n\
                    [[parameter]]\nname = \"driven\"\nlabel = \"No setting\"\n\
                    [[parameter]]\nname = \"x\"\nabout = \"What x does.\"\nleast = 0\nmost = 2.5\nstep = 0.1\n";
        let options = options(&header(), text);
        let names: Vec<_> = options.iter().map(|option| option.name.as_str()).collect();
        assert_eq!(names, ["z", "x", "y"], "the described ones first; `driven` is no setting");

        assert!(options[0].switch && options[0].label == "Zed" && options[0].default == 1.0);
        let x = &options[1];
        assert_eq!((x.label.as_str(), x.about.as_str()), ("x", "What x does."));
        assert_eq!((x.default, x.range, x.step), (0.5, Some((0.0, 2.5)), Some(0.1)));
        assert_eq!(options[2], plain(&header(), "y"));
    }

    #[test]
    fn a_broken_file_and_a_range_the_wrong_way_give_plain_options() {
        for text in ["", "[[parameter]\n", "parameter = 3\n"] {
            let options = options(&header(), text);
            assert_eq!(options.len(), 3, "{text}");
            assert!(
                options
                    .iter()
                    .all(|option| option.label == option.name && option.range.is_none())
            );
        }
        let options = options(&header(), "[[parameter]]\nname = \"x\"\nleast = 2\nmost = 1\nstep = 0\n");
        assert_eq!((options[0].range, options[0].step), (None, None));
    }

    /// Each shader of the package and each port that has settings describes all of them, and each
    /// default is in its range.
    #[test]
    fn the_shaders_of_this_repository_describe_all_their_settings() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut folders = vec![root.join("assets/Data Files/shaders/XEshaders")];
        for port in std::fs::read_dir(root.join("ports")).unwrap() {
            folders.push(port.unwrap().path().join("shaders/XEshaders"));
        }
        let mut with_options = 0;
        for folder in folders.iter().filter(|folder| folder.is_dir()) {
            for file in std::fs::read_dir(folder).unwrap() {
                let path = file.unwrap().path();
                if path.extension().is_none_or(|extension| extension != "wgsl") {
                    continue;
                }
                let name = path.file_stem().unwrap().to_str().unwrap();
                let header = post_header::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
                let options = read_options(folder, name, &header);
                with_options += usize::from(!options.is_empty());
                for option in &options {
                    let at = format!("{name}: {}", option.name);
                    assert!(option.label != option.name && !option.about.is_empty(), "{at} has no text");
                    if option.switch {
                        assert!(option.default == 0.0 || option.default == 1.0, "{at}");
                    } else {
                        let (least, most) = option.range.unwrap_or_else(|| panic!("{at} has no range"));
                        assert!(
                            (least..=most).contains(&option.default),
                            "{at}: the default is out of the range"
                        );
                        assert!(option.step.is_some_and(|step| step <= (most - least) / 5.0), "{at}: the step");
                    }
                }
                let described = std::fs::read_to_string(folder.join(format!("{name}.toml"))).unwrap_or_default();
                assert_eq!(
                    described.matches("[[parameter]]").count(),
                    options.len(),
                    "{name}.toml names others"
                );
            }
        }
        assert!(with_options >= 10, "{with_options}");
    }
}
