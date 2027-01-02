mod auto_distances;
mod bindings;
mod document;
pub mod ffi;
pub mod post_header;
pub mod post_options;
pub mod post_values;
mod schema;
pub mod shader_header;
mod validation;

pub use auto_distances::{AutoDistanceMode, AutoDistances};
#[cfg(feature = "contract-test")]
pub use bindings::RuntimeNumberRepr;
pub use document::{ConfigDocument, ConfigError, DEFAULT_DOCUMENT, FILE_NAME, OpenState, changed_paths};
pub use schema::*;
pub use validation::{Warning, normalize_distant_land};

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::fs;
    use std::ptr;
    use std::time::{SystemTime, UNIX_EPOCH};

    const EMPTY_MAP_LEAF: &str = "{}";

    #[test]
    fn every_vsync_interval_but_immediate_waits_for_the_screen() {
        assert!(!VSync::Immediate.waits_for_screen());
        for interval in [VSync::One, VSync::Two, VSync::Three, VSync::Four] {
            assert!(interval.waits_for_screen(), "{interval:?}");
        }
    }

    /// A file without `per_pixel_particles` reads it as false: the light of the original engine,
    /// and nothing is written into the user's file. A file that says true keeps the light for
    /// each pixel.
    #[test]
    fn a_file_without_per_pixel_particles_takes_the_engines_light() {
        let settings: Settings = toml_edit::de::from_str("[distant_land]\nper_pixel_lighting = true\n").unwrap();
        assert!(!settings.distant_land.per_pixel_particles);
        let on: Settings = toml_edit::de::from_str("[distant_land]\nper_pixel_particles = true\n").unwrap();
        assert!(on.distant_land.per_pixel_particles);
    }

    /// W811: the default document has `land_blend = false`, a file without the key reads false
    /// (the engine's base and decal), and a file that says true keeps the 4-texture blend.
    #[test]
    fn a_file_without_land_blend_keeps_the_engines_land_textures() {
        assert!(DEFAULT_DOCUMENT.contains("land_blend = false"));
        let settings: Settings = toml_edit::de::from_str("[distant_land]\nenabled = true\n").unwrap();
        assert!(!settings.distant_land.land_blend);
        let on: Settings = toml_edit::de::from_str("[distant_land]\nland_blend = true\n").unwrap();
        assert!(on.distant_land.land_blend);
    }

    #[test]
    fn template_covers_every_typed_default_entry() {
        let template: toml_edit::DocumentMut = DEFAULT_DOCUMENT.parse().unwrap();
        let defaults = toml_edit::ser::to_document(&Settings::default()).unwrap();

        let mut template_entries = Vec::new();
        let mut default_entries = Vec::new();
        collect_leaf_paths(template.as_table(), String::new(), &mut template_entries);
        collect_leaf_paths(defaults.as_table(), String::new(), &mut default_entries);
        template_entries.sort();
        default_entries.sort();

        // Compared without deserializing the template into default-filling `Settings`, so a
        // template entry the schema drops, or a schema entry the template omits, fails here.
        assert_eq!(template_entries, default_entries);

        // Empty maps are leaves too: dropping `input.remap = {}` from the template must
        // produce a mismatch, not vanish against the schema's equally empty default.
        let without_remap: toml_edit::DocumentMut = DEFAULT_DOCUMENT.replace("remap = {}", "").parse().unwrap();
        let mut without_remap_entries = Vec::new();
        collect_leaf_paths(without_remap.as_table(), String::new(), &mut without_remap_entries);
        without_remap_entries.sort();
        assert_ne!(without_remap_entries, default_entries);
    }

    /// Collects `path -> normalized value` pairs, recursing through tables and inline tables
    /// alike, treating collections as leaves, and comparing floats at f32 precision.
    fn collect_leaf_paths(table: &toml_edit::Table, prefix: String, entries: &mut Vec<(String, String)>) {
        for (key, item) in table.iter() {
            let path = format!("{prefix}{key}");
            match item {
                toml_edit::Item::Table(child) => {
                    if child.is_empty() {
                        // An empty regular table must compare against an empty inline map.
                        entries.push((path, EMPTY_MAP_LEAF.to_owned()));
                    } else {
                        collect_leaf_paths(child, format!("{path}."), entries);
                    }
                }
                toml_edit::Item::Value(value) => collect_value_leaves(value, path, entries),
                other => entries.push((path, other.to_string())),
            }
        }
    }

    fn collect_value_leaves(value: &toml_edit::Value, path: String, entries: &mut Vec<(String, String)>) {
        match value.as_inline_table() {
            Some(inline) if inline.is_empty() => {
                // An empty map contributes no members; keep it visible as a leaf so its
                // removal from the template or the schema is detected.
                entries.push((path, EMPTY_MAP_LEAF.to_owned()));
            }
            Some(inline) => {
                for (name, inner) in inline.iter() {
                    collect_value_leaves(inner, format!("{path}.{name}"), entries);
                }
            }
            None => entries.push((path, normalize_leaf(value))),
        }
    }

    fn normalize_leaf(value: &toml_edit::Value) -> String {
        match value.as_float() {
            Some(float) => {
                // f32 widening loses float spelling differences between the hand-written
                // template and the schema's serialized f32 values.
                format!("{:e}", float as f32)
            }
            // Trimming ignores decoration around the rendered value.
            None => value.to_string().trim().to_owned(),
        }
    }

    #[test]
    fn embedded_document_matches_typed_defaults() {
        let root = test_root("embedded-defaults");
        let path = root.join(FILE_NAME);
        let document = ConfigDocument::open(&path);
        assert_eq!(document.state(), OpenState::MissingDefaults);
        assert!(document.warnings().is_empty());
        assert_eq!(document.settings(), &Settings::default());
        assert_eq!(document.settings().gui.language, "auto");
    }

    /// The lines of `written` after `source`, which it must start with.
    fn added_after<'a>(written: &'a str, source: &str) -> &'a str {
        assert!(
            written.starts_with(source),
            "the save changed the file's own text:\n{written}"
        );
        &written[source.len()..]
    }

    /// The lines that set a value, without the comments and the table headers.
    fn value_lines(text: &str) -> Vec<&str> {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with('['))
            .collect()
    }

    #[test]
    fn save_of_no_change_adds_no_missing_entry() {
        let root = test_root("sparse-no-change");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        let source = format!(
            "# user header\nschema_version = {SCHEMA_VERSION}\n\n# keep gui comment\n[gui]\nlanguage = \"fr\"\n\n# keep generator comment\n[generation]\nversion = 3\nplugins = [\"Morrowind.esm\"]\n"
        );
        fs::write(&path, &source).unwrap();

        // Opening alone never writes.
        let mut document = ConfigDocument::open(&path);
        assert_eq!(fs::read(&path).unwrap(), source.as_bytes());

        // A save with no change writes the file as it is: no entry of the template comes in
        // (D284).
        document.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), source);

        // The entries that the file leaves out still load as their defaults.
        let reopened = ConfigDocument::open(&path);
        assert_eq!(reopened.settings().gui.language, "fr");
        assert_eq!(reopened.settings().render.fov, Settings::default().render.fov);
        assert_eq!(reopened.settings().distant_land.water, Settings::default().distant_land.water);
        assert!(reopened.warnings().is_empty());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn save_adds_a_changed_key_of_a_missing_table_alone_with_its_comment() {
        let root = test_root("sparse-changed-key");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        let source = format!("schema_version = {SCHEMA_VERSION}\n\n[gui]\nlanguage = \"auto\"\n");
        fs::write(&path, &source).unwrap();

        let mut document = ConfigDocument::open(&path);
        document.set_number("render.fov", 90.0).unwrap();
        document.save().unwrap();

        let written = fs::read_to_string(&path).unwrap();
        let added = added_after(&written, &source);
        assert!(added.contains("\n[render]\n"), "{written}");
        assert!(
            added.contains("# Horizontal field of view in degrees, from 5 to 150.\nfov = 90.0"),
            "{written}"
        );
        assert_eq!(value_lines(added), ["fov = 90.0"], "{written}");
        assert_eq!(ConfigDocument::open(&path).get_number("render.fov"), Some(90.0));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn save_adds_only_the_path_of_a_changed_nested_key() {
        let root = test_root("sparse-nested-key");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        let source = format!("schema_version = {SCHEMA_VERSION}\n");
        fs::write(&path, &source).unwrap();

        let mut document = ConfigDocument::open(&path);
        document.set_number("distant_land.water.caustics_intensity", 75.0).unwrap();
        document.save().unwrap();

        let written = fs::read_to_string(&path).unwrap();
        let added = added_after(&written, &source);
        // The parent table has no entry of its own, so it gets no header.
        assert!(!added.contains("[distant_land]"), "{written}");
        assert!(added.contains("[distant_land.water]"), "{written}");
        assert_eq!(value_lines(added), ["caustics_intensity = 75"], "{written}");
        assert_eq!(
            ConfigDocument::open(&path).settings().distant_land.water.caustics_intensity,
            75
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn save_appends_a_missing_table_after_the_present_ones_and_keeps_the_rest() {
        let root = test_root("sparse-missing-table");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        let start = DEFAULT_DOCUMENT.find("# Water reflections").unwrap();
        let end = DEFAULT_DOCUMENT.find("# Fog modes").unwrap();
        // The writer gives LF line endings, whatever the working tree checked out.
        let source = format!(
            "{}{}\n\n# user extension, not owned by the schema\n[user_extension]\nvalue = \"keep\"\n",
            &DEFAULT_DOCUMENT[..start],
            &DEFAULT_DOCUMENT[end..]
        )
        .replace("\r\n", "\n");
        fs::write(&path, &source).unwrap();

        // With no change, the file keeps its gap.
        let mut document = ConfigDocument::open(&path);
        document.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), source);

        // A change of one key of the missing table adds that key only, after every table.
        let mut document = ConfigDocument::open(&path);
        document.set_number("distant_land.water.caustics_intensity", 75.0).unwrap();
        document.save().unwrap();
        let written = fs::read_to_string(&path).unwrap();
        let added = added_after(&written, &source);
        assert!(
            added.contains("# Water reflections, ripples, and underwater effects."),
            "{written}"
        );
        assert!(added.contains("[distant_land.water]"), "{written}");
        assert_eq!(value_lines(added), ["caustics_intensity = 75"], "{written}");

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn save_keeps_inline_tables_and_dotted_keys() {
        let root = test_root("sparse-inline-dotted");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        let source = format!(
            "schema_version = {SCHEMA_VERSION}\n\nrender = {{ fov = 80.0 }} # keep my rendering note\n\n# keep aa\nruntime.skip_intro = true\n\n[distant_land.fog]\nabove_water_start = 3.0\n"
        );
        fs::write(&path, &source).unwrap();

        // With no change, nothing moves and nothing comes in.
        let mut document = ConfigDocument::open(&path);
        document.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), source);

        // A changed key goes into the inline table and into the dotted keys, where they are.
        let mut document = ConfigDocument::open(&path);
        document.set_number("render.fps_counter", 1.0).unwrap();
        document.set_number("runtime.menu_caching", 1.0).unwrap();
        document.save().unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(!written.contains("[render]"), "{written}");
        assert!(written.contains("render = { fov = 80.0, fps_counter = true }"), "{written}");
        assert!(written.contains("# keep my rendering note"), "{written}");
        assert!(written.contains("runtime.skip_intro = true"), "{written}");
        assert!(written.contains("runtime.menu_caching = true"), "{written}");
        assert!(!written.contains("vsync"), "{written}");
        assert!(!written.contains("[distant_land.water]"), "{written}");

        let reopened = ConfigDocument::open(&path);
        assert_eq!(reopened.settings().render.fov, 80.0);
        assert!(reopened.settings().render.fps_counter);
        assert!(reopened.settings().runtime.skip_intro);
        assert!(reopened.settings().runtime.menu_caching);
        assert_eq!(reopened.settings().distant_land.fog.above_water_start, 3.0);
        assert!(reopened.warnings().is_empty());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn changed_paths_names_each_changed_setting_by_its_path() {
        let defaults = Settings::default();
        assert_eq!(changed_paths(&defaults, &defaults).unwrap(), Vec::<String>::new());

        let mut changed = defaults.clone();
        changed.render.fov = 90.0;
        changed.distant_land.water.wave_height = 10;
        changed.shaders.chain.push("Bloom".to_owned());
        assert_eq!(
            changed_paths(&defaults, &changed).unwrap(),
            ["render.fov", "distant_land.water.wave_height", "shaders.chain"]
        );

        // A map entry counts when either side has it alone.
        let mut remapped = defaults.clone();
        remapped.input.remap.insert(30, 31);
        assert_eq!(changed_paths(&defaults, &remapped).unwrap(), ["input.remap.30"]);
        assert_eq!(changed_paths(&remapped, &defaults).unwrap(), ["input.remap.30"]);
    }

    /// W336, verdict 1073 C1: a key remap that the player clears leaves the file, in the inline
    /// form and in the table form. Otherwise the bar says all is saved, and the remap comes back
    /// at the next start. Entries outside the schema stay.
    #[test]
    fn save_removes_a_cleared_key_remap() {
        for (form, remap) in [
            ("inline", "[input]\nremap = { 30 = 31 }\n"),
            ("table", "[input.remap]\n30 = 31\n"),
        ] {
            let root = test_root(&format!("cleared-remap-{form}"));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            let source = format!("schema_version = {SCHEMA_VERSION}\n\n{remap}\n[generation]\nversion = 3\n");
            fs::write(&path, &source).unwrap();

            let mut document = ConfigDocument::open(&path);
            assert_eq!(document.settings().input.remap.len(), 1, "{form}");
            let mut settings = document.settings().clone();
            settings.input.remap.remove(&30);
            document.replace_settings(settings).unwrap();
            document.save().unwrap();

            let written = fs::read_to_string(&path).unwrap();
            assert!(
                ConfigDocument::open(&path).settings().input.remap.is_empty(),
                "{form}:\n{written}"
            );
            assert!(written.contains("[generation]\nversion = 3"), "{form}:\n{written}");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn complete_inline_tables_are_left_alone() {
        let root = test_root("completion-complete-inline");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &path,
            "schema_version = 1\n\ngraphics = { anti_aliasing = \"x4\", vsync = \"one\", borderless = false, anisotropy = \"x2\", sky_map_filter = \"area\", transparency_antialiasing = false }\n\n[gui]\nlanguage = \"auto\"\n",
        )
        .unwrap();

        let mut document = ConfigDocument::open(&path);
        document.save().unwrap();

        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("graphics = {"), "{written}");
        assert!(!written.contains("[graphics]"), "{written}");
        assert_eq!(
            ConfigDocument::open(&path).settings().graphics.anti_aliasing,
            AntiAliasing::X4
        );
        fs::remove_dir_all(root).unwrap();
    }

    /// The three shadow cast switches are on by default. Each one goes through the bindings
    /// and the file alone.
    #[test]
    fn shadow_cast_switches_round_trip_through_toml_and_bindings() {
        const KEYS: [&str; 3] = [
            "distant_land.shadows.cast_characters",
            "distant_land.shadows.cast_objects",
            "distant_land.shadows.cast_terrain",
        ];
        let root = test_root("shadow-cast-switches");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, DEFAULT_DOCUMENT).unwrap();

        let mut document = ConfigDocument::open(&path);
        for key in KEYS {
            assert_eq!(document.get_number(key), Some(1.0), "{key}");
        }

        document.set_number("distant_land.shadows.cast_objects", 0.0).unwrap();
        const DISTANCE: &str = "distant_land.shadows.actor_distance";
        assert_eq!(document.get_number(DISTANCE), Some(4000.0));
        document.set_number(DISTANCE, 1500.0).unwrap();
        document.save().unwrap();
        let reloaded = ConfigDocument::open(&path);
        let shadows = &reloaded.settings().distant_land.shadows;
        assert_eq!(shadows.actor_distance, 1500.0);
        assert!(shadows.cast_characters);
        assert!(!shadows.cast_objects);
        assert!(shadows.cast_terrain);
        assert!(shadows.enabled);

        fs::remove_dir_all(root).unwrap();
    }

    /// W563: the default document has `render.table_order = "grouped"`; "engine" reads as
    /// Engine; a value that is not known reads as the default, with a warning of its path.
    #[test]
    fn table_order_reads_its_two_values_and_defaults_one_not_known() {
        assert!(DEFAULT_DOCUMENT.contains("table_order = \"grouped\""));
        for (written, read) in [
            ("grouped", TableOrder::Grouped),
            ("engine", TableOrder::Engine),
            ("today", TableOrder::Grouped),
        ] {
            let root = test_root(&format!("table-order-{written}"));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            fs::write(
                &path,
                DEFAULT_DOCUMENT.replace("table_order = \"grouped\"", &format!("table_order = \"{written}\"")),
            )
            .unwrap();
            let document = ConfigDocument::open(&path);
            assert_eq!(
                document.settings().render.table_order,
                read,
                "written {written}: {:?}",
                document.warnings()
            );
            assert_eq!(
                document.warnings().iter().any(|warning| warning.path == "render.table_order"),
                written == "today",
                "written {written}: {:?}",
                document.warnings()
            );
            fs::remove_dir_all(root).unwrap();
        }
    }

    /// The PBR materials are off in the default document and in a file without the key, and the
    /// plugin's answer follows the key.
    #[test]
    fn pbr_materials_reads_on_and_off_and_answers_the_plugin() {
        let default_line = "pbr_materials = false";
        assert!(DEFAULT_DOCUMENT.contains(default_line));
        for (written, on) in [(default_line, false), ("pbr_materials = true", true), ("", false)] {
            let root = test_root(&format!("pbr-materials-{}", written.len()));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            fs::write(&path, DEFAULT_DOCUMENT.replace(default_line, written)).unwrap();
            let c_path = CString::new(path.to_str().unwrap()).unwrap();
            let mut document = ptr::null_mut();
            unsafe {
                ffi::open(c_path.as_ptr(), &mut document);
                assert_eq!(ffi::pbr_materials(document), on, "written {written:?}");
                ffi::close(document);
            }
            fs::remove_dir_all(root).unwrap();
        }
        assert!(!unsafe { ffi::pbr_materials(ptr::null()) });
    }

    /// The green of the spec maps is the roughness by default; a value that is not known reads as
    /// the default, with a warning of its path.
    #[test]
    fn pbr_green_reads_its_two_values_and_defaults_one_not_known() {
        let default_line = "pbr_green = \"roughness\"";
        assert!(DEFAULT_DOCUMENT.contains(default_line));
        for (written, read) in [
            ("roughness", PbrGreen::Roughness),
            ("smoothness", PbrGreen::Smoothness),
            ("gloss", PbrGreen::Roughness),
        ] {
            let root = test_root(&format!("pbr-green-{written}"));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            fs::write(
                &path,
                DEFAULT_DOCUMENT.replace(default_line, &format!("pbr_green = \"{written}\"")),
            )
            .unwrap();
            let document = ConfigDocument::open(&path);
            assert_eq!(document.settings().render.pbr_green, read, "written {written}");
            let warned = document.warnings().iter().any(|warning| warning.path == "render.pbr_green");
            assert_eq!(warned, written == "gloss", "written {written}");
            fs::remove_dir_all(root).unwrap();
        }
    }

    /// W765 and W766: the default document has `render.tone_curve = "mge"`; the other three
    /// values read as theirs; a value that is not known and a file without the key read as Mge,
    /// the first with a warning of its path.
    #[test]
    fn tone_curve_reads_its_four_values_and_defaults_one_not_known() {
        let default_line = "tone_curve = \"mge\"";
        assert!(DEFAULT_DOCUMENT.contains(default_line));
        for (written, read) in [
            (Some("mge"), ToneCurve::Mge),
            (Some("khronos_pbr_neutral"), ToneCurve::KhronosPbrNeutral),
            (Some("none"), ToneCurve::None),
            (Some("agx"), ToneCurve::Agx),
            (Some("no_such_curve"), ToneCurve::Mge),
            (None, ToneCurve::Mge),
        ] {
            let root = test_root(&format!("tone-curve-{}", written.unwrap_or("no-key")));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            let line = written.map_or(String::new(), |value| format!("tone_curve = \"{value}\""));
            fs::write(&path, DEFAULT_DOCUMENT.replace(default_line, &line)).unwrap();
            let document = ConfigDocument::open(&path);
            assert_eq!(
                document.settings().render.tone_curve,
                read,
                "written {written:?}: {:?}",
                document.warnings()
            );
            assert_eq!(
                document.warnings().iter().any(|warning| warning.path == "render.tone_curve"),
                written == Some("no_such_curve"),
                "written {written:?}: {:?}",
                document.warnings()
            );
            fs::remove_dir_all(root).unwrap();
        }
    }

    /// W770: the default document has `render.mip_budget_ms = 0.5`; 0 stays 0 (the fixed
    /// budget of blocks); a time outside 0.1 to 4.0 in the file reads as the default, with a
    /// warning of its path; a file without the key reads 0.5.
    #[test]
    fn mip_budget_ms_keeps_0_and_defaults_a_time_outside_its_range() {
        let default_line = "mip_budget_ms = 0.5";
        assert!(DEFAULT_DOCUMENT.contains(default_line));
        for (written, read, warned) in [
            (Some("0.5"), 0.5, false),
            (Some("0.1"), 0.1, false),
            (Some("4.0"), 4.0, false),
            (Some("0.0"), 0.0, false),
            (Some("0.05"), 0.5, true),
            (Some("-1.0"), 0.5, true),
            (Some("8.0"), 0.5, true),
            (None, 0.5, false),
        ] {
            let root = test_root(&format!("mip-budget-{}", written.unwrap_or("no-key")));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            let line = written.map_or(String::new(), |value| format!("mip_budget_ms = {value}"));
            fs::write(&path, DEFAULT_DOCUMENT.replace(default_line, &line)).unwrap();
            let document = ConfigDocument::open(&path);
            assert_eq!(
                document.settings().render.mip_budget_ms,
                read,
                "written {written:?}: {:?}",
                document.warnings()
            );
            assert_eq!(
                document
                    .warnings()
                    .iter()
                    .any(|warning| warning.path == "render.mip_budget_ms"),
                warned,
                "written {written:?}: {:?}",
                document.warnings()
            );
            fs::remove_dir_all(root).unwrap();
        }
    }

    /// W755: the default document has `distant_land.pbr_lights = "game"`; "bright" reads as
    /// Bright; a value that is not known reads as the default, with a warning of its path.
    #[test]
    fn pbr_lights_reads_its_two_values_and_defaults_one_not_known() {
        assert!(DEFAULT_DOCUMENT.contains("pbr_lights = \"game\""));
        for (written, read) in [
            ("game", PbrLights::Game),
            ("bright", PbrLights::Bright),
            ("dim", PbrLights::Game),
        ] {
            let root = test_root(&format!("pbr-lights-{written}"));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            fs::write(
                &path,
                DEFAULT_DOCUMENT.replace("pbr_lights = \"game\"", &format!("pbr_lights = \"{written}\"")),
            )
            .unwrap();
            let document = ConfigDocument::open(&path);
            assert_eq!(
                document.settings().distant_land.pbr_lights,
                read,
                "written {written}: {:?}",
                document.warnings()
            );
            assert_eq!(
                document
                    .warnings()
                    .iter()
                    .any(|warning| warning.path == "distant_land.pbr_lights"),
                written == "dim",
                "written {written}: {:?}",
                document.warnings()
            );
            fs::remove_dir_all(root).unwrap();
        }
    }

    /// W299: the two values of `distant_land.water.reflection_resolution` read as they are and
    /// a save keeps them. A file without the key reads "full", and a save leaves it out (D284). A
    /// value that is
    /// not known reads as "full" with a warning of its path, and a save writes "full".
    #[test]
    fn reflection_resolution_reads_and_saves_its_values_and_defaults_the_rest() {
        let default_line = "reflection_resolution = \"full\"";
        assert!(DEFAULT_DOCUMENT.contains(default_line));
        for (name, line, read, saved) in [
            ("none", "", ReflectionResolution::Full, "full"),
            ("full", default_line, ReflectionResolution::Full, "full"),
            ("half", "reflection_resolution = \"half\"", ReflectionResolution::Half, "half"),
            (
                "wrong",
                "reflection_resolution = \"eighth\"",
                ReflectionResolution::Full,
                "full",
            ),
        ] {
            let root = test_root(&format!("reflection-resolution-{name}"));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            fs::write(&path, DEFAULT_DOCUMENT.replace(default_line, line)).unwrap();

            let mut document = ConfigDocument::open(&path);
            assert_eq!(
                document.settings().distant_land.water.reflection_resolution,
                read,
                "{name}: {:?}",
                document.warnings()
            );
            assert_eq!(
                document
                    .warnings()
                    .iter()
                    .any(|warning| warning.path == "distant_land.water.reflection_resolution"),
                name == "wrong",
                "{name}: {:?}",
                document.warnings()
            );

            document.save().unwrap();
            let text = fs::read_to_string(&path).unwrap();
            if line.is_empty() {
                assert_eq!(text.matches("reflection_resolution = ").count(), 0, "{name}");
            } else {
                assert_eq!(text.matches("reflection_resolution = ").count(), 1, "{name}");
                assert!(text.contains(&format!("reflection_resolution = \"{saved}\"")), "{name}");
            }
            let reopened = ConfigDocument::open(&path);
            assert_eq!(reopened.settings().distant_land.water.reflection_resolution, read, "{name}");
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn texture_slots_keep_a_room_in_range_and_default_one_out_of_it() {
        // A value out of 256 to 1048576 (0 is automatic) is not valid in the file: the
        // default (automatic) with a warning, as for every value out of its range.
        for (written, read) in [(0u32, 0u32), (100, 0), (4096, 4096), (1_048_576, 1_048_576), (2_000_000, 0)] {
            let root = test_root(&format!("texture-slots-{written}"));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            fs::write(
                &path,
                DEFAULT_DOCUMENT.replace("renderer_texture_slots = 0", &format!("renderer_texture_slots = {written}")),
            )
            .unwrap();
            let document = ConfigDocument::open(&path);
            assert_eq!(
                document.settings().runtime.renderer_texture_slots,
                read,
                "written {written}: {:?}",
                document.warnings()
            );
            assert_eq!(
                document
                    .warnings()
                    .iter()
                    .any(|warning| warning.path == "runtime.renderer_texture_slots"),
                read != written,
                "written {written}"
            );
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn weather_clamp_warnings_carry_the_path_of_the_clamped_field() {
        let root = test_root("weather-clamp-warnings");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, DEFAULT_DOCUMENT).unwrap();
        let mut document = ConfigDocument::open(&path);

        // Each setter re-runs bounds validation and replaces the warning list, so the label
        // under test is the only warning present after its own call.
        document.set_number("distant_land.weather.blight.fog_offset", 500.0).unwrap();
        assert_eq!(
            document
                .warnings()
                .iter()
                .map(|warning| warning.path.as_str())
                .collect::<Vec<_>>(),
            ["distant_land.weather.blight.fog_offset"]
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn weather_labels_match_names() {
        // The clamp labels are spelled out at compile time, so an edit to WEATHER_NAMES that
        // does not move the table with it would silently mislabel warnings.
        let fields = [
            ("distant_land.weather", "wind"),
            ("distant_land.weather", "fog_ratio"),
            ("distant_land.weather", "fog_offset"),
        ];
        for (slot, name) in WEATHER_NAMES.iter().enumerate() {
            for (offset, (prefix, field)) in fields.iter().enumerate() {
                assert_eq!(validation::WEATHER_LABELS[slot][offset], format!("{prefix}.{name}.{field}"));
            }
        }
    }

    #[test]
    fn every_weather_binding_path_round_trips_and_neighbours_are_rejected() {
        let mut settings = Settings::default();
        let fields = [
            ("distant_land.weather", "wind"),
            ("distant_land.weather", "fog_ratio"),
            ("distant_land.weather", "fog_offset"),
        ];

        let mut expected = Vec::new();
        for (slot, name) in WEATHER_NAMES.iter().enumerate() {
            for (offset, (prefix, field)) in fields.iter().enumerate() {
                let path = format!("{prefix}.{name}.{field}");
                // Quarters are exact in f32, so the widened read back compares equal.
                let value = (slot * fields.len() + offset) as f64 / 4.0;
                settings.set_number(&path, value).unwrap();
                expected.push((path, value));
            }
        }
        assert_eq!(expected.len(), 30);
        for (path, value) in &expected {
            assert_eq!(settings.get_number(path), Some(*value), "{path}");
        }

        for path in [
            "distant_land.weather.clear.sun",
            "lighting.weather.clear.sun",
            "distant_land.weather.sunny.wind",
            "distant_land.weather.clear",
            "distant_land.weather.clear.wind.extra",
        ] {
            assert_eq!(settings.get_number(path), None, "{path}");
            assert!(settings.set_number(path, 0.0).is_err(), "{path}");
        }
    }

    #[test]
    fn enable_shaders_round_trips_through_toml_and_bindings() {
        let root = test_root("enable-shaders");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &path,
            DEFAULT_DOCUMENT.replace("enable_shaders = false", "enable_shaders = true"),
        )
        .unwrap();

        let mut document = ConfigDocument::open(&path);
        assert!(document.settings().render.enable_shaders);
        assert_eq!(document.get_number("render.enable_shaders"), Some(1.0));

        document.set_number("render.enable_shaders", 0.0).unwrap();
        document.save().unwrap();

        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("enable_shaders = false"));
        assert!(!ConfigDocument::open(&path).settings().render.enable_shaders);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn gui_language_round_trips_through_the_targeted_document_save() {
        let root = test_root("gui-language");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        let mut document = ConfigDocument::open(&path);
        let mut settings = document.settings().clone();
        settings.gui.language = "fr".into();
        document.replace_settings(settings).unwrap();
        document.save().unwrap();

        let reopened = ConfigDocument::open(&path);
        assert_eq!(reopened.settings().gui.language, "fr");
        assert!(fs::read_to_string(&path).unwrap().contains("language = \"fr\""));
        fs::remove_dir_all(root).unwrap();
    }

    /// The game menu puts a shader into the chain and takes one out; the rest of the file stays.
    #[test]
    fn a_shader_goes_into_the_chain_and_out_of_it() {
        let root = test_root("shader-chain");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &path,
            "schema_version = 1\n# my own words\n[shaders]\nchain = [\"SSAO S_A\", \"Bloom\"]\n",
        )
        .unwrap();
        let mut document = ConfigDocument::open(&path);
        assert!(document.set_shader_in_chain("CRT", true).unwrap());
        assert!(!document.set_shader_in_chain("crt", true).unwrap(), "it is there already");
        assert!(document.set_shader_in_chain("ssao s_a", false).unwrap());
        assert!(!document.set_shader_in_chain("Sunshafts", false).unwrap());
        document.save().unwrap();

        assert_eq!(ConfigDocument::open(&path).settings().shaders.chain, ["Bloom", "CRT"]);
        assert!(fs::read_to_string(&path).unwrap().contains("# my own words"));

        // A chain that d3d8.dll cannot hold is refused, and the chain stays.
        assert!(document.set_shader_in_chain(&"x".repeat(600), true).is_err());
        assert_eq!(document.settings().shaders.chain, ["Bloom", "CRT"]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn typed_gui_save_removes_unknown_owned_keys() {
        let root = test_root("preserve-gui-tooltip-speed");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &path,
            "schema_version = 1\n\n[gui]\nlanguage = \"auto\"\ntooltip_speed = 11\n",
        )
        .unwrap();

        let mut document = ConfigDocument::open(&path);
        let mut settings = document.settings().clone();
        settings.gui.language = "fr".into();
        document.replace_settings(settings).unwrap();
        document.save().unwrap();

        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("language = \"fr\""));
        assert!(!written.contains("tooltip_speed"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn targeted_updates_remove_unknown_root_scalars_but_preserve_root_tables() {
        let root = test_root("preserve");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &path,
            "schema_version = 1\nunknown = \"remove\"\n\n[render]\n# FOV comment\nfov = 80.0\n\n[extension]\nvalue = \"keep\"\n",
        )
        .unwrap();
        let mut document = ConfigDocument::open(&path);
        document.set_number("render.fov", 90.0).unwrap();
        document.save().unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(!written.contains("unknown ="));
        assert!(written.contains("[extension]"));
        assert!(written.contains("value = \"keep\""));
        assert!(written.contains("# FOV comment"));
        assert!(written.contains("fov = 90.0"));
        fs::remove_dir_all(root).unwrap();
    }

    /// W814: the 10 tables of the removed per-pixel light multipliers are retired. A load warns
    /// once about `lighting`, and the next save writes the file without it. Every other value,
    /// also one that is not the default, stays as it was.
    #[test]
    fn the_retired_lighting_tables_go_at_the_next_save_and_nothing_else_changes() {
        let root = test_root("retired-lighting");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        let defaults = DEFAULT_DOCUMENT.replace("\r\n", "\n");
        let others = defaults.replace("fov = 75.0", "fov = 90.0").replace(
            "[distant_land.weather.rain]\nwind = 0.3",
            "[distant_land.weather.rain]\nwind = 0.25",
        );
        assert_eq!(
            others.len(),
            defaults.len() + 1,
            "the test changes two values of the defaults"
        );
        let mut lighting = String::new();
        for name in WEATHER_NAMES {
            lighting.push_str(&format!("\n[lighting.weather.{name}]\nsun = 2.0\nambient = 0.5\n"));
        }
        fs::write(&path, format!("{others}{lighting}")).unwrap();

        let mut document = ConfigDocument::open(&path);
        let retired = document
            .warnings()
            .iter()
            .filter(|warning| warning.path.starts_with("lighting"))
            .map(|warning| (warning.path.as_str(), warning.message.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(retired, [("lighting", "retired, removed at the next save")]);
        let loaded = document.settings().clone();
        assert_eq!(loaded.render.fov, 90.0);
        assert_eq!(loaded.distant_land.weather.rain.wind, 0.25);

        document.save().unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(!written.contains("lighting.weather"), "{written}");
        let reopened = ConfigDocument::open(&path);
        assert!(reopened.warnings().is_empty(), "{:?}", reopened.warnings());
        assert_eq!(reopened.settings(), &loaded);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn writing_a_copy_preserves_the_source_and_live_document_state() {
        let root = test_root("write-copy");
        let path = root.join(FILE_NAME);
        let target = root.join("export.toml");
        fs::create_dir_all(&root).unwrap();
        let source = "schema_version = 1\n\n[render]\n# FOV comment\nfov = 80.0\n\n[extension]\nvalue = \"keep\"\n";
        fs::write(&path, source).unwrap();

        let mut document = ConfigDocument::open(&path);
        document.set_number("render.fov", 90.0).unwrap();
        let exported_settings = document.settings().clone();
        document.write_copy(&target, exported_settings).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        let exported = fs::read_to_string(&target).unwrap();
        assert!(exported.contains("[extension]"));
        assert!(exported.contains("# FOV comment"));
        assert!(exported.contains("fov = 90.0"));
        assert_eq!(document.get_number("render.fov"), Some(90.0));

        document.save().unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("fov = 90.0"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn structured_arrays_replace_whole_only_when_changed() {
        let root = test_root("structured-contract");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &path,
            "# root comment\nschema_version = 1\nunknown = \"keep\"\n\n[input]\n\n[[input.macros]]\nindex = 3\ntype = \"graphics\"\nfunction = 1\n# extension comment\nextension = \"entry-local\"\n",
        )
        .unwrap();
        let mut document = ConfigDocument::open(&path);

        document.set_number("render.fov", 90.0).unwrap();
        document.save().unwrap();
        let unchanged = fs::read_to_string(&path).unwrap();
        assert!(!unchanged.contains("# extension comment"));
        assert!(!unchanged.contains("extension = \"entry-local\""));

        let mut settings = document.settings().clone();
        settings.input.macros[0].function = 2;
        document.replace_settings(settings).unwrap();
        document.save().unwrap();

        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("function = 2"));
        assert!(!written.contains("# extension comment"));
        assert!(!written.contains("extension = \"entry-local\""));
        assert!(written.contains("# root comment"));
        assert!(!written.contains("unknown ="));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_values_default_locally_and_malformed_array_elements_are_discarded() {
        let root = test_root("tolerant-fields");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &path,
            r#"schema_version = 1

[render]
fov = "wide"
ui_scale = 2.0

[[input.macros]]
index = 1
type = "graphics"
function = 1

[[input.macros]]
index = "broken"
type = "graphics"
function = 2

[[input.macros]]
index = 3
type = "graphics"
function = 255

[[input.macros]]
index = 4
type = "graphics"
function = 3
"#,
        )
        .unwrap();

        let mut document = ConfigDocument::open(&path);
        assert_eq!(document.state(), OpenState::Valid);
        assert_eq!(document.settings().render.fov, Settings::default().render.fov);
        assert_eq!(document.settings().render.ui_scale, 2.0);
        assert_eq!(
            document
                .settings()
                .input
                .macros
                .iter()
                .map(|item| item.index)
                .collect::<Vec<_>>(),
            vec![1, 4]
        );
        assert!(document.warnings().iter().any(|warning| warning.path == "render.fov"));
        assert!(
            document
                .warnings()
                .iter()
                .any(|warning| warning.path.starts_with("input.macros[1]"))
        );

        document.save().unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(!written.contains("wide"));
        assert!(!written.contains("broken"));
        assert!(!written.contains("function = 255"));
        assert!(ConfigDocument::open(&path).warnings().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    /// The template with line feeds, however the working tree checked it out.
    fn template_with_line_feeds() -> String {
        DEFAULT_DOCUMENT.replace("\r\n", "\n")
    }

    /// The boxes of the wgpu renderer tell a player to change this line (W678). `mwse_disabled`
    /// ends with the same words, so the line is found from its start.
    #[test]
    fn the_changed_disabled_line_turns_mge_xe_off() {
        let template = template_with_line_feeds();
        assert_eq!(template.matches("\ndisabled = false\n").count(), 1);
        let root = test_root("disabled-changed");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, template.replace("\ndisabled = false\n", "\ndisabled = true\n")).unwrap();

        let document = ConfigDocument::open(&path);
        assert_eq!(document.state(), OpenState::Valid);
        assert!(document.warnings().is_empty());
        let mut expected = Settings::default();
        expected.runtime.disabled = true;
        assert_eq!(document.settings(), &expected);
        fs::remove_dir_all(root).unwrap();
    }

    /// Why the boxes say "change" and not "set" (W678): with a second `disabled` line, the file is
    /// not valid, MGE XE uses its defaults, and it stays on.
    #[test]
    fn a_second_disabled_line_makes_the_file_invalid_and_leaves_mge_xe_on() {
        let template = template_with_line_feeds();
        assert_eq!(template.matches("\n[runtime]\n").count(), 1);
        let root = test_root("disabled-second");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, template.replace("\n[runtime]\n", "\n[runtime]\ndisabled = true\n")).unwrap();

        let document = ConfigDocument::open(&path);
        assert_eq!(document.state(), OpenState::InvalidDefaults);
        assert!(!document.settings().runtime.disabled);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_template_names_no_direct3d_9_renderer_to_use() {
        let template = template_with_line_feeds();
        assert!(!template.contains("renderer_wgpu"));
        assert!(!template.contains("proxy_only"));
        assert!(!template.contains("to use MGE XE on Direct3D 9"));
        assert!(!template.contains("MGE XE also uses Direct3D 9"));
        assert!(!template.contains("system proxy path"));
    }

    /// The last lines of the comment of `renderer_wgpu` in a file from before W678.
    const RENDERER_COMMENT_BEFORE_W678: &str = "# Set this to false to use MGE XE on Direct3D 9. MGE XE also uses Direct3D 9 when\n\
         # numidium.exe or MWSE.dll is not in the folder of the game. A graphics card that cannot\n\
         # run the wgpu renderer stops the game with a box that gives the reason.\n";

    /// The same lines since W678.
    const RENDERER_COMMENT_OF_W678: &str = "# false has no effect: MGE XE has no Direct3D 9 renderer. When numidium.exe or\n\
         # MWSE.dll is not in the folder of the game, the game runs without MGE XE's graphics,\n\
         # and a box gives the cause. A graphics card that cannot run the wgpu renderer stops\n\
         # the game with a box that gives the reason.\n";

    /// The template as a file from before W327's part C has it: with `proxy_only` and
    /// `renderer_wgpu` at their old place.
    fn old_file(renderer_comment: &str, proxy_only: bool, renderer_wgpu: bool) -> String {
        let template = template_with_line_feeds();
        let before = "\nmwse_disabled = false\n";
        assert_eq!(template.matches(before).count(), 1);
        let keys = format!(
            "# Run only the D3D8-to-D3D9 proxy.\n\
             proxy_only = {proxy_only}\n\
             # Draw with the wgpu renderer of the helper process. MGE XE then makes no Direct3D device:\n\
             # the nirender plugin gives the game its Direct3D 8, and numidium.exe draws the picture.\n\
             {renderer_comment}\
             renderer_wgpu = {renderer_wgpu}\n"
        );
        template.replace(before, &format!("{before}{keys}"))
    }

    /// An old file gives the same settings as the template. At a save, the comment of
    /// `renderer_wgpu` goes with its key, and the comment of the next key stays.
    #[test]
    fn an_old_comment_of_renderer_wgpu_goes_with_its_key() {
        for (index, comment) in [RENDERER_COMMENT_BEFORE_W678, RENDERER_COMMENT_OF_W678]
            .into_iter()
            .enumerate()
        {
            let root = test_root(&format!("old-renderer-comment-{index}"));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            fs::write(&path, old_file(comment, false, true)).unwrap();

            let mut document = ConfigDocument::open(&path);
            assert_eq!(document.state(), OpenState::Valid);
            assert_eq!(document.settings(), &Settings::default());
            document.set_number("render.fov", 90.0).unwrap();
            document.save().unwrap();

            let written = fs::read_to_string(&path).unwrap();
            assert!(written.contains("fov = 90.0"), "{written}");
            assert!(!written.contains(comment), "{written}");
            assert!(!written.contains("false has no effect"), "{written}");
            assert!(written.contains("# The graphics API of the wgpu renderer: auto"), "{written}");
            fs::remove_dir_all(root).unwrap();
        }
    }

    /// The keys that no code read are gone. An old file with them loads, also with a value that was
    /// bad, each entry gives a warning, the other settings stay, and a save removes only them.
    #[test]
    fn an_old_file_with_the_keys_that_nothing_read_keeps_its_other_settings() {
        let root = test_root("old-unread-keys");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &path,
            format!(
                "schema_version = {SCHEMA_VERSION}\n\n[graphics]\nz_buffer_format = \"d24s8\"\nrefresh_rate = 999\nvsync = \"one\"\n\n[render]\nfog_mode = \"range_vertex\"\nindexed_skinning = false\ncamera_relative = true\nfov = 80.0\n\n[distant_land]\nnative_depth_capture = true\nnative_ppl_packets = true\ndraw_distance = 9.0\n\n[distant_land.horizon]\nculling = true\nazimuth_bins = 512\n"
            ),
        )
        .unwrap();

        let mut document = ConfigDocument::open(&path);
        assert_eq!(document.state(), OpenState::Valid);
        let mut expected = Settings::default();
        expected.graphics.vsync = VSync::One;
        expected.render.fov = 80.0;
        expected.distant_land.draw_distance = 9.0;
        assert_eq!(document.settings(), &expected);
        let gone = [
            "z_buffer_format",
            "refresh_rate",
            "fog_mode",
            "indexed_skinning",
            "camera_relative",
            "native_depth_capture",
            "native_ppl_packets",
            "horizon",
        ];
        for key in gone {
            assert!(
                document.warnings().iter().any(|warning| warning.path.contains(key)),
                "{key}: {:?}",
                document.warnings()
            );
        }

        document.set_number("render.fov", 90.0).unwrap();
        document.save().unwrap();
        let written = fs::read_to_string(&path).unwrap();
        for key in gone {
            assert!(!written.contains(key), "{key}:\n{written}");
        }
        expected.render.fov = 90.0;
        assert_eq!(ConfigDocument::open(&path).settings(), &expected);
        fs::remove_dir_all(root).unwrap();
    }

    /// The two keys of the Direct3D 9 path are gone (W327, D391). An old file with them loads, each
    /// key gives its own warning, the other settings stay, and a save removes only the two keys.
    #[test]
    fn an_old_file_with_both_direct3d9_keys_keeps_its_other_settings() {
        for (index, (proxy_only, renderer_wgpu)) in [(false, true), (true, false)].into_iter().enumerate() {
            let root = test_root(&format!("old-direct3d9-keys-{index}"));
            let path = root.join(FILE_NAME);
            fs::create_dir_all(&root).unwrap();
            let mut text = old_file(RENDERER_COMMENT_BEFORE_W678, proxy_only, renderer_wgpu);
            for (line, changed) in [
                ("\nui_scale = 1.0\n", "\nui_scale = 1.25\n"),
                ("\nskip_intro = true\n", "\nskip_intro = false\n"),
                ("\ndraw_distance = 7.0\n", "\ndraw_distance = 9.0\n"),
            ] {
                assert_eq!(text.matches(line).count(), 1, "{line}");
                text = text.replace(line, changed);
            }
            fs::write(&path, text).unwrap();
            let mut expected = Settings::default();
            expected.render.ui_scale = 1.25;
            expected.runtime.skip_intro = false;
            expected.distant_land.draw_distance = 9.0;

            let mut document = ConfigDocument::open(&path);
            assert_eq!(document.state(), OpenState::Valid);
            assert_eq!(document.settings(), &expected);
            let mut warnings: Vec<(&str, &str)> = document
                .warnings()
                .iter()
                .map(|warning| (warning.path.as_str(), warning.message.as_str()))
                .collect();
            warnings.sort_unstable();
            let ignored = "unknown key was ignored and will be removed when saved";
            assert_eq!(
                warnings,
                [("runtime.proxy_only", ignored), ("runtime.renderer_wgpu", ignored)]
            );

            document.set_number("render.fov", 90.0).unwrap();
            document.save().unwrap();
            let written = fs::read_to_string(&path).unwrap();
            assert!(!written.contains("proxy_only"), "{written}");
            assert!(!written.contains("renderer_wgpu"), "{written}");
            expected.render.fov = 90.0;
            let reopened = ConfigDocument::open(&path);
            assert!(reopened.warnings().is_empty());
            assert_eq!(reopened.settings(), &expected);
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn invalid_files_are_not_overwritten_and_external_edits_conflict() {
        let root = test_root("invalid-conflict");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, "schema_version = 1\n[render\n").unwrap();
        let malformed_bytes = fs::read(&path).unwrap();
        let mut invalid = ConfigDocument::open(&path);
        assert_eq!(invalid.state(), OpenState::InvalidDefaults);
        assert!(matches!(invalid.save(), Err(ConfigError::WritesDisabled)));
        assert_eq!(fs::read(&path).unwrap(), malformed_bytes);

        fs::write(&path, DEFAULT_DOCUMENT).unwrap();
        let mut valid = ConfigDocument::open(&path);
        valid.set_number("render.fov", 91.0).unwrap();
        let external = format!("{DEFAULT_DOCUMENT}\nexternal = true\n");
        fs::write(&path, &external).unwrap();
        assert!(matches!(valid.save(), Err(ConfigError::RevisionConflict)));
        assert_eq!(fs::read_to_string(&path).unwrap(), external);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_utf8_is_blocked_but_newer_schema_is_normalized() {
        let root = test_root("invalid-documents");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();

        let invalid_utf8 = [0xff, 0xfe, 0xfd];
        fs::write(&path, invalid_utf8).unwrap();
        let mut document = ConfigDocument::open(&path);
        assert_eq!(document.state(), OpenState::InvalidDefaults);
        assert!(document.diagnostic().unwrap().contains("UTF-8"));
        assert!(document.save().is_err());
        assert_eq!(fs::read(&path).unwrap(), invalid_utf8);

        let newer = "schema_version = 999\n";
        fs::write(&path, newer).unwrap();
        let mut document = ConfigDocument::open(&path);
        assert_eq!(document.state(), OpenState::Valid);
        assert!(!document.writes_disabled());
        assert!(document.warnings().iter().any(|warning| warning.path == "schema_version"));
        document.save().unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains(&format!("schema_version = {SCHEMA_VERSION}"))
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn repairing_and_reloading_an_invalid_file_reenables_saves() {
        let root = test_root("repair-reload");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, "schema_version = 1\n[render\n").unwrap();
        let mut document = ConfigDocument::open(&path);
        assert!(document.writes_disabled());

        fs::write(&path, DEFAULT_DOCUMENT).unwrap();
        document.reload().unwrap();
        assert!(!document.writes_disabled());
        document.set_number("render.fov", 88.0).unwrap();
        document.save().unwrap();
        assert_eq!(ConfigDocument::open(&path).get_number("render.fov"), Some(88.0));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_reload_leaves_live_values_and_write_policy_untouched() {
        let root = test_root("failed-reload");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, DEFAULT_DOCUMENT).unwrap();
        let mut document = ConfigDocument::open(&path);
        document.set_number("render.fov", 87.0).unwrap();

        fs::write(&path, "schema_version = 1\n[render\n").unwrap();
        assert!(document.reload().is_err());
        assert_eq!(document.get_number("render.fov"), Some(87.0));
        assert!(!document.writes_disabled());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn creation_collision_never_overwrites_the_new_file() {
        let root = test_root("creation-collision");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        let mut document = ConfigDocument::open(&path);
        assert!(document.needs_creation());

        let external = format!("{DEFAULT_DOCUMENT}\ncreated_by_gui = true\n");
        fs::write(&path, &external).unwrap();
        assert!(matches!(document.save(), Err(ConfigError::CreationCollision)));
        assert!(document.writes_disabled());
        assert_eq!(fs::read_to_string(&path).unwrap(), external);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn out_of_range_values_use_defaults_and_normalize_on_save() {
        let root = test_root("persist-clamp");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &path,
            "schema_version = 1\n\n[render]\nfov = 999.0\n\n[distant_land]\nnear_static_end = 15.0\nfar_static_end = 4.0\n",
        )
        .unwrap();
        let mut document = ConfigDocument::open(&path);
        let default = Settings::default().render.fov as f64;
        assert_eq!(document.get_number("render.fov"), Some(default));
        assert_eq!(document.settings().distant_land.near_static_end, 15.0);
        assert_eq!(document.settings().distant_land.far_static_end, 15.0);
        assert!(document.warnings().iter().any(|warning| warning.path == "render.fov"));
        document.save().unwrap();

        let written = fs::read_to_string(&path).unwrap();
        assert!(!written.contains("fov = 999.0"));
        assert!(written.contains("far_static_end = 15.0"));
        assert!(ConfigDocument::open(&path).warnings().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saved_floats_are_written_at_f32_precision() {
        let root = test_root("persist-float-precision");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        // A stale document carrying widened values a previous save produced.
        fs::write(
            &path,
            "schema_version = 2\n\n[distant_land]\nvery_far_static_end = 7.840000152587891\n\n[distant_land.fog]\nabove_water_start = 2.319999933242798\n",
        )
        .unwrap();
        let mut document = ConfigDocument::open(&path);
        // 8.0 * 0.67 is exactly 5.36 as an f32 and 5.360000133514404 as an f64.
        document
            .set_number("distant_land.far_static_end", (8.0f32 * 0.67) as f64)
            .unwrap();
        document.save().unwrap();

        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("far_static_end = 5.36"), "{written}");
        assert!(!written.contains("5.360000133514404"), "{written}");
        // Untouched keys are rewritten too, without changing the value they load as.
        assert!(written.contains("very_far_static_end = 7.84"), "{written}");
        assert!(written.contains("above_water_start = 2.32"), "{written}");

        let reloaded = ConfigDocument::open(&path);
        assert_eq!(reloaded.settings().distant_land.far_static_end, 8.0 * 0.67);
        assert_eq!(reloaded.settings().distant_land.very_far_static_end, 7.84);
        assert_eq!(reloaded.settings().distant_land.fog.above_water_start, 2.32);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn structured_input_serializes_and_renders_the_cpp_spelling() {
        let mut settings = Settings::default();
        settings.input.macros.push(MacroSettings {
            index: 3,
            kind: MacroKind::Console1,
            key_events: vec![KeyEvent { code: 41, down: true }],
            description: "console".into(),
            ..Default::default()
        });
        settings.input.triggers.push(TriggerSettings {
            index: 0,
            active: true,
            interval_ms: 250,
            keys: vec![30],
        });
        settings.input.remap.insert(30, 31);

        let encoded = toml_edit::ser::to_string(&settings).unwrap();
        let mut decoded: Settings = toml_edit::de::from_str(&encoded).unwrap();
        assert_eq!(decoded, settings);
        assert_eq!(decoded.input.render_macros(), ["M3=Console1,41,True"]);
        assert_eq!(decoded.input.render_triggers(), ["T0=True,250,30"]);
        assert_eq!(decoded.input.render_remap(), ["R30=31"]);

        decoded.input.macros.extend([
            MacroSettings {
                kind: MacroKind::Hammer1,
                keys: vec![0, u16::MAX],
                ..Default::default()
            },
            MacroSettings {
                kind: MacroKind::BeginTimer,
                timer_id: u8::MAX,
                ..Default::default()
            },
            MacroSettings {
                kind: MacroKind::Graphics,
                function: u8::MAX,
                ..Default::default()
            },
            MacroSettings {
                kind: MacroKind::Unused,
                keys: vec![u16::MAX],
                ..Default::default()
            },
        ]);
        decoded.input.triggers[0] = TriggerSettings {
            index: u8::MAX,
            active: false,
            interval_ms: u32::MAX,
            keys: vec![0, u16::MAX],
        };
        decoded.input.remap.clear();
        decoded.input.remap.extend([(0, 0), (u16::MAX, u8::MAX)]);

        let macros = decoded.input.render_macros();
        assert!(decoded.input.rendered_macro_line_lengths().eq(macros.iter().map(String::len)));
        let triggers = decoded.input.render_triggers();
        assert!(
            decoded
                .input
                .rendered_trigger_line_lengths()
                .eq(triggers.iter().map(String::len))
        );
        let remap = decoded.input.render_remap();
        assert!(decoded.input.rendered_remap_line_lengths().eq(remap.iter().map(String::len)));
    }

    #[test]
    fn structured_input_rejects_unsafe_runtime_indices() {
        let mut settings = Settings::default();
        settings.input.macros.push(MacroSettings {
            index: 2,
            kind: MacroKind::BeginTimer,
            timer_id: TRIGGER_COUNT as u8,
            ..Default::default()
        });
        assert!(validation::validate(&mut settings).is_err());

        settings.input.macros[0] = MacroSettings {
            index: 2,
            kind: MacroKind::Graphics,
            function: GRAPHICS_FUNCTION_COUNT,
            ..Default::default()
        };
        assert!(validation::validate(&mut settings).is_err());
    }

    #[test]
    fn ffi_getters_never_modify_outputs_on_failure_or_truncation() {
        let root = test_root("ffi");
        fs::create_dir_all(&root).unwrap();
        let file = root.join(FILE_NAME);
        fs::write(&file, DEFAULT_DOCUMENT.replace("chain = []", "chain = [\"Bloom\"]")).unwrap();
        let path = CString::new(file.to_string_lossy().as_bytes()).unwrap();
        let mut document = ptr::null_mut();
        let status = unsafe { ffi::open(path.as_ptr(), &mut document) };
        assert_eq!(status, ffi::FfiStatus::Ok);
        assert!(!document.is_null());

        let unknown = CString::new("unknown.path").unwrap();
        let mut number = 123.0;
        assert_eq!(
            unsafe { ffi::get_number(document, unknown.as_ptr(), &mut number) },
            ffi::FfiStatus::UnknownPath
        );
        assert_eq!(number, 123.0);

        let string_path = CString::new("render.screenshot_name").unwrap();
        let mut string_output = [b'X' as i8; 1];
        assert_eq!(
            unsafe {
                ffi::get_string(
                    document,
                    string_path.as_ptr(),
                    string_output.as_mut_ptr(),
                    string_output.len(),
                )
            },
            ffi::FfiStatus::BufferTooSmall
        );
        assert_eq!(string_output, [b'X' as i8; 1]);

        let lines_path = CString::new("shaders.chain").unwrap();
        let mut lines_output = [b'Y' as i8; 1];
        assert_eq!(
            unsafe { ffi::get_lines(document, lines_path.as_ptr(), lines_output.as_mut_ptr(), lines_output.len(),) },
            ffi::FfiStatus::BufferTooSmall
        );
        assert_eq!(lines_output, [b'Y' as i8; 1]);

        let empty_lines_path = CString::new("input.remap").unwrap();
        let mut empty_lines_output = [b'Z' as i8; 1];
        assert_eq!(
            unsafe {
                ffi::get_lines(
                    document,
                    empty_lines_path.as_ptr(),
                    empty_lines_output.as_mut_ptr(),
                    empty_lines_output.len(),
                )
            },
            ffi::FfiStatus::BufferTooSmall
        );
        assert_eq!(empty_lines_output, [b'Z' as i8; 1]);
        unsafe { ffi::close(document) };
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ffi_auto_distance_state_reads_the_setup_programs_keys() {
        let root = test_root("ffi-auto-distance-state");
        fs::create_dir_all(&root).unwrap();
        let file = root.join(FILE_NAME);
        assert_eq!(DEFAULT_DOCUMENT.matches("auto_distances = true").count(), 1);
        assert_eq!(DEFAULT_DOCUMENT.matches("auto_distance_mode = 0").count(), 1);
        let open = |text: &str| {
            fs::write(&file, text).unwrap();
            let path = CString::new(file.to_string_lossy().as_bytes()).unwrap();
            let mut document = ptr::null_mut();
            unsafe { ffi::open(path.as_ptr(), &mut document) };
            assert!(!document.is_null());
            document
        };
        let read = |document| {
            let (mut enabled, mut mode) = (99, 99);
            let status = unsafe { ffi::auto_distance_state(document, &mut enabled, &mut mode) };
            (status, enabled, mode)
        };

        // The defaults: on, by the draw distance.
        let document = open(DEFAULT_DOCUMENT);
        assert_eq!(read(document), (ffi::FfiStatus::Ok, 1, 0));

        // A null pointer gives a status and writes nothing.
        let mut untouched = 99;
        assert_eq!(
            unsafe { ffi::auto_distance_state(document, &mut untouched, ptr::null_mut()) },
            ffi::FfiStatus::InvalidArgument
        );
        assert_eq!(
            unsafe { ffi::auto_distance_state(document, ptr::null_mut(), &mut untouched) },
            ffi::FfiStatus::InvalidArgument
        );
        assert_eq!(untouched, 99);
        unsafe { ffi::close(document) };
        assert_eq!(read(ptr::null_mut()), (ffi::FfiStatus::InvalidArgument, 99, 99));

        // The file's values: off, by the fog end.
        let document = open(
            &DEFAULT_DOCUMENT
                .replace("auto_distances = true", "auto_distances = false")
                .replace("auto_distance_mode = 0", "auto_distance_mode = 2"),
        );
        assert_eq!(read(document), (ffi::FfiStatus::Ok, 0, 2));
        unsafe { ffi::close(document) };

        // A mode over 2 never reads as more than 2. The load repairs such a value before the
        // reader sees it; the reader's own bound is the guard if that changes.
        let document = open(&DEFAULT_DOCUMENT.replace("auto_distance_mode = 0", "auto_distance_mode = 7"));
        let (status, enabled, mode) = read(document);
        assert_eq!((status, enabled), (ffi::FfiStatus::Ok, 1));
        assert!(mode <= 2, "mode {mode}");
        unsafe { ffi::close(document) };
        fs::remove_dir_all(root).unwrap();
    }

    /// d3d8 reads and writes the look settings by number: a curve by its place in the list.
    #[test]
    fn the_look_settings_have_numbers() {
        let mut settings = Settings::default();
        for value in 0..4 {
            settings.set_number("render.tone_curve", f64::from(value)).unwrap();
            assert_eq!(settings.get_number("render.tone_curve"), Some(f64::from(value)));
        }
        assert_eq!(settings.render.tone_curve, ToneCurve::Agx);
        assert!(settings.set_number("render.tone_curve", 4.0).is_err());
        settings.set_number("distant_land.water.blur_contact_hardening", 0.0).unwrap();
        assert!(!settings.distant_land.water.blur_contact_hardening);
    }

    #[test]
    fn menu_setting_values_follow_the_schema() {
        use ffi::{MENU_SETTING_CUSTOM_CAMERA as CAMERA, MENU_SETTING_INTERIOR_WIND as WIND, menu_setting_value};

        // The custom camera is on for any value but 0.
        assert_eq!(menu_setting_value(CAMERA, 0.0), Some(0.0));
        assert_eq!(menu_setting_value(CAMERA, -0.0), Some(0.0));
        assert_eq!(menu_setting_value(CAMERA, 1.0), Some(1.0));
        assert_eq!(menu_setting_value(CAMERA, 0.25), Some(1.0));
        assert_eq!(menu_setting_value(CAMERA, f32::INFINITY), Some(1.0));

        // The interior grass wind stays in its schema range.
        let (min, max) = GRASS_INTERIOR_WIND_RANGE;
        assert_eq!((min, max), (0.0, 1.0));
        assert_eq!(menu_setting_value(WIND, 0.4), Some(0.4));
        assert_eq!(menu_setting_value(WIND, min), Some(min));
        assert_eq!(menu_setting_value(WIND, max), Some(max));
        assert_eq!(menu_setting_value(WIND, -0.1), Some(min));
        assert_eq!(menu_setting_value(WIND, 1.5), Some(max));
        assert_eq!(menu_setting_value(WIND, f32::NEG_INFINITY), Some(min));
        assert_eq!(menu_setting_value(WIND, f32::INFINITY), Some(max));

        // Each shadow cast switch is on for any value but 0.
        for id in [
            ffi::MENU_SETTING_SHADOW_CAST_CHARACTERS,
            ffi::MENU_SETTING_SHADOW_CAST_OBJECTS,
            ffi::MENU_SETTING_SHADOW_CAST_TERRAIN,
        ] {
            assert_eq!(menu_setting_value(id, 0.0), Some(0.0), "id {id}");
            assert_eq!(menu_setting_value(id, 1.0), Some(1.0), "id {id}");
            assert_eq!(menu_setting_value(id, 0.25), Some(1.0), "id {id}");
            assert_eq!(menu_setting_value(id, f32::NAN), None, "id {id}");
        }

        // A value that is not a number and an unknown id change nothing.
        assert_eq!(menu_setting_value(CAMERA, f32::NAN), None);
        assert_eq!(menu_setting_value(WIND, f32::NAN), None);
        // The distance of the actors' shadows, clamped to its range.
        let distance = ffi::MENU_SETTING_SHADOW_ACTOR_DISTANCE;
        assert_eq!(menu_setting_value(distance, 1500.0), Some(1500.0));
        assert_eq!(menu_setting_value(distance, -1.0), Some(0.0));
        assert_eq!(menu_setting_value(distance, 1e6), Some(8192.0));
        assert_eq!(menu_setting_value(distance, f32::NAN), None);
        // The look settings: switches, clamped numbers and the four curves.
        for id in [
            ffi::MENU_SETTING_PER_PIXEL_LIGHT_FADE,
            ffi::MENU_SETTING_DYNAMIC_RIPPLES,
            ffi::MENU_SETTING_BLUR_CONTACT_HARDENING,
            ffi::MENU_SETTING_VOLUME_SHADOWS,
            ffi::MENU_SETTING_VOLUME_POINT_LIGHTS,
            ffi::MENU_SETTING_VOLUME_CAUSTICS,
            ffi::MENU_SETTING_BLOOM_IGNORES_WEATHER,
        ] {
            assert_eq!(menu_setting_value(id, 0.0), Some(0.0), "id {id}");
            assert_eq!(menu_setting_value(id, 0.25), Some(1.0), "id {id}");
        }
        assert_eq!(
            menu_setting_value(ffi::MENU_SETTING_PER_PIXEL_LIGHT_FADE_RADIUS, 9.0),
            Some(5.0)
        );
        assert_eq!(
            menu_setting_value(ffi::MENU_SETTING_VOLUME_REFLECTION_CELLS, 100.0),
            Some(64.0)
        );
        let curve = ffi::MENU_SETTING_TONE_CURVE;
        for value in 0..4 {
            assert_eq!(menu_setting_value(curve, value as f32), Some(value as f32));
        }
        for value in [-1.0, 0.5, 4.0, f32::INFINITY, f32::NAN] {
            assert_eq!(menu_setting_value(curve, value), None, "curve {value}");
        }
        let grass = ffi::MENU_SETTING_GRASS_DISTANCE;
        assert_eq!(menu_setting_value(grass, 2.5), Some(2.5));
        assert_eq!(menu_setting_value(grass, 0.0), Some(1.0));
        assert_eq!(menu_setting_value(grass, 9.0), Some(4.0));
        assert_eq!(menu_setting_value(ffi::MENU_SETTING_GRASS_CLEARANCE, 600.0), Some(512.0));
        assert_eq!(
            menu_setting_value(ffi::MENU_SETTING_GRASS_CLEARANCE_VARIATION, 2.0),
            Some(1.0)
        );
        assert_eq!(menu_setting_value(17, 0.5), None);
        assert_eq!(menu_setting_value(u32::MAX, 0.5), None);
    }

    #[test]
    fn runtime_numeric_setters_reject_unrepresentable_values() {
        let mut settings = Settings::default();

        assert!(settings.set_number("graphics.anti_aliasing", 256.0).is_err());
        assert!(settings.set_number("distant_land.shadows.map_resolution", -1.0).is_err());
        assert!(settings.set_number("render.window_align_x", i32::MAX as f64 + 1.0).is_err());
        assert!(settings.set_number("render.enable_shaders", 0.5).is_err());
        assert!(settings.set_number("render.fov", f64::NAN).is_err());
        assert!(settings.set_number("render.fov", f64::INFINITY).is_err());
        assert!(settings.set_number("render.fov", f64::MAX).is_err());
    }

    #[test]
    fn validation_rejects_non_finite_floats() {
        let mut settings = Settings::default();
        settings.render.fov = f32::NAN;

        assert_eq!(
            super::validation::validate(&mut settings).unwrap_err().to_string(),
            "render.fov must be finite"
        );
    }

    #[test]
    fn validation_normalizes_distant_land_relationships() {
        let mut settings = Settings::default();
        let distant = &mut settings.distant_land;
        distant.draw_distance = 20.0;
        distant.near_static_end = 15.0;
        distant.far_static_end = 4.0;
        distant.very_far_static_end = 5.0;
        distant.far_static_min_size = 900.0;
        distant.very_far_static_min_size = 300.0;
        distant.fog.above_water_start = 40.0;
        distant.fog.above_water_end = 250.0;
        distant.fog.below_water_start = 8.0;
        distant.fog.below_water_end = 100.0;
        distant.fog.interior_start = 30.0;
        distant.fog.interior_end = 10.0;

        let warnings = super::validation::validate(&mut settings).unwrap();
        let distant = &settings.distant_land;
        assert_eq!(distant.far_static_end, 15.0);
        assert_eq!(distant.very_far_static_end, 15.0);
        assert_eq!(distant.very_far_static_min_size, 900.0);
        // Both above/below fog ends are capped at the draw distance, which then
        // leaves both starts inverted.
        assert_eq!(distant.fog.above_water_end, 20.0);
        assert_eq!(distant.fog.below_water_end, 20.0);
        assert_eq!(distant.fog.above_water_start, 19.9);
        assert_eq!(distant.fog.below_water_start, 8.0);
        assert_eq!(distant.fog.interior_start, 9.9);
        assert!(
            warnings
                .iter()
                .any(|warning| warning.path == "distant_land.very_far_static_end"),
            "relationship corrections are reported like clamps: {warnings:?}"
        );
    }

    #[test]
    fn coherent_distant_land_distances_are_left_alone() {
        let mut settings = Settings::default();
        let before = settings.distant_land.clone();

        let warnings = super::validation::validate(&mut settings).unwrap();
        assert_eq!(settings.distant_land, before);
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn incremental_writes_do_not_apply_cross_field_normalization() {
        let root = test_root("incremental-writes");
        let path = root.join(FILE_NAME);
        let mut document = ConfigDocument::open(&path);

        // A writer pushing a whole fog range outward sets the start while the
        // document still holds the old, lower end. Correcting the inversion here
        // would discard the incoming start before its end ever arrives.
        assert_eq!(document.settings().distant_land.fog.above_water_end, 5.0);
        document.set_number("distant_land.fog.above_water_start", 6.0).unwrap();
        assert_eq!(document.settings().distant_land.fog.above_water_start, 6.0);

        document.set_number("distant_land.fog.above_water_end", 12.0).unwrap();
        document.set_number("distant_land.draw_distance", 20.0).unwrap();
        let distant = &document.settings().distant_land;
        assert_eq!(distant.fog.above_water_start, 6.0);
        assert_eq!(distant.fog.above_water_end, 12.0);
    }

    #[test]
    fn obsolete_mge_ini_has_no_effect() {
        let root = test_root("ignore-ini");
        fs::create_dir_all(root.join("MGE3")).unwrap();
        fs::write(
            root.join("MGE3").join("MGE.ini"),
            b"\xff\xfe[Global Graphics]\nMGE Disabled=1\n",
        )
        .unwrap();
        let document = ConfigDocument::open(root.join(FILE_NAME));
        assert_eq!(document.state(), OpenState::MissingDefaults);
        assert!(!document.settings().runtime.disabled);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reset_preserves_generator_table_and_export_omits_it() {
        let root = test_root("generator-table-lifecycle");
        let path = root.join(FILE_NAME);
        let export = root.join("export.toml");
        fs::create_dir_all(&root).unwrap();
        let generator = "\n# keep generator comment\n[generation]\nversion = 3\nplugins = [\"Morrowind.esm\"]\n";
        fs::write(&path, format!("{DEFAULT_DOCUMENT}{generator}")).unwrap();

        let mut document = ConfigDocument::open(&path);
        document.reset_to_defaults(true);
        document.save().unwrap();
        let reset = fs::read_to_string(&path).unwrap();
        assert!(reset.contains(generator.trim()));

        document.write_copy(&export, document.settings().clone()).unwrap();
        assert!(!fs::read_to_string(export).unwrap().contains("[generation]"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn root_table_replacement_uses_live_document_save() {
        let root = test_root("generator-table-replace");
        let path = root.join(FILE_NAME);
        fs::create_dir_all(&root).unwrap();
        fs::write(&path, DEFAULT_DOCUMENT).unwrap();
        let mut document = ConfigDocument::open(&path);

        document
            .replace_root_table_from_document(
                "generation",
                "[generation]\nversion = 3\nplugins = [\"Morrowind.esm\"]\n[generation.settings]\ngrass_density = 1.0\n",
            )
            .unwrap();
        document.save().unwrap();

        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("[generation]"));
        assert!(written.contains("plugins = [\"Morrowind.esm\"]"));

        // The spliced table must land after every pre-existing table and stay contiguous.
        // A parsed replacement carries doc_position values from its own standalone parse, so
        // without a position fixup the encoder interleaves it into the front of the document.
        let headers: Vec<&str> = written.lines().map(str::trim).filter(|line| line.starts_with('[')).collect();
        let first_spliced = headers
            .iter()
            .position(|header| header.starts_with("[generation"))
            .expect("spliced table header is present");
        assert!(
            headers[first_spliced..]
                .iter()
                .all(|header| header.starts_with("[generation")),
            "spliced table is not contiguous at the end of the document: {headers:?}"
        );
        assert!(
            written.contains("\n\n[generation]\n"),
            "spliced header is not separated from the preceding table: {written}"
        );

        fs::remove_dir_all(root).unwrap();
    }

    fn test_root(label: &str) -> std::path::PathBuf {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("mge-config-{label}-{}-{unique}", std::process::id()))
    }
}
