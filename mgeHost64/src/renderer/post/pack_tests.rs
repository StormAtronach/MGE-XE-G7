//! The tests of the pack file of Eternal Shine (`ports/Eternal Shine - wgpu shaders`), which has no
//! port: its glow terms run on the GPU against a sum along the ray, and its header has the settings of
//! the mod. Moved from post_look.rs when the ports went (W609 step 5, verdict 734 4.1).
use super::*;

/// Each setting of `header` with the first value of its default (0 without one), in the
/// order of the settings.
fn setting_defaults(header: &mge_config::post_header::Header) -> Vec<(&str, f32)> {
    header
        .settings
        .iter()
        .map(|name| {
            let default = header.variable(name).and_then(|variable| variable.default.first().copied());
            (name.as_str(), default.unwrap_or(0.0))
        })
        .collect()
}

/// The file of the pack "Eternal Shine - wgpu shaders".
const ETERNAL_SHINE_FILE: &str =
    include_str!("../../../../ports/Eternal Shine - wgpu shaders/shaders/XEshaders/Eternal Shine.wgsl");

/// The glow terms of the file: from its first function to the function `glow_air`. They
/// read nothing of the frame, so a test runs them alone.
fn glow_terms() -> &'static str {
    let start = ETERNAL_SHINE_FILE.find("fn glow_density(").expect("glow_density in the file");
    let end = ETERNAL_SHINE_FILE.find("fn glow_air(").expect("glow_air in the file");
    &ETERNAL_SHINE_FILE[start..end]
}

/// Runs `cases`, WGSL with `fn case_of(i: u32) -> vec4f` after the glow terms, for `count`
/// cases (at most 16) on the GPU, and gives the results.
fn glow_cases(cases: &str, count: u32) -> Vec<[f32; 4]> {
    cases_on_gpu(glow_terms(), cases, count)
}

/// Runs `cases`, WGSL with `fn case_of(i: u32) -> vec4f` after `terms`, for `count` cases
/// (at most 16) on the GPU, and gives the results.
fn cases_on_gpu(terms: &str, cases: &str, count: u32) -> Vec<[f32; 4]> {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map(nirender_wgpu::queue::Queue::pair)
        .expect("a device");
    let target = device.counted_texture(&wgpu::TextureDescriptor {
        label: Some("test glow"),
        size: wgpu::Extent3d {
            width: count,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let source = format!(
        "{}{cases}
@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {{
    return vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0);
}}
@fragment fn fs(@builtin(position) position: vec4f) -> @location(0) vec4f {{
    return case_of(u32(position.x));
}}
",
        terms
    );
    let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("test glow"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("test glow"),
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
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::TextureFormat::Rgba32Float.into())],
        }),
        multiview_mask: None,
        cache: None,
    });
    let readback = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("test glow"),
        size: wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let target_view = target.counted_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test glow"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                depth_slice: None,
                resolve_target: None,
                ops: Default::default(),
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.draw(0..3, 0..1);
    }
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT),
                rows_per_image: None,
            },
        },
        target.size(),
    );
    queue.submit([encoder.finish()]);
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.expect("the map"));
    device.poll(wgpu::PollType::wait_indefinitely()).expect("the poll");
    let bytes = readback.slice(..).get_mapped_range().expect("the mapped range");
    let floats: &[f32] = bytemuck::cast_slice(&bytes);
    floats
        .chunks(4)
        .take(count as usize)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect()
}

/// The density by a sum of small steps along the ray, in the units of the sphere.
fn density_by_steps(o: [f32; 3], d: [f32; 3], far: f32) -> f32 {
    const STEPS: usize = 200_000;
    let (o, d, far) = (o.map(f64::from), d.map(f64::from), f64::from(far));
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let end = far.min(10.0);
    let step = end / STEPS as f64;
    let mut sum = 0.0;
    for i in 0..STEPS {
        let t = (i as f64 + 0.5) * step;
        let p: Vec<f64> = (0..3).map(|a| o[a] + t * d[a] / length).collect();
        sum += (1.0 - (p[0] * p[0] + p[1] * p[1] + p[2] * p[2])).max(0.0) * step;
    }
    (sum * 0.75) as f32
}

/// The density of the shader is the sum along the ray: through the centre, off the centre,
/// from inside the sphere, cut by a surface, behind the eye, and past the sphere.
#[test]
#[ignore = "needs a GPU"]
fn the_density_is_the_sum_along_the_ray() {
    let cases: [([f32; 3], [f32; 3], f32); 6] = [
        ([0.0, -3.0, 0.0], [0.0, 1.0, 0.0], 100.0),
        ([0.4, -3.0, 0.2], [0.0, 1.0, 0.0], 100.0),
        ([0.1, 0.2, -0.3], [0.6, 0.0, 0.8], 100.0),
        ([0.0, -3.0, 0.0], [0.0, 1.0, 0.0], 2.7),
        ([0.0, 3.0, 0.0], [0.0, 1.0, 0.0], 100.0),
        ([1.5, -3.0, 0.0], [0.0, 1.0, 0.0], 100.0),
    ];
    let list = cases
        .iter()
        .map(|(o, d, far)| {
            format!(
                "glow_density(vec3f({:?}, {:?}, {:?}), vec3f({:?}, {:?}, {:?}), {far:?})",
                o[0], o[1], o[2], d[0], d[1], d[2]
            )
        })
        .collect::<Vec<_>>();
    let body = list
        .iter()
        .enumerate()
        .map(|(i, call)| format!("    if i == {i}u {{ return vec4f({call}); }}\n"))
        .collect::<String>();
    let results = glow_cases(
        &format!("fn case_of(i: u32) -> vec4f {{\n{body}    return vec4f(0.0);\n}}\n"),
        6,
    );
    for ((o, d, far), result) in cases.iter().zip(&results) {
        let want = density_by_steps(*o, *d, *far);
        assert!(
            (want - result[0]).abs() < 1e-3,
            "the ray from {o:?} along {d:?} to {far}: the shader gave {}, the sum {want}",
            result[0]
        );
    }
    // The ray through the centre gathers 1, and the ray past the sphere none.
    assert!((results[0][0] - 1.0).abs() < 1e-4);
    assert_eq!(results[5][0], 0.0);
}

/// A light of radius 1000 reaches 1000 units, and its glow sphere is about 3256: a ray that
/// passes 2000 units from it, out of its reach, gets the glow. A ray past the sphere, and a
/// pixel whose surface is before the sphere, get none.
#[test]
#[ignore = "needs a GPU"]
fn a_pixel_in_the_glow_and_out_of_the_reach_gets_the_glow() {
    let cases = "
fn case_of(i: u32) -> vec4f {
    let colour = vec3f(1.0, 0.8, 0.5);
    let centre = vec3f(2000.0, 6000.0, 0.0);
    let dir = vec3f(0.0, 1.0, 0.0);
    if i == 0u {
        return vec4f(glow_light(colour, 1000.0, 0.3, centre, dir, 1.0e7, 1.0), glow_sphere(glow_word(1000.0, 0.3)));
    }
    if i == 1u {
        return vec4f(glow_light(colour, 1000.0, 0.3, vec3f(4000.0, 6000.0, 0.0), dir, 1.0e7, 1.0), 0.0);
    }
    return vec4f(glow_light(colour, 1000.0, 0.3, centre, dir, 500.0, 1.0), 0.0);
}
";
    let results = glow_cases(cases, 3);
    let sphere = results[0][3];
    assert!(
        (sphere - 3256.0).abs() < 5.0,
        "the sphere of a light of radius 1000: {sphere}"
    );
    assert!(
        results[0][0] > 0.0 && results[0][1] > 0.0,
        "the glow out of the reach: {:?}",
        results[0]
    );
    assert_eq!(results[1][..3], [0.0; 3], "a ray past the sphere");
    assert_eq!(results[2][..3], [0.0; 3], "a surface before the sphere");
}

/// The file reads the lights of the frame (the chain then asks for them) and has the glow
/// terms of the tests.
#[test]
fn the_glow_file_reads_the_lights_and_has_the_terms() {
    assert!(ETERNAL_SHINE_FILE.contains("frame_lights"));
    for term in ["glow_density", "glow_word", "glow_sphere", "glow_light"] {
        assert!(glow_terms().contains(&format!("fn {term}(")), "{term}");
    }
}

/// The variables of the file are its settings, with the defaults of the mod's Lua
/// (`mwse.loadConfig` of its main.lua) and the owner's 100 units of `near_eye`, and the file
/// reads each one.
#[test]
fn the_glow_values_are_the_settings_of_the_file() {
    let header = mge_config::post_header::parse(ETERNAL_SHINE_FILE).expect("the header");
    let have = setting_defaults(&header);
    let want = [
        ("radmult", 0.3),
        ("int", 0.25),
        ("ext", 0.4),
        ("rain", 0.5),
        ("near_eye", 100.0),
        ("fog", 0.75),
        ("storm", 0.75),
    ];
    assert_eq!(have, want);
    assert_eq!(header.variables.len(), header.settings.len());
    for (name, _) in want {
        assert!(ETERNAL_SHINE_FILE.contains(&format!("{name}()")), "the file reads {name}");
    }
}

/// The file "Point Glow" of the pack "zesterer's shader ports" (W788 step 2).
const POINT_GLOW_FILE: &str =
    include_str!("../../../../ports/zesterer's shader ports - wgpu shaders/shaders/XEshaders/Point Glow.wgsl");

/// The settings of the point glow with their defaults, in the order of the header.
const POINT_GLOW_SETTINGS: [(&str, f32); 11] = [
    ("intensity", 0.35),
    ("falloff", 1.175),
    ("spread", 0.6),
    ("core", 42.0),
    ("reach", 5000.0),
    ("near_start", 50.0),
    ("near_full", 100.0),
    ("near_floor", 0.2),
    ("radius_cut", 1.0),
    ("spot_lights", 0.0),
    ("mist_spread", 0.0),
];

/// The halo terms of the point glow: from its first function to `halo_mist`. They read
/// nothing of the frame, so a test runs them alone.
fn halo_terms() -> &'static str {
    let start = POINT_GLOW_FILE.find("fn halo_takes(").expect("halo_takes in the file");
    let end = POINT_GLOW_FILE.find("fn halo_mist(").expect("halo_mist in the file");
    &POINT_GLOW_FILE[start..end]
}

/// The halo of one light by the steps of the plan, with the default settings: the nearest
/// point of the ray between the eye and the surface, the window of the radius cut (0 for
/// none), the profile, the far fade by the light's distance along the ray (not stopped at
/// the surface, W788 F2) and the near fade.
fn halo_by_steps(centre: [f64; 3], dir: [f64; 3], far: f64, radius: f64) -> f64 {
    let (core, falloff, spread, reach) = (42.0_f64, 1.175_f64, 0.6_f64, 5000.0_f64);
    let (near_start, near_full, near_floor) = (50.0_f64, 100.0_f64, 0.2_f64);
    let light_along = centre[0] * dir[0] + centre[1] * dir[1] + centre[2] * dir[2];
    let along = light_along.clamp(0.0, far);
    let off: Vec<f64> = (0..3).map(|a| centre[a] - along * dir[a]).collect();
    let d2 = off.iter().map(|x| x * x).sum::<f64>();
    let window = if radius > 0.0 {
        if d2 >= radius * radius {
            return 0.0;
        }
        1.0 - d2 / (radius * radius)
    } else {
        1.0
    };
    let profile = (1.0 / (core * core + d2.powf(falloff))).powf(spread);
    let far_fade = (1.0 - light_along.max(0.0) / reach).clamp(0.0, 1.0);
    let eye = centre.iter().map(|x| x * x).sum::<f64>().sqrt();
    let near_fade = near_floor + (1.0 - near_floor) * ((eye - near_start) / (near_full - near_start)).clamp(0.0, 1.0);
    profile * window * far_fade * near_fade
}

/// The halo of the shader is the halo by the steps: at the light, a light behind the eye, a
/// light behind the surface, out of and inside the radius cut, a light near the eye, and a
/// light beyond the reach.
#[test]
#[ignore = "needs a GPU"]
fn the_halo_is_the_halo_by_the_steps() {
    let up = [0.0, 1.0, 0.0];
    let cases: [([f64; 3], f64, f64); 7] = [
        ([0.0, 1000.0, 0.0], 1.0e7, 0.0),
        ([0.0, -300.0, 30.0], 1.0e7, 0.0),
        ([50.0, 2000.0, 0.0], 1500.0, 0.0),
        ([300.0, 1000.0, 0.0], 1.0e7, 200.0),
        ([100.0, 1000.0, 0.0], 1.0e7, 200.0),
        ([0.0, 25.0, 0.0], 1.0e7, 0.0),
        ([0.0, 6000.0, 0.0], 1.0e7, 0.0),
    ];
    let body = cases
        .iter()
        .enumerate()
        .map(|(i, (c, far, radius))| {
            format!(
                "    if i == {i}u {{ return vec4f(halo_strength(vec3f({:?}, {:?}, {:?}), vec3f(0.0, 1.0, 0.0), {far:?}, {radius:?}, shape, near)); }}\n",
                c[0], c[1], c[2]
            )
        })
        .collect::<String>();
    let source = format!(
        "fn case_of(i: u32) -> vec4f {{\n    let shape = vec4f(42.0, 1.175, 0.6, 5000.0);\n    let near = vec3f(50.0, 100.0, 0.2);\n{body}    return vec4f(0.0);\n}}\n"
    );
    let results = cases_on_gpu(halo_terms(), &source, cases.len() as u32);
    for ((centre, far, radius), result) in cases.iter().zip(&results) {
        let want = halo_by_steps(*centre, up, *far, *radius);
        let have = f64::from(result[0]);
        assert!(
            (want - have).abs() <= 1e-3 * want.abs() + 1e-9,
            "the light at {centre:?}, surface {far}, radius {radius}: the shader gave {have}, the steps {want}"
        );
    }
    assert!(
        results[0][0] > results[2][0] && results[2][0] > 0.0,
        "a light behind the surface: {results:?}"
    );
    assert_eq!(results[3][0], 0.0, "a light out of the radius cut");
    assert_eq!(results[6][0], 0.0, "a light beyond the reach");
    // The light 25 units ahead is on the ray: the peak, its far fade, and the near floor 0.2.
    let peak = (1.0_f64 / (42.0 * 42.0)).powf(0.6) * (1.0 - 25.0 / 5000.0);
    let floor = f64::from(results[5][0]) / peak;
    assert!((floor - 0.2).abs() < 1e-3, "the near floor: {floor}");
}

/// Point lights get a halo, spot lights only with `spot_lights`, directional lights never; the
/// cut takes the game's radius, else the range, else none.
#[test]
#[ignore = "needs a GPU"]
fn the_halo_takes_its_lights_and_its_radius() {
    let cases = "
fn case_of(i: u32) -> vec4f {
    if i == 0u {
        return vec4f(f32(halo_takes(1.0, false)), f32(halo_takes(2.0, false)), f32(halo_takes(2.0, true)), f32(halo_takes(3.0, true)));
    }
    return vec4f(halo_radius(500.0, 350.0, true), halo_radius(0.0, 350.0, true), halo_radius(500.0, 350.0, false), halo_radius(0.0, 0.0, true));
}
";
    let results = cases_on_gpu(halo_terms(), cases, 2);
    assert_eq!(
        results[0],
        [1.0, 0.0, 1.0, 0.0],
        "point, spot, spot with spot_lights, directional"
    );
    assert_eq!(results[1], [500.0, 350.0, 0.0, 0.0], "the radius, the range, no cut, none");
}

/// The knee of the point glow's add: from `HALO_KNEE` to `HALO_SKY`. It reads nothing of
/// the frame, so a test runs it alone.
fn knee_terms() -> &'static str {
    let start = POINT_GLOW_FILE.find("const HALO_KNEE").expect("HALO_KNEE in the file");
    let end = POINT_GLOW_FILE.find("const HALO_SKY").expect("HALO_SKY in the file");
    &POINT_GLOW_FILE[start..end]
}

/// The add of a halo `h` by the steps of the plan (W788 F1): h itself up to the knee 0.25,
/// and above it 0.25 + 0.75 x / (1 + x), with x = (h - 0.25) / 0.75.
fn knee_by_steps(h: f64) -> f64 {
    let knee = 0.25;
    if h <= knee {
        return h;
    }
    let x = (h - knee) / (1.0 - knee);
    knee + (1.0 - knee) * x / (1.0 + x)
}

/// The add of the halo is the knee by the steps, for each channel, with the added levels of
/// the plan's table: the weak halo is the plain add, and a strong one stays under 1.
#[test]
#[ignore = "needs a GPU"]
fn the_halo_add_is_the_knee_by_the_steps() {
    // The halo and its added level of 8 bits in the plan's table.
    let table: [(f64, f64); 6] = [
        (0.0175, 4.5),
        (0.05, 12.8),
        (0.126, 32.1),
        (0.39, 93.8),
        (1.0, 159.4),
        (5.0, 228.9),
    ];
    let body = table
        .iter()
        .enumerate()
        .map(|(i, (h, _))| format!("    if i == {i}u {{ return vec4f(halo_knee(vec3f({h:?})), 0.0); }}\n"))
        .collect::<String>();
    let channels = table.len();
    let source = format!(
        "fn case_of(i: u32) -> vec4f {{\n{body}    if i == {channels}u {{ return vec4f(halo_knee(vec3f(0.05, 0.39, 100.0)), 0.0); }}\n    return vec4f(0.0);\n}}\n"
    );
    let results = cases_on_gpu(knee_terms(), &source, channels as u32 + 1);
    for ((h, levels), result) in table.iter().zip(&results) {
        let want = knee_by_steps(*h);
        let have = f64::from(result[0]);
        assert!(
            (want - have).abs() <= 1e-5,
            "the halo {h}: the shader gave {have}, the steps {want}"
        );
        assert!(
            (have * 255.0 - levels).abs() <= 0.05,
            "the halo {h}: {} levels, the table {levels}",
            have * 255.0
        );
    }
    // Each channel takes its own knee: the plain add, the soft limit, and near 1 but under it.
    let mixed = results[channels];
    assert!((f64::from(mixed[0]) - 0.05).abs() <= 1e-6, "the weak channel: {mixed:?}");
    assert!(
        (f64::from(mixed[1]) - knee_by_steps(0.39)).abs() <= 1e-5,
        "the middle channel: {mixed:?}"
    );
    assert!(mixed[2] > 0.99 && mixed[2] < 1.0, "the strong channel: {mixed:?}");
}

/// The variables of the point glow are its settings with the defaults of the plan, the file
/// reads each one, and it reads the lights of the frame.
#[test]
fn the_point_glow_values_are_the_settings_of_the_file() {
    let header = mge_config::post_header::parse(POINT_GLOW_FILE).expect("the header");
    let have = setting_defaults(&header);
    assert_eq!(have, POINT_GLOW_SETTINGS);
    assert_eq!(header.variables.len(), header.settings.len());
    for (name, _) in POINT_GLOW_SETTINGS {
        assert!(POINT_GLOW_FILE.contains(&format!("{name}()")), "the file reads {name}");
    }
    assert!(POINT_GLOW_FILE.contains("frame_lights"));
}
