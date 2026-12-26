//! The unit tests of `renderer::core_mods`, moved out of its file by W803. The move changed only the indent,
//! the layout (cargo fmt) and the paths of `include_str!`.
use super::*;
use nirender_wgpu::objects::Create;
use std::collections::HashMap;

/// A home with a library that reads a texture, and an entry point that calls the shadow of
/// the cascades (and so the hook).
const TEST_HOME: &str = "
@group(0) @binding(0) var map: texture_depth_2d_array;
@group(0) @binding(1) var map_sampler: sampler_comparison;
@group(0) @binding(2) var<uniform> values: vec4f;
fn shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32 {
    return textureSampleCompareLevel(map, map_sampler, uv, cascade, depth);
}
fn shadow_texel() -> f32 { return values.w; }
fn shadow_kernel() -> f32 { return values.z; }
fn shadow_normal_offset() -> f32 { return values.y; }
fn shadow_receiver_bias() -> f32 { return values.x; }
fn shadow_texel_size(cascade: u32) -> f32 { return 2.0 + f32(cascade); }
fn shadow_depth_range(cascade: u32) -> f32 { return 1.0 + f32(cascade); }
fn shadow_slice_end(cascade: u32) -> f32 { return 1000.0 * f32(cascade + 1u); }
fn shadow_band() -> f32 { return 0.1; }
fn shadow_place(cascade: u32, p: vec4f) -> vec3f { return p.xyz; }
fn shadow_history(p: vec4f, own: f32) -> f32 { return own; }
@fragment fn fs(@location(0) s0: vec3f, @location(1) s1: vec3f) -> @location(0) vec4f {
    return vec4f(shadow_of_cascades_temporal(s0.z, vec4f(s1, 1.0), vec4f(0.0)));
}
";

fn test_home(hooks: &str) -> Result<(), String> {
    crate::renderer::shader_check::check("test home", &format!("{TEST_HOME}{hooks}")).map(|_| ())
}

fn failing_home(_hooks: &str) -> Result<(), String> {
    Err("a planted failure".to_string())
}

const HOMES: [Home; 1] = [Home {
    name: "test home",
    check: test_home,
}];

fn mods_of(files: &[(&str, &str)], homes: &[Home]) -> CoreMods {
    let files: HashMap<String, String> = files
        .iter()
        .map(|(name, text)| (format!("{FOLDER}/XE Mod {name}"), text.to_string()))
        .collect();
    mods_with_markers(files, homes, &BuildMarkers::default())
}

fn mods_with_markers(files: HashMap<String, String>, homes: &[Home], markers: &BuildMarkers) -> CoreMods {
    let homes = Homes::default().with(ModFile::Shadow, &homes);
    CoreMods::read(&|path| files.get(path).map(|text| text.as_bytes().to_vec()), homes, markers)
}

fn header_line() -> String {
    format!("//! interface: {INTERFACE}\n")
}

#[test]
fn the_built_in_hooks_are_valid_in_a_home() {
    test_home(CoreMods::built_in().hooks(ModFile::Shadow)).unwrap();
    let mods = mods_of(&[], &HOMES);
    assert_eq!(mods.hooks(ModFile::Shadow), CoreMods::built_in().hooks(ModFile::Shadow));
    assert_eq!(
        mods.report(),
        [format!("core mods: none used (Data Files/{FOLDER}, interface {INTERFACE})")]
    );
}

#[test]
fn a_copy_of_the_built_ins_is_used_whole() {
    let file = format!("{}{}", header_line(), shadow_filter());
    let mods = mods_of(&[("Shadow.wgsl", &file)], &HOMES);
    // The hook comes from the file: no built-in is joined, only the shadow of the cascades.
    assert_eq!(mods.hooks(ModFile::Shadow), format!("{file}{}", cascades()));
    assert_eq!(
        mods.report(),
        [format!(
            "core mods: XE Mod Shadow.wgsl (shadow_filter) (interface {INTERFACE})"
        )]
    );
}

#[test]
fn a_file_with_a_helper_of_its_own_is_used() {
    let file = format!(
        "{}fn mod_half(x: f32) -> f32 {{ return 0.5 * x; }}\nfn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32 {{ return mod_half(1.0); }}\n",
        header_line()
    );
    let mods = mods_of(&[("Shadow.wgsl", &file)], &HOMES);
    assert_eq!(mods.hooks(ModFile::Shadow), format!("{file}{}", cascades()));
    assert!(
        mods.report()[0].contains("XE Mod Shadow.wgsl (shadow_filter)"),
        "{:?}",
        mods.report()
    );
}

/// Each rule drops the file with its reason, and the built-ins stay.
#[test]
fn a_file_that_breaks_a_rule_is_dropped_with_its_reason() {
    let cases = [
        (
            "fn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32 { return 0.0; }\n".to_string(),
            "no line `//! interface: mge-xe-core 2` at its start",
        ),
        (
            "//! interface: mge-xe-core 3\n".to_string(),
            "the interface `mge-xe-core 3` is not mge-xe-core 2 or mge-xe-core 1",
        ),
        (
            format!("{}//! values: shade = 1\n", header_line()),
            "the key `values` is not known in this file",
        ),
        (
            format!("{}@group(3) @binding(0) var<uniform> mod_u: vec4f;\n", header_line()),
            "the variable `mod_u` outside a function",
        ),
        (
            format!("{}var<private> mod_p: f32;\n", header_line()),
            "the variable `mod_p` outside a function",
        ),
        (
            format!(
                "{}@fragment fn mod_fs() -> @location(0) vec4f {{ return vec4f(1.0); }}\n",
                header_line()
            ),
            "the entry point `mod_fs`",
        ),
        (
            format!("{}fn helper() -> f32 {{ return 1.0; }}\n", header_line()),
            "the function `helper`",
        ),
        (format!("{}struct Light {{ x: f32 }}\n", header_line()), "the struct `Light`"),
        (format!("{}const SCALE: f32 = 2.0;\n", header_line()), "the constant `SCALE`"),
        (
            format!(
                "{}fn shadow_filter(cascade: u32, uv: vec2f) -> f32 {{ return 0.0; }}\n",
                header_line()
            ),
            "the hook `shadow_filter` takes (u32, vec2<f32>) and gives f32; interface 2 has (u32, vec2<f32>, f32) -> f32",
        ),
        (
            "//! interface: mge-xe-core 1\nfn shadow_esm(dz: f32) -> f32 { return 0.0; }\n".to_string(),
            SHADOW_INTERFACE_1_DROPPED,
        ),
        (
            format!("{}fn shadow_esm(dz: f32) -> f32 {{ return 0.0; }}\n", header_line()),
            "the function `shadow_esm`",
        ),
        (
            format!(
                "{}fn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32 {{ return no_such(depth); }}\n",
                header_line()
            ),
            "no_such",
        ),
    ];
    for (file, reason) in cases {
        let mods = mods_of(&[("Shadow.wgsl", &file)], &HOMES);
        assert_eq!(
            mods.hooks(ModFile::Shadow),
            CoreMods::built_in().hooks(ModFile::Shadow),
            "{file}"
        );
        assert!(
            mods.report()[0].starts_with("core mod: XE Mod Shadow.wgsl: ") && mods.report()[0].contains(reason),
            "{file}: {:?}",
            mods.report()
        );
        assert!(
            mods.report()[0].ends_with("; the built-in shadow is used"),
            "{:?}",
            mods.report()
        );
        assert!(mods.report()[1].starts_with("core mods: none used"), "{:?}", mods.report());
    }
}

#[test]
fn a_file_that_a_home_refuses_is_dropped() {
    let file = format!("{}{}", header_line(), shadow_filter());
    let homes = [
        Home {
            name: "test home",
            check: test_home,
        },
        Home {
            name: "grass",
            check: failing_home,
        },
    ];
    let mods = mods_of(&[("Shadow.wgsl", &file)], &homes);
    assert_eq!(mods.hooks(ModFile::Shadow), CoreMods::built_in().hooks(ModFile::Shadow));
    assert!(
        mods.report()[0].contains("the grass fails with it: a planted failure"),
        "{:?}",
        mods.report()
    );
}

#[test]
fn the_values_of_shadow_data_replace_the_built_in_ones() {
    let data = format!("{}//! values: shade = 0.8, shade_color = 1 0.5 0.25\n", header_line());
    let mods = mods_of(&[("Shadow Data.wgsl", &data)], &HOMES);
    let values = mods.shadow_values;
    assert_eq!((values.shade, values.shade_color), (0.8, [1.0, 0.5, 0.25]));
    assert_eq!((values.esm_c, values.esm_bias), (shadow::ESM_C, shadow::ESM_BIAS));
    assert_eq!(values.shade(), [1.0, 0.5, 0.25, 0.8]);
    assert_eq!(mods.hooks(ModFile::Shadow), CoreMods::built_in().hooks(ModFile::Shadow));
    assert!(
        mods.report()[0].contains("XE Mod Shadow Data.wgsl (shade = 0.8, shade_color = 1 0.5 0.25)"),
        "{:?}",
        mods.report()
    );
}

/// A Shadow file of interface 1 (the hook `shadow_esm` of the exponential shadow map) is
/// dropped with its Shadow Data file, and the log gives the reason (W874). A Shadow Data file
/// of interface 1 loads with a Shadow file of interface 2, and the log names its ESM values as
/// not used.
#[test]
fn a_shadow_file_of_interface_1_is_dropped_with_its_data_file() {
    let data = format!("{}//! values: shade = 0.5\n", header_line());
    let earlier = "//! interface: mge-xe-core 1\nfn shadow_esm(dz: f32) -> f32 { return 1.0; }\n";
    let mods = mods_of(&[("Shadow.wgsl", earlier), ("Shadow Data.wgsl", &data)], &HOMES);
    assert_eq!(mods.shadow_values, ShadowValues::default());
    assert_eq!(mods.hooks(ModFile::Shadow), CoreMods::built_in().hooks(ModFile::Shadow));
    assert_eq!(
        mods.report()[0],
        format!(
            "core mod: XE Mod Shadow.wgsl: {SHADOW_INTERFACE_1_DROPPED}; the built-in shadow is used; XE Mod Shadow Data.wgsl is dropped with it"
        )
    );
    assert!(mods.report()[1].starts_with("core mods: none used"), "{:?}", mods.report());
    // The null: a Shadow file of interface 2 loads, with a Shadow Data file of interface 1.
    let filter = format!("{}{}", header_line(), shadow_filter());
    let earlier_data = "//! interface: mge-xe-core 1\n//! values: shade = 0.5, esm_c = 40\n";
    let mods = mods_of(&[("Shadow.wgsl", &filter), ("Shadow Data.wgsl", earlier_data)], &HOMES);
    assert_eq!(mods.shadow_values.shade, 0.5);
    assert_eq!(mods.hooks(ModFile::Shadow), format!("{filter}{}", cascades()));
    assert!(
        mods.report()[0].contains("XE Mod Shadow.wgsl (shadow_filter)")
            && mods.report()[0]
                .contains("XE Mod Shadow Data.wgsl (shade = 0.5, esm_c = 40; esm_c and esm_bias are not used)"),
        "{:?}",
        mods.report()
    );
}

/// A bad value drops Shadow Data and the Shadow file with it; a bad Shadow file drops the
/// values of Shadow Data too.
#[test]
fn shadow_and_shadow_data_fall_back_together() {
    let good_data = format!("{}//! values: shade = 0.8\n", header_line());
    let good_shadow = format!("{}{}", header_line(), shadow_filter());
    for (shadow_file, data, reason) in [
        (
            good_shadow.clone(),
            format!("{}//! values: shade = dark\n", header_line()),
            "XE Mod Shadow Data.wgsl: `dark` of the value shade is not a number",
        ),
        (
            good_shadow.clone(),
            format!("{}//! values: depth = 1\n", header_line()),
            "the value `depth` is not known",
        ),
        (
            good_shadow.clone(),
            format!("{}//! values: shade_color = 1 1\n", header_line()),
            "the value shade_color has 2 numbers, not 3",
        ),
        (
            good_shadow.clone(),
            format!("{}//! values: shade = 0\n", header_line()),
            "the value shade = 0 is out of its range: 0.01 or more",
        ),
        (
            good_shadow.clone(),
            format!("{}//! values: shade_color = 1 2 0\n", header_line()),
            "the value shade_color = 1 2 0 is out of its range: 0 to 1 in each number",
        ),
        (
            good_shadow.clone(),
            format!("{}//! values: esm_c = 88.5\n", header_line()),
            "the value esm_c = 88.5 is out of its range: above 0, at most 88",
        ),
        (
            good_shadow.clone(),
            format!(
                "{}//! values: shade = 0.8\nfn mod_x() {{}}\nfn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32 {{ return depth; }}\n",
                header_line()
            ),
            "XE Mod Shadow Data.wgsl: the function `shadow_filter`",
        ),
        (
            format!("{}fn helper() {{}}\n", header_line()),
            good_data.clone(),
            "XE Mod Shadow.wgsl: the function `helper`",
        ),
    ] {
        let mods = mods_of(&[("Shadow.wgsl", &shadow_file), ("Shadow Data.wgsl", &data)], &HOMES);
        assert_eq!(mods.shadow_values, ShadowValues::default(), "{reason}");
        assert_eq!(
            mods.hooks(ModFile::Shadow),
            CoreMods::built_in().hooks(ModFile::Shadow),
            "{reason}"
        );
        assert!(
            mods.report()[0].contains(reason) && mods.report()[0].ends_with("is dropped with it"),
            "{reason}: {:?}",
            mods.report()
        );
    }
}

#[test]
fn an_fx_file_without_its_wgsl_is_named() {
    let sky = header_line();
    let mods = mods_of(
        &[
            ("Water.fx", "technique T {}"),
            ("Sky.fx", "technique T {}"),
            ("Sky.wgsl", &sky),
        ],
        &HOMES,
    );
    assert_eq!(
        mods.report()[0],
        "core mod: XE Mod Water.fx is for Direct3D 9; the wgpu renderer reads XE Mod Water.wgsl, and there is none"
    );
    assert_eq!(mods.report().len(), 2, "{:?}", mods.report());
    assert!(mods.report()[1].contains("XE Mod Sky.wgsl (no hook)"), "{:?}", mods.report());
    assert!(mods.optional_hooks(ModFile::Sky).is_none());
}

/// The `.fx` and the `.wgsl` of a part that a core file of `shaders/core` draws are each named
/// with that core file: no core mod reads them.
#[test]
fn a_file_of_a_core_file_part_names_the_core_file() {
    let mods = mods_of(&[("Landscape.fx", "technique T {}"), ("Landscape.wgsl", "fn f() {}")], &HOMES);
    assert_eq!(
        mods.report()[..2],
        [
            "core mod: XE Mod Landscape.fx is not read; on wgpu, the core file shaders/core/XE Mod Landscape.wgsl draws this part",
            "core mod: XE Mod Landscape.wgsl is not read; on wgpu, the core file shaders/core/XE Mod Landscape.wgsl draws this part",
        ]
    );
    assert_eq!(mods.report().len(), 3, "{:?}", mods.report());
    assert!(mods.report()[2].starts_with("core mods: none used"), "{:?}", mods.report());
}

/// Blank lines between the `//!` lines keep the values; a `//!` line after the code drops
/// the file with a word; a byte order mark before the first line is not read.
#[test]
fn the_header_takes_blank_lines_and_a_byte_order_mark() {
    let data = format!("\n{}\n//! values: shade = 0.8\n", header_line());
    let mods = mods_of(&[("Shadow Data.wgsl", &data)], &HOMES);
    assert_eq!(mods.shadow_values.shade, 0.8, "{:?}", mods.report());
    let late = format!("{}fn mod_x() {{}}\n//! values: shade = 0.8\n", header_line());
    let mods = mods_of(&[("Shadow Data.wgsl", &late)], &HOMES);
    assert_eq!(mods.shadow_values, ShadowValues::default());
    assert!(
        mods.report()[0].contains("the line `//! values: shade = 0.8` comes after the code"),
        "{:?}",
        mods.report()
    );
    let marked = format!("\u{feff}{}//! values: shade = 0.8\n", header_line());
    let mods = mods_of(&[("Shadow Data.wgsl", &marked)], &HOMES);
    assert_eq!(mods.shadow_values.shade, 0.8, "{:?}", mods.report());
    let marked = format!("\u{feff}{}{}", header_line(), shadow_filter());
    let mods = mods_of(&[("Shadow.wgsl", &marked)], &HOMES);
    assert!(
        !mods.hooks(ModFile::Shadow).contains('\u{feff}') && mods.report()[0].contains("XE Mod Shadow.wgsl (shadow_filter)"),
        "{:?}",
        mods.report()
    );
}

#[test]
fn a_declaration_is_found_outside_comments_and_by_its_whole_name() {
    assert!(defines("fn shadow_esm(dz: f32) -> f32", "shadow_esm"));
    assert!(defines("  fn   shadow_esm (dz: f32)", "shadow_esm"));
    assert!(!defines("// fn shadow_esm(dz: f32)", "shadow_esm"));
    assert!(!defines("fn shadow_esm_values() -> vec2f", "shadow_esm"));
    assert!(!defines("fn mod_shadow_esm(dz: f32)", "shadow_esm"));
    assert!(!defines("let x = shadow_esm(dz);", "shadow_esm"));
}

/// The names of each library are those that its declarations declare.
#[test]
fn the_library_names_match_its_declarations() {
    let module = naga::front::wgsl::parse_str(SHADOW_LIBRARY).unwrap();
    let names: Vec<&str> = module
        .functions
        .iter()
        .filter_map(|(_, function)| function.name.as_deref())
        .collect();
    assert_eq!(names, SHADOW_LIBRARY_NAMES);
    let module = naga::front::wgsl::parse_str(&format!("{WATER_INTERFACE}{WATER_LIBRARY}")).unwrap();
    let mut names: Vec<&str> = module
        .functions
        .iter()
        .filter_map(|(_, function)| function.name.as_deref())
        .collect();
    names.extend(["WaterPixel", "WaterVertex"]);
    assert_eq!(names, WATER_LIBRARY_NAMES);
}

/// A water file that colours the plane one colour and calls the built-in normal, which it
/// lacks: the marker of the tests of the plane and of the other water modules.
pub(crate) fn marker_water_file() -> String {
    format!(
        "{}fn water_color(p: WaterPixel) -> vec4f {{\n    return vec4f(mod_marker(water_normal(p.texcoords, p.distance, p.world.xy)), 1.0);\n}}\nfn mod_marker(normal: vec3f) -> vec3f {{\n    return vec3f(0.123, 0.0, 0.0) + 0.0 * normal;\n}}\n",
        header_line()
    )
}

#[test]
fn a_water_file_joins_the_plane_with_the_built_ins_it_lacks() {
    let file = marker_water_file();
    let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &HOMES, &[], &[]);
    assert_eq!(
        mods.hooks(ModFile::Water),
        format!(
            "{}{}{}{file}",
            super::super::water::water_vertex(),
            super::super::water::water_normal(),
            super::super::water::underwater_color()
        )
    );
    assert_eq!(mods.hooks(ModFile::Shadow), CoreMods::built_in().hooks(ModFile::Shadow));
    assert!(
        mods.report()
            .iter()
            .any(|line| line.contains("XE Mod Water.wgsl (water_color)")),
        "{:?}",
        mods.report()
    );
    assert!(
        mods.report()
            .iter()
            .any(|line| line.contains("the plane of the water takes its hooks; the dry spaces keep the built-in water")),
        "{:?}",
        mods.report()
    );
    assert!(
        mods.report()
            .iter()
            .any(|line| line.contains("the debug view water shows the terms of the built-in colour")),
        "{:?}",
        mods.report()
    );
    // The debug view: the built-in colour hooks, and the file's colour under another name.
    let debug = mods.water_debug_hooks();
    assert_eq!(debug.matches("fn water_color(").count(), 1);
    assert!(debug.contains(super::super::water::water_color()) && debug.contains("fn mod_replaced_water_color("));
    assert!(debug.contains(super::super::water::underwater_color()) && debug.contains("fn mod_marker("));
    assert_eq!(
        CoreMods::built_in().water_debug_hooks(),
        CoreMods::built_in().hooks(ModFile::Water)
    );
}

/// A file's colour hooks give way to the built-ins in the debug text; its normal stays.
#[test]
fn the_debug_text_of_a_water_file_keeps_its_normal() {
    let text = "fn water_normal(a: vec4f, b: f32, c: vec2f) -> vec3f { return vec3f(0.0, 0.0, 1.0); }\nfn  underwater_color (p: WaterPixel) -> vec4f { return water_color(p); }\n";
    let debug = water_debug_hooks(text, &["water_normal", "underwater_color"]);
    assert!(!debug.contains(super::super::water::water_normal()));
    assert!(debug.contains("fn water_normal(a: vec4f"));
    assert!(debug.contains("fn mod_replaced_underwater_color (p: WaterPixel)"));
    assert!(debug.contains(super::super::water::water_color()) && debug.contains(super::super::water::underwater_color()));
    // Only a definition is renamed: a call, a longer name and a comment word stay.
    assert_eq!(
        rename_definition(
            "fn water_color2() {} let x = water_color(p); // fn water_color(",
            "water_color"
        ),
        "fn water_color2() {} let x = water_color(p); // fn mod_replaced_water_color("
    );
    assert_eq!(rename_definition("fnwater_color(", "water_color"), "fnwater_color(");
}

#[test]
fn a_water_file_that_breaks_a_rule_is_dropped() {
    for (file, reason) in [
        (
            format!(
                "{}fn water_color(p: WaterPixel) -> vec3f {{ return vec3f(0.0); }}\n",
                header_line()
            ),
            "the hook `water_color` takes (WaterPixel) and gives vec3<f32>",
        ),
        (format!("{}struct WaterPixel {{ x: f32 }}\n", header_line()), "WaterPixel"),
        (
            format!(
                "{}fn water_color(p: WaterPixel) -> vec4f {{ return vec4f(water.sky_col.rgb, 1.0); }}\n",
                header_line()
            ),
            "water",
        ),
    ] {
        let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &HOMES, &[], &[]);
        assert_eq!(
            mods.hooks(ModFile::Water),
            CoreMods::built_in().hooks(ModFile::Water),
            "{file}"
        );
        assert!(
            mods.report()[0].starts_with("core mod: XE Mod Water.wgsl: ")
                && mods.report()[0].contains(reason)
                && mods.report()[0].ends_with("; the built-in water is used"),
            "{file}: {:?}",
            mods.report()
        );
    }
}

#[test]
fn a_hook_is_declared_by_its_signature() {
    assert_eq!(
        declaration(&WATER_HOOKS[2]),
        "fn water_color(a0: WaterPixel) -> vec4<f32> { return vec4<f32>(); }\n"
    );
    assert_eq!(
        declaration(&WATER_HOOKS[0]),
        "fn water_vertex(a0: vec3<f32>) -> WaterVertex { return WaterVertex(); }\n"
    );
    assert_eq!(
        declaration(&SHADOW_HOOKS[0]),
        "fn shadow_filter(a0: u32, a1: vec2<f32>, a2: f32) -> f32 { return f32(); }\n"
    );
}

/// A reload (`mge.reloadDistantLand`) gives the session the new hooks and their problems,
/// and the world a new text. The null: before the reload, the session has the old hooks and no
/// change of the world.
#[test]
fn a_reload_gives_the_new_hooks_and_problems() {
    let shared = Shared::new(mods_of(&[], &HOMES), BuildMarkers::default());
    assert_eq!(shared.hooks(ModFile::Shadow), CoreMods::built_in().hooks(ModFile::Shadow));
    assert!(shared.problems().is_empty());
    assert!(!shared.take_world_changed());
    // Every clone sees a reload: the statics and the water hold one.
    let other = shared.clone();

    // A file that breaks a rule is dropped, and the built-ins stay. The problems of the load
    // (the drops by a build marker) replace those of the session.
    let mut broken = mods_of(
        &[(
            "Shadow.wgsl",
            "fn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32 { return 0.0; }\n",
        )],
        &HOMES,
    );
    assert!(!broken.uses(ModFile::Shadow));
    broken.problems = vec!["core mod: a drop of the load".to_string()];
    shared
        .session()
        .problems
        .push("core mod: a drop of the first build".to_string());
    shared.reload(broken);
    assert_eq!(other.hooks(ModFile::Shadow), CoreMods::built_in().hooks(ModFile::Shadow));
    assert_eq!(other.problems(), ["core mod: a drop of the load"]);
    assert!(other.take_world_changed());

    // The file fixed: its hooks, and no problem.
    let file = format!("{}{}", header_line(), shadow_filter());
    shared.reload(mods_of(&[("Shadow.wgsl", &file)], &HOMES));
    assert_eq!(other.hooks(ModFile::Shadow), format!("{file}{}", cascades()));
    assert!(other.problems().is_empty());
    assert!(other.take_world_changed());
}

/// No build marker goes into the folder of `MGE_XE_CORE_MODS_DIR`. The null: a marker folder
/// that is another folder stays.
#[test]
fn the_markers_stay_out_of_the_folder_of_the_core_mods() {
    let folder = std::env::temp_dir().join(format!("core-mods-apart-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let other = folder.join("markers");

    assert_eq!(BuildMarkers::in_folder(&folder).apart_from(Some(&folder)).folder, None);
    assert_eq!(
        BuildMarkers::in_folder(&other).apart_from(Some(&folder)).folder,
        Some(other.clone())
    );
    assert_eq!(BuildMarkers::in_folder(&other).apart_from(None).folder, Some(other));
    std::fs::remove_dir(&folder).unwrap();
}

/// The world without a file, and the world after the file is held out, have the built-in
/// hooks. The null: the world with the file has the file's hooks.
#[test]
fn the_world_without_a_held_out_file_has_the_built_in_hooks() {
    let shadow = format!("{}{}", header_line(), shadow_filter());
    let files: HashMap<String, String> = [(format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone())].into();
    let shared = Shared::new(
        mods_with_markers(files, &HOMES, &BuildMarkers::default()),
        BuildMarkers::default(),
    );
    let built_in = CoreMods::built_in().draw_hooks();
    let lighting = CoreMods::built_in().hooks(ModFile::Lighting).to_string();

    assert_eq!(shared.world_hooks().draw, format!("{shadow}{}{lighting}", cascades()));
    assert_eq!(shared.world_hooks_without(&[ModFile::Shadow]).draw, built_in);

    shared.world_held(&[ModFile::Shadow], "a fault");
    assert_eq!(shared.world_hooks().draw, built_in);
}

/// A marker drops the files it names with the same text; a changed file is used again, and
/// a marker whose files all changed goes. The null: the start without markers uses the file.
#[test]
fn a_build_marker_drops_its_files_until_they_change() {
    let folder = std::env::temp_dir().join(format!("core-mod-markers-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let markers = BuildMarkers::in_folder(&folder);
    let shadow = format!("{}{}", header_line(), shadow_filter());
    markers.write(WATER_PLANE_HOME, &[(ModFile::Water, "water".to_string())]);
    markers.write(
        WORLD_HOME,
        &[(ModFile::Shadow, shadow.clone()), (ModFile::Sky, "sky".to_string())],
    );
    let texts = Texts::default().with(ModFile::Shadow, &shadow).with(ModFile::Water, "water");
    let mut left = markers.left(&texts);
    left.sort_by_key(|(file, _)| file.key());
    assert_eq!(
        left,
        [
            (ModFile::Shadow, WORLD_HOME.to_string()),
            (ModFile::Water, WATER_PLANE_HOME.to_string())
        ]
    );

    // The start drops the shadow file with the line of its marker; the null uses it.
    let files: HashMap<String, String> = [(format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone())].into();
    let mods = mods_with_markers(files.clone(), &HOMES, &markers);
    assert!(!mods.uses(ModFile::Shadow));
    assert_eq!(
        mods.problems,
        [
            "core mod: XE Mod Shadow.wgsl (with XE Mod Shadow Data.wgsl): a start before ended in the build of the world shader with it; it is not used until it changes"
        ]
    );
    assert!(mods_with_markers(files, &HOMES, &BuildMarkers::default()).uses(ModFile::Shadow));

    // A changed water file is used again, and its marker goes.
    let changed = texts.with(ModFile::Water, "water, changed");
    assert_eq!(markers.left(&changed), [(ModFile::Shadow, WORLD_HOME.to_string())]);
    assert!(!folder.join("core-mod-build-water-plane.txt").exists());

    // The removal of the world marker after a build keeps the line of the file it held off.
    markers.remove(WORLD_HOME);
    assert_eq!(markers.left(&changed), [(ModFile::Shadow, WORLD_HOME.to_string())]);

    // A changed shadow file is used again, and the last marker goes.
    let all_changed = changed.with(ModFile::Shadow, &format!("{shadow}// changed\n"));
    assert!(markers.left(&all_changed).is_empty());
    assert!(!folder.join("core-mod-build-world-shader.txt").exists());
    std::fs::remove_dir(&folder).unwrap();
}

/// A file that ended the helper in the world shader's build stays held off over the start that
/// obeys the marker: that start writes the world's marker for its own units and takes it down
/// after the build ([`Shared::mark_world`], [`Shared::world_held`]), and the next start still
/// does not use the file. The null: a start with the marker's lines not kept uses it again.
#[test]
fn the_world_marker_holds_its_file_over_the_start_that_obeys_it() {
    let folder = std::env::temp_dir().join(format!("core-mod-world-marker-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let shadow = format!("{}{}", header_line(), shadow_filter());
    let files: HashMap<String, String> = [(format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone())].into();
    BuildMarkers::in_folder(&folder).write(WORLD_HOME, &[(ModFile::Shadow, shadow.clone())]);

    // Start 1 obeys the marker, and its world shader builds and holds.
    let markers = BuildMarkers::in_folder(&folder);
    let mods = mods_with_markers(files.clone(), &HOMES, &markers);
    assert!(!mods.uses(ModFile::Shadow));
    let shared = Shared::new(mods, markers);
    shared.mark_world(&shared.world_files());
    shared.world_held(&[], "");

    // Start 2 still holds the file off.
    let markers = BuildMarkers::in_folder(&folder);
    assert!(!mods_with_markers(files.clone(), &HOMES, &markers).uses(ModFile::Shadow));

    // The null: the same start 1 without the kept lines takes the marker down.
    let markers = BuildMarkers::in_folder(&folder);
    let mods = mods_with_markers(files.clone(), &HOMES, &markers);
    markers.held_off.borrow_mut().clear();
    let shared = Shared::new(mods, markers);
    shared.mark_world(&shared.world_files());
    shared.world_held(&[], "");
    assert!(mods_with_markers(files, &HOMES, &BuildMarkers::in_folder(&folder)).uses(ModFile::Shadow));
    assert!(!folder.join("core-mod-build-world-shader.txt").exists());
    std::fs::remove_dir(&folder).unwrap();
}

/// The vertex stage of the test home of [`first_build_a_fault_gives_way_to_the_built_in_hooks`].
const TEST_VERTEX: &str = "
struct TestOut { @builtin(position) position: vec4f, @location(0) s0: vec3f, @location(1) s1: vec3f }
@vertex fn vs() -> TestOut { return TestOut(vec4f(0.0), vec3f(0.0), vec3f(0.0)); }
";

/// The fragment entry point that a test home names for a unit with a fault: the module lacks it,
/// so the device refuses the pipeline after naga, as it refuses a core mod that fails in the
/// back end or the driver.
const TEST_FAULT_ENTRY: &str = "fs_test_fault";

/// A fault in a home's first build with the file's hooks gives way to the built-in hooks, drops
/// the file for the homes after it and takes the marker down. The null: the same build with no
/// fault keeps the file in use. Needs a GPU:
/// `cargo test -p mgeHost64 -- --ignored first_build --test-threads=1`.
#[test]
#[ignore = "needs a GPU"]
fn first_build_a_fault_gives_way_to_the_built_in_hooks() {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
    let (device, _queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let folder = std::env::temp_dir().join(format!("core-mod-first-build-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let shadow = format!("{}{}", header_line(), shadow_filter());
    let files: HashMap<String, String> = [(format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone())].into();
    let joined = format!("{shadow}{}", cascades());
    // With `fault`, the home fails while it has the file's hooks.
    let build = |fault: bool| {
        let markers = BuildMarkers::in_folder(&folder);
        let shared = Shared::new(mods_with_markers(files.clone(), &HOMES, &markers), markers);
        let mut texts = Vec::new();
        shared.first_build(&device, GRASS_HOME, ModFile::Shadow, |hooks| {
            texts.push(hooks.to_string());
            let entry = if fault && hooks == joined { TEST_FAULT_ENTRY } else { "fs" };
            let source = format!("{TEST_HOME}{hooks}{TEST_VERTEX}");
            let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("test home"),
                source: wgpu::ShaderSource::Wgsl(source.as_str().into()),
            });
            // The pipeline is made for its error alone.
            let _pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("test home"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
                }),
                multiview_mask: None,
                cache: None,
            });
        });
        assert!(
            !folder.join("core-mod-build-grass.txt").exists(),
            "fault {fault}: the marker stays"
        );
        (shared, texts)
    };

    let (shared, texts) = build(true);
    assert_eq!(texts.len(), 2);
    assert_eq!(texts[0], joined);
    assert_eq!(texts[1], CoreMods::built_in().hooks(ModFile::Shadow));
    assert_eq!(shared.hooks(ModFile::Shadow), CoreMods::built_in().hooks(ModFile::Shadow));
    assert!(
        shared
            .problems()
            .iter()
            .any(|line| line.contains("the grass failed with it on the device"))
    );
    assert!(shared.take_world_changed() && !shared.take_world_changed());

    let (shared, texts) = build(false);
    assert_eq!(texts, [joined.as_str()]);
    assert_eq!(shared.hooks(ModFile::Shadow), joined);
    assert!(shared.problems().is_empty());
    std::fs::remove_dir(&folder).unwrap();
}

/// A home of two units (the grass: the shadow and the grass hooks) with a fault in one of them
/// builds again without each unit alone: the unit with the fault leaves the session, the other
/// stays. Needs a GPU:
/// `cargo test -p mgeHost64 -- --ignored first_build --test-threads=1`.
#[test]
#[ignore = "needs a GPU"]
fn first_build_of_two_units_drops_only_the_unit_with_the_fault() {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
    let (device, _queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let folder = std::env::temp_dir().join(format!("core-mod-first-build-of-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let shadow = format!("{}{}", header_line(), shadow_filter());
    let grass = pack_grass_file();
    let files: HashMap<String, String> = [
        (format!("{FOLDER}/XE Mod Shadow.wgsl"), shadow.clone()),
        (format!("{FOLDER}/XE Mod Grass.wgsl"), grass.clone()),
    ]
    .into();
    // With `fault`, the home fails while it has the grass file's hooks.
    let build = |fault: bool| {
        let markers = BuildMarkers::in_folder(&folder);
        // The grass file passes with no home here: the device's build is the test.
        let homes = Homes::default().with(ModFile::Shadow, &HOMES);
        let mods = CoreMods::read(&|path| files.get(path).map(|text| text.as_bytes().to_vec()), homes, &markers);
        let shared = Shared::new(mods, markers);
        let mut texts = Vec::new();
        shared.first_build_of(&device, GRASS_HOME, &[ModFile::Shadow, ModFile::Grass], |hooks| {
            texts.push(hooks.to_vec());
            let entry = if fault && hooks[1] == grass { TEST_FAULT_ENTRY } else { "fs" };
            let source = format!(
                "{TEST_HOME}{}{}\nfn bnoise(x: f32) -> f32 {{ return x; }}\n{TEST_VERTEX}",
                hooks[0], hooks[1]
            );
            let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("test home"),
                source: wgpu::ShaderSource::Wgsl(source.as_str().into()),
            });
            let _pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("test home"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
                }),
                multiview_mask: None,
                cache: None,
            });
        });
        assert!(
            !folder.join("core-mod-build-grass.txt").exists(),
            "fault {fault}: the marker stays"
        );
        (shared, texts)
    };
    let uses = |shared: &Shared, file: ModFile| shared.session().mods.uses(file);

    // The fault is in the grass unit: the build without the shadow fails again, the build
    // without the grass holds.
    let (shared, texts) = build(true);
    assert_eq!(texts.len(), 3);
    assert_eq!(texts[1][1], grass);
    assert_eq!(texts[2][1], CoreMods::built_in().hooks(ModFile::Grass));
    assert!(uses(&shared, ModFile::Shadow) && !uses(&shared, ModFile::Grass));
    let problems = shared.problems();
    assert!(
        problems
            .iter()
            .any(|line| line.starts_with("core mod: XE Mod Grass.wgsl: the grass failed with it on the device")),
        "{problems:?}"
    );
    assert!(!problems.iter().any(|line| line.contains("XE Mod Shadow")), "{problems:?}");

    // The null: with no fault both units stay, in one build.
    let (shared, texts) = build(false);
    assert_eq!(texts.len(), 1);
    assert_eq!(texts[0][1], grass);
    assert!(uses(&shared, ModFile::Shadow) && uses(&shared, ModFile::Grass));
    std::fs::remove_dir(&folder).unwrap();
}

/// The plane of the water as the home of the water hooks, checked as the renderer checks it.
const PLANE_HOMES: [Home; 1] = [Home {
    name: "water plane",
    check: super::super::water::plane_check,
}];

/// A water file with a `water_vertex` whose body is `body`.
fn vertex_file(body: &str) -> String {
    format!(
        "{}fn water_vertex(start: vec3f) -> WaterVertex {{\n    var out: WaterVertex;\n{body}    return out;\n}}\n",
        header_line()
    )
}

/// The file of the hook's null: it raises the plane by a constant, with the built-in's wave
/// coordinates and no lowered point of the reflection.
pub(crate) fn raise_water_file() -> String {
    vertex_file(
        "    out.world = start + vec3f(0.0, 0.0, 50.0);\n    out.texcoords = vec4f(start.xy / 3900.0, start.xy / 527.0);\n",
    )
}

#[test]
fn a_water_file_can_move_the_plane() {
    let file = raise_water_file();
    let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &[], &PLANE_HOMES, &[]);
    assert!(mods.uses(ModFile::Water), "{:?}", mods.report());
    assert_eq!(mods.hooks(ModFile::Water).matches("fn water_vertex(").count(), 1);
    assert!(mods.hooks(ModFile::Water).contains("start + vec3f(0.0, 0.0, 50.0)"));
    assert!(!mods.hooks(ModFile::Water).contains(super::super::water::water_vertex()));
    assert!(
        mods.report()
            .iter()
            .any(|line| line.contains("XE Mod Water.wgsl (water_vertex)")),
        "{:?}",
        mods.report()
    );
    // The built-in through the hook passes the same check.
    super::super::water::plane_check(CoreMods::built_in().hooks(ModFile::Water)).unwrap();
}

/// Each water file of the packs in `ports/` (`<pack>/shaders/core-mods/XE Mod Water.wgsl`)
/// passes the rules of a file and the check of the plane, so the renderer uses it.
#[test]
fn each_water_file_of_the_packs_is_used() {
    let ports = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("ports");
    let mut checked = Vec::new();
    for pack in std::fs::read_dir(&ports).unwrap() {
        let file = pack
            .unwrap()
            .path()
            .join("shaders")
            .join("core-mods")
            .join("XE Mod Water.wgsl");
        if !file.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&file).unwrap();
        let mods = CoreMods::of_files(&[("Water.wgsl", &text)], &[], &PLANE_HOMES, &[]);
        assert!(mods.uses(ModFile::Water), "{}: {:?}", file.display(), mods.report());
        checked.push(file);
    }
    // Enhanced Water Shader and Pixel Shader Style Water at least.
    assert!(checked.len() >= 2, "{checked:?}");
}

/// The grass with the built-in shadow hooks, as the home of the grass hooks.
fn grass_home(hooks: &str) -> Result<(), String> {
    crate::renderer::shader_check::check(
        "grass",
        &super::super::statics::grass_source(&CoreMods::built_in().draw_hooks(), hooks),
    )
    .map(|_| ())
}

const GRASS_HOMES: [Home; 1] = [Home {
    name: "grass",
    check: grass_home,
}];

/// The grass file of the pack `ports/Remiros Groundcover - wgpu shaders`.
fn pack_grass_file() -> String {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("ports")
        .join("Remiros Groundcover - wgpu shaders")
        .join("shaders")
        .join("core-mods")
        .join("XE Mod Grass.wgsl");
    std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

#[test]
fn the_grass_file_of_the_pack_is_used() {
    let text = pack_grass_file();
    let mods = CoreMods::of_files_with_grass(&[("Grass.wgsl", &text)], &GRASS_HOMES);
    assert!(mods.uses(ModFile::Grass), "{:?}", mods.report());
    assert!(
        mods.report()
            .iter()
            .any(|line| line.contains("XE Mod Grass.wgsl (grass_sink, grass_sway, grass_light)")),
        "{:?}",
        mods.report()
    );
    // Every hook is the file's: no built-in joins the grass.
    assert_eq!(mods.hooks(ModFile::Grass), text);
    assert_eq!(mods.used_files(), ["XE Mod Grass.wgsl"]);
}

#[test]
fn without_a_grass_file_the_grass_takes_the_built_ins() {
    grass_home(CoreMods::built_in().hooks(ModFile::Grass)).unwrap();
    let mods = CoreMods::of_files_with_grass(&[], &GRASS_HOMES);
    assert!(!mods.uses(ModFile::Grass));
    assert!(mods.used_files().is_empty());
    // A file with a wrong signature is dropped with its reason, and the built-ins stay.
    let broken = format!("{}fn grass_sway(moved: vec2f) -> vec2f {{ return moved; }}\n", header_line());
    let mods = CoreMods::of_files_with_grass(&[("Grass.wgsl", &broken)], &GRASS_HOMES);
    assert!(!mods.uses(ModFile::Grass));
    assert_eq!(mods.hooks(ModFile::Grass), CoreMods::built_in().hooks(ModFile::Grass));
    assert!(
        mods.report().iter().any(
            |line| line.starts_with("core mod: XE Mod Grass.wgsl: the hook `grass_sway` takes")
                && line.ends_with("; the built-in grass is used")
        ),
        "{:?}",
        mods.report()
    );
}

/// The pass of the sea caustics, as the home of the caustics hooks.
fn caustics_home(hooks: &str) -> Result<(), String> {
    crate::renderer::shader_check::check(CAUSTICS_HOME, &super::super::caustics::shader(hooks)).map(|_| ())
}

const CAUSTICS_HOMES: [Home; 1] = [Home {
    name: CAUSTICS_HOME,
    check: caustics_home,
}];

/// The caustics file of the pack `ports/zesterer's shader ports - wgpu shaders`.
fn pack_caustics_file() -> String {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("ports")
        .join("zesterer's shader ports - wgpu shaders")
        .join("shaders")
        .join("core-mods")
        .join("XE Mod Caustics.wgsl");
    std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

/// Without a file the pass takes the built-ins and the session has no caustics hook; a copy
/// of the built-ins as a file is used, with every hook its own.
#[test]
fn a_caustics_file_gives_the_caustics_hooks() {
    caustics_home(CoreMods::built_in().hooks(ModFile::Caustics)).unwrap();
    let mods = CoreMods::of_files_with_caustics(&[], &CAUSTICS_HOMES);
    assert!(!mods.uses(ModFile::Caustics));
    assert!(!Shared::new(mods, BuildMarkers::default()).uses(ModFile::Caustics));

    let copy = format!("{}{CAUSTICS_FACTOR}{CAUSTICS_REACH}", header_line());
    let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &copy)], &CAUSTICS_HOMES);
    assert!(mods.uses(ModFile::Caustics), "{:?}", mods.report());
    assert_eq!(mods.hooks(ModFile::Caustics), copy);
    assert!(
        mods.report()
            .iter()
            .any(|line| line.contains("XE Mod Caustics.wgsl (caustics_factor, caustics_reach)")),
        "{:?}",
        mods.report()
    );
    assert_eq!(mods.used_files(), ["XE Mod Caustics.wgsl"]);
    assert!(!ModFile::Caustics.in_world());
    assert!(Shared::new(mods, BuildMarkers::default()).uses(ModFile::Caustics));
}

/// A hook can read the wave texture in a branch and call each function of the library; a
/// file with a wrong signature is dropped with its reason, and the built-ins stay.
#[test]
fn a_caustics_hook_has_the_library_and_a_wrong_one_drops() {
    let file = format!(
        "{}fn caustics_factor(p: CausticsPixel) -> vec3f {{\n    var light = vec3f(1.0 + p.caustics);\n    if p.under.z > -10.0 {{\n        light += caustics_wave(vec3f(p.under.xy / 1104.0, caustics_time())).rgb * caustics_strength() * caustics_sun_visibility();\n    }}\n    return light + caustics_sun_direction() * 0.0 + caustics_eye() * 0.0 + vec3f(caustics_level() * 0.0 + p.distance * 0.0 + p.fade * 0.0);\n}}\n",
        header_line()
    );
    let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &file)], &CAUSTICS_HOMES);
    assert!(mods.uses(ModFile::Caustics), "{:?}", mods.report());
    // The other hook is the built-in.
    assert!(mods.hooks(ModFile::Caustics).starts_with(CAUSTICS_REACH));

    let broken = format!("{}fn caustics_reach(level: f32) -> f32 {{ return level; }}\n", header_line());
    let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &broken)], &CAUSTICS_HOMES);
    assert!(!mods.uses(ModFile::Caustics));
    assert_eq!(mods.hooks(ModFile::Caustics), CoreMods::built_in().hooks(ModFile::Caustics));
    assert!(
        mods.report().iter().any(
            |line| line.starts_with("core mod: XE Mod Caustics.wgsl: the hook `caustics_reach` takes")
                && line.ends_with("; the built-in caustics are used")
        ),
        "{:?}",
        mods.report()
    );
}

/// The sample file of the mod authors' page (docs/core-mods.md, the caustics hooks): the
/// `wgsl` block of the section that starts with the header.
#[test]
fn the_caustics_sample_of_the_page_is_used() {
    let page = include_str!("../../../../docs/core-mods.md");
    let section = &page[page.find("## The caustics hooks").expect("the section")..];
    let section = &section[..section[3..].find("\n## ").expect("the next section")];
    // The page's lines end in CRLF in a checkout with Windows line ends.
    let start = section.find("//! interface").expect("the sample");
    let sample = section[start..][..section[start..].find("```").expect("the end of the sample")].replace("\r\n", "\n");
    let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &sample)], &CAUSTICS_HOMES);
    assert!(mods.uses(ModFile::Caustics), "{:?}", mods.report());
}

#[test]
fn the_caustics_file_of_the_pack_is_used() {
    let text = pack_caustics_file();
    let mods = CoreMods::of_files_with_caustics(&[("Caustics.wgsl", &text)], &CAUSTICS_HOMES);
    assert!(mods.uses(ModFile::Caustics), "{:?}", mods.report());
    assert!(
        mods.report()
            .iter()
            .any(|line| line.contains("XE Mod Caustics.wgsl (caustics_factor, caustics_reach)")),
        "{:?}",
        mods.report()
    );
    assert_eq!(mods.hooks(ModFile::Caustics), text);
}

#[test]
fn the_record_of_the_last_start_takes_the_core_mods() {
    let start = "# The last start.\r\nrenderer = \"wgpu\"\r\nreason = \"\"\r\n";
    let once = record_core_mods(start, "\"XE Mod Grass.wgsl\"");
    assert_eq!(
        once,
        "# The last start.\r\nrenderer = \"wgpu\"\r\nreason = \"\"\r\ncore_mods = [\"XE Mod Grass.wgsl\"]\r\n"
    );
    // A reload writes the line again, in place of the old one.
    assert_eq!(
        record_core_mods(&once, ""),
        "# The last start.\r\nrenderer = \"wgpu\"\r\nreason = \"\"\r\ncore_mods = []\r\n"
    );

    let folder = std::env::temp_dir().join(format!("core-mod-last-start-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(LAST_START_FILE);
    // No record of d3d8.dll: no file is made.
    CoreMods::built_in().record_last_start(&folder);
    assert!(!path.exists());
    std::fs::write(&path, start).unwrap();
    let text = pack_grass_file();
    CoreMods::of_files_with_grass(&[("Grass.wgsl", &text)], &GRASS_HOMES).record_last_start(&folder);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), once);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&folder).unwrap();
}

#[test]
fn a_water_vertex_can_call_the_functions_for_both_stages() {
    let file = vertex_file(
        "    let fog = fog_water(vec3f(0.0, 0.0, -1.0), 100.0).a * water_near_fog(100.0);\n    let wave = wave_level_at(vec3f(start.xy, water_time())).a;\n    let deep = deep_color(vec4f(0.0), sky_color(vec3f(0.0, 0.0, 1.0))).r + transmission(vec3f(1.0), 1.0).g;\n    out.world = vec3f(start.xy, water_level() + fog + wave + deep + water_wave_height() + f32(water_dynamic_waves()));\n    out.texcoords = vec4f(start.xy, start.xy) + vec4f(water_wind(), water_eye().xy);\n",
    );
    let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &[], &PLANE_HOMES, &[]);
    assert!(mods.uses(ModFile::Water), "{:?}", mods.report());
}

#[test]
fn a_water_vertex_that_reads_a_pixel_function_drops_the_file() {
    for (call, reason) in [
        // A read with the derivatives of the pixel: naga refuses it at the vertex stage.
        ("picture_at(start.xy).r", "forbidden at this stage"),
        ("ground_distance_at(start.xy)", "which only the pixels have"),
        ("reflection_at(start.xy, 1.0, 1.0).r", "which only the pixels have"),
        ("ripples_on(start.xy, start.xy, start.xy).x", "which only the pixels have"),
        ("wave_at(start).a", "forbidden at this stage"),
    ] {
        let file = vertex_file(&format!("    out.world = start + vec3f(0.0, 0.0, {call});\n"));
        let mods = CoreMods::of_files(&[("Water.wgsl", &file)], &[], &PLANE_HOMES, &[]);
        assert!(!mods.uses(ModFile::Water), "{call}");
        assert_eq!(
            mods.hooks(ModFile::Water),
            CoreMods::built_in().hooks(ModFile::Water),
            "{call}"
        );
        assert!(
            mods.report().iter().any(|line| line
                .starts_with("core mod: XE Mod Water.wgsl: the water plane fails with it: ")
                && line.contains(reason)
                && line.ends_with("; the built-in water is used")),
            "{call}: {:?}",
            mods.report()
        );
    }
}

/// The rows of `UNITS` are in the order of [`ModFile`]: each unit's file has its key, and the
/// label starts with the file.
#[test]
fn each_unit_has_its_row() {
    assert_eq!(ModFile::ALL.map(|file| file as usize), [0, 1, 2, 3, 4, 5, 6]);
    for file in ModFile::ALL {
        assert_eq!(file.file_name(), format!("XE Mod {}.wgsl", file.key()));
        assert!(file.label().starts_with(file.file_name()), "{}", file.label());
    }
}

/// The homes of the lighting hooks, as the renderer gives them.
fn lighting_mods(file: &str) -> CoreMods {
    CoreMods::of_files_with_homes(
        &[("Lighting.wgsl", file)],
        Homes::default().with(ModFile::Lighting, &super::super::lighting_homes()),
    )
}

/// The built-in lighting hooks are valid in each home, and the struct and the library that a
/// file is checked with are those of the core file.
#[test]
fn the_lighting_interface_is_the_core_file_s() {
    for home in super::super::lighting_homes() {
        (home.check)(CoreMods::built_in().hooks(ModFile::Lighting)).unwrap_or_else(|e| panic!("{}: {e}", home.name));
    }
    let lights = light_functions();
    assert!(lights.contains(LIGHTING_INTERFACE.trim()), "the struct of the interface");
    assert_eq!(library_differences(LIGHTING_LIBRARY, lights), Vec::<String>::new());
}

/// Each lighting hook reaches the shaders that the interface names, one time in each, and the
/// other hooks of the file stay built in.
#[test]
fn a_lighting_hook_joins_each_of_its_homes() {
    let text = format!(
        "{}fn point_light_falloff(terms: vec3f, distance: f32, end_inverse: f32) -> f32 {{\n    \
         return mod_half() * light_falloff(terms, distance, distance * distance) * light_end_fade(distance, end_inverse);\n}}\n\
         fn mod_half() -> f32 {{ return 0.5; }}\n",
        header_line()
    );
    let mods = lighting_mods(&text);
    assert!(mods.uses(ModFile::Lighting), "{:?}", mods.report());
    let hooks = mods.hooks(ModFile::Lighting);
    let draw = mods.draw_hooks();
    for (name, source) in [
        ("land", super::super::land_source(hooks)),
        ("statics", super::super::statics::shader_source(hooks)),
        (
            "grass",
            super::super::statics::grass_source(&draw, mods.hooks(ModFile::Grass)),
        ),
        ("volume", super::super::water::volume_source(&draw, &PoolHooks::default())),
        ("world", super::super::draw_shader_text(&draw, None)),
    ] {
        assert_eq!(source.matches("fn mod_half(").count(), 1, "{name}");
        for hook in LIGHTING_HOOKS.iter() {
            assert_eq!(
                source.matches(&format!("fn {}(", hook.name)).count(),
                1,
                "{name}: {}",
                hook.name
            );
        }
    }
}

/// A lighting file with a wrong signature, or one that no home compiles, is dropped alone with
/// its reason.
#[test]
fn a_broken_lighting_file_is_dropped_alone() {
    for body in [
        "fn sun_shadow_color(color: vec3f, shadow: f32) -> vec3f { return color; }\n",
        "fn sun_shadow_color(color: vec3f, shadow: f32, tint: vec3f) -> vec3f { return grass_light(1.0, 1.0, 1.0) * color; }\n",
    ] {
        let mods = lighting_mods(&format!("{}{body}", header_line()));
        assert!(!mods.uses(ModFile::Lighting), "{body}");
        assert_eq!(mods.draw_hooks(), CoreMods::built_in().draw_hooks());
        assert!(
            mods.report()
                .iter()
                .any(|line| line.starts_with("core mod: XE Mod Lighting.wgsl: ")
                    && line.ends_with("; the built-in lighting is used")),
            "{:?}",
            mods.report()
        );
    }
}

/// The world shader takes the alpha of a mod's `material_color` for that of the material, unless the
/// file says that it changes it; the constant is in the text one time.
#[test]
fn a_lighting_file_says_when_it_changes_the_alpha() {
    let hook = "fn material_color(p: MaterialPixel) -> vec4f { return vec4f(p.diffuse_light, p.alpha * 0.5); }\n";
    for (line, keeps) in [("", true), ("//! changes_alpha: material_color\n", false)] {
        let mods = lighting_mods(&format!("{}{line}{hook}", header_line()));
        assert!(mods.uses(ModFile::Lighting), "{:?}", mods.report());
        let world = super::super::draw_shader_text(&mods.draw_hooks(), None);
        assert_eq!(world.matches("const MGE_XE_SHADE_KEEPS_ALPHA: bool = ").count(), 1);
        assert!(world.contains(&format!("const MGE_XE_SHADE_KEEPS_ALPHA: bool = {keeps};")));
    }
    let wrong = lighting_mods(&format!("{}//! changes_alpha: sun_shadow_color\n{hook}", header_line()));
    assert!(!wrong.uses(ModFile::Lighting));
}

/// The sample of the mod authors' page (docs/core-mods.md, the lighting hooks) is a file that
/// each home takes, with the three hooks.
#[test]
fn the_lighting_sample_of_the_page_is_used() {
    let page = include_str!("../../../../docs/core-mods.md").replace('\r', "");
    let section = &page[page.find("## The lighting hooks").expect("the section")..];
    let block = &section[section.find("```wgsl\n").expect("the sample") + 8..];
    let mods = lighting_mods(&block[..block.find("```").expect("the end of the sample")]);
    assert!(mods.uses(ModFile::Lighting), "{:?}", mods.report());
    assert!(
        mods.report()
            .iter()
            .any(|line| line.contains("XE Mod Lighting.wgsl (point_light_falloff, material_color, sun_shadow_color)")),
        "{:?}",
        mods.report()
    );
}

/// The files of `files` with the homes that the renderer gives the water and the caustics.
fn sea_mods(files: &[(&str, &str)]) -> CoreMods {
    CoreMods::of_files_with_homes(
        files,
        Homes::default()
            .with(ModFile::Water, &super::super::water_homes())
            .with(ModFile::Caustics, &super::super::caustics_homes())
            .with_pool(super::super::water::pool_check),
    )
}

/// The line of the report on the water volumes for `file`.
fn pool_line<'a>(mods: &'a CoreMods, file: &str) -> &'a str {
    let start = format!("core mod: {file}: the ");
    mods.report()
        .iter()
        .find(|line| line.starts_with(&start) && line.contains("water volumes"))
        .unwrap_or_else(|| panic!("no line for {file}: {:?}", mods.report()))
}

fn pack_water_files() -> Vec<String> {
    ["Enhanced Water Shader", "Pixel Shader Style Water for MGE XE"]
        .map(|pack| {
            let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../ports")
                .join(format!("{pack} - wgpu shaders/shaders/core-mods/XE Mod Water.wgsl"));
            std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
        })
        .to_vec()
}

/// The sea mods of the packs also give their ripples and their caustics to the standard look of
/// the water volumes, together in one shader.
#[test]
fn the_sea_mods_of_the_packs_join_the_water_volumes() {
    let caustics = pack_caustics_file();
    for water in pack_water_files() {
        let mods = sea_mods(&[("Water.wgsl", &water), ("Caustics.wgsl", &caustics)]);
        assert_eq!(
            pool_line(&mods, "XE Mod Water.wgsl"),
            "core mod: XE Mod Water.wgsl: the standard look of the water volumes takes its water_normal"
        );
        assert_eq!(
            pool_line(&mods, "XE Mod Caustics.wgsl"),
            "core mod: XE Mod Caustics.wgsl: the standard look of the water volumes takes its caustics_factor"
        );
        let pool = mods.pool_hooks();
        assert_eq!(pool.water.as_deref(), Some(mods.hooks(ModFile::Water)));
        assert_eq!(pool.caustics.as_deref(), Some(mods.hooks(ModFile::Caustics)));
        let source = super::super::water::volume_source(&mods.draw_hooks(), pool);
        assert_eq!(source.matches("fn water_normal(").count(), 1);
        assert!(
            !source.contains(super::super::water::water_normal()),
            "not the built-in normal"
        );
    }
}

/// A sea mod that a pool cannot take stays in the sea, and the log gives the reason: no hook for
/// the pool, a normal that reads the reflection, and a helper with the name of one of the other
/// file.
#[test]
fn a_pool_that_cannot_take_a_sea_mod_leaves_it_in_the_sea() {
    let water = |body: &str| {
        format!(
            "{}fn water_normal(texcoords: vec4f, distance: f32, world_xy: vec2f) -> vec3f {{\n    return {body};\n}}\n",
            header_line()
        )
    };
    let mods = sea_mods(&[("Water.wgsl", &marker_water_file())]);
    assert!(mods.uses(ModFile::Water) && mods.pool_hooks().water.is_none());
    assert_eq!(
        pool_line(&mods, "XE Mod Water.wgsl"),
        "core mod: XE Mod Water.wgsl: the water volumes keep the built-in ripples: the file has no water_normal"
    );

    let reads = water("normalize(vec3f(reflection_at(texcoords.xy, distance, 1.0).rg, 1.0))");
    let mods = sea_mods(&[("Water.wgsl", &reads)]);
    assert!(mods.uses(ModFile::Water) && mods.pool_hooks().water.is_none());
    assert!(pool_line(&mods, "XE Mod Water.wgsl").contains("it reads the reflection of the sea"));

    let helper = "fn mod_same() -> f32 { return 1.0; }\n";
    let water = water("vec3f(0.0, 0.0, mod_same())") + helper;
    let caustics = format!(
        "{}fn caustics_factor(p: CausticsPixel) -> vec3f {{ return vec3f(mod_same()); }}\n{helper}",
        header_line()
    );
    let mods = sea_mods(&[("Water.wgsl", &water), ("Caustics.wgsl", &caustics)]);
    assert!(mods.uses(ModFile::Water) && mods.uses(ModFile::Caustics));
    assert!(mods.pool_hooks().water.is_some() && mods.pool_hooks().caustics.is_none());
    assert!(pool_line(&mods, "XE Mod Caustics.wgsl").contains("the water volumes keep the built-in caustics: "));
    // Without the water file the caustics have the pool for themselves.
    assert!(mods.without(ModFile::Water).pool_hooks().caustics.is_some());
}

/// A fault of the device with the hooks of the sea mods takes them out of the water volumes only:
/// the session keeps the files, also when it drops another file later. Needs a GPU:
/// `cargo test -p mgeHost64 -- --ignored pool_build --test-threads=1`.
#[test]
#[ignore = "needs a GPU"]
fn pool_build_a_fault_leaves_the_mod_in_the_sea() {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
    let (device, _queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let water = pack_water_files().remove(0);
    let module = |text: &str| {
        device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("test pool"),
            source: wgpu::ShaderSource::Wgsl(text.into()),
        })
    };
    let session = || Shared::new(sea_mods(&[("Water.wgsl", &water)]), BuildMarkers::default());

    let shared = session();
    assert!(shared.pool_build(&device, |_, _| module("fn f() {}")).is_some());
    assert!(shared.pool_hooks().water.is_some() && shared.problems().is_empty());

    assert!(shared.pool_build(&device, |_, _| module("not a shader")).is_none());
    assert_eq!(shared.pool_hooks(), PoolHooks::default());
    assert!(shared.uses(ModFile::Water));
    assert!(shared.problems()[0].contains("the water volumes failed with it on the device"));
    assert_eq!(
        shared.session().mods.without(ModFile::Caustics).pool_hooks(),
        &PoolHooks::default()
    );
    // The pool has no hooks of mods now: nothing to build.
    assert!(shared.pool_build(&device, |_, _| ()).is_none());
}
