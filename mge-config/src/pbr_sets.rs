//! The files that describe the PBR texture sets (`Data Files\shaders\pbr-sets\<name>.toml`): what
//! the channels of a set's spec maps mean, how its maps are named, and which textures it has.
//!
//! Mod Organizer puts the textures of all mods into one folder, so a texture does not tell its
//! set: each set lists its textures by name. A texture of no set has the layout of
//! [`Set::default`]. d3d8.dll reads the files, and the plugin asks it for each texture
//! (`MGE_PbrSet`).

use std::collections::HashMap;
use std::ffi::c_char;
use std::path::Path;

use serde::Deserialize;

/// The folder of the files, from the folder of the game.
pub const FOLDER: &str = "Data Files\\shaders\\pbr-sets";

/// The green of the spec maps is the smoothness, not the roughness. The bit of
/// [`Answer::flags`]; the plugin sends it with the maps (`stream_records.rs` of nirender).
pub const GREEN_SMOOTHNESS: u32 = 8;
/// The blue of the spec maps is not the ambient occlusion. As [`GREEN_SMOOTHNESS`].
pub const BLUE_UNUSED: u32 = 16;

/// The most ends of the names of normal maps, and the most bytes of an end with its zero.
pub const NORMAL_ENDS: usize = 2;
pub const END_BYTES: usize = 16;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Green {
    #[default]
    Roughness,
    Smoothness,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Blue {
    #[default]
    Occlusion,
    Unused,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: Option<String>,
    #[serde(default)]
    green: Green,
    #[serde(default)]
    blue: Blue,
    normal: Option<Vec<String>>,
    spec: Option<String>,
    textures: Vec<String>,
}

/// The layout of the maps of a set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Set {
    pub name: String,
    /// [`GREEN_SMOOTHNESS`] and [`BLUE_UNUSED`].
    pub flags: u32,
    /// The ends of the names of the normal maps, without the extension, in the order of the search.
    pub normal: Vec<String>,
    /// The end of the names of the spec maps.
    pub spec: String,
}

impl Default for Set {
    fn default() -> Self {
        Set {
            name: String::new(),
            flags: 0,
            normal: vec!["_nh".into(), "_n".into()],
            spec: "_spec".into(),
        }
    }
}

/// The sets of a folder, in the order of the names of their files.
#[derive(Debug, Default)]
pub struct Sets {
    sets: Vec<Set>,
    /// The set of each texture that a file names.
    names: HashMap<String, usize>,
    /// The starts of names (`rock_*`) with their sets.
    starts: Vec<(String, usize)>,
}

/// The name of a texture as the sets compare it: small letters, `\`, without the `textures` folder
/// and what stands before it, and without the extension of a picture.
fn key(name: &str) -> String {
    let mut key = name.trim().to_lowercase().replace('/', "\\");
    if let Some(at) = key
        .find("textures\\")
        .filter(|&at| at == 0 || key.as_bytes()[at - 1] == b'\\')
    {
        key.drain(..at + "textures\\".len());
    }
    for extension in [".dds", ".tga", ".bmp"] {
        if key.ends_with(extension) {
            key.truncate(key.len() - extension.len());
            break;
        }
    }
    key
}

/// An end of a map's name, checked.
fn end(text: &str) -> Result<String, String> {
    let fits = !text.is_empty() && text.len() < END_BYTES && text.is_ascii() && !text.contains(['\\', '/', '.', '\0']);
    if fits {
        Ok(text.to_lowercase())
    } else {
        Err(format!(
            "the end `{text}` of a name is not 1 to {} plain letters without a dot or a folder",
            END_BYTES - 1
        ))
    }
}

/// The set that a file describes, with the names of its textures.
fn parse(text: &str, file: &str) -> Result<(Set, Vec<String>), String> {
    let file_name = file;
    let file: File = toml_edit::de::from_str(text).map_err(|error| error.to_string().trim().replace('\n', " "))?;
    let standard = Set::default();
    let normal = match file.normal {
        None => standard.normal,
        Some(ends) if ends.len() > NORMAL_ENDS => return Err(format!("`normal` has more than {NORMAL_ENDS} ends")),
        Some(ends) => ends.iter().map(|text| end(text)).collect::<Result<_, _>>()?,
    };
    let spec = file.spec.map_or(Ok(standard.spec), |text| end(&text))?;
    if file.textures.is_empty() {
        return Err("`textures` names no texture".into());
    }
    if let Some(name) = file.textures.iter().find(|name| name.trim_end_matches('*').contains('*')) {
        return Err(format!("`{name}`: a * can stand at the end of a name only"));
    }
    let mut flags = 0;
    if file.green == Green::Smoothness {
        flags |= GREEN_SMOOTHNESS;
    }
    if file.blue == Blue::Unused {
        flags |= BLUE_UNUSED;
    }
    let name = file.name.unwrap_or_else(|| file_name.to_string());
    Ok((
        Set {
            name,
            flags,
            normal,
            spec,
        },
        file.textures,
    ))
}

impl Sets {
    /// Reads the files of `folder`. A file that does not read is left out alone. The lines are for
    /// the log: each set, each file left out, and the textures that two sets name.
    pub fn read(folder: &Path) -> (Sets, Vec<String>) {
        let mut files: Vec<_> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("toml"))
            })
            .collect();
        files.sort_by_key(|path| path.to_string_lossy().to_lowercase());
        let mut sets = Sets::default();
        let mut lines = Vec::new();
        for path in files {
            let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let read = std::fs::read_to_string(&path)
                .map_err(|error| error.to_string())
                .and_then(|text| parse(text.trim_start_matches('\u{feff}'), &file));
            match read {
                Ok((set, textures)) => lines.extend(sets.add(set, &textures, &file)),
                Err(reason) => lines.push(format!("pbr sets: {file} is left out: {reason}")),
            }
        }
        (sets, lines)
    }

    /// Adds a set after the others. A name that an earlier set has stays with that set.
    fn add(&mut self, set: Set, textures: &[String], file: &str) -> Vec<String> {
        let number = self.sets.len();
        let mut lines = vec![format!(
            "pbr sets: {file}: {}, {} names, green {}, blue {}",
            set.name,
            textures.len(),
            if set.flags & GREEN_SMOOTHNESS != 0 {
                "smoothness"
            } else {
                "roughness"
            },
            if set.flags & BLUE_UNUSED != 0 { "unused" } else { "occlusion" },
        )];
        self.sets.push(set);
        let mut taken = HashMap::<usize, (usize, &str)>::new();
        for texture in textures {
            let name = key(texture.trim_end_matches('*'));
            if texture.ends_with('*') {
                self.starts.push((name, number));
                continue;
            }
            let first = *self.names.entry(name).or_insert(number);
            if first != number {
                taken.entry(first).or_insert((0, texture)).0 += 1;
            }
        }
        for (first, (count, example)) in taken {
            lines.push(format!(
                "pbr sets: {file} names {count} textures that {} has already (as {example}): they stay with {}",
                self.sets[first].name, self.sets[first].name
            ));
        }
        lines
    }

    /// The set of the texture `name`: the first one, by the names of the files, that names it.
    pub fn of(&self, name: &str) -> Option<&Set> {
        let name = key(name);
        let starts = self.starts.iter().filter(|(start, _)| name.starts_with(start.as_str()));
        let number = starts
            .map(|(_, number)| *number)
            .chain(self.names.get(&name).copied())
            .min()?;
        Some(&self.sets[number])
    }
}

/// The answer to the plugin (`MGE_PbrSet`). nirender's `pbr_maps.rs` has the same struct.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Answer {
    pub flags: u32,
    /// The ends of the names, each closed by a zero; an empty one is none.
    pub normal: [[u8; END_BYTES]; NORMAL_ENDS],
    pub spec: [u8; END_BYTES],
}

impl From<&Set> for Answer {
    fn from(set: &Set) -> Self {
        let bytes = |text: &str| {
            let mut bytes = [0; END_BYTES];
            bytes[..text.len()].copy_from_slice(text.as_bytes());
            bytes
        };
        let mut normal = [[0; END_BYTES]; NORMAL_ENDS];
        for (at, text) in normal.iter_mut().zip(&set.normal) {
            *at = bytes(text);
        }
        Answer {
            flags: set.flags,
            normal,
            spec: bytes(&set.spec),
        }
    }
}

/// Writes the layout of the texture `name` to `out` and gives 1, or gives 0 and writes nothing
/// when no set names it or `size` is not the size of an [`Answer`].
///
/// # Safety
/// `name` is null or a C string; `out` is null or writable for `size` bytes.
pub unsafe fn answer(sets: &Sets, name: *const c_char, out: *mut Answer, size: u32) -> u32 {
    if name.is_null() || out.is_null() || size as usize != size_of::<Answer>() {
        return 0;
    }
    // SAFETY: checked above.
    let name = unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy();
    let Some(set) = sets.of(&name) else {
        return 0;
    };
    // SAFETY: checked above.
    unsafe { out.write(set.into()) };
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(tag: &str, files: &[(&str, &str)]) -> (Sets, Vec<String>) {
        let root = std::env::temp_dir().join(format!("mge-pbr-sets-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for (name, text) in files {
            std::fs::write(root.join(name), text).unwrap();
        }
        let read = Sets::read(&root);
        std::fs::remove_dir_all(root).unwrap();
        read
    }

    #[test]
    fn a_set_gives_its_layout_to_the_textures_that_it_names() {
        let text = "name = \"MET\"\ngreen = \"smoothness\"\nblue = \"unused\"\nnormal = [\"_N\"]\n\
                    textures = [\"Tx_Tent_02\", \"atl/atlas_velothi_*\", \"tx_a_netch_w_gauntlet.\"]\n";
        let (sets, lines) = read("one", &[("met.toml", text)]);
        assert_eq!(lines.len(), 1, "{lines:?}");
        for name in [
            "textures\\tx_tent_02.dds",
            "Data Files\\Textures\\TX_TENT_02.tga",
            "tx_tent_02.dds",
            "textures\\ATL\\atlas_velothi_01.dds",
            "textures\\TX_A_Netch_W_gauntlet..dds",
        ] {
            let set = sets.of(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!((set.name.as_str(), set.flags), ("MET", GREEN_SMOOTHNESS | BLUE_UNUSED));
            assert_eq!((set.normal.as_slice(), set.spec.as_str()), (&["_n".to_string()][..], "_spec"));
        }
        for name in [
            "textures\\tx_tent_021.dds",
            "textures\\atlas_velothi_01.dds",
            "textures\\x\\tx_tent_02.dds",
        ] {
            assert!(sets.of(name).is_none(), "{name}");
        }
    }

    #[test]
    fn a_file_with_a_fault_is_left_out_alone_with_its_reason() {
        let good = "textures = [\"rock\"]";
        let files = [
            ("a.toml", "textures = [\"x\"]\ngreen = \"red\""),
            ("b.toml", "textures = []"),
            ("c.toml", "textures = [\"a*b\"]"),
            ("d.toml", "textures = [\"x\"]\nspec = \"..\\\\x\""),
            ("e.toml", "textures = [\"x\"]\nnormals = [\"_n\"]"),
            ("f.toml", "textures = [\"x\"]\nnormal = [\"_a\", \"_b\", \"_c\"]"),
            ("g.toml", good),
            ("notes.txt", "no set"),
        ];
        let (sets, lines) = read("faults", &files);
        assert_eq!(
            lines.iter().filter(|line| line.contains("is left out: ")).count(),
            6,
            "{lines:#?}"
        );
        assert!(sets.of("x").is_none());
        let set = sets.of("rock").unwrap();
        assert_eq!(
            (set.name.as_str(), set.flags, &set.normal),
            ("g.toml", 0, &Set::default().normal)
        );
    }

    #[test]
    fn the_first_file_keeps_a_texture_that_two_sets_name() {
        let files = [
            ("b.toml", "name = \"B\"\ntextures = [\"rock\", \"wood\", \"iron\"]"),
            ("A.toml", "name = \"A\"\ntextures = [\"rock\", \"wo*\"]"),
        ];
        let (sets, lines) = read("two", &files);
        for (texture, name) in [("rock", "A"), ("wood", "A"), ("iron", "B")] {
            assert_eq!(sets.of(texture).unwrap().name, name);
        }
        assert!(
            lines.iter().any(|line| line.contains("names 1 textures that A has already")),
            "{lines:?}"
        );
        assert!(Sets::read(Path::new("no such folder")).1.is_empty());
    }

    #[test]
    fn the_plugin_gets_the_layout_and_the_default_stays_with_it() {
        let (sets, _) = read(
            "answer",
            &[("a.toml", "normal = [\"_n\"]\ngreen = \"smoothness\"\ntextures = [\"rock\"]")],
        );
        let mut out = Answer::from(&Set::default());
        let size = size_of::<Answer>() as u32;
        assert_eq!(size, 52);
        unsafe {
            assert_eq!(answer(&sets, c"textures\\wood.dds".as_ptr(), &mut out, size), 0);
            assert_eq!(answer(&sets, c"textures\\rock.dds".as_ptr(), &mut out, size - 4), 0);
            assert_eq!(out, Answer::from(&Set::default()));
            assert_eq!(answer(&sets, c"textures\\rock.dds".as_ptr(), &mut out, size), 1);
        }
        assert_eq!(out.flags, GREEN_SMOOTHNESS);
        assert_eq!(
            (&out.normal[0][..3], out.normal[1][0], &out.spec[..6]),
            (&b"_n\0"[..], 0, &b"_spec\0"[..])
        );
    }
}
