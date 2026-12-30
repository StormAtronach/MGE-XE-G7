//! The resolve on the GPU, on a made-up picture and a wall at one distance. Needs a GPU: `cargo test -p
//! mgeHost64 -- --ignored smoothing --test-threads=1`.

use super::*;

const SIZE: (u32, u32) = (16, 16);
const WALL: f32 = 100.0;

struct Bench {
    device: wgpu::Device,
    queue: nirender_wgpu::queue::Queue,
    commands: nirender_wgpu::FrameCommands,
    smoothing: Smoothing,
    history: History,
    frame: u64,
    camera: Camera,
    settings: Settings,
}

/// What a frame of the test shows: the colour of each pixel, the distances, and the optional inputs.
struct Shown<'a> {
    colour: &'a dyn Fn(u32, u32) -> [f32; 4],
    distance: f32,
    moving: Option<&'a dyn Fn(u32, u32) -> f32>,
    /// The distance before the first person.
    still: Option<f32>,
    land: Option<f32>,
}

impl Default for Shown<'_> {
    fn default() -> Self {
        Shown {
            colour: &|_, _| [0.5, 0.5, 0.5, 0.25],
            distance: WALL,
            moving: None,
            still: None,
            land: None,
        }
    }
}

impl Bench {
    fn new() -> Bench {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))
            .map(nirender_wgpu::queue::Queue::pair)
            .expect("a device");
        Bench {
            smoothing: Smoothing::new(&device),
            device,
            queue,
            commands: Default::default(),
            history: History::default(),
            frame: 0,
            camera: camera(EYE, SIZE),
            settings: SETTINGS,
        }
    }

    fn texture(&self, format: wgpu::TextureFormat) -> wgpu::Texture {
        self.device.counted_texture(&wgpu::TextureDescriptor {
            label: Some("test"),
            size: wgpu::Extent3d {
                width: SIZE.0,
                height: SIZE.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    fn picture(&self, colour: &dyn Fn(u32, u32) -> [f32; 4]) -> wgpu::TextureView {
        let texture = self.texture(wgpu::TextureFormat::Rgba16Float);
        let texels: Vec<[half::f16; 4]> = (0..SIZE.0 * SIZE.1)
            .map(|i| colour(i % SIZE.0, i / SIZE.0).map(half::f16::from_f32))
            .collect();
        self.queue.write_texture(
            texture.as_image_copy(),
            bytemuck::cast_slice(&texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE.0 * 8),
                rows_per_image: None,
            },
            texture.size(),
        );
        texture.counted_view(&Default::default())
    }

    /// A depth of the wall at `distance`, or an empty one for 0.
    fn depth(&self, encoder: &mut wgpu::CommandEncoder, distance: f32) -> wgpu::TextureView {
        let terms = nirender_wgpu::depth::terms(&self.camera.projection.map(|v| v as f32));
        let value = if distance > 0.0 {
            terms[0] + terms[1] / distance
        } else {
            nirender_wgpu::depth::clear(1.0)
        };
        let view = self
            .texture(wgpu::TextureFormat::Depth32Float)
            .counted_view(&Default::default());
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test depth"),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(value),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        view
    }

    /// One frame: the resolve, and what it wrote.
    fn run(&mut self, shown: &Shown) -> Vec<[f32; 4]> {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let picture = self.picture(shown.colour);
        let depth = self.depth(&mut encoder, shown.distance);
        let land = shown.land.map(|distance| self.depth(&mut encoder, distance));
        let still = shown.still.map(|distance| self.depth(&mut encoder, distance));
        let moving = shown.moving.map(|w| self.picture(&|x, y| [0.0, 0.0, 0.0, w(x, y)]));
        let scene = SceneView {
            device: &self.device,
            queue: &self.queue,
            commands: &self.commands,
            target_format: wgpu::TextureFormat::Bgra8Unorm,
            depth_format: wgpu::TextureFormat::Depth32Float,
            target_size: SIZE,
            frame: self.frame,
            view_key: nirender_wgpu::ViewKey::MAIN,
            samples: 1,
            tone_at_end: false,
            view: self.camera.view.map(|v| v as f32),
            projection: self.camera.projection.map(|v| v as f32),
            eye: self.camera.eye,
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
            picture: Some(&picture),
            depth: Some(&depth),
            before_depth: land.as_ref(),
            normals: None,
            moving: moving.as_ref(),
            still_depth: still.as_ref(),
            lights: None,
        };
        let ready = self.smoothing.ready(SIZE);
        let frame = Frame::new(&mut self.history, ready, self.frame, self.camera, self.settings);
        let terms = nirender_wgpu::depth::terms(&scene.projection);
        let smoothed = self
            .smoothing
            .run(&scene, &mut encoder, &frame, Some(terms))
            .expect("a smoothed picture");
        self.queue.submit([encoder.finish()]);
        self.history.resolved(self.frame, self.camera);
        self.frame += 1;
        self.read(&smoothed)
    }

    fn read(&self, view: &wgpu::TextureView) -> Vec<[f32; 4]> {
        let texture = view.texture();
        let buffer = self.device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("test read"),
            size: (256 * SIZE.1) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("the map"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("the poll");
        let bytes = buffer.slice(..).get_mapped_range().expect("mapped").to_vec();
        (0..SIZE.1 as usize)
            .flat_map(|y| {
                let row = &bytes[y * 256..][..SIZE.0 as usize * 8];
                row.chunks(8)
                    .map(|p| core::array::from_fn(|c| half::f16::from_le_bytes([p[c * 2], p[c * 2 + 1]]).to_f32()))
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

/// A picture whose pixels change in each frame between dark and bright, as a fine texture does that the
/// reads of the frames meet at other places: `phase` turns it.
fn flicker(phase: u64) -> impl Fn(u32, u32) -> [f32; 4] {
    move |x, y| {
        let v = if (x as u64 + y as u64 + phase) % 2 == 0 { 0.3 } else { 0.7 };
        [v, v, v, 0.25]
    }
}

/// The largest change of the red of a pixel between two pictures.
fn change(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max)
}

/// Frames of [`flicker`] with `shown` else as given; the last two pictures.
fn two_after<'a>(bench: &mut Bench, frames: u64, shown: &dyn Fn() -> Shown<'a>) -> [Vec<[f32; 4]>; 2] {
    let mut last = [Vec::new(), Vec::new()];
    for phase in 0..frames {
        let picture = flicker(phase);
        let smoothed = bench.run(&Shown {
            colour: &picture,
            ..shown()
        });
        last = [std::mem::take(&mut last[1]), smoothed];
    }
    last
}

/// A still picture that flickers by 0.4 in each frame gets steady near its mean, on the wall, on the
/// distant land and in the sky, and the alpha (the glow) stays this frame's. A first frame is the picture.
#[test]
#[ignore = "needs a GPU"]
fn a_still_picture_gets_steady_near_its_mean() {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let mut bench = Bench::new();
    for (name, distance, land) in [("wall", WALL, None), ("land", 0.0, Some(WALL)), ("sky", 0.0, None)] {
        bench.history = History::default();
        let colour = flicker(0);
        let shown = Shown {
            colour: &colour,
            distance,
            land,
            ..Default::default()
        };
        let first = bench.run(&shown);
        assert!((first[0][0] - 0.3).abs() < 1e-3 && (first[1][0] - 0.7).abs() < 1e-3, "{name}");
        let [a, b] = two_after(&mut bench, 40, &|| Shown {
            distance,
            land,
            ..Default::default()
        });
        assert!(change(&a, &b) < 0.05, "{name}: {}", change(&a, &b));
        assert!(
            b.iter().all(|p| (p[0] - 0.5).abs() < 0.05 && (p[3] - 0.25).abs() < 1e-3),
            "{name}"
        );
    }
}

/// The pixels of a thing that moves, and those beside it, are this frame's; the others get steady. The
/// same for the first person, which the depth before it does not have.
#[test]
#[ignore = "needs a GPU"]
fn a_moving_thing_keeps_the_picture_of_the_frame() {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let mut bench = Bench::new();
    let left: &dyn Fn(u32, u32) -> f32 = &|x, _| if x < 8 { WALL } else { 0.0 };
    let last = two_after(&mut bench, 40, &|| Shown {
        moving: Some(left),
        ..Default::default()
    });
    let at = |x: usize| (last[1][5 * 16 + x][0] - last[0][5 * 16 + x][0]).abs();
    for x in 0..9 {
        assert!((at(x) - 0.4).abs() < 1e-3, "pixel {x} changes by {}", at(x));
    }
    for x in 9..16 {
        assert!(at(x) < 0.05, "pixel {x} changes by {}", at(x));
    }
    // A mover at another distance is behind the wall: it names no pixel of the picture.
    let behind: &dyn Fn(u32, u32) -> f32 = &|_, _| 2.0 * WALL;
    let [a, b] = two_after(&mut bench, 40, &|| Shown {
        moving: Some(behind),
        still: Some(WALL),
        ..Default::default()
    });
    assert!(change(&a, &b) < 0.05);
    let [a, b] = two_after(&mut bench, 4, &|| Shown {
        still: Some(2.0 * WALL),
        ..Default::default()
    });
    assert!((change(&a, &b) - 0.4).abs() < 1e-3, "the first person");
}

/// A new surface at a pixel, a colour out of the spread of the frame, and a value that is not a number
/// leave nothing of the frames before.
#[test]
#[ignore = "needs a GPU"]
fn another_surface_another_colour_and_a_nan_leave_no_trail() {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let mut bench = Bench::new();
    two_after(&mut bench, 20, &Shown::default);
    let picture = flicker(0);
    let nearer = Shown {
        colour: &picture,
        distance: 0.8 * WALL,
        ..Default::default()
    };
    let smoothed = bench.run(&nearer);
    assert!((smoothed[0][0] - 0.3).abs() < 1e-3, "another surface: {:?}", smoothed[0]);

    two_after(&mut bench, 20, &Shown::default);
    let red = Shown {
        colour: &|_, _| [0.9, 0.1, 0.1, 0.0],
        ..Default::default()
    };
    let smoothed = bench.run(&red);
    assert!(
        smoothed
            .iter()
            .all(|p| (p[0] - 0.9).abs() < 5e-3 && (p[1] - 0.1).abs() < 5e-3),
        "another colour: {:?}",
        smoothed[0]
    );

    let broken = Shown {
        colour: &|x, _| if x == 4 { [f32::NAN; 4] } else { [0.5; 4] },
        ..Default::default()
    };
    bench.run(&broken);
    for _ in 0..3 {
        bench.run(&Shown::default());
    }
    let after = bench.run(&Shown::default());
    assert!(after.iter().all(|p| p[..3].iter().all(|v| v.is_finite())), "a NaN stays");
}

/// The camera steps to the side by one pixel in each frame over a wall with a slow gradient: the smoothed
/// picture stays on the picture of the frame, so the history comes from the right place.
#[test]
#[ignore = "needs a GPU"]
fn a_moving_camera_reads_the_history_at_its_place() {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let mut bench = Bench::new();
    // One pixel at the wall, in world units: the picture is 2 * WALL across.
    let pixel = 2.0 * WALL as f64 / SIZE.0 as f64;
    let start = bench.camera.eye[1];
    // A wide limit, so that a history from a wrong place is seen and not hidden by the box.
    bench.settings.limit = 100.0;
    for step in 0..12 {
        // The view's x is minus the world's y: the camera goes to its right, the wall to its left.
        bench.camera = camera([EYE[0], start - step as f64 * pixel, EYE[2]], SIZE);
        let gradient = move |x: u32, _: u32| {
            let v = 0.02 * (x + step) as f32 + if (x + step) % 4 == 0 { 0.2 } else { 0.0 };
            [v, v, v, 0.0]
        };
        let smoothed = bench.run(&Shown {
            colour: &gradient,
            ..Default::default()
        });
        for x in 2..13 {
            let (got, wanted) = (smoothed[5 * 16 + x][0], gradient(x as u32, 5)[0]);
            assert!((got - wanted).abs() < 5e-3, "step {step}, pixel {x}: {got}, not {wanted}");
        }
    }
}
