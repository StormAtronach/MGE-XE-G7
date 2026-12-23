//! The two passes of the shadow's history on the GPU, on a synthetic world's depth (a wall
//! across the picture at one distance) and a synthetic shadow map (a caster over the left half
//! of cascade 0). Needs a GPU: `cargo test -p mgeHost64 -- --ignored shadow_temporal
//! --test-threads=1`.

use super::*;
use nirender_wgpu::objects::{Create, CreateView};

/// The picture of the test: 32 x 8 pixels.
const PICTURE: (u32, u32) = (32, 8);
/// The shadow map: 64 x 64 texels, four cascades; the caster covers the texels left of 32.
const MAP: u32 = 64;
/// The distance of the wall along the view axis.
const WALL: f64 = 100.0;
/// `shadow.kernel`: the radius of pass A's disk is half of it, 2.5 texels.
const KERNEL: f32 = 5.0;

fn device() -> (wgpu::Device, nirender_wgpu::queue::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
    pollster::block_on(adapter.request_device(&Default::default()))
        .map(nirender_wgpu::queue::Queue::pair)
        .expect("a device")
}

/// The camera of the test: at the origin looking along z, y up; 2 x 0.5 across at distance 1,
/// so the pixels are square. Near 1, far 1000.
fn camera(size: (u32, u32)) -> Camera {
    let (near, far) = (1.0, 1000.0);
    let mut projection = [0.0; 16];
    projection[0] = 1.0;
    projection[5] = 4.0;
    projection[10] = far / (far - near);
    projection[11] = 1.0;
    projection[14] = -near * far / (far - near);
    Camera {
        view: IDENTITY,
        projection,
        eye: [0.0; 3],
        size,
    }
}

/// The frame values of the test: cascade 0 maps the wall's x from -100 to 100 onto u from 0.375
/// to 0.625, so pixel `px` reads the map at texel 24 + px / 2 and the caster's edge (texel 32) is
/// at pixel 16; the wall's depth in the map is 0.5, the caster's 0.25. No bias, no normal offset,
/// the slices far beyond the wall.
fn values() -> [[f32; 4]; 32] {
    let mut values = [[0.0f32; 4]; 32];
    let cascade = frame_slots::SHADOW_CASCADES_01;
    values[cascade] = [1.0 / 400.0, 0.0, 0.0, 0.0];
    values[cascade + 1] = [0.0, 1.0 / 100.0, 0.0, 0.0];
    values[cascade + 3] = [0.0, 0.0, 0.5, 1.0];
    values[frame_slots::SHADOW_FILTER] = [0.0, 0.0, KERNEL, 1.0 / MAP as f32];
    values[frame_slots::SHADOW_SUN] = [0.0, 0.0, 0.0, 0.1];
    values[frame_slots::SHADOW_ENDS] = [1e5, 2e5, 3e5, 4e5];
    values[frame_slots::SHADOW_RANGES] = [1.0; 4];
    values[frame_slots::SHADOW_TEXELS] = [1.0; 4];
    values
}

/// The temporal frame `frame` with `reset`.
fn temporal_frame(frame: u64, size: (u32, u32), reset: Option<Reset>) -> TemporalFrame {
    TemporalFrame {
        frame,
        camera: camera(size),
        reset,
        values: values(),
        resolved: Resolved {
            alpha: 0.15,
            sun_view: [0.0, 0.0, 1.0],
            receiver_plane: 0.0,
        },
        receivers: None,
    }
}

/// The shadow map: depth 0.25 on the texels left of 32 in every cascade, 1 elsewhere.
fn shadow_map(device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: MAP,
        height: MAP,
        depth_or_array_layers: 4,
    };
    let texture = device.counted_texture(&wgpu::TextureDescriptor {
        label: Some("test shadow map"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: crate::renderer::shadow::MAP_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let texels: Vec<u16> = (0..4 * MAP * MAP)
        .map(|index| if index % MAP < MAP / 2 { 16384 } else { 65535 })
        .collect();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::DepthOnly,
        },
        bytemuck::cast_slice(&texels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(2 * MAP),
            rows_per_image: Some(MAP),
        },
        size,
    );
    texture.counted_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

/// A world's depth of `size` that the test clears to the depth of a distance.
fn world_depth(device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
    device
        .counted_texture(&wgpu::TextureDescriptor {
            label: Some("test world depth"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .counted_view(&Default::default())
}

/// Clears `depth` to the wall at `distance` with the projection of the test.
fn clear_depth(encoder: &mut wgpu::CommandEncoder, depth: &wgpu::TextureView, distance: f64) {
    let projection = camera(PICTURE).projection.map(|v| v as f32);
    let terms = nirender_wgpu::depth::terms(&projection);
    let d = terms[0] + terms[1] / distance as f32;
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("test world depth"),
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(d),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    });
}

/// The r and g of each pixel of a target of the passes, row by row.
fn read(device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue, view: &wgpu::TextureView) -> Vec<[f32; 2]> {
    const COPY: &str = "
@group(0) @binding(0) var source: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0);
}
@fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return textureLoad(source, vec2i(at.xy), 0);
}
";
    let (width, height) = PICTURE;
    let target = device.counted_texture(&wgpu::TextureDescriptor {
        label: Some("test read"),
        size: wgpu::Extent3d {
            width,
            height,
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
    let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("test read"),
        source: wgpu::ShaderSource::Wgsl(COPY.into()),
    });
    let pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("test read"),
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
    let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test read"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(view),
        }],
    });
    let bytes_per_row = width * 16;
    let readback = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("test read"),
        size: (bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let target_view = target.counted_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test read"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target_view,
                depth_slice: None,
                resolve_target: None,
                ops: Default::default(),
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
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
    floats.chunks(4).map(|pixel| [pixel[0], pixel[1]]).collect()
}

/// The shadow that pass A gives pixel `px` on average over the turns of its disk: the bilinear
/// compare (a texel left of 32 shadows) of each of the 8 taps, over the whole turn.
fn expected(px: u32) -> f64 {
    let u = 24.0 + px as f64 / 2.0;
    let radius = 0.5 * KERNEL as f64;
    let shadowed = |k: f64| if k < 32.0 { 1.0 } else { 0.0 };
    let bilinear = |u: f64| {
        let left = (u - 0.5).floor();
        let f = u - 0.5 - left;
        (1.0 - f) * shadowed(left) + f * shadowed(left + 1.0)
    };
    let turns = 3600;
    let mut sum = 0.0;
    for step in 0..turns {
        let angle = std::f64::consts::TAU * step as f64 / turns as f64;
        for i in 0..8 {
            let along = ((i as f64 + 0.5) / 8.0).sqrt() * radius;
            sum += bilinear(u + along * (angle + i as f64 * 2.399_963_23).cos());
        }
    }
    sum / (8 * turns) as f64
}

/// Runs passes A and B of one frame on a wall at `distance`; the reset that the resolve made.
#[allow(clippy::too_many_arguments)]
fn run_frame(
    device: &wgpu::Device,
    queue: &nirender_wgpu::queue::Queue,
    temporal: &mut ShadowTemporal,
    depth: &wgpu::TextureView,
    map: &wgpu::TextureView,
    frame: &TemporalFrame,
    previous: Option<&Camera>,
    distance: f64,
) -> Option<Reset> {
    let mut encoder = device.create_command_encoder(&Default::default());
    clear_depth(&mut encoder, depth, distance);
    let inputs = Inputs {
        depth,
        map,
        frame,
        previous,
    };
    let reset = temporal.run(device, queue, &mut encoder, &inputs);
    queue.submit([encoder.finish()]);
    reset
}

/// On a still wall with a caster's edge across it, the history converges to the shadow of the
/// disk over its turns: 1 under the caster, 0 past its reach, the edge between; it is steadier
/// than each frame's own shadow, and keeps the distance of the wall. A reset (an arrival) writes
/// the frame's own shadow alone; so does a frame whose wall moved by 50% of its distance (another
/// surface: the 2% rejection), while a move of 1% keeps the history (the null). A picture of
/// another size starts the history again.
#[test]
#[ignore = "needs a GPU"]
fn the_history_converges_on_a_still_edge_and_resets_by_its_rules() {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let (device, queue) = device();
    let mut temporal = ShadowTemporal::new(&device);
    let map = shadow_map(&device, &queue);
    let depth = world_depth(&device, PICTURE);
    let still = camera(PICTURE);
    let width = PICTURE.0 as usize;
    let column =
        |pixels: &[[f32; 2]], px: usize| -> Vec<f32> { pixels.iter().skip(px).step_by(width).map(|p| p[0]).collect() };

    // 60 frames: the first starts the history, the others read it.
    let mut raw_error = 0.0;
    let mut history_error = 0.0;
    for frame in 0..60u64 {
        let previous = (frame > 0).then_some(&still);
        let reset = run_frame(
            &device,
            &queue,
            &mut temporal,
            &depth,
            &map,
            &temporal_frame(frame, PICTURE, None),
            previous,
            WALL,
        );
        assert_eq!(reset, if frame == 0 { Some(Reset::First) } else { None }, "frame {frame}");
        if frame == 0 {
            let raw = read(&device, &queue, &temporal.targets.as_ref().unwrap().raw);
            let history = read(&device, &queue, &temporal.history().unwrap());
            assert_eq!(raw, history, "the first frame: the frame's own shadow");
        }
        if frame >= 40 {
            // The error of each frame's own shadow and of the history at the edge.
            let raw = read(&device, &queue, &temporal.targets.as_ref().unwrap().raw);
            let history = read(&device, &queue, &temporal.history().unwrap());
            for px in 12..21 {
                let wanted = expected(px as u32) as f32;
                raw_error += column(&raw, px).iter().map(|v| (v - wanted).abs()).sum::<f32>();
                history_error += column(&history, px).iter().map(|v| (v - wanted).abs()).sum::<f32>();
            }
        }
    }
    println!("the error at the edge over 20 frames: raw {raw_error}, history {history_error}");
    assert!(
        history_error < 0.5 * raw_error,
        "the history is not steadier: {history_error} {raw_error}"
    );

    let history = read(&device, &queue, &temporal.history().unwrap());
    for px in 0..width {
        let got = column(&history, px);
        let wanted = expected(px as u32) as f32;
        println!("pixel {px}: wanted {wanted:.3}, the history {got:.3?}");
        for value in got {
            let tolerance = if px <= 10 || px >= 22 { 2e-3 } else { 0.05 };
            assert!((value - wanted).abs() < tolerance, "pixel {px}: {value}, not {wanted}");
        }
    }
    for pixel in &history {
        assert!((pixel[1] - WALL as f32).abs() < 0.1, "the distance: {}", pixel[1]);
    }

    // An arrival: the frame's own shadow alone.
    let reset = run_frame(
        &device,
        &queue,
        &mut temporal,
        &depth,
        &map,
        &temporal_frame(60, PICTURE, Some(Reset::Arrival)),
        Some(&still),
        WALL,
    );
    assert_eq!(reset, Some(Reset::Arrival));
    let raw = read(&device, &queue, &temporal.targets.as_ref().unwrap().raw);
    assert_eq!(raw, read(&device, &queue, &temporal.history().unwrap()), "the arrival");

    // Two frames to give a history, then the wall at 150: another surface.
    for frame in 61..63 {
        run_frame(
            &device,
            &queue,
            &mut temporal,
            &depth,
            &map,
            &temporal_frame(frame, PICTURE, None),
            Some(&still),
            WALL,
        );
    }
    let reset = run_frame(
        &device,
        &queue,
        &mut temporal,
        &depth,
        &map,
        &temporal_frame(63, PICTURE, None),
        Some(&still),
        1.5 * WALL,
    );
    assert_eq!(reset, None);
    let raw = read(&device, &queue, &temporal.targets.as_ref().unwrap().raw);
    assert_eq!(raw, read(&device, &queue, &temporal.history().unwrap()), "another surface");

    // The null: the wall at 151.5, 1% from 150, keeps the history at the edge.
    run_frame(
        &device,
        &queue,
        &mut temporal,
        &depth,
        &map,
        &temporal_frame(64, PICTURE, None),
        Some(&still),
        1.51 * WALL,
    );
    let raw = read(&device, &queue, &temporal.targets.as_ref().unwrap().raw);
    let history = read(&device, &queue, &temporal.history().unwrap());
    let kept = raw
        .iter()
        .zip(&history)
        .filter(|(raw, history)| (raw[0] - history[0]).abs() > 1e-3)
        .count();
    println!("the wall 1% further: {kept} pixels keep a history");
    assert!(kept > 0, "a move of 1% is taken for another surface");

    // A picture of another size: its targets are new, and the history starts again.
    let small = (16, 8);
    let small_depth = world_depth(&device, small);
    let mut encoder = device.create_command_encoder(&Default::default());
    clear_depth(&mut encoder, &small_depth, WALL);
    let frame = temporal_frame(65, small, None);
    let previous = camera(small);
    let inputs = Inputs {
        depth: &small_depth,
        map: &map,
        frame: &frame,
        previous: Some(&previous),
    };
    assert_eq!(temporal.run(&device, &queue, &mut encoder, &inputs), Some(Reset::Size));
    queue.submit([encoder.finish()]);
    assert_eq!((temporal.resolves, temporal.resets), (66, 3));
}
