//! The smoothing of the picture over time (an experiment, the tunable `smooth.on`, off at the start).
//!
//! The multisampling of the frame smooths the edges of the shapes. It does nothing for what is inside
//! a shape: a fine texture, or a leaf that an alpha test cuts. This module smooths those over the
//! frames, in two parts:
//!
//! - **The draws of the frame** read their textures a part of a pixel to the side, at another place in
//!   each of [`TURNS`] frames, and at a sharper level ([`Frame::values`]). The shapes stay where they
//!   are. A place that moves on the screen takes less of both, and from [`MOVED_MOST`] pixels on
//!   nothing: then the draws are the plain ones.
//! - **The resolve** ([`Smoothing::run`], in `post` before the chain) finds the point of each pixel in
//!   the picture of the frame before, keeps that colour within the spread of the 3 x 3 pixels around it
//!   in this frame, and mixes in this frame's colour. A still pixel takes the mean of many frames, a
//!   moving one of 1.5 frames. A pixel of another surface starts again.
//!
//! Only the camera has motion data. The renderer names the pixels of the things that move
//! (`SceneView::moving`, `SceneView::still_depth`): they take this frame's colour alone. Water, flames
//! and grass in the wind have no such mark: for them the limit to the colours around is all.
//!
//! The history does not depend on the sun's shadow and its history: they share the rules of the reset
//! alone ([`History`]).

use nirender_wgpu::gpu::KeptGroup;
use nirender_wgpu::objects::{Create, CreateView};
use nirender_wgpu::{SceneView, wgpu};

use super::frame_slots;
use super::shadow_temporal::{Camera, History, Reset, history_sampler, relative_to_previous, view_to_previous};

/// The places of the texture reads before they come again.
const TURNS: u64 = 8;
/// The motion on the screen, in pixels, from which a pixel is a moving one. The name in the shaders is
/// `SMOOTH_MOVED_MOST`, in the part `texture_shift` of `XE Common.wgsl`.
#[cfg(test)]
const MOVED_MOST: f32 = 0.5;
/// The format of the smoothed picture: the values above 1 and the glow in the alpha stay.
const PICTURE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The format of the facts of the history: r the number of frames in the colour (0 for a thing that
/// moved), g the distance along the view axis (0 for the sky).
const FACTS: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// The tunables of the smoothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The most frames in the colour of a still pixel.
    pub frames: f32,
    /// What a still texture read adds to the level of detail (less than 0 is sharper).
    pub bias: f32,
    /// How far the colour of the history may go from the mean of the pixels around, in standard
    /// deviations.
    pub limit: f32,
    /// Shows the number of frames in each pixel as grey in the place of the picture.
    pub show: bool,
}

/// What a frame with the smoothing knows from `frame` for its draws and for its resolve.
pub struct Frame {
    pub frame: u64,
    pub camera: Camera,
    /// Why the history does not serve this frame; [`None`] when it does.
    pub reset: Option<Reset>,
    /// The camera of the history.
    previous: Option<Camera>,
    pub settings: Settings,
}

/// The fraction of [`TURNS`] places in the base `base`, from 0 to 1 (the Halton sequence).
fn halton(mut index: u64, base: u64) -> f32 {
    let (mut part, mut sum) = (1.0f32, 0.0f32);
    while index > 0 {
        part /= base as f32;
        sum += part * (index % base) as f32;
        index /= base;
    }
    sum
}

/// The move of the texture reads of a frame, in pixels of the screen, from -0.5 to 0.5.
fn shift_of(frame: u64) -> [f32; 2] {
    let turn = frame % TURNS + 1;
    [halton(turn, 2) - 0.5, halton(turn, 3) - 0.5]
}

/// Three rows that give the pixel of the history's picture for a point through `to_previous` (a matrix
/// with the layout of Direct3D to the clip place on the screen): the dot products of the point with the
/// rows are x and y, both times w, and w.
fn pixel_rows(to_previous: &[f64; 16], size: (u32, u32)) -> [[f32; 4]; 3] {
    let column = |c: usize| -> [f64; 4] { core::array::from_fn(|r| to_previous[r * 4 + c]) };
    let (x, y, w) = (column(0), column(1), column(3));
    let (width, height) = (size.0 as f64, size.1 as f64);
    [
        core::array::from_fn(|i| (0.5 * width * (w[i] + x[i])) as f32),
        core::array::from_fn(|i| (0.5 * height * (w[i] - y[i])) as f32),
        w.map(|v| v as f32),
    ]
}

impl Frame {
    /// The frame `frame` of `camera`, with the history of `history` when it serves (`ready`: its
    /// textures are there).
    pub fn new(history: &mut History, ready: bool, frame: u64, camera: Camera, settings: Settings) -> Frame {
        let reset = history.reset_of(frame, &camera).or((!ready).then_some(Reset::First));
        Frame {
            frame,
            camera,
            reset,
            previous: history.previous().filter(|_| reset.is_none()).copied(),
            settings,
        }
    }

    /// The move of the texture reads and their level: xy, z. All 0 in a frame without a history: no
    /// earlier frame smooths them.
    fn shift(&self) -> [f32; 3] {
        if self.reset.is_some() {
            return [0.0; 3];
        }
        let [x, y] = shift_of(self.frame);
        [x, y, self.settings.bias]
    }

    /// Writes the values of the draws of the game into the rows of the frame (`extension_texture_shift`
    /// of the world shader). Without this call the rows stay 0, and the draws are the plain ones.
    pub fn write_rows(&self, values: &mut [[f32; 4]; 32]) {
        let Some(previous) = self.previous.as_ref() else { return };
        let rows = pixel_rows(&view_to_previous(&self.camera, previous), self.camera.size);
        values[frame_slots::SMOOTH_PLACE..][..3].copy_from_slice(&rows);
        values[frame_slots::PARTICLE_TIME][1..].copy_from_slice(&self.shift());
        let (width, height) = self.camera.size;
        values[frame_slots::WATER_LIGHT][1..3].copy_from_slice(&[width as f32, height as f32]);
    }

    /// The same values for the distant land, the statics and the grass, whose points are less the eye
    /// (`View::smooth`).
    pub fn view_rows(&self) -> [[f32; 4]; 4] {
        let Some(previous) = self.previous.as_ref() else {
            return [[0.0; 4]; 4];
        };
        let [x, y, w] = pixel_rows(&relative_to_previous(&self.camera, previous), self.camera.size);
        let [shift_x, shift_y, bias] = self.shift();
        [x, y, w, [shift_x, shift_y, bias, 0.0]]
    }
}

/// The uniform of the resolve.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    to_previous: [f32; 16],
    projection: [f32; 4],
    projection_more: [f32; 4],
    picture: [f32; 4],
    before: [f32; 4],
    settings: [f32; 4],
}

const SHADER: &str = "
struct Values {
    // From the view space of this frame to the clip place on the screen of the history's frame.
    to_previous: mat4x4f,
    // The places 0, 5, 8 and 9 of the game's projection (the layout of Direct3D).
    projection: vec4f,
    // Its places 12, 13, 11 and 15.
    projection_more: vec4f,
    // xy the depth terms of the projection, zw the size of the picture in pixels.
    picture: vec4f,
    // xy the depth terms of the distant land's projection, z 1 with a depth of it, w 1 with the
    // pictures of the things that move.
    before: vec4f,
    // x the most frames in a still pixel, y the limit in standard deviations, z 1 when the history
    // starts again, w 1 with the depth before the first person.
    settings: vec4f,
}
@group(0) @binding(0) var<uniform> r: Values;
@group(0) @binding(1) var now: texture_2d<f32>;
@group(0) @binding(2) var world_depth: texture_depth_2d;
@group(0) @binding(3) var land_depth: texture_depth_2d;
@group(0) @binding(4) var still_depth: texture_depth_2d;
@group(0) @binding(5) var moving: texture_2d<f32>;
@group(0) @binding(6) var history: texture_2d<f32>;
@group(0) @binding(7) var history_facts: texture_2d<f32>;
@group(0) @binding(8) var history_sampler: sampler;

// How much the distance of a point may differ from that of the history, as a part of it.
const SAME_SURFACE: f32 = 0.03;
// The frames in the colour of a pixel that moves on the screen.
const FRAMES_MOVING: f32 = 1.5;

@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0);
}

fn in_picture(pixel: vec2i) -> vec2i {
    return clamp(pixel, vec2i(0), vec2i(r.picture.zw) - 1);
}

// The distance of a pixel along the view axis: of the game's world, else of the distant land; 0 for
// the sky.
fn distance_at(pixel: vec2i) -> f32 {
    let near = textureLoad(world_depth, pixel, 0);
    if !depth_empty(near) {
        return view_distance(near, r.picture.xy);
    }
    let far = textureLoad(land_depth, pixel, 0);
    if r.before.z < 0.5 || depth_empty(far) {
        return 0.0;
    }
    return view_distance(far, r.before.xy);
}

// The pixel shows a thing that moves: the first person, an actor, or a draw that the renderer names.
fn moves_at(pixel: vec2i, distance: f32) -> bool {
    if r.settings.w > 0.5 && textureLoad(still_depth, pixel, 0) != textureLoad(world_depth, pixel, 0) {
        return true;
    }
    let mover = textureLoad(moving, in_picture(pixel) * i32(r.before.w), 0).w;
    return r.before.w > 0.5 && mover > 0.0 && abs(mover - distance) <= 0.02 * distance;
}

// The luma and the two chroma values of a colour, and back. A box around these three is tighter than one
// around red, green and blue.
fn to_luma(c: vec3f) -> vec3f {
    return vec3f(dot(c, vec3f(0.25, 0.5, 0.25)), dot(c, vec3f(0.5, 0.0, -0.5)), dot(c, vec3f(-0.25, 0.5, -0.25)));
}
fn from_luma(c: vec3f) -> vec3f {
    return vec3f(c.x + c.y - c.z, c.x + c.z, c.x - c.y - c.z);
}

// The colour of this frame. The limits keep a value that is not a number out of the history.
fn colour_at(pixel: vec2i) -> vec3f {
    return min(max(textureLoad(now, pixel, 0).rgb, vec3f(0.0)), vec3f(60000.0));
}

// The history between its pixels by the filter of Catmull and Rom: a linear read would make the picture
// softer in each frame of a motion.
fn history_at(place: vec2f) -> vec3f {
    let q = place - 0.5;
    let first = vec2i(floor(q));
    let f = q - floor(q);
    let x = catmull(f.x);
    let y = catmull(f.y);
    var sum = vec3f(0.0);
    for (var j = 0; j < 4; j++) {
        for (var i = 0; i < 4; i++) {
            sum += x[i] * y[j] * textureLoad(history, in_picture(first + vec2i(i - 1, j - 1)), 0).rgb;
        }
    }
    return max(sum, vec3f(0.0));
}
fn catmull(f: f32) -> vec4f {
    return vec4f(
        f * (-0.5 + f * (1.0 - 0.5 * f)),
        1.0 + f * f * (-2.5 + 1.5 * f),
        f * (0.5 + f * (2.0 - 1.5 * f)),
        f * f * (-0.5 + 0.5 * f),
    );
}

struct Out {
    @location(0) colour: vec4f,
    @location(1) facts: vec4f,
}

fn made(colour: vec3f, alpha: f32, frames: f32, distance: f32) -> Out {
    return Out(vec4f(colour, alpha), vec4f(frames, distance, 0.0, 1.0));
}

@fragment fn fs(@builtin(position) at: vec4f) -> Out {
    let pixel = vec2i(at.xy);
    let own = colour_at(pixel);
    let alpha = textureLoad(now, pixel, 0).a;
    let distance = distance_at(pixel);
    // The mean and the spread of the 3 x 3 pixels, the nearest of them, and whether one moves.
    var mean = vec3f(0.0);
    var squares = vec3f(0.0);
    var nearest = distance;
    var step = vec2i(0);
    var moves = false;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = in_picture(pixel + vec2i(x, y));
            let c = to_luma(colour_at(q));
            mean += c / 9.0;
            squares += c * c / 9.0;
            let d = distance_at(q);
            moves = moves || moves_at(q, d);
            if d > 0.0 && (nearest == 0.0 || d < nearest) {
                nearest = d;
                step = q - pixel;
            }
        }
    }
    if moves {
        return made(own, alpha, 0.0, distance);
    }
    if r.settings.z > 0.5 {
        return made(own, alpha, 1.0, distance);
    }
    // A pixel at the edge of a nearer thing goes with that thing.
    if distance > 0.0 && nearest > (1.0 - SAME_SURFACE) * distance {
        step = vec2i(0);
        nearest = distance;
    }
    // The point of the view space (as `view_point` of shadow_temporal.rs); the sky is a direction.
    let screen = (vec2f(pixel + step) + 0.5) / r.picture.zw;
    let ndc = vec2f(2.0 * screen.x - 1.0, 1.0 - 2.0 * screen.y) - vec2f(1.0, -1.0) / r.picture.zw;
    let solid = select(0.0, 1.0, nearest > 0.0);
    let z = select(1.0, nearest, nearest > 0.0);
    let w = z * r.projection_more.z + solid * r.projection_more.w;
    let point = vec4f(
        (ndc.x * w - z * r.projection.z - solid * r.projection_more.x) / r.projection.x,
        (ndc.y * w - z * r.projection.w - solid * r.projection_more.y) / r.projection.y,
        z,
        solid,
    );
    let clip = r.to_previous * point;
    if clip.w <= 0.0 {
        return made(own, alpha, 1.0, distance);
    }
    let was = vec2f(0.5 + 0.5 * clip.x / clip.w, 0.5 - 0.5 * clip.y / clip.w) * r.picture.zw;
    let motion = was - (vec2f(pixel + step) + 0.5);
    let place = at.xy + motion;
    if any(place < vec2f(0.0)) || any(place > r.picture.zw) {
        return made(own, alpha, 1.0, distance);
    }
    // The surface was there: one of the 3 x 3 pixels of the history has its distance.
    let expected = select(0.0, clip.w, nearest > 0.0);
    var seen = false;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let facts = textureLoad(history_facts, in_picture(vec2i(floor(place)) + vec2i(x, y)), 0).rg;
            seen = seen || (facts.x > 0.0 && abs(facts.y - expected) <= SAME_SURFACE * expected);
        }
    }
    let frames_before = textureSampleLevel(history_facts, history_sampler, place / r.picture.zw, 0.0).r;
    if !seen || frames_before <= 0.0 {
        return made(own, alpha, 1.0, distance);
    }
    let still = 1.0 - smoothstep(0.0, SMOOTH_MOVED_MOST, length(motion));
    let frames = min(frames_before + 1.0, mix(FRAMES_MOVING, r.settings.x, still));
    // The history goes toward the mean until it is in the box of the spread.
    let spread = max(r.settings.y * sqrt(max(squares - mean * mean, vec3f(0.0))), vec3f(1e-5));
    let ray = to_luma(history_at(place)) - mean;
    let past = abs(ray) / spread;
    let kept = mean + ray / max(1.0, max(past.x, max(past.y, past.z)));
    let colour = max(from_luma(mix(kept, to_luma(own), 1.0 / frames)), vec3f(0.0));
    return made(colour, alpha, frames, distance);
}
";

/// The view of `smooth.show`: the number of frames in each pixel as grey, a thing that moves red.
const SHOW_SHADER: &str = "
@group(0) @binding(7) var facts: texture_2d<f32>;
@group(0) @binding(0) var<uniform> most: vec4f;
@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0);
}
@fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let frames = textureLoad(facts, vec2i(at.xy), 0).r;
    return vec4f(select(vec3f(frames / max(most.x, 1.0)), vec3f(0.6, 0.0, 0.0), frames <= 0.0), 1.0);
}
";

/// The text of the resolve.
fn source() -> String {
    format!(
        "{}{}{SHADER}",
        nirender_wgpu::depth::wgsl(),
        super::core_files::COMMON.part("texture_shift")
    )
}

/// A picture and its facts, as the resolve writes them and the next one reads them.
struct Kept {
    picture: wgpu::TextureView,
    facts: wgpu::TextureView,
}

struct Targets {
    size: (u32, u32),
    kept: [Kept; 2],
    /// The one that the last resolve wrote.
    current: usize,
    /// The target of the view of `smooth.show`, made at its first use.
    shown: Option<wgpu::TextureView>,
}

/// The GPU objects of the smoothing.
pub struct Smoothing {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    /// A texture of one texel for a frame without a picture of the things that move, and a depth of one
    /// texel for a frame without the distant land or without the depth before the first person.
    no_moving: wgpu::TextureView,
    groups: [KeptGroup; 2],
    targets: Option<Targets>,
    show: Option<(wgpu::BindGroupLayout, wgpu::RenderPipeline, wgpu::Buffer)>,
    copy: Option<(wgpu::BindGroupLayout, wgpu::RenderPipeline)>,
    /// The groups of the view of `smooth.show` and of the copy, for each of the two pictures.
    show_groups: [KeptGroup; 2],
    copy_groups: [KeptGroup; 2],
    pub resolves: u64,
    pub resets: u64,
}

fn entry(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    }
}

const UNIFORM: wgpu::BindingType = wgpu::BindingType::Buffer {
    ty: wgpu::BufferBindingType::Uniform,
    has_dynamic_offset: false,
    min_binding_size: None,
};

fn texture_binding(sample_type: wgpu::TextureSampleType) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    }
}

fn target(device: &wgpu::Device, size: (u32, u32), format: wgpu::TextureFormat, label: &str) -> wgpu::TextureView {
    device
        .counted_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .counted_view(&Default::default())
}

fn attachment(view: &wgpu::TextureView) -> Option<wgpu::RenderPassColorAttachment<'_>> {
    Some(wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            store: wgpu::StoreOp::Store,
        },
    })
}

impl Smoothing {
    pub fn new(device: &wgpu::Device) -> Smoothing {
        let _long = nirender_wgpu::LongStep::begin();
        let colour = texture_binding(wgpu::TextureSampleType::Float { filterable: true });
        let depth = texture_binding(wgpu::TextureSampleType::Depth);
        let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("smoothing"),
            entries: &[
                entry(0, UNIFORM),
                entry(1, colour),
                entry(2, depth),
                entry(3, depth),
                entry(4, depth),
                entry(5, colour),
                entry(6, colour),
                entry(7, colour),
                entry(8, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("smoothing"),
            source: wgpu::ShaderSource::Wgsl(source().into()),
        });
        let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("smoothing"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("smoothing"),
            layout: Some(&pipeline_layout),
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
                targets: &[Some(PICTURE.into()), Some(FACTS.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Smoothing {
            layout,
            pipeline,
            uniform: uniform_buffer(device, "smoothing", size_of::<Uniform>()),
            sampler: history_sampler(device),
            no_moving: target(device, (1, 1), PICTURE, "smoothing, nothing moves"),
            groups: Default::default(),
            targets: None,
            show: None,
            copy: None,
            show_groups: Default::default(),
            copy_groups: Default::default(),
            resolves: 0,
            resets: 0,
        }
    }

    /// The textures of the last resolve fit a picture of `size`.
    pub fn ready(&self, size: (u32, u32)) -> bool {
        self.targets.as_ref().is_some_and(|targets| targets.size == size)
    }

    /// The resolve of a frame into `encoder`: the smoothed picture. `land_terms` are the depth terms of
    /// the projection of `SceneView::before_depth`. [`None`] without the picture or the depth.
    pub fn run(
        &mut self,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        land_terms: Option<[f32; 2]>,
    ) -> Option<wgpu::TextureView> {
        let (picture, depth) = scene.picture.zip(scene.depth)?;
        let (device, size) = (scene.device, frame.camera.size);
        let made = !self.ready(size);
        if made {
            let kept = |_| Kept {
                picture: target(device, size, PICTURE, "smoothing, picture"),
                facts: target(device, size, FACTS, "smoothing, facts"),
            };
            self.targets = Some(Targets {
                size,
                kept: [0, 1].map(kept),
                current: 0,
                shown: None,
            });
            self.groups = Default::default();
        }
        let previous = frame.previous.as_ref().filter(|_| !made);
        let land = scene.before_depth.zip(land_terms);
        let p = frame.camera.projection.map(|v| v as f32);
        let terms = nirender_wgpu::depth::terms(&p);
        let flag = |on: bool| on as u32 as f32;
        let uniform = Uniform {
            to_previous: previous.map_or([0.0; 16], |previous| {
                view_to_previous(&frame.camera, previous).map(|v| v as f32)
            }),
            projection: [p[0], p[5], p[8], p[9]],
            projection_more: [p[12], p[13], p[11], p[15]],
            picture: [terms[0], terms[1], size.0 as f32, size.1 as f32],
            before: {
                let [scale, more] = land.map_or([0.0; 2], |(_, terms)| terms);
                [scale, more, flag(land.is_some()), flag(scene.moving.is_some())]
            },
            settings: [
                frame.settings.frames,
                frame.settings.limit,
                flag(previous.is_none()),
                flag(scene.still_depth.is_some()),
            ],
        };
        scene.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        let targets = self.targets.as_mut().expect("the lines above make it");
        let (read, write) = (targets.current, 1 - targets.current);
        // A depth that the frame does not have reads the world's: its flag says that it does not count.
        let views = [
            picture,
            depth,
            land.map_or(depth, |(view, _)| view),
            scene.still_depth.unwrap_or(depth),
            scene.moving.unwrap_or(&self.no_moving),
            &targets.kept[read].picture,
            &targets.kept[read].facts,
        ];
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: self.uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::Sampler(&self.sampler),
            },
        ];
        entries.extend(views.into_iter().enumerate().map(|(i, view)| wgpu::BindGroupEntry {
            binding: i as u32 + 1,
            resource: wgpu::BindingResource::TextureView(view),
        }));
        let group = self.groups[read].get(
            device,
            &wgpu::BindGroupDescriptor {
                label: Some("smoothing"),
                layout: &self.layout,
                entries: &entries,
            },
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("smoothing"),
                color_attachments: &[
                    attachment(&targets.kept[write].picture),
                    attachment(&targets.kept[write].facts),
                ],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        targets.current = write;
        self.resolves += 1;
        self.resets += previous.is_none() as u64;
        if frame.settings.show {
            return Some(self.show(scene, encoder, frame.settings.frames));
        }
        Some(targets.kept[write].picture.clone())
    }

    /// The view of `smooth.show`, in the place of the picture. The history stays the picture's.
    fn show(&mut self, scene: &SceneView, encoder: &mut wgpu::CommandEncoder, most: f32) -> wgpu::TextureView {
        let device = scene.device;
        let (layout, pipeline, buffer) = self.show.get_or_insert_with(|| {
            let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("smoothing, show"),
                entries: &[
                    entry(0, UNIFORM),
                    entry(7, texture_binding(wgpu::TextureSampleType::Float { filterable: true })),
                ],
            });
            let pipeline = super::post::full_screen_pipeline(device, "smoothing, show", SHOW_SHADER, &layout, PICTURE);
            (layout, pipeline, uniform_buffer(device, "smoothing, show", 16))
        });
        scene
            .queue
            .write_buffer(buffer, 0, bytemuck::cast_slice(&[most, 0.0, 0.0, 0.0]));
        let targets = self.targets.as_mut().expect("the resolve makes it");
        let size = targets.size;
        let shown = targets
            .shown
            .get_or_insert_with(|| target(device, size, PICTURE, "smoothing, show"))
            .clone();
        let group = self.show_groups[targets.current].get(
            device,
            &wgpu::BindGroupDescriptor {
                label: Some("smoothing, show"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(&targets.kept[targets.current].facts),
                    },
                ],
            },
        );
        full_screen(encoder, &shown, pipeline, &group);
        shown
    }

    /// Draws the smoothed picture into the target of the frame, for a frame in which no chain and no tone
    /// step does it, with the store of the game's colours (`post::stored_blit_source`).
    pub fn copy(
        &mut self,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        smoothed: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let device = scene.device;
        let (layout, pipeline) = self.copy.get_or_insert_with(|| {
            let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("smoothing, copy"),
                entries: &[
                    entry(0, texture_binding(wgpu::TextureSampleType::Float { filterable: true })),
                    entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                ],
            });
            let source = super::post::stored_blit_source();
            let pipeline =
                super::post::full_screen_pipeline(device, "smoothing, copy", &source, &layout, scene.target_format);
            (layout, pipeline)
        });
        let current = self.targets.as_ref().map_or(0, |targets| targets.current);
        let group = self.copy_groups[current].get(
            device,
            &wgpu::BindGroupDescriptor {
                label: Some("smoothing, copy"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(smoothed),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            },
        );
        full_screen(encoder, target, pipeline, &group);
    }
}

fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn full_screen(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
) {
    let mut pass = super::post::full_screen_pass(encoder, target, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests;
