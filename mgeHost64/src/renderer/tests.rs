//! The unit tests of the module `renderer` (W799: moved out of renderer.rs, without change but
//! the paths: `super::super` is the module `renderer`, and the files of `include_str!` are
//! one folder further up).

#[cfg(test)]
mod frame_change_tests {
    use super::super::*;

    /// A frame that took subsets of the distant statics is not steady: the subsets can need
    /// buffers (W340: after a far teleport, 29 buffers in frames that counted as steady).
    #[test]
    fn a_frame_with_an_arrival_of_distant_statics_is_changed() {
        assert_eq!(frame_change(None, false, Some(statics::ARRIVAL)), Some(statics::ARRIVAL));
    }

    /// A frame that reserved the pools of a world space (residency "all") is not steady: the
    /// pools are new buffers.
    #[test]
    fn a_frame_that_reserved_the_pools_of_distant_statics_is_changed() {
        assert_eq!(
            frame_change(None, false, Some(statics::POOLS_RESERVED)),
            Some(statics::POOLS_RESERVED)
        );
    }

    /// The null: a frame with no changing record, no load and no change of the statics is
    /// steady.
    #[test]
    fn a_frame_without_records_loads_or_arrivals_is_steady() {
        assert_eq!(frame_change(None, false, None), None);
    }

    /// The first changing record names the frame, then the load, then the statics.
    #[test]
    fn a_record_names_the_frame_before_a_load_and_a_load_before_an_arrival() {
        assert_eq!(
            frame_change(Some("extension record settings"), true, Some(statics::ARRIVAL)),
            Some("extension record settings")
        );
        assert_eq!(
            frame_change(None, true, Some(statics::ARRIVAL)),
            Some("a load of distant land")
        );
    }

    /// The baseline gate counts the frames that an arrival changed first by this name
    /// (`tools/validate_retained.py`, `OBJECTS_ARRIVAL`): a new name needs the gate too.
    #[test]
    fn the_name_of_an_arrival_is_the_one_the_gate_reads() {
        assert_eq!(statics::ARRIVAL, "an arrival of distant statics");
    }
}

#[cfg(test)]
mod handshake_tests {
    use super::super::*;

    fn hello(version: u32, format: u32, build: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&format.to_le_bytes());
        let mut text = [0u8; HELLO_BUILD_ID_BYTES];
        text[..build.len()].copy_from_slice(build.as_bytes());
        bytes.extend_from_slice(&text);
        bytes
    }

    #[test]
    fn a_hello_of_this_format_gives_the_build_of_d3d8() {
        assert_eq!(
            hello_check(&hello(1, EXTENSION_FORMAT, "MGE-XE G7 Fork v0.21.0 846ed77")).unwrap(),
            "MGE-XE G7 Fork v0.21.0 846ed77"
        );
    }

    #[test]
    fn a_hello_of_another_format_is_refused_with_both_builds_named() {
        let message = hello_check(&hello(1, EXTENSION_FORMAT + 1, "MGE-XE G7 Fork v0.22.0 abcdef0")).unwrap_err();
        assert!(
            message.contains(&format!(
                "d3d8.dll (MGE-XE G7 Fork v0.22.0 abcdef0) writes the extension format {}",
                EXTENSION_FORMAT + 1
            )),
            "{message}"
        );
        assert!(
            message.contains(&format!(
                "numidium.exe ({}, {}) reads the extension format {EXTENSION_FORMAT}",
                nirender_wgpu::BUILD_ID,
                build_id()
            )),
            "{message}"
        );
        assert!(message.contains("one archive"), "{message}");
    }

    #[test]
    fn a_short_hello_and_a_missing_hello_are_refused() {
        assert!(hello_check(&[1, 0, 0, 0]).unwrap_err().contains("too short"));
        assert!(
            hello_check(&hello(0, EXTENSION_FORMAT, "x"))
                .unwrap_err()
                .contains("a hello record of version 0")
        );
        assert!(no_hello_text().contains("d3d8.dll (a build from before the handshake) sent no hello record"));
    }

    #[test]
    fn the_extension_format_of_the_cpp_is_the_one_of_this_build() {
        let header = include_str!("../../../d3d8/cpp/mge/mgeversion.h");
        let define = header
            .lines()
            .find_map(|line| line.strip_prefix("#define MGE_EXTENSION_FORMAT "))
            .expect("mgeversion.h defines MGE_EXTENSION_FORMAT");
        assert_eq!(define.trim().parse::<u32>().unwrap(), EXTENSION_FORMAT);
    }

    #[test]
    fn an_unknown_id_is_named_once() {
        let mut seen = Vec::new();
        assert!(first_time(&mut seen, 99));
        assert!(!first_time(&mut seen, 99));
        assert!(first_time(&mut seen, 100));
    }
}

#[cfg(test)]
mod scene_light_tests {
    use super::super::*;

    // Binary fractions: the sums and products below are exact in f32.
    const SUN_COLOR: [f32; 3] = [0.75, 0.625, 0.5];
    const SUN_AMBIENT: [f32; 3] = [0.25, 0.375, 0.5];

    /// A draw with the sun on: the sun colour, and the scene's ambient sum plus the sun's
    /// ambient.
    #[test]
    fn with_a_sun_the_land_has_the_sun_and_both_ambient_parts() {
        let light = SceneLight {
            sun_direction: Some([0.0, 0.6, -0.8]),
            sun_color: SUN_COLOR,
            sun_ambient: SUN_AMBIENT,
            ambient: [0.125; 3],
        };
        let (sun_color, ambient) = light.land();
        assert_eq!(sun_color, SUN_COLOR);
        assert_eq!(ambient, [0.375, 0.5, 0.625]);
    }

    /// A draw with the sun off and no ambient light (W23, the set s2 outdoors): the land is
    /// black before the fog, as the engine's own shapes are. Before, its ambient was 1.
    #[test]
    fn without_a_sun_and_without_an_ambient_light_the_land_has_no_light() {
        let light = SceneLight {
            sun_direction: None,
            sun_color: [0.0; 3],
            sun_ambient: [0.0; 3],
            ambient: [0.0; 3],
        };
        assert_eq!(light.land(), ([0.0; 3], [0.0; 3]));
    }

    /// A draw with the sun off and an ambient light: the land has that ambient light, and no sun
    /// colour, also when the scene still has a sun colour.
    #[test]
    fn without_a_sun_the_land_has_the_ambient_light_of_the_scene_only() {
        let light = SceneLight {
            sun_direction: None,
            sun_color: SUN_COLOR,
            sun_ambient: [0.0; 3],
            ambient: [0.25, 0.5, 0.75],
        };
        assert_eq!(light.land(), ([0.0; 3], [0.25, 0.5, 0.75]));
    }

    /// The grass and the post shaders take the same ambient light as the land.
    #[test]
    fn the_ambient_light_is_the_same_for_the_land_and_the_grass() {
        let light = SceneLight {
            sun_direction: Some([0.0, 0.0, -1.0]),
            sun_color: SUN_COLOR,
            sun_ambient: SUN_AMBIENT,
            ambient: [0.125, 0.25, 0.375],
        };
        assert_eq!(light.land().1, light.ambient());
        assert_eq!(light.ambient(), [0.375, 0.625, 0.875]);
    }
}

#[cfg(test)]
mod data_place_tests {
    use super::super::*;

    #[test]
    fn the_folder_of_the_program_as_the_root_is_one_place() {
        let exe = std::env::current_exe().unwrap();
        let folder = exe.parent().unwrap();
        // The root is the folder of this program: the root's place and the program's place
        // are one.
        let places = data_places(folder, "shaders/water");
        let in_folder = places.iter().filter(|place| place.starts_with(folder)).count();
        assert_eq!(in_folder, 1, "{places:?}");
    }

    #[test]
    fn a_place_has_one_kind_of_separator() {
        // Path equality ignores the kind of separator, so the test compares the texts.
        let places = data_places(Path::new("game"), "shaders/core/XE Common.wgsl");
        let expected = ["game", "Data Files", "shaders", "core", "XE Common.wgsl"]
            .iter()
            .collect::<PathBuf>();
        assert_eq!(shown(&places[0]), shown(&expected));
    }

    #[test]
    fn a_path_for_the_log_has_no_prefix() {
        assert_eq!(
            shown(Path::new(r"\\?\D:\Mods\a\shaders\water\x.wgsl")),
            r"D:\Mods\a\shaders\water\x.wgsl"
        );
        assert_eq!(shown(Path::new("Data Files/x.wgsl")), "Data Files/x.wgsl");
    }
}

#[cfg(test)]
mod land_near_tests {
    use super::super::*;

    /// The game's own near plane (1) leaves the land's near plane at 64, as for the main view; a
    /// mirror with its near plane at 300 moves it to 300, and a nearer one (4) does not move it.
    #[test]
    fn the_land_never_starts_before_the_near_plane_of_its_view() {
        assert_eq!(land_near(1.0), NEAR - 1e-2);
        assert_eq!(land_near(4.0), NEAR - 1e-2);
        assert_eq!(land_near(300.0), 300.0);
    }

    /// A perspective projection of Direct3D has 1 at m[2][3]; an orthographic one has 0.
    #[test]
    fn an_orthographic_projection_is_not_perspective() {
        let mut perspective = [0.0f32; 16];
        perspective[11] = 1.0;
        assert!(is_perspective(&perspective));
        assert!(!is_perspective(&[0.0; 16]));
    }
}

#[cfg(test)]
mod shader_tests {
    use super::super::*;

    /// The shaders of the land compile as the device checks them: the terrain of the main
    /// view and the mirror, and the caster of the shadow map.
    #[test]
    fn the_land_shaders_are_valid() {
        let land = land_source(core_mods::CoreMods::built_in().hooks(ModFile::Lighting));
        shader_check::check("distant land", &land).unwrap();
        shader_check::assert_entry_returns_through_the_store("distant land", &land, core_files::STORED_FS);
        let shadow = land_shadow_source();
        shader_check::check("distant land shadow", &shadow).unwrap();
    }

    /// The land's shader takes no core mod (D498, test 7): its source names none of the hooks,
    /// so a core mod cannot replace a part of the lamps' haze in it.
    #[test]
    fn the_land_shader_names_no_hook() {
        let land = land_source(core_mods::CoreMods::built_in().hooks(ModFile::Lighting));
        let hooks = core_mods::hook_names();
        assert_eq!(hooks.len(), 9);
        for hook in hooks {
            assert!(!land.contains(hook), "the land's shader names the hook {hook}");
        }
    }

    /// The world shader of the host with the text of this extension compiles as the device
    /// checks it: the sky part and the draw part joined as `extension_shaders` of
    /// `nirender_wgpu` joins them, through the host's own `world_shader_source`. Both texture
    /// tiers: tier A with the binding arrays of its request, tier C with the request of every
    /// adapter.
    #[test]
    fn the_world_shader_with_the_extension_is_valid() {
        check_world_source(&core_mods::CoreMods::built_in().draw_hooks(), None).unwrap();
    }

    /// Each home of the shadow hooks takes the built-in hooks, and the world shader has each
    /// hook once.
    /// Each home of the shadow hooks gives their library with the signatures of the interface.
    #[test]
    fn the_homes_of_the_shadow_hooks_give_their_library() {
        let hooks = core_mods::CoreMods::built_in();
        for (name, source) in [
            ("world", world_source(&hooks.draw_hooks(), None)),
            (
                "grass",
                statics::grass_source(&hooks.draw_hooks(), hooks.hooks(ModFile::Grass)),
            ),
            ("water volume", water::volume_source(&hooks.draw_hooks(), &Default::default())),
        ] {
            assert_eq!(
                core_mods::library_differences(core_mods::SHADOW_LIBRARY, &source),
                Vec::<String>::new(),
                "{name}"
            );
        }
    }

    /// The interface of the clouds hook is the crate's: `CloudPixel` has the same members and
    /// `cloud_texture` the same signature in the world shader as in the stub that checks a file
    /// alone, and the world shader with a clouds hook gives the library of the interface.
    #[test]
    fn the_clouds_interface_is_the_world_shader_s() {
        use nirender_wgpu::wgpu::naga;
        let file = "//! interface: mge-xe-core 1\nfn clouds_color(p: CloudPixel) -> vec4f { return p.color * cloud_texture(p.texcoords) * sky_fog_color(p.direction); }\n";
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        let source = world_source(
            &core_mods::CoreMods::built_in().draw_hooks(),
            mods.optional_hooks(ModFile::Sky),
        );
        assert_eq!(
            core_mods::library_differences(core_mods::SKY_LIBRARY, &source),
            Vec::<String>::new()
        );
        assert_eq!(
            core_mods::library_differences(core_mods::SKY_INTERFACE, &source),
            Vec::<String>::new()
        );
        let members = |text: &str| {
            let module = naga::front::wgsl::parse_str(text).unwrap();
            module
                .types
                .iter()
                .find_map(|(_, kind)| match (&kind.inner, kind.name.as_deref()) {
                    (naga::TypeInner::Struct { members, .. }, Some("CloudPixel")) => Some(
                        members
                            .iter()
                            .map(|m| (m.name.clone(), format!("{:?}", module.types[m.ty].inner)))
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .expect("CloudPixel")
        };
        assert_eq!(members(core_mods::SKY_INTERFACE), members(&source));
    }

    /// The crate's rewrite for the stage shaders gives a text for each kind of stage key on the
    /// world shader of this helper: the crate's text joined with the sky part, the draw part and
    /// the built-in shadow hooks, alone and with the clouds hook of a Sky file, in both texture
    /// tiers and in each world variant of a debug view. The crate tests the rewrite on its own
    /// text; a part of this extension's text that the rewrite cannot take shows only here, with
    /// the kind of key, the part that refused and the count of its matches. A failed rewrite
    /// draws the same picture on the uber-shader, so no picture shows it.
    #[test]
    fn the_stage_rewrite_takes_the_world_shader_of_the_helper() {
        use nirender_wgpu::debug_lines::view_id;
        let shadow_hooks = core_mods::CoreMods::built_in();
        let file = "//! interface: mge-xe-core 1\nfn clouds_color(p: CloudPixel) -> vec4f { return p.color * cloud_texture(p.texcoords) * sky_fog_color(p.direction); }\n";
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        let clouds_hook = mods.optional_hooks(ModFile::Sky).expect("the hook of the file");
        for (name, sky_hooks) in [("no Sky file", None), ("a clouds hook", Some(clouds_hook))] {
            let tier_a = world_source(&shadow_hooks.draw_hooks(), sky_hooks);
            let tier_c = world_source_in(nirender_wgpu::TextureTier::C, &shadow_hooks.draw_hooks(), sky_hooks, None);
            for (tier, source) in [("tier a", tier_a), ("tier c", tier_c)] {
                let no_refusal = Vec::<String>::new();
                assert_eq!(nirender_wgpu::stage_rewrite_refusals(&source), no_refusal, "{name}, {tier}");
                for id in [view_id::LIGHTS, view_id::SHADOW_LAYERS, view_id::FOG] {
                    let variant = nirender_wgpu::world_variant_source(&source, id).expect("the DEBUG_VIEW line");
                    assert_eq!(
                        nirender_wgpu::stage_rewrite_refusals(&variant),
                        no_refusal,
                        "{name}, {tier}, world variant {id}"
                    );
                }
            }
        }
        // The null: the same text without the end mark of the crate's stage facts gives a refusal.
        // When the crate changes the mark, change this text with it.
        let mark = "// STAGE FACTS END";
        let whole = world_source(&shadow_hooks.draw_hooks(), None);
        assert_eq!(whole.matches(mark).count(), 1, "the mark of the crate");
        let refusals = nirender_wgpu::stage_rewrite_refusals(&whole.replace(mark, "// no mark"));
        assert!(
            refusals
                .iter()
                .any(|refusal| refusal.contains("the end mark of the stage facts")),
            "{refusals:?}"
        );
    }

    /// The draws of the sky take no sun shadow: their values hold slots 5 and 7, also for a sky
    /// draw that writes depth.
    #[test]
    fn the_sky_takes_no_sun_shadow() {
        let mut facts = nirender_wgpu::TABLE_KINDS[1];
        facts.depth_write = true;
        facts.blend_enable = false;
        facts.class = 0;
        assert!(takes_sun_shadow(&facts));
        for class in CLASS_SKY_FIRST..=CLASS_SKY_LAST {
            facts.class = class;
            assert!(!takes_sun_shadow(&facts), "class {class}");
        }
        facts.class = nirender_wgpu::stream_records::CLASS_WEATHER_PARTICLES;
        assert!(takes_sun_shadow(&facts));
    }

    /// W856: a blend by the source alpha scales the shadow with the colour, so the shadow does
    /// not take the alpha a second time. Another blend keeps it; a draw with no blend has none.
    #[test]
    fn a_blend_by_the_alpha_does_not_take_it_in_the_shadow_too() {
        let mut facts = nirender_wgpu::TABLE_KINDS[1];
        for (blend, source, takes) in [(true, 5, false), (true, 2, true), (true, 9, true), (false, 5, false)] {
            facts.blend_enable = blend;
            facts.source_blend = source;
            assert_eq!(shadow_takes_alpha(&facts), takes, "blend {blend}, source {source}");
        }
    }

    /// A Sky file joins the world shader only with its clouds hook; a file without the hook,
    /// and a file that breaks a rule, leave the clouds as the game draws them.
    #[test]
    fn a_sky_file_gives_the_clouds_hook() {
        let copy = "//! interface: mge-xe-core 1\nfn clouds_color(p: CloudPixel) -> vec4f { return p.color * cloud_texture(p.texcoords); }\n";
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", copy)], &[], &[], &sky_homes());
        let hooks = mods.optional_hooks(ModFile::Sky).expect("the hook of the file");
        let source = world_source(&core_mods::CoreMods::built_in().draw_hooks(), Some(hooks));
        assert_eq!(source.matches("fn clouds_color(").count(), 1);
        assert_eq!(source.matches("fn extension_clouds_color(").count(), 1);
        for file in [
            "//! interface: mge-xe-core 1\nfn mod_nothing() -> f32 { return 1.0; }\n",
            "//! interface: mge-xe-core 1\nfn clouds_color(p: CloudPixel) -> vec3f { return p.color.rgb; }\n",
            "//! interface: mge-xe-core 1\nfn helper(p: CloudPixel) -> vec4f { return p.color; }\n",
            "fn clouds_color(p: CloudPixel) -> vec4f { return p.color; }\n",
        ] {
            let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
            assert!(mods.optional_hooks(ModFile::Sky).is_none(), "{file}");
        }
        let plain = world_source(&core_mods::CoreMods::built_in().draw_hooks(), None);
        assert!(!plain.contains("fn clouds_color(") && !plain.contains("fn sky_time("));
    }

    /// A clouds hook may call each function of its library, and read the clouds' texture in a
    /// loop and in a branch, with constants and helpers of its own: the world shader takes it.
    #[test]
    fn a_clouds_hook_may_use_its_whole_library() {
        let file = "//! interface: mge-xe-core 1
const mod_reads: i32 = 3;
fn mod_light() -> vec3f {
    return sky_sun_color() * sky_sun_visibility() + sky_ambient_color() + sky_color_value() * 0.0 + sky_fog_far_color() * 0.0;
}
fn clouds_color(p: CloudPixel) -> vec4f {
    var sum = vec4f(0.0);
    for (var i = 0; i < mod_reads; i++) {
        sum += cloud_texture(p.texcoords + f32(i) * 0.01 * p.direction.xy + vec2f(sky_time() * 0.001));
    }
    if dot(p.direction, sky_sun_position()) > 0.9 {
        sum += cloud_texture(p.texcoords * 2.0);
    }
    let fog = sky_fog_color(p.direction);
    let light = mix(mod_light(), fog.rgb, 0.5);
    let shade = p.color.rgb * light * sum.rgb / f32(mod_reads + 1);
    return vec4f(shade + vec3f(p.pixel.x * 0.0), p.color.a * sum.a);
}
";
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        assert!(mods.optional_hooks(ModFile::Sky).is_some());
    }

    /// The sky file of the pack "Watch the Skies - wgpu shaders" (W609): its clouds hook passes the
    /// check of its home, and the world shader takes it.
    #[test]
    fn the_watch_the_skies_pack_gives_the_clouds_hook() {
        let file = include_str!("../../../ports/Watch the Skies - wgpu shaders/shaders/core-mods/XE Mod Sky.wgsl");
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        let hooks = mods.optional_hooks(ModFile::Sky).expect("the hook of the pack's file");
        let source = world_source(&core_mods::CoreMods::built_in().draw_hooks(), Some(hooks));
        assert_eq!(source.matches("fn clouds_color(").count(), 1);
        assert_eq!(source.matches("fn extension_clouds_color(").count(), 1);
    }

    /// The core mods of a Particles file, checked with the home of the particle hook.
    fn particle_mods(file: &str) -> core_mods::CoreMods {
        core_mods::CoreMods::of_files_with_particles(&[("Particles.wgsl", file)], &[], &[], &[], &particle_homes())
    }

    /// The sky file of the pack of the older Watch the Skies (W609): its clouds hook passes the
    /// check of its home, and the world shader takes it.
    #[test]
    fn the_older_watch_the_skies_pack_gives_the_clouds_hook() {
        let file = include_str!(
            "../../../ports/Watch the Skies (older, Morrowind Refreshed) - wgpu shaders/shaders/core-mods/XE Mod Sky.wgsl"
        );
        let mods = core_mods::CoreMods::of_files(&[("Sky.wgsl", file)], &[], &[], &sky_homes());
        let hooks = mods.optional_hooks(ModFile::Sky).expect("the hook of the pack's file");
        let source = world_source(&core_mods::CoreMods::built_in().draw_hooks(), Some(hooks));
        assert_eq!(source.matches("fn clouds_color(").count(), 1);
        assert_eq!(source.matches("fn extension_clouds_color(").count(), 1);
    }

    /// The sample file of the mod authors' page (docs/core-mods.md, the particle hook): the
    /// first `wgsl` block after the section's heading.
    fn particle_sample() -> &'static str {
        let page = include_str!("../../../docs/core-mods.md");
        let section = &page[page.find("## The particle hook").expect("the section")..];
        // The page's lines end in CRLF in a checkout with Windows line ends.
        let fence = &section[section.find("```wgsl").expect("the sample")..];
        let block = &fence[fence.find('\n').expect("the line of the fence") + 1..];
        &block[..block.find("```").expect("the end of the sample")]
    }

    /// The interface of the particle hook is the crate's: `ParticlePixel` has the same members and
    /// `particle_texture` and `particle_adds` the same signatures in the world shader as in the
    /// stub that checks a file alone, and the world shader with a particle hook gives the library
    /// of the interface; `particle_time` reads the slot of the frame that the frame writes.
    #[test]
    fn the_particle_interface_is_the_world_shader_s() {
        use nirender_wgpu::wgpu::naga;
        let mods = particle_mods(particle_sample());
        let hooks = mods.optional_hooks(ModFile::Particles).expect("the hook of the sample");
        let source = world_source_with_particles(&core_mods::CoreMods::built_in().draw_hooks(), None, Some(hooks));
        for interface in [core_mods::PARTICLE_LIBRARY, core_mods::PARTICLE_INTERFACE] {
            assert_eq!(core_mods::library_differences(interface, &source), Vec::<String>::new());
        }
        let members = |text: &str| {
            let module = naga::front::wgsl::parse_str(text).unwrap();
            module
                .types
                .iter()
                .find_map(|(_, kind)| match (&kind.inner, kind.name.as_deref()) {
                    (naga::TypeInner::Struct { members, .. }, Some("ParticlePixel")) => Some(
                        members
                            .iter()
                            .map(|m| (m.name.clone(), format!("{:?}", module.types[m.ty].inner)))
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .expect("ParticlePixel")
        };
        assert_eq!(members(core_mods::PARTICLE_INTERFACE), members(&source));
    }

    /// A Particles file joins the world shader only with its particle hook; a file without the
    /// hook, and a file that breaks a rule, leave the particles as the game draws them. The
    /// sample of the mod authors' page passes.
    #[test]
    fn a_particles_file_gives_the_particle_hook() {
        let copy = "//! interface: mge-xe-core 1\nfn particle_color(p: ParticlePixel) -> vec4f { return p.color; }\n";
        let mods = particle_mods(copy);
        let hooks = mods.optional_hooks(ModFile::Particles).expect("the hook of the file");
        let source = world_source_with_particles(&core_mods::CoreMods::built_in().draw_hooks(), None, Some(hooks));
        assert_eq!(source.matches("fn particle_color(").count(), 1);
        assert_eq!(source.matches("fn extension_particle_color(").count(), 1);
        assert!(source.contains("{ return particle_color(p); }"));
        for file in [
            "//! interface: mge-xe-core 1\nfn mod_nothing() -> f32 { return 1.0; }\n",
            "//! interface: mge-xe-core 1\nfn particle_color(p: ParticlePixel) -> vec3f { return p.color.rgb; }\n",
            "//! interface: mge-xe-core 1\nfn helper(p: ParticlePixel) -> vec4f { return p.color; }\n",
            "//! interface: mge-xe-core 3\nfn particle_color(p: ParticlePixel) -> vec4f { return p.color; }\n",
            "fn particle_color(p: ParticlePixel) -> vec4f { return p.color; }\n",
        ] {
            assert!(particle_mods(file).optional_hooks(ModFile::Particles).is_none(), "{file}");
        }
        let plain = world_source(&core_mods::CoreMods::built_in().draw_hooks(), None);
        assert!(!plain.contains("fn particle_color(") && !plain.contains("fn particle_time("));
        assert_eq!(
            plain.matches("fn extension_particle_color(").count(),
            1,
            "the crate's plain one"
        );
        assert!(
            particle_mods(particle_sample()).optional_hooks(ModFile::Particles).is_some(),
            "the sample"
        );
        // The replay gate's fixture, in the sibling checkout of the crate (Cargo.toml's path).
        let fixture = include_str!("../../../../nirender-plugin/tools/hook-fixtures/XE Mod Particles.wgsl");
        assert!(
            particle_mods(fixture).optional_hooks(ModFile::Particles).is_some(),
            "the gate's fixture"
        );
    }

    /// The crate's rewrite for the stage shaders takes the world shader with a particle hook, in
    /// both texture tiers.
    #[test]
    fn the_stage_rewrite_takes_the_world_shader_with_a_particle_hook() {
        let mods = particle_mods(particle_sample());
        let hooks = mods.optional_hooks(ModFile::Particles).expect("the hook of the sample");
        let shadow = core_mods::CoreMods::built_in().draw_hooks();
        let tier_a = world_source_with_particles(&shadow, None, Some(hooks));
        let tier_c = world_source_in(nirender_wgpu::TextureTier::C, &shadow, None, Some(hooks));
        for (tier, source) in [("tier a", tier_a), ("tier c", tier_c)] {
            assert_eq!(nirender_wgpu::stage_rewrite_refusals(&source), Vec::<String>::new(), "{tier}");
        }
    }

    #[test]
    fn the_homes_of_the_shadow_hooks_take_the_built_ins() {
        let hooks = core_mods::CoreMods::built_in();
        for home in shadow_homes() {
            (home.check)(hooks.hooks(ModFile::Shadow)).unwrap_or_else(|problem| panic!("{}: {problem}", home.name));
        }
        let source = world_source(&hooks.draw_hooks(), None);
        assert_eq!(source.matches("fn shadow_filter(").count(), 1);
        assert_eq!(source.matches("fn shadow_of_cascades(").count(), 1);
        assert!(!draw_shade().contains("fn shadow_filter(") && !draw_shade().contains("fn shadow_of_cascades("));
    }

    /// The cone of a spot light has one home, `nirender_wgpu::spot`: the draw part calls it in
    /// both forms of `light_terms` (the game's lights and the original lights) and once in
    /// `pbr_light_terms` (W755), and has no cone of its own, and the world shader with the draw
    /// part has the crate's text once.
    #[test]
    fn the_draw_shader_takes_the_cone_of_the_crate() {
        assert_eq!(
            draw_shade().matches("spot_cone(light, ").count(),
            3,
            "one call in each form of light_terms, one in pbr_light_terms"
        );
        assert!(!draw_shade().contains("fn spot_cone") && !draw_shade().contains("light.cone.x"));
        let source = world_source(&core_mods::CoreMods::built_in().draw_hooks(), None);
        assert_eq!(source.matches(nirender_wgpu::spot::WGSL).count(), 1);
        assert_eq!(source.matches("fn spot_cone").count(), 1);
    }

    /// W587: in the mode `world` the draw's own list skips only its point lights with an end,
    /// which come from the world's clusters; its point lights with no end (the engine's own and
    /// the world's that meet its bound) stay. The null: the skip of every point light, the text
    /// before W587, that lost the engine's lights with no end.
    #[test]
    fn the_world_mode_keeps_the_draws_lights_with_no_end() {
        assert_eq!(
            draw_shade()
                .matches("if world && light.position.w != 3.0 && light.cone.w > 0.0 {")
                .count(),
            1
        );
        assert!(!draw_shade().contains("if world && light.position.w != 3.0 {"));
    }

    /// The draw part reads each bit of `counts.w` and `light_range.w` by its name in
    /// `nirender_wgpu::draw_bits`, never by its number. The crate's PBR bit (W755) is the crate's,
    /// and the draw part reads it only through the crate's `draw_pbr`.
    #[test]
    fn the_draw_shader_reads_the_bits_by_their_names() {
        for field in ["draw.counts.w & ", "draw.light_range.w & "] {
            assert!(draw_shade().contains(field), "{field}");
            for (at, _) in draw_shade().match_indices(field) {
                let next = draw_shade()[at + field.len()..].chars().next().unwrap();
                assert!(!next.is_ascii_digit(), "{}", &draw_shade()[at..at + field.len() + 8]);
            }
        }
        assert_eq!(nirender_wgpu::draw_bits::EXTENSION_OWN & nirender_wgpu::PBR_BIT, 0);
        assert!(!draw_shade().contains("& PBR_BIT"));
        assert_eq!(draw_shade().matches("draw_pbr()").count(), 3);
    }

    /// W755 v3.4 A: "bright" divides the diffuse and the specular light of each light by pi, the
    /// sun too, as OpenMW's PBR shaders. The ambient light of a light does not take the factor.
    /// The null: the text of fa39c343, whose radiance had no factor.
    #[test]
    fn the_bright_pbr_light_divides_by_pi() {
        assert!((0.318_309_88_f32 - std::f32::consts::FRAC_1_PI).abs() < 1e-7);
        assert_eq!(
            draw_shade()
                .matches("let brdf_scale = select(1.0, 0.31830988, bright);")
                .count(),
            1
        );
        assert_eq!(
            draw_shade()
                .matches("let radiance = strength * brdf_scale * pbr_linear(colour_scale * light.diffuse.rgb);")
                .count(),
            1
        );
        assert!(!draw_shade().contains("let radiance = strength * pbr_linear("));
        assert_eq!(
            draw_shade()
                .matches("terms.a = strength * pbr_linear(light.ambient.rgb);")
                .count(),
            1
        );
    }

    /// W755 v3.4 B: on a pixel with the PBR light, the sun's shadow takes the sun's diffuse light
    /// in `extension_shade` (the test of the cascades, with the fade in the fog), and the overlay
    /// of the shadow colour does not act. The null: the text of fa39c343, whose `d` had the sun
    /// and whose overlay acted on every draw. The fade before the stages takes the crate's
    /// `clear`: the crate's fragment stage has the same line.
    #[test]
    fn the_suns_shadow_takes_the_suns_light_of_a_pbr_pixel() {
        assert_eq!(draw_shade().matches("sun_diffuse += terms.d;").count(), 1);
        assert_eq!(
            draw_shade()
                .matches("d += sun_diffuse * (1.0 - shadow_map_v * shadow_fog_fade(pixel_clear(in.fog)));")
                .count(),
            1
        );
        assert_eq!(draw_shade().matches("pbr_lit = true;").count(), 1);
        assert_eq!(draw_shade().matches("&& shadow_v > 0.0 && !pbr_lit {").count(), 1);
        assert!(!draw_shade().contains("&& shadow_v > 0.0 {"));

        let crate_shader = include_str!("../../../../nirender-plugin/host/src/shader.wgsl");
        assert_eq!(
            crate_shader
                .matches("clear = clamp((fog.y - inp.fog) / max(fog.y - fog.x, 0.0001), 0.0, 1.0);")
                .count(),
            1
        );
        assert_eq!(
            draw_shade()
                .matches("return clamp((fog.y - fog_distance) / max(fog.y - fog.x, 0.0001), 0.0, 1.0);")
                .count(),
            1
        );
    }

    /// W755 v3.5 A: the sun's specular light of a PBR pixel is multiplied by the draw's diffuse
    /// colour (the vertex colour or the material's), as its diffuse light is. The point lights'
    /// specular light does not change. The colour is clamped to 0..1 (Reviewer f603dce31, C2):
    /// with multisampling, an edge pixel reads the vertex colour outside its triangle, above 1.
    /// The null: the text of d34c9e8e, whose sun's specular light had no such colour, and of
    /// d09bf904, which had no clamp.
    #[test]
    fn the_suns_specular_light_takes_the_draws_diffuse_colour() {
        assert_eq!(
            draw_shade()
                .matches("\nfn pbr_diffuse_color(vertex_color: vec4f) -> vec3f {")
                .count(),
            1
        );
        assert_eq!(
            draw_shade()
                .matches("    return pbr_linear(clamp(color, vec3f(0.0), vec3f(1.0)));\n}")
                .count(),
            1
        );
        assert_eq!(
            draw_shade()
                .matches("pbr_sun_specular = sun_specular * pbr_diffuse_color(in.vertex_color);")
                .count(),
            1
        );
        assert!(!draw_shade().contains("pbr_sun_specular = sun_specular;"));
        assert_eq!(draw_shade().matches("pbr_specular = specular;").count(), 1);
    }

    /// The draw part has the vertex stage's colour of a draw with no lights, so the crate does
    /// not add the one that keeps the vertex colour; `extension_shade` takes that colour only for
    /// a draw that is not flat-shaded, as the crate's vertex stage calls the function. The crate
    /// tests the flat bit by one function (W530): the test holds its name and its return, not a
    /// line of the crate's code. The crate's own test holds the line of its vertex stage. A PBR
    /// draw (W755) makes its ambient light at the pixel, with the occlusion of its spec map.
    #[test]
    fn the_draw_shader_makes_the_no_lights_colour_in_the_vertex_stage() {
        assert_eq!(draw_shade().matches("fn extension_no_lights_shade(").count(), 1);
        assert_eq!(
            draw_shade()
                .matches("if no_lights && !pbr && (draw.light_range.w & FLAT_BIT) == 0u {")
                .count(),
            1
        );
        let crate_shader = include_str!("../../../../nirender-plugin/host/src/shader.wgsl");
        assert_eq!(crate_shader.matches("\nfn draw_flat() -> bool {").count(), 1);
    }

    /// Each read of a fact of a stage key in this extension's text (`draw.counts.w`,
    /// `draw.flags.x`, `draw.flags.y`, `draw.light_range.w`) goes through the crate's function
    /// in the world shader, where a stage pipeline gives the key's constant (W530). A read that
    /// stays a read of the record draws the same picture, only slower, so no picture shows it.
    #[test]
    fn the_draw_shader_reads_the_facts_of_a_stage_key_through_the_crates_functions() {
        let fields = ["counts.w", "flags.x", "flags.y", "light_range.w"];
        // The test can show a miss: the draw part reads each of the four.
        for field in fields {
            assert!(draw_shade().contains(format!("draw.{field}").as_str()), "{field}");
        }
        let world = world_source(&core_mods::CoreMods::built_in().draw_hooks(), None);
        let (_, after) = world
            .split_once("// EXTENSION TEXT BEGIN")
            .expect("the crate's line before the extension's text");
        let (extension, _) = after
            .split_once("// EXTENSION TEXT END")
            .expect("the crate's line after the extension's text");
        for field in fields {
            assert_eq!(
                extension.matches(format!("draws[record].{field}").as_str()).count(),
                0,
                "{field}"
            );
        }
    }

    /// The draw part tests a debug view if and only if the crate makes a world variant of it
    /// (`world_variant`), and it has no other test of `DEBUG_VIEW`; the one exception is the view
    /// `fog`, a variant whose test is in the crate's own shader, before `extension_finish`. The
    /// world shader with the extension compiles in each variant, in both texture tiers.
    #[test]
    fn the_draw_shader_tests_the_views_of_the_world_variants() {
        use nirender_wgpu::debug_lines::{view_id, world_variant};
        assert_eq!(world_variant(view_id::FOG), view_id::FOG);
        assert_eq!(draw_shade().matches("VIEW_FOG").count(), 0);
        let mut tests = 0;
        for (id, name) in [
            (view_id::LIGHTS, "VIEW_LIGHTS"),
            (view_id::SHADOW_LAYERS, "VIEW_SHADOW_LAYERS"),
            (view_id::SHADOW_MAP, "VIEW_SHADOW_MAP"),
            (view_id::WATER, "VIEW_WATER"),
            (view_id::POST, "VIEW_POST"),
        ] {
            let count = draw_shade().matches(&format!("DEBUG_VIEW == {name}")).count();
            assert_eq!(count != 0, world_variant(id) != view_id::NONE, "{name}");
            tests += count;
        }
        assert_eq!(draw_shade().matches("DEBUG_VIEW").count(), tests);

        let shadow = core_mods::CoreMods::built_in().draw_hooks();
        let source = world_source(&shadow, None);
        let source_c = world_source_in(nirender_wgpu::TextureTier::C, &shadow, None, None);
        let tier_a = nirender_wgpu::required_features_of(nirender_wgpu::TextureTier::A);
        for id in [view_id::LIGHTS, view_id::SHADOW_LAYERS, view_id::FOG] {
            let variant = nirender_wgpu::world_variant_source(&source, id).expect("the DEBUG_VIEW line");
            shader_check::check_with(&format!("world variant {id}, tier a"), &variant, tier_a).unwrap();
            let tier_c = nirender_wgpu::world_variant_source(&source_c, id).expect("the DEBUG_VIEW line");
            shader_check::check(&format!("world variant {id}, tier c"), &tier_c).unwrap();
        }
    }
}

#[cfg(test)]
mod per_pixel_tests {
    use super::super::*;

    /// A spot light of the game with the radius 300 and the falloff exponent 2.
    fn spot_light() -> LightData {
        LightData {
            diffuse: [1.0, 0.5, 0.25, 0.0],
            ambient: [0.0; 4],
            position: [10.0, 20.0, 30.0, 2.0],
            direction: [0.0, 0.0, -1.0, 1000.0],
            attenuation: [0.0, 0.0, 1e-4, 2.0],
            cone: [0.88, 0.5, 300.0, 0.0],
        }
    }

    /// The light for each pixel keeps a spot light a spot light in both forms: its type, the
    /// cosines of its cone and its falloff exponent. The cut-off of the fade (2 times the
    /// radius) goes into `cone[3]`, and a point light stays a point light.
    #[test]
    fn a_spot_light_keeps_its_cone() {
        for original in [false, true] {
            let per_pixel = PerPixel {
                fade: 2.0,
                original,
                bright: false,
            };
            let mut lights = [
                spot_light(),
                LightData {
                    position: [0.0, 0.0, 0.0, 1.0],
                    ..spot_light()
                },
            ];
            per_pixel.shade_lights(&mut lights, [0.0, 0.0, 1.0], false);

            let [spot, point] = lights;
            assert_eq!(spot.position[3], 2.0, "original {original}");
            assert_eq!(spot.cone, [0.88, 0.5, 300.0, 1.0 / 600.0], "original {original}");
            assert_eq!(spot.attenuation[3], 2.0, "original {original}");
            assert_eq!(point.position[3], 1.0, "original {original}");
            assert_eq!(point.cone[3], 1.0 / 600.0, "original {original}");
        }
    }
}

#[cfg(test)]
mod version_tests {
    use super::super::*;
    use distantland::MGE_DL_VERSION;

    #[test]
    fn only_the_version_of_this_build_loads() {
        assert_eq!(version_byte_problem(Some(&[MGE_DL_VERSION])), None);
        let old = version_byte_problem(Some(&[MGE_DL_VERSION - 1])).unwrap();
        assert!(
            old.contains(&format!("version {}", MGE_DL_VERSION - 1)) && old.contains("generate distant land again"),
            "{old}"
        );
        let newer = version_byte_problem(Some(&[MGE_DL_VERSION + 1])).unwrap();
        assert!(
            newer.contains("newer Numidium") && newer.contains("update Numidium"),
            "{newer}"
        );
        assert!(version_byte_problem(None).unwrap().contains("missing"));
        assert!(version_byte_problem(Some(&[])).is_some());
        assert!(version_byte_problem(Some(&[MGE_DL_VERSION, 0])).is_some());
    }
}

#[cfg(test)]
mod dds_tests {
    use super::super::*;

    fn put(head: &mut [u8], at: usize, value: u32) {
        head[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// The first 128 bytes of a DDS file as the writers of DDS files make them: the sizes of
    /// the header (124) and of its pixel format (32), the flags of the fields that are set,
    /// and the pixel format: a block format by its four letters, else 32 bits, red first.
    pub(super) fn dds_head(width: u32, height: u32, levels: u32, block: Option<&[u8; 4]>) -> Vec<u8> {
        let mut head = vec![0u8; 128];
        head[0..4].copy_from_slice(b"DDS ");
        // The flags CAPS, HEIGHT, WIDTH, PIXELFORMAT and MIPMAPCOUNT.
        for (at, value) in [(4, 124), (8, 0x2_1007), (12, height), (16, width), (28, levels), (76, 32)] {
            put(&mut head, at, value);
        }
        if let Some(letters) = block {
            // The flag FOURCC.
            put(&mut head, 80, 0x4);
            head[84..88].copy_from_slice(letters);
        } else {
            // The flags RGB and ALPHAPIXELS, the bits of a pixel and the masks of R, G, B, A.
            for (at, value) in [
                (80, 0x41),
                (88, 32),
                (92, 0xFF),
                (96, 0xFF00),
                (100, 0xFF_0000),
                (104, 0xFF00_0000),
            ] {
                put(&mut head, at, value);
            }
        }
        head
    }

    /// A DXT1 file of 16 x 8 pixels with 3 levels (64, 16 and 8 bytes), each level's bytes
    /// the number of the level plus 1.
    fn dds() -> Vec<u8> {
        let mut bytes = dds_head(16, 8, 3, Some(b"DXT1"));
        for (level, size) in [64usize, 16, 8].into_iter().enumerate() {
            bytes.extend(std::iter::repeat_n(level as u8 + 1, size));
        }
        bytes
    }

    #[test]
    fn a_file_that_fits_is_taken_whole() {
        let layout = dds_layout("test.dds", &dds(), 16).unwrap();
        assert_eq!(
            layout,
            DdsLayout {
                format: wgpu::TextureFormat::Bc1RgbaUnorm,
                width: 16,
                height: 8,
                levels: 3,
                skipped: 0,
                offset: 128
            }
        );
    }

    #[test]
    fn a_file_above_the_limit_starts_at_its_first_level_that_fits() {
        let file = dds();
        let layout = dds_layout("test.dds", &file, 8).unwrap();
        assert_eq!(
            (layout.width, layout.height, layout.levels, layout.skipped, layout.offset),
            (8, 4, 2, 1, 128 + 64)
        );
        // The bytes from the offset are level 1, then level 2.
        assert!(file[layout.offset..layout.offset + 16].iter().all(|&byte| byte == 2));
        assert!(file[layout.offset + 16..].iter().all(|&byte| byte == 3));
    }

    #[test]
    fn a_file_without_the_flag_of_the_level_count_keeps_its_levels() {
        let mut file = dds();
        // The flags CAPS, HEIGHT, WIDTH and PIXELFORMAT, and not MIPMAPCOUNT.
        put(&mut file, 8, 0x1007);
        assert_eq!(dds_layout("test.dds", &file, 16).unwrap().levels, 3);
        // A field of 0 is 1 level.
        put(&mut file, 28, 0);
        assert_eq!(dds_layout("test.dds", &file, 16).unwrap().levels, 1);
    }

    #[test]
    fn the_wave_texture_is_a_volume_of_bgra_pixels() {
        use super::super::water::wave_size;
        // A volume of 2 x 2 x 3 pixels: the flag DEPTH, the depth at 24, blue first.
        let mut file = dds_head(2, 2, 1, None);
        put(&mut file, 8, 0x2_1007 | 0x80_0000);
        put(&mut file, 24, 3);
        put(&mut file, 92, 0xFF_0000);
        put(&mut file, 100, 0xFF);
        file.extend([0u8; 2 * 2 * 3 * 4]);
        assert_eq!(wave_size(&file), Ok((2, 2, 3)));
        assert!(wave_size(&file[..file.len() - 1]).unwrap_err().contains("too short"));
        // Red first, or no flag DEPTH: refused.
        let mut red_first = file.clone();
        put(&mut red_first, 92, 0xFF);
        put(&mut red_first, 100, 0xFF_0000);
        assert!(wave_size(&red_first).is_err());
        let mut flat = file.clone();
        put(&mut flat, 8, 0x2_1007);
        assert!(wave_size(&flat).is_err());
    }

    #[test]
    fn a_file_without_a_level_that_fits_is_refused() {
        // Level 2 (4 x 2) fits a limit of 4, but a block texture needs a multiple of 4.
        let problem = dds_layout("test.dds", &dds(), 4).unwrap_err();
        assert!(problem.contains("not a multiple of 4"), "{problem}");
        let problem = dds_layout("test.dds", &dds(), 2).unwrap_err();
        assert!(problem.contains("3 levels, and the GPU takes 2 at most"), "{problem}");
        // A file shorter than its levels.
        let mut short = dds();
        short.truncate(128 + 70);
        assert!(dds_layout("test.dds", &short, 16).unwrap_err().contains("ends before"));
    }
}

#[cfg(test)]
mod tga_tests {
    use super::super::*;

    /// The 18 bytes of a TGA head: the type, the size, the bits of a pixel and the byte of
    /// the image description (the alpha bits, and 0x20 for the top row first).
    fn head(kind: u8, width: u16, height: u16, bits: u8, description: u8) -> Vec<u8> {
        let mut head = vec![0u8; 18];
        head[2] = kind;
        head[12..14].copy_from_slice(&width.to_le_bytes());
        head[14..16].copy_from_slice(&height.to_le_bytes());
        head[16] = bits;
        head[17] = description;
        head
    }

    #[test]
    fn a_file_of_24_bits_with_the_bottom_row_first_is_read_top_row_first() {
        let mut file = head(2, 2, 2, 24, 0);
        // Blue, green, red: the bottom row (1, 2), then the top row (3, 4).
        for value in [1u8, 2, 3, 4] {
            file.extend([0, 0, value]);
        }
        let (width, height, pixels) = tga_pixels("test.tga", &file).unwrap();
        assert_eq!((width, height), (2, 2));
        assert_eq!(pixels, [3, 0, 0, 255, 4, 0, 0, 255, 1, 0, 0, 255, 2, 0, 0, 255]);
    }

    #[test]
    fn a_file_of_32_bits_with_run_lengths_is_read() {
        // The top row first, 8 bits of alpha; one packet of 3 pixels that repeat, one plain.
        let mut file = head(10, 2, 2, 32, 0x28);
        file.extend([0x82, 10, 20, 30, 40, 0x00, 50, 60, 70, 80]);
        let (_, _, pixels) = tga_pixels("test.tga", &file).unwrap();
        assert_eq!(pixels, [30, 20, 10, 40, 30, 20, 10, 40, 30, 20, 10, 40, 70, 60, 50, 80]);
    }

    #[test]
    fn other_kinds_of_tga_file_are_refused() {
        // A colour map, and 16 bits.
        for file in [head(1, 1, 1, 8, 0), head(2, 1, 1, 16, 0)] {
            let problem = tga_pixels("test.tga", &file).unwrap_err();
            assert!(problem.contains("does not read"), "{problem}");
        }
        assert!(tga_pixels("test.tga", &head(2, 1, 1, 24, 0)).is_err());
    }
}

#[cfg(test)]
mod environment_tests {
    use super::super::*;

    /// The record of this build's version is read whole; a short one and another version are
    /// not.
    #[test]
    fn only_the_environment_record_of_this_version_is_read() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.water_plane = 512.0;
        let bytes = bytemuck::bytes_of(&e).to_vec();
        assert_eq!(Environment::read(&bytes).map(|e| e.sea_plane()), Some(512.0));
        assert!(Environment::read(&bytes[..bytes.len() - 4]).is_none());
        for version in [0, 8, 10, Environment::VERSION + 1] {
            let mut other = bytes.clone();
            other[..4].copy_from_slice(&version.to_le_bytes());
            assert!(Environment::read(&other).is_none(), "version {version}");
        }
    }

    /// Version 11 ends with the colour of the water and its weight, the last 16 bytes; the
    /// engine mixes them into its light only with the flag 512.
    #[test]
    fn the_colour_of_the_water_is_mixed_only_with_the_flag_512() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        let mut bytes = bytemuck::bytes_of(&e).to_vec();
        let end = bytes.len();
        for (at, value) in [0.047f32, 0.118, 0.145, 0.85].into_iter().enumerate() {
            bytes[end - 16 + 4 * at..end - 12 + 4 * at].copy_from_slice(&value.to_le_bytes());
        }
        let read = Environment::read(&bytes).unwrap();
        assert_eq!(read.underwater_col, [0.047, 0.118, 0.145]);
        assert_eq!(read.underwater_mix(), None);
        bytes[4..8].copy_from_slice(&(2u32 | 512).to_le_bytes());
        let mixed = Environment::read(&bytes).unwrap();
        assert_eq!(mixed.underwater_mix(), Some(([0.047, 0.118, 0.145], 0.85)));
    }

    /// The loaded cells are the player's cell and the eight around it, from the grid that the
    /// game sends; none without that grid (an interior).
    #[test]
    fn the_loaded_cells_are_around_the_players_grid() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.exterior_grid = [6, -14];
        e.exterior_grid_valid = 1;
        // The eye is not read: a camera in cell 4 leaves the cells of the player.
        e.eye = [38000.0, -107400.0, 1624.0];
        assert_eq!(e.loaded_cells(), [5.0 * CELL, -15.0 * CELL, 8.0 * CELL, -12.0 * CELL]);
        e.exterior_grid_valid = 0;
        assert_eq!(e.loaded_cells(), [0.0; 4]);
    }

    #[test]
    fn the_surface_and_its_mirror_are_the_engines_plane() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.water_level = 0.0;
        e.water_plane = -1.0;
        e.has_water = 1;
        assert_eq!(e.surface_level(), -1.0);
        // In a water volume: its top. The sea stays at the engine's plane: the sea caustics
        // take that level, so the ground below the volume's top gets none (W69).
        e.flags = 16;
        e.water_level = 300.0;
        assert_eq!(e.surface_level(), 300.0);
        assert_eq!(e.sea_plane(), -1.0);
        // A cell without water: the record's level, never the plane's lowest float.
        e.flags = 0;
        e.has_water = 0;
        e.water_level = 0.0;
        e.water_plane = f32::MIN;
        assert_eq!(e.surface_level(), 0.0);
    }

    /// Of the record's flags, the sky needs the scattering (the flag 8) only. Since version 10 the
    /// record has no flag for "like an exterior" (W84): a gate on the flags 4 and 8 together lost
    /// the sky.
    #[test]
    fn the_sky_needs_the_scattering_flag_only() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.flags = 8;
        e.fog_col_far = [0.5, 0.6, 0.7];
        let light = LightFacts {
            land_sun: [0.75, 0.625, 0.5],
            grass_sun: [0.75, 0.625, 0.5],
            lit_ambient: [0.5, 0.5, 0.5],
        };
        let facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };
        assert!(sky_scattering(&e, facts), "a sky with the scattering");
        assert_eq!(e.sky(&light, [0.0; 3])[0], [0.5, 0.6, 0.7, 0.0]);
        e.flags = 0;
        assert!(!sky_scattering(&e, facts), "no sky without the scattering");
    }

    /// The values of the clouds hook in the free places of the sky's values: the sun colour
    /// and the time in slot 7, the sun's visibility in w of slot 0, the ambient light in w of
    /// slots 3 to 5. The sun is that of the land, also where that of the grass is another one, as
    /// without a sun direction. The dome's values keep their places.
    #[test]
    fn the_sky_values_carry_the_clouds_values() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.flags = 8;
        e.sun_pos = [0.0, 0.6, 0.8];
        e.outscatter = [0.125, 0.25, 0.375];
        e.inscatter = [0.5, 0.625, 0.75];
        e.time = 12.5;
        e.sun_vis = 0.75;
        let light = LightFacts {
            land_sun: [1.5, 1.25, 1.0],
            grass_sun: [3.0, 2.5, 2.0],
            lit_ambient: [0.25, 0.3125, 0.5],
        };
        let sky = e.sky(&light, [0.0; 3]);
        assert_eq!(sky[7], [1.5, 1.25, 1.0, 12.5]);
        assert_eq!(sky[0][3], 0.75);
        assert_eq!([sky[3][3], sky[4][3], sky[5][3]], [0.25, 0.3125, 0.5]);
        assert_eq!(&sky[3][..3], &[0.0, 0.6, 0.8]);
        assert_eq!(&sky[4][..3], &[0.125, 0.25, 0.375]);
        assert_eq!(&sky[5][..3], &[0.5, 0.625, 0.75]);
    }

    /// The sky is above the water only with the eye of the scene above the engine's plane, not on
    /// it. The eye of the record, on the other side of the plane, changes nothing. In a water
    /// volume, the plane stays the engine's, not the top of the volume.
    #[test]
    fn the_sky_is_above_the_water_by_the_eye_of_its_scene() {
        let mut e: Environment = bytemuck::Zeroable::zeroed();
        e.version = Environment::VERSION;
        e.water_plane = 64.0;
        e.water_level = 300.0;
        let light = LightFacts {
            land_sun: [0.0; 3],
            grass_sun: [0.0; 3],
            lit_ambient: [0.0; 3],
        };
        for flags in [8, 8 | 16] {
            e.flags = flags;
            for (height, record_height, above) in [(65.0, 63.0, 1.0), (64.0, 65.0, 0.0), (63.0, 65.0, 0.0)] {
                e.eye = [0.0, 0.0, record_height];
                let sky = e.sky(&light, [0.0, 0.0, height]);
                assert_eq!(sky[2][3], above, "flags {flags}, the scene's eye at {height}");
            }
        }
    }
}

#[cfg(test)]
mod settings_tests {
    use mge_config::ToneCurve;

    use super::super::debug_view::SETTINGS_DEBUG_LIGHT;
    use super::super::*;

    #[test]
    fn the_settings_record_is_read() {
        let mut bytes = Vec::new();
        for word in [Settings::VERSION, USE_DISTANT_LAND | USE_SHADOWS, 1] {
            bytes.extend(word.to_le_bytes());
        }
        for number in [0.5f32, 5.0, 1.0, 2.0, 3.0, 150.0, 400.0, 50.0, 30.0, 0.8] {
            bytes.extend(number.to_le_bytes());
        }
        bytes.extend(SETTINGS_DEBUG_LIGHT.to_le_bytes());
        bytes.extend((SHADOW_CASTS_CHARACTERS | SHADOW_CASTS_TERRAIN).to_le_bytes());
        bytes.extend(1500.0f32.to_le_bytes());
        bytes.extend(1.75f32.to_le_bytes());
        bytes.extend(3u32.to_le_bytes());
        bytes.extend((LOOK_BLUR_CONTACT | LOOK_VOLUME_CAUSTICS).to_le_bytes());
        bytes.extend(8.0f32.to_le_bytes());
        bytes.extend(2.5f32.to_le_bytes());
        assert_eq!(bytes.len(), size_of::<Settings>());
        assert_eq!(extension_needed(SETTINGS_ID, &bytes), Some(size_of::<Settings>()));
        let settings = Settings::read(&bytes).unwrap();
        assert_eq!(settings.flags, USE_DISTANT_LAND | USE_SHADOWS);
        assert_eq!(settings.per_pixel_mode, 1);
        assert_eq!(settings.hdr_reaction_speed, 0.5);
        assert_eq!(settings.draw_distance, 5.0);
        assert_eq!(settings.interior_fog_end, 0.8);
        assert_eq!(settings.debug, SETTINGS_DEBUG_LIGHT);
        assert_eq!(settings.shadow_casters, SHADOW_CASTS_CHARACTERS | SHADOW_CASTS_TERRAIN);
        assert_eq!(settings.shadow_actor_distance, 1500.0);
        assert_eq!((settings.light_fade, settings.tone_curve), (1.75, 3));
        assert_eq!(settings.water_look, LOOK_BLUR_CONTACT | LOOK_VOLUME_CAUSTICS);
        assert_eq!(settings.volume_reflection_cells, 8.0);
        assert_eq!(settings.grass_distance, 2.5);
        // A record without its last word is not read.
        assert!(Settings::read(&bytes[..size_of::<Settings>() - 4]).is_none());

        // A record of another version is not read.
        for version in [0, 1, 2, 3, 4, 5, Settings::VERSION + 1] {
            bytes[..4].copy_from_slice(&version.to_le_bytes());
            assert!(Settings::read(&bytes).is_none(), "version {version}");
            assert_eq!(extension_needed(SETTINGS_ID, &bytes), Some(4), "version {version}");
        }
    }

    /// The look comes from the file at the start, and a record takes it over. A curve at the end
    /// changes to another one at once; a change to or from "mge" comes with the next frame.
    #[test]
    fn the_look_comes_from_the_file_and_the_record() {
        let root = std::env::temp_dir().join(format!("mge-look-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let look = |land: &DistantLand| {
            (
                land.per_pixel.fade,
                land.tone_curve,
                [
                    land.blur_contact,
                    land.volume_shadows,
                    land.volume_point_lights,
                    land.volume_caustics,
                ],
                land.volume_reflect_cells,
            )
        };
        std::fs::write(
            root.join(FILE_NAME),
            "[render]\ntone_curve = \"agx\"\n[distant_land]\nenabled = false\nper_pixel_light_fade = true\n[distant_land.water]\nvolume_shadows = false\n",
        )
        .unwrap();
        let mut land = DistantLand::start(&root, false);
        assert_eq!(look(&land), (1.75, ToneCurve::Agx, [true, false, true, true], 8.0));

        let mut record = Settings::of(&ConfigDocument::open(root.join(FILE_NAME)));
        record.light_fade = 0.0;
        record.tone_curve = ToneCurve::KhronosPbrNeutral.runtime_value();
        record.water_look = LOOK_VOLUME_SHADOWS;
        record.volume_reflection_cells = 3.0;
        land.settings = Some(record);
        land.apply_settings();
        let wanted = (0.0, ToneCurve::KhronosPbrNeutral, [false, true, false, false], 3.0);
        assert_eq!(look(&land), wanted);
        // Another curve at the end needs no new text of the world shader; an unknown one is no curve.
        assert!(land.world_shader_changed().is_none());
        record.tone_curve = 99;
        land.settings = Some(record);
        land.apply_settings();
        assert_eq!(look(&land), wanted);

        // To "mge" and back: the frame keeps its curve, and the next one starts with the new one
        // and with the text of its mode.
        for (curve, at_end) in [(ToneCurve::Mge, false), (ToneCurve::Agx, true)] {
            let before = land.tone_curve;
            record.tone_curve = curve.runtime_value();
            land.settings = Some(record);
            land.apply_settings();
            assert_eq!((land.tone_curve, land.tone_changed), (before, false));
            let text = land.world_shader_changed().expect("a new text");
            assert_eq!((text.tone_at_end, land.tone_curve), (at_end, curve));
            assert!(std::mem::take(&mut land.tone_changed));
            assert!(land.world_shader_changed().is_none());
        }

        // There and back within one frame changes nothing.
        for curve in [ToneCurve::Mge, ToneCurve::Agx] {
            record.tone_curve = curve.runtime_value();
            land.settings = Some(record);
            land.apply_settings();
        }
        assert!(land.world_shader_changed().is_none());
        std::fs::remove_dir_all(&root).ok();
    }

    /// The three cast keys of mgeXE.toml give the cast mask at the start. A record takes it
    /// over them, and a mask of 0 leaves the frame with no shadow map, with its own reason.
    #[test]
    fn the_shadow_casters_come_from_the_file_and_the_record() {
        let root = std::env::temp_dir().join(format!("mge-shadow-casters-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let land = DistantLand::start(&root, false);
        assert_eq!((land.shadow_casters, land.actor_distance), (SHADOW_CASTS_ALL, 4000.0));
        std::fs::write(
            root.join(FILE_NAME),
            "[distant_land]\nenabled = false\n[distant_land.shadows]\ncast_characters = false\ncast_terrain = false\nactor_distance = 1500.0\n",
        )
        .unwrap();
        let mut land = DistantLand::start(&root, false);
        assert_eq!((land.shadow_casters, land.actor_distance), (SHADOW_CASTS_OBJECTS, 1500.0));

        land.facts.like_exterior = true;
        land.shadow_day = 1.0;
        assert_eq!(land.shadow_skip(true), None);
        land.settings = Some(Settings {
            version: Settings::VERSION,
            flags: USE_SHADOWS,
            ..bytemuck::Zeroable::zeroed()
        });
        land.apply_settings();
        assert_eq!((land.shadow_casters, land.actor_distance), (0, 0.0));
        assert_eq!(land.shadow_skip(true), Some("no class casts shadows"));
        land.settings = Some(Settings {
            version: Settings::VERSION,
            flags: USE_SHADOWS,
            shadow_casters: SHADOW_CASTS_TERRAIN,
            ..bytemuck::Zeroable::zeroed()
        });
        land.apply_settings();
        assert_eq!(land.shadow_skip(true), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The plugin gets a distance for the actors out of the view only while they can cast.
    #[test]
    fn the_actors_shadow_distance_needs_a_map_and_a_caster() {
        assert_eq!(actor_shadow_distance(true, SHADOW_CASTS_ALL, 1500.0), 1500.0);
        assert_eq!(actor_shadow_distance(true, SHADOW_CASTS_OBJECTS, 1500.0), 1500.0);
        assert_eq!(actor_shadow_distance(true, SHADOW_CASTS_TERRAIN, 1500.0), 0.0);
        assert_eq!(actor_shadow_distance(false, SHADOW_CASTS_ALL, 1500.0), 0.0);
    }

    /// The characters are the table's class 0, the objects its class 12, the terrain its land
    /// (class 11).
    #[test]
    fn the_table_casts_the_classes_of_the_switches() {
        assert_eq!(table_cast_classes(SHADOW_CASTS_ALL), 1 | 1 << 11 | 1 << 12);
        assert_eq!(table_cast_classes(SHADOW_CASTS_CHARACTERS), 1);
        assert_eq!(table_cast_classes(SHADOW_CASTS_OBJECTS), 1 << 12);
        assert_eq!(table_cast_classes(SHADOW_CASTS_TERRAIN), 1 << 11);
        assert_eq!(table_cast_classes(0), 0);
    }

    /// A distant terrain mesh reaches into the loaded cells by its sphere in x and y; with no
    /// loaded cells, none does.
    #[test]
    fn a_terrain_mesh_reaches_into_the_loaded_cells_by_its_sphere() {
        let cells = [0.0, 0.0, 3.0 * 8192.0, 3.0 * 8192.0];
        assert!(reaches_into_cells(&cells, [100.0, 100.0, 5000.0], 10.0));
        assert!(reaches_into_cells(&cells, [-500.0, 1000.0, 0.0], 600.0));
        assert!(!reaches_into_cells(&cells, [-500.0, 1000.0, 0.0], 400.0));
        assert!(!reaches_into_cells(&cells, [-500.0, -500.0, 0.0], 700.0));
        assert!(reaches_into_cells(&cells, [-500.0, -500.0, 0.0], 708.0));
        assert!(!reaches_into_cells(&[0.0; 4], [0.0, 0.0, 0.0], 1.0e6));
    }

    /// A sphere is in the planes when it is inside each of them or crosses one, and not when it
    /// is wholly outside one.
    #[test]
    fn a_sphere_is_in_the_planes_when_it_reaches_inside_each() {
        // The box from -100 to 100 in x, -50 to 50 in y and 0 to 1000 in z.
        let planes = [
            [1.0, 0.0, 0.0, 100.0],
            [-1.0, 0.0, 0.0, 100.0],
            [0.0, 1.0, 0.0, 50.0],
            [0.0, -1.0, 0.0, 50.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, -1.0, 1000.0],
        ];
        assert!(sphere_in(&planes, [0.0, 0.0, 500.0], 1.0));
        assert!(sphere_in(&planes, [105.0, 0.0, 500.0], 10.0));
        assert!(sphere_in(&planes, [110.0, 0.0, 500.0], 10.0));
        assert!(!sphere_in(&planes, [115.0, 0.0, 500.0], 10.0));
        assert!(!sphere_in(&planes, [0.0, 0.0, -2.0], 1.0));
    }

    /// The line of the first map after a change names each switch's casters in each cascade.
    #[test]
    fn the_casters_line_has_each_cascade() {
        let mut casters = CastersLine::default();
        casters.terrain[0] = 12;
        casters.statics[1] = 30;
        casters.characters[2] = 4;
        casters.objects[3] = 7;
        assert_eq!(
            casters.line(),
            "shadow casters, the first map after the change: \
             cascade 0: 12 terrain meshes, 0 distant static draws, 0 characters, 0 objects; \
             cascade 1: 0 terrain meshes, 30 distant static draws, 0 characters, 0 objects; \
             cascade 2: 0 terrain meshes, 0 distant static draws, 4 characters, 0 objects; \
             cascade 3: 0 terrain meshes, 0 distant static draws, 0 characters, 7 objects"
        );
    }

    /// A picture without the interface gives its frame the post call, even with no chain.
    #[test]
    fn a_picture_without_the_interface_asks_for_the_post_call() {
        let root = std::env::temp_dir().join(format!("mge-picture-post-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        assert!(!land.picture_without_ui_wanted());
        land.pictures.push(PictureRequest {
            path: "with.png".to_string(),
            with_ui: true,
        });
        assert!(!land.picture_without_ui_wanted());
        land.pictures.push(PictureRequest {
            path: "without.png".to_string(),
            with_ui: false,
        });
        assert!(land.picture_without_ui_wanted());
        assert!(land.chain_skip().is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The view `fog` leaves out the post chain and the caustics of the sea with its reason, and
    /// names the passes that it leaves out on the overlay; without it, neither reason and no
    /// line.
    #[test]
    fn the_fog_view_leaves_out_its_passes_and_says_so() {
        let root = std::env::temp_dir().join(format!("mge-fog-view-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        assert_ne!(land.chain_skip(), Some(debug_view::FOG_VIEW_OUT));
        assert_ne!(land.sea_caustics_skip(), Some(debug_view::FOG_VIEW_OUT));
        assert!(!land.overlay_lines().iter().any(|line| line == debug_view::FOG_VIEW_LINE));
        land.debug_view.tune("view fog");
        assert_eq!(land.chain_skip(), Some(debug_view::FOG_VIEW_OUT));
        assert_eq!(land.sea_caustics_skip(), Some(debug_view::FOG_VIEW_OUT));
        assert!(land.overlay_lines().iter().any(|line| line == debug_view::FOG_VIEW_LINE));
        // The view `glow` leaves out the same two, and keeps the glows of the distant lights.
        land.debug_view.tune("view glow");
        assert_eq!(land.chain_skip(), Some(debug_view::GLOW_VIEW_OUT));
        assert_eq!(land.sea_caustics_skip(), Some(debug_view::GLOW_VIEW_OUT));
        assert_ne!(land.sprite_skip(Kind::Points), Some(debug_view::FOG_VIEW_OUT));
        assert!(land.overlay_lines().iter().any(|line| line == debug_view::GLOW_VIEW_LINE));
        land.debug_view.tune("view off");
        assert_ne!(land.chain_skip(), Some(debug_view::FOG_VIEW_OUT));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `views.full_tier_max` is read from the file (default 1) and is the number of places of the
    /// views of their own. A value outside `FULL_TIER_MAX_RANGE` is replaced by the default when the
    /// document is read, as for every key with a range.
    #[test]
    fn the_full_tier_number_comes_from_the_file() {
        let root = std::env::temp_dir().join(format!("mge-full-tier-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(FILE_NAME),
            "[distant_land]
enabled = false
",
        )
        .unwrap();
        assert_eq!(DistantLand::start(&root, false).full_tier_max, 1);
        std::fs::write(
            root.join(FILE_NAME),
            "[views]
full_tier_max = 3
",
        )
        .unwrap();
        let land = DistantLand::start(&root, false);
        assert_eq!((land.full_tier_max, land.tier_views.places()), (3, 3));
        std::fs::write(
            root.join(FILE_NAME),
            "[views]
full_tier_max = 8
",
        )
        .unwrap();
        assert_eq!(DistantLand::start(&root, false).full_tier_max, 8);
        std::fs::write(
            root.join(FILE_NAME),
            "[views]
full_tier_max = 9
",
        )
        .unwrap();
        assert_eq!(DistantLand::start(&root, false).full_tier_max, 1);
        std::fs::write(
            root.join(FILE_NAME),
            "[views]
full_tier_max = 0
",
        )
        .unwrap();
        assert_eq!(DistantLand::start(&root, false).full_tier_max, 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The water follows distant land or distant water; the land follows distant land only.
    #[test]
    fn the_water_follows_distant_land_or_distant_water() {
        let root = std::env::temp_dir().join(format!("mge-water-flag-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        // A start with distant land on has the load under way.
        let (_sender, receiver) = channel();
        land.loading = Some(receiver);
        for (flags, enabled, water_on) in [
            (0, false, false),
            (USE_DISTANT_WATER, false, true),
            (USE_DISTANT_LAND, true, true),
            (USE_DISTANT_LAND | USE_DISTANT_WATER, true, true),
        ] {
            land.settings = Some(Settings {
                version: Settings::VERSION,
                flags,
                ..bytemuck::Zeroable::zeroed()
            });
            land.apply_settings();
            assert_eq!((land.enabled, land.water_on), (enabled, water_on), "flags {flags:#x}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// W581: "loaded" comes once when the load ends, also with the flag of distant land off
    /// at that time; a failed load (no data on the GPU) never says it.
    #[test]
    fn loaded_is_said_once_whatever_the_flag() {
        let root = std::env::temp_dir().join(format!("mge-loaded-flag-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        // No load starts here: the test sets the state of the load by hand.
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        // The player turned the land off during the load.
        land.settings = Some(Settings {
            version: Settings::VERSION,
            flags: 0,
            ..bytemuck::Zeroable::zeroed()
        });
        land.apply_settings();
        assert!(!land.enabled);
        // The load has not ended yet.
        let (_sender, receiver) = channel();
        land.loading = Some(receiver);
        assert!(!land.loaded_due(true, true));
        // The load ended.
        land.loading = None;
        assert!(!land.loaded_due(true, false), "the statics are still loading");
        assert!(!land.loaded_due(false, true), "a failed load has no data on the GPU");
        assert!(land.loaded_due(true, true));
        // Said one time.
        land.loaded_said = true;
        assert!(!land.loaded_due(true, true));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// W424: the water does not need a loaded land. A start with distant land off has the
    /// water by distant water alone, and a later settings record turns it on or off by the
    /// flags; the land itself stays off, as it was never loaded (the question of W425).
    #[test]
    fn the_water_needs_no_loaded_land() {
        let root = std::env::temp_dir().join(format!("mge-water-no-land-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(FILE_NAME),
            "[distant_land]\nenabled = false\nwater_without_land = true\n",
        )
        .unwrap();
        let mut land = DistantLand::start(&root, false);
        assert!(land.loading.is_none() && land.gpu.is_none());
        assert_eq!((land.enabled, land.water_on), (false, true));
        for (flags, water_on) in [
            (0, false),
            (USE_DISTANT_WATER, true),
            (USE_DISTANT_LAND, true),
            (USE_DISTANT_LAND | USE_DISTANT_WATER, true),
        ] {
            land.settings = Some(Settings {
                version: Settings::VERSION,
                flags,
                ..bytemuck::Zeroable::zeroed()
            });
            land.apply_settings();
            assert_eq!((land.enabled, land.water_on), (false, water_on), "flags {flags:#x}");
        }
        std::fs::write(
            root.join(FILE_NAME),
            "[distant_land]\nenabled = false\nwater_without_land = false\n",
        )
        .unwrap();
        assert!(!DistantLand::start(&root, false).water_on);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The wave file is read at the start when the settings want the water or the post chain,
    /// and not when they want neither.
    #[test]
    fn the_wave_file_is_read_at_the_start_when_wanted() {
        let root = std::env::temp_dir().join(format!("mge-wave-start-{}", std::process::id()));
        let waves = root.join("Data Files").join(water::WAVE_FILE);
        std::fs::create_dir_all(waves.parent().unwrap()).unwrap();
        std::fs::write(&waves, b"waves").unwrap();
        for (file, read) in [
            (
                "[distant_land]\nenabled = false\nwater_without_land = false\n[render]\nenable_shaders = false\n",
                false,
            ),
            (
                "[distant_land]\nenabled = false\nwater_without_land = true\n[render]\nenable_shaders = false\n",
                true,
            ),
            (
                "[distant_land]\nenabled = false\nwater_without_land = false\n[render]\nenable_shaders = true\n",
                true,
            ),
        ] {
            std::fs::write(root.join(FILE_NAME), file).unwrap();
            let land = DistantLand::start(&root, false);
            let expected = if read {
                water::WaveFile::Loaded(b"waves".to_vec())
            } else {
                water::WaveFile::NotTried
            };
            assert_eq!(land.waves, expected, "{file}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_changed_flags_are_named() {
        let a = Settings {
            version: Settings::VERSION,
            flags: USE_DISTANT_LAND | USE_SHADOWS | USE_GRASS,
            ..bytemuck::Zeroable::zeroed()
        };
        let b = Settings {
            flags: USE_DISTANT_LAND | USE_GRASS | USE_HDR,
            ..a
        };
        assert_eq!(
            Settings::changed_flags(Some(a), b),
            vec!["shadows off".to_string(), "HDR measure on".to_string()]
        );
        assert_eq!(Settings::changed_flags(None, a).len(), 14);
        let c = Settings {
            flags: a.flags | REFLECT_SKY,
            ..a
        };
        assert_eq!(
            Settings::changed_flags(Some(a), c),
            vec!["sky in the reflections on".to_string()]
        );
        let d = Settings {
            flags: a.flags | REFLECT_INTERIOR,
            ..a
        };
        assert_eq!(
            Settings::changed_flags(Some(a), d),
            vec!["reflections in interiors on".to_string()]
        );
    }
}

#[cfg(test)]
mod generation_tests {
    use super::super::*;

    /// A start check that found no usable output loads nothing, whatever the folder holds:
    /// the distant land goes off, as in the IPC host mode.
    #[test]
    fn a_failed_generation_loads_no_distant_land() {
        let folder = std::env::temp_dir().join("mge-xe-generation-test-no-files");
        let problem = load_after_generation(false, &folder)
            .err()
            .expect("no load after a failed start check");
        assert!(problem.contains("start check found no usable distant land"), "{problem}");
        // With a usable generation the folder decides: this one has no files.
        assert!(load_after_generation(true, &folder).is_err());
    }
}

#[cfg(test)]
mod weather_tests {
    use super::super::*;

    /// A weather record: the version, no flags, the weather now and next, the ratio.
    pub(super) fn record(version: u32, now: u32, next: u32, ratio: f32) -> Vec<u8> {
        let mut bytes: Vec<u8> = [version, 0, now, next].iter().flat_map(|word| word.to_le_bytes()).collect();
        bytes.extend_from_slice(&ratio.to_le_bytes());
        bytes
    }

    /// Version 1 needs its 20 bytes; a shorter record waits for them; another version needs
    /// its version word only, and the reader drops it.
    #[test]
    fn the_weather_record_needs_20_bytes_at_version_1_only() {
        let whole = record(1, 2, 6, 0.25);
        assert_eq!(whole.len(), Weather::BYTES);
        assert_eq!(extension_needed(WEATHER_ID, &whole), Some(20));
        assert_eq!(extension_needed(WEATHER_ID, &whole[..12]), Some(20));
        let other = record(2, 2, 6, 0.25);
        assert_eq!(extension_needed(WEATHER_ID, &other), Some(4));
        assert_eq!(Weather::read(&other), None);
        assert_eq!(Weather::read(&whole[..19]), None);
    }

    /// RECORD_VERSIONS (W241, W242): each id is in it once; a record of another version than its
    /// entry needs its version word only, and a record of its version needs more. The ids whose
    /// version is elsewhere (an `impl` block) or that have no version are not in it.
    #[test]
    fn a_record_of_another_version_than_its_table_entry_needs_its_version_word_only() {
        for (at, &(id, version)) in RECORD_VERSIONS.iter().enumerate() {
            assert!(
                !RECORD_VERSIONS[..at].iter().any(|&(other, _)| other == id),
                "the id {id} is in the table two times"
            );
            assert_eq!(extension_needed(id, &(version + 1).to_le_bytes()), Some(4), "the id {id}");
            let own = [version.to_le_bytes(), [0; 4]].concat();
            assert!(
                extension_needed(id, &own).is_some_and(|needed| needed > 4),
                "the id {id} at its version"
            );
            assert_eq!(version_of(id), version);
        }
        for id in [ENVIRONMENT_ID, SETTINGS_ID, TUNE_ID, HELLO_ID, DEBUG_SHAPES_ID] {
            assert_eq!(record_version(id), None, "the id {id}");
        }
    }

    /// A record gives the uniform's `weather`: the two indices, the ratio and 1. Without a
    /// record all four are 0, so `weather_known()` of the shaders is false.
    #[test]
    fn a_record_gives_the_weather_of_the_uniform_and_no_record_gives_0() {
        let weather = Weather::read(&record(1, 2, 6, 0.25));
        assert_eq!(Weather::uniform(weather), [2.0, 6.0, 0.25, 1.0]);
        assert_eq!(Weather::uniform(None), [0.0; 4]);
    }

    /// The twin in d3d8.dll: `Deviceless::Weather` has 20 bytes by its `static_assert`, and
    /// its id is this one.
    #[test]
    fn the_weather_record_of_the_cpp_is_the_one_of_this_build() {
        let source = include_str!("../../../d3d8/cpp/mge/mged3d8device.cpp");
        let size = source
            .lines()
            .find_map(|line| line.trim().strip_prefix("static_assert(sizeof(Weather) == "))
            .and_then(|rest| rest.split([',', ')']).next())
            .expect("mged3d8device.cpp has the static_assert of the size of Weather");
        assert_eq!(size.trim().parse::<usize>().unwrap(), Weather::BYTES);
        assert_eq!(size_of::<Weather>(), Weather::BYTES);
        let id = source
            .lines()
            .find_map(|line| line.trim().strip_prefix("static const UINT WeatherId = "))
            .expect("mged3d8device.cpp has WeatherId");
        assert_eq!(id.trim_end_matches(';').trim().parse::<u32>().unwrap(), WEATHER_ID);
    }
}

#[cfg(test)]
mod extension_record_tests {
    use super::super::*;

    /// The bits of the environment record's flags are those of d3d8.dll: each line
    /// `constexpr unsigned Name = N;` of `environmentflags.h` is a bit of
    /// [`environment_flag::CPP`] with its value, in its order, and the header has no other. The
    /// writer sets each bit by its name, not by its number.
    #[test]
    fn the_environment_flags_of_the_cpp_are_the_ones_of_this_build() {
        let header = include_str!("../../../d3d8/cpp/mge/environmentflags.h");
        let cpp: Vec<(&str, u32)> = header
            .lines()
            .filter_map(|line| line.trim().strip_prefix("constexpr unsigned "))
            .map(|rest| {
                let (name, value) = rest
                    .trim_end_matches(';')
                    .split_once(" = ")
                    .expect("a constant of the header");
                (name, value.parse().expect("a number"))
            })
            .collect();
        assert_eq!(cpp, environment_flag::CPP);
        let mut seen = 0;
        for (name, bit) in environment_flag::CPP {
            assert!(bit.is_power_of_two() && seen & bit == 0, "{name}");
            seen |= bit;
        }
        let source = include_str!("../../../d3d8/cpp/mge/mged3d8device.cpp");
        for (name, _) in environment_flag::CPP {
            assert!(source.contains(&format!("EnvironmentFlag::{name}")), "{name}");
        }
        for (at, _) in source.match_indices("e.flags |= ") {
            assert!(
                source[at..].starts_with("e.flags |= EnvironmentFlag::"),
                "{}",
                &source[at..at + 20]
            );
        }
    }

    /// Every id with a layout.
    const IDS: [u32; 14] = [
        ENVIRONMENT_ID,
        SHADER_STATE_ID,
        PICTURE_ID,
        SETTINGS_ID,
        WATER_LOOKS_ID,
        WATER_MASKS_ID,
        VIS_GROUPS_ID,
        STATUS_ID,
        PREFETCH_ID,
        LIGHT_SETTINGS_ID,
        LIGHT_RECORDS_ID,
        RELOAD_ID,
        DEBUG_SHAPES_ID,
        WEATHER_ID,
    ];

    fn words(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|value| value.to_le_bytes()).collect()
    }

    /// A record of the id with every part its reader takes: the fixed part, and variable
    /// parts with 1 or 2 elements, so that a cut inside any part is a short record.
    fn full_record(id: u32) -> Vec<u8> {
        match id {
            ENVIRONMENT_ID => {
                let mut record = vec![0u8; size_of::<Environment>()];
                record[..4].copy_from_slice(&Environment::VERSION.to_le_bytes());
                record
            }
            SHADER_STATE_ID => {
                // The version, the flags, the priority, one variable; the name; the variable:
                // its name, kind 0, two floats.
                let mut record = words(&[1, 1, 0, 1]);
                record.extend_from_slice(&[b'a'; 64]);
                record.extend_from_slice(&[b'v'; 64]);
                record.extend_from_slice(&words(&[0, 2]));
                record.extend_from_slice(&words(&[0, 0]));
                record
            }
            PICTURE_ID => {
                let mut record = words(&[1, 0]);
                record.extend_from_slice(b"shot.png\0");
                record
            }
            SETTINGS_ID => {
                let mut record = vec![0u8; size_of::<Settings>()];
                record[..4].copy_from_slice(&Settings::VERSION.to_le_bytes());
                record
            }
            WATER_LOOKS_ID => {
                // Two slots, each its number, then `size` bytes of its look that start with the
                // size word itself (`Look::read_table`): one of 8 bytes, one of 144.
                let mut record = words(&[1, 2]);
                record.extend_from_slice(&words(&[3, 8, 0]));
                record.extend_from_slice(&words(&[4, 144]));
                record.extend_from_slice(&[0u8; 140]);
                record
            }
            WATER_MASKS_ID => {
                let mut record = words(&[1, 1]);
                record.extend_from_slice(&[0u8; 36]);
                record
            }
            VIS_GROUPS_ID => {
                let mut record = words(&[1, 2]);
                record.extend_from_slice(&[1, 0]);
                record
            }
            STATUS_ID => {
                let mut record = words(&[1, 0, 1000]);
                record.extend_from_slice(b"hello\0");
                record
            }
            PREFETCH_ID => {
                let mut record = words(&[1, 7, 0, 0, 0]);
                record.extend_from_slice(b"cell\0\0");
                record
            }
            LIGHT_SETTINGS_ID => {
                let mut record = words(&[1]);
                record.resize(lamp_values::LightSettings::BYTES, 0);
                record
            }
            LIGHT_RECORDS_ID => {
                // Two records: an id of 5 bytes, padded to 8, and an id of 4 bytes.
                let mut record = words(&[1, 2, 450, 0x0032_87F0, 0x13, 5]);
                record.extend_from_slice(b"lampa\0\0\0");
                record.extend_from_slice(&words(&[256, 0x00FF_FFFF, 0, 4]));
                record.extend_from_slice(b"lamp");
                record
            }
            RELOAD_ID => words(&[1, 3]),
            WEATHER_ID => super::weather_tests::record(1, 2, 6, 0.25),
            DEBUG_SHAPES_ID => nirender_wgpu::debug_shapes_format::Shape {
                kind: nirender_wgpu::debug_shapes_format::Kind::Line,
                on_top: false,
                tag: 0,
                seconds: 0.0,
                color: [1.0; 3],
                values: [0.0; 6],
            }
            .encode()
            .to_vec(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn every_cut_of_every_record_is_refused_and_the_whole_is_taken() {
        for id in IDS {
            let record = full_record(id);
            assert!(!record.is_empty(), "id {id}");
            let fixed = match id {
                PICTURE_ID => 8,
                STATUS_ID => 12,
                PREFETCH_ID => 20,
                _ => record.len(),
            };
            for cut in 0..fixed {
                let needed = extension_needed(id, &record[..cut]).expect("a layout");
                assert!(
                    needed > cut,
                    "id {id} ({}): a record of {cut} bytes passes with {needed} needed",
                    extension_name(id)
                );
                assert!(
                    needed <= record.len(),
                    "id {id} ({}): {needed} needed from a cut of {cut} bytes, more than the whole record of {}",
                    extension_name(id),
                    record.len()
                );
            }
            assert!(
                extension_needed(id, &record).expect("a layout") <= record.len(),
                "id {id} ({}): the whole record is refused",
                extension_name(id)
            );
        }
        // A version that the reader does not take needs its version word only: no refusal of
        // a layout this build does not read.
        for id in [
            SHADER_STATE_ID,
            PICTURE_ID,
            WATER_LOOKS_ID,
            WATER_MASKS_ID,
            VIS_GROUPS_ID,
            STATUS_ID,
            PREFETCH_ID,
            LIGHT_SETTINGS_ID,
            LIGHT_RECORDS_ID,
            RELOAD_ID,
            DEBUG_SHAPES_ID,
            WEATHER_ID,
        ] {
            assert_eq!(
                extension_needed(id, &words(&[2])),
                Some(4),
                "id {id} ({})",
                extension_name(id)
            );
        }
        assert_eq!(extension_needed(ENVIRONMENT_ID, &words(&[3])), Some(4));
        assert_eq!(extension_needed(SETTINGS_ID, &words(&[0])), Some(4));
        // The newest versions need the whole structs, which the C++ senders fill: the
        // settings of version 6 are 21 words (`Deviceless::Settings`).
        assert_eq!(size_of::<Settings>(), 21 * 4);
        assert_eq!(extension_needed(TUNE_ID, b"set x 1"), None);
        assert_eq!(extension_needed(HELLO_ID, &[1, 0, 0, 0]), None);
        assert_eq!(extension_needed(99, &[]), None);
    }

    #[test]
    fn a_count_that_does_not_fit_is_refused_without_an_overflow() {
        assert!(extension_needed(WATER_MASKS_ID, &words(&[1, u32::MAX])).unwrap() > 8);
        assert!(extension_needed(VIS_GROUPS_ID, &words(&[1, u32::MAX])).unwrap() > 8);
        assert!(extension_needed(LIGHT_RECORDS_ID, &words(&[1, u32::MAX])).unwrap() > 8);
        let mut long_id = words(&[1, 1, 0, 0, 0, u32::MAX]);
        long_id.extend_from_slice(&[0u8; 8]);
        assert!(extension_needed(LIGHT_RECORDS_ID, &long_id).unwrap() > long_id.len());
        let mut looks = words(&[1, 1, 5, u32::MAX]);
        looks.extend_from_slice(&[0u8; 8]);
        assert!(extension_needed(WATER_LOOKS_ID, &looks).unwrap() > looks.len());
    }

    #[test]
    fn the_reader_takes_every_cut_of_every_record_without_a_panic() {
        // A distant land with the land off: no thread, no device.
        let root = std::env::temp_dir().join(format!("mge-ext-reader-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        let mut refused = 0;
        for id in IDS {
            let record = full_record(id);
            for cut in 0..=record.len() {
                land.data(id, &record[..cut]);
                if extension_needed(id, &record[..cut]).is_some_and(|needed| cut < needed) {
                    refused += 1;
                }
            }
        }
        assert_eq!(land.extension_refused, refused);
        assert!(refused > 0);
        // The whole records were taken.
        assert_eq!(land.environment.map(|e| e.version), Some(Environment::VERSION));
        assert_eq!(land.settings.map(|s| s.version), Some(Settings::VERSION));
        assert_eq!(land.vis_groups, vec![1, 0]);
        assert_eq!(land.water_masks.as_ref().map(Vec::len), Some(3));
        assert_eq!(land.water_looks.len(), 2);
        assert_eq!(land.shader_states.len(), 1);
        assert!(land.status.is_some());
        assert_eq!(land.arrival_serial, 7);
        assert_eq!(land.light_settings.map(|settings| settings.light_limit), Some(0));
        assert_eq!(land.light_records.as_deref().map(lamp_values::LightRecords::count), Some(2));
        assert_eq!(land.reloads_seen, 3);
        assert!(land.reload_wanted);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_reload_record_gives_its_count_only_with_version_1() {
        assert_eq!(reload_count(&words(&[1, 5])), Some(5));
        assert_eq!(reload_count(&words(&[2, 5])), None);
        assert_eq!(reload_count(&words(&[1])), None);
        assert_eq!(extension_needed(RELOAD_ID, &words(&[1])), Some(8));
    }

    #[test]
    fn a_higher_count_asks_for_one_reload_and_a_replay_asks_for_none() {
        let root = std::env::temp_dir().join(format!("mge-ext-reload-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        land.data(RELOAD_ID, &words(&[1, 1]));
        assert!(std::mem::take(&mut land.reload_wanted));
        // The same count again, and a lower one: the mod's call is done.
        land.data(RELOAD_ID, &words(&[1, 1]));
        land.data(RELOAD_ID, &words(&[1, 0]));
        assert!(!land.reload_wanted);
        land.data(RELOAD_ID, &words(&[1, 2]));
        assert!(std::mem::take(&mut land.reload_wanted));
        // A replay draws the capture as it was: a recorded reload is not done again.
        land.offline();
        land.data(RELOAD_ID, &words(&[1, 9]));
        assert!(!land.reload_wanted);
        assert_eq!(land.reloads_seen, 2);
        drop(land);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn each_tune_word_of_a_lost_device_sets_its_own_flag() {
        let root = std::env::temp_dir().join(format!("mge-ext-lose-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        land.data(TUNE_ID, b"gpu lose device");
        assert!(std::mem::take(&mut land.lose_device));
        assert!(!land.lose_device_now);
        // W729: the word for the end of this frame, also in the loading bar.
        land.data(TUNE_ID, b" gpu lose device now ");
        assert!(std::mem::take(&mut land.lose_device_now));
        assert!(!land.lose_device);
        // Another word sets neither flag.
        land.data(TUNE_ID, b"gpu lose device later");
        assert!(!land.lose_device && !land.lose_device_now);
        drop(land);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The test words of a crash and of a stall (W849) take the path of `gpu lose device`.
    #[test]
    fn the_test_words_of_a_crash_and_a_stall_set_their_flags() {
        let root = std::env::temp_dir().join(format!("mge-ext-test-words-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        land.data(TUNE_ID, b" test panic ");
        assert!(std::mem::take(&mut land.test_panic));
        land.data(TUNE_ID, b"test stall 8");
        assert_eq!(land.test_stall.take(), Some(8));
        // Outside 1 to 60, or no number: no stall.
        for word in [&b"test stall 0"[..], b"test stall 61", b"test stall", b"test stall x"] {
            land.data(TUNE_ID, word);
            assert_eq!(land.test_stall, None, "{}", String::from_utf8_lossy(word));
        }
        assert!(!land.test_panic && !land.lose_device && !land.lose_device_now);
        drop(land);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(test_stall_seconds("test stall 60"), Some(60));
        assert_eq!(test_stall_seconds("test stalls 5"), None);
    }

    #[test]
    fn the_water_of_a_reload_gets_the_dry_spaces_that_the_last_water_took() {
        let root = std::env::temp_dir().join(format!("mge-ext-reload-water-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        let taken = vec![[1.0, 2.0, 3.0]; 3];
        land.water_masks_given = Some(taken.clone());
        land.drop_water_for_reload();
        assert_eq!(land.water_masks, Some(taken));
        // Newer dry spaces that no water took yet stay.
        let newer = vec![[4.0, 5.0, 6.0]; 3];
        land.water_masks = Some(newer.clone());
        land.drop_water_for_reload();
        assert_eq!(land.water_masks, Some(newer));
        drop(land);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(test)]
mod hello_stop_tests {
    use super::super::*;

    /// The longest time that a stop may take in its child process.
    const CHILD_SECONDS: u64 = 60;

    /// The folder of the settings of a child: one per child process, which the parent removes
    /// (the child ends without its own clean-up).
    fn child_root(pid: u32) -> PathBuf {
        std::env::temp_dir().join(format!("mge-hello-stop-{pid}"))
    }

    /// A replay's distant land, with distant land off, in the folder of this process.
    fn replay_land() -> DistantLand {
        let root = child_root(std::process::id());
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        land.offline();
        land
    }

    /// The variable that makes a child entry of this module stop its process. Without it the
    /// entry returns at once, so that no other run of the tests (`--ignored` too) ends early.
    /// Not an `MGE_XE_` name: it is no switch of the helper.
    const CHILD: &str = "MGE_TEST_HELLO_STOP_CHILD";

    /// True in the child process that [`in_child`] starts.
    fn in_the_child() -> bool {
        std::env::var_os(CHILD).is_some()
    }

    /// Runs the test `name` of this module alone, in a child process of this test program with
    /// [`CHILD`] set and `MGE_XE_BOX_SECONDS=1` (a box that shows closes by itself), and gives
    /// its exit code and its output. The child is ended when it takes longer than
    /// [`CHILD_SECONDS`].
    fn in_child(name: &str) -> (Option<i32>, String) {
        let module = module_path!().split_once("::").map_or(module_path!(), |(_, rest)| rest);
        let test = format!("{module}::{name}");
        // The child's output goes to a file, not a pipe: a pipe that nobody reads while this
        // test waits would stop a child that writes more than the pipe holds.
        let log = std::env::temp_dir().join(format!("mge-hello-stop-{name}-{}.txt", std::process::id()));
        let file = std::fs::File::create(&log).unwrap();
        let program = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(program)
            .args([test.as_str(), "--exact", "--test-threads=1", "--nocapture"])
            .env(CHILD, "1")
            .env("MGE_XE_BOX_SECONDS", "1")
            .stdout(file.try_clone().unwrap())
            .stderr(file)
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if started.elapsed().as_secs() >= CHILD_SECONDS {
                child.kill().ok();
                child.wait().ok();
                panic!(
                    "{test} did not end in {CHILD_SECONDS} s in its child process (its output: {})",
                    log.display()
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        std::fs::remove_dir_all(child_root(child.id())).ok();
        let output = std::fs::read_to_string(&log).unwrap_or_default();
        std::fs::remove_file(&log).ok();
        (status.code(), output)
    }

    /// The child ended with the exit code of another extension format, after the lines of the
    /// refusal and with no box: a replay has no game.
    fn assert_replay_stop(code: Option<i32>, output: &str, reason: &str) {
        let expected = nirender_wgpu::stream_format::EXIT_EXTENSION_FORMAT as i32;
        assert_eq!(code, Some(expected), "the exit code of the child; its output:\n{output}");
        assert!(
            output.contains(reason),
            "the child did not name the reason '{reason}':\n{output}"
        );
        assert!(
            output.contains("make the capture again with this build"),
            "the child did not ask for a new capture:\n{output}"
        );
        let boxed = output
            .lines()
            .any(|line| line.starts_with("box:") || line.starts_with("refusal:"));
        assert!(!boxed, "the child showed the box of a live session:\n{output}");
    }

    #[test]
    fn a_replay_without_a_hello_stops_with_no_box() {
        let (code, output) = in_child("a_replay_without_a_hello_stops_in_this_process");
        assert_replay_stop(code, &output, "sent no hello record");
    }

    #[test]
    fn a_replay_with_a_hello_of_another_format_stops_with_no_box() {
        let (code, output) = in_child("a_replay_with_a_hello_of_another_format_stops_in_this_process");
        assert_replay_stop(
            code,
            &output,
            &format!("writes the extension format {}", EXTENSION_FORMAT + 1),
        );
    }

    /// The child entry of [`a_replay_without_a_hello_stops_with_no_box`]: it ends its process.
    #[test]
    fn a_replay_without_a_hello_stops_in_this_process() {
        if !in_the_child() {
            return;
        }
        let land = replay_land();
        land.stop_without_hello();
        panic!("the replay played on without a hello");
    }

    /// The child entry of [`a_replay_with_a_hello_of_another_format_stops_with_no_box`]: it
    /// ends its process.
    #[test]
    fn a_replay_with_a_hello_of_another_format_stops_in_this_process() {
        if !in_the_child() {
            return;
        }
        let mut land = replay_land();
        let mut hello = vec![0u8; HELLO_BUILD_ID_AT + HELLO_BUILD_ID_BYTES];
        hello[..4].copy_from_slice(&1u32.to_le_bytes());
        hello[4..8].copy_from_slice(&(EXTENSION_FORMAT + 1).to_le_bytes());
        hello[HELLO_BUILD_ID_AT..HELLO_BUILD_ID_AT + 4].copy_from_slice(b"test");
        land.data(HELLO_ID, &hello);
        panic!(
            "the replay played on with a hello of the extension format {}",
            EXTENSION_FORMAT + 1
        );
    }
}

/// The sets of the views of their own are freed whole (D82 caps, design B): every part of a set goes
/// at one free, the bytes that the views count include every part, and a free lets the views make
/// sets again after an out-of-memory error. The Reviewer planted four faults that the other tests
/// did not catch: a free without the grass, the bytes without the post states, a free that leaves
/// the views held, and the glows freed at the wrong number.
#[cfg(test)]
mod set_free_tests {
    use super::super::*;

    /// A distant land with distant land off, in a folder of this process, and that folder.
    pub(super) fn land_with_no_data(tag: &str) -> (DistantLand, PathBuf) {
        let root = std::env::temp_dir().join(format!("mge-set-free-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), "[distant_land]\nenabled = false\n").unwrap();
        let mut land = DistantLand::start(&root, false);
        land.offline();
        (land, root)
    }

    /// The free of a set calls the free of each part of it, and each call counts itself (a count of
    /// the calls to the statics: a free that leaves one out leaves its count at 0), and the views
    /// that an out-of-memory error held make sets again. No GPU: the statics have no GPU part, so
    /// what the test sees is the calls, not the memory.
    #[test]
    fn a_free_of_a_set_calls_the_free_of_every_part_and_ends_the_hold() {
        let (mut land, root) = land_with_no_data("calls");
        let document = ConfigDocument::open(root.join(FILE_NAME));
        land.statics = Some(statics::Statics::start(&document, root.join("no-statics"), &land.core_mods));
        land.tier_views.creation_failed();
        assert!(land.tier_views.held(), "an out-of-memory error holds the views");

        land.free_sets(3);

        let counts = land.statics.as_ref().unwrap().releases();
        assert_eq!(
            counts,
            statics::ReleaseCounts {
                view_groups: 1,
                view_set: 1,
                grass_set: 1
            },
            "each part of the set was freed once"
        );
        assert!(!land.tier_views.held(), "a free of a set ends the hold");
        std::fs::remove_dir_all(&root).ok();
    }

    /// Real GPU objects: the glows, the post state and the grass set of a spare, and the statics'
    /// GPU objects of a small catalog. The bytes that the views count are the sum of the three; a
    /// free of the set takes all three away (the glow set has the number of the set plus 1, since 0
    /// is the main view's) and gives back the bytes before the spare; and the hold of an error ends.
    /// `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_free_of_a_set_takes_its_glows_and_post_state_and_their_bytes() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        // The features and the limits that the helper asks for: the statics make their GPU objects too.
        let descriptor = wgpu::DeviceDescriptor {
            required_features: nirender_wgpu::required_features(),
            required_limits: nirender_wgpu::fixed_limits(),
            ..Default::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))
            .map(nirender_wgpu::queue::Queue::pair)
            .expect("a device with the helper's features and limits");
        let mut views = view::ViewBinding::new(&device);
        let commands = nirender_wgpu::FrameCommands::default();
        let scene = nirender_wgpu::SceneView {
            device: &device,
            queue: &queue,
            commands: &commands,
            target_format: wgpu::TextureFormat::Bgra8Unorm,
            depth_format: wgpu::TextureFormat::Depth32Float,
            target_size: (64, 64),
            frame: 0,
            view_key: nirender_wgpu::ViewKey::MAIN,
            samples: 1,
            tone_at_end: false,
            view: [0.0; 16],
            projection: [0.0; 16],
            eye: [0.0; 3],
            interior: false,
            like_exterior: true,
            wireframe: false,
            fog_on: false,
            fog_color: [0.0; 4],
            fog_start: 0.0,
            fog_end: 0.0,
            sun_direction: None,
            sun_color: [0.0; 3],
            sun_ambient: [0.0; 3],
            ambient: [0.0; 3],
            picture: None,
            depth: None,
            before_depth: None,
            normals: None,
            moving: None,
            still_depth: None,
            lights: None,
        };

        let (mut land, root) = land_with_no_data("gpu");
        land.lights = Some(distant_lights::DistantLights::with_glows(&scene, &views.layout, 4));
        let light = lamp_grid::LampBinding::new(&device);
        views.refresh(&device, &light);
        // The statics with the GPU objects of a catalog of one place, as after the load (W215: N5, N6).
        let document = ConfigDocument::open(root.join(FILE_NAME));
        let (mut statics, late) = statics::Statics::with_late_catalog(&document, b"W215 set free");
        statics.set_views(&views);
        late.arrive();
        statics.finish_load(&scene);
        land.statics = Some(statics);
        let before = land.views_live_bytes();
        assert_eq!(before, 0, "no spare: the main view's own sets are not counted");

        // Every part that this land can have for the spare 2: its glow set (number 3), its post state and its grass set.
        let spare = 2;
        assert!(land.lights.as_mut().unwrap().ensure_set(&device, spare + 1) > 0);
        land.post_places.resize_with(spare + 1, || None);
        land.post_places[spare] = Some(post::PostView::place_with_textures(&device, (64, 64)));
        let statics = land.statics.as_mut().unwrap();
        let grass_wanted = statics.grass_set_bytes_needed(spare);
        assert!(
            grass_wanted > 0,
            "the statics have their GPU objects, and the spare has no grass set yet"
        );
        assert_eq!(
            statics.ensure_grass_set(&device, spare),
            grass_wanted,
            "the grass set of the spare is made"
        );
        assert_eq!(
            statics.grass_set_bytes_needed(spare),
            0,
            "the grass set of the spare is there"
        );
        // The view binding of the land holds the two view groups of the spare, as the first frame of a view of its own makes them.
        assert!(views.ensure_set(&device, &light, spare));
        assert!(views.group(view::tier(spare)).is_some() && views.group(view::tier_game(spare)).is_some());
        land.view_binding = Some(views);
        let glow_bytes = land.lights.as_ref().unwrap().views_bytes();
        let post_bytes = land.post_places[spare].as_ref().unwrap().bytes();
        let statics_bytes = land.statics.as_ref().unwrap().views_bytes();
        assert!(
            glow_bytes > 0 && post_bytes > 0 && statics_bytes == grass_wanted,
            "the three parts have bytes: {glow_bytes}, {post_bytes} and {statics_bytes} (the grass set {grass_wanted})"
        );
        assert_eq!(
            land.views_live_bytes(),
            glow_bytes + post_bytes + statics_bytes,
            "the bytes of the views count the glows, the post states and the statics"
        );

        land.tier_views.creation_failed();
        assert!(land.tier_views.held());
        land.free_sets(spare);

        assert!(
            !land.lights.as_ref().unwrap().has_set(spare + 1),
            "the glow set of the spare is gone"
        );
        assert!(land.post_places[spare].is_none(), "the post state of the spare is gone");
        let statics = land.statics.as_ref().unwrap();
        assert_eq!(
            statics.grass_set_bytes_needed(spare),
            grass_wanted,
            "the grass set of the spare is gone"
        );
        assert_eq!(
            statics.views_bytes(),
            0,
            "the statics have no bytes of the views after the free"
        );
        let views = land.view_binding.as_ref().unwrap();
        assert!(
            views.group(view::tier(spare)).is_none() && views.group(view::tier_game(spare)).is_none(),
            "the view groups of the spare are gone"
        );
        assert!(views.group(view::MAIN).is_some(), "the main view's group stays");
        assert_eq!(
            land.views_live_bytes(),
            before,
            "the bytes are back to what they were before the spare"
        );
        assert!(!land.tier_views.held(), "a free of a set ends the hold");
        std::fs::remove_dir_all(&root).ok();
    }
}

#[cfg(test)]
mod interior_start_tests {
    use super::super::*;

    /// An interior cell of the distant land data, by the name the game has for it.
    const INTERIOR: &[u8] = b"Mournhold, Godsreach";

    /// A session that starts in an interior cell with statics, whose catalog comes after the
    /// first world frame (W234): the frame takes the catalog, and the cell is a distant cell from
    /// then on. With the catalog taken only in the distant path (behind the `distant_cell` gate
    /// of `before_world`) or in a wait on the loading screen, the cell never became one.
    /// `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn an_interior_start_takes_a_late_catalog_and_becomes_a_distant_cell() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        // The features and the limits that the helper asks for: the frame makes the post chain too.
        let descriptor = wgpu::DeviceDescriptor {
            required_features: nirender_wgpu::required_features(),
            required_limits: nirender_wgpu::fixed_limits(),
            ..Default::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))
            .map(nirender_wgpu::queue::Queue::pair)
            .expect("a device with the helper's features and limits");
        let commands = nirender_wgpu::FrameCommands::default();
        let scene = nirender_wgpu::SceneView {
            device: &device,
            queue: &queue,
            commands: &commands,
            target_format: wgpu::TextureFormat::Bgra8Unorm,
            depth_format: wgpu::TextureFormat::Depth32Float,
            target_size: (64, 64),
            frame: 0,
            view_key: nirender_wgpu::ViewKey::MAIN,
            samples: 1,
            tone_at_end: false,
            view: [0.0; 16],
            projection: [0.0; 16],
            eye: [0.0; 3],
            interior: true,
            like_exterior: false,
            wireframe: false,
            fog_on: false,
            fog_color: [0.0; 4],
            fog_start: 0.0,
            fog_end: 0.0,
            sun_direction: None,
            sun_color: [0.0; 3],
            sun_ambient: [0.0; 3],
            ambient: [0.0; 3],
            picture: None,
            depth: None,
            before_depth: None,
            normals: None,
            moving: None,
            still_depth: None,
            lights: None,
        };

        let (mut land, root) = super::set_free_tests::land_with_no_data("late-catalog");
        // The game side has said hello: a frame without one stops the helper.
        land.hello = Some("test".to_string());
        let document = ConfigDocument::open(root.join(FILE_NAME));
        let (statics, late) = statics::Statics::with_late_catalog(&document, INTERIOR);
        land.statics = Some(statics);
        let mut environment: Environment = bytemuck::Zeroable::zeroed();
        environment.version = Environment::VERSION;
        environment.interior_name[..INTERIOR.len()].copy_from_slice(INTERIOR);
        land.environment = Some(environment);

        land.frame(&scene);
        assert!(
            !land.distant_cell,
            "before the catalog the interior cell is not a distant cell"
        );

        late.arrive();
        land.frame(&scene);
        assert!(
            land.distant_cell,
            "the frame after the catalog came takes it, and the interior cell is a distant cell"
        );

        // Another interior cell, not in the data, is not one.
        environment.interior_name = [0; 64];
        environment.interior_name[..4].copy_from_slice(b"Cell");
        land.environment = Some(environment);
        land.frame(&scene);
        assert!(
            !land.distant_cell,
            "an interior cell that the data does not have is not a distant cell"
        );
        std::fs::remove_dir_all(&root).ok();
    }
}

#[cfg(test)]
mod frame_value_tests {
    use super::super::*;

    /// A device with the helper's features and limits: the frame makes the post chain too.
    struct TestDevice {
        device: wgpu::Device,
        queue: nirender_wgpu::queue::Queue,
        commands: nirender_wgpu::FrameCommands,
    }

    impl TestDevice {
        fn new() -> TestDevice {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            let adapter =
                pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
            let descriptor = wgpu::DeviceDescriptor {
                required_features: nirender_wgpu::required_features(),
                required_limits: nirender_wgpu::fixed_limits(),
                ..Default::default()
            };
            let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))
                .map(nirender_wgpu::queue::Queue::pair)
                .expect("a device with the helper's features and limits");
            TestDevice {
                device,
                queue,
                commands: nirender_wgpu::FrameCommands::default(),
            }
        }

        /// The world scene of an exterior cell, 64 x 64 pixels.
        fn scene(&self) -> SceneView<'_> {
            nirender_wgpu::SceneView {
                device: &self.device,
                queue: &self.queue,
                commands: &self.commands,
                target_format: wgpu::TextureFormat::Bgra8Unorm,
                depth_format: wgpu::TextureFormat::Depth32Float,
                target_size: (64, 64),
                frame: 0,
                view_key: nirender_wgpu::ViewKey::MAIN,
                samples: 1,
                tone_at_end: false,
                view: [0.0; 16],
                projection: [0.0; 16],
                eye: [0.0; 3],
                interior: false,
                like_exterior: false,
                wireframe: false,
                fog_on: false,
                fog_color: [0.0; 4],
                fog_start: 0.0,
                fog_end: 0.0,
                sun_direction: None,
                sun_color: [0.0; 3],
                sun_ambient: [0.0; 3],
                ambient: [0.0; 3],
                picture: None,
                depth: None,
                before_depth: None,
                normals: None,
                moving: None,
                still_depth: None,
                lights: None,
            }
        }
    }

    /// The game's draws of a test: none.
    struct NoDraws;

    impl Replay for NoDraws {
        fn replay(&mut self, _pass: &mut wgpu::RenderPass<'static>, _view: &nirender_wgpu::ReplayView) {}

        fn count(&self) -> usize {
            0
        }
    }

    /// A DDS file of one RGBA pixel, as `dds_layout` reads it.
    fn one_pixel_dds() -> Vec<u8> {
        let mut dds = super::dds_tests::dds_head(1, 1, 1, None);
        dds.extend([0u8; 4]);
        dds
    }

    /// A load of the terrain with no mesh: enough for the terrain's GPU objects.
    fn loaded_terrain() -> Loaded {
        Loaded {
            terrain: TerrainFile::default(),
            atlas: one_pixel_dds(),
            material: one_pixel_dds(),
            material_flags: one_pixel_dds(),
            patch_albedo: one_pixel_dds(),
            blend_patterns: one_pixel_dds(),
        }
    }

    /// A live session with distant land on in the settings and the load of the terrain under
    /// way: the load ends when the sender sends it, as the loader thread does.
    fn land_with_a_load(tag: &str) -> (DistantLand, PathBuf, std::sync::mpsc::Sender<Result<Loaded, String>>) {
        let (mut land, root) = super::set_free_tests::land_with_no_data(tag);
        // The game side has said hello: a frame without one stops the helper.
        land.hello = Some("test".to_string());
        land.synchronous = false;
        let (sender, receiver) = channel();
        land.loading = Some(receiver);
        land.settings = Some(Settings {
            version: Settings::VERSION,
            flags: USE_DISTANT_LAND,
            ..bytemuck::Zeroable::zeroed()
        });
        (land, root, sender)
    }

    /// `before_world` in a pass of its own: true when it drew the distant land.
    fn before_world(land: &mut DistantLand, scene: &SceneView) -> bool {
        let size = wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        };
        let attachment = |format| {
            scene
                .device
                .counted_texture(&wgpu::TextureDescriptor {
                    label: Some("a test's target"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .counted_view(&wgpu::TextureViewDescriptor::default())
        };
        let color = attachment(scene.target_format);
        let depth = attachment(scene.depth_format);
        let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("a test's frame"),
        });
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("a test's world"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        let drew = land.before_world(scene, &mut pass, &mut NoDraws);
        drop(pass);
        scene.queue.submit([encoder.finish()]);
        drew
    }

    /// W576: the post chain gets the night of the environment in `switches.y`, for a port that
    /// sets a look by the hour (Ultra Bloom's exposure). The null: a day gives 0.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_gets_the_night() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root) = super::set_free_tests::land_with_no_data("night");
        for night in [0.7, 0.0] {
            land.environment = Some(Environment {
                version: Environment::VERSION,
                night,
                ..bytemuck::Zeroable::zeroed()
            });
            match land.post_inputs(&scene) {
                Ok((variables, _, _)) => assert_eq!(variables.switches[1], night),
                Err(_) => panic!("no inputs of the post chain with an environment"),
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// W341 step B, acceptance 1: a load of the terrain that ends between `frame` and
    /// `before_world` draws no land in that frame. The frame's answers said "no terrain", so its
    /// blend, fog and sky are those of a frame without the land. The next frame draws it. On the
    /// code before step B, `before_world` asks again, finishes the load, and draws the land: this
    /// test fails there. `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_load_that_ends_after_the_frame_counts_from_the_next_frame() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root, sender) = land_with_a_load("load-after-frame");

        let parameters = land.frame(&scene);
        assert!(!parameters.blend, "the load has not ended: the frame has no distant land");
        sender.send(Ok(loaded_terrain())).unwrap();
        assert!(
            !before_world(&mut land, &scene),
            "the load ended after the frame: the land waits for the next frame"
        );

        let parameters = land.frame(&scene);
        assert!(parameters.blend, "the next frame has the terrain");
        assert!(before_world(&mut land, &scene), "and draws it");
        std::fs::remove_dir_all(&root).ok();
    }

    /// The smoothing over time needs no sun's shadow: with the shadows off, and with distant land off, a
    /// frame asks for the picture, the depth and the things that move, and its `post` writes the smoothed
    /// picture into the target. With the tunable off, a frame asks for none of it.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_smoothing_over_time_works_without_shadows() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        let (mut land, root) = crate::renderer::tests::set_free_tests::land_with_no_data("smoothing-no-shadows");
        land.shadows_enabled = false;
        // A frame asks for the hello of d3d8.dll.
        land.hello = Some("test".into());
        let plain = land.frame(&scene);
        assert!(!plain.moving && land.smoothing_frame.is_none());

        land.tunables.command("set smooth.on 1");
        let view = |format, usage| {
            gpu.device
                .counted_texture(&wgpu::TextureDescriptor {
                    label: Some("test"),
                    size: wgpu::Extent3d {
                        width: 64,
                        height: 64,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .counted_view(&Default::default())
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let picture = view(wgpu::TextureFormat::Rgba16Float, attachment);
        let depth = view(wgpu::TextureFormat::Depth32Float, attachment);
        let target = view(scene.target_format, attachment);
        for frame in 1..4 {
            scene.frame = frame;
            (scene.picture, scene.depth) = (None, None);
            let parameters = land.frame(&scene);
            assert!(parameters.post && parameters.moving);
            assert!(
                !land.shadow_in_frame && land.temporal_frame.is_none(),
                "no shadow in the frame"
            );
            let reads = land.reads(ReadingCall::Post);
            assert!(reads.picture && reads.depth);
            (scene.picture, scene.depth) = (Some(&picture), Some(&depth));
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            land.post(&scene, &mut encoder, &target);
            gpu.queue.submit([encoder.finish()]);
        }
        let smoothing = land.smoothing.as_ref().expect("the resolves made it");
        assert_eq!((smoothing.resolves, smoothing.resets), (3, 1));
        std::fs::remove_dir_all(&root).ok();
    }

    /// W341 step B, acceptance 1: distant land that goes off after `frame` (a rejection of the
    /// statics, a settings record that `after_frame` applies) is still drawn by that frame's
    /// `before_world`: the frame's blend, fog and sky were made for the land. It is off from the
    /// next frame. On the code before step B, `before_world` reads the field again and leaves the
    /// land out: this test fails there.
    #[test]
    #[ignore = "needs a GPU"]
    fn distant_land_that_goes_off_after_the_frame_counts_from_the_next_frame() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root, sender) = land_with_a_load("off-after-frame");
        sender.send(Ok(loaded_terrain())).unwrap();

        let parameters = land.frame(&scene);
        assert!(
            parameters.blend,
            "the load ended before the frame: the frame has distant land"
        );
        land.enabled = false;
        assert!(
            before_world(&mut land, &scene),
            "the frame said distant land: its before_world draws the land"
        );

        let parameters = land.frame(&scene);
        assert!(!parameters.blend, "the next frame has distant land off");
        assert!(!before_world(&mut land, &scene), "and draws no land");
        std::fs::remove_dir_all(&root).ok();
    }

    /// W341 step B, acceptance 1, the second case: a frame under a menu after a world frame. Its
    /// `before_world` takes "under a menu", and not the answers of the world frame before it: the
    /// frame's value is written on each path of `frame`, the early return of a menu too. It passes
    /// on the code before step B, where `before_world` reads `menu_reuse`.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_frame_under_a_menu_after_a_world_frame_draws_no_land() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root, sender) = land_with_a_load("menu-after-world");
        sender.send(Ok(loaded_terrain())).unwrap();
        assert!(land.frame(&scene).blend, "the world frame has distant land");
        assert!(before_world(&mut land, &scene), "and draws it");

        // A menu that shows the picture kept under it (`menu_caching`).
        land.settings = Some(Settings {
            version: Settings::VERSION,
            flags: USE_DISTANT_LAND | USE_MENU_CACHING,
            ..bytemuck::Zeroable::zeroed()
        });
        let mut environment: Environment = bytemuck::Zeroable::zeroed();
        environment.version = Environment::VERSION;
        environment.flags = 64;
        land.environment = Some(environment);
        land.menu_kept = true;
        let parameters = land.frame(&scene);
        assert!(parameters.post && !parameters.blend, "the menu frame shows the kept picture");
        assert!(!before_world(&mut land, &scene), "under a menu: no land");
        std::fs::remove_dir_all(&root).ok();
    }

    /// W648 (b) step 1: a frame with no world and no wait (the main menu) puts the terrain on
    /// the GPU when the loader thread is done, one time. Before the end of the load it does
    /// nothing. On the code before step 1, `after_frame` returns at once with no wait, and the
    /// terrain stays off the GPU until a world frame or a wait: this test fails there.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_menu_frame_puts_the_terrain_on_the_gpu() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let (mut land, root, sender) = land_with_a_load("menu-frame-load");
        assert!(land.prefetch.is_none(), "no wait: a menu frame");

        land.after_frame(&scene);
        assert!(
            land.loading.is_some() && land.gpu.is_none(),
            "the load has not ended: nothing to do"
        );

        sender.send(Ok(loaded_terrain())).unwrap();
        land.after_frame(&scene);
        assert!(land.loading.is_none(), "the menu frame took the end of the load");
        assert!(land.gpu.is_some(), "and made the terrain's GPU objects");

        land.after_frame(&scene);
        assert!(
            land.loading.is_none() && land.gpu.is_some(),
            "a later menu frame changes nothing"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    /// W814: the land and the view's ambient light (`frame_view`), the clouds values of the sky
    /// (`sky`), the sun of the water (`water_frame_of`) and the grass take the game's sun and
    /// ambient light in each mode of the light for each pixel. Before W814, the weather's
    /// multipliers of MGE XE scaled them while that light was on (W319). Binary fractions: exact
    /// in f32.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_parts_take_the_games_light_in_each_mode_of_the_light_for_each_pixel() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.like_exterior = true;
        scene.projection = [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, -1.0, 0.0,
        ];
        scene.sun_direction = Some([0.0, 0.6, -0.8]);
        scene.sun_color = [0.75, 0.625, 0.5];
        scene.sun_ambient = [0.25, 0.375, 0.5];
        scene.ambient = [0.25, 0.125, 0.0];
        let (mut land, root) = super::set_free_tests::land_with_no_data("w319-multipliers");
        let mut environment: Environment = bytemuck::Zeroable::zeroed();
        environment.version = Environment::VERSION;
        environment.flags = 8;
        land.environment = Some(environment);
        land.interior = false;
        land.facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };

        // The sun colour and the ambient light (red, green, blue) of each part. The water has
        // no ambient light of its own.
        let parts = |land: &mut DistantLand| {
            let view = land.frame_view(&scene, &scene.projection);
            let sky = land.sky(&scene).expect("a sky with the scattering");
            let water = land.water_frame_of(&scene, None).expect("a water frame");
            let grass = land.grass_frame(&scene);
            let rgb = |v: [f32; 4]| [v[0], v[1], v[2]];
            [
                ("land", rgb(view.sun_color), Some(rgb(view.ambient))),
                ("sky", rgb(sky[7]), Some([sky[3][3], sky[4][3], sky[5][3]])),
                ("water", water.sun_color, None),
                ("grass", rgb(grass.sun_color), Some(rgb(grass.ambient))),
            ]
        };
        let (sun, ambient) = ([0.75, 0.625, 0.5], [0.5, 0.5, 0.5]);
        let cases = [
            ("per-pixel light off", (false, false)),
            ("per-pixel light in interiors only, in an exterior", (true, true)),
            ("per-pixel light on", (true, false)),
        ];
        for (case, (on, interiors_only)) in cases {
            land.per_pixel = PixelLight {
                on,
                interiors_only,
                fade: 0.0,
                original: false,
            };
            for (part, part_sun, part_ambient) in parts(&mut land) {
                assert_eq!(part_sun, sun, "{case}: the sun of the {part}");
                if let Some(part_ambient) = part_ambient {
                    assert_eq!(part_ambient, ambient, "{case}: the ambient light of the {part}");
                }
            }
        }
        std::fs::remove_dir_all(&root).ok();
    }

    // W341 step C, piece C1: which values the post chain takes, and when. The numbers are binary
    // fractions or whole numbers, so the checks are exact.

    /// A camera of the game with its near plane at 1.
    const GAME_PROJECTION: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, -1.0, 0.0,
    ];

    /// A record above the water, with the sun visible and the linear fog.
    fn day_record() -> Environment {
        Environment {
            version: Environment::VERSION,
            fog_start: 100.0,
            fog_end: 200.0,
            fog_exp_start: 300.0,
            fog_exp_divisor: 400.0,
            fog_near_start: 500.0,
            fog_near_end: 600.0,
            nice_weather: 0.5,
            sun_pos: [0.5, 0.25, 0.75],
            fog_col_far: [0.125, 0.25, 0.375],
            time: 10.0,
            sun_vis: 1.0,
            has_water: 1,
            water_plane: 64.0,
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// A record under water, with the sun not visible and the exponential fog, in a cell without
    /// water. Each value of [`RecordValues`] differs from that of [`day_record`].
    fn night_record() -> Environment {
        Environment {
            version: Environment::VERSION,
            flags: 1 | 2,
            fog_start: 1100.0,
            fog_end: 1200.0,
            fog_exp_start: 1300.0,
            fog_exp_divisor: 1400.0,
            fog_near_start: 1500.0,
            fog_near_end: 1600.0,
            nice_weather: 1.0,
            sun_pos: [0.25, 0.5, 0.125],
            fog_col_far: [0.5, 0.625, 0.75],
            time: 20.0,
            night: 1.0,
            precipitation: 1.5,
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// What the post chain takes from the record, for a scene without a sun direction, with
    /// distant land on in a cell that has it.
    #[derive(Debug, PartialEq)]
    struct RecordValues {
        sun_vis: f32,
        sun_vector: [f32; 3],
        time: f32,
        water_level: f32,
        sun_pos: [f32; 3],
        under_water: f32,
        far_fog: [f32; 3],
        fog: [f32; 4],
        /// The exponential fog, the night and the precipitation.
        switches: [f32; 3],
        /// The flags of the water and of the sun.
        flags: u32,
        /// The chain has the depth of the distant land.
        distant: bool,
    }

    const DAY_VALUES: RecordValues = RecordValues {
        sun_vis: 1.0,
        sun_vector: [-0.5, -0.25, -0.75],
        time: 10.0,
        water_level: 64.0,
        sun_pos: [0.5, 0.25, 0.75],
        under_water: 0.0,
        far_fog: [0.125, 0.25, 0.375],
        fog: [100.0, 200.0, 500.0, 600.0],
        switches: [0.0, 0.0, 0.0],
        flags: 16 | 32,
        distant: true,
    };

    const NIGHT_VALUES: RecordValues = RecordValues {
        sun_vis: 0.333,
        // The direction of the light is the one before the turn at the horizon.
        sun_vector: [-0.25, -0.5, 0.125],
        time: 20.0,
        water_level: -1.0e9,
        sun_pos: [0.25, 0.5, 0.125],
        under_water: 1.0,
        far_fog: [0.5, 0.625, 0.75],
        fog: [1300.0, 1400.0, 1500.0, 1600.0],
        switches: [1.0, 1.0, 1.5],
        flags: 8 | 64,
        distant: false,
    };

    /// A record comes as the game's stream brings it.
    fn feed(land: &mut DistantLand, record: &Environment) {
        land.data(ENVIRONMENT_ID, bytemuck::bytes_of(record));
    }

    fn post_values(land: &DistantLand, scene: &SceneView) -> (post::Variables, u32, Option<[f32; 2]>) {
        land.post_inputs(scene)
            .unwrap_or_else(|reason| panic!("no inputs of the post chain: {reason}"))
    }

    /// The four fog distances of the post chain: the start and the end (with the exponential fog,
    /// its start and its divisor), then the near start and the near end.
    fn fog_values(variables: &post::Variables) -> [f32; 4] {
        [
            variables.fogcol[3],
            variables.fognearcol[3],
            variables.fog_near[0],
            variables.fog_near[1],
        ]
    }

    fn record_values(land: &DistantLand, scene: &SceneView) -> RecordValues {
        let (variables, flags, distant) = post_values(land, scene);
        let xyz = |v: [f32; 4]| [v[0], v[1], v[2]];
        RecordValues {
            sun_vis: variables.eyevec[3],
            sun_vector: xyz(variables.sunvec),
            time: variables.sunvec[3],
            water_level: variables.suncol[3],
            sun_pos: xyz(variables.sunpos),
            under_water: variables.sunpos[3],
            far_fog: xyz(variables.fogcol),
            fog: fog_values(&variables),
            switches: xyz(variables.switches),
            flags: flags & (8 | 16 | 32 | 64),
            distant: distant.is_some(),
        }
    }

    /// Each call of the post chain takes the newest record, also one that came after `frame`: a
    /// second world scene in one frame brings a new record and no new `frame`.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_takes_the_newest_record_at_each_call() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root, _load) = land_with_a_load("w341-newest-record");
        feed(&mut land, &day_record());
        land.frame(&scene);
        assert!(land.facts.on && land.facts.cell, "distant land is on in the frame");
        assert_eq!(record_values(&land, &scene), DAY_VALUES, "the record of the frame");

        feed(&mut land, &night_record());
        assert_eq!(record_values(&land, &scene), NIGHT_VALUES, "a record after the frame");

        feed(&mut land, &day_record());
        assert_eq!(record_values(&land, &scene), DAY_VALUES, "one more record");
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The newest record goes with the facts of the last `frame`, not with the settings as they
    /// are at the call: a view of its own can come before the `frame` of its frame.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_takes_the_facts_of_the_last_frame() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_on = true;
        scene.fog_start = 44.0;
        scene.fog_end = 54.0;
        let (mut land, root, _load) = land_with_a_load("w341-facts-of-the-frame");
        let without_distant_land = RecordValues {
            fog: [44.0, 54.0, 44.0, 54.0],
            distant: false,
            ..DAY_VALUES
        };
        for (on, expected) in [(true, DAY_VALUES), (false, without_distant_land)] {
            land.settings = Some(Settings {
                version: Settings::VERSION,
                flags: if on { USE_DISTANT_LAND } else { 0 },
                ..bytemuck::Zeroable::zeroed()
            });
            feed(&mut land, &night_record());
            land.frame(&scene);
            assert_eq!((land.facts.on, land.facts.cell), (on, true), "the facts of the frame");

            land.enabled = !on;
            feed(&mut land, &day_record());
            assert_eq!(record_values(&land, &scene), expected, "distant land on in the frame: {on}");
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Each call of the post chain takes the fog distances of its own scene when distant land is
    /// off or the cell has none, and those of the record otherwise. With the fog of the game off,
    /// no pixel reaches them. No `frame` comes before the calls.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_takes_the_fog_distances_of_its_scene_without_distant_land() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = |fog: Option<(f32, f32)>| {
            let mut scene = gpu.scene();
            scene.projection = GAME_PROJECTION;
            scene.fog_on = fog.is_some();
            // Not 0 with the fog off: these values must not show.
            (scene.fog_start, scene.fog_end) = fog.unwrap_or((7.0, 9.0));
            scene
        };
        let exp_start_off = 1.0e9 / 4.4;
        // Each scene with its distances for the linear and for the exponential fog.
        let scenes = [
            (
                "the first scene",
                scene(Some((44.0, 54.0))),
                [44.0, 54.0, 44.0, 54.0],
                [10.0, 10.0, 44.0, 54.0],
            ),
            (
                "the second scene",
                scene(Some((88.0, 108.0))),
                [88.0, 108.0, 88.0, 108.0],
                [20.0, 20.0, 88.0, 108.0],
            ),
            (
                "the fog off",
                scene(None),
                [1.0e9, 2.0e9, 1.0e9, 2.0e9],
                [exp_start_off, (2.0e9 - exp_start_off) / 4.4, 1.0e9, 2.0e9],
            ),
        ];
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-fog-of-the-scene");
        for (on, cell) in [(false, false), (false, true), (true, false), (true, true)] {
            land.facts = DistantFacts {
                on,
                cell,
                terrain: true,
                like_exterior: true,
            };
            for (name, scene, linear, exponential) in &scenes {
                for (record, of_record, of_scene) in [
                    (day_record(), DAY_VALUES.fog, *linear),
                    (night_record(), NIGHT_VALUES.fog, *exponential),
                ] {
                    feed(&mut land, &record);
                    let (variables, _, _) = post_values(&land, scene);
                    let expected = if on && cell { of_record } else { of_scene };
                    assert_eq!(
                        fog_values(&variables),
                        expected,
                        "{name}, distant land on: {on}, a cell with it: {cell}, flags {}",
                        record.flags
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Two calls of the post chain with the same record: each takes the eye, the light, the fog
    /// colour, the size and the kind of place of its own scene, and the sun of the scene. After a
    /// scene with a sun direction, one without it takes
    /// the direction from the record. The depth terms are those of the scene's own projection.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_takes_the_values_of_its_scene_at_each_call() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut main = gpu.scene();
        main.projection = GAME_PROJECTION;
        main.eye = [1.0, 2.0, 3.0];
        main.like_exterior = true;
        main.fog_color = [0.125, 0.25, 0.375, 1.0];
        main.sun_direction = Some([0.0, 0.5, -0.5]);
        main.sun_color = [0.75, 0.625, 0.5];
        main.sun_ambient = [0.25, 0.375, 0.5];
        main.ambient = [0.25, 0.125, 0.0];
        let mut view = gpu.scene();
        view.projection = GAME_PROJECTION;
        // A near plane at 128. One below 64 gives the land the same near plane as that of `main`.
        view.projection[14] = -128.0;
        view.target_size = (32, 16);
        view.eye = [4.0, 5.0, 6.0];
        view.interior = true;
        view.fog_color = [0.5, 0.625, 0.75, 1.0];
        view.sun_color = [0.25, 0.125, 0.0625];
        view.ambient = [0.125, 0.0625, 0.03125];

        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-values-of-the-scene");
        land.facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };
        land.per_pixel = PixelLight {
            on: true,
            interiors_only: false,
            fade: 0.0,
            original: false,
        };
        let mut record = day_record();
        // The record's eye: the post chain does not take it.
        record.eye = [7.0, 8.0, 9.0];
        feed(&mut land, &record);

        let xyz = |v: [f32; 4]| [v[0], v[1], v[2]];
        let values = |scene: &SceneView| {
            let (variables, flags, distant) = post_values(&land, scene);
            assert_eq!(
                distant,
                Some(nirender_wgpu::depth::terms(&land.land_projection(scene))),
                "the depth terms of the scene"
            );
            (
                [
                    xyz(variables.eyepos),
                    xyz(variables.fognearcol),
                    xyz(variables.sunvec),
                    xyz(variables.suncol),
                    xyz(variables.sunamb),
                ],
                variables.sunamb[3],
                [variables.fog_near[2], variables.fog_near[3]],
                flags & (1 | 2 | 4),
            )
        };
        let of_main = (
            [
                [1.0, 2.0, 3.0],
                [0.125, 0.25, 0.375],
                [0.0, 0.5, -0.5],
                [0.75, 0.625, 0.5],
                [0.5, 0.5, 0.5],
            ],
            0.0,
            [1.0 / 64.0, 1.0 / 64.0],
            2,
        );
        let of_view = (
            [
                [4.0, 5.0, 6.0],
                [0.5, 0.625, 0.75],
                DAY_VALUES.sun_vector,
                [0.25, 0.125, 0.0625],
                [0.125, 0.0625, 0.03125],
            ],
            1.0,
            [1.0 / 32.0, 1.0 / 16.0],
            1,
        );
        assert_eq!(values(&main), of_main, "the main view");
        assert_eq!(values(&view), of_view, "a view of its own");
        assert_eq!(values(&main), of_main, "the main view again");
        assert_ne!(
            land.land_projection(&main),
            land.land_projection(&view),
            "the two scenes have different depth terms"
        );
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Two rules of the post chain are not those of a view of the land. The far fog colour of the
    /// post chain is always that of the record, and the view has the colour of the scene in a
    /// plain interior. The post chain has the exponential fog with flag 1 alone. The view also
    /// needs a camera above the water (no flag 2) and a frame in a place like an exterior.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_has_its_own_far_fog_and_exponential_rules() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_color = [0.5, 0.625, 0.75, 1.0];
        let [red, green, blue] = DAY_VALUES.far_fog;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-post-and-view");
        for scene_like_exterior in [true, false] {
            scene.like_exterior = scene_like_exterior;
            scene.interior = !scene_like_exterior;
            for frame_like_exterior in [true, false] {
                land.facts.like_exterior = frame_like_exterior;
                for flags in 0..4 {
                    feed(&mut land, &Environment { flags, ..day_record() });
                    let (variables, _, _) = post_values(&land, &scene);
                    let view = land.frame_view(&scene, &scene.projection);
                    let case = format!("scene {scene_like_exterior}, frame {frame_like_exterior}, flags {flags}");

                    assert_eq!(variables.fogcol[..3], [red, green, blue], "{case}: the far fog of the post");
                    let of_view = if scene_like_exterior {
                        [red, green, blue, 1.0]
                    } else {
                        scene.fog_color
                    };
                    assert_eq!(view.fog_color, of_view, "{case}: the far fog of the view");

                    let exponential = |on: bool| if on { 1.0 } else { 0.0 };
                    assert_eq!(
                        variables.switches[0],
                        exponential(flags & 1 != 0),
                        "{case}: the exponential fog of the post"
                    );
                    assert_eq!(
                        view.flags[0],
                        exponential(flags == 1 && frame_like_exterior),
                        "{case}: the exponential fog of the view"
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// A shader of a mod compiles on the thread of the chain (W676): it is not in the chain in the
    /// frame that asks, and it comes with a later one. A reload keeps the old shader until the new
    /// one is there; a reload that does not compile takes it out. Two reloads while the thread
    /// works give the newest file.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_shader_of_a_mod_compiles_on_the_thread_of_the_chain() {
        use std::sync::{Arc, Mutex};
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let good = |text: &str| {
            format!(
                "//! interface: mge-xe-wgsl 1\n//! passes: main_ps\n@fragment fn main_ps(in: Quad) -> @location(0) vec4f {{\n    return {text};\n}}\n"
            )
        };
        let file = Arc::new(Mutex::new(good("vec4f(1.0)")));
        // Held by the test, the thread waits for its file: the answer cannot come before the check.
        let reader = {
            let file = file.clone();
            move |path: &str| (path == "shaders/XEshaders/w676.wgsl").then(|| file.lock().unwrap().clone().into_bytes())
        };
        let waves = water::flat_wave_texture(&scene);
        let mut post = Post::new(&scene, &[], waves, &|_| None, 1.0, None);
        post.compile_in_background(Box::new(reader));
        let state = |reloads| post::ShaderState {
            name: "w676".to_string(),
            enabled: true,
            priority: None,
            reloads,
            values: Vec::new(),
        };
        let not_here = |_: &str| -> Option<Vec<u8>> { panic!("the frame thread reads no file") };
        // The frames until a shader comes, as the renderer runs them.
        let wait = |post: &mut Post, reloads| {
            for _ in 0..2000 {
                let names = post.take_made(&scene);
                if !names.is_empty() {
                    assert_eq!(names, ["w676"]);
                    post.set_state(&scene, &state(reloads), &not_here);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("the shader did not come in 10 s");
        };

        let held = file.lock().unwrap();
        post.set_state(&scene, &state(0), &not_here);
        assert!(
            post.take_made(&scene).is_empty() && post.is_empty(),
            "the frame does not wait"
        );
        drop(held);
        wait(&mut post, 0);
        assert!(!post.is_empty());
        assert!(
            post.status.text().contains("shader w676\nloads 1\nok"),
            "{}",
            post.status.text()
        );

        // Two reloads; the thread has the first one when the second comes.
        let mut held = file.lock().unwrap();
        post.set_state(&scene, &state(1), &not_here);
        post.set_state(&scene, &state(2), &not_here);
        assert!(!post.is_empty(), "the old shader runs during the reload");
        *held = good("no_such_name");
        drop(held);
        wait(&mut post, 2);
        assert!(post.is_empty(), "a shader that does not compile does not run");
        // The second reload was asked again when the first came back.
        wait(&mut post, 2);
        let text = post.status.text();
        assert!(text.contains("shader w676\nloads 3\nerror"), "{text}");
        *file.lock().unwrap() = good("vec4f(0.5)");
        post.set_state(&scene, &state(3), &not_here);
        wait(&mut post, 3);
        assert!(!post.is_empty(), "a repaired shader runs again");
    }

    /// A shader that failed keeps its place among the shaders that came in: when its file is right
    /// again, the chain has the order of a new start. A reload that fails keeps the place too.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_repaired_shader_comes_back_to_its_place() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let waves = water::flat_wave_texture(&scene);
        let file = |colour: &str| {
            format!(
                "//! interface: mge-xe-wgsl 1\n//! passes: main_ps\n@fragment fn main_ps(in: Quad) -> @location(0) vec4f {{\n    return {colour};\n}}\n"
            )
            .into_bytes()
        };
        let good = |_: &str| Some(file("vec4f(1.0)"));
        let bad = |_: &str| Some(file("no_such_name"));
        let first_is_bad = |path: &str| if path.ends_with("/a.wgsl") { bad(path) } else { good(path) };
        let chain = ["a", "b", "c"].map(str::to_string);
        let mut post = Post::new(&scene, &chain, waves, &first_is_bad, 1.0, None);
        assert_eq!(post.names(), ["b", "c"]);
        let reload = |name: &str, reloads| post::ShaderState {
            name: name.to_string(),
            enabled: true,
            priority: None,
            reloads,
            values: Vec::new(),
        };
        post.set_state(&scene, &reload("a", 1), &bad);
        assert_eq!(post.names(), ["b", "c"]);
        post.set_state(&scene, &reload("a", 2), &good);
        assert_eq!(post.names(), ["a", "b", "c"]);
        post.set_state(&scene, &reload("b", 1), &bad);
        assert_eq!(post.names(), ["a", "c"]);
        post.set_state(&scene, &reload("b", 2), &good);
        assert_eq!(post.names(), ["a", "b", "c"]);
    }

    /// The picture is measured only while a shader with `requires_hdr` is on.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_measure_ends_with_its_shader() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let waves = water::flat_wave_texture(&scene);
        let read = |path: &str| {
            let hdr = path.ends_with("/hdr.wgsl");
            Some(
                format!(
                    "//! interface: mge-xe-wgsl 1\n//! passes: main_ps\n//! requires_hdr: {hdr}\n@fragment fn main_ps(in: Quad) -> @location(0) vec4f {{\n    return vec4f(1.0);\n}}\n"
                )
                .into_bytes(),
            )
        };
        let chain = ["hdr", "plain"].map(str::to_string);
        let mut post = Post::new(&scene, &chain, waves, &read, 1.0, None);
        assert!(post.needs_hdr());
        let state = |enabled| post::ShaderState {
            name: "hdr".to_string(),
            enabled,
            priority: None,
            reloads: 0,
            values: Vec::new(),
        };
        post.set_state(&scene, &state(false), &read);
        assert!(!post.needs_hdr() && !post.is_empty());
        post.set_state(&scene, &state(true), &read);
        assert!(post.needs_hdr());
    }

    /// The renderer draws the normals of the game only for a shader that runs in the frame and calls
    /// `surface_normal`: not for one without the call, not for one that is off, and not in a frame
    /// whose flags turn the shader off.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_normals_are_drawn_only_for_a_shader_that_runs_and_asks() {
        const EXTERIOR: u32 = 2;
        const INTERIOR: u32 = 1;
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let scene = gpu.scene();
        let waves = water::flat_wave_texture(&scene);
        let chain = |colour: &str| {
            let file = format!(
                "//! interface: mge-xe-wgsl 1\n//! passes: main_ps\n//! mgeflags: {INTERIOR}\n@fragment fn main_ps(in: Quad) -> @location(0) vec4f {{\n    return {colour};\n}}\n"
            );
            let read = move |path: &str| (path == "shaders/XEshaders/normals.wgsl").then(|| file.clone().into_bytes());
            Post::new(&scene, &["normals".to_string()], waves.clone(), &read, 1.0, None)
        };
        let without = chain("vec4f(1.0)");
        assert!(!without.is_empty() && !without.reads_normals(EXTERIOR));
        let mut with = chain("surface_normal(vec2i(in.position.xy))");
        assert!(!with.is_empty(), "{}", with.status.text());
        assert!(with.reads_normals(EXTERIOR));
        assert!(!with.reads_normals(INTERIOR));
        let off = post::ShaderState {
            name: "normals".to_string(),
            enabled: false,
            priority: None,
            reloads: 0,
            values: Vec::new(),
        };
        with.set_state(&scene, &off, &|_| None);
        assert!(!with.reads_normals(EXTERIOR));
    }

    /// `run_post` gives false when the chain gave an error (W766 commit 6, the Reviewer's C3 of
    /// verdict 1154): the chain wrote nothing, so the callers tone or copy the picture. The frame
    /// has the inputs of the chain (a record) and a post state, but the chain has no shader and the
    /// scene no copy of the picture: `Post::run` gives an error before its first pass.
    #[test]
    #[ignore = "needs a GPU"]
    fn run_post_gives_false_when_the_chain_gave_an_error() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w766-run-post");
        feed(&mut land, &day_record());
        post_values(&land, &scene);
        let waves = water::flat_wave_texture(&scene);
        land.post = Some(Post::new(&scene, &[], waves, &|_| None, 1.0, None));
        let target = gpu.device.counted_texture(&wgpu::TextureDescriptor {
            label: Some("run post test"),
            size: wgpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: scene.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = target.counted_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        assert!(
            !land.run_post(&scene, &mut encoder, &view, false),
            "a chain that gave an error ran"
        );
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// A shader with `before_blends` runs before the draws that blend: the solid world takes its
    /// factor, its alpha stays, and what draws after it is not darkened. The chain at the end then
    /// leaves the shader out. The null: a picture whose world did not take the factor takes it in
    /// the chain, over everything.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_shader_before_the_blends_darkens_the_solid_world_only() {
        const FILE: &str = "//! interface: mge-xe-wgsl 1
//! passes: main
//! before_blends: true

@fragment fn main(in: Quad) -> @location(0) vec4f {
    return textureSampleLevel(lastshader, point_clamp, in.tex, 0.0) * vec4f(0.5, 1.0, 0.25, 1.0);
}
";
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let side = 64u32;
        let texture = |format, usage| {
            gpu.device.counted_texture(&wgpu::TextureDescriptor {
                label: Some("before blends test"),
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let mut scene = gpu.scene();
        let depth = texture(
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let pass_depth = texture(scene.depth_format, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::TEXTURE_BINDING;
        let (target, after) = (texture(scene.target_format, usage), texture(scene.target_format, usage));
        let views = [&depth, &pass_depth, &target, &after].map(|t| t.counted_view(&Default::default()));
        let [depth_view, pass_depth_view, target_view, after_view] = &views;
        scene.projection = GAME_PROJECTION;
        scene.depth = Some(depth_view);
        let (mut land, root) = super::set_free_tests::land_with_no_data("before-blends");
        feed(&mut land, &day_record());
        post_values(&land, &scene);
        let waves = water::flat_wave_texture(&scene);
        let read = |path: &str| (path == "shaders/XEshaders/shade.wgsl").then(|| FILE.as_bytes().to_vec());
        land.post = Some(Post::new(&scene, &["shade".to_string()], waves, &read, 1.0, None));

        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        assert!(land.run_before_blends(&scene, &mut encoder), "the shader ran");
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("before blends test"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.8,
                                g: 0.8,
                                b: 0.8,
                                a: 0.4,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: pass_depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: scene.depth_format.has_stencil_aspect().then_some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Store,
                        }),
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                })
                .forget_lifetime();
            land.post.as_ref().unwrap().draw_factor(&mut pass);
        }
        gpu.queue.submit([encoder.finish()]);
        // Bgra8Unorm: blue, green, red, alpha.
        let pixel = |texture: &wgpu::Texture| {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            let readback = gpu.device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some("before blends test read"),
                size: u64::from(side * side * 4),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(side * 4),
                        rows_per_image: Some(side),
                    },
                },
                texture.size(),
            );
            gpu.queue.submit([encoder.finish()]);
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, |result| result.expect("the readback maps"));
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the device waits");
            let bytes = readback.slice(..).get_mapped_range().expect("the readback").to_vec();
            let pixels = bytes.as_chunks::<4>().0;
            assert!(pixels.iter().all(|p| *p == pixels[0]), "one colour");
            pixels[0]
        };
        assert_eq!(scene.target_format, wgpu::TextureFormat::Bgra8Unorm);
        assert_eq!(pixel(&target), [51, 204, 102, 102], "0.8 by the factor, the alpha as it was");

        // The chain at the end, on the picture that has the factor.
        let picture = target_view.clone();
        scene.picture = Some(&picture);
        for (world_done, wanted) in [(true, [51, 204, 102]), (false, [13, 204, 51])] {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            encoder.copy_texture_to_texture(target.as_image_copy(), after.as_image_copy(), target.size());
            assert!(land.run_post(&scene, &mut encoder, after_view, world_done));
            gpu.queue.submit([encoder.finish()]);
            let got = pixel(&after);
            let near = got
                .iter()
                .zip(&wanted)
                .all(|(got, wanted): (&u8, &u8)| got.abs_diff(*wanted) <= 1);
            assert!(near, "world_done {world_done}: {got:?}, not {wanted:?}");
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// `hdrframe` (W766 commit 7, the design's 3.3): a shader of the chain reads the float scene
    /// before the tone step, with its light above 1, where `lastshader` has it clamped to 1. The
    /// scene's copy holds 2.0 in red. The test shader writes `hdrframe` / 4 into red and
    /// `lastshader` / 4 into green: 0.5 and 0.25 in the 8-bit target. The null: `hdrframe` bound
    /// to `lastshader` gives 0.25 in red.
    ///
    /// The alpha of the scene's copy is 0.25: three quarters of the pixel is light of its own.
    /// `glowframe` has them, 0.75 of `lastshader`, and `lastshader` itself has the alpha 1. The test
    /// shader writes their product into blue.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_shader_of_the_chain_reads_the_light_above_1_in_hdrframe_and_the_glow_in_glowframe() {
        const FILE: &str = "//! interface: mge-xe-wgsl 1
//! passes: main
//! category: tone

@fragment fn main(in: Quad) -> @location(0) vec4f {
    let scene = textureSampleLevel(hdrframe, point_clamp, in.tex, 0.0).r;
    let clamped = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let glow = textureSampleLevel(glowframe, linear_clamp, in.tex, 0.0).r;
    return vec4f(scene / 4.0, clamped.r / 4.0, glow * clamped.a, 1.0);
}
";
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let (width, height) = (64u32, 64u32);
        let texture = |format, usage| {
            gpu.device.counted_texture(&wgpu::TextureDescriptor {
                label: Some("hdrframe test"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        // The scene's copy of the picture: (2, 0.5, 0, 0.25) in each pixel.
        let picture = texture(
            wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let texel: Vec<u8> = [2.0f32, 0.5, 0.0, 0.25]
            .into_iter()
            .flat_map(|value| half::f16::from_f32(value).to_le_bytes())
            .collect();
        gpu.queue.write_texture(
            picture.as_image_copy(),
            &texel.repeat((width * height) as usize),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 8),
                rows_per_image: Some(height),
            },
            picture.size(),
        );
        let picture_view = picture.counted_view(&Default::default());
        let depth = texture(
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth_view = depth.counted_view(&Default::default());
        let target = texture(
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let target_view = target.counted_view(&Default::default());
        let mut scene = gpu.scene();
        assert_eq!(scene.target_format, target.format(), "the target has the scene's format");
        scene.projection = GAME_PROJECTION;
        scene.picture = Some(&picture_view);
        scene.depth = Some(&depth_view);
        let (mut land, root) = super::set_free_tests::land_with_no_data("w766-hdrframe");
        feed(&mut land, &day_record());
        post_values(&land, &scene);
        let waves = water::flat_wave_texture(&scene);
        let read = |path: &str| (path == "shaders/XEshaders/w766 hdrframe.wgsl").then(|| FILE.as_bytes().to_vec());
        let chain = |tone| Post::new(&scene, &["w766 hdrframe".to_string()], waves.clone(), &read, 1.0, tone);
        let run = |land: &mut DistantLand| {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            assert!(land.run_post(&scene, &mut encoder, &target_view, false), "the chain ran");
            let readback = gpu.device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some("hdrframe test read"),
                size: u64::from(width * height * 4),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                target.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: Some(height),
                    },
                },
                target.size(),
            );
            gpu.queue.submit([encoder.finish()]);
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, |result| result.expect("the readback maps"));
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the device waits");
            readback.slice(..).get_mapped_range().expect("the readback").to_vec()
        };
        land.post = Some(chain(None));
        let bytes = run(&mut land);
        // Bgra8Unorm: blue, green, red, alpha. 0.5 is 127.5 levels and 0.25 is 63.75.
        let wrong: Vec<[u8; 4]> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|[blue, green, red, _]| {
                !(127..=128).contains(red) || !(63..=64).contains(green) || !(191..=192).contains(blue)
            })
            .copied()
            .collect();
        assert!(
            wrong.is_empty(),
            "{} pixels without hdrframe / 4 in red, lastshader / 4 in green and glowframe in blue; the first (BGRA) {:?}",
            wrong.len(),
            wrong.first()
        );
        // A curve that the chain takes later gives the picture of a chain made with it, and
        // back in "mge" the first picture.
        let mut before = bytes.clone();
        for curve in [mge_config::ToneCurve::KhronosPbrNeutral, mge_config::ToneCurve::Agx] {
            let tone = Some(tone_curve_value(curve));
            land.post.as_mut().unwrap().set_tone(&gpu.device, tone);
            let taken = run(&mut land);
            assert_ne!(taken, before, "{curve:?}");
            let old = land.post.replace(chain(tone));
            assert_eq!(run(&mut land), taken, "{curve:?}");
            land.post = old;
            before = taken;
        }
        land.post.as_mut().unwrap().set_tone(&gpu.device, None);
        assert_eq!(run(&mut land), bytes);
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Without a record the post chain has no inputs, before the first `frame` and after it. A
    /// record of another version is no record, and it does not replace one.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_post_chain_has_no_inputs_without_a_record() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root, _load) = land_with_a_load("w341-no-record");
        let other_version = Environment {
            version: Environment::VERSION + 1,
            ..night_record()
        };
        let no_record = |land: &DistantLand| land.post_inputs(&scene).err() == Some(part::NO_ENVIRONMENT);
        assert!(no_record(&land), "before the first frame");
        feed(&mut land, &other_version);
        assert!(no_record(&land), "with a record of another version");
        land.frame(&scene);
        assert!(no_record(&land), "after a frame");

        feed(&mut land, &day_record());
        feed(&mut land, &other_version);
        assert_eq!(record_values(&land, &scene), DAY_VALUES, "the last record that counts stays");
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    // W341 step C, piece C2: which fog each other reader takes. Each reader has its own rules,
    // and its own values without a record.

    /// The fog colour of the scene in the tests of C2. Its alpha is not 1, and none of its values
    /// is one of [`day_record`].
    const SCENE_FOG: [f32; 4] = [0.5, 0.625, 0.75, 0.25];

    /// A view of the land has the far fog colour of the record, with an alpha of 1, in a scene
    /// like an exterior. In a plain interior, and without a record, it has the four values of the
    /// scene. The facts of the frame do not count.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_view_takes_the_far_fog_of_the_record_in_a_scene_like_an_exterior() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_color = SCENE_FOG;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-view-far-fog");
        let [red, green, blue] = DAY_VALUES.far_fog;
        for record in [None, Some(day_record())] {
            land.environment = record;
            for scene_like_exterior in [true, false] {
                scene.like_exterior = scene_like_exterior;
                for frame_like_exterior in [true, false] {
                    land.facts.like_exterior = frame_like_exterior;
                    let expected = if record.is_some() && scene_like_exterior {
                        [red, green, blue, 1.0]
                    } else {
                        SCENE_FOG
                    };
                    assert_eq!(
                        land.frame_view(&scene, &scene.projection).fog_color,
                        expected,
                        "a record: {}, scene {scene_like_exterior}, frame {frame_like_exterior}",
                        record.is_some()
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// A view of the land has the start and the divisor of the exponential curve, and the near
    /// distances: those of the newest record with distant land on in a cell that has it, else
    /// those of its own scene. Without a record it has 0, 1 and the fog of the settings in each
    /// case, and no exponential fog.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_view_takes_the_fog_distances_of_its_call() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-view-distances");
        land.settings_fog = (7.0, 9.0);
        let exp_start_off = 1.0e9 / 4.4;
        let fog_off = [exp_start_off, (2.0e9 - exp_start_off) / 4.4, 1.0e9, 2.0e9];
        let records = [
            ("the first record", day_record(), [300.0, 400.0, 500.0, 600.0]),
            ("a newer record", night_record(), [1300.0, 1400.0, 1500.0, 1600.0]),
        ];
        for (on, cell) in [(false, false), (false, true), (true, false), (true, true)] {
            land.facts = DistantFacts {
                on,
                cell,
                terrain: true,
                like_exterior: true,
            };
            for (game_fog, of_scene) in [
                (Some((44.0, 54.0)), [10.0, 10.0, 44.0, 54.0]),
                (Some((88.0, 108.0)), [20.0, 20.0, 88.0, 108.0]),
                (None, fog_off),
            ] {
                scene.fog_on = game_fog.is_some();
                // With the fog off, its distances do not count.
                (scene.fog_start, scene.fog_end) = game_fog.unwrap_or((11.0, 13.0));
                let case = format!("distant land on: {on}, a cell with it: {cell}, the game's fog {game_fog:?}");
                land.environment = None;
                let view = land.frame_view(&scene, &scene.projection);
                assert_eq!(view.fog, [0.0, 1.0, 7.0, 9.0], "{case}: without a record");
                assert_eq!(view.flags[0], 0.0, "{case}: the exponential fog without a record");
                for (name, record, of_record) in &records {
                    feed(&mut land, record);
                    assert_eq!(
                        land.frame_view(&scene, &scene.projection).fog,
                        if on && cell { *of_record } else { of_scene },
                        "{case}: {name}"
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The grass has the four values of the scene's fog colour in each place, also without a
    /// record, and never the far fog colour of the record.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_grass_takes_the_four_values_of_the_fog_of_its_scene() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-grass-fog");
        for record in [None, Some(day_record())] {
            land.environment = record;
            for like_exterior in [true, false] {
                scene.like_exterior = like_exterior;
                for fog in [SCENE_FOG, [0.25, 0.5, 0.0, 0.75]] {
                    scene.fog_color = fog;
                    assert_eq!(
                        land.grass_frame(&scene).fog_color,
                        fog,
                        "a record: {}, like an exterior: {like_exterior}",
                        record.is_some()
                    );
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The water has the far fog colour and the sky colour of the record in a scene like an
    /// exterior. In a plain interior both are the first three values of the scene's fog colour.
    /// The facts of the frame do not count, and without a record there is no water.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_water_takes_its_far_fog_by_its_scene() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_color = SCENE_FOG;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-water-fog");
        let sky_col = [0.0625, 0.1875, 0.3125];
        let of_scene = [0.5, 0.625, 0.75];
        for scene_like_exterior in [true, false] {
            scene.like_exterior = scene_like_exterior;
            for frame_like_exterior in [true, false] {
                land.facts.like_exterior = frame_like_exterior;
                let case = format!("scene {scene_like_exterior}, frame {frame_like_exterior}");
                land.environment = None;
                assert_eq!(
                    land.water_frame_of(&scene, None).err(),
                    Some(part::NO_ENVIRONMENT),
                    "{case}: without a record"
                );
                feed(&mut land, &Environment { sky_col, ..day_record() });
                let water = land.water_frame_of(&scene, None).expect("a water frame");
                let (far, sky) = if scene_like_exterior {
                    (DAY_VALUES.far_fog, sky_col)
                } else {
                    (of_scene, of_scene)
                };
                assert_eq!(water.fog_color_far, far, "{case}: the far fog");
                assert_eq!(water.sky_color, sky, "{case}: the sky colour");
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// The sky has the far fog colour of the record, whatever the fog colour of its scene is and
    /// also in a scene that is not like an exterior: its own test reads the facts of the frame.
    /// There is no sky without flag 8, without a record, or in a frame in a plain interior.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_sky_takes_the_far_fog_of_the_record_after_its_own_test() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.fog_color = SCENE_FOG;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-sky-fog");
        let scattering = Environment {
            flags: 8,
            ..day_record()
        };
        for scene_like_exterior in [true, false] {
            scene.like_exterior = scene_like_exterior;
            let case = format!("scene {scene_like_exterior}");
            land.facts = DistantFacts {
                on: true,
                cell: true,
                terrain: true,
                like_exterior: true,
            };
            land.environment = None;
            assert!(land.sky(&scene).is_none(), "{case}: without a record");
            feed(&mut land, &day_record());
            assert!(land.sky(&scene).is_none(), "{case}: without flag 8");
            feed(&mut land, &scattering);
            let sky = land.sky(&scene).expect("a sky with the scattering");
            assert_eq!(sky[0][..3], DAY_VALUES.far_fog, "{case}: the far fog");
            land.facts.like_exterior = false;
            assert!(land.sky(&scene).is_none(), "{case}: a frame in a plain interior");
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// W341 step C, piece C4: the view and the sky each take their own answer for the scattering,
    /// also where only one of them is on. Where both are on, they have the same numbers. With the
    /// scattering off, the view has only zeros in its five values.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_view_and_the_sky_take_their_own_scattering_answers() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-scattering");
        // The scene is like an exterior, the terrain is on the GPU, the frame is like an exterior.
        let cases = [
            (true, true, true),
            (true, false, true),
            (true, true, false),
            (false, true, true),
        ];
        for flags in [0, 8] {
            feed(
                &mut land,
                &Environment {
                    flags,
                    sky_col: [0.25, 0.5, 0.75],
                    sky_scatter_far: [0.75, 0.25, 0.5, 0.5],
                    outscatter: [0.125, 0.25, 0.375],
                    inscatter: [0.5, 0.625, 0.75],
                    ..day_record()
                },
            );
            for (scene_like_exterior, terrain, frame_like_exterior) in cases {
                scene.like_exterior = scene_like_exterior;
                land.facts = DistantFacts {
                    on: true,
                    cell: true,
                    terrain,
                    like_exterior: frame_like_exterior,
                };
                let case =
                    format!("flags {flags}, scene {scene_like_exterior}, terrain {terrain}, frame {frame_like_exterior}");
                let view = land.frame_view(&scene, &scene.projection);
                let values = [view.sun_pos, view.sky, view.outscatter, view.inscatter, view.sun_altitude];
                let sky = land.sky(&scene);
                let view_on = flags == 8 && scene_like_exterior;
                let sky_on = flags == 8 && terrain && frame_like_exterior;
                assert_eq!(view.sky[3], if view_on { 1.0 } else { 0.0 }, "{case}: the view");
                assert_eq!(sky.is_some(), sky_on, "{case}: the sky");
                if !view_on {
                    assert_eq!(values, [[0.0; 4]; 5], "{case}: the values of the view");
                }
                if let Some(sky) = sky.filter(|_| view_on) {
                    assert_eq!(view.sky[..3], sky[2][..3], "{case}: the sky colour");
                    assert_eq!(view.sun_pos[..3], sky[3][..3], "{case}: the sun");
                    assert_eq!(view.outscatter[..3], sky[4][..3], "{case}: the first scatter colour");
                    assert_eq!(view.inscatter[..3], sky[5][..3], "{case}: the second scatter colour");
                    assert_eq!(view.sun_altitude, sky[6], "{case}: the altitude");
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// W341 step C, piece C5: the sky is above the water by the eye of its scene, also with the
    /// eye of the record on the other side of the plane. The next scene, with the same record, has
    /// its own answer: nothing is stored.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_sky_takes_the_eye_of_its_scene_for_the_water() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        let (mut land, root) = super::set_free_tests::land_with_no_data("w341-sky-eye");
        land.facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };
        // The plane of the record is at 64.
        for (record_height, heights) in [(63.0, [(65.0, 1.0), (64.5, 1.0)]), (65.0, [(64.0, 0.0), (63.0, 0.0)])] {
            feed(
                &mut land,
                &Environment {
                    flags: 8,
                    eye: [1.0, 2.0, record_height],
                    ..day_record()
                },
            );
            for (height, above) in heights {
                scene.eye = [4.0, 5.0, height];
                let sky = land.sky(&scene).expect("a sky with the scattering");
                assert_eq!(
                    sky[2][3], above,
                    "the record's eye at {record_height}, the scene's eye at {height}"
                );
            }
        }
        // One record, and scenes on both sides of the plane.
        for (height, above) in [(65.0, 1.0), (63.0, 0.0), (65.0, 1.0)] {
            scene.eye = [4.0, 5.0, height];
            let sky = land.sky(&scene).expect("a sky with the scattering");
            assert_eq!(sky[2][3], above, "one record, the scene's eye at {height}");
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    // W341 step C, piece C3: which sun and which ambient light each reader takes. With a sun
    // direction, the rule of the land and the rule of the grass give the same sun. Without one,
    // the game's scenes have no sun colour, and both give 0. So only these tests, with a scene
    // that the game does not make, show that the two rules differ.

    /// The sun and the ambient light of [`lit_scene`].
    const RAW_SUN: [f32; 3] = [0.75, 0.625, 0.5];
    const RAW_AMBIENT: [f32; 3] = [0.5, 0.625, 1.0];

    const SUN_DIRECTION: [f32; 3] = [0.0, 0.6, -0.8];

    /// A scene like an exterior with a sun colour and both parts of the ambient light. It has no
    /// sun direction.
    fn lit_scene(gpu: &TestDevice) -> SceneView<'_> {
        let mut scene = gpu.scene();
        scene.projection = GAME_PROJECTION;
        scene.like_exterior = true;
        scene.sun_color = RAW_SUN;
        scene.sun_ambient = [0.25, 0.375, 0.5];
        scene.ambient = [0.25, 0.25, 0.5];
        scene
    }

    /// Distant land in a frame like an exterior, with the light for each pixel on. Its record has
    /// the scattering, which the sky needs.
    fn lit_land(tag: &str) -> (DistantLand, PathBuf) {
        let (mut land, root) = super::set_free_tests::land_with_no_data(tag);
        land.facts = DistantFacts {
            on: true,
            cell: true,
            terrain: true,
            like_exterior: true,
        };
        land.per_pixel = PixelLight {
            on: true,
            interiors_only: false,
            fade: 0.0,
            original: false,
        };
        feed(
            &mut land,
            &Environment {
                flags: 8,
                ..day_record()
            },
        );
        (land, root)
    }

    /// The name of a reader, its sun colour and its ambient light. The water has no ambient light
    /// of its own.
    type ReaderLight = (&'static str, [f32; 3], Option<[f32; 3]>);

    /// What the four readers take for `scene`.
    fn taken_light(land: &mut DistantLand, scene: &SceneView) -> [ReaderLight; 4] {
        let rgb = |[red, green, blue, _]: [f32; 4]| [red, green, blue];
        let view = land.frame_view(scene, &scene.projection);
        let sky = land.sky(scene).expect("a sky with the scattering");
        let water = land.water_frame_of(scene, None).expect("a water frame");
        let grass = land.grass_frame(scene);
        [
            ("view", rgb(view.sun_color), Some(rgb(view.ambient))),
            ("sky", rgb(sky[7]), Some([sky[3][3], sky[4][3], sky[5][3]])),
            ("water", water.sun_color, None),
            ("grass", rgb(grass.sun_color), Some(rgb(grass.ambient))),
        ]
    }

    /// The light by the rules of the readers: the sun of the land for the view and the sky, the
    /// sun of the grass for the water and the grass.
    fn expected_light(land_sun: [f32; 3], grass_sun: [f32; 3], ambient: [f32; 3]) -> [ReaderLight; 4] {
        [
            ("view", land_sun, Some(ambient)),
            ("sky", land_sun, Some(ambient)),
            ("water", grass_sun, None),
            ("grass", grass_sun, Some(ambient)),
        ]
    }

    /// One line for each reader whose light is not the expected one. A test collects the lines of
    /// its cases, so that each wrong reader has its name in the result.
    fn wrong_readers(case: &str, taken: [ReaderLight; 4], expected: [ReaderLight; 4]) -> Vec<String> {
        taken
            .into_iter()
            .zip(expected)
            .filter(|(taken, expected)| taken != expected)
            .map(|((reader, sun, ambient), (_, expected_sun, expected_ambient))| {
                format!("{case}: the {reader}: {sun:?} and {ambient:?}, expected {expected_sun:?} and {expected_ambient:?}")
            })
            .collect()
    }

    /// Without a sun direction, the view and the sky have no sun, and the water in a scene like an
    /// exterior and the grass keep the sun colour. With a direction, all four have the same sun.
    /// The light for each pixel, on or off, does not change the light.
    #[test]
    #[ignore = "needs a GPU"]
    fn each_reader_keeps_its_rule_for_a_scene_without_a_sun_direction() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = lit_scene(&gpu);
        let (mut land, root) = lit_land("w341-sun-rules");
        let mut failures = Vec::new();
        for (on, sun, ambient) in [(true, RAW_SUN, RAW_AMBIENT), (false, RAW_SUN, RAW_AMBIENT)] {
            land.per_pixel.on = on;
            for (direction, land_sun) in [(None, [0.0; 3]), (Some(SUN_DIRECTION), sun)] {
                scene.sun_direction = direction;
                let case = format!("per-pixel light {on}, direction {direction:?}");
                let taken = taken_light(&mut land, &scene);
                failures.extend(wrong_readers(&case, taken, expected_light(land_sun, sun, ambient)));
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
        assert!(failures.is_empty(), "wrong light:\n{}", failures.join("\n"));
    }

    /// The facts of a smoke: a particle system with alpha blending.
    const SMOKE: DrawFacts = DrawFacts {
        class: CLASS_OBJECT,
        blend_enable: true,
        source_blend: 5,
        destination_blend: 6,
        depth_write: false,
        specular_power: 0.0,
        emissive: [0.0; 4],
        particles: true,
    };

    /// A fire: a particle system that adds to the picture.
    const FIRE: DrawFacts = DrawFacts {
        destination_blend: 2,
        ..SMOKE
    };

    /// What `shade` makes of a draw with a sun and a point light: its record, its lights and its
    /// answer.
    struct Shaded {
        record: DrawData,
        lights: [LightData; 2],
        answer: DrawLights,
    }

    /// The draw of [`shaded`] before `shade`. The sun's direction is not of unit length, so that a
    /// changed direction shows.
    fn game_draw(lit: bool) -> (DrawData, [LightData; 2]) {
        use bytemuck::Zeroable;
        let record = DrawData {
            flags: [u32::from(lit), 1, 0, 0],
            scene_ambient: [0.5, 0.25, 0.125, 1.0],
            ..DrawData::zeroed()
        };
        let sun = LightData {
            diffuse: [1.0, 0.5, 0.25, 0.0],
            ambient: [0.5, 0.25, 0.125, 0.0],
            position: [0.0, 0.0, 0.0, 3.0],
            direction: [0.0, 0.0, -2.0, 0.0],
            ..LightData::zeroed()
        };
        let lamp = LightData {
            diffuse: [1.0, 0.75, 0.5, 0.0],
            position: [10.0, 20.0, 30.0, 1.0],
            attenuation: [0.0, 0.01, 0.0, 0.0],
            cone: [0.0, 0.0, 300.0, 0.0],
            ..LightData::zeroed()
        };
        (record, [sun, lamp])
    }

    fn shaded(land: &mut DistantLand, facts: &DrawFacts, lit: bool) -> Shaded {
        let (mut record, mut lights) = game_draw(lit);
        let answer = land.shade(&mut record, &mut lights, facts);
        Shaded { record, lights, answer }
    }

    /// Distant land that starts with `text` in `[distant_land]`.
    fn land_with_settings(tag: &str, text: &str) -> (DistantLand, PathBuf) {
        let root = std::env::temp_dir().join(format!("mge-w712-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(FILE_NAME), format!("[distant_land]\nenabled = false\n{text}")).unwrap();
        let mut land = DistantLand::start(&root, false);
        land.offline();
        (land, root)
    }

    /// The light of a frame: the light for each pixel with its fade on. `particles` is the tune,
    /// and `flags` those of the environment.
    fn choose_light(land: &mut DistantLand, original: bool, particles: f32, flags: u32) {
        land.per_pixel = PixelLight {
            on: true,
            interiors_only: false,
            fade: 1.75,
            original,
        };
        feed(land, &Environment { flags, ..day_record() });
        land.tunables.start_at(tunables::PARTICLES, particles);
        land.choose_light();
    }

    /// The rule of the light of a particle, with the setting true, false and not in the file: only
    /// a particle system that is not of a sky class takes the light of the original engine, lit or
    /// not and with any blend, and only in a frame with the light for each pixel.
    #[test]
    fn the_settings_choose_the_light_of_the_particles() {
        let sky: Vec<DrawFacts> = (CLASS_SKY_FIRST..=CLASS_SKY_LAST)
            .map(|class| DrawFacts { class, ..SMOKE })
            .collect();
        let weather = DrawFacts {
            class: nirender_wgpu::stream_records::CLASS_WEATHER_PARTICLES,
            ..SMOKE
        };
        let mesh = DrawFacts {
            particles: false,
            ..SMOKE
        };
        let mut engine_light = 0;
        for (tag, text, engine) in [
            ("true", "per_pixel_particles = true\n", false),
            ("false", "per_pixel_particles = false\n", true),
            ("missing", "", true),
        ] {
            let (mut land, root) = land_with_settings(tag, text);
            // The light for each pixel: on, only in interiors, and the cell is an interior.
            for (on, interiors_only, interior, in_frame) in [
                (true, false, false, true),
                (true, false, true, true),
                (true, true, false, false),
                (true, true, true, true),
                (false, false, false, false),
                (false, true, true, false),
            ] {
                land.per_pixel = PixelLight {
                    on,
                    interiors_only,
                    fade: 1.75,
                    original: false,
                };
                land.interior = interior;
                land.choose_light();
                assert_eq!(land.shade.is_some(), in_frame);
                assert_eq!(land.engine_particles, engine && in_frame, "setting {tag}");
                let other = sky.iter().chain([&mesh]).map(|facts| (facts, false));
                for (facts, particle) in [(&SMOKE, true), (&FIRE, true), (&weather, true)].into_iter().chain(other) {
                    for lit in [false, true] {
                        let own_only = engine && in_frame && particle;
                        let expected = if own_only {
                            DrawLights::OwnOnly
                        } else {
                            DrawLights::WithWorld
                        };
                        assert_eq!(
                            shaded(&mut land, facts, lit).answer,
                            expected,
                            "setting {tag}, per-pixel light {on}, interiors only {interiors_only}, interior {interior}, \
                             lit {lit}, {facts:?}"
                        );
                        engine_light += u32::from(own_only);
                    }
                }
            }
            drop(land);
            std::fs::remove_dir_all(&root).ok();
        }
        // 2 settings, 3 frames, 3 particle systems, lit and not.
        assert_eq!(engine_light, 2 * 3 * 3 * 2);
    }

    /// The live tune changes the light of the particles from the next frame on, and its reset gives
    /// the setting back.
    #[test]
    fn the_tune_changes_the_light_of_the_particles_in_play() {
        for (tag, text, at_start) in [
            ("tune-true", "per_pixel_particles = true\n", DrawLights::WithWorld),
            ("tune-missing", "", DrawLights::OwnOnly),
        ] {
            let (mut land, root) = land_with_settings(tag, text);
            land.per_pixel = PixelLight {
                on: true,
                interiors_only: false,
                fade: 0.0,
                original: false,
            };
            for (command, answer) in [
                ("set lights.particles 1", DrawLights::WithWorld),
                ("set lights.particles 0", DrawLights::OwnOnly),
                ("reset lights.particles", at_start),
            ] {
                assert!(land.tunables.command(command).is_some(), "{command}");
                land.choose_light();
                assert_eq!(shaded(&mut land, &SMOKE, true).answer, answer, "{tag}, {command}");
            }
            drop(land);
            std::fs::remove_dir_all(&root).ok();
        }
    }

    /// The fade of the particles starts at 0.7, or at 0 with `render.soft_particles` off, and the
    /// tune changes it in play; the reset gives the setting back.
    #[test]
    fn the_setting_and_the_tune_give_the_fade_of_the_particles() {
        for (tag, text, at_start) in [
            ("soft-missing", "", 0.7),
            ("soft-false", "[render]\nsoft_particles = false\n", 0.0),
            ("soft-true", "[render]\nsoft_particles = true\n", 0.7),
        ] {
            let (mut land, root) = land_with_settings(tag, text);
            assert_eq!(land.tunables.get(tunables::SOFT_PARTICLES), at_start, "{tag}");
            assert!(land.tunables.command("set lights.particles.soft 1").is_some());
            assert_eq!(land.tunables.get(tunables::SOFT_PARTICLES), 1.0, "{tag}");
            assert!(land.tunables.command("reset lights.particles.soft").is_some());
            assert_eq!(land.tunables.get(tunables::SOFT_PARTICLES), at_start, "{tag}");
            drop(land);
            std::fs::remove_dir_all(&root).ok();
        }
    }

    /// The light of the original engine: a particle system, lit or not and with any blend, keeps
    /// the game's lights and ambient light, and it has none of the bits 16, 128 and 512. Under
    /// water it keeps its other bits.
    #[test]
    fn a_particle_with_the_engines_light_keeps_the_lights_of_the_game() {
        let (mut land, root) = land_with_settings("engine", "");
        for original in [false, true] {
            for (name, facts, water_bits) in [("smoke", SMOKE, 0), ("fire", FIRE, 2 | 256)] {
                for lit in [false, true] {
                    for flags in [0, 2] {
                        choose_light(&mut land, original, 0.0, flags);
                        let case = format!("{name}, lit {lit}, original {original}, environment flags {flags}");
                        let (game_record, game_lights) = game_draw(lit);
                        let Shaded { record, lights, answer } = shaded(&mut land, &facts, lit);

                        assert_eq!(answer, DrawLights::OwnOnly, "{case}");
                        assert_eq!(bytemuck::bytes_of(&lights), bytemuck::bytes_of(&game_lights), "{case}");
                        // The bits and the fog on the distance from the camera, and nothing more.
                        let mut expected = game_record;
                        expected.counts[3] = 1 | if flags == 2 { water_bits } else { 0 };
                        expected.fog[3] = 1.0;
                        assert_eq!(bytemuck::bytes_of(&record), bytemuck::bytes_of(&expected), "{case}");
                    }
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// With the tune 1, a particle system takes its light for each pixel as a draw of the world
    /// that is none does. With the tune 0, that stays for a draw that is no particle system, as
    /// the copies for the extension's lights are, and for a particle system of a sky class.
    #[test]
    fn each_other_draw_keeps_the_light_for_each_pixel() {
        let (mut land, root) = land_with_settings("pixel", "");
        let mesh = DrawFacts {
            particles: false,
            ..SMOKE
        };
        let mut cases = vec![(1.0, SMOKE), (1.0, FIRE), (0.0, mesh)];
        cases.extend((CLASS_SKY_FIRST..=CLASS_SKY_LAST).map(|class| (0.0, DrawFacts { class, ..SMOKE })));
        for original in [false, true] {
            let light_bits = 1 | 16 | 128 | if original { 0 } else { 512 };
            for &(particles, facts) in &cases {
                choose_light(&mut land, original, particles, 0);
                let drawn = shaded(&mut land, &facts, true);
                let no_particles = DrawFacts {
                    particles: false,
                    ..facts
                };
                choose_light(&mut land, original, 1.0, 0);
                let expected = shaded(&mut land, &no_particles, true);

                let case = format!("tune {particles}, original {original}, {facts:?}");
                assert_eq!(drawn.answer, DrawLights::WithWorld, "{case}");
                assert_eq!(drawn.record.counts[3], light_bits, "{case}");
                let game_lights = game_draw(true).1;
                for (light, game_light) in drawn.lights.iter().zip(&game_lights) {
                    assert_ne!(bytemuck::bytes_of(light), bytemuck::bytes_of(game_light), "{case}");
                }
                assert_eq!(
                    bytemuck::bytes_of(&drawn.record),
                    bytemuck::bytes_of(&expected.record),
                    "{case}"
                );
                assert_eq!(
                    bytemuck::bytes_of(&drawn.lights),
                    bytemuck::bytes_of(&expected.lights),
                    "{case}"
                );
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// `distant_land.pbr_lights` "bright" adds [`PBR_BRIGHT_BIT`] to a draw lit for each pixel,
    /// with the game's lights and with the original ones. "game", and no key in the file, add
    /// nothing, so the draws are as without the key.
    #[test]
    fn the_bright_pbr_light_has_its_own_bit() {
        let facts = DrawFacts {
            particles: false,
            ..SMOKE
        };
        let files = [
            ("", false),
            ("pbr_lights = \"game\"", false),
            ("pbr_lights = \"bright\"", true),
        ];
        for (text, bright) in files {
            let (mut land, root) = land_with_settings("pbr-lights", text);
            for original in [false, true] {
                choose_light(&mut land, original, 1.0, 0);
                let drawn = shaded(&mut land, &facts, true);

                let light_bits = 1 | 16 | 128 | if original { 0 } else { 512 };
                let expected = if bright { light_bits | PBR_BRIGHT_BIT } else { light_bits };
                assert_eq!(drawn.record.counts[3], expected, "{text:?}, original {original}");
            }
            drop(land);
            std::fs::remove_dir_all(&root).ok();
        }
    }

    /// Without the light for each pixel, the tune changes nothing: the record and the lights of a
    /// particle stay as they are.
    #[test]
    fn the_particles_tune_acts_only_with_the_light_for_each_pixel() {
        let (mut land, root) = land_with_settings("off", "");
        for particles in [0.0, 1.0] {
            land.tunables.start_at(tunables::PARTICLES, particles);
            land.per_pixel = PixelLight {
                on: false,
                interiors_only: false,
                fade: 1.75,
                original: false,
            };
            land.choose_light();
            let (game_record, game_lights) = game_draw(true);
            let Shaded { record, lights, answer } = shaded(&mut land, &SMOKE, true);
            assert_eq!(answer, DrawLights::WithWorld, "tune {particles}");
            assert_eq!(
                bytemuck::bytes_of(&record),
                bytemuck::bytes_of(&game_record),
                "tune {particles}"
            );
            assert_eq!(
                bytemuck::bytes_of(&lights),
                bytemuck::bytes_of(&game_lights),
                "tune {particles}"
            );
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// A particle that writes depth takes the sun's shadow with both lights: the same bit 32 and the
    /// same values. Its blend scales the shadow by the alpha, so it has no bit 64 (W856).
    #[test]
    #[ignore = "needs a GPU"]
    fn a_particle_with_the_engines_light_keeps_the_suns_shadow() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let (mut land, root) = land_with_settings("shadow", "");
        choose_light(&mut land, false, 0.0, 0);
        land.shadow = Some(Shadow::new(&gpu.scene(), 256));
        land.shadow_in_frame = true;
        land.scene_sun = Some((SUN_DIRECTION, RAW_SUN));
        let facts = DrawFacts {
            depth_write: true,
            ..SMOKE
        };
        let engine = shaded(&mut land, &facts, true);
        choose_light(&mut land, false, 1.0, 0);
        let pixel = shaded(&mut land, &facts, true);
        drop(land);
        std::fs::remove_dir_all(&root).ok();

        assert_eq!(engine.record.counts[3], 1 | 32);
        assert_eq!(pixel.record.counts[3], 1 | 16 | 32 | 128 | 512);
        assert_eq!(engine.record.extension, pixel.record.extension);
        assert_ne!(engine.record.extension[5], [0.0; 4]);
    }

    /// The water in a plain interior has the sun colour of its scene, also without a sun direction
    /// and with the light for each pixel on.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_water_in_a_plain_interior_takes_the_sun_of_its_scene() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = lit_scene(&gpu);
        scene.like_exterior = false;
        scene.interior = true;
        let (land, root) = lit_land("w341-interior-water");
        for direction in [None, Some(SUN_DIRECTION)] {
            scene.sun_direction = direction;
            let water = land.water_frame_of(&scene, None).expect("a water frame");
            assert_eq!(water.sun_color, RAW_SUN, "direction {direction:?}");
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
    }

    /// Without a record, the view and the grass have the light of their scene, also with the
    /// light for each pixel on. Each keeps its rule for a scene
    /// without a sun direction. The sky and the water need a record.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_view_and_the_grass_have_the_light_of_their_scene_without_a_record() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let gpu = TestDevice::new();
        let mut scene = lit_scene(&gpu);
        let (mut land, root) = lit_land("w341-light-without-a-record");
        land.environment = None;
        let rgb = |[red, green, blue, _]: [f32; 4]| [red, green, blue];
        let mut failures = Vec::new();
        for (on, direction, land_sun) in [
            (true, None, [0.0; 3]),
            (true, Some(SUN_DIRECTION), RAW_SUN),
            (false, None, [0.0; 3]),
            (false, Some(SUN_DIRECTION), RAW_SUN),
        ] {
            land.per_pixel.on = on;
            scene.sun_direction = direction;
            let view = land.frame_view(&scene, &scene.projection);
            let grass = land.grass_frame(&scene);
            for (reader, taken, expected) in [
                ("view", (rgb(view.sun_color), rgb(view.ambient)), (land_sun, RAW_AMBIENT)),
                ("grass", (rgb(grass.sun_color), rgb(grass.ambient)), (RAW_SUN, RAW_AMBIENT)),
            ] {
                if taken != expected {
                    failures.push(format!(
                        "per-pixel light {on}, direction {direction:?}: the {reader}: {taken:?}, expected {expected:?}"
                    ));
                }
            }
        }
        drop(land);
        std::fs::remove_dir_all(&root).ok();
        assert!(failures.is_empty(), "wrong light without a record:\n{}", failures.join("\n"));
    }
}

#[cfg(test)]
mod tone_curve_tests {
    use super::super::*;
    use mge_config::ToneCurve;

    /// The CPU's copy of `tone_curve` of [`tone_curves`] (the curve of MGE XE), in f64.
    fn tone_curve(c: [f64; 3]) -> [f64; 3] {
        c.map(|v| {
            let x = v.clamp(0.0, 2.2);
            (((0.0548303 * x - 0.189786) * x - 0.154732) * x + 1.12969) * x
        })
    }

    /// The CPU's copy of `tone_pbr_neutral`: PBRNeutralToneMapping of the Khronos reference.
    fn pbr_neutral(color: [f64; 3]) -> [f64; 3] {
        let start_compression = 0.8 - 0.04;
        let desaturation = 0.15;

        let x = color[0].min(color[1]).min(color[2]);
        let offset = if x < 0.08 { x - 6.25 * x * x } else { 0.04 };
        let color = color.map(|v| v - offset);

        let peak = color[0].max(color[1]).max(color[2]);
        if peak < start_compression {
            return color;
        }

        let d = 1.0 - start_compression;
        let new_peak = 1.0 - d * d / (peak + d - start_compression);
        let color = color.map(|v| v * new_peak / peak);

        let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
        color.map(|v| v + (new_peak - v) * g)
    }

    /// The CPU's copy of `tone_step` of [`tone_curves`], in f64, with its `TONE_EXPOSURE` of 1.
    fn tone_step(choice: f32, c: [f64; 3]) -> [f64; 3] {
        tone_step_with(choice, c, AGX_OUTSET)
    }

    /// [`tone_step`] with the outset matrix `outset` of AgX (the null puts the identity there).
    fn tone_step_with(choice: f32, c: [f64; 3], outset: [[f64; 3]; 3]) -> [f64; 3] {
        let linear = c.map(|v| v.max(0.0).powf(2.2));
        let toned = if choice < 1.5 {
            pbr_neutral(linear)
        } else if choice > 2.5 {
            agx(linear, outset)
        } else {
            linear
        };
        toned.map(|v| v.max(0.0).powf(1.0 / 2.2).clamp(0.0, 1.0))
    }

    /// A matrix of 3 x 3 given column by column, as `mat3x3f`, times `v`.
    fn times(columns: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|row| (0..3).map(|column| columns[column][row] * v[column]).sum())
    }

    /// The outset matrix of `tone_agx`, column by column.
    const AGX_OUTSET: [[f64; 3]; 3] = [
        [1.1271005818144368, -0.1413297634984383, -0.14132976349843826],
        [-0.11060664309660323, 1.157823702216272, -0.11060664309660294],
        [-0.016493938717834573, -0.016493938717834257, 1.2519364065950405],
    ];

    /// The CPU's copy of `tone_agx` of [`tone_curves`], in f64, with the outset matrix `outset`.
    fn agx(linear: [f64; 3], outset: [[f64; 3]; 3]) -> [f64; 3] {
        let srgb_to_rec2020 = [[0.6274, 0.0691, 0.0164], [0.3293, 0.9195, 0.0880], [0.0433, 0.0113, 0.8956]];
        let rec2020_to_srgb = [
            [1.6605, -0.1246, -0.0182],
            [-0.5876, 1.1329, -0.1006],
            [-0.0728, -0.0083, 1.1187],
        ];
        let inset = [
            [0.856627153315983, 0.137318972929847, 0.11189821299995],
            [0.0951212405381588, 0.761241990602591, 0.0767994186031903],
            [0.0482516061458583, 0.101439036467562, 0.811302368396859],
        ];
        let (min_ev, max_ev) = (-12.47393, 4.026069);
        let v = times(inset, times(srgb_to_rec2020, linear.map(|x| x.max(0.0))));
        let v = v.map(|x| ((x.max(1e-10).log2() - min_ev) / (max_ev - min_ev)).clamp(0.0, 1.0));
        let v = v.map(|x| {
            -17.86 * x.powi(7) + 78.01 * x.powi(6) - 126.7 * x.powi(5) + 92.06 * x.powi(4) - 28.72 * x.powi(3)
                + 4.361 * x.powi(2)
                - 0.1718 * x
                + 0.002857
        });
        let v = times(outset, v).map(|x| x.max(0.0).powf(2.2));
        times(rec2020_to_srgb, v).map(|x| x.clamp(0.0, 1.0))
    }

    fn near(out: [f64; 3], expected: [f64; 3]) -> bool {
        out.iter().zip(expected).all(|(v, e)| (v - e).abs() < 1e-6)
    }

    /// The tone step at the end of a global mode (W766 commit 6) at the greys 0, 0.5, 1, 2 and 4
    /// and at two colours, against numbers that a separate Python script worked out from
    /// pbrNeutral.glsl of the Khronos reference. A value below 0 counts as 0; the result is from
    /// 0 to 1. The null: Khronos PBR Neutral and no curve differ at 0.5, 1 and 2.
    #[test]
    fn the_tone_step_at_the_end_gives_its_numbers() {
        assert_eq!(tone_curves().matches("const TONE_EXPOSURE: f32 = 1.0;").count(), 1);
        let greys = [0.0, 0.5, 1.0, 2.0, 4.0];
        let numbers = [
            (ToneCurve::KhronosPbrNeutral, [0.0, 0.455910, 0.938215, 0.993486, 0.998725]),
            (ToneCurve::None, [0.0, 0.5, 1.0, 1.0, 1.0]),
        ];
        for (curve, expected) in numbers {
            for (grey, number) in greys.into_iter().zip(expected) {
                let out = tone_step(tone_curve_value(curve), [grey; 3]);
                assert!(near(out, [number; 3]), "{curve:?} at {grey}: {out:?}, not {number}");
            }
        }

        let neutral = tone_curve_value(ToneCurve::KhronosPbrNeutral);
        let none = tone_curve_value(ToneCurve::None);
        let out = tone_step(neutral, [2.0, 1.0, 0.3]);
        assert!(near(out, [0.993486, 0.715721, 0.619031]), "{out:?}");
        let out = tone_step(neutral, [-0.5, 0.5, 3.0]);
        assert!(near(out, [0.793921, 0.798476, 0.997548]), "{out:?}");
        let out = tone_step(none, [-0.5, 0.5, 3.0]);
        assert!(near(out, [0.0, 0.5, 1.0]), "{out:?}");

        for grey in [0.5, 1.0, 2.0] {
            let toned = tone_step(neutral, [grey; 3])[0];
            let plain = tone_step(none, [grey; 3])[0];
            assert!((toned - plain).abs() > 0.005, "at {grey}: {toned} and {plain}");
        }
    }

    /// `extension_finish` gives the curve in "mge" only: the one call of `tone_curve` is behind
    /// `!MGE_XE_TONE_AT_END`, and a global mode passes the shaded colour on (W766 commit 6).
    #[test]
    fn the_draws_take_the_curve_in_the_mode_mge_only() {
        let call = "if !MGE_XE_TONE_AT_END {\n            lit = tone_curve(shaded);";
        assert_eq!(draw_shade().matches(call).count(), 1);
        assert_eq!(draw_shade().matches("tone_curve(").count(), 1);
        assert_eq!(draw_shade().matches("var lit = shaded;").count(), 1);
    }

    /// The tone step "agx" (W766 commit 8) at the greys 0, 0.18, 0.5, 1, 2, 4 and 16 and at two
    /// colours with one channel high, against numbers that a separate Python script worked out
    /// in float64 from the formulas of Filament's ToneMapper.cpp and three.js's order
    /// (agx_numbers.py of the commit's checks), within 1e-5. The null: the outset matrix replaced
    /// with the identity changes the two colours.
    #[test]
    fn the_tone_step_agx_gives_its_numbers() {
        let agx_choice = tone_curve_value(ToneCurve::Agx);
        let numbers: [([f64; 3], [f64; 3]); 9] = [
            ([0.0; 3], [0.002857, 0.002857, 0.002857]),
            ([0.18; 3], [0.176043, 0.176018, 0.176022]),
            ([0.5; 3], [0.531134, 0.531084, 0.531079]),
            ([1.0; 3], [0.782497, 0.782441, 0.782420]),
            ([2.0; 3], [0.937433, 0.937382, 0.937346]),
            ([4.0; 3], [0.982102, 0.982057, 0.982012]),
            ([16.0; 3], [0.982102, 0.982057, 0.982012]),
            ([2.0, 1.0, 0.3], [0.979037, 0.806867, 0.654890]),
            ([0.2, 0.5, 4.0], [0.816768, 0.891768, 1.0]),
        ];
        for (colour, expected) in numbers {
            let out = tone_step(agx_choice, colour);
            let close = out.iter().zip(expected).all(|(v, e)| (v - e).abs() < 1e-5);
            assert!(close, "agx at {colour:?}: {out:?}, not {expected:?}");
        }
        let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for colour in [[2.0, 1.0, 0.3], [0.2, 0.5, 4.0]] {
            let out = tone_step(agx_choice, colour);
            let null = tone_step_with(agx_choice, colour, identity);
            let moved = out.iter().zip(null).any(|(v, n)| (v - n).abs() > 1e-3);
            assert!(moved, "the identity outset at {colour:?}: {null:?} against {out:?}");
        }
    }

    /// The mode of the session: the three global modes tone at the end with their curve, "mge"
    /// does not.
    #[test]
    fn the_global_modes_tone_at_the_end() {
        assert!(!tones_at_end(ToneCurve::Mge));
        assert!(tones_at_end(ToneCurve::KhronosPbrNeutral));
        assert!(tones_at_end(ToneCurve::None));
        assert!(tones_at_end(ToneCurve::Agx));
    }

    /// A frame without the chain: in a global mode the post call reads the picture (not the
    /// depth) for the tone step at the end, with the curve of the mode; in "mge" it reads nothing
    /// and has no tone step.
    #[test]
    fn a_frame_without_the_chain_reads_the_picture_in_a_global_mode_only() {
        let (mut land, root) = super::set_free_tests::land_with_no_data("w766-tone-reads");
        land.answers = FrameAnswers::World(WorldAnswers {
            chain: Some("no shader"),
            sea_caustics: None,
        });
        land.menu_keeping = false;
        let picture_only = Reads {
            picture: true,
            depth: false,
        };
        for (curve, reads, tone) in [
            (ToneCurve::Mge, Reads::NONE, None),
            (ToneCurve::KhronosPbrNeutral, picture_only, Some(1.0)),
            (ToneCurve::None, picture_only, Some(2.0)),
            (ToneCurve::Agx, picture_only, Some(3.0)),
        ] {
            land.tone_curve = curve;
            assert_eq!(land.reads(ReadingCall::Post), reads, "{curve:?}");
            assert_eq!(land.end_tone(), tone, "{curve:?}");
        }
        std::fs::remove_dir_all(&root).ok();
    }

    /// The curve of MGE XE at the greys 0, 0.5, 1, 2.2 and 3 and at one colour, against numbers
    /// that a separate Python script worked out from its cubic. The curve takes each channel
    /// alone. The null: the curve moves the greys 0.5, 1 and 2.2.
    #[test]
    fn the_tone_curve_of_mge_gives_its_numbers() {
        let greys = [0.0, 0.5, 1.0, 2.2, 3.0];
        let expected = [0.0, 0.505866, 0.840002, 1.000006, 1.000006];
        for (grey, number) in greys.into_iter().zip(expected) {
            let out = tone_curve([grey; 3]);
            assert!(near(out, [number; 3]), "at {grey}: {out:?}, not {number}");
        }

        let mge = tone_curve([2.0, 1.0, 0.3]);
        assert!(near(mge, [0.999449, 0.840002, 0.320301]), "{mge:?}");

        for grey in [0.5, 1.0, 2.2] {
            let toned = tone_curve([grey; 3])[0];
            assert!((toned - grey).abs() > 0.005, "at {grey}: {toned}");
        }
    }

    /// The world shader holds the curves.
    #[test]
    fn the_world_shader_holds_the_tone_curves() {
        assert!(draw_shader_text("", None).contains(tone_curves()));
    }

    /// The GPU's `tone_curve` and `tone_step` ([`tone_curves`]) give the CPU's copies (the step for
    /// the four values), at the greys from 0 to 3 in steps of 0.05 and at three colours, within 1e-4: a
    /// twentieth of a level of 8 bits. `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_gpu_and_the_cpu_give_one_tone_curve() {
        let mut cases: Vec<[f32; 4]> = Vec::new();
        for curve in [ToneCurve::Mge, ToneCurve::KhronosPbrNeutral, ToneCurve::None, ToneCurve::Agx] {
            let choice = tone_curve_value(curve);
            for step in 0..=60 {
                let grey = step as f32 * 0.05;
                cases.push([grey, grey, grey, choice]);
            }
            for [r, g, b] in [[2.0, 1.0, 0.3], [0.05, 0.6, 1.4], [0.9, 0.85, 0.07]] {
                cases.push([r, g, b, choice]);
            }
        }
        let curves = tone_curves();
        let code = format!(
            "{curves}
@group(0) @binding(0) var<storage, read> cases: array<vec4f>;
@group(0) @binding(1) var<storage, read_write> curves: array<vec4f>;
@compute @workgroup_size(64) fn main(@builtin(global_invocation_id) id: vec3u) {{
    if id.x >= arrayLength(&cases) {{ return; }}
    let c = cases[id.x];
    curves[2u * id.x] = vec4f(tone_curve(c.xyz), 0.0);
    curves[2u * id.x + 1u] = vec4f(tone_step(c.w, c.xyz), 0.0);
}}"
        );

        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .map(nirender_wgpu::queue::Queue::pair)
            .expect("a device");
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tone curve test"),
            source: wgpu::ShaderSource::Wgsl(code.into()),
        });
        let pipeline = device.counted_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("tone curve test"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        // Two results for each case: the curve, then the step.
        let bytes = (cases.len() * size_of::<[f32; 4]>()) as u64;
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| {
            device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let input = buffer("cases", bytes, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let output = buffer(
            "curves",
            2 * bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let readback = buffer(
            "readback",
            2 * bytes,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        queue.write_buffer(&input, 0, bytemuck::cast_slice(&cases));
        let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tone curve test"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups((cases.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, 2 * bytes);
        queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).expect("the readback");
        let mapped = readback.slice(..).get_mapped_range().expect("the curves mapped");
        let gpu: Vec<[f32; 4]> = bytemuck::cast_slice(&mapped[..]).to_vec();

        let mut largest = 0.0f64;
        for (case, gpu) in cases.iter().zip(gpu.chunks_exact(2)) {
            let colour = [case[0], case[1], case[2]].map(f64::from);
            for (name, gpu, cpu) in [
                ("curve", gpu[0], tone_curve(colour)),
                ("step", gpu[1], tone_step(case[3], colour)),
            ] {
                for (gpu, cpu) in gpu.iter().zip(cpu) {
                    let difference = (f64::from(*gpu) - cpu).abs();
                    largest = largest.max(difference);
                    assert!(difference <= 1e-4, "{name}, case {case:?}: GPU {gpu}, CPU {cpu}");
                }
            }
        }
        println!(
            "the GPU and the CPU agree on {} cases; the largest difference {largest}",
            cases.len()
        );
    }
}

#[cfg(test)]
mod core_mod_file_tests {
    use super::super::*;

    /// With the folder of `MGE_XE_CORE_MODS_DIR` a core mod comes only from it: the plant, a file
    /// in the game folder, is not read, and a folder that is missing reads nothing. The null:
    /// without the folder the game folder's file is read.
    #[test]
    fn the_folder_of_the_switch_is_the_only_place_of_the_core_mods() {
        let root = std::env::temp_dir().join(format!("mge-core-mods-dir-{}", std::process::id()));
        let game = root.join("Data Files/shaders/core-mods");
        let folder = root.join("fixtures");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(game.join("XE Mod Shadow.wgsl"), "game").unwrap();
        std::fs::write(folder.join("XE Mod Water.wgsl"), "fixture").unwrap();
        let shadow = "shaders/core-mods/XE Mod Shadow.wgsl";
        let water = "shaders/core-mods/XE Mod Water.wgsl";

        assert_eq!(
            core_mod_file(&root, Some(&folder), shadow),
            None,
            "the game folder's file is read"
        );
        assert_eq!(core_mod_file(&root, Some(&folder), water), Some(b"fixture".to_vec()));
        assert_eq!(core_mod_file(&root, Some(&root.join("missing")), shadow), None);
        assert_eq!(core_mod_file(&root, None, shadow), Some(b"game".to_vec()));

        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The stages at the end of the world scene have the order of their draws, each number names
    /// its stage, and together they read what one set of copies gives.
    #[test]
    fn the_stages_at_the_end_of_the_world_are_in_their_order() {
        let order = [
            WorldEnd::Sprites(Kind::ALL[0]),
            WorldEnd::Sprites(Kind::ALL[1]),
            WorldEnd::SeaCaustics,
            WorldEnd::Surfaces,
        ];
        for (index, stage) in order.into_iter().enumerate() {
            assert_eq!(stage.stage().id, index as u32);
            assert_eq!(WorldEnd::of(index as u32), Some(stage));
        }
        assert_eq!(WorldEnd::of(order.len() as u32), None);
        let read = |stages: &[WorldEnd]| stages.iter().fold(Reads::NONE, |reads, stage| reads.and(stage.stage().reads));
        assert_eq!(read(&order[..2]), Reads::NONE);
        assert_eq!(read(&order[..3]), Reads::DEPTH);
        assert_eq!(read(&order), Reads::ALL);
    }
}
