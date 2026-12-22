//! What a shader of the chain is for the game: the result of its load in the status file, and the
//! state that a mod gave it.

/// The name of the file with the result of each shader, in the folder of the game.
pub const STATUS_FILE: &str = "mgeXE-shaders.txt";

/// The result of the last load of each post shader: it compiles, or the error. The game
/// side has no other way to know (the stream goes from the game to this program only), so
/// the results go into a file in the folder of the game. The options of MGE XE read it
/// after a reload of a shader, and show the error.
///
/// The file: a line `sequence N`, which changes with each write; then for each shader a
/// line `shader <name>`, a line `loads N` (the number of its loads: a reload is complete
/// when it changes), a line `ok` or `error`, and the lines of the error with `| ` before
/// each.
#[derive(Default)]
pub struct ShaderStatus {
    pub(super) list: Vec<(String, Option<String>, u32)>,
    pub(super) sequence: u32,
    pub(super) written: u32,
}

impl ShaderStatus {
    /// The result of a load: [`None`] for a shader that compiles.
    pub fn note(&mut self, name: &str, error: Option<String>) {
        let loads = self
            .list
            .iter()
            .find(|(known, _, _)| known == name)
            .map_or(0, |(_, _, loads)| *loads)
            + 1;
        self.list.retain(|(known, _, _)| known != name);
        self.list.push((name.to_string(), error, loads));
        self.sequence += 1;
    }

    pub fn text(&self) -> String {
        let mut text = format!("sequence {}\n", self.sequence);
        for (name, error, loads) in &self.list {
            text.push_str(&format!(
                "shader {name}\nloads {loads}\n{}\n",
                if error.is_some() { "error" } else { "ok" }
            ));
            for line in error.iter().flat_map(|error| error.lines()) {
                text.push_str(&format!("| {line}\n"));
            }
        }
        text
    }

    /// Writes the file when a result came since the last write.
    pub fn write(&mut self, root: &std::path::Path) {
        if self.written == self.sequence {
            return;
        }
        self.written = self.sequence;
        if let Err(problem) = std::fs::write(root.join(STATUS_FILE), self.text()) {
            println!("post: the file {STATUS_FILE} was not written: {problem}");
        }
    }
}

/// The part of an error of wgpu that the compiler wrote: wgpu puts lines of its own before
/// it ("Validation Error", "Caused by", the call). The whole text without such a line.
pub(super) fn compiler_part(error: &str) -> &str {
    error.find("Shader '").map_or(error, |at| &error[at..])
}

/// An error message of the WGSL compiler with the line numbers of the file of the shader.
/// The compiler counts the common part and the functions of the variables first: `offset`
/// lines. The numbers are after `wgsl:` and at the start of the lines that show the code.
pub(super) fn own_lines(message: &str, offset: usize) -> String {
    let own = |number: &str| {
        number
            .parse::<usize>()
            .ok()
            .filter(|n| *n > offset)
            .map(|n| (n - offset).to_string())
    };
    let digits = |text: &str| text.chars().take_while(|c| c.is_ascii_digit()).count();
    message
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            let count = digits(trimmed);
            if count > 0 && trimmed[count..].starts_with(" \u{2502}") {
                if let Some(number) = own(&trimmed[..count]) {
                    return format!("{number}{}", &trimmed[count..]);
                }
            }
            if let Some(at) = line.find("wgsl:") {
                let rest = &line[at + 5..];
                let count = digits(rest);
                if let Some(number) = own(&rest[..count]) {
                    return format!("{}wgsl:{number}{}", &line[..at], &rest[count..]);
                }
            }
            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The state of a shader that a mod loaded: the record 2 of the data of MGE XE
/// (`PostShaders::sendShaderStates`).
pub struct ShaderState {
    pub name: String,
    pub enabled: bool,
    /// The priority, when a mod set one.
    pub priority: Option<i64>,
    /// The number of times that a mod reloaded the shader (`shader:reload()` of MWSE).
    pub reloads: u32,
    /// The variables that the mod set: the name, the type letter of the API of MGE XE
    /// (`V` is an array of vectors with 4 floats each), the values.
    pub values: Vec<(String, u8, Vec<f32>)>,
}

impl ShaderState {
    /// Reads the record: the head (version, flags with the number of reloads from the bit
    /// 8, priority, number of variables, name),
    /// then for each variable its name, its type, the number of its values, the values.
    pub fn read(bytes: &[u8]) -> Option<ShaderState> {
        let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let name = |at: usize| {
            bytes
                .get(at..at + 64)
                .map(|b| String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(64)]).into_owned())
        };
        const VERSION: u32 = super::super::version_of(super::super::SHADER_STATE_ID);
        if word(0)? != VERSION {
            return None;
        }
        let flags = word(4)?;
        let mut state = ShaderState {
            name: name(16)?,
            enabled: flags & 1 != 0,
            priority: (flags & 2 != 0).then_some(word(8)? as i32 as i64),
            reloads: flags >> 8,
            values: Vec::new(),
        };
        let mut at = 80;
        for _ in 0..word(12)? {
            let (variable, kind, count) = (name(at)?, word(at + 64)?, word(at + 68)? as usize);
            let floats = bytes.get(at + 72..at + 72 + count * 4)?;
            state.values.push((
                variable,
                kind as u8,
                floats.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect(),
            ));
            at += 72 + count * 4;
        }
        Some(state)
    }

    /// True when `other` differs from this state only in the values of its variables: the
    /// same shader, switch, priority and reloads, and the same variables with the same types
    /// and numbers of values. Such a change goes into the values that the shader reads, with
    /// no new GPU object.
    pub fn same_but_values(&self, other: &ShaderState) -> bool {
        let layout = |state: &ShaderState| {
            state
                .values
                .iter()
                .map(|(name, kind, floats)| (name.clone(), *kind, floats.len()))
                .collect::<Vec<_>>()
        };
        self.name == other.name
            && self.enabled == other.enabled
            && self.priority == other.priority
            && self.reloads == other.reloads
            && layout(self) == layout(other)
    }
}
