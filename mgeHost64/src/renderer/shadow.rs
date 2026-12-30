//! The sun's shadow map of MGE XE: a depth texture with one layer for each of the four
//! cascades ([`MAP_FORMAT`], res by res), with the depth from the sun of the distant terrain,
//! the distant statics and the game's objects and characters. The receivers compare their depth
//! with it through a comparison sampler and filter the result (percentage-closer filtering,
//! `XE Mod Shadow.wgsl`; W874 and W876, the owner's decision of 2026-12-16). The cascades are
//! W437's (`moreFPS/docs/Numidium Project/designs/w437-stable-cascades-2026-11-24.md`): each
//! covers the bounding sphere of its slice of the camera's view, snapped to whole texels of the
//! sun's view ([`Snap`]), so the shadow's edges stay in place when the camera moves. The
//! casters are those of `renderShadowMap` of the Direct3D 9 path (`XE Shadowmap.fx`; the port
//! specification `moreFPS/docs/plans/mge-xe-shadow-port-spec.md`). This module has the
//! resources, the matrices, the pass of each cascade and its copy into the map, and a debug
//! view; the casters are drawn by the terrain and the statics modules into the passes that this
//! module starts.
//!
//! The depth direction and the compare, for the casters and the receivers: the depth is 0 at
//! the sun side of a cascade's range and 1 at its far end ([`cascade_matrix`]). The casters
//! keep the least depth ([`caster_depth`]: `LessEqual`, the map cleared to 1). A receiver is lit
//! where its depth is less than or equal to the map's: its comparison sampler has the compare
//! `LessEqual` (`nirender_wgpu::shadow_compare_sampler`).

use nirender_wgpu::objects::{Create, CreateView};
use std::rc::Rc;

use nirender_wgpu::matrix::{inverse64, multiply64};
use nirender_wgpu::{SceneView, wgpu};

use super::debug_view::DebugView;
use super::frame_slots;

/// The constants of `XE Mod Shadow Data.fx`: the built-in values of a core mod's
/// `XE Mod Shadow Data.wgsl` (`core_mods::ShadowValues`). `ESM_C` and `ESM_BIAS` are those of
/// the exponential map of the Direct3D 9 path: the depth map does not use them.
pub const ESM_C: f32 = 60.0;
pub const ESM_BIAS: f32 = 2e-3 * ESM_C;
pub const SHADE: f32 = 0.4;
pub const SHADE_COLOR: [f32; 3] = [1.0, 0.97, 0.81];

/// The light of the sun for `shadowSunEstimate`: the luminance of its colour, times 0.25 plus
/// 0.75 of its visibility, times the day of the hour (1 less the night). The ground, the
/// statics and the grass get the same value, so their shadows fade together through dusk
/// and dawn, and there is none when the night is whole.
pub fn sun_light(color: [f32; 3], sun_vis: f32, day: f32) -> f32 {
    let luminance = color[0] * 0.36 + color[1] * 0.53 + color[2] * 0.11;
    luminance * (0.25 + 0.75 * sun_vis) * day
}

/// The direction of the shadow camera: the sun light of the game, normalized, at every hour. The
/// receivers take their light from the same vector (`shadowSunEstimate`), so the map shows where
/// that light is blocked. None without a sun light: then the frame makes no shadow map.
pub fn light_vector(sun_direction: Option<[f32; 3]>) -> Option<[f32; 3]> {
    let [x, y, z] = sun_direction?;
    let length = (x * x + y * y + z * z).sqrt();
    (length > 1e-6).then(|| [x / length, y / length, z / length])
}

/// The depth range of a shadow view in units.
const ZRANGE: f32 = 8192.0;

/// The format of the shadow map and of the casters' depth: 16 bits (the owner's choice,
/// 2026-12-16). A step is the cascade's depth range / 65535: about 0.15 to 0.6 world units.
pub const MAP_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth16Unorm;

/// The binding of the shadow map in a receiver's group: a depth array of the cascades, which
/// the receiver reads with a comparison sampler.
pub const MAP_BINDING: wgpu::BindingType = wgpu::BindingType::Texture {
    sample_type: wgpu::TextureSampleType::Depth,
    view_dimension: wgpu::TextureViewDimension::D2Array,
    multisampled: false,
};

/// The depth bias of the casters (OpenMW's polygon offset: factor 1.1, units 4). The constant
/// is in steps of the map (1 / 65536 of the range for a unorm format). The slope part is 1.1
/// times the depth slope of the triangle. The clamp limits the bias of a triangle that the sun
/// grazes to 1 / 200 of the range, so its shadow keeps its contact with the ground. A clamp of
/// 1 / 2000 let the surfaces that the sun grazes shadow themselves: with the unclipped depth it
/// is less than one texel of cascade 0 (the owner saw it on a rock, W874). wgpu takes a bias
/// only on a pipeline of triangles: every caster pipeline draws triangle lists.
pub const CASTER_BIAS: wgpu::DepthBiasState = wgpu::DepthBiasState {
    constant: 4,
    slope_scale: 1.1,
    clamp: 0.005,
};

/// The depth state of each caster pipeline: [`MAP_FORMAT`], the least depth kept (the
/// direction of the module's doc), and [`CASTER_BIAS`].
pub fn caster_depth() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: MAP_FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil: Default::default(),
        bias: CASTER_BIAS,
    }
}

const DEBUG_SHADER: &str = "
@group(0) @binding(0) var map: texture_depth_2d_array;

struct Out {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

// The lower left part of the picture: the four cascades at a quarter of the width and an
// eighth of the height (the place of the atlas of the two layers before the cascades, so the
// squares show squeezed).
@vertex fn vs(@builtin(vertex_index) index: u32) -> Out {
    var out: Out;
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    out.position = vec4f(-1.0 + corner.x * 0.5, -1.0 + corner.y * 0.25, 0.0, 1.0);
    out.uv = vec2f(corner.x, 1.0 - corner.y);
    return out;
}

// The depth of the map: cascade i in the square (i mod 2, i div 2), as the atlas had them.
@fragment fn fs(in: Out) -> @location(0) vec4f {
    let size = textureDimensions(map);
    let square = min(vec2u(in.uv * 2.0), vec2u(1u));
    let cascade = square.x + 2u * square.y;
    let texel = min(vec2u((in.uv * 2.0 - vec2f(square)) * vec2f(size)), size - 1u);
    let d = textureLoad(map, texel, cascade, 0);
    return mge_xe_store(vec4f(d, d, d, 1.0));
}
";

/// The full text of [`DEBUG_SHADER`], with the store of "mge" (W766).
fn debug_source() -> String {
    format!("{DEBUG_SHADER}{}", nirender_wgpu::store_wgsl())
}

/// The pipeline of the debug view: a strip with no vertex buffer, the group of `layout`, and
/// no blend. `samples`: the sample count of the pass the pipeline draws into.
fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    source: &str,
    format: wgpu::TextureFormat,
    depth: Option<wgpu::DepthStencilState>,
    samples: u32,
) -> wgpu::RenderPipeline {
    let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: depth,
        multisample: wgpu::MultisampleState {
            count: samples,
            ..Default::default()
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The parts of the debug view `shadow-map`, which draws the map small over the frame. Only
/// [`Shadow::set_debug`] makes them, while the view is on.
struct DebugAtlas {
    pipeline: wgpu::RenderPipeline,
    /// The sample count of [`DebugAtlas::pipeline`]: that of the frame when it was made.
    samples: u32,
    group: wgpu::BindGroup,
}

/// The filter of the receivers (the tunables `shadow.bias`, `shadow.normal_offset` and
/// `shadow.kernel`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filter {
    /// The receiver bias toward the sun, in world units.
    pub bias: f32,
    /// The normal offset, in texels of the cascade (`shadow_cascade_amount` of the shader).
    pub normal_offset: f32,
    /// The kernel: 1 one compare, 3 the tent of 3 x 3 texels, 5 the tent of 5 x 5 texels.
    pub kernel: f32,
    /// The receiver plane of the draws of the game: 1 on, 0 off (the part `cascades` of the
    /// shader).
    pub receiver_plane: f32,
}

impl Default for Filter {
    fn default() -> Filter {
        Filter {
            bias: 1.0,
            normal_offset: 2.0,
            kernel: 5.0,
            receiver_plane: 1.0,
        }
    }
}

pub struct Shadow {
    pub resolution: u32,
    /// The shadow map: one layer for each cascade, res by res, as an array for the receivers.
    pub map_view: Rc<wgpu::TextureView>,
    map: wgpu::Texture,
    /// The depth of the casters of the cascade being drawn, which goes into its layer of the
    /// map after them ([`Shadow::store`]). The casters have a texture of their own: the table
    /// casts bind the group of the game's frame, and that group holds the map.
    cast: wgpu::Texture,
    cast_view: wgpu::TextureView,
    /// The layout of the group of [`Shadow::debug`].
    debug_layout: wgpu::BindGroupLayout,
    /// The filter of the receivers.
    filter: Filter,
    /// The casters' depth is unclipped ([`unclipped_depth`]).
    pub unclipped: bool,
    /// The debug view `shadow-map`: its parts while it is on.
    debug: Option<DebugAtlas>,
    /// The cascades of this frame.
    pub cascades: Cascades,
    /// Their world matrices in f32, with the layout of Direct3D: the casters and the cull.
    pub viewproj: [[f32; 16]; CASCADES],
    /// The reach of the receivers that the cascades end at ([`receiver_reach`]), for the log
    /// line of a change; 0 before the first frame.
    reach: f32,
    /// Which layers the frames draw, and which of them this frame draws.
    pub turns: Turns,
    pub due: [bool; CASCADES],
    /// The light of this frame, for the layers that it draws.
    light: [f32; 3],
}

/// The values of the cascades for a receiver that has its points less the eye (the grass, the
/// surfaces of the water volumes): the uniform `shadow_receiver` of the part `receiver` of
/// `XE Mod Shadow.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Receiver {
    /// From a position less the eye to each cascade, with the layout of Direct3D.
    pub matrices: [[f32; 16]; CASCADES],
    /// The far ends of the slices along the view axis.
    pub ends: [f32; CASCADES],
    /// The depth ranges of the cascades / [`DEPTH_UNIT`].
    pub ranges: [f32; CASCADES],
    /// The view axis of the camera; w is the band of the cascades (`shadow_band`).
    pub axis: [f32; 4],
    /// The values of the filter ([`Shadow::filter_values`]).
    pub filter: [f32; 4],
    /// The size of a texel of each cascade in world units.
    pub texels: [f32; CASCADES],
}

/// The buffer of a [`Receiver`] in the group of its shader.
pub struct ReceiverBuffer(wgpu::Buffer);

impl ReceiverBuffer {
    /// The binding of the buffer in the layout of a receiver's group.
    pub const BINDING: wgpu::BindingType = wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: wgpu::BufferSize::new(size_of::<Receiver>() as u64),
    };

    pub fn new(device: &wgpu::Device) -> ReceiverBuffer {
        ReceiverBuffer(device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("shadow receiver"),
            size: size_of::<Receiver>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }))
    }

    pub fn write(&self, queue: &nirender_wgpu::queue::Queue, receiver: &Receiver) {
        queue.write_buffer(&self.0, 0, bytemuck::bytes_of(receiver));
    }

    /// The entry `binding` of a group with the buffer.
    pub fn entry(&self, binding: u32) -> wgpu::BindGroupEntry<'_> {
        wgpu::BindGroupEntry {
            binding,
            resource: self.0.as_entire_binding(),
        }
    }
}

/// The number of cascades of the map. Cascade i has the square (i mod 2, i div 2) of the atlas.
pub const CASCADES: usize = 4;
/// The reach of a cascade's depth range toward the sun, past its sphere, when the casters'
/// depth is clipped: the casters that far from the sphere shadow it. With the unclipped depth
/// the range is the sphere's diameter only: a caster nearer to the sun gets the depth 0.
const REACH: f64 = ZRANGE as f64;

/// How far past a cascade's box toward the sun the culls keep a caster ([`toward_light`]), for
/// the shadow length `caster_reach` (the tunable `shadow.caster_reach`). With the unclipped depth
/// the GPU draws such a caster at the depth 0, and a cull by the box alone drops it: an actor
/// behind the camera lost its shadow in the view. With the clipped depth the box has [`REACH`]
/// already, and a caster past it is cut away.
///
/// [`toward_light`]: nirender_wgpu::matrix::toward_light
pub fn cull_reach(unclipped: bool, caster_reach: f32) -> f32 {
    if unclipped { caster_reach.max(0.0) } else { 0.0 }
}

/// The switch that forces the clipped depth of the casters on a device that has the unclipped
/// one: `MGE_XE_SHADOW_CLIPPED=1`, for a test of that path.
const CLIPPED_SWITCH: &str = "MGE_XE_SHADOW_CLIPPED";

/// The casters of the shadow map take the unclipped depth (`PrimitiveState::unclipped_depth`):
/// the device has `DEPTH_CLIP_CONTROL`, and [`CLIPPED_SWITCH`] is not 1. Then a cascade's depth
/// range fits its sphere, and its steps of 16 bits are finer ([`Fit`]).
pub fn unclipped_depth(device: &wgpu::Device) -> bool {
    device.features().contains(wgpu::Features::DEPTH_CLIP_CONTROL)
        && std::env::var(CLIPPED_SWITCH).map_or(true, |value| value.trim() != "1")
}

/// The depth unit of the receivers: the depth range of a layer before the cascades (16384
/// units). The receiver bias and the cascades' depth ranges go to the shaders in this unit.
pub const DEPTH_UNIT: f32 = 2.0 * ZRANGE;
/// The band of the tests: the last part of each slice, where a pixel blends its cascade's
/// shadow with the next one's. A frame takes its band from [`Fit::band`] (the tunable
/// `shadow.blend`), and the shader from `shadow_band()`.
#[cfg(test)]
pub const BAND: f32 = 0.1;

/// The far ends of the cascades' slices along the view axis: cascade 0 ends at
/// F = min(`first_end`, R / 4), and the ends go geometric from F to the reach R of the
/// receivers ([`receiver_reach`]).
pub fn slice_ends(reach: f32, first_end: f32) -> [f32; CASCADES] {
    let first = first_end.min(reach / 4.0) as f64;
    let ratio = reach as f64 / first;
    core::array::from_fn(|i| (first * ratio.powf(i as f64 / 3.0)) as f32)
}

/// How far along the view axis the receivers of the sun shadow go: the game's view range
/// `near_view_range`, where the game's draws end (the grass and the water volumes end there
/// too), and never past the draw distance. Past it only the distant land and the distant
/// statics draw, and they take no shadow. The draw distance when the game gives no range (0
/// or less).
pub fn receiver_reach(draw_distance: f32, near_view_range: f32) -> f32 {
    if near_view_range > 0.0 {
        draw_distance.min(near_view_range)
    } else {
        draw_distance
    }
}

/// The near end of the slice of a cascade: the far end of the cascade before it, and 0 for the
/// first.
fn slice_start(ends: &[f32; CASCADES], cascade: usize) -> f32 {
    if cascade == 0 { 0.0 } else { ends[cascade - 1] }
}

/// The start of the band (the part `band` of the slice) at the end of a slice: there the
/// pixels start to blend in the next cascade.
fn band_start(ends: &[f32; CASCADES], cascade: usize, band: f32) -> f32 {
    let end = ends[cascade];
    end - band * (end - slice_start(ends, cascade))
}

/// The near end of what a cascade covers: the start of the band of the slice before it, where
/// its pixels first take it (addendum 7, verdict 795 4.1), and 0 for the first.
fn fit_start(ends: &[f32; CASCADES], cascade: usize, band: f32) -> f32 {
    if cascade == 0 {
        0.0
    } else {
        band_start(ends, cascade - 1, band)
    }
}

/// The bounding sphere of a slice of the camera's view from `near` to `far` along the view axis,
/// for a view with the tangents `tan_x` and `tan_y` of its half angles: the distance of the
/// centre along the view axis, and the radius. Both depend on the slice and the field of view
/// only, so the turn of the camera does not change them.
pub fn slice_sphere(near: f32, far: f32, tan_x: f32, tan_y: f32) -> (f64, f64) {
    let (near, far) = (near as f64, far as f64);
    let k2 = (tan_x as f64).powi(2) + (tan_y as f64).powi(2);
    // The centre that is equally far from the corners of both ends of the slice; past the far
    // end, the centre of the far end, whose corners then bound the slice.
    let centre = (1.0 + k2) * (near + far) / 2.0;
    if centre >= far {
        return (far, far * k2.sqrt());
    }
    let radius = ((centre - near).powi(2) + near * near * k2).sqrt();
    (centre, radius)
}

fn dot64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize64(a: [f64; 3]) -> [f64; 3] {
    let length = dot64(a, a).sqrt().max(1e-12);
    a.map(|v| v / length)
}

/// The basis of the sun's view: its x and y in the map, and the light vector as its depth axis.
/// It depends on the sun only. Its up is the world's z axis, as the layers have it, and the
/// world's y axis for a sun within 0.99 of the zenith, where z gives no basis.
fn sun_basis(light_vec: [f32; 3]) -> [[f64; 3]; 3] {
    let forward = normalize64(light_vec.map(f64::from));
    let up = if forward[2].abs() > 0.99 {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    // As `D3DXMatrixLookAtRH`: z is toward the sun, so the map's x and y keep the turn of the
    // Direct3D 9 layers.
    let z = forward.map(|v| -v);
    let x = normalize64(cross64(up, z));
    let y = cross64(z, x);
    [x, y, forward]
}

/// The grid of the snap's anchor, in world units: the cascades snap to whole texels from the
/// eye rounded to this grid ([`Snap::anchor`]). When the sun turns by an angle a, the texel grid
/// moves under a world point by its distance from the anchor times a. From the world's origin,
/// about 25000 units from Balmora, that is about 0.9 units in each frame at the timescale 30
/// and 60 frames a second: more than half a texel of cascade 0, so the shadow's edges change
/// their steps in each frame and flicker. The eye is within about 3500 units of its anchor (the
/// half diagonal of the grid's cube), and the points of cascade 0 within about 4500: there it is
/// less than 0.17 units, an eighth of a texel, and the edges move smoothly with the sun. A grid
/// of this size moves the anchor, and so the texel grid by less than a texel, once in 4096 units
/// of the eye's way.
pub const ANCHOR_GRID: f64 = 4096.0;

/// How the cascades snap to the texels of the sun's view (the tunable `shadow.snap`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Snap {
    /// No snap: the centre stays where the sphere has it (as OpenMW).
    None,
    /// To whole texels from the world's origin (before W876).
    Origin,
    /// To whole texels from the eye rounded to [`ANCHOR_GRID`].
    Anchor,
}

impl Snap {
    /// The snap of the tunable's value: 0 none, 1 the world's origin, 2 the anchor.
    pub fn of_tunable(value: f32) -> Snap {
        match value.round() as i32 {
            0 => Snap::None,
            1 => Snap::Origin,
            _ => Snap::Anchor,
        }
    }

    /// The point that an eye at `eye` snaps from: the eye rounded to [`ANCHOR_GRID`], the
    /// world's origin, or none.
    pub fn anchor(self, eye: [f32; 3]) -> Option<[f64; 3]> {
        match self {
            Snap::None => None,
            Snap::Origin => Some([0.0; 3]),
            Snap::Anchor => Some(eye.map(|v| (v as f64 / ANCHOR_GRID).round() * ANCHOR_GRID)),
        }
    }
}

/// The world matrix of a cascade, with the layout of Direct3D: the sun's view of the square of
/// 2 x `radius` around `centre`, with the centre moved to the nearest whole texel of the sun's
/// basis from `anchor` ([`Snap`]), or not moved without one. With an anchor, a fixed world
/// point keeps its place in its texel when the camera moves. The depth goes from 0,
/// `toward_sun` past the sphere toward the sun, to 1 at the far side of the sphere.
pub fn cascade_matrix(
    centre: [f64; 3],
    radius: f64,
    light_vec: [f32; 3],
    resolution: u32,
    anchor: Option<[f64; 3]>,
    toward_sun: f64,
) -> [f64; 16] {
    let [x, y, forward] = sun_basis(light_vec);
    let texel = 2.0 * radius / resolution as f64;
    let snap = |v: f64| (v / texel).round() * texel;
    let (centre_x, centre_y) = match anchor {
        Some(anchor) => {
            let from_anchor: [f64; 3] = core::array::from_fn(|i| centre[i] - anchor[i]);
            (
                dot64(anchor, x) + snap(dot64(from_anchor, x)),
                dot64(anchor, y) + snap(dot64(from_anchor, y)),
            )
        }
        None => (dot64(centre, x), dot64(centre, y)),
    };
    let range = 2.0 * radius + toward_sun;
    let near = dot64(centre, forward) - radius - toward_sun;
    let mut m = [0.0; 16];
    for i in 0..3 {
        m[i * 4] = x[i] / radius;
        m[i * 4 + 1] = y[i] / radius;
        m[i * 4 + 2] = forward[i] / range;
    }
    m[12] = -centre_x / radius;
    m[13] = -centre_y / radius;
    m[14] = -near / range;
    m[15] = 1.0;
    m
}

/// How the cascades fit the sun's view: the snap, the depth range for the unclipped or the
/// clipped depth of the casters ([`unclipped_depth`]), the far end of cascade 0 and the band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub snap: Snap,
    pub unclipped: bool,
    /// The far end of cascade 0 when the reach of the receivers is 4 times it or more (the
    /// tunable `shadow.first_end`, [`slice_ends`]).
    pub first_end: f32,
    /// The last part of each slice, where a pixel blends its cascade's shadow with the next
    /// one's, and where the last cascade fades out (the tunable `shadow.blend`).
    pub band: f32,
    /// How much larger than its slice each cascade after the first is, as a part of its radius:
    /// the room for the camera to move before its layer must be drawn again ([`Turns`]).
    pub margin: f64,
}

impl Fit {
    /// How far the depth range reaches toward the sun past the sphere: 0 with the unclipped
    /// depth, [`REACH`] with the clipped one.
    fn toward_sun(self) -> f64 {
        if self.unclipped { 0.0 } else { REACH }
    }
}

/// The cascades of a frame.
#[derive(Clone, Default)]
pub struct Cascades {
    /// The far ends of the slices along the view axis.
    pub ends: [f32; CASCADES],
    /// The depth range of each cascade in units: the sphere's diameter, and the reach toward
    /// the sun with the clipped depth ([`Fit`]).
    pub ranges: [f32; CASCADES],
    /// The size of a texel of each cascade in world units: the sphere's diameter / the
    /// resolution.
    pub texels: [f32; CASCADES],
    /// The world matrices.
    pub world: [[f64; 16]; CASCADES],
    /// The band of the slices ([`Fit::band`]).
    pub band: f32,
}

impl Cascades {
    /// The cascades of a camera at `eye` with the view axis `eye_vec` and the half-angle
    /// tangents `tan`, to the reach of the receivers, for the sun's `light_vec`, with the fit
    /// `fit`.
    pub fn new(
        eye: [f32; 3],
        eye_vec: [f32; 3],
        tan: [f32; 2],
        reach: f32,
        light_vec: [f32; 3],
        resolution: u32,
        fit: Fit,
    ) -> Self {
        let ends = slice_ends(reach, fit.first_end);
        let mut spheres = Self::spheres(eye, eye_vec, tan, &ends, fit.band);
        for (_, radius) in &mut spheres[1..] {
            *radius *= 1.0 + fit.margin;
        }
        let anchor = fit.snap.anchor(eye);
        let toward_sun = fit.toward_sun();
        Cascades {
            ends,
            ranges: spheres.map(|(_, radius)| (2.0 * radius + toward_sun) as f32),
            texels: spheres.map(|(_, radius)| (2.0 * radius / resolution as f64) as f32),
            world: spheres.map(|(centre, radius)| cascade_matrix(centre, radius, light_vec, resolution, anchor, toward_sun)),
            band: fit.band,
        }
    }

    /// The sphere of each slice to `ends` with the band `band`: the centre in the world, and the
    /// radius.
    fn spheres(
        eye: [f32; 3],
        eye_vec: [f32; 3],
        tan: [f32; 2],
        ends: &[f32; CASCADES],
        band: f32,
    ) -> [([f64; 3], f64); CASCADES] {
        let axis = normalize64(eye_vec.map(f64::from));
        core::array::from_fn(|i| {
            let (along, radius) = slice_sphere(fit_start(ends, i, band), ends[i], tan[0], tan[1]);
            let centre = core::array::from_fn(|c| eye[c] as f64 + along * axis[c]);
            (centre, radius)
        })
    }
}

/// The margin of the far cascades while they take turns ([`Fit::margin`]): in a view of 90
/// degrees, a turn of the camera of about 6 degrees stays inside.
const TURNS_MARGIN: f64 = 0.1;

/// The texels at the edge of a layer that a receiver inside the slice can read past its own
/// place: the widest filter and the normal offset.
const EDGE_TEXELS: f64 = 8.0;

/// The turn of the sun that draws a kept layer again at once, as the cosine of the angle (about
/// 0.1 degrees): a jump of the hour. At the timescale 30 the sun turns 0.125 degrees in a second.
const SUN_JUMP: f64 = 0.999_998_5;

/// Which cascades a frame draws. The first one is drawn in each frame. The others take turns
/// (the tunable `shadow.far_every`), so that a frame draws one of them: cascade 1 each second
/// frame, cascades 2 and 3 each `every` frames. Between its turns, a cascade keeps its layer of
/// the map together with the matrix that the layer was drawn with, so the shadow of a thing that
/// stands still stays in its place. A layer is drawn again at once when the slice of the view
/// leaves it, when the sun jumps, and after [`Turns::forget`].
#[derive(Default)]
pub struct Turns {
    frame: u32,
    /// The light that each layer was drawn with, while its layer is in the map; [`None`]: the
    /// layer must be drawn.
    drawn: [Option<[f32; 3]>; CASCADES],
}

impl Turns {
    /// The cascades that the next frame draws. `kept` has the matrices of the layers, and
    /// `slices` the corners of the slice of each cascade in this frame.
    fn next(
        &mut self,
        every: u32,
        kept: &Cascades,
        slices: &[[[f64; 3]; 8]; CASCADES],
        light_vec: [f32; 3],
        resolution: u32,
    ) -> [bool; CASCADES] {
        self.frame = self.frame.wrapping_add(1);
        // The period of each cascade, and its place in it.
        let turns = [(1, 0), (every.min(2), 0), (every, 1), (every, 1 + every / 2)];
        core::array::from_fn(|i| {
            let (period, place) = turns[i];
            let its_turn = period <= 1 || self.frame % period == place % period;
            let stays = self.drawn[i].is_some_and(|light| {
                let cosine = dot64(light.map(f64::from), light_vec.map(f64::from));
                cosine > SUN_JUMP && holds(&kept.world[i], &slices[i], resolution)
            });
            its_turn || !stays
        })
    }

    /// All layers are drawn in the next frame: another place, or other casters.
    pub fn forget(&mut self) {
        self.drawn = [None; CASCADES];
    }
}

/// The layer of the matrix `world` has all of `corners`, less [`EDGE_TEXELS`] at its sides.
fn holds(world: &[f64; 16], corners: &[[f64; 3]; 8], resolution: u32) -> bool {
    let side = 1.0 - 2.0 * EDGE_TEXELS / resolution as f64;
    corners.iter().all(|p| {
        let [x, y, depth]: [f64; 3] =
            core::array::from_fn(|c| p[0] * world[c] + p[1] * world[4 + c] + p[2] * world[8 + c] + world[12 + c]);
        x.abs() <= side && y.abs() <= side && (0.0..=1.0).contains(&depth)
    })
}

/// The corners in the world of the part of the view from `near` to `far` along its axis: the
/// camera at `eye` with the matrix `view`, and the half-angle tangents `tan`.
fn slice_corners(eye: [f32; 3], view: &[f32; 16], tan: [f32; 2], near: f32, far: f32) -> [[f64; 3]; 8] {
    let axis = |column: usize| [0, 1, 2].map(|row| f64::from(view[row * 4 + column]));
    let (right, up, ahead) = (axis(0), axis(1), axis(2));
    core::array::from_fn(|corner| {
        let distance = f64::from(if corner & 4 == 0 { near } else { far });
        let sign = |bit: usize| if corner & bit == 0 { -distance } else { distance };
        let (x, y) = (sign(1) * f64::from(tan[0]), sign(2) * f64::from(tan[1]));
        core::array::from_fn(|c| f64::from(eye[c]) + x * right[c] + y * up[c] + distance * ahead[c])
    })
}

/// The cascade of a pixel at the distance `z` along the view axis, and the weight of the next
/// cascade in it: 0 before the band at the end of the slice, 1 at the slice's end. In the band
/// of the last cascade the weight is that of no shadow. The cascade is `CASCADES` past the last
/// slice. The receivers' shader does the same (`shadow_cascade_of`); the tests use this one.
#[cfg(test)]
pub fn cascade_of(z: f32, ends: &[f32; CASCADES]) -> (usize, f32) {
    for (cascade, &end) in ends.iter().enumerate() {
        if z < end {
            let band = band_start(ends, cascade, BAND);
            return (cascade, ((z - band) / (end - band)).clamp(0.0, 1.0));
        }
    }
    (CASCADES, 1.0)
}

/// The least reach around the camera in which the plugin sends the moves and the cast state of
/// the objects out of the view (`FrameParameters::shadow_reach` of the helper): the radius of the
/// outer layer before the cascades. The setting `distant_land.shadows.actor_distance` can make it
/// longer and not shorter: a move that does not go leaves a shadow in the wrong place.
pub const MOVE_REACH: f32 = 4000.0;

impl Shadow {
    pub fn new(scene: &SceneView, resolution: u32) -> Shadow {
        let device = scene.device;
        let resolution = resolution.clamp(256, 4096).min(device.limits().max_texture_dimension_2d);
        let target = |label, usage, layers: u32| {
            device.counted_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: resolution,
                    height: resolution,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: MAP_FORMAT,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let map = target(
            "shadow map",
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            CASCADES as u32,
        );
        let cast = target(
            "shadow cast",
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            1,
        );
        let map_view = Rc::new(map.counted_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        }));
        let cast_view = cast.counted_view(&Default::default());
        let debug_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow debug"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: MAP_BINDING,
                count: None,
            }],
        });
        let unclipped = unclipped_depth(device);
        if unclipped {
            println!(
                "shadow: the casters' depth is unclipped (DEPTH_CLIP_CONTROL): the depth range of a cascade is its sphere"
            );
        } else {
            println!(
                "shadow: the casters' depth is clipped (the device lacks DEPTH_CLIP_CONTROL, or {CLIPPED_SWITCH}=1): the depth range of a cascade reaches {REACH} units toward the sun"
            );
        }
        Shadow {
            resolution,
            map_view,
            map,
            cast,
            cast_view,
            debug_layout,
            filter: Filter::default(),
            unclipped,
            debug: None,
            cascades: Cascades::default(),
            viewproj: [[0.0; 16]; CASCADES],
            reach: 0.0,
            turns: Turns::default(),
            due: [true; CASCADES],
            light: [0.0; 3],
        }
    }

    /// The cascades of a frame: the camera at `eye` with the matrix `view`, its
    /// projection (the half angles of its view), the draw distance, the game's view range, the
    /// sun's light, the snap, the far end of cascade 0 and the band ([`Fit`]). The cascades end
    /// at the reach of the receivers ([`receiver_reach`]); a change of the reach gives one log
    /// line. The cascades that the frame does not draw ([`Turns`], with `every`) keep their
    /// matrices.
    pub fn set_frame(
        &mut self,
        eye: [f32; 3],
        view: &[f32; 16],
        projection: &[f32; 16],
        draw_distance: f32,
        near_view_range: f32,
        light_vec: [f32; 3],
        snap: Snap,
        first_end: f32,
        band: f32,
        every: u32,
    ) {
        let reach = receiver_reach(draw_distance, near_view_range);
        if reach != self.reach {
            println!(
                "shadow: the cascades end at {reach} units (the game's view range {near_view_range}, the draw distance {draw_distance})"
            );
            self.reach = reach;
        }
        let tan = [1.0 / projection[0].abs().max(1e-6), 1.0 / projection[5].abs().max(1e-6)];
        let fit = Fit {
            snap,
            unclipped: self.unclipped,
            first_end,
            band,
            margin: if every > 1 { TURNS_MARGIN } else { 0.0 },
        };
        let eye_vec = [view[2], view[6], view[10]];
        let mut cascades = Cascades::new(eye, eye_vec, tan, reach, light_vec, self.resolution, fit);
        let slices =
            core::array::from_fn(|i| slice_corners(eye, view, tan, fit_start(&cascades.ends, i, band), cascades.ends[i]));
        self.due = self.turns.next(every, &self.cascades, &slices, light_vec, self.resolution);
        self.light = light_vec;
        for i in (0..CASCADES).filter(|i| !self.due[*i]) {
            cascades.world[i] = self.cascades.world[i];
            cascades.ranges[i] = self.cascades.ranges[i];
            cascades.texels[i] = self.cascades.texels[i];
        }
        // A layer that this frame draws has its new matrix from here on, and its casters from
        // `store` on: a frame that ends before it draws the layer again.
        for i in (0..CASCADES).filter(|i| self.due[*i]) {
            self.turns.drawn[i] = None;
        }
        self.cascades = cascades;
        self.viewproj = self.cascades.world.map(|world| world.map(|v| v as f32));
    }

    /// The filter of the receivers from this frame on.
    pub fn set_filter(&mut self, filter: Filter) {
        self.filter = filter;
    }

    /// The values of the filter for the shaders (`shadow_receiver_bias`, `shadow_normal_offset`,
    /// `shadow_kernel` and `shadow_texel` of the core-mod library): the receiver bias in the
    /// depth unit, the normal offset in texels, the kernel, and 1 over the resolution.
    pub fn filter_values(&self) -> [f32; 4] {
        [
            self.filter.bias / DEPTH_UNIT,
            self.filter.normal_offset,
            self.filter.kernel,
            1.0 / self.resolution as f32,
        ]
    }

    /// Starts the pass of the casters of a cascade: the depth cleared to 1 (the far end), with
    /// no colour. The caller draws the casters, ends the pass, and then calls `store`.
    pub fn begin(&mut self, encoder: &mut wgpu::CommandEncoder) -> wgpu::RenderPass<'static> {
        nirender_wgpu::gpu::note_other_pass(super::part::SHADOW_MAP);
        encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow map"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.cast_view,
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
            .forget_lifetime()
    }

    /// The depth of a cascade's casters into its layer of the map, after its pass.
    pub fn store(&mut self, encoder: &mut wgpu::CommandEncoder, cascade: usize) {
        self.turns.drawn[cascade] = Some(self.light);
        encoder.copy_texture_to_texture(
            self.cast.as_image_copy(),
            wgpu::TexelCopyTextureInfo {
                texture: &self.map,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: cascade as u32,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: self.resolution,
                height: self.resolution,
                depth_or_array_layers: 1,
            },
        );
    }

    /// The shadow map's debug view as the frame's view has it. The view of the cascades is a
    /// variant of the world shader (`DebugView::frame_id`). The view's parts are made when it
    /// goes on, or when the frame's sample count changes while it is on, and dropped when it
    /// goes off.
    pub fn set_debug(&mut self, scene: &SceneView, view: &DebugView) {
        if !view.shadow_map() {
            self.debug = None;
            return;
        }
        if self.debug.as_ref().is_some_and(|debug| debug.samples == scene.samples) {
            return;
        }
        let _long = nirender_wgpu::LongStep::begin();
        let device = scene.device;
        // The debug view draws into the main pass.
        let depth = wgpu::DepthStencilState {
            format: scene.depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        };
        let source = debug_source();
        let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow debug"),
            layout: &self.debug_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&self.map_view),
            }],
        });
        self.debug = Some(DebugAtlas {
            pipeline: pipeline(
                device,
                &self.debug_layout,
                "shadow debug",
                &source,
                scene.target_format,
                Some(depth),
                scene.samples,
            ),
            samples: scene.samples,
            group,
        });
    }

    /// The map in the lower left of the picture, for a test, while the debug view is on.
    /// `samples`: the sample count of the frame (`SceneView::samples` of the main view), not
    /// of the pass. A frame whose count is not the one the pipeline was made with gets no
    /// map. The check does not see a pass of its own count, such as a rendered picture.
    pub fn draw_debug(&self, pass: &mut wgpu::RenderPass<'static>, samples: u32) {
        let Some(debug) = self.debug.as_ref().filter(|debug| debug.samples == samples) else {
            return;
        };
        pass.set_pipeline(&debug.pipeline);
        pass.set_bind_group(0, &debug.group, &[]);
        pass.draw(0..4, 0..1);
    }

    /// The values of the cascades for a receiver at the camera `eye` with the view axis
    /// `axis`: the matrices from a position less the eye, made in f64.
    pub fn receiver(&self, eye: [f64; 3], axis: [f32; 3]) -> Receiver {
        let matrices = self.cascades.world.map(|world| {
            let mut relative = world;
            for c in 0..4 {
                relative[12 + c] += eye[0] * world[c] + eye[1] * world[4 + c] + eye[2] * world[8 + c];
            }
            relative.map(|v| v as f32)
        });
        Receiver {
            matrices,
            ends: self.cascades.ends,
            ranges: self.cascades.ranges.map(|range| range / DEPTH_UNIT),
            axis: [axis[0], axis[1], axis[2], self.cascades.band],
            filter: self.filter_values(),
            texels: self.cascades.texels,
        }
    }

    /// The values of the frame for the shader functions of the draws of the game, in the rows
    /// of [`frame_slots`]: the matrices from the view space of the game to each cascade (the
    /// rows of Direct3D, [`frame_slots::CASCADE_ROWS`]), the values of the filter
    /// ([`Shadow::filter_values`]), the shade of `shadow_values` (the built-in one or that of a
    /// core mod), the visibility of the sun, 1 when the camera is above the sea, the switch of
    /// the receiver plane and the band of the cascades, the far ends of the slices, the depth
    /// ranges / [`DEPTH_UNIT`] and the sizes of the texels. The other rows are the renderer's.
    pub fn frame_values(
        &self,
        sun_vis: f32,
        view: &[f32; 16],
        above_sea: bool,
        shadow_values: &super::core_mods::ShadowValues,
    ) -> [[f32; 4]; 32] {
        let mut values = [[0.0f32; 4]; 32];
        // The identity when the view has no inverse.
        let from_view =
            inverse64(&view.map(f64::from)).unwrap_or(core::array::from_fn(|i| if i % 5 == 0 { 1.0 } else { 0.0 }));
        for (cascade, world) in self.cascades.world.iter().enumerate() {
            let to_shadow = multiply64(&from_view, world);
            let first = frame_slots::CASCADE_ROWS[cascade];
            for row in 0..4 {
                values[first + row] = core::array::from_fn(|c| to_shadow[row * 4 + c] as f32);
            }
        }
        values[frame_slots::SHADOW_FILTER] = self.filter_values();
        values[frame_slots::SHADOW_SHADE] = shadow_values.shade();
        values[frame_slots::SHADOW_SUN] = [
            sun_vis,
            if above_sea { 1.0 } else { 0.0 },
            self.filter.receiver_plane,
            self.cascades.band,
        ];
        values[frame_slots::SHADOW_ENDS] = self.cascades.ends;
        values[frame_slots::SHADOW_RANGES] = self.cascades.ranges.map(|range| range / DEPTH_UNIT);
        values[frame_slots::SHADOW_TEXELS] = self.cascades.texels;
        values
    }
}

/// The casts of the helper's table into the cascades ([`nirender_wgpu::Replay::cast_table`],
/// W437): those of the session, for the log line at its end, and those since the last
/// `statics report`, for the line of each report.
#[derive(Default)]
pub struct TableCasts {
    session: CastSums,
    since_report: CastSums,
}

impl TableCasts {
    /// One cast of `cascade`. The first cast with no free scene slot writes a line.
    pub fn note(&mut self, cascade: usize, count: &nirender_wgpu::CastCount) {
        if count.no_slot && self.session.no_slot[cascade] == 0 {
            println!("table cast: no free scene slot for cascade {cascade}; its cast is not drawn");
        }
        self.session.add(cascade, count);
        self.since_report.add(cascade, count);
    }

    /// The line of the session, for its end.
    pub fn line(&self) -> String {
        self.session.line()
    }

    /// The line of the casts since the last report; the next report starts from here.
    pub fn report_line(&mut self) -> String {
        std::mem::take(&mut self.since_report).line()
    }
}

/// For each cascade, the casts and the sums of their counts.
#[derive(Default)]
struct CastSums {
    casts: [u64; CASCADES],
    casters: [u64; CASCADES],
    casters_most: [u32; CASCADES],
    calls: [u64; CASCADES],
    triangles: [u64; CASCADES],
    skinned: [u64; CASCADES],
    skinned_triangles: [u64; CASCADES],
    loose: [u64; CASCADES],
    /// The slots left out because the engine does not draw their shapes (W437 8.1), and their
    /// triangles.
    withheld: [u64; CASCADES],
    withheld_triangles: [u64; CASCADES],
    /// The casts that drew nothing because no scene slot was free.
    no_slot: [u64; CASCADES],
    /// The sets of the group of the texture arrays (W866 4.B): at most one for each cast.
    array_binds: [u64; CASCADES],
}

impl CastSums {
    fn add(&mut self, cascade: usize, count: &nirender_wgpu::CastCount) {
        if count.no_slot {
            self.no_slot[cascade] += 1;
            return;
        }
        self.casts[cascade] += 1;
        self.casters[cascade] += u64::from(count.casters);
        self.casters_most[cascade] = self.casters_most[cascade].max(count.casters);
        self.calls[cascade] += u64::from(count.calls);
        self.triangles[cascade] += count.triangles;
        self.skinned[cascade] += u64::from(count.skinned);
        self.skinned_triangles[cascade] += count.skinned_triangles;
        self.loose[cascade] += u64::from(count.loose);
        self.withheld[cascade] += u64::from(count.withheld);
        self.withheld_triangles[cascade] += count.withheld_triangles;
        self.array_binds[cascade] += u64::from(count.array_binds);
    }

    /// The line of the log: the means for each cast of each cascade.
    fn line(&self) -> String {
        let cascades: Vec<String> = (0..CASCADES)
            .map(|c| {
                let mean = |sum: u64| {
                    if self.casts[c] == 0 {
                        0.0
                    } else {
                        sum as f64 / self.casts[c] as f64
                    }
                };
                format!(
                    "cascade {c}: {} casts, mean {:.1} casters (most {}), {:.1} calls, {:.1} array binds, \
                     {:.0} triangles, {:.1} skinned with {:.0} triangles, {:.1} loose, {:.1} left out with {:.0} \
                     triangles; {} casts with no scene slot",
                    self.casts[c],
                    mean(self.casters[c]),
                    self.casters_most[c],
                    mean(self.calls[c]),
                    mean(self.array_binds[c]),
                    mean(self.triangles[c]),
                    mean(self.skinned[c]),
                    mean(self.skinned_triangles[c]),
                    mean(self.loose[c]),
                    mean(self.withheld[c]),
                    mean(self.withheld_triangles[c]),
                    self.no_slot[c]
                )
            })
            .collect();
        format!("table casts: {}", cascades.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BAND, CASCADES, CASTER_BIAS, Cascades, DEPTH_UNIT, Filter, Fit, MAP_FORMAT, Snap, cascade_of, light_vector,
        receiver_reach, slice_sphere, sun_light,
    };
    use nirender_wgpu::wgpu::TextureFormat;

    /// The far end of cascade 0 of the tests' numbers (before the tunable `shadow.first_end`).
    const FIRST_END: f32 = 400.0;

    /// The slice ends of the tests: cascade 0 to [`FIRST_END`].
    fn slice_ends(reach: f32) -> [f32; CASCADES] {
        super::slice_ends(reach, FIRST_END)
    }

    impl Fit {
        /// The fit of a test with the clipped depth, [`FIRST_END`] and [`BAND`].
        pub(super) fn clipped(snap: Snap) -> Fit {
            Fit {
                snap,
                unclipped: false,
                first_end: FIRST_END,
                band: BAND,
                margin: 0.0,
            }
        }
    }

    /// The view of a camera with the axis `yaw` degrees from the north, level.
    fn view_of(yaw: f64) -> [f32; 16] {
        let (sin, cos) = yaw.to_radians().sin_cos();
        let (right, up, ahead) = ([cos, -sin, 0.0], [0.0, 0.0, 1.0], [sin, cos, 0.0]);
        let mut view = [0.0; 16];
        for row in 0..3 {
            view[row * 4] = right[row] as f32;
            view[row * 4 + 1] = up[row] as f32;
            view[row * 4 + 2] = ahead[row] as f32;
        }
        view
    }

    /// The layers of the frames of a camera that turns by `turn` degrees in each frame, as
    /// [`super::Shadow::set_frame`] keeps them. Each slice is in its layer in every frame.
    fn layers_drawn(every: u32, turn: f64, frames: usize, light: impl Fn(usize) -> [f32; 3]) -> Vec<[bool; CASCADES]> {
        let (eye, tan, reach) = ([1000.0, -2000.0, 300.0], [1.0, 0.5625], 7168.0);
        let mut turns = super::Turns::default();
        let mut kept = Cascades::default();
        (0..frames)
            .map(|frame| {
                let light = light_vector(Some(light(frame))).unwrap();
                let view = view_of(turn * frame as f64);
                let fit = Fit {
                    unclipped: true,
                    first_end: 1000.0,
                    band: 0.2,
                    margin: if every > 1 { super::TURNS_MARGIN } else { 0.0 },
                    ..Fit::clipped(Snap::Anchor)
                };
                let new = Cascades::new(eye, [view[2], view[6], view[10]], tan, reach, light, 2048, fit);
                let slices = core::array::from_fn(|i| {
                    super::slice_corners(eye, &view, tan, super::fit_start(&new.ends, i, 0.2), new.ends[i])
                });
                let due = turns.next(every, &kept, &slices, light, 2048);
                for i in 0..CASCADES {
                    if due[i] {
                        kept.world[i] = new.world[i];
                        turns.drawn[i] = Some(light);
                    } else {
                        assert!(super::holds(&kept.world[i], &slices[i], 2048), "frame {frame}, cascade {i}");
                    }
                }
                due
            })
            .collect()
    }

    const LOW_SUN: [f32; 3] = [0.9, 0.1, -0.3];

    /// The far cascades take turns: after the first frame, which draws all, a still camera draws
    /// cascade 0 and one more in each frame. With 1 every frame draws all, as before.
    #[test]
    fn the_far_cascades_take_turns() {
        let drawn = layers_drawn(4, 0.0, 41, |_| LOW_SUN);
        assert_eq!(drawn[0], [true; CASCADES]);
        assert!(
            drawn[1..]
                .iter()
                .all(|due| due[0] && due.iter().filter(|due| **due).count() == 2)
        );
        let times: [usize; CASCADES] = core::array::from_fn(|i| drawn[1..].iter().filter(|due| due[i]).count());
        assert_eq!(times, [40, 20, 10, 10]);
        assert!(
            layers_drawn(1, 0.0, 9, |_| LOW_SUN)
                .iter()
                .all(|due| *due == [true; CASCADES])
        );
    }

    /// A camera that turns 1.5 degrees in a frame (90 degrees in a second at 60 frames) stays in
    /// the margin; one that turns 30 degrees leaves its layers, and they are drawn at once.
    #[test]
    fn a_layer_is_drawn_again_when_the_view_leaves_it() {
        let far = |turn| {
            layers_drawn(4, turn, 41, |_| LOW_SUN)[1..]
                .iter()
                .filter(|due| due[3])
                .count()
        };
        assert_eq!(far(1.5), 10);
        assert_eq!(far(30.0), 40);
    }

    /// The sun's own way in a frame leaves the turns alone; a jump of the hour draws all layers.
    #[test]
    fn a_jump_of_the_sun_draws_all_layers() {
        let drawn = layers_drawn(4, 0.0, 20, |frame| {
            let angle = 0.35 + 3.6e-5 * frame as f32 + if frame >= 10 { 0.2 } else { 0.0 };
            [angle.cos(), 0.1, -angle.sin()]
        });
        let all: Vec<usize> = (0..20).filter(|frame| drawn[*frame] == [true; CASCADES]).collect();
        assert_eq!(all, [0, 10]);
    }

    /// W874: the tunables `shadow.first_end` and `shadow.blend` give the far end of cascade 0
    /// and the band. A wider band starts the sphere of cascade 1 nearer. In a narrow view the
    /// start sets the sphere, so it is larger; in the default view the far end's corners bound
    /// the slice and the radius does not change.
    /// An actor 170 units behind the camera with a low sun behind both: its shadow falls ahead of the
    /// camera, in the view, and the box of cascade 0 does not hold the actor. The cull of the
    /// unclipped depth keeps it by the reach; that of the clipped depth, by the box itself.
    #[test]
    fn a_caster_behind_the_camera_is_kept_when_its_shadow_falls_in_the_view() {
        let sun = light_vector(Some([1.0, 0.0, -0.4])).unwrap();
        for unclipped in [true, false] {
            let fit = Fit {
                unclipped,
                ..Fit::clipped(Snap::None)
            };
            let cascades = Cascades::new([0.0; 3], [1.0, 0.0, 0.0], [0.8, 0.45], 7168.0, sun, 2048, fit);
            let planes = nirender_wgpu::matrix::planes64(&cascades.world[0]);
            let kept = |reach: f32, at: [f32; 3]| {
                nirender_wgpu::matrix::toward_light(planes, super::cull_reach(unclipped, reach))
                    .iter()
                    .all(|p| p[0] * at[0] + p[1] * at[1] + p[2] * at[2] + p[3] >= -64.0)
            };
            let behind = [-170.0, 0.0, 0.0];
            assert!(kept(8192.0, behind), "unclipped {unclipped}");
            assert_eq!(kept(0.0, behind), !unclipped, "the box alone, unclipped {unclipped}");
            // Beside the view its shadow goes past it.
            assert!(!kept(8192.0, [-170.0, 2000.0, 0.0]));
        }
    }

    #[test]
    fn the_first_end_and_the_band_come_from_the_fit() {
        let ends = super::slice_ends(7168.0, 1000.0);
        for (end, wanted) in ends.iter().zip([1000.0, 1928.1, 3717.6, 7168.0]) {
            assert!((end - wanted).abs() < 1.0, "{ends:?}");
        }
        let light = light_vector(Some([0.0, 0.6, -0.8])).unwrap();
        let cascades = |fit: Fit| Cascades::new([0.0; 3], [0.0, 1.0, 0.0], [0.1, 0.1], 7168.0, light, 2048, fit);
        let narrow = cascades(Fit::clipped(Snap::Origin));
        let wide = cascades(Fit {
            band: 0.3,
            ..Fit::clipped(Snap::Origin)
        });
        assert_eq!(wide.band, 0.3);
        assert_eq!(wide.ends, narrow.ends);
        assert!(wide.texels[1] > narrow.texels[1], "{:?} {:?}", wide.texels, narrow.texels);
    }

    /// The tent of the receivers' filter (`mod_tent_cdf` of `XE Mod Shadow.wgsl`): the part of
    /// the tent of half width `h` texels and area 1 left of `x`.
    pub(super) fn tent_cdf(x: f64, h: f64) -> f64 {
        let t = x.clamp(-h, h);
        if t <= 0.0 {
            (t + h) * (t + h) / (2.0 * h * h)
        } else {
            1.0 - (h - t) * (h - t) / (2.0 * h * h)
        }
    }

    /// The three bilinear taps of the tent of half width `h` at `u` on one axis
    /// (`mod_tent_taps`): their places and their weights.
    fn tent_taps(u: f64, h: f64) -> ([f64; 3], [f64; 3]) {
        let k = (u - h).floor();
        let mut places = [0.0; 3];
        let mut weights = [0.0; 3];
        for m in 0..3 {
            let first = k + 2.0 * m as f64;
            let a = tent_cdf(first + 1.0 - u, h) - tent_cdf(first - u, h);
            let b = tent_cdf(first + 2.0 - u, h) - tent_cdf(first + 1.0 - u, h);
            places[m] = first + 0.5 + b / (a + b).max(1e-6);
            weights[m] = a + b;
        }
        (places, weights)
    }

    /// The bilinear taps of the filter give the tent of single compares of the texels (A1), for
    /// the tent of 3 x 3 texels (half width 1.5, 2 x 2 taps) and of 5 x 5 texels (half width
    /// 2.5, 3 x 3 taps): on a step edge on one axis and on a corner of two, at places across the
    /// edge in steps of 1/8 texel. The weights sum to 1, and for the half width 1.5 the third tap
    /// has the weight 0. A bilinear tap reads the texels on each side of its place with the
    /// fraction between their middles, as the hardware does.
    #[test]
    fn the_bilinear_taps_give_the_tent_of_single_compares() {
        let lit = |k: i64, edge: i64| if k < edge { 0.0 } else { 1.0 };
        let bilinear = |p: f64, edge: i64| {
            let left = (p - 0.5).floor();
            let f = p - 0.5 - left;
            (1.0 - f) * lit(left as i64, edge) + f * lit(left as i64 + 1, edge)
        };
        let edge = 10;
        for h in [1.5, 2.5] {
            let direct = |u: f64| -> f64 {
                let first = u.floor() as i64 - 4;
                (first..first + 9)
                    .map(|k| (tent_cdf(k as f64 + 1.0 - u, h) - tent_cdf(k as f64 - u, h)) * lit(k, edge))
                    .sum()
            };
            for step in 0..=64 {
                let u = 6.0 + step as f64 / 8.0;
                let (places, weights) = tent_taps(u, h);
                let sum: f64 = weights.iter().sum();
                assert!((sum - 1.0).abs() < 1e-9, "h {h} u {u}: the weights sum to {sum}");
                if h == 1.5 {
                    assert!(weights[2].abs() < 1e-9, "u {u}: the third tap of the 3 x 3 tent {weights:?}");
                }
                let taps: f64 = (0..3).map(|m| weights[m] * bilinear(places[m], edge)).sum();
                let one = direct(u);
                assert!((one - taps).abs() < 1e-9, "h {h} u {u}: the tent {one}, the taps {taps}");
                // A corner: lit only where both axes are lit; the taps of the separable tent.
                let v = 14.0 - step as f64 / 8.0;
                let (places_y, weights_y) = tent_taps(v, h);
                let mut corner = 0.0;
                for j in 0..3 {
                    for i in 0..3 {
                        corner += weights[i] * weights_y[j] * bilinear(places[i], edge) * bilinear(places_y[j], edge);
                    }
                }
                let wanted = direct(u) * direct(v);
                assert!(
                    (corner - wanted).abs() < 1e-9,
                    "h {h} u {u} v {v}: the tent {wanted}, the taps {corner}"
                );
            }
        }
    }

    /// The half-angle tangents of the default view: 75 degrees across, 16:9.
    fn default_tan() -> [f32; 2] {
        let tan_x = (37.5f32).to_radians().tan();
        [tan_x, tan_x * 9.0 / 16.0]
    }

    /// The default draw distance: 7 cells.
    const DRAW_DISTANCE: f32 = 7.0 * crate::renderer::CELL;

    /// A point in the map of a world matrix: x and y from -1 to 1 over the map, and the depth.
    pub(super) fn project64(m: &[f64; 16], p: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|c| p[0] * m[c] + p[1] * m[4 + c] + p[2] * m[8 + c] + m[12 + c])
    }

    fn unit(v: [f64; 3]) -> [f64; 3] {
        let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        v.map(|c| c / length)
    }

    /// The corners of the slice of a view at `eye` along the unit `axis`, from `near` to `far`
    /// along it, for the half-angle tangents `tan`, with the world's z as the view's up (or y
    /// for a view straight up or down).
    fn slice_corners(eye: [f64; 3], axis: [f64; 3], tan: [f32; 2], near: f64, far: f64) -> Vec<[f64; 3]> {
        let up = if axis[2].abs() > 0.99 {
            [0.0, 1.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let right = unit(cross(axis, up));
        let top = cross(right, axis);
        let mut corners = Vec::new();
        for distance in [near, far] {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                corners.push(core::array::from_fn(|c| {
                    eye[c] + distance * (axis[c] + sx * tan[0] as f64 * right[c] + sy * tan[1] as f64 * top[c])
                }));
            }
        }
        corners
    }

    /// The splits of the default: F = 400, the ends 400, 2093, 10957 and 57344 within one
    /// unit, the last at the draw distance, and the three ratios equal. A draw distance of
    /// 1200 gives F = 300.
    #[test]
    fn the_slices_are_geometric_from_the_first_end_to_the_draw_distance() {
        let ends = slice_ends(DRAW_DISTANCE);
        for (end, expected) in ends.iter().zip([400.0, 2093.0, 10957.0, 57344.0]) {
            assert!((end - expected).abs() < 1.0, "{ends:?}");
        }
        assert_eq!(ends[3], DRAW_DISTANCE);
        let ratios = [ends[1] / ends[0], ends[2] / ends[1], ends[3] / ends[2]];
        for ratio in ratios {
            assert!((ratio - ratios[0]).abs() < 1e-4, "{ratios:?}");
        }
        let short = slice_ends(1200.0);
        assert!((short[0] - 300.0).abs() < 1e-3, "{short:?}");
        assert!((short[3] - 1200.0).abs() < 1e-2, "{short:?}");
    }

    /// The sphere of each slice has the radius of the design's table at the default, and holds
    /// all corners of its slice for 8 view directions, with the same radius for each.
    #[test]
    fn the_sphere_of_a_slice_holds_it_in_every_view_direction() {
        let tan = default_tan();
        let ends = slice_ends(DRAW_DISTANCE);
        let eye = [32864.0, -107932.0, 1835.0];
        let directions = [
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [-1.0, -1.0, 0.0],
            [0.3, -1.0, -0.4],
            [0.0, 1.0, 0.9],
            [-0.5, 0.2, -1.0],
            [0.0, 0.0, -1.0],
            [0.7, 0.7, 0.3],
        ];
        for (cascade, expected) in [355.0, 1843.0, 9646.0, 50485.0].into_iter().enumerate() {
            // From the start of the band of the slice before (addendum 7): no change of the radius
            // at 75 degrees.
            let near = if cascade == 0 {
                0.0
            } else {
                let before = if cascade == 1 { 0.0 } else { ends[cascade - 2] };
                ends[cascade - 1] - BAND * (ends[cascade - 1] - before)
            };
            for direction in directions {
                let (centre, radius) =
                    Cascades::spheres(eye.map(|v| v as f32), direction.map(|v| v as f32), tan, &ends, BAND)[cascade];
                assert!((radius - expected).abs() < 1.0, "cascade {cascade}: {radius}");
                assert_eq!(radius, slice_sphere(near, ends[cascade], tan[0], tan[1]).1);
                for corner in slice_corners(eye, unit(direction), tan, near as f64, ends[cascade] as f64) {
                    let distance = (0..3).map(|c| (corner[c] - centre[c]).powi(2)).sum::<f64>().sqrt();
                    assert!(
                        distance <= radius * (1.0 + 1e-6),
                        "cascade {cascade} {direction:?}: {distance} {radius}"
                    );
                }
            }
        }
    }

    /// A fixed world point near Balmora while the sun turns as at the timescale 30 and 120 frames
    /// a second (1.8e-5 radians in each frame), the eye still: with the anchor near the eye its
    /// place in its texel of cascade 0 moves by less than 0.1 texel in each frame, smoothly. The
    /// null: from the world's origin it moves by more than 0.3 texel in some frame (the
    /// flickering steps). A move of a whole texel is no change: the map moves with the point. At
    /// 60 frames a second the null's moves come near a whole texel in the texels of 0.35 units,
    /// and the fold to the nearest whole texel hides them.
    #[test]
    fn a_point_moves_smoothly_in_its_texel_when_the_sun_turns() {
        let eye = [-22000.0f32, -12000.0, 2500.0];
        let point = [-21800.0f64, -11800.0, 2300.0];
        let sun = |step: usize| {
            let angle = 0.8 + 1.8e-5 * step as f64;
            light_vector(Some([(angle.cos() * 0.6) as f32, 0.3, (-angle.sin()) as f32])).unwrap()
        };
        let largest_move = |snap: Snap| {
            let place = |step: usize| {
                let cascades = Cascades::new(
                    eye,
                    [0.0, 1.0, 0.0],
                    default_tan(),
                    DRAW_DISTANCE,
                    sun(step),
                    2048,
                    Fit::clipped(snap),
                );
                let p = project64(&cascades.world[0], point);
                [0, 1].map(|axis| (p[axis] + 1.0) * 0.5 * 2048.0)
            };
            (1..=60)
                .map(|step| {
                    let (a, b) = (place(step - 1), place(step));
                    let in_texel = |d: f64| {
                        let d = d.abs().fract();
                        d.min(1.0 - d)
                    };
                    in_texel(a[0] - b[0]).max(in_texel(a[1] - b[1]))
                })
                .fold(0.0, f64::max)
        };
        let near = largest_move(Snap::Anchor);
        let origin = largest_move(Snap::Origin);
        println!("the largest move in a frame: near the eye {near}, the world's origin {origin}");
        assert!(near < 0.1, "near the eye: {near}");
        assert!(origin > 0.3, "the world's origin: {origin}");
    }

    /// The place of a fixed world point in its texel, in each cascade, while the eye moves in
    /// steps of one unit over 64 units: the snap keeps it.
    #[test]
    fn a_fixed_point_keeps_its_place_in_its_texel_when_the_eye_moves() {
        let light = light_vector(Some([-0.416, 0.546, -0.728])).unwrap();
        let point = [32964.0f64, -107732.0, 1700.0];
        let resolution = 2048.0;
        let place = |x: f64| {
            let texel = (x + 1.0) * 0.5 * resolution;
            texel - texel.floor()
        };
        let eye_at = |step: usize| [32864.0 + step as f32, -107932.0 + 0.5 * step as f32, 1835.0];
        // From the world's origin, and from the anchor near the eye (the eye stays in one cell of
        // its grid over the 64 steps).
        for snap in [Snap::Origin, Snap::Anchor] {
            for cascade in 0..CASCADES {
                let first = Cascades::new(
                    eye_at(0),
                    [0.0, 1.0, 0.0],
                    default_tan(),
                    DRAW_DISTANCE,
                    light,
                    2048,
                    Fit::clipped(snap),
                );
                let start = project64(&first.world[cascade], point);
                for step in 1..=64 {
                    let cascades = Cascades::new(
                        eye_at(step),
                        [0.0, 1.0, 0.0],
                        default_tan(),
                        DRAW_DISTANCE,
                        light,
                        2048,
                        Fit::clipped(snap),
                    );
                    let moved = project64(&cascades.world[cascade], point);
                    for axis in 0..2 {
                        let (a, b) = (place(start[axis]), place(moved[axis]));
                        let difference = (a - b).abs().min(1.0 - (a - b).abs());
                        assert!(
                            difference < 1e-6,
                            "{snap:?} cascade {cascade} step {step} axis {axis}: {a} {b}"
                        );
                    }
                }
            }
        }
    }

    /// The cascade of a distance and the weights of the cascades are continuous over each
    /// band: the weight of each cascade changes by a small amount for a small step, also at the
    /// ends of the slices. The last band fades to no shadow at the draw distance, from 52705.
    #[test]
    fn the_choice_of_a_cascade_and_its_blend_are_continuous() {
        let ends = slice_ends(DRAW_DISTANCE);
        let weights = |z: f32| {
            let (cascade, blend) = cascade_of(z, &ends);
            let mut w = [0.0f32; CASCADES + 1];
            // The last weight is that of no shadow: past the last slice, and the fade of the
            // last cascade.
            if cascade < CASCADES {
                w[cascade] = 1.0 - blend;
                w[cascade + 1] += blend;
            } else {
                w[CASCADES] = 1.0;
            }
            w
        };
        let mut z = 0.0f32;
        let mut before = weights(z);
        while z < DRAW_DISTANCE + 100.0 {
            z += 0.25;
            let now = weights(z);
            for i in 0..=CASCADES {
                assert!((now[i] - before[i]).abs() < 0.01, "z {z}: {before:?} {now:?}");
            }
            before = now;
        }
        assert_eq!(cascade_of(359.0, &ends), (0, 0.0));
        assert_eq!(cascade_of(1923.0, &ends).1, 0.0);
        assert!(cascade_of(2000.0, &ends).1 > 0.0);
        let last_band = ends[3] - 0.1 * (ends[3] - ends[2]);
        assert!((last_band - 52705.0).abs() < 1.0, "{last_band}");
        assert_eq!(cascade_of(52700.0, &ends), (3, 0.0));
        assert_eq!(cascade_of(DRAW_DISTANCE, &ends), (CASCADES, 1.0));
    }

    /// A sun at the zenith, and one just past the limit of the basis, give valid matrices: no
    /// value that is not a number, and a point under the sun goes deeper along the light.
    #[test]
    fn a_sun_at_the_zenith_gives_a_valid_map() {
        for light in [[0.0, 0.0, -1.0], [0.01, 0.0, -1.0], [0.2, 0.1, -0.99]] {
            let light = light_vector(Some(light)).unwrap();
            let cascades = Cascades::new(
                [100.0, 200.0, 300.0],
                [0.0, 1.0, 0.0],
                default_tan(),
                DRAW_DISTANCE,
                light,
                2048,
                Fit::clipped(Snap::Origin),
            );
            for world in cascades.world {
                assert!(world.iter().all(|v| v.is_finite()), "{light:?}");
                let p = [100.0, 1000.0, 0.0];
                let a = project64(&world, p);
                let b = project64(&world, core::array::from_fn(|c| p[c] + 50.0 * light[c] as f64));
                assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9, "{light:?}");
                assert!(b[2] > a[2], "{light:?}");
            }
        }
    }

    /// The half-angle tangents of a 16:9 view with the horizontal field of view `degrees`.
    fn tan_of(degrees: f32) -> [f32; 2] {
        let tan_x = (0.5 * degrees).to_radians().tan();
        [tan_x, tan_x * 9.0 / 16.0]
    }

    /// Every point of a slice is in the map of its cascade, in x, y and depth, for a high
    /// camera, a high sun and a side sun, at fields of view of 75, 40, 25 and 10 degrees. So is
    /// every point of the band at the end of the slice before it, where a pixel mixes in this
    /// cascade (verdict 795, 4.1). And the ground under the camera is in cascade 0 when its
    /// distance along the view axis is in slice 0.
    #[test]
    fn each_slice_is_inside_the_map_of_its_cascade() {
        let ends = slice_ends(DRAW_DISTANCE);
        let poses: [([f32; 3], [f32; 3]); 3] = [
            // A camera 200 units above the ground looking down 40 degrees.
            ([1000.0, 2000.0, 200.0], [0.0, 0.766, -0.643]),
            ([-50000.0, 30000.0, 2500.0], [0.6, 0.8, -0.1]),
            ([32864.0, -107932.0, 1835.0], [0.0, 1.0, 0.0]),
        ];
        let suns = [[0.05, 0.1, -1.0], [-0.95, 0.1, -0.25], [-0.416, 0.546, -0.728]];
        for degrees in [75.0, 40.0, 25.0, 10.0] {
            let tan = tan_of(degrees);
            for (eye, axis) in poses {
                for sun in suns {
                    let light = light_vector(Some(sun)).unwrap();
                    let cascades = Cascades::new(eye, axis, tan, DRAW_DISTANCE, light, 2048, Fit::clipped(Snap::Origin));
                    for cascade in 0..CASCADES {
                        let near = if cascade == 0 { 0.0 } else { ends[cascade - 1] as f64 };
                        let mut corners =
                            slice_corners(eye.map(f64::from), unit(axis.map(f64::from)), tan, near, ends[cascade] as f64);
                        if cascade > 0 {
                            // The band at the end of the slice before: from its start to `near`.
                            let before = if cascade == 1 { 0.0 } else { ends[cascade - 2] as f64 };
                            let band = near - BAND as f64 * (near - before);
                            corners.extend(slice_corners(eye.map(f64::from), unit(axis.map(f64::from)), tan, band, near));
                        }
                        for corner in corners {
                            let p = project64(&cascades.world[cascade], corner);
                            let inside = p[0].abs() <= 1.0 && p[1].abs() <= 1.0 && (0.0..=1.0).contains(&p[2]);
                            assert!(inside, "{degrees} degrees, cascade {cascade}, sun {sun:?}: {p:?}");
                        }
                    }
                    // The ground under the high camera: 200 units down and 200 ahead, in the view
                    // at 75 degrees.
                    if eye[2] == 200.0 && degrees == 75.0 {
                        let ground = [eye[0] as f64, eye[1] as f64 + 200.0, 0.0];
                        let along = (0..3)
                            .map(|c| (ground[c] - eye[c] as f64) * unit(axis.map(f64::from))[c])
                            .sum::<f64>();
                        assert_eq!(cascade_of(along as f32, &ends).0, 0, "{along}");
                        let p = project64(&cascades.world[0], ground);
                        assert!(p[0].abs() <= 1.0 && p[1].abs() <= 1.0 && (0.0..=1.0).contains(&p[2]), "{p:?}");
                    }
                }
            }
        }
    }

    /// The shadow camera follows the sun light of the game, normalized, by day and at night
    /// alike: the light's direction is the only input. A frame without a sun light, or with a
    /// light of no length, makes no map.
    #[test]
    fn the_shadow_camera_follows_the_sun_light() {
        // The light of W48's noon frame (toward the sun 0.416 -0.546 0.728), scaled; and a
        // night light, from below the horizon.
        for direction in [[-0.832, 1.092, -1.456], [0.3, -0.2, 0.5]] {
            let unit = light_vector(Some(direction)).unwrap();
            let length = direction.iter().map(|v| v * v).sum::<f32>().sqrt();
            for axis in 0..3 {
                assert!((unit[axis] - direction[axis] / length).abs() < 1e-6, "{direction:?}");
            }
        }
        assert_eq!(light_vector(None), None);
        assert_eq!(light_vector(Some([0.0, 0.0, 0.0])), None);
    }

    /// The cascades end where the receivers end: at the game's view range 7168 with the draw
    /// distance of 7 cells, the ends 400, 1047, 2739 and 7168; with no range from the game (0),
    /// the ends of the draw distance; with a draw distance below the range, the ends of the
    /// draw distance (W437 stage 1).
    #[test]
    fn the_cascades_end_at_the_reach_of_the_receivers() {
        let light = light_vector(Some([-0.416, 0.546, -0.728])).unwrap();
        let ends = |draw_distance: f32, range: f32| {
            let reach = receiver_reach(draw_distance, range);
            Cascades::new(
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                default_tan(),
                reach,
                light,
                2048,
                Fit::clipped(Snap::Origin),
            )
            .ends
        };
        let stage1 = ends(DRAW_DISTANCE, 7168.0);
        for (end, wanted) in stage1.iter().zip([400.0, 1047.0, 2739.0, 7168.0]) {
            assert!((end - wanted).abs() < 1.0, "{stage1:?}");
        }
        assert_eq!(ends(DRAW_DISTANCE, 0.0), slice_ends(DRAW_DISTANCE));
        assert_eq!(ends(DRAW_DISTANCE, -1.0), slice_ends(DRAW_DISTANCE));
        assert_eq!(ends(5000.0, 7168.0), slice_ends(5000.0));
        assert_eq!(receiver_reach(DRAW_DISTANCE, 7168.0), 7168.0);
    }

    /// The shader of the debug view of the map compiles as the device checks it.
    #[test]
    fn the_shaders_of_the_shadow_map_are_valid() {
        let check = crate::renderer::shader_check::check;
        check("shadow debug", &super::debug_source()).unwrap();
        crate::renderer::shader_check::assert_entry_returns_through_the_store("shadow debug", &super::debug_source(), "fs");
    }

    /// The map is a depth of 16 bits with no stencil (it can be copied into a layer), and the
    /// casters' depth state has it, the least depth kept, and the bias with a clamp (C1).
    #[test]
    fn the_map_is_a_depth_of_16_bits_and_the_casters_have_a_clamped_bias() {
        assert_eq!(MAP_FORMAT, TextureFormat::Depth16Unorm);
        assert!(MAP_FORMAT.has_depth_aspect() && !MAP_FORMAT.has_stencil_aspect());
        let depth = super::caster_depth();
        assert_eq!(depth.format, MAP_FORMAT);
        assert_eq!(depth.depth_compare, Some(nirender_wgpu::wgpu::CompareFunction::LessEqual));
        assert_eq!(depth.bias, CASTER_BIAS);
        assert!(CASTER_BIAS.constant > 0 && CASTER_BIAS.slope_scale > 0.0 && CASTER_BIAS.clamp > 0.0);
    }

    /// The value of the map of 16 bits nearest to `depth`.
    fn unorm16(depth: f64) -> f64 {
        (depth.clamp(0.0, 1.0) * 65535.0).round() / 65535.0
    }

    /// The depth map in world units, in each cascade, with the casters' constant bias and the
    /// receivers' filter of the start: a caster 10 units above a receiver toward the sun shadows
    /// it, and a surface at the caster's own place does not shadow itself (no acne from the
    /// rounding of 16 bits). The compare is that of the shaders: lit where the receiver's depth
    /// is at most the map's. A surface that faces the sun has no slope bias.
    #[test]
    fn a_caster_shadows_a_receiver_10_units_below_it_and_not_itself_in_every_cascade() {
        let light = light_vector(Some([-0.416, 0.546, -0.728])).unwrap();
        let (eye, eye_vec) = ([32864.0, -107932.0, 1835.0], [0.0, 1.0, 0.0]);
        let cascades = Cascades::new(
            eye,
            eye_vec,
            default_tan(),
            DRAW_DISTANCE,
            light,
            2048,
            Fit::clipped(Snap::Anchor),
        );
        let spheres = Cascades::spheres(eye, eye_vec, default_tan(), &cascades.ends, cascades.band);
        let bias = (Filter::default().bias / DEPTH_UNIT) as f64;
        for cascade in 0..CASCADES {
            let world = &cascades.world[cascade];
            let range = (cascades.ranges[cascade] / DEPTH_UNIT) as f64;
            let stored = |p: [f64; 3]| unorm16(project64(world, p)[2]) + CASTER_BIAS.constant as f64 / 65536.0;
            let depth = |p: [f64; 3]| (project64(world, p)[2] - bias / range).min(1.0);
            let (receiver, _) = spheres[cascade];
            let caster: [f64; 3] = core::array::from_fn(|c| receiver[c] - 10.0 * light[c] as f64);
            assert!(
                depth(receiver) > stored(caster),
                "cascade {cascade}: no shadow 10 units below"
            );
            assert!(
                depth(receiver) <= stored(receiver),
                "cascade {cascade}: the surface shadows itself"
            );
        }
    }

    /// With no snap, the centre of a cascade is the centre of its sphere: the point projects to
    /// the middle of the map.
    #[test]
    fn with_no_snap_the_sphere_is_in_the_middle_of_the_map() {
        let light = light_vector(Some([-0.416, 0.546, -0.728])).unwrap();
        let (eye, eye_vec) = ([32864.0, -107932.0, 1835.0], [0.0, 1.0, 0.0]);
        let cascades = Cascades::new(
            eye,
            eye_vec,
            default_tan(),
            DRAW_DISTANCE,
            light,
            2048,
            Fit::clipped(Snap::None),
        );
        let spheres = Cascades::spheres(eye, eye_vec, default_tan(), &cascades.ends, cascades.band);
        for cascade in 0..CASCADES {
            let p = project64(&cascades.world[cascade], spheres[cascade].0);
            assert!(p[0].abs() < 1e-9 && p[1].abs() < 1e-9, "cascade {cascade}: {p:?}");
        }
        assert_eq!(Snap::of_tunable(0.0), Snap::None);
        assert_eq!(Snap::of_tunable(1.0), Snap::Origin);
        assert_eq!(Snap::of_tunable(2.0), Snap::Anchor);
    }

    /// A texel of a cascade in world units is the sphere's diameter over the resolution.
    #[test]
    fn the_texel_of_a_cascade_is_its_diameter_over_the_resolution() {
        let light = light_vector(Some([-0.416, 0.546, -0.728])).unwrap();
        let (eye, eye_vec) = ([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let cascades = Cascades::new(
            eye,
            eye_vec,
            default_tan(),
            DRAW_DISTANCE,
            light,
            2048,
            Fit::clipped(Snap::Anchor),
        );
        let spheres = Cascades::spheres(eye, eye_vec, default_tan(), &cascades.ends, cascades.band);
        for cascade in 0..CASCADES {
            let wanted = 2.0 * spheres[cascade].1 / 2048.0;
            assert!((cascades.texels[cascade] as f64 - wanted).abs() < 1e-3, "cascade {cascade}");
        }
    }

    /// The grass and the ground take the same light of the sun for their shadow: none when
    /// the night is whole, the full strength by day, and the fade of the hour between.
    #[test]
    fn the_shadow_light_fades_with_the_day() {
        let white = [1.0, 1.0, 1.0];
        assert_eq!(sun_light(white, 1.0, 0.0), 0.0);
        assert!((sun_light(white, 1.0, 1.0) - 1.0).abs() < 1e-6);
        assert!((sun_light(white, 1.0, 0.5) - 0.5).abs() < 1e-6);
        assert!((sun_light(white, 0.0, 1.0) - 0.25).abs() < 1e-6);
    }

    /// The fields of [`Receiver`] are at the places of `ShadowReceiver` in the shaders that bind
    /// it, and the two have one size.
    #[test]
    fn the_receiver_has_the_layout_of_the_shader() {
        use super::Receiver;
        use nirender_wgpu::wgpu::naga;
        let hooks = crate::renderer::core_mods::CoreMods::built_in();
        let module = naga::front::wgsl::parse_str(&crate::renderer::water::volume_source(
            &hooks.draw_hooks(),
            &Default::default(),
        ))
        .unwrap();
        let (members, span) = module
            .types
            .iter()
            .find_map(|(_, kind)| match &kind.inner {
                naga::TypeInner::Struct { members, span } if kind.name.as_deref() == Some("ShadowReceiver") => {
                    Some((members, *span))
                }
                _ => None,
            })
            .expect("the struct");
        let places: Vec<(&str, usize)> = members
            .iter()
            .map(|member| (member.name.as_deref().unwrap(), member.offset as usize))
            .collect();
        assert_eq!(
            places,
            [
                ("cascades", std::mem::offset_of!(Receiver, matrices)),
                ("ends", std::mem::offset_of!(Receiver, ends)),
                ("ranges", std::mem::offset_of!(Receiver, ranges)),
                ("axis", std::mem::offset_of!(Receiver, axis)),
                ("filter_values", std::mem::offset_of!(Receiver, filter)),
                ("texels", std::mem::offset_of!(Receiver, texels)),
            ]
        );
        assert_eq!(span as usize, size_of::<Receiver>());
    }
}

#[cfg(test)]
mod table_cast_tests {
    use super::{CASCADES, TableCasts};

    #[test]
    fn the_line_gives_the_means_of_each_cascade() {
        let mut casts = TableCasts::default();
        let count = |casters, triangles| nirender_wgpu::CastCount {
            casters,
            calls: 2,
            triangles,
            skinned: 1,
            skinned_triangles: 100,
            characters: 0,
            objects: 0,
            loose: 0,
            no_slot: false,
            withheld: 1,
            withheld_triangles: 30,
            array_binds: 1,
        };
        casts.note(0, &count(10, 1000));
        casts.note(0, &count(20, 3000));
        casts.note(
            CASCADES - 1,
            &nirender_wgpu::CastCount {
                no_slot: true,
                ..Default::default()
            },
        );
        let line = casts.line();
        assert!(
            line.starts_with(
                "table casts: cascade 0: 2 casts, mean 15.0 casters (most 20), 2.0 calls, 1.0 array binds, \
                 2000 triangles, 1.0 skinned with 100 triangles, 0.0 loose, 1.0 left out with 30 triangles; \
                 0 casts with no scene slot;"
            ),
            "{line}"
        );
        assert!(line.ends_with("cascade 3: 0 casts, mean 0.0 casters (most 0), 0.0 calls, 0.0 array binds, 0 triangles, 0.0 skinned with 0 triangles, 0.0 loose, 0.0 left out with 0 triangles; 1 casts with no scene slot"), "{line}");
    }

    /// A report gives the casts since the last report, and the session's line keeps them all
    /// (verdict 1256 f24 C1).
    #[test]
    fn a_report_gives_the_casts_since_the_last_and_the_session_keeps_all() {
        let mut casts = TableCasts::default();
        let count = |casters| nirender_wgpu::CastCount {
            casters,
            ..Default::default()
        };
        let first_cascade = |line: &str| line.split(';').next().unwrap_or_default().to_string();
        casts.note(0, &count(10));
        casts.note(0, &count(20));
        assert_eq!(
            first_cascade(&casts.report_line()),
            "table casts: cascade 0: 2 casts, mean 15.0 casters (most 20), 0.0 calls, 0.0 array binds, 0 triangles, \
             0.0 skinned with 0 triangles, 0.0 loose, 0.0 left out with 0 triangles"
        );
        casts.note(0, &count(60));
        assert_eq!(
            first_cascade(&casts.report_line()),
            "table casts: cascade 0: 1 casts, mean 60.0 casters (most 60), 0.0 calls, 0.0 array binds, 0 triangles, \
             0.0 skinned with 0 triangles, 0.0 loose, 0.0 left out with 0 triangles"
        );
        assert_eq!(
            first_cascade(&casts.line()),
            "table casts: cascade 0: 3 casts, mean 30.0 casters (most 60), 0.0 calls, 0.0 array binds, 0 triangles, \
             0.0 skinned with 0 triangles, 0.0 loose, 0.0 left out with 0 triangles",
            "the session's line is the sum of the two reports"
        );
        // A report with no cast since the last one.
        assert!(casts.report_line().starts_with("table casts: cascade 0: 0 casts"));
    }
}

/// The depth and the compare on the GPU (the Reviewer's C3, A1 and A2): a caster drawn with the
/// casters' depth state into a map of [`MAP_FORMAT`], read through the receivers' code
/// (`shadow_filter` and `shadow_cascade_amount` of `XE Mod Shadow.wgsl`) and the comparison
/// sampler of the helper.
#[cfg(test)]
mod gpu_tests {
    use super::tests::tent_cdf;
    use super::{Cascades, DEPTH_UNIT, Filter, Fit, MAP_FORMAT, Snap, caster_depth, light_vector};
    use crate::renderer::core_files::SHADOW;
    use nirender_wgpu::objects::{Create, CreateView};
    use nirender_wgpu::wgpu;

    /// The size of the test map.
    const SIZE: u32 = 64;

    /// A test: the caster; the receivers, in the place of the map (x and y -1 to 1, the depth 0
    /// to 1); and the sampler: None for the helper's, or one of the test with that compare (a
    /// null).
    struct Setup {
        caster: Caster,
        points: Vec<[f32; 3]>,
        compare: Option<wgpu::CompareFunction>,
        /// `shadow_kernel()` of the receivers.
        kernel: f32,
    }

    /// The caster of a test.
    enum Caster {
        /// A rectangle of the map from x = -1 to `right` (the place of the map, -1 to 1) at the
        /// clip depth `depth`, drawn with the unclipped depth or not.
        Rectangle { right: f32, depth: f32, unclipped: bool },
        /// A quad of the distant statics over the whole map at the depth 0.5, drawn by their
        /// caster (`statics::shadow_source`, its fragment stage `fs`). Its texture is opaque on
        /// its left half and cut out (alpha 0) on its right half; its instance has the alpha test
        /// on or off.
        Statics { alpha_test: bool },
    }

    /// A caster ready to draw: its pipeline, its groups by their numbers, and its vertices.
    struct CasterDraw {
        pipeline: wgpu::RenderPipeline,
        groups: Vec<wgpu::BindGroup>,
        vertices: Option<wgpu::Buffer>,
    }

    impl CasterDraw {
        fn draw(&self, pass: &mut wgpu::RenderPass) {
            pass.set_pipeline(&self.pipeline);
            for (index, group) in self.groups.iter().enumerate() {
                pass.set_bind_group(index as u32, group, &[]);
            }
            if let Some(vertices) = &self.vertices {
                pass.set_vertex_buffer(0, vertices.slice(..));
            }
            pass.draw(0..6, 0..1);
        }
    }

    /// The pipeline and the resources of `caster`.
    fn caster_draw(device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue, caster: &Caster) -> CasterDraw {
        match *caster {
            Caster::Rectangle { right, depth, unclipped } => {
                let text = caster_source(right, depth);
                let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("test caster"),
                    source: wgpu::ShaderSource::Wgsl(text.as_str().into()),
                });
                let pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("test caster"),
                    layout: None,
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState {
                        unclipped_depth: unclipped,
                        ..Default::default()
                    },
                    depth_stencil: Some(caster_depth()),
                    multisample: Default::default(),
                    fragment: None,
                    multiview_mask: None,
                    cache: None,
                });
                CasterDraw {
                    pipeline,
                    groups: Vec::new(),
                    vertices: None,
                }
            }
            Caster::Statics { alpha_test } => statics_caster(device, queue, alpha_test),
        }
    }

    /// The quad of [`Caster::Statics`]: the shader of the distant statics' caster with the
    /// vertices and the instance of one place in one vertex buffer (32-bit floats in place of
    /// the packed formats: the shader sees the same values). The view's matrix relative to the
    /// eye is the identity and the eye is at 0, so a world position is its clip position.
    fn statics_caster(device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue, alpha_test: bool) -> CasterDraw {
        let text = crate::renderer::statics::shadow_source();
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("test statics caster"),
            source: wgpu::ShaderSource::Wgsl(text.as_str().into()),
        });
        // In of the part statics: position (w the palette entry 0), normal, colour, coordinate,
        // the four columns of the world matrix, and subset (x the palette start, y the alpha
        // test, z no scroll).
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x2,
            4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4
        ];
        let pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("test statics caster"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 34 * 4,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(caster_depth()),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });

        let flag = if alpha_test { 1.0 } else { 0.0 };
        let corners = [
            [-1.0f32, -1.0],
            [1.0, -1.0],
            [-1.0, 1.0],
            [1.0, -1.0],
            [1.0, 1.0],
            [-1.0, 1.0],
        ];
        let mut vertices: Vec<f32> = Vec::new();
        for [x, y] in corners {
            vertices.extend([x, y, 0.5, 0.0]);
            vertices.extend([0.0, 0.0, 1.0, 0.0]);
            vertices.extend([1.0; 4]);
            // The coordinate 0 to 1 across the quad, a little inside 1 so that fract keeps it.
            vertices.extend([(x + 1.0) * 0.4999, (1.0 - y) * 0.4999]);
            vertices.extend([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
            vertices.extend([0.0, flag, 0.0, 0.0]);
        }
        let vertex_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("test statics caster"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        // The view: 416 bytes (struct View of XE Common.wgsl), `relative` at 256 the identity.
        let mut view = [0.0f32; 104];
        for i in 0..4 {
            view[64 + 5 * i] = 1.0;
        }
        let view_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("test statics caster view"),
            contents: bytemuck::cast_slice(&view),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let set_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("test statics caster set"),
            contents: bytemuck::cast_slice(&[0.0f32; 8]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        // The palette entry: the whole texture (bounds.zx 0, bounds.yw 1).
        let palette_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("test statics caster palette"),
            contents: bytemuck::cast_slice(&[0.0f32, 1.0, 0.0, 1.0]),
            usage: wgpu::BufferUsages::STORAGE,
        });
        // 2 x 1 texels: opaque on the left, cut out on the right.
        let texture = device.counted_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("test statics caster texture"),
                size: wgpu::Extent3d {
                    width: 2,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255, 255, 255, 255, 0],
        );
        let texture_view = texture.counted_view(&Default::default());
        let sampler = device.counted_sampler(&wgpu::SamplerDescriptor::default());
        let group = |index: u32, entries: &[wgpu::BindGroupEntry]| {
            device.counted_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("test statics caster"),
                layout: &pipeline.get_bind_group_layout(index),
                entries,
            })
        };
        let groups = vec![
            group(
                0,
                &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: view_buffer.as_entire_binding(),
                }],
            ),
            group(
                1,
                &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: set_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: palette_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            ),
            group(
                2,
                &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                }],
            ),
        ];
        CasterDraw {
            pipeline,
            groups,
            vertices: Some(vertex_buffer),
        }
    }

    /// The caster, with no fragment stage.
    fn caster_source(right: f32, depth: f32) -> String {
        format!(
            "
@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {{
    var corners = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f({right:?}, -1.0), vec2f(-1.0, 1.0), vec2f({right:?}, -1.0), vec2f({right:?}, 1.0), vec2f(-1.0, 1.0));
    return vec4f(corners[index], {depth:?}, 1.0);
}}
"
        )
    }

    /// The library of the shadow hooks for the test: the point is already in the place of the
    /// map, the range is 1, and no normal offset.
    fn receiver_source(points: &[[f32; 3]], bias: f32, kernel: f32) -> String {
        let points: Vec<String> = points.iter().map(|[x, y, z]| format!("vec3f({x:?}, {y:?}, {z:?})")).collect();
        format!(
            "
@group(0) @binding(0) var shadow_map: texture_depth_2d_array;
@group(0) @binding(1) var shadow_sampler: sampler_comparison;
fn shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32 {{
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, cascade, depth);
}}
fn shadow_texel() -> f32 {{ return 1.0 / {SIZE}.0; }}
fn shadow_kernel() -> f32 {{ return {kernel:?}; }}
fn shadow_normal_offset() -> f32 {{ return 0.0; }}
fn shadow_receiver_bias() -> f32 {{ return {bias:?}; }}
fn shadow_texel_size(cascade: u32) -> f32 {{ return 1.0; }}
fn shadow_depth_range(cascade: u32) -> f32 {{ return 1.0; }}
fn shadow_slice_end(cascade: u32) -> f32 {{ return 1.0; }}
fn shadow_band() -> f32 {{ return 0.1; }}
fn shadow_place(cascade: u32, p: vec4f) -> vec3f {{ return p.xyz; }}
fn shadow_history(p: vec4f, own: f32) -> f32 {{ return own; }}
{}{}
@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {{
    return vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0);
}}
@fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {{
    var points = array<vec3f, {}>({});
    let p = points[u32(at.x)];
    return vec4f(shadow_cascade_amount(0u, vec4f(p, 1.0), vec4f(0.0)), 0.0, 0.0, 1.0);
}}
",
            SHADOW.part("shadow_filter"),
            SHADOW.part("cascades"),
            points.len(),
            points.join(", ")
        )
    }

    /// A device with the unclipped depth when the adapter has it.
    fn device() -> (wgpu::Device, nirender_wgpu::queue::Queue) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        let descriptor = wgpu::DeviceDescriptor {
            required_features: adapter.features() & wgpu::Features::DEPTH_CLIP_CONTROL,
            ..Default::default()
        };
        pollster::block_on(adapter.request_device(&descriptor))
            .map(nirender_wgpu::queue::Queue::pair)
            .expect("a device")
    }

    /// The shadow amount of each receiver of `setup`.
    fn amounts(device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue, setup: &Setup) -> Vec<f32> {
        let map = device.counted_texture(&wgpu::TextureDescriptor {
            label: Some("test shadow map"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: MAP_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let caster = caster_draw(device, queue, &setup.caster);

        // The receivers: one pixel for each point.
        let count = setup.points.len() as u32;
        let target = device.counted_texture(&wgpu::TextureDescriptor {
            label: Some("test receivers"),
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
        let source = receiver_source(&setup.points, Filter::default().bias / DEPTH_UNIT, setup.kernel);
        let receiver_module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("test receivers"),
            source: wgpu::ShaderSource::Wgsl(source.as_str().into()),
        });
        let receiver = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("test receivers"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &receiver_module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &receiver_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba32Float.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = match setup.compare {
            None => nirender_wgpu::shadow_compare_sampler(device),
            Some(compare) => device.counted_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare: Some(compare),
                ..Default::default()
            }),
        };
        let map_view = map.counted_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("test receivers"),
            layout: &receiver.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&map_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let readback = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("test receivers"),
            size: wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let attachment_view = map.counted_view(&Default::default());
        let target_view = target.counted_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("test caster"),
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &attachment_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            caster.draw(&mut pass);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("test receivers"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Default::default(),
                })],
                ..Default::default()
            });
            pass.set_pipeline(&receiver);
            pass.set_bind_group(0, &group, &[]);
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
        floats.chunks(4).take(count as usize).map(|pixel| pixel[0]).collect()
    }

    /// The receivers of the direction test, and the amount that each must get. The caster covers
    /// the left half (x < 0) at the depth 0.5.
    const DIRECTION: [([f32; 3], f32); 5] = [
        // Behind the caster, 0.001 of the range from it (65 steps of the map): the contact.
        ([-0.5, 0.0, 0.501], 1.0),
        // Far behind the caster.
        ([-0.5, 0.0, 0.9], 1.0),
        // The caster's own surface: no acne.
        ([-0.5, 0.0, 0.5], 0.0),
        // The lit half, far and near.
        ([0.5, 0.0, 0.9], 0.0),
        ([0.5, 0.0, 0.1], 0.0),
    ];

    /// The places of the edge test, in texels from the caster's edge (texel 32 of 64).
    const EDGE: [f64; 9] = [-1.6, -1.3, -0.7, -0.2, 0.0, 0.3, 0.5, 0.9, 1.4];

    /// The caster shadows the points behind it from 0.001 of the range on (the contact), the
    /// caster's own surface and the lit half get no shadow (C3). At the caster's edge the amount is
    /// the tent of 3 x 3 and of 5 x 5 single compares of the texels (A1), within the steps of the
    /// hardware's bilinear weights. The null: the same with the compare reversed (`GreaterEqual`)
    /// fails, so the test sees the direction. Needs a GPU:
    /// `cargo test -p mgeHost64 -- --ignored the_depth_compare --test-threads=1`.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_depth_compare_shadows_behind_the_caster_and_not_its_surface() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let (device, queue) = device();
        let edge_points = EDGE.map(|d| [(2.0 * (32.0 + d) / SIZE as f64 - 1.0) as f32, 0.0, 0.9]);
        let mut points: Vec<[f32; 3]> = DIRECTION.iter().map(|(p, _)| *p).collect();
        points.extend(edge_points);
        let setup = |compare, kernel| Setup {
            caster: Caster::Rectangle {
                right: 0.0,
                depth: 0.5,
                unclipped: false,
            },
            points: points.clone(),
            compare,
            kernel,
        };

        for kernel in [3.0, 5.0] {
            let half_width = kernel as f64 / 2.0;
            let mut wanted: Vec<f32> = DIRECTION.iter().map(|(_, amount)| *amount).collect();
            // The tent of single compares: the texels left of 32 are behind the caster.
            wanted.extend(EDGE.map(|d| {
                let u = 32.0 + d;
                let shadowed: f64 = (20..32)
                    .map(|k| tent_cdf(k as f64 + 1.0 - u, half_width) - tent_cdf(k as f64 - u, half_width))
                    .sum();
                shadowed as f32
            }));
            let got = amounts(&device, &queue, &setup(None, kernel));
            println!("kernel {kernel}: wanted: {wanted:?}");
            println!("kernel {kernel}: the helper's sampler: {got:?}");
            for (index, (got, wanted)) in got.iter().zip(&wanted).enumerate() {
                let tolerance = if index < DIRECTION.len() { 1e-3 } else { 0.02 };
                assert!(
                    (got - wanted).abs() < tolerance,
                    "kernel {kernel} point {index}: {got}, not {wanted}"
                );
            }
        }

        let reversed = amounts(&device, &queue, &setup(Some(wgpu::CompareFunction::GreaterEqual), 3.0));
        println!("the compare reversed (null): {reversed:?}");
        assert!(reversed[0] < 0.5 && reversed[3] > 0.5, "the null does not fail: {reversed:?}");
    }

    /// A caster 500 units nearer to the sun than the sphere of cascade 0 shadows the sphere's
    /// middle on both paths: with the unclipped depth (its depth below 0 is clamped to 0) and with
    /// the clipped depth (the range reaches 8192 units toward the sun), from the real matrices of
    /// the cascades (A2). The null: on the unclipped path's matrices, a caster drawn with the
    /// clipped depth is cut away and casts nothing. The unclipped path needs an adapter with
    /// `DEPTH_CLIP_CONTROL`; the test names it when it lacks it. Needs a GPU:
    /// `cargo test -p mgeHost64 -- --ignored a_caster_nearer --test-threads=1`.
    #[test]
    #[ignore = "needs a GPU"]
    fn a_caster_nearer_to_the_sun_than_the_near_plane_casts_on_both_paths() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let (device, queue) = device();
        let has_unclipped = device.features().contains(wgpu::Features::DEPTH_CLIP_CONTROL);
        println!("the device has DEPTH_CLIP_CONTROL: {has_unclipped}");
        let light = light_vector(Some([-0.416, 0.546, -0.728])).unwrap();
        let (eye, eye_vec, tan) = ([32864.0, -107932.0, 1835.0], [0.0, 1.0, 0.0], [0.767, 0.431]);
        let place = |unclipped: bool| {
            let fit = Fit {
                unclipped,
                ..Fit::clipped(Snap::Anchor)
            };
            let cascades = Cascades::new(eye, eye_vec, tan, 7168.0, light, 2048, fit);
            let (centre, radius) = Cascades::spheres(eye, eye_vec, tan, &cascades.ends, cascades.band)[0];
            let caster: [f64; 3] = core::array::from_fn(|c| centre[c] - (radius + 500.0) * light[c] as f64);
            let project = |p: [f64; 3]| super::tests::project64(&cascades.world[0], p);
            (project(caster)[2] as f32, project(centre).map(|v| v as f32))
        };
        let run = |caster_depth: f32, receiver: [f32; 3], unclipped: bool| {
            let setup = Setup {
                caster: Caster::Rectangle {
                    right: 1.0,
                    depth: caster_depth,
                    unclipped,
                },
                points: vec![receiver],
                compare: None,
                kernel: 3.0,
            };
            amounts(&device, &queue, &setup)[0]
        };

        let (caster, receiver) = place(false);
        println!("clipped: the caster's depth {caster}, the receiver {receiver:?}");
        assert!(caster > 0.0, "the clipped range does not reach the caster: {caster}");
        let clipped = run(caster, receiver, false);
        assert!((clipped - 1.0).abs() < 1e-3, "clipped: {clipped}");

        if !has_unclipped {
            println!("the unclipped path did not run: the adapter lacks DEPTH_CLIP_CONTROL");
            return;
        }
        let (caster, receiver) = place(true);
        println!("unclipped: the caster's depth {caster}, the receiver {receiver:?}");
        assert!(caster < 0.0, "the caster is not nearer than the near plane: {caster}");
        let unclipped = run(caster, receiver, true);
        assert!((unclipped - 1.0).abs() < 1e-3, "unclipped: {unclipped}");
        let null = run(caster, receiver, false);
        println!("the null (clipped depth): {null}");
        assert!(null < 1e-3, "the null casts: {null}");
    }

    /// The alpha test of the distant statics' caster (the Reviewer's A3, in place of a table cast,
    /// which has no GPU test kit): the quad of [`Caster::Statics`] shadows the receivers behind its
    /// opaque half and not those behind its cut-out half. The null: with the alpha test of its
    /// instance off, the cut-out half casts too. Needs a GPU:
    /// `cargo test -p mgeHost64 -- --ignored the_cut_out_part --test-threads=1`.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_cut_out_part_of_an_alpha_tested_caster_casts_no_shadow() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let (device, queue) = device();
        // Behind the opaque half, and behind the cut-out half.
        let points = vec![[-0.5, 0.0, 0.9], [0.5, 0.0, 0.9]];
        let setup = |alpha_test| Setup {
            caster: Caster::Statics { alpha_test },
            points: points.clone(),
            compare: None,
            kernel: 3.0,
        };
        let tested = amounts(&device, &queue, &setup(true));
        println!("the alpha test on: {tested:?}");
        assert!((tested[0] - 1.0).abs() < 1e-3, "the opaque half: {}", tested[0]);
        assert!(tested[1] < 1e-3, "the cut-out half: {}", tested[1]);
        let untested = amounts(&device, &queue, &setup(false));
        println!("the alpha test off (null): {untested:?}");
        assert!((untested[1] - 1.0).abs() < 1e-3, "the null does not cast: {}", untested[1]);
    }
}
