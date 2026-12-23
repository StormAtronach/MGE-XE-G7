//! The temporal history of the sun's shadow (the owner's choice of 2026-12-21, the handover
//! `engineering_handover_temporally_stabilized_sun_shadows.md` adapted to a forward renderer;
//! the plan `rosy-dazzling-rose`). When the sun turns, a caster's silhouette sweeps over the
//! texels of the map and each texel goes from lit to shadow at once: the filter spreads the step
//! but cannot hide it, and the edges of the shadows pulse. This module keeps the shadow of each
//! pixel over the frames, so an edge glides.
//!
//! The helper lights each draw as it is drawn and has no depth pass before the world, so the
//! order of the handover does not fit. Here:
//!
//! - **Frame N, in `post`:** the shadow of the frame is made again on the world's depth of the
//!   frame (pass A, [`RAW_SHADER`]): for each pixel the point of the view space, its normal from
//!   its neighbours, and the cascades read with a Vogel disk of 8 taps that a gradient noise turns
//!   for each pixel and each frame. Then the resolve (pass B, [`RESOLVE_SHADER`]) takes the
//!   history of frame N - 1 at the place where the pixel's point was then, keeps it within the
//!   least and the most of the 3 x 3 pixels around it in this frame, and mixes in this frame's
//!   shadow by [`Resolved::alpha`]. The result goes to the other of the two history textures.
//! - **Frame N + 1:** the receivers (the draws of the game and the grass) find the place of their
//!   point in the picture of frame N, read the history there, and take it within
//!   `shadow.temporal_clamp` of their own shadow of this frame (`shadow_history` of each home,
//!   the part `cascades` of `XE Mod Shadow.wgsl`). A point with no history there (another
//!   surface was at that place: the distance differs by more than [`DISTANCE_TOLERANCE`]) keeps
//!   its own shadow.
//!
//! For a still surface the history lags one frame, while the sun moves a few hundredths of a
//! texel in a frame. A moving actor's shadow follows its own shadow within the clamp, and the
//! history only smooths the glide. The water volumes blend and are not in the world's depth, so
//! they keep their own shadow.
//!
//! A history texture holds two numbers for each pixel: r the shadow, 0 lit to 1, and g the
//! distance of the pixel's point along the view axis (0 where nothing was drawn). The history
//! starts again ([`Reset`]) at the first frame, when the picture changes its size, after a frame
//! with no resolve (a kept menu picture, no shadow, an interior), at a game load or a teleport,
//! when the eye jumps, and when the tunable `shadow.temporal` goes off and on.

use std::rc::Rc;

use nirender_wgpu::gpu::KeptGroup;
use nirender_wgpu::matrix::{inverse64, multiply64};
use nirender_wgpu::objects::{Create, CreateView};
use nirender_wgpu::wgpu;

use super::core_files::SHADOW;
use super::frame_slots;

/// The format of the history and of the raw shadow of a frame: r the shadow, g the distance
/// along the view axis. 16-bit floats keep the distance to 1 part in 2048, much finer than
/// [`DISTANCE_TOLERANCE`].
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// How much the distance of a point may differ from the distance of the pixel of the history it
/// lands on, as a part of its distance: more, and the pixel of the history is another surface
/// (the handover's depth-plane rejection).
pub const DISTANCE_TOLERANCE: f32 = 0.02;

/// A move of the eye between two frames longer than this, in world units, starts the history
/// again: a teleport that no arrival record marked, a jump of the camera.
pub const EYE_JUMP: f64 = 500.0;

/// The camera of a frame: what the reprojection into its picture and the rules of the reset need.
/// The matrices have the layout of Direct3D, as [`nirender_wgpu::SceneView`] gives them, in f64.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub view: [f64; 16],
    pub projection: [f64; 16],
    /// The eye in the world, exact (`SceneView::eye`).
    pub eye: [f64; 3],
    /// The size of the picture in pixels.
    pub size: (u32, u32),
}

impl Camera {
    pub fn of(scene: &nirender_wgpu::SceneView) -> Camera {
        Camera {
            view: scene.view.map(f64::from),
            projection: scene.projection.map(f64::from),
            eye: scene.eye,
            size: scene.target_size,
        }
    }

    /// From the world to the clip place on the screen: the view, the projection, and the half
    /// pixel to the right and down that each draw of the game adds (`draw_pixel` of the world
    /// shader: Direct3D 8 has the middle of a pixel at a whole number). Its x and y over its w
    /// are the place in the picture from -1 to 1, as the draws of the game rasterize it.
    pub fn screen_clip(&self) -> [f64; 16] {
        let mut m = multiply64(&self.view, &self.projection);
        let (width, height) = (self.size.0.max(1) as f64, self.size.1.max(1) as f64);
        for row in 0..4 {
            let w = m[row * 4 + 3];
            m[row * 4] += w / width;
            m[row * 4 + 1] -= w / height;
        }
        m
    }
}

/// From the view space of `current` (the space of the draws' `view_position` and of pass A's
/// points) to the clip place on the screen of `previous`: the matrix of the frame rows
/// [`frame_slots::SHADOW_HISTORY`] and of the resolve. The identity when the view has no inverse.
pub fn view_to_previous(current: &Camera, previous: &Camera) -> [f64; 16] {
    let from_view = inverse64(&current.view).unwrap_or(IDENTITY);
    multiply64(&from_view, &previous.screen_clip())
}

/// From a position less the eye of `current` (the grass's `relative`) to the clip place on the
/// screen of `previous`, made in f64 so that the large place of the eye does not round.
pub fn relative_to_previous(current: &Camera, previous: &Camera) -> [f64; 16] {
    let mut from_relative = IDENTITY;
    from_relative[12..15].copy_from_slice(&current.eye);
    multiply64(&from_relative, &previous.screen_clip())
}

const IDENTITY: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// The place in the history of a clip place of [`Camera::screen_clip`]: the uv (0 to 1 over the
/// picture, y down) and the distance along the view axis (the clip w); [`None`] behind the camera
/// or outside the picture. The receivers do the same (`shadow_history_place` of the part
/// `cascades`), and pass B; the tests use this one.
#[cfg(test)]
pub fn history_place(clip: [f64; 4]) -> Option<([f64; 2], f64)> {
    if clip[3] <= 0.0 {
        return None;
    }
    let uv = [0.5 + 0.5 * clip[0] / clip[3], 0.5 - 0.5 * clip[1] / clip[3]];
    uv.iter().all(|v| (0.0..=1.0).contains(v)).then_some((uv, clip[3]))
}

/// A point through a matrix with the layout of Direct3D: the row vector times the matrix.
#[cfg(test)]
pub fn transform(m: &[f64; 16], p: [f64; 4]) -> [f64; 4] {
    core::array::from_fn(|c| (0..4).map(|r| p[r] * m[r * 4 + c]).sum())
}

/// Why the history of the last resolve does not serve a frame: it starts again from the frame's
/// own shadow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reset {
    /// No history: the first frame, or the first since the tunable went on.
    First,
    /// The picture has another size than the history.
    Size,
    /// The frame before had no resolve: a menu kept its picture, the frame had no shadow (an
    /// interior, the night), or no copy of the depth.
    NoResolve,
    /// A game load or a teleport (the arrival of `start_arrival`).
    Arrival,
    /// The eye moved more than [`EYE_JUMP`] since the last resolve.
    EyeJump,
}

/// The rules of the reset: the frame and the camera of the last resolve, and an arrival since.
#[derive(Default)]
pub struct History {
    last: Option<(u64, Camera)>,
    arrival: bool,
}

impl History {
    /// A game load or a teleport started: the next frame resets.
    pub fn note_arrival(&mut self) {
        self.arrival = true;
    }

    /// The tunable is off: the history is forgotten, and the first frame with it on resets.
    pub fn forget(&mut self) {
        self.last = None;
    }

    /// The camera of the last resolve.
    pub fn previous(&self) -> Option<&Camera> {
        self.last.as_ref().map(|(_, camera)| camera)
    }

    /// Whether the history serves the frame `frame` with `camera`, and else why it resets. The
    /// frame takes the arrival: one reset for it.
    pub fn reset_of(&mut self, frame: u64, camera: &Camera) -> Option<Reset> {
        let arrival = std::mem::take(&mut self.arrival);
        let Some((last_frame, last)) = self.last.as_ref() else {
            return Some(Reset::First);
        };
        let jump = (0..3).map(|i| (camera.eye[i] - last.eye[i]).powi(2)).sum::<f64>().sqrt();
        if last.size != camera.size {
            Some(Reset::Size)
        } else if last_frame.checked_add(1) != Some(frame) {
            Some(Reset::NoResolve)
        } else if arrival {
            Some(Reset::Arrival)
        } else if jump > EYE_JUMP {
            Some(Reset::EyeJump)
        } else {
            None
        }
    }

    /// The resolve of frame `frame` with `camera` was made: the next frame reads its history.
    pub fn resolved(&mut self, frame: u64, camera: Camera) {
        self.last = Some((frame, camera));
    }
}

/// What a frame with the temporal shadow knows from `frame` for its resolve in `post` and for its
/// receivers.
pub struct TemporalFrame {
    pub frame: u64,
    pub camera: Camera,
    /// Why the history does not serve this frame; [`None`] when it does.
    pub reset: Option<Reset>,
    /// The values of the frame (`frame.values`), with the cascades of this frame, for pass A.
    pub values: [[f32; 4]; 32],
    /// The values of the resolve that do not come from the frame's camera.
    pub resolved: Resolved,
    /// The history of the frame before for the receivers, when it serves.
    pub receivers: Option<Receivers>,
}

/// The tunables and the sun of a resolve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    /// The part of this frame's shadow in the history (`shadow.temporal_alpha`).
    pub alpha: f32,
    /// The direction of the sun's light (from the sun) in the view space of the frame.
    pub sun_view: [f32; 3],
    /// The receiver plane: 1 on, 0 off (`shadow.receiver_plane`).
    pub receiver_plane: f32,
}

/// The history for the receivers of a frame: the texture of the last resolve, and the values
/// that find a point's place in it.
#[derive(Clone)]
pub struct Receivers {
    pub history: Rc<wgpu::TextureView>,
    pub values: ReceiverValues,
}

/// The values of the receivers of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReceiverValues {
    /// From the view space of this frame to the clip place on the screen of the history's frame
    /// (the world shader).
    pub from_view: [f32; 16],
    /// From a position less the eye of this frame to the same (the grass).
    pub from_relative: [f32; 16],
    /// x 1 (the history serves), y the clamp (`shadow.temporal_clamp`), z
    /// [`DISTANCE_TOLERANCE`]: the row [`frame_slots::SHADOW_TEMPORAL`].
    pub temporal: [f32; 4],
}

impl ReceiverValues {
    /// The values for a frame with `camera` that reads the history of `previous`, with the clamp
    /// `clamp`.
    pub fn new(camera: &Camera, previous: &Camera, clamp: f32) -> ReceiverValues {
        ReceiverValues {
            from_view: view_to_previous(camera, previous).map(|v| v as f32),
            from_relative: relative_to_previous(camera, previous).map(|v| v as f32),
            temporal: [1.0, clamp, DISTANCE_TOLERANCE, 0.0],
        }
    }

    /// Writes the rows of the receivers of the draws of the game into the frame's values: the
    /// row [`frame_slots::SHADOW_TEMPORAL`] and the four rows from
    /// [`frame_slots::SHADOW_HISTORY`] (the matrix's rows of Direct3D, as the cascades have
    /// theirs). Without them the rows stay 0, and the receivers keep their own shadow.
    pub fn write_rows(&self, values: &mut [[f32; 4]; 32]) {
        values[frame_slots::SHADOW_TEMPORAL] = self.temporal;
        for row in 0..4 {
            values[frame_slots::SHADOW_HISTORY + row] = core::array::from_fn(|c| self.from_view[row * 4 + c]);
        }
    }
}

/// The parts of a resolve's text that both passes have: the values of the resolve, the world's
/// depth, the full-screen triangle and the point of the view space at a pixel.
const COMMON_SHADER: &str = "
// The values of the resolve (`ResolveUniform` of shadow_temporal.rs).
struct Resolve {
    // From the view space of this frame to the clip place on the screen of the history's frame.
    to_previous: mat4x4f,
    // The places 0, 5, 8 and 9 of the game's projection (the layout of Direct3D).
    projection: vec4f,
    // Its places 12, 13, 11 and 15.
    projection_more: vec4f,
    // xy the depth terms of the projection (`nirender_wgpu::depth::terms`), zw the size of the
    // picture in pixels.
    picture: vec4f,
    // x the part of this frame's shadow in the history, y the tolerance of the distance, z 1
    // when the history starts again, w the frame's number (0 to 63) for the turn of the taps.
    resolve: vec4f,
    // xyz the direction of the sun's light in the view space, w the receiver plane (1 on).
    sun: vec4f,
}
@group(0) @binding(0) var<uniform> r: Resolve;
@group(0) @binding(1) var world_depth: texture_depth_2d;

@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0);
}

// The point of the view space at the pixel `pixel` (whole numbers) from the world's depth: xyz,
// and w 1; all 0 where nothing was drawn or outside the picture. The draws of the game add half
// a pixel to the right and down to their place (`draw_pixel`), so the place of the pixel's
// middle less that half pixel is its place in the game's projection. x and y come from it and
// the distance z along the view axis, as the projection gives x = (x' p0 + z p8 + p12) / w and
// w = z p11 + p15.
fn view_point(pixel: vec2i) -> vec4f {
    let size = vec2i(r.picture.zw);
    if any(pixel < vec2i(0)) || any(pixel >= size) {
        return vec4f(0.0);
    }
    let d = textureLoad(world_depth, pixel, 0);
    if depth_empty(d) {
        return vec4f(0.0);
    }
    let z = view_distance(d, r.picture.xy);
    let screen = (vec2f(pixel) + 0.5) / r.picture.zw;
    let ndc = vec2f(2.0 * screen.x - 1.0, 1.0 - 2.0 * screen.y) - vec2f(1.0, -1.0) / r.picture.zw;
    let w = z * r.projection_more.z + r.projection_more.w;
    let x = (ndc.x * w - z * r.projection.z - r.projection_more.x) / r.projection.x;
    let y = (ndc.y * w - z * r.projection.w - r.projection_more.y) / r.projection.y;
    return vec4f(x, y, z, 1.0);
}
";

/// Pass A: the shadow of the frame at each pixel of the world's depth, with the distance of the
/// pixel. It is a home of the shadow's part `cascades` of its own: it reads the cascades of the
/// frame rows as the world shader does, with the receiver plane and the normal offset from the
/// pixel's neighbours, and has its own filter, a Vogel disk of 8 taps turned for each pixel and
/// each frame by the interleaved gradient noise (Jimenez 2014). The disk's radius is half the
/// width of the tent of `shadow.kernel`. The shadow hook of a core mod does not run here: the
/// receivers keep their own shadow within the clamp, so the hook's look stays.
const RAW_SHADER: &str = "
struct Frame {
    values: array<vec4f, 32>,
}
@group(0) @binding(2) var<uniform> frame: Frame;
@group(0) @binding(3) var shadow_map: texture_depth_2d_array;
@group(0) @binding(4) var shadow_sampler: sampler_comparison;

// The library of the shadow's part `cascades`, from the rows of the frame as the world shader
// reads them: the point `p` is in the view space of the frame.
fn shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32 {
    let plane = min(depth + dot(shadow_plane_slope, uv - shadow_plane_uv), 1.0);
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, cascade, plane);
}
fn shadow_texel() -> f32 {
    return frame.values[FRAME_SHADOW_FILTER].w;
}
fn shadow_kernel() -> f32 {
    return frame.values[FRAME_SHADOW_FILTER].z;
}
fn shadow_normal_offset() -> f32 {
    return frame.values[FRAME_SHADOW_FILTER].y;
}
fn shadow_receiver_bias() -> f32 {
    return frame.values[FRAME_SHADOW_FILTER].x;
}
fn shadow_texel_size(cascade: u32) -> f32 {
    return frame.values[FRAME_SHADOW_TEXELS][cascade];
}
fn shadow_depth_range(cascade: u32) -> f32 {
    return frame.values[FRAME_SHADOW_RANGES][cascade];
}
fn shadow_slice_end(cascade: u32) -> f32 {
    return frame.values[FRAME_SHADOW_ENDS][cascade];
}
fn shadow_band() -> f32 {
    return frame.values[FRAME_SHADOW_SUN].w;
}
fn shadow_place(cascade: u32, p: vec4f) -> vec3f {
    let row = select(FRAME_SHADOW_CASCADES_01 + 4u * cascade, FRAME_SHADOW_CASCADES_23 + 4u * (cascade - 2u), cascade >= 2u);
    let s = mat4x4f(frame.values[row], frame.values[row + 1u], frame.values[row + 2u], frame.values[row + 3u]) * p;
    return vec3f(s.xy, s.z / s.w);
}
// This pass makes the history: it reads none.
fn shadow_history(p: vec4f, own: f32) -> f32 {
    return own;
}

// The middle of the pixel being drawn, for the noise of the taps.
var<private> raw_pixel: vec2f;

// The interleaved gradient noise of the pixel, 0 to 1, moved for each frame of 64 (the
// handover's `shadow_ign`): the turn of the taps.
fn raw_noise() -> f32 {
    let p = raw_pixel + vec2f(5.588238 * r.resolve.w);
    return fract(52.9829189 * fract(0.06711056 * p.x + 0.00583715 * p.y));
}

// The shadow amount of this pass: 8 compares on a Vogel disk (the golden angle between the taps,
// the radius of tap i the square root of (i + 0.5) / 8 of the disk's), turned by the noise.
fn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32 {
    let radius = max(0.5 * shadow_kernel(), 0.5) * shadow_texel();
    let turn = raw_noise() * 6.2831853;
    var lit = 0.0;
    for (var i = 0u; i < 8u; i++) {
        let along = sqrt((f32(i) + 0.5) / 8.0) * radius;
        let angle = f32(i) * 2.39996323 + turn;
        lit += shadow_map_compare(cascade, uv + along * vec2f(cos(angle), sin(angle)), depth);
    }
    return 1.0 - lit / 8.0;
}

// The change of the point over one pixel on an axis: of the step from the neighbour before and
// the step to the neighbour after, the one with the smaller change of the distance, so that the
// plane is the surface's and not the step to another surface. 0 with neither neighbour.
fn raw_step(here: vec4f, before: vec4f, after: vec4f) -> vec3f {
    let back = here.xyz - before.xyz;
    let ahead = after.xyz - here.xyz;
    if before.w == 0.0 {
        return select(vec3f(0.0), ahead, after.w != 0.0);
    }
    if after.w == 0.0 {
        return back;
    }
    return select(back, ahead, abs(ahead.z) < abs(back.z));
}

// r the shadow of the cascades at the pixel (`shadow_of_cascades`, 0 to 1), g its distance along
// the view axis; both 0 where nothing was drawn.
@fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(at.xy);
    let here = view_point(pixel);
    if here.w == 0.0 {
        return vec4f(0.0);
    }
    raw_pixel = at.xy;
    let dx = raw_step(here, view_point(pixel - vec2i(1, 0)), view_point(pixel + vec2i(1, 0)));
    let dy = raw_step(here, view_point(pixel - vec2i(0, 1)), view_point(pixel + vec2i(0, 1)));
    // The normal of the surface, toward the camera (at 0 in the view space); 0 without one.
    let across = cross(dx, dy);
    let size = length(across);
    var normal = vec3f(0.0);
    if size > 0.0 {
        normal = across / size;
        normal = select(normal, -normal, dot(normal, here.xyz) > 0.0);
    }
    // The normal offset as the draws of the game have it (`extension_shade`), and the receiver
    // plane from the steps.
    let facing = clamp(dot(normal, -r.sun.xyz), 0.0, 1.0);
    shadow_receiver_dx = dx * r.sun.w;
    shadow_receiver_dy = dy * r.sun.w;
    let v = shadow_of_cascades(here.z, vec4f(here.xyz, 1.0), vec4f(normal * (1.0 - facing), 0.0));
    return vec4f(v, here.z, 0.0, 1.0);
}
";

/// Pass B: the resolve. Each pixel finds its point in the picture of the history's frame, reads
/// the history there, keeps it if its distance is the point's within the tolerance, clamps it to
/// the least and the most of the raw shadow of the 3 x 3 pixels around it (so a moving caster
/// leaves no trail), and mixes in the pixel's raw shadow. At a reset, the raw shadow alone.
const RESOLVE_SHADER: &str = "
@group(0) @binding(2) var raw: texture_2d<f32>;
@group(0) @binding(3) var history: texture_2d<f32>;
@group(0) @binding(4) var history_sampler: sampler;

@fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let pixel = vec2i(at.xy);
    let now = textureLoad(raw, pixel, 0).rg;
    if now.y <= 0.0 || r.resolve.z > 0.5 {
        return vec4f(now, 0.0, 1.0);
    }
    let here = view_point(pixel);
    let clip = r.to_previous * vec4f(here.xyz, 1.0);
    if here.w == 0.0 || clip.w <= 0.0 {
        return vec4f(now, 0.0, 1.0);
    }
    let uv = vec2f(0.5 + 0.5 * clip.x / clip.w, 0.5 - 0.5 * clip.y / clip.w);
    if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) {
        return vec4f(now, 0.0, 1.0);
    }
    let before = textureSampleLevel(history, history_sampler, uv, 0.0).rg;
    if abs(before.y - clip.w) > r.resolve.y * clip.w {
        return vec4f(now, 0.0, 1.0);
    }
    let last = vec2i(r.picture.zw) - 1;
    var least = now.x;
    var most = now.x;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let around = textureLoad(raw, clamp(pixel + vec2i(x, y), vec2i(0), last), 0).rg;
            if around.y > 0.0 {
                least = min(least, around.x);
                most = max(most, around.x);
            }
        }
    }
    return vec4f(mix(clamp(before.x, least, most), now.x, r.resolve.x), now.y, 0.0, 1.0);
}
";

/// The text of pass A: the frame rows, the depth's functions, the common part, the pass, and the
/// shadow's part `cascades`.
pub fn raw_source() -> String {
    format!(
        "{}{}{COMMON_SHADER}{RAW_SHADER}{}",
        frame_slots::wgsl(),
        nirender_wgpu::depth::wgsl(),
        SHADOW.part("cascades")
    )
}

/// The text of pass B.
pub fn resolve_source() -> String {
    format!("{}{COMMON_SHADER}{RESOLVE_SHADER}", nirender_wgpu::depth::wgsl())
}

/// The uniform of the resolve (`Resolve` of [`COMMON_SHADER`]).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ResolveUniform {
    to_previous: [f32; 16],
    projection: [f32; 4],
    projection_more: [f32; 4],
    picture: [f32; 4],
    resolve: [f32; 4],
    sun: [f32; 4],
}

/// What a resolve reads: the world's depth of the frame and the shadow map, with the frame's
/// camera, values and tunables, and the camera of the history.
pub struct Inputs<'a> {
    pub depth: &'a wgpu::TextureView,
    pub map: &'a wgpu::TextureView,
    pub frame: &'a TemporalFrame,
    /// The camera of the history's frame; [`None`] at a reset.
    pub previous: Option<&'a Camera>,
}

/// The raw target and the two histories of one size.
struct Targets {
    size: (u32, u32),
    raw: wgpu::TextureView,
    history: [Rc<wgpu::TextureView>; 2],
    /// The history that the last resolve wrote.
    current: usize,
}

/// The GPU objects of the temporal shadow: the two passes, their groups and the targets.
pub struct ShadowTemporal {
    raw_layout: wgpu::BindGroupLayout,
    resolve_layout: wgpu::BindGroupLayout,
    raw_pipeline: wgpu::RenderPipeline,
    resolve_pipeline: wgpu::RenderPipeline,
    frame_uniform: wgpu::Buffer,
    resolve_uniform: wgpu::Buffer,
    compare_sampler: wgpu::Sampler,
    history_sampler: wgpu::Sampler,
    raw_group: KeptGroup,
    /// The group of pass B for each history it reads.
    resolve_groups: [KeptGroup; 2],
    targets: Option<Targets>,
    /// The resolves made, and the resets among them, for the line at the end of the session.
    pub resolves: u64,
    pub resets: u64,
}

/// A layout entry of a fragment stage.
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

const DEPTH: wgpu::BindingType = wgpu::BindingType::Texture {
    sample_type: wgpu::TextureSampleType::Depth,
    view_dimension: wgpu::TextureViewDimension::D2,
    multisampled: false,
};

/// The binding of a history texture: filterable, read with [`history_sampler`] (the grass's group
/// too).
pub const HISTORY_BINDING: wgpu::BindingType = wgpu::BindingType::Texture {
    sample_type: wgpu::TextureSampleType::Float { filterable: true },
    view_dimension: wgpu::TextureViewDimension::D2,
    multisampled: false,
};

/// The sampler of the history: linear, clamped to the edge.
pub fn history_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.counted_sampler(&wgpu::SamplerDescriptor {
        label: Some("shadow history"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

/// A history of one texel, for a group that has a history binding and a frame without one (the
/// receivers' row then says that it does not serve).
pub fn no_history(device: &wgpu::Device) -> Rc<wgpu::TextureView> {
    Rc::new(target(device, (1, 1), "no shadow history").counted_view(&Default::default()))
}

fn target(device: &wgpu::Device, size: (u32, u32), label: &str) -> wgpu::Texture {
    device.counted_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

impl ShadowTemporal {
    pub fn new(device: &wgpu::Device) -> ShadowTemporal {
        let _long = nirender_wgpu::LongStep::begin();
        let raw_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow history, raw"),
            entries: &[
                entry(0, UNIFORM),
                entry(1, DEPTH),
                entry(2, UNIFORM),
                entry(3, super::shadow::MAP_BINDING),
                entry(4, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
            ],
        });
        let resolve_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow history, resolve"),
            entries: &[
                entry(0, UNIFORM),
                entry(1, DEPTH),
                entry(
                    2,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(3, HISTORY_BINDING),
                entry(4, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let raw_pipeline =
            super::post::full_screen_pipeline(device, "shadow history, raw", &raw_source(), &raw_layout, FORMAT);
        let resolve_pipeline =
            super::post::full_screen_pipeline(device, "shadow history, resolve", &resolve_source(), &resolve_layout, FORMAT);
        let buffer = |label, size: usize| {
            device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        ShadowTemporal {
            raw_layout,
            resolve_layout,
            raw_pipeline,
            resolve_pipeline,
            frame_uniform: buffer("shadow history, frame", size_of::<[[f32; 4]; 32]>()),
            resolve_uniform: buffer("shadow history, resolve", size_of::<ResolveUniform>()),
            compare_sampler: nirender_wgpu::shadow_compare_sampler(device),
            history_sampler: history_sampler(device),
            raw_group: KeptGroup::default(),
            resolve_groups: Default::default(),
            targets: None,
            resolves: 0,
            resets: 0,
        }
    }

    /// The history that the last resolve wrote, for the receivers of the next frame.
    pub fn history(&self) -> Option<Rc<wgpu::TextureView>> {
        self.targets.as_ref().map(|targets| targets.history[targets.current].clone())
    }

    /// The targets of a picture of `size`: true when they were made now (the history is new).
    fn size_targets(&mut self, device: &wgpu::Device, size: (u32, u32)) -> bool {
        if self.targets.as_ref().is_some_and(|targets| targets.size == size) {
            return false;
        }
        let view = |label| target(device, size, label).counted_view(&Default::default());
        self.targets = Some(Targets {
            size,
            raw: view("shadow history, raw"),
            history: [Rc::new(view("shadow history 0")), Rc::new(view("shadow history 1"))],
            current: 0,
        });
        self.raw_group = KeptGroup::default();
        self.resolve_groups = Default::default();
        true
    }

    /// Passes A and B of a frame into `encoder`: the raw shadow, then the resolve into the other
    /// history, which becomes [`Self::history`]. A reset of the frame, or targets made now,
    /// write the raw shadow alone. Returns the reset that the resolve made, if any.
    pub fn run(
        &mut self,
        device: &wgpu::Device,
        queue: &nirender_wgpu::queue::Queue,
        encoder: &mut wgpu::CommandEncoder,
        inputs: &Inputs,
    ) -> Option<Reset> {
        let frame = inputs.frame;
        let made = self.size_targets(device, frame.camera.size);
        let reset = match (frame.reset, made, inputs.previous) {
            (Some(reset), _, _) => Some(reset),
            (None, _, None) => Some(Reset::First),
            (None, true, Some(_)) => Some(Reset::Size),
            (None, false, Some(_)) => None,
        };
        let p = &frame.camera.projection;
        let to_previous = match (reset, inputs.previous) {
            (None, Some(previous)) => view_to_previous(&frame.camera, previous).map(|v| v as f32),
            _ => [0.0; 16],
        };
        let (width, height) = frame.camera.size;
        let uniform = ResolveUniform {
            to_previous,
            projection: [p[0], p[5], p[8], p[9]].map(|v| v as f32),
            projection_more: [p[12], p[13], p[11], p[15]].map(|v| v as f32),
            picture: {
                let terms = nirender_wgpu::depth::terms(&frame.camera.projection.map(|v| v as f32));
                [terms[0], terms[1], width as f32, height as f32]
            },
            resolve: [
                frame.resolved.alpha,
                DISTANCE_TOLERANCE,
                reset.is_some() as u32 as f32,
                (frame.frame % 64) as f32,
            ],
            sun: {
                let s = frame.resolved.sun_view;
                [s[0], s[1], s[2], frame.resolved.receiver_plane]
            },
        };
        queue.write_buffer(&self.frame_uniform, 0, bytemuck::cast_slice(&frame.values));
        queue.write_buffer(&self.resolve_uniform, 0, bytemuck::bytes_of(&uniform));
        let targets = self.targets.as_mut().expect("size_targets makes them");
        let raw_group = self.raw_group.get(
            device,
            &wgpu::BindGroupDescriptor {
                label: Some("shadow history, raw"),
                layout: &self.raw_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.resolve_uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(inputs.depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.frame_uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(inputs.map),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.compare_sampler),
                    },
                ],
            },
        );
        let read = targets.current;
        let write = 1 - read;
        let resolve_group = self.resolve_groups[read].get(
            device,
            &wgpu::BindGroupDescriptor {
                label: Some("shadow history, resolve"),
                layout: &self.resolve_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.resolve_uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(inputs.depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&targets.raw),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&targets.history[read]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.history_sampler),
                    },
                ],
            },
        );
        for (target, pipeline, group) in [
            (&targets.raw, &self.raw_pipeline, &raw_group),
            (&*targets.history[write], &self.resolve_pipeline, &resolve_group),
        ] {
            let mut pass = super::post::full_screen_pass(encoder, target, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
        targets.current = write;
        self.resolves += 1;
        self.resets += reset.is_some() as u64;
        reset
    }
}

#[cfg(test)]
mod tests;
