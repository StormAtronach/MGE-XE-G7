//! A shader of the chain from its WGSL file: its header, its variables and their values.

use super::*;

/// The places of the variables of a shader in the uniform `modv`: 256 vectors of 4 floats.
pub(super) const MOD_SLOTS: usize = post_header::PLACES;

/// A variable of a shader as this program compiles it.
#[derive(Clone)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct VariableDef {
    pub(super) name: String,
    pub(super) slots: u32,
    pub(super) per: u32,
    pub(super) default: Vec<f32>,
}

/// The floats of `modv` for a shader: the default of each variable, or what a mod set.
pub(super) fn values_of(variables: &[VariableDef], set: &[(String, u8, Vec<f32>)]) -> Vec<f32> {
    let mut values = vec![0.0f32; MOD_SLOTS * 4];
    let mut slot = 0usize;
    for variable in variables {
        let per = variable.per as usize;
        let given = set.iter().find(|(name, _, _)| *name == variable.name);
        // An array of vectors of the API has 4 floats for each vector.
        let (source, stride) = match given {
            Some((_, kind, floats)) => (floats.as_slice(), if *kind == b'V' { 4 } else { per }),
            None => (variable.default.as_slice(), per),
        };
        for (i, value) in source.iter().enumerate() {
            let (element, part) = (i / stride, i % stride);
            if element < variable.slots as usize && part < per && slot + element < MOD_SLOTS {
                values[(slot + element) * 4 + part] = *value;
            }
        }
        slot += variable.slots as usize;
    }
    values
}

/// The names of the common part of a post shader (`u`, `vs`, `modv`, `rcpres`, `mview`,
/// `mproj`), and `sample` and `texture`, which the first list of these names held (2026-10-13).
/// WGSL neither reserves nor predeclares the last two.
pub(super) const OWN_NAMES: &[&str] = &["u", "vs", "modv", "rcpres", "mview", "mproj", "sample", "texture"];

/// The name of the WGSL function that reads a variable: the name of the variable, with `_`
/// after it when WGSL reserves or predeclares that name (naga's lists), or when it is one of
/// [`OWN_NAMES`] (`distance` is `distance_()`).
pub(super) fn function_name(variable: &str) -> String {
    use wgpu::naga::keywords::wgsl::{BUILTIN_IDENTIFIER_SET, RESERVED_SET};
    if RESERVED_SET.contains(variable) || BUILTIN_IDENTIFIER_SET.contains(variable) || OWN_NAMES.contains(&variable) {
        format!("{variable}_")
    } else {
        variable.to_string()
    }
}

/// The WGSL functions that read the variables of a shader from `modv`.
pub(super) fn variables_wgsl(variables: &[VariableDef]) -> String {
    let mut out = String::new();
    let mut slot = 0u32;
    for variable in variables {
        let name = function_name(&variable.name);
        let (kind, parts) = match variable.per {
            1 => ("f32", ".x"),
            2 => ("vec2f", ".xy"),
            3 => ("vec3f", ".xyz"),
            _ => ("vec4f", ""),
        };
        if variable.slots == 1 {
            out.push_str(&format!("fn {name}() -> {kind} {{ return modv.values[{slot}]{parts}; }}\n"));
        } else {
            out.push_str(&format!(
                "fn {name}(i: i32) -> {kind} {{ return modv.values[{slot} + clamp(i, 0, {})]{parts}; }}\n",
                variable.slots - 1
            ));
        }
        slot += variable.slots;
    }
    out
}

/// A shader of the chain as this program compiles it: from its WGSL file.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct Definition {
    pub(super) name: String,
    pub(super) source: String,
    pub(super) passes: Vec<(String, u32, bool)>,
    pub(super) disable_flags: u32,
    pub(super) no_sun_glare: bool,
    pub(super) before_blends: bool,
    pub(super) priority: i64,
    pub(super) textures: Vec<String>,
    pub(super) requires_hdr: bool,
    pub(super) variables: Vec<VariableDef>,
}

impl Definition {
    /// A shader file of a mod: `Data Files/shaders/XEshaders/<name>.wgsl`. The file starts
    /// with lines `//! key: value`, which have what the technique of an effect file of
    /// MGE XE has in its annotations; the rest is WGSL, compiled after the common part
    /// ([`COMMON`]: the variables `u`, the textures, the samplers, the vertex function `vs`
    /// and the struct `Quad`). mge-config's `post_header` reads the lines and lists the keys;
    /// d3d8.dll reads them with the same parser. The variables that a mod sets from Lua are
    /// read in the WGSL as `a()`, `b()`, `c(i)`; the settings are variables that d3d8.dll
    /// keeps between game sessions, so the helper uses only the variables.
    pub(super) fn of_file(name: &str, text: &str) -> Result<Definition, String> {
        let text = mge_config::shader_header::without_mark(text);
        let header = post_header::parse(text)?;
        Ok(Definition {
            name: name.to_string(),
            source: text.to_string(),
            passes: header
                .passes
                .iter()
                .map(|pass| (pass.entry.clone(), pass.scale, pass.half_float))
                .collect(),
            disable_flags: header.mgeflags.unwrap_or(0),
            no_sun_glare: header.disable_sunglare,
            before_blends: header.before_blends,
            priority: header.priority(),
            textures: header.textures,
            requires_hdr: header.requires_hdr,
            variables: header
                .variables
                .into_iter()
                .map(|variable| VariableDef {
                    name: variable.name,
                    slots: variable.slots,
                    per: variable.per,
                    default: variable.default,
                })
                .collect(),
        })
    }

    /// The WGSL of the file as the renderer compiles it after the common part, the entry point of
    /// each pass, and the form of its last pass ([`last_pass`]).
    pub(super) fn compiled_text(&self) -> (String, Vec<String>, LastForm) {
        let own = || self.passes.iter().map(|(entry, _, _)| entry.clone()).collect();
        match last_pass(&self.source, &self.passes) {
            LastPass::Clamped(text, entries) => (text, entries, LastForm::Clamped),
            LastPass::HalfFloat => (self.source.clone(), own(), LastForm::HalfFloat),
            LastPass::OtherForm => (self.source.clone(), own(), LastForm::Other),
        }
    }

    /// For each pass, true when it draws into 16-bit floats: its header's `f16`, and the last pass
    /// when the renderer clamps it (`form`).
    pub(super) fn half_floats(&self, form: LastForm) -> Vec<bool> {
        let last = self.passes.len().saturating_sub(1);
        self.passes
            .iter()
            .enumerate()
            .map(|(index, (_, _, half_float))| *half_float || (index == last && form == LastForm::Clamped))
            .collect()
    }

    /// The shader of the chain name `name`: the file `shaders/XEshaders/<name>.wgsl` that `read`
    /// gives. A name with no such file is skipped, also when an effect file `<name>.fx` is there:
    /// the renderer has no shader of its own for an effect file (W609 step 5).
    pub(super) fn of_chain_name(name: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Definition, Skip> {
        let Some(bytes) = read(&format!("shaders/XEshaders/{name}.wgsl")) else {
            return Err(Skip {
                line: format!("post: no file {name}.wgsl; skipped"),
                note: format!("The wgpu renderer has no file {name}.wgsl."),
            });
        };
        Definition::of_file(name, &String::from_utf8_lossy(&bytes)).map_err(|problem| Skip {
            line: format!("post: the shader file {name}.wgsl is not used: {problem}"),
            note: format!("The first lines of {name}.wgsl (the lines with //!) are not right: {problem}"),
        })
    }
}

/// Why a chain name gives no shader: the line of the log and the note of the status file.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct Skip {
    pub(super) line: String,
    pub(super) note: String,
}
