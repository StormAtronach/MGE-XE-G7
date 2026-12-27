//! The `//! key: value` lines at the start of a shader file of a mod: the one reader of them.
//! Three kinds of file have such lines, each with its own interface and keys ([`Form`]):
//!
//! - a post shader (`shaders/XEshaders/<name>.wgsl`, [`post_header`](crate::post_header));
//! - a core mod (`shaders/core-mods/XE Mod <name>.wgsl`, the helper's `core_mods.rs`);
//! - a water shader (`shaders/water/<name>.wgsl`, the helper's `water/volume.rs`).

/// How the lines of a file stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// The lines are the first of the file, one after the other, with no space before `//!`. The
    /// first other line ends them, and what comes after it is not read. The interface line can be
    /// any of them (post shaders, water shaders).
    Block,
    /// Blank lines and spaces can stand between and before the lines. The interface line is the
    /// first, and a `//!` line after the code is an error, so that no value is lost without a
    /// word (core mods).
    Spaced,
}

/// What the lines of one kind of file can have.
#[derive(Clone, Copy, Debug)]
pub struct Form {
    /// The values of the `interface` line that the renderer reads, the newest first.
    pub interfaces: &'static [&'static str],
    /// The other keys.
    pub keys: &'static [&'static str],
    pub layout: Layout,
}

/// The lines of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lines<'a> {
    /// The interface of the file, one of [`Form::interfaces`].
    pub interface: &'a str,
    /// The other keys with their values, trimmed, in the order of the file. A key can be there
    /// more than once.
    pub keys: Vec<(&'a str, &'a str)>,
}

impl<'a> Lines<'a> {
    /// The first value of `key`.
    pub fn first(&self, key: &str) -> Option<&'a str> {
        self.keys.iter().find(|(name, _)| *name == key).map(|(_, value)| *value)
    }
}

/// The text of a shader file of a mod without the byte order mark that some editors write at its
/// start. The WGSL compiler does not accept the mark.
pub fn without_mark(text: &str) -> &str {
    text.trim_start_matches('\u{feff}')
}

/// Reads the `//!` lines at the start of `text`, after a byte order mark if it has one. An error
/// names the first line that the form does not accept.
pub fn read<'a>(text: &'a str, form: &Form) -> Result<Lines<'a>, String> {
    let text = without_mark(text);
    let lines = match form.layout {
        Layout::Block => text.lines().take_while(|line| line.starts_with("//!")).collect(),
        Layout::Spaced => spaced(text)?,
    };
    let mut interface = None;
    let mut keys = Vec::new();
    for (number, line) in lines.into_iter().enumerate() {
        let Some((key, value)) = line[3..].split_once(':') else {
            return Err(format!("the line `{line}` has no `key: value`"));
        };
        let (key, value) = (key.trim(), value.trim());
        // The interface of a spaced file is its first line only: a second one is a key that it
        // does not have.
        if key == "interface" && (number == 0 || form.layout == Layout::Block) {
            interface = Some(value);
        } else if form.keys.contains(&key) {
            keys.push((key, value));
        } else {
            return Err(format!("the key `{key}` is not known in this file"));
        }
        if number == 0 && form.layout == Layout::Spaced && interface.is_none() {
            break;
        }
    }
    let Some(interface) = interface else {
        return Err(format!("no line `//! interface: {}` at its start", form.interfaces[0]));
    };
    if !form.interfaces.contains(&interface) {
        return Err(format!("the interface `{interface}` is not {}", form.interfaces.join(" or ")));
    }
    Ok(Lines { interface, keys })
}

/// The lines of [`Layout::Spaced`], trimmed.
fn spaced(text: &str) -> Result<Vec<&str>, String> {
    let mut rest = text.lines().map(str::trim).filter(|line| !line.is_empty()).peekable();
    let mut lines = Vec::new();
    while let Some(line) = rest.next_if(|line| line.starts_with("//!")) {
        lines.push(line);
    }
    match rest.find(|line| line.starts_with("//!")) {
        Some(late) => Err(format!("the line `{late}` comes after the code: the `//!` lines come first")),
        None => Ok(lines),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLOCK: Form = Form {
        interfaces: &["test 1"],
        keys: &["a", "b"],
        layout: Layout::Block,
    };
    const SPACED: Form = Form {
        interfaces: &["test 2", "test 1"],
        keys: &["a"],
        layout: Layout::Spaced,
    };

    #[test]
    fn a_block_ends_at_the_first_other_line() {
        let lines = read("//! a: 1, 2\r\n//!interface:test 1\n//! a: x:y\n\n//! c: 3\n", &BLOCK).unwrap();
        assert_eq!(lines.interface, "test 1");
        assert_eq!(lines.keys, [("a", "1, 2"), ("a", "x:y")]);
        assert_eq!((lines.first("a"), lines.first("b")), (Some("1, 2"), None));
        // A blank line or a space before the block ends it before its first line.
        for text in ["\n//! interface: test 1\n", " //! interface: test 1\n", "", "//! a: 1\n"] {
            assert_eq!(
                read(text, &BLOCK).unwrap_err(),
                "no line `//! interface: test 1` at its start",
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_byte_order_mark_does_not_hide_the_lines() {
        assert_eq!(read("\u{feff}//! interface: test 1\n", &BLOCK).unwrap().interface, "test 1");
        assert_eq!(read("\u{feff}//! interface: test 1\n", &SPACED).unwrap().interface, "test 1");
        assert_eq!(without_mark("\u{feff}fn f() {}"), "fn f() {}");
    }

    #[test]
    fn a_spaced_file_starts_with_its_interface() {
        let lines = read("\n  //! interface: test 1\n\n\t//! a: 1\nfn f() {}\n", &SPACED).unwrap();
        assert_eq!((lines.interface, lines.first("a")), ("test 1", Some("1")));
        for (text, problem) in [
            (
                "//! a: 1\n//! interface: test 2\n",
                "no line `//! interface: test 2` at its start",
            ),
            ("fn f() {}\n", "no line `//! interface: test 2` at its start"),
            ("//! interface: test 3\n", "the interface `test 3` is not test 2 or test 1"),
            (
                "//! interface: test 2\n//! interface: test 2\n",
                "the key `interface` is not known in this file",
            ),
            (
                "//! interface: test 2\nfn f() {}\n//! a: 1\n",
                "the line `//! a: 1` comes after the code: the `//!` lines come first",
            ),
        ] {
            assert_eq!(read(text, &SPACED).unwrap_err(), problem, "{text:?}");
        }
    }

    #[test]
    fn a_wrong_line_is_named() {
        for form in [&BLOCK, &SPACED] {
            let start = "//! interface: test 1\n";
            assert_eq!(
                read(&format!("{start}//! words\n"), form).unwrap_err(),
                "the line `//! words` has no `key: value`"
            );
            assert_eq!(
                read(&format!("{start}//! c: 1\n"), form).unwrap_err(),
                "the key `c` is not known in this file"
            );
        }
    }
}
