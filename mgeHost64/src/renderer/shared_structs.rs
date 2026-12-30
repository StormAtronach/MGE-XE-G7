//! The check of the structs that the Rust code and the shaders share: the same fields, in the same
//! places, with the same sizes. A test of the size alone does not see two fields of one size that changed
//! places. The numbers of one `vec4f` have no names, so no test sees two of them that changed places.

use nirender_wgpu::wgpu::naga;

/// A field: its name, its place and its size in bytes.
pub(crate) type Field = (String, usize, usize);

/// The declaration of the struct `name` in a shader text, after those of the structs that it names.
fn declaration(text: &str, name: &str) -> String {
    let start = format!("struct {name} {{\n");
    let from = (text.starts_with(&start).then_some(0))
        .or_else(|| text.find(&format!("\n{start}")).map(|at| at + 1))
        .unwrap_or_else(|| panic!("the text has no struct {name}"));
    let body = &text[from..];
    let body = &body[..body.find("\n}").expect("the struct ends") + 2];
    let named = text
        .lines()
        .filter_map(|line| line.strip_prefix("struct ")?.strip_suffix(" {"));
    let mut all = String::new();
    for other in named.filter(|other| *other != name) {
        let is_type = |rest: &str| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let fields = body.lines().filter(|line| !line.trim_start().starts_with("//"));
        if fields.flat_map(|line| line.split(other).skip(1)).any(is_type) {
            all += &declaration(text, other);
        }
    }
    all + body + "\n"
}

/// The fields and the size of the struct `name` of a shader text. Only its declaration is read, so the text
/// can be a part of a shader.
pub(crate) fn wgsl_struct(text: &str, name: &str) -> (Vec<Field>, usize) {
    let structs = declaration(text, name);
    let module = naga::front::wgsl::parse_str(&structs).unwrap_or_else(|error| panic!("{}", error.emit_to_string(&structs)));
    let (members, span) = module
        .types
        .iter()
        .find_map(|(_, kind)| match &kind.inner {
            naga::TypeInner::Struct { members, span } if kind.name.as_deref() == Some(name) => Some((members, *span)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the text has no struct {name}"));
    let fields = members
        .iter()
        .map(|member| {
            let size = module.types[member.ty].inner.size(module.to_ctx());
            let name = member.name.clone().expect("a field has a name");
            (name, member.offset as usize, size as usize)
        })
        .collect();
    (fields, span as usize)
}

/// The fields of a Rust struct as [`Field`]s. `field as name` gives the name in the shader where it differs.
macro_rules! rust_fields {
    ($data:ty: $($field:ident $(as $name:ident)?),* $(,)?) => {{
        fn size_of_field<T, F>(_: fn(&T) -> &F) -> usize {
            size_of::<F>()
        }
        vec![$((
            [stringify!($field) $(, stringify!($name))?].last().unwrap().to_string(),
            std::mem::offset_of!($data, $field),
            size_of_field(|data: &$data| &data.$field),
        )),*]
    }};
}
pub(crate) use rust_fields;

/// Asserts that the struct `$name` of the shader text is the Rust struct: each field, and the whole size.
macro_rules! assert_shared {
    ($text:expr, $name:literal, $data:ty: $($fields:tt)*) => {{
        let (fields, size) = $crate::renderer::shared_structs::wgsl_struct($text, $name);
        assert_eq!(fields, $crate::renderer::shared_structs::rust_fields!($data: $($fields)*), "{}", $name);
        assert_eq!(size, size_of::<$data>(), "the size of {}", $name);
    }};
}
pub(crate) use assert_shared;

/// The check sees two fields of one size that changed places, which the size does not show.
#[test]
fn two_fields_that_changed_places_do_not_pass() {
    #[repr(C)]
    struct Pair {
        first: [f32; 4],
        second: [f32; 4],
    }
    let text = |a: &str, b: &str| {
        format!("fn before() {{}}\nstruct Pair {{\n    // A comment.\n    {a}: vec4f,\n    {b}: vec4f,\n}}\n")
    };
    assert_shared!(&text("first", "second"), "Pair", Pair: first, second);
    let (swapped, size) = wgsl_struct(&text("second", "first"), "Pair");
    assert_eq!(size, size_of::<Pair>());
    assert_ne!(swapped, rust_fields!(Pair: first, second));
}
