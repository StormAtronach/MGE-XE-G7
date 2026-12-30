//! The unit tests of `renderer::post` (split from post.rs by W804).
use super::status::{compiler_part, own_lines};
use super::*;

/// New values of the variables are no change of the layout; a new variable, another number
/// of values, the switch and a reload are.
#[test]
fn a_shader_state_with_new_values_only_has_the_same_layout() {
    let flames = |time: Vec<f32>| ShaderState {
        name: "flames".into(),
        enabled: true,
        priority: None,
        reloads: 0,
        values: vec![("time".into(), b'f', time)],
    };
    let state = flames(vec![1.0]);
    assert!(state.same_but_values(&flames(vec![2.0])));
    assert!(!state.same_but_values(&flames(vec![2.0, 3.0])));
    let mut more = flames(vec![1.0]);
    more.values.push(("glow".into(), b'f', vec![0.5]));
    assert!(!state.same_but_values(&more));
    assert!(!state.same_but_values(&ShaderState {
        enabled: false,
        ..flames(vec![1.0])
    }));
    assert!(!state.same_but_values(&ShaderState {
        reloads: 1,
        ..flames(vec![1.0])
    }));
    assert!(!state.same_but_values(&ShaderState {
        name: "other".into(),
        ..flames(vec![1.0])
    }));
}

/// The step of the point is the advance of the clock of the game: 0 for the first call, for a
/// clock that stands and for a clock that goes back (the next step counts from the new time),
/// and at most HDR_MOST_STEP for a jump.
#[test]
fn the_hdr_step_follows_the_clock_of_the_game() {
    let mut clock = HdrClock::default();
    assert_eq!(clock.step(100.0), 0.0, "the first call");
    assert_eq!(clock.step(100.016), 100.016 - 100.0, "a frame");
    assert_eq!(clock.step(100.016), 0.0, "a clock that stands");
    assert_eq!(clock.step(100.05), 100.05 - 100.016, "the frame after a pause");
    assert_eq!(clock.step(40.0), 0.0, "a clock that goes back");
    assert_eq!(clock.step(40.02), 40.02 - 40.0, "counts from the new time");
    assert_eq!(clock.step(3640.0), HDR_MOST_STEP, "a jump");
    assert_eq!(clock.step(f32::NAN), 0.0, "a clock that is not a number");
    assert_eq!(clock.step(41.0), 0.0, "after the NaN there is no earlier time to count from");
}

/// The cycle of the measure is that of MGE XE: copy, map, wait, read, and again, at the same
/// calls whatever the progress of the GPU.
#[test]
fn the_hdr_cycle_reads_at_the_third_call_after_the_copy() {
    let mut cycle = HdrCycle::default();
    let actions: Vec<HdrAction> = (0..9).map(|_| cycle.step()).collect();
    use HdrAction::*;
    assert_eq!(actions, vec![Copy, Map, Wait, Read, Copy, Map, Wait, Read, Copy]);
}

/// A read whose wait ended before the copy comes again at the next call, then the cycle goes on.
#[test]
fn a_read_that_timed_out_comes_again() {
    let mut cycle = HdrCycle::default();
    let mut actions: Vec<HdrAction> = (0..4).map(|_| cycle.step()).collect();
    cycle.repeat();
    actions.extend((0..3).map(|_| cycle.step()));
    use HdrAction::*;
    assert_eq!(actions, vec![Copy, Map, Wait, Read, Read, Copy, Map]);
}

/// The wait of the read names the submit of the copy and has a time limit.
#[test]
fn the_hdr_wait_has_a_limit_and_names_a_submit() {
    match hdr_wait(None) {
        wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(limit),
        } => assert_eq!(limit, HDR_MOST_WAIT),
        _ => panic!("a wait with a time limit"),
    }
}

/// What a run of the measure on a real device gave.
struct HdrRun {
    /// The calls of `Hdr::frame` until the luminance was read.
    calls: u32,
    /// The longest call.
    longest: std::time::Duration,
    luminance: f32,
}

/// Runs the measure on a real device, on a white picture, while the GPU works for about
/// `busy` before the copy and for about `busy_after_map` more from the call after the map. Nothing
/// else polls the device. Stops at the first read, or at 40 calls.
fn hdr_run_with_busy_gpu(busy: std::time::Duration, busy_after_map: std::time::Duration) -> HdrRun {
    // One GPU test at a time in the crate: `gpu::last_submission` is shared by the process, and
    // the busy GPU must be this test's only (W629).
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map(nirender_wgpu::queue::Queue::pair)
        .expect("a device");
    let blit_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("test blit"),
        entries: &[
            texture(
                0,
                wgpu::TextureSampleType::Float { filterable: true },
                wgpu::TextureViewDimension::D2,
            ),
            sampler(1, wgpu::SamplerBindingType::Filtering),
        ],
    });
    let linear = device.counted_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let picture = device.counted_texture(&wgpu::TextureDescriptor {
        label: Some("test picture"),
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = picture.counted_view(&wgpu::TextureViewDescriptor::default());

    // Work for the GPU: copies of 128 MB, as many as take about `busy`. One timed run of 100 copies
    // gives the time of a copy.
    let size = 128 << 20;
    let usage = wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
    let from = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("test busy from"),
        size,
        usage,
        mapped_at_creation: false,
    });
    let to = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("test busy to"),
        size,
        usage,
        mapped_at_creation: false,
    });
    let work = |copies: u32| {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        for _ in 0..copies {
            encoder.copy_buffer_to_buffer(&from, 0, &to, 0, size);
        }
        nirender_wgpu::gpu::submit(&queue, [encoder.finish()])
    };
    let timed = std::time::Instant::now();
    let index = work(100);
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: index,
        timeout: None,
    });
    let per_copy = timed.elapsed().as_secs_f64() / 100.0;
    let copies = (busy.as_secs_f64() / per_copy).ceil().max(1.0) as u32;
    work(copies);
    let copies_after_map = (busy_after_map.as_secs_f64() / per_copy).ceil() as u32;

    let mut hdr = Hdr::new(&device, &blit_layout);
    assert_eq!(hdr.luminance, 0.5, "the luminance before the first read");
    let mut run = HdrRun {
        calls: 0,
        longest: std::time::Duration::ZERO,
        luminance: 0.5,
    };
    while hdr.luminance == 0.5 && run.calls < 40 {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        drop(full_screen_pass(&mut encoder, &view, wgpu::LoadOp::Clear(wgpu::Color::WHITE)));
        let called = std::time::Instant::now();
        hdr.frame(
            &device,
            &mut encoder,
            &view,
            &blit_layout,
            &linear,
            0,
            run.calls as f32 * 0.016,
        );
        run.longest = run.longest.max(called.elapsed());
        nirender_wgpu::gpu::submit(&queue, [encoder.finish()]);
        run.calls += 1;
        // The map is asked for at the second call: the work after it comes after the copy.
        if run.calls == 2 && copies_after_map > 0 {
            work(copies_after_map);
        }
    }
    run.luminance = hdr.luminance;
    println!(
        "hdr read: busy {busy:?} before the copy and {busy_after_map:?} after the map ({copies} + {copies_after_map} copies, {per_copy:.6} s each): {} calls, longest call {:?}, luminance {}",
        run.calls, run.longest, run.luminance
    );
    run
}

/// The GPU is busy for about 100 ms before the copy, less than the limit: the read at the
/// fourth call waits for the copy and gets its pixel (nothing else polls the device). Needs a
/// GPU: `cargo test -p mgeHost64 --release -- --ignored --nocapture the_hdr_read`.
#[test]
#[ignore = "needs a GPU"]
fn the_hdr_read_waits_for_the_copy_while_the_gpu_is_busy() {
    let run = hdr_run_with_busy_gpu(std::time::Duration::from_millis(100), std::time::Duration::ZERO);
    assert_eq!(run.calls, 4, "the read comes at the fourth call");
    assert!(run.luminance > 0.99, "the read gets the white of the copy: {}", run.luminance);
}

/// The GPU works for about 150 ms before the copy and for 800 ms more after the call of the map.
/// The read waits for the submit that holds the copy, not for the work after it: the read comes
/// at the fourth call and no call waits long (a read that waits for the newest submit waits to the
/// limit). This tells a wait for the copy's submit from a wait for the newest submit, which the
/// tests with work before the copy only cannot. Reviewer's probe, bound 200 ms.
#[test]
#[ignore = "needs a GPU"]
fn the_hdr_read_does_not_wait_for_work_sent_after_the_map() {
    let run = hdr_run_with_busy_gpu(std::time::Duration::from_millis(150), std::time::Duration::from_millis(800));
    assert_eq!(run.calls, 4, "the read comes at the fourth call");
    assert!(
        run.longest < std::time::Duration::from_millis(200),
        "no call waits for the work after the map: {:?}",
        run.longest
    );
    assert!(run.luminance > 0.99, "the read gets the white of the copy: {}", run.luminance);
}

/// The GPU is busy for about 800 ms, more than the limit: the first read gives up, the
/// map stays, and a later call reads the same pixel.
#[test]
#[ignore = "needs a GPU"]
fn a_read_that_waits_past_the_limit_comes_again_and_gets_the_pixel() {
    let run = hdr_run_with_busy_gpu(std::time::Duration::from_millis(800), std::time::Duration::ZERO);
    assert!(run.calls > 4, "the read gave up at least once: {} calls", run.calls);
    assert!(
        run.longest < HDR_MOST_WAIT * 2,
        "no call waits much longer than the limit: {:?}",
        run.longest
    );
    assert!(
        run.luminance > 0.99,
        "the later read gets the white of the copy: {}",
        run.luminance
    );
}

#[test]
fn the_status_file_has_the_result_of_each_shader() {
    let mut status = ShaderStatus::default();
    status.note("a", None);
    status.note("b c", Some("first line\nsecond line".to_string()));
    assert_eq!(
        status.text(),
        "sequence 2\nshader a\nloads 1\nok\nshader b c\nloads 1\nerror\n| first line\n| second line\n"
    );
    // A new result of a shader takes the place of the old one, and the sequence changes.
    status.note("b c", None);
    assert_eq!(status.text(), "sequence 3\nshader a\nloads 1\nok\nshader b c\nloads 2\nok\n");
}

#[test]
fn an_error_gets_the_line_numbers_of_the_file() {
    let message = "Shader 'x' parsing error: no definition in scope for identifier: `colr`\n   \u{250c}\u{2500} wgsl:215:12\n    \u{2502}\n215 \u{2502}     return colr;\n    \u{2502}            ^^^^ unknown identifier\n";
    let own = own_lines(message, 200);
    assert!(own.contains("wgsl:15:12"), "{own}");
    assert!(own.contains("15 \u{2502}     return colr;"), "{own}");
    assert!(own.contains("unknown identifier"));
    // A line of the common part keeps its number.
    assert!(own_lines("wgsl:50:1", 200).contains("wgsl:50:1"));
    // The lines of wgpu before the message of the compiler go.
    let wrapped = format!("Validation Error\n\nCaused by:\n  In Device::create_shader_module, label = 'x'\n    \n{message}");
    assert!(compiler_part(&wrapped).starts_with("Shader 'x' parsing error"));
    assert_eq!(compiler_part("no compiler part"), "no compiler part");
}

/// A record as [`PostShaders::sendShaderStates`] writes it.
fn record(name: &str, flags: u32, priority: i32, variables: &[(&str, u8, &[f32])]) -> Vec<u8> {
    let padded = |text: &str| {
        let mut bytes = [0u8; 64];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        bytes
    };
    let mut out = Vec::new();
    out.extend(1u32.to_le_bytes());
    out.extend(flags.to_le_bytes());
    out.extend(priority.to_le_bytes());
    out.extend((variables.len() as u32).to_le_bytes());
    out.extend(padded(name));
    for (variable, kind, values) in variables {
        out.extend(padded(variable));
        out.extend((*kind as u32).to_le_bytes());
        out.extend((values.len() as u32).to_le_bytes());
        for value in *values {
            out.extend(value.to_le_bytes());
        }
    }
    out
}

#[test]
fn the_state_of_a_shader_is_read() {
    let bytes = record(
        "oj_me_fog_box",
        3,
        -5,
        &[
            ("fogDensities", b'F', &[0.5, 0.25]),
            ("fogCenters", b'F', &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
        ],
    );
    let state = ShaderState::read(&bytes).unwrap();
    assert_eq!(state.name, "oj_me_fog_box");
    assert!(state.enabled);
    assert_eq!(state.priority, Some(-5));
    assert_eq!(state.values.len(), 2);
    assert_eq!(
        state.values[1],
        ("fogCenters".to_string(), b'F', vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0])
    );
    // A record that ends before its values, and another version.
    assert!(ShaderState::read(&bytes[..bytes.len() - 4]).is_none());
    assert!(ShaderState::read(&record("x", 0, 0, &[])[4..]).is_none());
    let off = ShaderState::read(&record("x", 0, 9, &[])).unwrap();
    assert!(!off.enabled && off.priority.is_none());
    assert_eq!(off.reloads, 0);
    assert_eq!(ShaderState::read(&record("x", 1 | (3 << 8), 0, &[])).unwrap().reloads, 3);
}

#[test]
fn the_variables_go_to_their_places() {
    let variables = vec![
        VariableDef {
            name: "fogCenters".to_string(),
            slots: 2,
            per: 3,
            default: vec![],
        },
        VariableDef {
            name: "fogDensities".to_string(),
            slots: 2,
            per: 1,
            default: vec![7.0, 8.0],
        },
        VariableDef {
            name: "tints".to_string(),
            slots: 2,
            per: 3,
            default: vec![],
        },
    ];
    let set = vec![
        ("fogCenters".to_string(), b'F', vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 99.0]),
        // An array of vectors of the API has 4 floats for each vector.
        ("tints".to_string(), b'V', vec![0.1, 0.2, 0.3, 9.0, 0.4, 0.5, 0.6, 9.0]),
    ];
    let values = values_of(&variables, &set);
    assert_eq!(values.len(), MOD_SLOTS * 4);
    assert_eq!(&values[0..8], &[1.0, 2.0, 3.0, 0.0, 4.0, 5.0, 6.0, 0.0]);
    // The default of a variable that no mod set.
    assert_eq!(&values[8..16], &[7.0, 0.0, 0.0, 0.0, 8.0, 0.0, 0.0, 0.0]);
    assert_eq!(&values[16..24], &[0.1, 0.2, 0.3, 0.0, 0.4, 0.5, 0.6, 0.0]);
    let functions = variables_wgsl(&variables);
    assert!(functions.contains("fn fogCenters(i: i32) -> vec3f { return modv.values[0 + clamp(i, 0, 1)].xyz; }"));
    assert!(functions.contains("fn fogDensities(i: i32) -> f32 { return modv.values[2 + clamp(i, 0, 1)].x; }"));
    assert!(functions.contains("fn tints(i: i32) -> vec3f { return modv.values[4 + clamp(i, 0, 1)].xyz; }"));
}

/// The `Data Files` of our package: `assets/Data Files` of the repo.
fn package_folder() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("assets")
        .join("Data Files")
}

/// The `.wgsl` files of the `shaders/XEshaders` of a pack or of our package, with their names
/// as a chain gives them: a file in a folder of its own (`InspectIt/Bokeh.wgsl`) has the folder
/// in its name.
fn post_files(root: &std::path::Path) -> Vec<(String, std::path::PathBuf)> {
    let mut found = Vec::new();
    let mut folders = vec![(String::new(), root.join("shaders").join("XEshaders"))];
    while let Some((prefix, folder)) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                folders.push((format!("{prefix}{name}/"), path));
            } else if path.extension().is_some_and(|extension| extension == "wgsl") {
                let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
                found.push((format!("{prefix}{stem}"), path));
            }
        }
    }
    found
}

/// The weather functions (W622) compile in a file that calls each of them: the table of
/// `weather_mix` is indexed by values that are not constants.
#[test]
fn a_file_that_calls_the_weather_functions_compiles() {
    let text = "//! interface: mge-xe-wgsl 1\n//! passes: main\n\n\
            @fragment fn main(in: Quad) -> @location(0) vec4f {\n\
            \x20   var known = 0.0;\n\
            \x20   if weather_known() {\n\
            \x20       known = 1.0;\n\
            \x20   }\n\
            \x20   let index = f32(weather_now() + weather_next());\n\
            \x20   let air = weather_mix(array<f32, 10>(0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0));\n\
            \x20   return vec4f(known, index, weather_ratio() + weather_other(), air);\n\
            }\n";
    let definition = Definition::of_file("weather", text).expect("the header");
    let source = format!("{COMMON}\n{}\n{}", variables_wgsl(&definition.variables), definition.source);
    crate::renderer::shader_check::check("weather", &source).expect("the file compiles");
}

/// The problems of post shader files: each must have a header that the renderer takes, and
/// WGSL that is valid with the common part and the functions of its variables, with each pass
/// a fragment function of it.
fn file_problems(files: &[(String, std::path::PathBuf)]) -> Vec<String> {
    use wgpu::naga;
    let mut problems = Vec::new();
    for (name, path) in files {
        let text = std::fs::read_to_string(path).unwrap();
        let definition = match Definition::of_file(name, &text) {
            Ok(definition) => definition,
            Err(problem) => {
                problems.push(format!("{}: {problem}", path.display()));
                continue;
            }
        };
        let (text, entries, form) = definition.compiled_text();
        if form == LastForm::Other {
            problems.push(format!("{name}: the last pass has another form and stays in 8 bits"));
        }
        let source = format!("{COMMON}\n{}\n{text}", variables_wgsl(&definition.variables));
        let module = match crate::renderer::shader_check::check(name, &source) {
            Ok(module) => module,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        for entry in &entries {
            if !module
                .entry_points
                .iter()
                .any(|point| point.name == *entry && point.stage == naga::ShaderStage::Fragment)
            {
                problems.push(format!("{name}: the pass {entry} is not a fragment function"));
            }
        }
    }
    problems
}

/// The number of post shader files in the packs of `ports/` at W609 step 5 (with the files in
/// folders of `XEshaders`). A walk that finds fewer has lost files.
const PACK_FILES_AT_LEAST: usize = 55;

/// The number of post shader files of our package.
const STOCK_FILES_AT_LEAST: usize = 8;

/// Each post shader file of the packs in `ports/` (`<pack>/shaders/XEshaders/*.wgsl`, also in
/// a folder of `XEshaders`) is valid.
#[test]
fn each_post_file_of_the_packs_is_valid() {
    let ports = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ports");
    let files: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(&ports)
        .expect("the folder ports")
        .flat_map(|pack| post_files(&pack.expect("a pack").path()))
        .collect();
    assert!(
        files.len() >= PACK_FILES_AT_LEAST,
        "{} post shader files in {}, and at least {PACK_FILES_AT_LEAST} were there",
        files.len(),
        ports.display()
    );
    let problems = file_problems(&files);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Each post shader file of our package (`assets/Data Files/shaders/XEshaders/*.wgsl`) is
/// valid: the renderer has no other copy of the stock shaders.
#[test]
fn each_stock_file_is_valid() {
    let files = post_files(&package_folder());
    assert!(
        files.len() >= STOCK_FILES_AT_LEAST,
        "{} post shader files in our package, and at least {STOCK_FILES_AT_LEAST} ship",
        files.len()
    );
    for name in [
        "Sunshafts",
        "Underwater Effects",
        "SSAO S_A",
        "Eye Adaptation (HDR)",
        "Bloom",
    ] {
        assert!(
            files.iter().any(|(file, _)| file == name),
            "no file {name}.wgsl in our package"
        );
    }
    let problems = file_problems(&files);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    // The ambient occlusion of the default chain goes under the steam and the flames.
    let (name, path) = files.iter().find(|(file, _)| file == "SSAO S_A").expect("SSAO S_A");
    let definition = Definition::of_file(name, &std::fs::read_to_string(path).unwrap()).unwrap();
    assert!(definition.before_blends);
}

/// Each post shader of the documentation (`docs/examples/*.wgsl`) is valid, so that a reader can
/// copy it. The water shader of that folder has a test of its own (`water/volume.rs`).
#[test]
fn each_example_of_the_docs_is_valid() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/examples");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&folder).expect("the folder docs/examples") {
        let path = entry.expect("an example").path();
        let is_shader = path.extension().is_some_and(|extension| extension == "wgsl");
        if is_shader && path.file_stem().is_some_and(|stem| stem != "water_foam") {
            files.push((path.file_stem().unwrap().to_string_lossy().into_owned(), path));
        }
    }
    assert!(files.len() >= 7, "{} examples in {}", files.len(), folder.display());
    let problems = file_problems(&files);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The hand-written list of the names that got `_`, before naga's lists replaced it (W771).
const OLD_TAKEN: &[&str] = &[
    "abs",
    "acos",
    "all",
    "any",
    "asin",
    "atan",
    "ceil",
    "clamp",
    "cos",
    "cross",
    "degrees",
    "distance",
    "dot",
    "exp",
    "floor",
    "fract",
    "length",
    "log",
    "max",
    "min",
    "mix",
    "modf",
    "normalize",
    "pow",
    "radians",
    "reflect",
    "round",
    "saturate",
    "sign",
    "sin",
    "smoothstep",
    "sqrt",
    "step",
    "tan",
    "trunc",
    "select",
    "sample",
    "filter",
    "target",
    "texture",
    "loop",
    "switch",
    "default",
    "const",
    "var",
    "let",
    "fn",
    "struct",
    "return",
    "if",
    "else",
    "for",
    "while",
    "break",
    "continue",
    "discard",
    "true",
    "false",
    "u",
    "vs",
    "modv",
    "rcpres",
    "mview",
    "mproj",
];

/// naga's lists change the function name of no variable of a shipped post shader file (the
/// packs of `ports/` and our package), and each name of the old list still gets `_` (W771,
/// verdict 1002). A changed name breaks each file that calls the function by its old name.
#[test]
fn naga_s_lists_change_no_function_name_of_a_shipped_file() {
    for name in OLD_TAKEN {
        assert_eq!(function_name(name), format!("{name}_"));
    }
    let ports = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ports");
    let mut files: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(&ports)
        .expect("the folder ports")
        .flat_map(|pack| post_files(&pack.expect("a pack").path()))
        .collect();
    files.extend(post_files(&package_folder()));
    assert!(files.len() >= PACK_FILES_AT_LEAST + STOCK_FILES_AT_LEAST);
    let mut variables = 0;
    let mut changed = Vec::new();
    for (name, path) in &files {
        let text = std::fs::read_to_string(path).unwrap();
        let definition = Definition::of_file(name, &text).expect("the header");
        for variable in &definition.variables {
            variables += 1;
            let old = if OLD_TAKEN.contains(&variable.name.as_str()) {
                format!("{}_", variable.name)
            } else {
                variable.name.clone()
            };
            if function_name(&variable.name) != old {
                changed.push(format!("{name}: {}", variable.name));
            }
        }
    }
    assert!(variables > 0, "the files have no variables");
    assert!(changed.is_empty(), "{}", changed.join("\n"));
}

/// The null of the two tests above: a file with a pass that is not a function of it, and a
/// file with no header, are problems.
#[test]
fn a_bad_post_file_is_a_problem() {
    let folder = std::env::temp_dir().join(format!("w609-post-files-{}", std::process::id()));
    let shaders = folder.join("shaders").join("XEshaders");
    std::fs::create_dir_all(shaders.join("Sub")).unwrap();
    let good = "//! interface: mge-xe-wgsl 1\n//! passes: tint\n\n@fragment fn tint(in: Quad) -> @location(0) vec4f { return vec4f(1.0); }\n";
    std::fs::write(shaders.join("good.wgsl"), good).unwrap();
    std::fs::write(
        shaders.join("Sub").join("bad.wgsl"),
        good.replace("passes: tint", "passes: other"),
    )
    .unwrap();
    std::fs::write(shaders.join("none.wgsl"), "fn f() {}\n").unwrap();
    let mut files = post_files(&folder);
    files.sort();
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    let problems = file_problems(&files);
    for file in ["good.wgsl", "none.wgsl", "Sub/bad.wgsl"] {
        std::fs::remove_file(shaders.join(file)).unwrap();
    }
    for empty in [shaders.join("Sub"), shaders.clone(), folder.join("shaders"), folder.clone()] {
        std::fs::remove_dir(empty).unwrap();
    }
    assert_eq!(names, ["Sub/bad", "good", "none"]);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(
        problems[0].contains("Sub/bad: the last pass has another form and stays in 8 bits"),
        "{problems:?}"
    );
    assert!(
        problems[1].contains("Sub/bad: the pass other is not a fragment function"),
        "{problems:?}"
    );
    assert!(problems[2].contains("none.wgsl"), "{problems:?}");
}

/// W609 step 5: a chain name with no `.wgsl` file is skipped with its line and its note, also
/// when an effect file of that name is there. The null: with the file, the name gives its
/// shader; a file whose first lines are not right is not used.
#[test]
fn a_name_without_a_wgsl_file_is_skipped() {
    let only_fx = |path: &str| (path == "shaders/XEshaders/Sunshafts.fx").then(|| b"technique T0 {}\n".to_vec());
    assert_eq!(
        Definition::of_chain_name("Sunshafts", &only_fx).unwrap_err(),
        Skip {
            line: "post: no file Sunshafts.wgsl; skipped".to_string(),
            note: "The wgpu renderer has no file Sunshafts.wgsl.".to_string(),
        }
    );
    let nothing = |_: &str| None::<Vec<u8>>;
    assert_eq!(
        Definition::of_chain_name("x", &nothing).unwrap_err().line,
        "post: no file x.wgsl; skipped"
    );
    let text = "//! interface: mge-xe-wgsl 1\n//! passes: tint\n\n@fragment fn tint(in: Quad) -> @location(0) vec4f { return vec4f(1.0); }\n";
    let with_file = |path: &str| (path == "shaders/XEshaders/tint.wgsl").then(|| text.as_bytes().to_vec());
    let definition = Definition::of_chain_name("tint", &with_file).unwrap();
    assert_eq!(definition.name, "tint");
    assert_eq!(definition.passes, vec![("tint".to_string(), 1, false)]);
    // A byte order mark at the start of the file goes: the WGSL compiler does not accept it.
    let marked = |_: &str| Some(format!("\u{feff}{text}").into_bytes());
    assert_eq!(Definition::of_chain_name("tint", &marked).unwrap(), definition);
    let bad = |_: &str| Some(b"//! passes tint\n".to_vec());
    let skip = Definition::of_chain_name("tint", &bad).unwrap_err();
    assert!(
        skip.line.starts_with("post: the shader file tint.wgsl is not used: "),
        "{}",
        skip.line
    );
    assert!(
        skip.note
            .starts_with("The first lines of tint.wgsl (the lines with //!) are not right: "),
        "{}",
        skip.note
    );
}

/// W660: the last pass of a file is clamped and draws into 16-bit floats. Its function is no
/// entry point any more, keeps its line, and the new entry point returns it clamped; the file
/// compiles; the passes before keep their format. The null: a last pass in 16-bit floats by its
/// header, a last pass of another form, and a function that is two passes keep the file as it
/// is, and the last pass of another form stays in 8 bits.
#[test]
fn the_last_pass_is_clamped_into_half_floats() {
    use wgpu::naga;
    let file = "//! interface: mge-xe-wgsl 1\n//! passes: first, last\n\n\
            @fragment fn first(in: Quad) -> @location(0) vec4f {\n\
            \x20   return vec4f(0.5);\n\
            }\n\
            @fragment fn last(in: Quad) -> @location(0) vec4f {\n\
            \x20   return textureSampleLevel(lastpass, linear_clamp, in.tex, 0.0);\n\
            }\n";
    let definition = Definition::of_file("two", file).unwrap();
    let (text, entries, form) = definition.compiled_text();
    assert_eq!(form, LastForm::Clamped);
    assert_eq!(definition.half_floats(form), [false, true]);
    assert_eq!(entries, ["first", "mge_xe_clamped_last"]);
    assert!(
        text.contains("@fragment fn first(in: Quad) -> @location(0) vec4f {"),
        "{text}"
    );
    assert!(text.contains("\nfn last(in: Quad) -> vec4f {"), "{text}");
    assert!(text.contains("return clamp(last(in), vec4f(0.0), vec4f(1.0));"), "{text}");
    let line_of = |t: &str| t.lines().position(|line| line.contains("fn last("));
    assert_eq!(line_of(&text), line_of(file), "the function keeps its line");
    let source = format!("{COMMON}\n{}\n{text}", variables_wgsl(&definition.variables));
    let module = crate::renderer::shader_check::check("two", &source).expect("the clamped file compiles");
    let fragments: Vec<&str> = module
        .entry_points
        .iter()
        .filter(|point| point.stage == naga::ShaderStage::Fragment)
        .map(|point| point.name.as_str())
        .collect();
    assert_eq!(fragments, ["first", "mge_xe_clamped_last"]);

    let own = vec!["first".to_string(), "last".to_string()];
    let half = Definition::of_file("half", &file.replace("first, last", "first, last f16")).unwrap();
    assert_eq!(half.compiled_text(), (half.source.clone(), own.clone(), LastForm::HalfFloat));
    assert_eq!(half.half_floats(LastForm::HalfFloat), [false, true]);
    let other = Definition::of_file("other", &file.replace("fn last(in: Quad)", "fn last(q: Quad)")).unwrap();
    assert_eq!(other.compiled_text(), (other.source.clone(), own, LastForm::Other));
    assert_eq!(other.half_floats(LastForm::Other), [false, false]);
    let twice = Definition::of_file("twice", &file.replace("first, last", "last, last")).unwrap();
    assert_eq!(twice.compiled_text().2, LastForm::Other);
}

/// The files whose last pass, or a function that it calls, has a form that can pack data into
/// 8 bits (a multiply by 255, `fract`, `floor`, `%`), each read (W660, verdicts 807 4.2 and
/// 812 4.2): none stores data there. CRT, Disorient and deband_fogaware make noise,
/// jop_adjuster wraps a hue, CRT draws scanlines, Invisibility moves a coordinate, the three fog
/// boxes add their own dither (ports of other authors' files keep it) and the two of Vapourmist
/// make noise, Point Glow calls
/// its setting `near_floor` (no `floor`), jop_lut and XERO-lut find the slice of a colour
/// table, Cinematic Bokeh DoF finds the place of a tap, SSAO S_A finds the texel of a depth
/// read (W753), and underwaterdust repeats space into the cells of its dust. Eternal Shine and
/// Point Glow have no dither of their own since W766 commit 5: their input is the float scene,
/// and the output pass dithers once at the end.
const LAST_PASS_FORMS_READ: [&str; 15] = [
    "CRT",
    "CRT Zoomed Out",
    "Cinematic Bokeh DoF",
    "Disorient",
    "Invisibility",
    "Point Glow",
    "SSAO S_A",
    "XERO-lut",
    "deband_fogaware",
    "jop_adjuster",
    "jop_lut",
    "oj_me_fog_box",
    "tew_dust",
    "tew_fogbox",
    "underwaterdust",
];

/// The body of the function `name` in `text`, with its braces.
fn function_body<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let start = text.find(&format!("fn {name}("))?;
    let open = start + text[start..].find('{')?;
    let mut depth = 0;
    for (at, c) in text[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[open..=open + at]);
                }
            }
            _ => {}
        }
    }
    None
}

/// The body of the function `entry` in `text` and the bodies of the functions of `text` that it
/// calls: one level, as a pass that packs data can do it in a helper.
fn pass_bodies(text: &str, entry: &str) -> String {
    let body = function_body(text, entry).unwrap_or_else(|| panic!("no function {entry}"));
    let mut all = body.to_string();
    let mut called: Vec<&str> = Vec::new();
    let mut start = None;
    for (at, c) in body.char_indices() {
        if c.is_ascii_alphanumeric() || c == '_' {
            start.get_or_insert(at);
            continue;
        }
        if let Some(from) = start.take() {
            let name = &body[from..at];
            if c == '(' && name != entry && !called.contains(&name) {
                called.push(name);
            }
        }
    }
    for name in called {
        if let Some(helper) = function_body(text, name) {
            all.push_str(helper);
        }
    }
    all
}

/// The last pass of a shader is a picture, which the renderer stores in 16-bit floats (W660):
/// no post shader file of the packs and of our package has a form in its last pass, or in a
/// function of the file that the last pass calls, that can pack data, other than the files read
/// and named in [`LAST_PASS_FORMS_READ`]. A new file with such a form fails here until someone
/// reads it and names it.
#[test]
fn no_last_pass_packs_data() {
    let ports = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ports");
    let mut files: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(&ports)
        .expect("the folder ports")
        .flat_map(|pack| post_files(&pack.expect("a pack").path()))
        .collect();
    files.extend(post_files(&package_folder()));
    assert!(files.len() >= PACK_FILES_AT_LEAST + STOCK_FILES_AT_LEAST);
    let mut found: Vec<String> = Vec::new();
    for (name, path) in &files {
        let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        let definition = Definition::of_file(name, &text).unwrap();
        let (entry, _, _) = definition.passes.last().expect("a pass");
        let body = pass_bodies(&text, entry);
        if ["255", "fract(", "floor(", "%"].iter().any(|form| body.contains(form)) {
            found.push(name.clone());
        }
    }
    found.sort();
    assert_eq!(
        found, LAST_PASS_FORMS_READ,
        "a last pass with a form that can pack data: read it, then name it in LAST_PASS_FORMS_READ"
    );
}

/// The structs of the frame group have the fields of the shaders'. The shader has the values of the shadow
/// ([`Receiver`]) in the struct of the world around the view itself.
#[test]
fn the_structs_of_the_frame_have_the_fields_of_their_wgsl() {
    use crate::renderer::shared_structs::{assert_shared, rust_fields, wgsl_struct};
    assert_shared!(COMMON, "Variables", Variables:
        mview, mproj, eyevec, eyepos, sunvec, suncol, sunamb, sunpos, hdr, fogcol, fognearcol, fog_near, switches,
        weather);
    // A copy of the crate's light.
    assert_shared!(COMMON, "FrameLight", nirender_wgpu::LightData:
        diffuse, ambient, position, direction, attenuation, cone);
    // The shader does not name the pad at the end.
    let (fields, size) = wgsl_struct(COMMON, "FrameLightInfo");
    assert_eq!(fields, rust_fields!(FrameLightInfo: offset, count));
    assert_eq!(size, size_of::<FrameLightInfo>());

    assert_eq!(std::mem::offset_of!(AroundValues, receiver), 0);
    let mut fields = rust_fields!(Receiver:
        matrices as cascades, ends, ranges, axis, filter as filter_values, texels);
    fields.extend(rust_fields!(AroundValues: land_place, known));
    assert_eq!(wgsl_struct(COMMON, "WorldAround"), (fields, size_of::<AroundValues>()));
}
