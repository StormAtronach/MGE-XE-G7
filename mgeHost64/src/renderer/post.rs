//! The post-processing chain of MGE XE: the shaders of `[shaders] chain`, from their WGSL
//! files (`Data Files/shaders/XEshaders/<name>.wgsl`, of our package or of a mod), run on the
//! picture of the frame after the world views and before the user interface of the game. The
//! specification of the chain is in `moreFPS/docs/plans/mge-xe-post-process-spec.md`.
//!
//! A shader is a WGSL module with one fragment function for each pass; each pass draws a
//! full-screen triangle into a texture of its own: `rgba8unorm` of the size of the picture
//! without a word, or a fraction of the size and 16-bit floats when the pass asks for them
//! (a pool of textures by size and format serves all the shaders of the chain).
//! `lastshader` is the input of the shader (the picture clamped to 0..1 in 16-bit floats, or the
//! output of the shader before),
//! `lastpass` the output of the pass before, and `pass0` to `pass7` the outputs of the first
//! eight passes of the shader. The variables of MGE XE are one uniform.

use mge_config::post_header;
use nirender_wgpu::gpu::KeptGroup;
use nirender_wgpu::objects::{Create, CreateView};
use nirender_wgpu::{SceneView, wgpu};

use super::shadow::Receiver;

mod before_blends;
mod compile;
mod definition;
mod hdr;
mod status;

pub use before_blends::FACTOR_BLEND;
use before_blends::FactorDraw;
pub use compile::Reader;
use compile::{Background, Compiler, Done, Made};
use definition::*;
use hdr::*;
pub use status::{ShaderState, ShaderStatus};

/// The variables that MGE XE gives a shader (section 2 of the specification), as one
/// uniform. The matrices are the rows of Direct3D, so that `mview[row][col]` of HLSL is
/// `u.mview[row][col]` here.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Variables {
    pub mview: [[f32; 4]; 4],
    pub mproj: [[f32; 4]; 4],
    /// xyz, and `sunvis` in w.
    pub eyevec: [f32; 4],
    /// xyz, and `fov` (degrees) in w.
    pub eyepos: [f32; 4],
    /// xyz, and `time` in w.
    pub sunvec: [f32; 4],
    /// xyz, and `waterlevel` in w.
    pub suncol: [f32; 4],
    /// xyz, and `isInterior` in w.
    pub sunamb: [f32; 4],
    /// xyz, and `isUnderwater` in w.
    pub sunpos: [f32; 4],
    pub hdr: [f32; 4],
    /// xyz, and `fogstart` in w.
    pub fogcol: [f32; 4],
    /// xyz, and `fogrange` in w.
    pub fognearcol: [f32; 4],
    /// `fognearstart`, `fognearrange`, and `rcpres`.
    pub fog_near: [f32; 4],
    /// x: 1 with the exponential fog (the macro `USE_EXPFOG` of an effect file). y: the night,
    /// 0 in the day and 1 at night (the environment's `night`), which no variable of MGE XE
    /// has: a shader file reads it in place of a mod's Lua that set a variable by the hour.
    pub switches: [f32; 4],
    /// The weather of the game (record 16, W622): the index of the weather now, the index of
    /// the weather it changes to, the ratio of the change, and 1 when the record came (all 0
    /// without it). The `weather_*` functions of [`COMMON`] read it.
    pub weather: [f32; 4],
}

/// The uniform of the world around the view, for the functions `sun_shadow` and `land_height` of
/// [`COMMON`].
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct AroundValues {
    receiver: Receiver,
    /// The least corner of the height map in the world, and 1 over its size.
    land_place: [f32; 4],
    /// x: 1 with the sun's shadow map of the frame, y: 1 with the height map of the land.
    known: [f32; 4],
}

/// What a run of the chain can read of the world around its view, each when the frame has it.
#[derive(Clone, Copy, Default)]
pub struct Around<'a> {
    /// The sun's shadow map, and its values for points less the eye of this view.
    pub shadow: Option<(&'a wgpu::TextureView, Receiver)>,
    /// The height map of the land, in an exterior.
    pub land: Option<&'a super::land_height::LandHeight>,
}

impl Around<'_> {
    fn values(&self) -> AroundValues {
        let flag = |known| if known { 1.0 } else { 0.0 };
        AroundValues {
            receiver: self.shadow.map_or_else(bytemuck::Zeroable::zeroed, |(_, receiver)| receiver),
            land_place: self.land.map_or([0.0; 4], |land| land.place),
            known: [flag(self.shadow.is_some()), flag(self.land.is_some()), 0.0, 0.0],
        }
    }
}

/// The uniform of the lights of the frame, for a shader that reads them (`frame_lights` and
/// `frame_light_info` of [`COMMON`]; the lights are the crate's `LightData`).
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameLightInfo {
    /// The point that the positions of the lights are relative to, less the eye: a position
    /// plus it is the place of the light relative to the eye.
    offset: [f32; 4],
    /// The number of lights in `frame_lights`.
    count: u32,
    pad: [u32; 3],
}

impl FrameLightInfo {
    /// The uniform for `lights` of the frame and the eye.
    fn of(lights: Option<&nirender_wgpu::FrameLights>, eye: [f32; 3]) -> FrameLightInfo {
        let Some(lights) = lights else {
            return FrameLightInfo::default();
        };
        let offset: [f32; 3] = core::array::from_fn(|axis| (lights.origin[axis] - eye[axis] as f64) as f32);
        FrameLightInfo {
            offset: [offset[0], offset[1], offset[2], 0.0],
            count: lights.count,
            pad: [0; 3],
        }
    }
}

/// The part of each shader module that every shader has: the variables, the textures, the
/// samplers, the quad and the helpers of HLSL that WGSL does not have.
const COMMON: &str = "
struct Variables {
    mview: mat4x4f,
    mproj: mat4x4f,
    eyevec: vec4f,
    eyepos: vec4f,
    sunvec: vec4f,
    suncol: vec4f,
    sunamb: vec4f,
    sunpos: vec4f,
    hdr: vec4f,
    fogcol: vec4f,
    fognearcol: vec4f,
    fog_near: vec4f,
    switches: vec4f,
    weather: vec4f,
}
// Group 0, the frame: the same for all shaders and passes of the frame.
@group(0) @binding(0) var<uniform> u: Variables;
@group(0) @binding(1) var depthframe: texture_2d<f32>;
@group(0) @binding(2) var watertexture: texture_3d<f32>;
@group(0) @binding(3) var point_clamp: sampler;
@group(0) @binding(4) var linear_clamp: sampler;
@group(0) @binding(5) var linear_wrap: sampler;
@group(0) @binding(6) var linear_mirror: sampler;
@group(0) @binding(7) var point_wrap: sampler;
@group(0) @binding(8) var point_mirror: sampler;
// The lights of the frame (the crate's `LightData`), for a shader that names `frame_lights`:
// the point and spot lights that are on in the active cells whose sphere meets the view, the
// nearest 64, and the directional lights of the draws (W788). `position.w` is the type (1 point,
// 2 spot, 3 directional); `cone.z` is the radius of the game's light. A position plus
// `frame_light_info.offset.xyz` is the place of the light relative to the eye.
struct FrameLight {
    diffuse: vec4f,
    ambient: vec4f,
    position: vec4f,
    direction: vec4f,
    attenuation: vec4f,
    cone: vec4f,
}
struct FrameLightInfo {
    offset: vec4f,
    count: u32,
}
@group(0) @binding(9) var<storage, read> frame_lights: array<FrameLight>;
@group(0) @binding(10) var<uniform> frame_light_info: FrameLightInfo;
// The float scene before the exposure and the tone step (W766 commit 7, the design's 3.3): in a
// global tone mode the light above 1 is kept, for a shader that wants the real highlights. The
// values are gamma values; pow(c, 2.2) gives linear light. `lastshader` is the picture in 0..1. A
// view of its own (a place) gives its own picture.
@group(0) @binding(11) var hdrframe: texture_2d<f32>;
// The world around the view, for a shader that calls `sun_shadow` or `land_height`.
struct WorldAround {
    // From a point less the eye to each cascade of the shadow map, the far ends of the cascades
    // along the view axis, their depth ranges / 16384, the view axis (w the band between two
    // cascades), the filter (x the bias in the unit of the ranges) and the sizes of the texels.
    cascades: array<mat4x4f, 4>,
    ends: vec4f,
    ranges: vec4f,
    axis: vec4f,
    filter_values: vec4f,
    texels: vec4f,
    // The least corner of the height map in the world, and 1 over its size.
    land_place: vec4f,
    // x: 1 with a shadow map, y: 1 with a height map.
    known: vec4f,
}
@group(0) @binding(12) var<uniform> world_around: WorldAround;
@group(0) @binding(13) var sun_shadow_map: texture_depth_2d_array;
@group(0) @binding(14) var sun_shadow_sampler: sampler_comparison;
@group(0) @binding(15) var land_height_map: texture_2d<f32>;
// The normals of the solid things of the game, and their distance along the view axis in w: read
// them with `surface_normal`.
@group(0) @binding(16) var normalframe: texture_2d<f32>;
// The light that things give of themselves: the part of the picture before the chain that is an
// emissive colour, a glow map or a flame. Black elsewhere, and black in a view of its own (a place).
@group(0) @binding(17) var glowframe: texture_2d<f32>;

// Group 1, the shader: made when the shader is loaded.
// The variables of the shader that a mod sets from Lua. The renderer makes a function for
// each one: `name()`, or `name(i)` for an array.
struct ModValues {
    values: array<vec4f, 256>,
}
@group(1) @binding(0) var<uniform> modv: ModValues;
// The textures of the shader (the `src` annotations of its file), white without one.
@group(1) @binding(1) var tex1: texture_2d<f32>;
@group(1) @binding(2) var tex2: texture_2d<f32>;
@group(1) @binding(3) var tex3: texture_2d<f32>;
@group(1) @binding(4) var tex4: texture_2d<f32>;
@group(1) @binding(5) var tex5: texture_2d<f32>;
@group(1) @binding(6) var tex6: texture_2d<f32>;
@group(1) @binding(7) var tex7: texture_2d<f32>;
@group(1) @binding(8) var tex8: texture_2d<f32>;
@group(1) @binding(9) var tex9: texture_2d<f32>;
@group(1) @binding(10) var tex10: texture_2d<f32>;

// Group 2, the pass.
// The size of the target of the pass in xy, and 1 over it in zw.
@group(2) @binding(0) var<uniform> pass_info: vec4f;
@group(2) @binding(1) var lastshader: texture_2d<f32>;
@group(2) @binding(2) var lastpass: texture_2d<f32>;
// The outputs of the first eight passes of the shader; white before they are drawn.
@group(2) @binding(3) var pass0: texture_2d<f32>;
@group(2) @binding(4) var pass1: texture_2d<f32>;
@group(2) @binding(5) var pass2: texture_2d<f32>;
@group(2) @binding(6) var pass3: texture_2d<f32>;
@group(2) @binding(7) var pass4: texture_2d<f32>;
@group(2) @binding(8) var pass5: texture_2d<f32>;
@group(2) @binding(9) var pass6: texture_2d<f32>;
@group(2) @binding(10) var pass7: texture_2d<f32>;

// The rows of the matrices of Direct3D: mview[row][col] of HLSL.

fn mview(row: u32, col: u32) -> f32 {
    return u.mview[row][col];
}
fn mproj(row: u32, col: u32) -> f32 {
    return u.mproj[row][col];
}
// 1 over the size of the picture.
// The macro USE_EXPFOG of an effect file: the distant land has the exponential fog.
fn use_expfog() -> bool {
    return u.switches.x > 0.5;
}
// The weather of the game, by its index: 0 clear, 1 cloudy, 2 foggy, 3 overcast, 4 rain,
// 5 thunder, 6 ash, 7 blight, 8 snow, 9 blizzard. weather_known() is false without the weather
// record (an older d3d8.dll or capture); the other functions then give weather 0. A custom
// weather (MWSE, id 10 to 254) counts as clear in weather_now(), weather_next() and
// weather_mix(); weather_other() tells it apart.
fn weather_known() -> bool {
    return u.weather.w > 0.5;
}
// The weather now, and the weather it changes to (the same when it does not change), 0 to 9.
fn weather_now() -> u32 {
    let id = u32(max(u.weather.x, 0.0));
    return select(id, 0u, id > 9u);
}
fn weather_next() -> u32 {
    let id = u32(max(u.weather.y, 0.0));
    return select(id, 0u, id > 9u);
}
// The ratio of the change, 0 to 1.
fn weather_ratio() -> f32 {
    return clamp(u.weather.z, 0.0, 1.0);
}
// How much of the weather is a custom weather, 0 to 1: 1 while the weather is one and does not
// change, and the ratio of the change into or out of one.
fn weather_other() -> f32 {
    let now = select(0.0, 1.0, u.weather.x >= 10.0);
    let next = select(0.0, 1.0, u.weather.y >= 10.0);
    return mix(now, next, weather_ratio());
}
// A value for each weather, mixed from the weather now to the weather it changes to by the
// ratio. The table has one value for each index.
fn weather_mix(by_weather: array<f32, 10>) -> f32 {
    var table = by_weather;
    return mix(table[weather_now()], table[weather_next()], weather_ratio());
}

// The light of the sun at a point of the view, given less the eye (`point - u.eyepos.xyz`): 1 in
// the light, 0 in the shadow of the land, a building, a tree or an actor. One bilinear compare. The
// shadow map ends at `sun_shadow_end()` along the view axis: the shadow fades out before it, and a
// point past it, or a frame without a shadow map, gives 1. For points in the view only.
fn sun_shadow(p: vec3f) -> f32 {
    let z = dot(p, world_around.axis.xyz);
    if world_around.known.x < 0.5 || z >= world_around.ends.w {
        return 1.0;
    }
    var cascade = 0u;
    while cascade < 3u && z >= world_around.ends[cascade] {
        cascade++;
    }
    let place = world_around.cascades[cascade] * vec4f(p, 1.0);
    let depth = min(place.z - world_around.filter_values.x / world_around.ranges[cascade], 1.0);
    let uv = vec2f(0.5 + 0.5 * place.x, 0.5 - 0.5 * place.y);
    let lit = textureSampleCompareLevel(sun_shadow_map, sun_shadow_sampler, uv, cascade, depth);
    return mix(lit, 1.0, smoothstep(0.85 * world_around.ends.w, world_around.ends.w, z));
}
// The end of the shadow map along the view axis, 0 without one.
fn sun_shadow_end() -> f32 {
    return world_around.ends.w * world_around.known.x;
}
// The land at a place in the world (xy): x its height, smooth over about 500 units, and y the mean
// height of the land some 4500 units around. Where y is more than x, the place is in a valley. The
// sea counts as height 0. (0, 0) without `land_height_known()`: an interior, or no distant land.
fn land_height(at: vec2f) -> vec2f {
    let uv = (at - world_around.land_place.xy) * world_around.land_place.zw;
    return textureSampleLevel(land_height_map, linear_clamp, uv, 0.0).rg * world_around.known.y;
}
fn land_height_known() -> bool {
    return world_around.known.y > 0.5;
}
// The normal of the model at a pixel, in the world and of length 1, smooth over the faces as the
// model has it; w is then 1. All 0 where the game has none that is in front: the distant land, the
// sky, the water, the grass, a blended thing, the first-person arms. The renderer draws the normals
// when a shader that is on calls this.
fn surface_normal(pixel: vec2i) -> vec4f {
    let at = clamp(pixel, vec2i(0), vec2i(textureDimensions(normalframe)) - 1);
    let found = textureLoad(normalframe, at, 0);
    let distance = textureLoad(depthframe, at, 0).r;
    // With multisampling the depth is that of the nearest sample of the pixel: on a face that the eye
    // sees at a flat angle, it can be a long way in front of the centre.
    let size = vec2f(textureDimensions(normalframe));
    let place = (2.0 * (vec2f(at) + 0.5) / size - 1.0) / vec2f(mproj(0, 0), -mproj(1, 1));
    let ray = normalize((vec4f(place, 1.0, 0.0) * u.mview).xyz);
    let pixel_width = 2.0 * distance / (mproj(1, 1) * size.y);
    let depth_in_pixel = pixel_width / max(abs(dot(ray, found.xyz)), 0.03);
    let in_front = abs(found.w - distance) < 0.5 + 0.002 * distance + depth_in_pixel;
    return select(vec4f(0.0), vec4f(found.xyz, 1.0), in_front && dot(found.xyz, found.xyz) > 0.5);
}

fn rcpres() -> vec2f {
    return u.fog_near.zw;
}
// The size of the target of this pass, and 1 over it.
fn target_size() -> vec2f {
    return pass_info.xy;
}
fn target_rcpres() -> vec2f {
    return pass_info.zw;
}
fn saturate(x: f32) -> f32 {
    return clamp(x, 0.0, 1.0);
}
fn saturate3(x: vec3f) -> vec3f {
    return clamp(x, vec3f(0.0), vec3f(1.0));
}

struct Quad {
    @builtin(position) position: vec4f,
    @location(0) tex: vec2f,
}

@vertex fn vs(@builtin(vertex_index) index: u32) -> Quad {
    var out: Quad;
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index >> 1u) * 4 - 1);
    out.position = vec4f(x, y, 0.0, 1.0);
    out.tex = vec2f(0.5 + 0.5 * x, 0.5 - 0.5 * y);
    return out;
}
";

/// The prefix of the entry point that the renderer adds for the clamped last pass of a shader
/// ([`last_pass`]).
const CLAMPED_PREFIX: &str = "mge_xe_clamped_";

/// The last pass of a shader file, as the renderer compiles it (W660).
#[cfg_attr(test, derive(Debug, PartialEq))]
enum LastPass {
    /// The file with the last pass clamped, and the entry point of each pass.
    Clamped(String, Vec<String>),
    /// The header asks for 16-bit floats on the last pass: the file as it is.
    HalfFloat,
    /// The last pass is not `@fragment fn <name>(in: Quad) -> @location(0) vec4f {` once in the
    /// file, or its function is also an earlier pass: the file as it is, in 8 bits.
    OtherForm,
}

/// What the renderer does with the last pass of a shader file (W660).
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(Debug))]
enum LastForm {
    /// In 16-bit floats, clamped to 0..1.
    Clamped,
    /// In 16-bit floats by its header, not clamped.
    HalfFloat,
    /// Another form: as its header says.
    Other,
}

/// The last pass of the file `source` with the passes `passes`, clamped to 0..1 for its store into
/// 16-bit floats: its function loses `@fragment` and the `@location(0)` of its return, and the
/// entry point `mge_xe_clamped_<name>` returns its result clamped. The renderer gives that pass a
/// 16-bit target, so a soft gradient keeps its fine steps until the output pass, which dithers
/// once at the end; the clamp keeps the range of the 8-bit store (0 to 1; a NaN gives 0 where min
/// and max return the other operand, as on Direct3D). Only the last pass: it is the picture that the
/// next shader reads, and a pass before it can hold data in its 8 bits (the depth that the SSAO
/// shaders pack into two channels). The lines of the file keep their numbers: the new entry point
/// comes after them.
fn last_pass(source: &str, passes: &[(String, u32, bool)]) -> LastPass {
    let Some(((entry, _, half_float), earlier)) = passes.split_last() else {
        return LastPass::OtherForm;
    };
    if *half_float {
        return LastPass::HalfFloat;
    }
    let head = format!("@fragment fn {entry}(in: Quad) -> @location(0) vec4f {{");
    if source.matches(head.as_str()).count() != 1 || earlier.iter().any(|(name, _, _)| name == entry) {
        return LastPass::OtherForm;
    }
    let plain = source.replacen(&head, &format!("fn {entry}(in: Quad) -> vec4f {{"), 1);
    let text = format!(
        "{plain}\n@fragment fn {CLAMPED_PREFIX}{entry}(in: Quad) -> @location(0) vec4f {{\n    return clamp({entry}(in), vec4f(0.0), vec4f(1.0));\n}}\n"
    );
    let mut entries: Vec<String> = earlier.iter().map(|(name, _, _)| name.clone()).collect();
    entries.push(format!("{CLAMPED_PREFIX}{entry}"));
    LastPass::Clamped(text, entries)
}

/// The function of [`COMMON`] that reads the normals of the game.
const NORMAL_FUNCTION: &str = "surface_normal";
/// The texture of [`COMMON`] with the light that things give of themselves.
const GLOW_INPUT: &str = "glowframe";

/// The linear depth of the frame, as the depth frame of the Direct3D 9 path has it
/// (`DistantLand::renderDepth`): the depth of the game where the game drew, else the depth
/// of the distant land and the distant statics, else `1e38`. `p` has the depth terms of the
/// projection of the game, then those of the projection of the distant stage
/// (`nirender_wgpu::depth`).
const DEPTH_SHADER: &str = "
@group(0) @binding(0) var<uniform> p: vec4f;
@group(0) @binding(1) var depth: texture_depth_2d;
@group(0) @binding(2) var distant: texture_depth_2d;

struct Quad {
    @builtin(position) position: vec4f,
}

@vertex fn vs(@builtin(vertex_index) index: u32) -> Quad {
    var out: Quad;
    out.position = vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0);
    return out;
}

@fragment fn fs(in: Quad) -> @location(0) vec4f {
    let d = textureLoad(depth, vec2i(in.position.xy), 0);
    if !depth_empty(d) {
        return vec4f(view_distance(d, p.xy), 0.0, 0.0, 1.0);
    }
    let far = textureLoad(distant, vec2i(in.position.xy), 0);
    if !depth_empty(far) {
        return vec4f(view_distance(far, p.zw), 0.0, 0.0, 1.0);
    }
    return vec4f(1.0e38, 0.0, 0.0, 1.0);
}
";

/// The bindings, the quad and the vertex function of a copy of a picture.
macro_rules! blit_head {
    () => {
        "
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

struct Quad {
    @builtin(position) position: vec4f,
    @location(0) tex: vec2f,
}

@vertex fn vs(@builtin(vertex_index) index: u32) -> Quad {
    var out: Quad;
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index >> 1u) * 4 - 1);
    out.position = vec4f(x, y, 0.0, 1.0);
    out.tex = vec2f(0.5 + 0.5 * x, 0.5 - 0.5 * y);
    return out;
}
"
    };
}

/// The copy of a picture.
pub(super) const BLIT_SHADER: &str = concat!(
    blit_head!(),
    "
@fragment fn fs(in: Quad) -> @location(0) vec4f {
    return textureSampleLevel(source, source_sampler, in.tex, 0.0);
}
"
);

/// The copy of a picture into the scene: [`BLIT_SHADER`] with the store of "mge" (W766), so that
/// a value above 1 of the source does not stay in a float scene. The alpha is 1: that of the scene
/// holds the glow (`glow.rs` of the crate), which [`GLOW_SHADER`] reads.
const STORED_BLIT_SHADER: &str = concat!(
    blit_head!(),
    "
@fragment fn fs(in: Quad) -> @location(0) vec4f {
    return mge_xe_store(vec4f(textureSampleLevel(source, source_sampler, in.tex, 0.0).rgb, 1.0));
}
"
);

/// The full text of [`STORED_BLIT_SHADER`], with the store of "mge".
pub(super) fn stored_blit_source() -> String {
    format!("{STORED_BLIT_SHADER}{}", nirender_wgpu::store_wgsl())
}

/// The copy of a picture with the tone step at the end of a global mode (W766 commit 6):
/// `tone_step` of [`super::tone_curves`] with the curve `TONE_CHOICE`. The step gives values from
/// 0 to 1, as the store of "mge" does.
const TONE_BLIT_SHADER: &str = concat!(
    blit_head!(),
    "
@fragment fn fs(in: Quad) -> @location(0) vec4f {
    let c = textureSampleLevel(source, source_sampler, in.tex, 0.0);
    return vec4f(tone_step(TONE_CHOICE, c.rgb), 1.0);
}
"
);

/// The full text of [`TONE_BLIT_SHADER`] for the curve `choice` (`tone_curve_value` of the
/// renderer: 1 Khronos PBR Neutral, 2 no curve).
pub(super) fn tone_blit_source(choice: f32) -> String {
    format!(
        "const TONE_CHOICE: f32 = {choice:?};\n{TONE_BLIT_SHADER}{}",
        super::tone_curves()
    )
}

/// The light of its own in the picture, for `glowframe`: the colour of `lastshader` times 1 less the
/// alpha of the scene's picture.
const GLOW_SHADER: &str = "
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var scene: texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment fn fs(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let at = vec2i(position.xy);
    let glow = 1.0 - clamp(textureLoad(scene, at, 0).a, 0.0, 1.0);
    return vec4f(textureLoad(picture, at, 0).rgb * glow, 1.0);
}
";

/// The copy of the picture before the chain into `lastshader`: with the store of "mge", or in
/// a global mode (`tone` is the curve) with the tone step at the end.
fn lastshader_source(tone: Option<f32>) -> String {
    tone.map_or_else(stored_blit_source, tone_blit_source)
}

/// The curve of the copy into `lastshader` for a view, from the curve `tone` of a global mode
/// (W766 commit 6). The main view's picture is the final picture: it takes the tone step at the
/// end. A place's picture goes into a rendered texture that the main view can show (a mirror), so
/// it takes the store of "mge", and the main view's end tone tones it once. None in "mge".
fn lastshader_tone(main: bool, tone: Option<f32>) -> Option<f32> {
    tone.filter(|_| main)
}

/// The copies into `lastshader` for the curve `tone` of a global mode: the main view's, and a
/// place's when it differs, which is in a global mode only.
fn lastshader_pipelines(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    tone: Option<f32>,
) -> (wgpu::RenderPipeline, Option<wgpu::RenderPipeline>) {
    let make = |label: &str, main: bool| {
        let source = lastshader_source(lastshader_tone(main, tone));
        full_screen_pipeline(device, label, &source, layout, LASTSHADER_FORMAT)
    };
    (
        make("post lastshader", true),
        (lastshader_tone(false, tone) != lastshader_tone(true, tone)).then(|| make("post lastshader of a place", false)),
    )
}

/// The tone step at the end of the frame in a global mode, for a frame without the post chain
/// and for the picture that a menu keeps (W766 commit 6): the picture of the scene, with its light
/// above 1, toned into a target of the scene's format. With the chain, the copy into `lastshader`
/// tones the picture ([`Post::new`]).
pub(super) struct ToneEnd {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

impl ToneEnd {
    /// The pipeline of the curve `choice` (see [`tone_blit_source`]).
    pub fn new(scene: &SceneView, choice: f32) -> ToneEnd {
        let device = scene.device;
        let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tone step"),
            entries: &[
                texture(
                    0,
                    wgpu::TextureSampleType::Float { filterable: true },
                    wgpu::TextureViewDimension::D2,
                ),
                sampler(1, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let pipeline = full_screen_pipeline(device, "tone step", &tone_blit_source(choice), &layout, scene.target_format);
        let sampler = device.counted_sampler(&wgpu::SamplerDescriptor {
            label: Some("tone step"),
            ..Default::default()
        });
        ToneEnd {
            layout,
            pipeline,
            sampler,
        }
    }

    /// Tones `source` (a picture of the scene's size) into `target`, the whole picture.
    pub fn run(
        &self,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let group = scene.device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tone step"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        let mut pass = full_screen_pass(encoder, target, wgpu::LoadOp::Load);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// A look at a term, for a test: the debug view `post 1` tints the result, `post 2` shows the linear
/// depth over 10000 units as grey.
const DEBUG_BLIT_SHADER: &str = "
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> mode: vec4f;

struct Quad {
    @builtin(position) position: vec4f,
    @location(0) tex: vec2f,
}

@vertex fn vs(@builtin(vertex_index) index: u32) -> Quad {
    var out: Quad;
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index >> 1u) * 4 - 1);
    out.position = vec4f(x, y, 0.0, 1.0);
    out.tex = vec2f(0.5 + 0.5 * x, 0.5 - 0.5 * y);
    return out;
}

@fragment fn fs(in: Quad) -> @location(0) vec4f {
    let c = textureSampleLevel(source, source_sampler, in.tex, 0.0);
    if mode.x == 2.0 {
        return mge_xe_store(vec4f(vec3f(c.r / 10000.0), 1.0));
    }
    return mge_xe_store(vec4f(c.r, 0.5 * c.g, 0.5 * c.b, 1.0));
}
";

/// The full text of [`DEBUG_BLIT_SHADER`], with the store of "mge" (W766).
fn debug_blit_source() -> String {
    format!("{DEBUG_BLIT_SHADER}{}", nirender_wgpu::store_wgsl())
}

/// A pass as it runs: its pipeline, and the scale and the format of its target. The uniform with
/// the size of the target is a view's own ([`PostView::pass_info`]).
struct CompiledPass {
    pipeline: wgpu::RenderPipeline,
    scale: u32,
    half_float: bool,
}

/// The shaders of the chain that a run draws.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ChainPart {
    /// Those that run before the draws that blend over the solid world ([`before_blends`]).
    BeforeBlends,
    /// Those of a finished picture: all, or with `world_done` all but [`ChainPart::BeforeBlends`].
    Picture { world_done: bool },
}

impl ChainPart {
    fn has(self, shader: &Compiled) -> bool {
        self.takes(shader.before_blends)
    }

    fn takes(self, before_blends: bool) -> bool {
        match self {
            ChainPart::BeforeBlends => before_blends,
            ChainPart::Picture { world_done } => !(world_done && before_blends),
        }
    }
}

impl Compiled {
    /// The shader is on and the environment does not leave it out.
    fn runs_in(&self, environment_flags: u32) -> bool {
        self.enabled && self.disable_flags & environment_flags == 0
    }
}

struct Compiled {
    name: String,
    disable_flags: u32,
    /// The place in the chain, from `own_priority` by the order rule.
    priority: i64,
    /// The priority of the shader itself: its category, or what a mod set.
    own_priority: i64,
    /// The number of the shader in the order that the shaders came in.
    sequence: usize,
    /// A mod can turn a shader off.
    enabled: bool,
    no_sun_glare: bool,
    /// The code of the shader reads the depth frame (`depthframe`; the common part only
    /// declares it).
    reads_depth: bool,
    /// The code of the shader reads the lights of the frame (`frame_lights`).
    reads_lights: bool,
    /// The code of the shader calls `surface_normal`: the frame then draws the normals of the game.
    reads_normals: bool,
    /// The code of the shader reads the light that things give of themselves (`glowframe`).
    reads_glow: bool,
    /// The shader runs before the draws that blend over the solid world ([`before_blends`]).
    before_blends: bool,
    /// The shader reads the adaptation point (`requires_hdr`): the measure runs while it is on.
    requires_hdr: bool,
    passes: Vec<CompiledPass>,
    variables: Vec<VariableDef>,
    /// The uniform `modv` of the shader, when it has variables.
    values: Option<wgpu::Buffer>,
    /// Group 1 of the shader: `modv` and its textures.
    group: wgpu::BindGroup,
}

/// A texture of the pool: the scale and the format of its class, and its view.
struct Pooled {
    scale: u32,
    half_float: bool,
    view: wgpu::TextureView,
}

/// What a run of the post chain writes or keeps for one view: the main view's picture, or the
/// picture of a place of the full tier. The chain, its pipelines, layouts, samplers and mod
/// values are shared ([`Post`]); everything below is the view's own, for two reasons. A write
/// with `queue.write_buffer` lands before all commands of the frame (the one-submit rule), so
/// two runs in one frame would read the last write of a shared buffer. A pass loads its target
/// (`LoadOp::Load`), so a pool texture holds the last run's output where a shader discards a
/// pixel, and two views would show each other's.
pub struct PostView {
    /// The size of the picture; the pool and the depth frame start again at a new size.
    size: (u32, u32),
    /// The targets of the passes, by their class, for the size of the picture.
    pool: Vec<Pooled>,
    /// The linear depth of the game.
    depth: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// `lastshader` of the first shader: the picture clamped to 0..1 in [`LASTSHADER_FORMAT`], the
    /// tone step of "mge" (W766 commit 5). The float scene can hold values above 1 (the glows add),
    /// which the 8-bit back buffer of the old build cut.
    lastshader: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// `glowframe`, made for the first shader that reads it.
    glow: Option<wgpu::TextureView>,
    /// The variables of the frame and the terms of the depth frame.
    uniforms: wgpu::Buffer,
    depth_uniform: wgpu::Buffer,
    /// The uniform of the lights of the frame ([`FrameLightInfo`]).
    light_info: wgpu::Buffer,
    /// The uniform of the world around the view ([`AroundValues`]).
    around: wgpu::Buffer,
    /// The uniform with the size of the target of each pass, by the name of the shader and the
    /// number of the pass in it, so that a reload or a reorder of the chain gives a pass no
    /// buffer of another. A buffer is written before its pass in every run.
    infos: std::collections::HashMap<String, Vec<wgpu::Buffer>>,
    /// The groups of the chain, each kept while what it binds stays the same: the depth frame,
    /// the frame, each pass by the name of its shader and its number (as `infos`), the blit, and
    /// the copy of the picture into `lastshader`.
    depth_group: KeptGroup,
    frame_group: KeptGroup,
    pass_groups: std::collections::HashMap<String, Vec<KeptGroup>>,
    blit_group: KeptGroup,
    lastshader_group: KeptGroup,
    glow_group: KeptGroup,
    /// This view measures the adaptation point (the main view); the others read its point.
    owns_hdr: bool,
    hdr: Option<Hdr>,
    /// The main view: its picture is the final picture, which the copy into `lastshader` tones in
    /// a global mode ([`lastshader_tone`]). False for a place.
    main: bool,
}

impl PostView {
    /// The state of the main view, which has the HDR measure.
    pub fn main(device: &wgpu::Device) -> PostView {
        PostView::new(device, true)
    }

    /// The state of a place of the full tier: no measure of its own.
    pub fn place(device: &wgpu::Device) -> PostView {
        PostView::new(device, false)
    }

    /// A state of a place with its textures made for a picture of `size`: it has bytes, as one that
    /// ran the chain has. For the tests of the bytes that the views count.
    #[cfg(test)]
    pub fn place_with_textures(device: &wgpu::Device, size: (u32, u32)) -> PostView {
        let mut view = PostView::new(device, false);
        view.size_textures(device, size);
        view.sized_lastshader(device);
        view
    }

    /// `main`: the state of the main view, which measures the adaptation point and has the final
    /// picture; false for a place.
    fn new(device: &wgpu::Device, main: bool) -> PostView {
        let uniforms = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("post"),
            size: size_of::<Variables>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let depth_uniform = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("post depth"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let light_info = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("post lights"),
            size: size_of::<FrameLightInfo>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let around = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("post world around"),
            size: size_of::<AroundValues>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        PostView {
            size: (0, 0),
            pool: Vec::new(),
            depth: None,
            lastshader: None,
            glow: None,
            uniforms,
            depth_uniform,
            light_info,
            around,
            infos: std::collections::HashMap::new(),
            depth_group: KeptGroup::default(),
            frame_group: KeptGroup::default(),
            pass_groups: std::collections::HashMap::new(),
            blit_group: KeptGroup::default(),
            lastshader_group: KeptGroup::default(),
            glow_group: KeptGroup::default(),
            owns_hdr: main,
            hdr: None,
            main,
        }
    }

    /// The adaptation point that this view measured; `[1; 4]` before the measure exists.
    pub fn hdr_point(&self) -> [f32; 4] {
        self.hdr.as_ref().map_or([1.0; 4], |hdr| hdr.point)
    }

    /// The bytes of GPU memory of the textures of this view: the pool, the depth frame,
    /// `lastshader` and the measure (a texture of 512 x 512 pixels with its levels).
    pub fn bytes(&self) -> u64 {
        self.bytes_at(self.size)
    }

    /// The bytes of GPU memory that the textures of this view would take for a picture of `size`:
    /// the pool classes it has, the depth frame and `lastshader` if it has them, and the measure.
    /// The size rule of the views of their own uses the main view's number at another view's size.
    pub fn bytes_at(&self, size: (u32, u32)) -> u64 {
        let pool: u64 = self
            .pool
            .iter()
            .map(|pooled| {
                u64::from(size.0.div_ceil(pooled.scale).max(1))
                    * u64::from(size.1.div_ceil(pooled.scale).max(1))
                    * if pooled.half_float { 8 } else { 4 }
            })
            .sum();
        let depth = self.depth.as_ref().map_or(0, |_| u64::from(size.0) * u64::from(size.1) * 4);
        let lastshader = self
            .lastshader
            .as_ref()
            .map_or(0, |_| u64::from(size.0) * u64::from(size.1) * 8);
        let glow = self.glow.as_ref().map_or(0, |_| u64::from(size.0) * u64::from(size.1) * 8);
        let hdr = self.hdr.as_ref().map_or(0, |_| 512 * 512 * 4 * 4 / 3);
        pool + depth + lastshader + glow + hdr
    }

    /// A bound for the bytes of the textures of a view of `size` when no view has a pool to count
    /// from: the depth frame, `lastshader`, and three textures of the picture's size at half float.
    pub fn bytes_bound(size: (u32, u32)) -> u64 {
        u64::from(size.0) * u64::from(size.1) * (4 + 8 + 3 * 8)
    }

    /// True when the depth frame and the pool are made for a picture of `size`: a run of the post
    /// chain makes no texture for the depth frame then.
    pub fn has_textures_of(&self, size: (u32, u32)) -> bool {
        self.size == size && self.depth.is_some()
    }

    /// `lastshader` for the size that [`PostView::size_textures`] took: a run on a picture has it.
    fn sized_lastshader(&mut self, device: &wgpu::Device) -> wgpu::TextureView {
        let size = self.size;
        let (_, view) = self.lastshader.get_or_insert_with(|| {
            let texture = make_texture(device, size, LASTSHADER_FORMAT);
            let view = texture.counted_view(&Default::default());
            (texture, view)
        });
        view.clone()
    }

    /// The depth texture for the size of the picture; the pool and `lastshader` start again at a
    /// new size.
    fn size_textures(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.size == size && self.depth.is_some() {
            return;
        }
        self.size = size;
        self.pool.clear();
        self.depth_group = KeptGroup::default();
        self.frame_group = KeptGroup::default();
        self.pass_groups.clear();
        self.blit_group = KeptGroup::default();
        self.lastshader_group = KeptGroup::default();
        self.glow_group = KeptGroup::default();
        let depth = make_texture(device, size, wgpu::TextureFormat::R32Float);
        let view = depth.counted_view(&Default::default());
        self.depth = Some((depth, view));
        self.lastshader = None;
        self.glow = None;
    }

    /// The pool texture for a pass: one of its class that is not in use, or a new one.
    fn pooled(&mut self, device: &wgpu::Device, scale: u32, half_float: bool, in_use: &[usize]) -> usize {
        if let Some(index) = (0..self.pool.len())
            .find(|i| self.pool[*i].scale == scale && self.pool[*i].half_float == half_float && !in_use.contains(i))
        {
            return index;
        }
        let size = (self.size.0.div_ceil(scale).max(1), self.size.1.div_ceil(scale).max(1));
        let format = if half_float {
            wgpu::TextureFormat::Rgba16Float
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let view = make_texture(device, size, format).counted_view(&Default::default());
        self.pool.push(Pooled { scale, half_float, view });
        self.pool.len() - 1
    }

    /// The uniform with the size of the target of pass `number` of the shader `name`.
    fn pass_info(&mut self, device: &wgpu::Device, name: &str, number: usize) -> &wgpu::Buffer {
        if !self.infos.contains_key(name) {
            self.infos.insert(name.to_string(), Vec::new());
        }
        let buffers = self.infos.get_mut(name).expect("the entry was made above");
        while buffers.len() <= number {
            buffers.push(device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some("post pass"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        &buffers[number]
    }
}

pub struct Post {
    /// The shaders of the chain that have a file, and the shaders that a mod loaded, in their
    /// order.
    chain: Vec<Compiled>,
    /// The names that have no shader here, or one that does not compile: said one time. Each has its
    /// number in the order that the shaders came in, for the reload that repairs it.
    failed: Vec<(String, usize)>,
    /// The shaders whose unknown variables were told, one time each.
    told_unknown: Vec<String>,
    /// The result of the last load of each shader, for the file that the game reads.
    pub status: ShaderStatus,
    compiler: Compiler,
    /// The thread that compiles the shaders of the mods ([`Post::compile_in_background`]). Without
    /// it, they compile on the frame thread.
    background: Option<Background>,
    /// The layouts of the groups of the shaders: the frame, the shader, the pass.
    frame_layout: wgpu::BindGroupLayout,
    shader_layout: wgpu::BindGroupLayout,
    pass_layout: wgpu::BindGroupLayout,
    /// The uniform `modv` of a shader without variables.
    no_values: wgpu::Buffer,
    /// The lights of a frame without lights: one light of zeros.
    no_lights: wgpu::Buffer,
    hdr_reaction: f32,
    samplers: [wgpu::Sampler; 6],
    /// The comparison sampler of the shadow map, and the map of a frame without one.
    shadow_sampler: wgpu::Sampler,
    no_shadow_map: std::rc::Rc<wgpu::TextureView>,
    white: wgpu::TextureView,
    /// A black pixel: what a shader reads from a texture that was not found, as from an
    /// unset texture of Direct3D 9.
    black: wgpu::TextureView,
    depth_pipeline: wgpu::RenderPipeline,
    depth_layout: wgpu::BindGroupLayout,
    /// The pass that makes `glowframe` ([`GLOW_SHADER`]).
    glow_pipeline: wgpu::RenderPipeline,
    glow_layout: wgpu::BindGroupLayout,
    /// The copy of the result into the frame, clamped to 0..1 by the store of "mge" in every
    /// mode (W766 commit 5): a last pass in 16-bit floats can give more than 1, and the user
    /// interface of the game blends over the result. The output pass dithers once at the end.
    blit_pipeline: wgpu::RenderPipeline,
    /// The curve of a global mode, which the two copies below hold: [`Post::set_tone`].
    tone: Option<f32>,
    /// The copy of the picture into `lastshader` ([`PostView::lastshader`]), clamped as the blit.
    lastshader_pipeline: wgpu::RenderPipeline,
    /// The copy into `lastshader` of a place, when it differs from the main view's: in a global
    /// mode, with the store of "mge" and no tone step ([`lastshader_tone`]).
    place_lastshader_pipeline: Option<wgpu::RenderPipeline>,
    blit_layout: wgpu::BindGroupLayout,
    /// The term of the debug view `post` (0: off): [`Post::set_debug`].
    debug: f32,
    debug_pipeline: wgpu::RenderPipeline,
    debug_layout: wgpu::BindGroupLayout,
    debug_uniform: wgpu::Buffer,
    waves: wgpu::TextureView,
    /// The sun glare of the game is off: a shader of the chain at the start has
    /// `disableSunglare`.
    pub no_sun_glare: bool,
    /// The number of reloads of each shader that a mod reloaded, as the last state had it.
    reloads: std::collections::HashMap<String, u32>,
    /// The flag of MGE XE for the HDR measure (`mge.render.updateHDR`): off, the measure stops and
    /// the shaders keep its last point, as `evalAdaptHDR` is skipped on Direct3D 9. The measure
    /// itself (`Hdr`) is the state of the main view's [`PostView`]: the player's eye adapts once, and
    /// a view of its own reads the main view's point.
    hdr_on: bool,
    pub shaders_run: u64,
    /// The draw of the factor of the shaders that run before the blends.
    factor_draw: Option<FactorDraw>,
    /// The frames that made the depth frame (a shader of the chain read it).
    pub depth_frames: u64,
}

impl Post {
    /// Makes the chain from the names of the settings. A name is a WGSL file
    /// (`shaders/XEshaders/<name>.wgsl`, see [`Definition::of_file`]), of our package or of a
    /// mod; a name with no file, and a file that does not compile, is reported and skipped. `waves` is the 3D wave texture of the water; `read` gives the
    /// bytes of a file under `Data Files`; `hdr_reaction` is `render.hdr_reaction_time`. `tone`
    /// is the curve of the tone step at the end in a global mode (W766 commit 6), which the copy
    /// into `lastshader` applies; None in "mge".
    pub fn new(
        scene: &SceneView,
        chain: &[String],
        waves: wgpu::TextureView,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
        hdr_reaction: f32,
        tone: Option<f32>,
    ) -> Post {
        let device = scene.device;
        // The groups of the shaders (`COMMON`): 0 the frame, 1 the shader, 2 the pass.
        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let colour = |binding| {
            texture(
                binding,
                wgpu::TextureSampleType::Float { filterable: true },
                wgpu::TextureViewDimension::D2,
            )
        };
        let frame_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post frame"),
            entries: &[
                uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
                texture(
                    1,
                    wgpu::TextureSampleType::Float { filterable: false },
                    wgpu::TextureViewDimension::D2,
                ),
                texture(
                    2,
                    wgpu::TextureSampleType::Float { filterable: true },
                    wgpu::TextureViewDimension::D3,
                ),
                sampler(3, wgpu::SamplerBindingType::NonFiltering),
                sampler(4, wgpu::SamplerBindingType::Filtering),
                sampler(5, wgpu::SamplerBindingType::Filtering),
                sampler(6, wgpu::SamplerBindingType::Filtering),
                sampler(7, wgpu::SamplerBindingType::NonFiltering),
                sampler(8, wgpu::SamplerBindingType::NonFiltering),
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                uniform(10, wgpu::ShaderStages::FRAGMENT),
                // `hdrframe`, the float scene before the tone step (W766 commit 7).
                colour(11),
                // The world around the view ([`Around`]).
                uniform(12, wgpu::ShaderStages::FRAGMENT),
                texture(13, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2Array),
                sampler(14, wgpu::SamplerBindingType::Comparison),
                colour(15),
                texture(
                    16,
                    wgpu::TextureSampleType::Float { filterable: false },
                    wgpu::TextureViewDimension::D2,
                ),
                // `glowframe`.
                colour(17),
            ],
        });
        let mut entries = vec![uniform(0, wgpu::ShaderStages::FRAGMENT)];
        entries.extend((1..=10).map(colour));
        let shader_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post shader"),
            entries: &entries,
        });
        let mut entries = vec![uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)];
        entries.extend((1..=10).map(colour));
        let pass_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post pass"),
            entries: &entries,
        });
        let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post shaders"),
            bind_group_layouts: &[Some(&frame_layout), Some(&shader_layout), Some(&pass_layout)],
            immediate_size: 0,
        });
        let make_sampler = |filter: wgpu::FilterMode, address: wgpu::AddressMode| {
            device.counted_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: address,
                address_mode_v: address,
                address_mode_w: address,
                mag_filter: filter,
                min_filter: filter,
                ..Default::default()
            })
        };
        let samplers = [
            make_sampler(wgpu::FilterMode::Nearest, wgpu::AddressMode::ClampToEdge),
            make_sampler(wgpu::FilterMode::Linear, wgpu::AddressMode::ClampToEdge),
            make_sampler(wgpu::FilterMode::Linear, wgpu::AddressMode::Repeat),
            make_sampler(wgpu::FilterMode::Linear, wgpu::AddressMode::MirrorRepeat),
            make_sampler(wgpu::FilterMode::Nearest, wgpu::AddressMode::Repeat),
            make_sampler(wgpu::FilterMode::Nearest, wgpu::AddressMode::MirrorRepeat),
        ];
        // A white pixel, for a shader without a texture.
        let white = device
            .counted_texture_with_data(
                scene.queue,
                &wgpu::TextureDescriptor {
                    label: Some("post white"),
                    size: wgpu::Extent3d {
                        width: 1,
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
                wgpu::util::TextureDataOrder::MipMajor,
                &[255, 255, 255, 255],
            )
            .counted_view(&Default::default());
        let black = device
            .counted_texture_with_data(
                scene.queue,
                &wgpu::TextureDescriptor {
                    label: Some("post black"),
                    size: wgpu::Extent3d {
                        width: 1,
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
                wgpu::util::TextureDataOrder::MipMajor,
                &[0, 0, 0, 255],
            )
            .counted_view(&Default::default());
        // The linear depth.
        let depth_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post depth"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2),
                texture(2, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2),
            ],
        });
        let depth_pipeline = full_screen_pipeline(
            device,
            "post depth",
            &format!("{}{}", nirender_wgpu::depth::wgsl(), DEPTH_SHADER),
            &depth_layout,
            wgpu::TextureFormat::R32Float,
        );
        let glow_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post glow"),
            entries: &[colour(0), colour(1)],
        });
        let glow_pipeline = full_screen_pipeline(device, "post glow", GLOW_SHADER, &glow_layout, LASTSHADER_FORMAT);
        let blit_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post blit"),
            entries: &[
                texture(
                    0,
                    wgpu::TextureSampleType::Float { filterable: true },
                    wgpu::TextureViewDimension::D2,
                ),
                sampler(1, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let blit_pipeline =
            full_screen_pipeline(device, "post blit", &stored_blit_source(), &blit_layout, scene.target_format);
        let (lastshader_pipeline, place_lastshader_pipeline) = lastshader_pipelines(device, &blit_layout, tone);
        let debug = 0.0f32;
        let debug_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post debug"),
            entries: &[
                texture(
                    0,
                    wgpu::TextureSampleType::Float { filterable: false },
                    wgpu::TextureViewDimension::D2,
                ),
                sampler(1, wgpu::SamplerBindingType::NonFiltering),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let debug_pipeline =
            full_screen_pipeline(device, "post debug", &debug_blit_source(), &debug_layout, scene.target_format);
        let debug_uniform = {
            device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("post debug"),
                contents: bytemuck::cast_slice(&[debug, 0.0, 0.0, 0.0]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        };
        let no_values = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("post no values"),
            size: (MOD_SLOTS * 16) as u64,
            usage: wgpu::BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        let no_lights = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("post no lights"),
            size: size_of::<nirender_wgpu::LightData>() as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let mut post = Post {
            chain: Vec::new(),
            failed: Vec::new(),
            told_unknown: Vec::new(),
            status: ShaderStatus::default(),
            frame_layout,
            shader_layout,
            pass_layout,
            compiler: Compiler {
                device: device.clone(),
                layout: pipeline_layout,
            },
            background: None,
            no_values,
            no_lights,
            hdr_reaction,
            reloads: std::collections::HashMap::new(),
            samplers,
            shadow_sampler: nirender_wgpu::shadow_compare_sampler(device),
            no_shadow_map: nirender_wgpu::no_shadow_map(device, scene.queue),
            white,
            black,
            depth_pipeline,
            depth_layout,
            blit_pipeline,
            tone,
            glow_pipeline,
            glow_layout,
            lastshader_pipeline,
            place_lastshader_pipeline,
            blit_layout,
            debug,
            debug_pipeline,
            debug_layout,
            debug_uniform,
            waves,
            no_sun_glare: false,
            hdr_on: true,
            shaders_run: 0,
            factor_draw: None,
            depth_frames: 0,
        };
        for name in chain {
            post.load(scene, name, read);
        }
        post.order();
        // The sun glare of the game is off when a shader of the chain has
        // `disableSunglare`: MGE XE on Direct3D 9 decides it one time, after it loads the
        // chain (`MWPatches::disableSunglare`). A shader that a mod loads or turns off
        // later does not change it.
        post.no_sun_glare = post.chain.iter().any(|c| c.no_sun_glare);
        println!("post: {} of {} shaders of the chain run", post.chain.len(), chain.len());
        post
    }

    /// Compiles the shader `name` on this thread and puts it at the end of the chain. Returns
    /// false for a shader that does not run ([`Compiler::compile`]); the log tells it one time. The
    /// caller calls `order` after it.
    fn load(&mut self, scene: &SceneView, name: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> bool {
        if self.chain.iter().any(|c| c.name == name) {
            return true;
        }
        if self.has_failed(name) {
            return false;
        }
        let _long = nirender_wgpu::LongStep::begin();
        let made = self.compiler.compile(name, read);
        self.put(scene, name, made)
    }

    /// Puts a shader that compiled at the end of the chain, or notes one that did not: then it
    /// returns false.
    fn put(&mut self, scene: &SceneView, name: &str, made: Result<Made, String>) -> bool {
        let device = scene.device;
        let sequence = self.chain.len() + self.failed.len();
        let Made {
            shader,
            passes,
            textures,
        } = match made {
            Ok(made) => made,
            Err(note) => {
                self.status.note(name, Some(note));
                self.failed.push((name.to_string(), sequence));
                return false;
            }
        };
        self.status.note(name, None);
        // The textures of the shader. One that is not found reads as black, as on Direct3D 9.
        let textures: Vec<wgpu::TextureView> = textures
            .iter()
            .map(|(name, bytes)| {
                match bytes
                    .as_ref()
                    .ok_or_else(|| "no file".to_string())
                    .and_then(|bytes| super::image_texture(scene, name, bytes))
                {
                    Ok(view) => view,
                    Err(problem) => {
                        println!(
                            "post: the texture {name} of the shader {} was not read ({problem}); black",
                            shader.name
                        );
                        self.black.clone()
                    }
                }
            })
            .collect();
        // The variables, with their values before a mod sets them.
        let values = (!shader.variables.is_empty()).then(|| {
            device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("post values"),
                contents: bytemuck::cast_slice(&values_of(&shader.variables, &[])),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            })
        });
        // Group 1 of the shader; it keeps the textures.
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: values.as_ref().unwrap_or(&self.no_values).as_entire_binding(),
        }];
        entries.extend((0..10).map(|i| wgpu::BindGroupEntry {
            binding: i as u32 + 1,
            resource: wgpu::BindingResource::TextureView(textures.get(i).unwrap_or(&self.white)),
        }));
        let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&shader.name),
            layout: &self.shader_layout,
            entries: &entries,
        });
        self.chain.push(Compiled {
            name: shader.name,
            disable_flags: shader.disable_flags,
            priority: shader.priority,
            own_priority: shader.priority,
            sequence,
            enabled: true,
            no_sun_glare: shader.no_sun_glare,
            reads_depth: shader.source.contains("depthframe") || shader.source.contains(NORMAL_FUNCTION),
            reads_lights: shader.source.contains("frame_lights"),
            reads_normals: shader.source.contains(NORMAL_FUNCTION),
            reads_glow: shader.source.contains(GLOW_INPUT),
            before_blends: shader.before_blends
                && !shader.requires_hdr
                && !shader.source.contains(NORMAL_FUNCTION)
                && !shader.source.contains("hdrframe")
                && !shader.source.contains(GLOW_INPUT),
            requires_hdr: shader.requires_hdr,
            passes,
            variables: shader.variables,
            values,
            group,
        });
        true
    }

    /// Puts the shaders in the order of MGE XE (`PostShaders::orderShaders`): by the
    /// category, stable in the order that they came in. The rule is
    /// [`post_header::chain_priorities`], which the GUI also uses for its list.
    fn order(&mut self) {
        self.chain.sort_by_key(|c| c.sequence);
        let own: Vec<i64> = self.chain.iter().map(|c| c.own_priority).collect();
        for (shader, priority) in self.chain.iter_mut().zip(post_header::chain_priorities(&own)) {
            shader.priority = priority;
        }
        self.chain.sort_by_key(|c| c.priority);
        println!(
            "post: the order: {}",
            self.chain
                .iter()
                .map(|c| if c.enabled {
                    c.name.clone()
                } else {
                    format!("{} (off)", c.name)
                })
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    /// Compiles the shaders of the mods on a thread of their own from now on. `read` gives the
    /// files on that thread.
    pub fn compile_in_background(&mut self, read: Reader) {
        self.background = Background::start(self.compiler.clone(), read);
    }

    /// Puts the shaders that the thread made into the chain, and gives their names: the caller
    /// sets their newest state ([`Post::set_state`]) in the same frame. A reloaded shader takes the
    /// place of the old one, which ran until now; one that does not compile takes the old one out.
    pub fn take_made(&mut self, scene: &SceneView) -> Vec<String> {
        let mut names = Vec::new();
        while let Some(Done { name, reloads, made }) = self.background.as_mut().and_then(Background::next) {
            self.reloads.insert(name.clone(), reloads);
            let place = self.take_out(&name);
            self.put(scene, &name, made);
            self.keep_place(&name, place);
            self.order();
            names.push(name);
        }
        names
    }

    /// Takes a shader out of the chain and forgets that it failed, before a new try. Gives its
    /// place among the shaders that came in, also for one that failed.
    fn take_out(&mut self, name: &str) -> Option<usize> {
        if let Some(at) = self.failed.iter().position(|(failed, _)| failed == name) {
            return Some(self.failed.remove(at).1);
        }
        let at = self.chain.iter().position(|c| c.name == name)?;
        Some(self.chain.remove(at).sequence)
    }

    /// Gives a shader the place that [`Post::take_out`] gave. One that failed keeps it too, for the
    /// next try.
    fn keep_place(&mut self, name: &str, place: Option<usize>) {
        let Some(place) = place else {
            return;
        };
        if let Some(shader) = self.chain.iter_mut().find(|c| c.name == name) {
            shader.sequence = place;
        } else if let Some((_, sequence)) = self.failed.iter_mut().find(|(failed, _)| failed == name) {
            *sequence = place;
        }
    }

    /// The shader has no file, or does not compile.
    fn has_failed(&self, name: &str) -> bool {
        self.failed.iter().any(|(failed, _)| failed == name)
    }

    /// Takes the state of a shader that a mod loaded: the shader comes into the chain when
    /// it is not there, and gets its on or off state, its priority and its variables. With the
    /// thread of [`Post::compile_in_background`], the shader comes some frames later
    /// ([`Post::take_made`]).
    pub fn set_state(&mut self, scene: &SceneView, state: &ShaderState, read: &dyn Fn(&str) -> Option<Vec<u8>>) {
        // A mod reloaded the shader: its WGSL file and its textures are read again, as a
        // reload on Direct3D 9 makes the effect again. A shader that did not compile gets a new
        // try. The shader keeps its place among the shaders that came in.
        let reloaded = self.reloads.get(&state.name).copied().unwrap_or(0) != state.reloads;
        let mut known = self.chain.iter().any(|c| c.name == state.name);
        let failed = self.has_failed(&state.name);
        if let Some(background) = self.background.as_mut() {
            if reloaded || !(known || failed) {
                background.ask(&state.name, state.reloads);
            }
            // The old shader of a reload runs until the new one is there.
        } else {
            let mut place = None;
            if reloaded {
                self.reloads.insert(state.name.clone(), state.reloads);
                place = self.take_out(&state.name);
                known = false;
                println!("post: {}: reloaded by a mod", state.name);
            }
            let there = known || self.load(scene, &state.name, read);
            self.keep_place(&state.name, place);
            if !there {
                return;
            }
        }
        let Some(shader) = self.chain.iter_mut().find(|c| c.name == state.name) else {
            return;
        };
        let reorder = !known
            || shader.enabled != state.enabled
            || state.priority.is_some_and(|priority| priority != shader.own_priority);
        shader.enabled = state.enabled;
        if let Some(priority) = state.priority {
            shader.own_priority = priority;
        }
        if let Some(buffer) = shader.values.as_ref() {
            scene
                .queue
                .write_buffer(buffer, 0, bytemuck::cast_slice(&values_of(&shader.variables, &state.values)));
        }
        if !self.told_unknown.contains(&state.name) {
            let unknown: Vec<&str> = state
                .values
                .iter()
                .map(|(name, _, _)| name.as_str())
                .filter(|name| !shader.variables.iter().any(|v| v.name == *name))
                .collect();
            if !unknown.is_empty() {
                self.told_unknown.push(state.name.clone());
                println!(
                    "post: {}: a mod sets variables that the shader does not have here: {}",
                    state.name,
                    unknown.join(", ")
                );
            }
        }
        if reorder {
            self.order();
        }
    }

    /// The HDR flag and the reaction speed of the settings record of MGE XE.
    pub fn set_hdr(&mut self, on: bool, reaction: f32) {
        self.hdr_on = on;
        self.hdr_reaction = reaction;
    }

    /// The term of the debug view `post` (0: off). The uniform is written only when the term
    /// changes; the write lands before the frame's one submit.
    pub fn set_debug(&mut self, scene: &SceneView, term: f32) {
        if term != self.debug {
            self.debug = term;
            scene
                .queue
                .write_buffer(&self.debug_uniform, 0, bytemuck::cast_slice(&[term, 0.0, 0.0, 0.0]));
        }
    }

    /// Takes the curve of the tone step at the end (`tone` of [`Post::new`]) when the settings
    /// changed it.
    pub fn set_tone(&mut self, device: &wgpu::Device, tone: Option<f32>) {
        if tone != self.tone {
            self.tone = tone;
            (self.lastshader_pipeline, self.place_lastshader_pipeline) =
                lastshader_pipelines(device, &self.blit_layout, tone);
        }
    }

    /// No shader is on.
    pub fn is_empty(&self) -> bool {
        !self.chain.iter().any(|c| c.enabled)
    }

    /// The names of the shaders of the chain, in the order that they run.
    #[cfg(test)]
    pub fn names(&self) -> Vec<&str> {
        self.chain.iter().map(|c| c.name.as_str()).collect()
    }

    /// A shader that is on reads the adaptation point: the frame measures the picture.
    pub fn needs_hdr(&self) -> bool {
        self.chain.iter().any(|c| c.enabled && c.requires_hdr)
    }

    /// A shader that is on reads the lights of the frame: the frame asks the renderer for them.
    pub fn reads_lights(&self) -> bool {
        self.chain.iter().any(|c| c.enabled && c.reads_lights)
    }

    /// A shader that runs in a frame with these flags calls `surface_normal`: the frame asks the
    /// renderer for the normals of the game.
    pub fn reads_normals(&self, environment_flags: u32) -> bool {
        self.chain.iter().any(|c| c.runs_in(environment_flags) && c.reads_normals)
    }

    /// Runs the chain on the picture and writes the result into `target`. `view` is the state of
    /// the view whose picture it is: everything that a run writes is in it, so that two runs in
    /// one frame (the main view and a picture) do not write the same buffer (the one-submit
    /// rule). `main_point` is the adaptation point of the main view, which a view without a
    /// measure of its own reads. `distant` has the depth terms of the projection of the distant
    /// stage (`nirender_wgpu::depth::terms`), when its depth is a part of the depth frame. `around`
    /// is the world around this view. With `world_done`, the shaders of [`Post::run_before_blends`]
    /// ran in this picture and stay out.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        &mut self,
        view: &mut PostView,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        variables: &Variables,
        environment_flags: u32,
        distant: Option<[f32; 2]>,
        main_point: [f32; 4],
        around: Around,
        world_done: bool,
    ) -> Result<(), nirender_wgpu::pass_report::Skip> {
        let part = ChainPart::Picture { world_done };
        let picture = scene.picture.ok_or("no copy of the picture")?;
        let depth = scene.depth.ok_or("no copy of the depth")?;
        if self.is_empty() {
            return Err("the chain has no shader");
        }
        let device = scene.device;
        view.size_textures(device, scene.target_size);
        // The picture clamped to 0..1 into `lastshader`, the tone step of "mge" (W766 commit 5), or
        // in a global mode the main view's picture toned by the tone step at the end (commit 6;
        // a place keeps the clamp, `lastshader_tone`). The measure and the first shader read it, as
        // they read the 8-bit picture before.
        let lastshader = view.sized_lastshader(device);
        {
            let stamps = scene.commands.stamps();
            let at = stamps.begin(
                encoder,
                "post: the picture into lastshader",
                nirender_wgpu::stamps::StampKind::Detail,
            );
            let group = view.lastshader_group.get(
                device,
                &wgpu::BindGroupDescriptor {
                    label: Some("post lastshader"),
                    layout: &self.blit_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(picture),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.samplers[0]),
                        },
                    ],
                },
            );
            let mut pass = full_screen_pass(encoder, &lastshader, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            let pipeline = match (&self.place_lastshader_pipeline, view.main) {
                (Some(place), false) => place,
                _ => &self.lastshader_pipeline,
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            stamps.end(encoder, at);
        }
        // `hdrframe`: the scene's copy of the picture, before the tone step (W766 commit 7).
        let hdrframe = picture;
        let picture = &lastshader;
        let glowframe = self.make_glow(view, scene, encoder, (picture, hdrframe), environment_flags);
        // The adaptation point of the frame, from the picture before the chain: the main view
        // measures it, a view of its own reads the main view's.
        let mut variables = *variables;
        if !view.owns_hdr {
            if self.needs_hdr() {
                variables.hdr = main_point;
            }
        } else if self.needs_hdr() {
            let hdr = view.hdr.get_or_insert_with(|| Hdr::new(device, &self.blit_layout));
            hdr.reaction = self.hdr_reaction.clamp(0.01, 30.0);
            variables.hdr = if self.hdr_on {
                hdr.frame(
                    device,
                    encoder,
                    picture,
                    &self.blit_layout,
                    &self.samplers[1],
                    environment_flags,
                    variables.sunvec[3],
                )
            } else {
                hdr.point
            };
        }
        let last = self.draw_chain(
            view,
            scene,
            encoder,
            (picture, hdrframe, depth, glowframe.as_ref()),
            &variables,
            environment_flags,
            distant,
            around,
            part,
        );
        let depth_view = &view.depth.as_ref().unwrap().1.clone();
        // A look at a term, for a test.
        if self.debug > 0.0 {
            let source = if self.debug == 2.0 {
                depth_view
            } else {
                // With no shader that ran in this frame, the picture before the chain.
                last.map_or(picture, |at| &view.pool[at].view)
            };
            let group = nirender_wgpu::gpu::frame_group(
                device,
                &wgpu::BindGroupDescriptor {
                    label: Some("post debug"),
                    layout: &self.debug_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(source),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.samplers[0]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: self.debug_uniform.as_entire_binding(),
                        },
                    ],
                },
            );
            let mut pass = full_screen_pass(encoder, target, wgpu::LoadOp::Load);
            pass.set_pipeline(&self.debug_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
            return Ok(());
        }
        // The result into the picture of the frame. With no shader that ran, the picture is as it
        // was, but the main view of a global mode still needs the tone step that `lastshader` has.
        let toned = lastshader_tone(view.main, self.tone).is_some();
        if let Some(result) = last.map(|index| &view.pool[index].view).or(toned.then_some(picture)) {
            let group = view.blit_group.get(
                device,
                &wgpu::BindGroupDescriptor {
                    label: Some("post blit"),
                    layout: &self.blit_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(result),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.samplers[0]),
                        },
                    ],
                },
            );
            let mut pass = full_screen_pass(encoder, target, wgpu::LoadOp::Load);
            pass.set_pipeline(&self.blit_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        Ok(())
    }

    /// Makes `glowframe` when a shader that runs in this frame reads it. `reads`: `lastshader` and the
    /// picture of the scene, whose alpha holds the glow. A place draws into a texture, whose alpha is
    /// that of the texture: it has no `glowframe`.
    fn make_glow(
        &self,
        view: &mut PostView,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        reads: (&wgpu::TextureView, &wgpu::TextureView),
        environment_flags: u32,
    ) -> Option<wgpu::TextureView> {
        if !view.main || !self.chain.iter().any(|c| c.runs_in(environment_flags) && c.reads_glow) {
            return None;
        }
        let device = scene.device;
        let size = view.size;
        let target = view
            .glow
            .get_or_insert_with(|| make_texture(device, size, LASTSHADER_FORMAT).counted_view(&Default::default()))
            .clone();
        let stamps = scene.commands.stamps();
        let at = stamps.begin(encoder, "post: the glow frame", nirender_wgpu::stamps::StampKind::Detail);
        let entry = |binding, texture| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(texture),
        };
        let group = view.glow_group.get(
            device,
            &wgpu::BindGroupDescriptor {
                label: Some("post glow"),
                layout: &self.glow_layout,
                entries: &[entry(0, reads.0), entry(1, reads.1)],
            },
        );
        let mut pass = full_screen_pass(encoder, &target, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
        pass.set_pipeline(&self.glow_pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        stamps.end(encoder, at);
        Some(target)
    }

    /// The shaders of `part` of the chain, on `picture`: the uniforms of the view, the depth frame
    /// when one of them reads it, and their passes. The place in the pool of the last one's
    /// output, or [`None`] when no shader ran. `reads`: the picture, `hdrframe`, the depth, and `glowframe`
    /// when a shader reads it.
    #[allow(clippy::too_many_arguments)]
    fn draw_chain(
        &mut self,
        view: &mut PostView,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        reads: (
            &wgpu::TextureView,
            &wgpu::TextureView,
            &wgpu::TextureView,
            Option<&wgpu::TextureView>,
        ),
        variables: &Variables,
        environment_flags: u32,
        distant: Option<[f32; 2]>,
        around: Around,
        part: ChainPart,
    ) -> Option<usize> {
        let device = scene.device;
        let (picture, hdrframe, depth, glowframe) = reads;
        scene.queue.write_buffer(&view.uniforms, 0, bytemuck::bytes_of(variables));
        let eye = [variables.eyepos[0], variables.eyepos[1], variables.eyepos[2]];
        let light_info = FrameLightInfo::of(scene.lights.as_ref(), eye);
        scene.queue.write_buffer(&view.light_info, 0, bytemuck::bytes_of(&light_info));
        scene
            .queue
            .write_buffer(&view.around, 0, bytemuck::bytes_of(&around.values()));
        let lights = scene
            .lights
            .as_ref()
            .filter(|l| l.count > 0)
            .map_or(&self.no_lights, |l| l.lights);
        // The linear depth of the game.
        // Without a depth of the distant stage, the depth of the game stands in for it:
        // it is 1 where the first read was 1.
        let (distant_depth, distant) = match (scene.before_depth, distant) {
            (Some(view), Some(numbers)) => (view, numbers),
            _ => (depth, [0.0, 0.0]),
        };
        scene.queue.write_buffer(
            &view.depth_uniform,
            0,
            bytemuck::cast_slice(&[nirender_wgpu::depth::terms(&scene.projection), distant].concat()),
        );
        let depth_view = &view.depth.as_ref().unwrap().1.clone();
        // The depth frame only when a shader of the chain of this frame reads it, or the
        // look at it is on.
        let reads_depth = self.debug == 2.0
            || self
                .chain
                .iter()
                .any(|c| c.runs_in(environment_flags) && part.has(c) && c.reads_depth);
        if reads_depth {
            self.depth_frames += 1;
            let stamps = scene.commands.stamps();
            let at = stamps.begin(encoder, "post: the depth frame", nirender_wgpu::stamps::StampKind::Detail);
            let group = view.depth_group.get(
                device,
                &wgpu::BindGroupDescriptor {
                    label: Some("post depth"),
                    layout: &self.depth_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: view.depth_uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(depth),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(distant_depth),
                        },
                    ],
                },
            );
            let mut pass = full_screen_pass(encoder, depth_view, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_pipeline(&self.depth_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            stamps.end(encoder, at);
        }
        // The chain. `last` is the pool texture that holds the input of the shader: `None` is
        // the picture. The passes of a shader each get a texture of their class that is not
        // the input and not an earlier pass of the shader (`pass0` to `pass7` read those).
        let mut last: Option<usize> = None;
        let frame_group = view.frame_group.get(
            device,
            &wgpu::BindGroupDescriptor {
                label: Some("post frame"),
                layout: &self.frame_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: view.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(depth_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&self.waves),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[1]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[2]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[3]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[4]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[5]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: lights.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 10,
                        resource: view.light_info.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 11,
                        resource: wgpu::BindingResource::TextureView(hdrframe),
                    },
                    wgpu::BindGroupEntry {
                        binding: 12,
                        resource: view.around.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 13,
                        resource: wgpu::BindingResource::TextureView(
                            around.shadow.map_or(&self.no_shadow_map, |(map, _)| map),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 14,
                        resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 15,
                        resource: wgpu::BindingResource::TextureView(around.land.map_or(&self.black, |land| &land.view)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 16,
                        resource: wgpu::BindingResource::TextureView(scene.normals.unwrap_or(&self.black)),
                    },
                    wgpu::BindGroupEntry {
                        binding: 17,
                        resource: wgpu::BindingResource::TextureView(glowframe.unwrap_or(&self.black)),
                    },
                ],
            },
        );
        let chain = std::mem::take(&mut self.chain);
        for compiled in chain.iter().filter(|compiled| part.has(compiled)) {
            // The GPU time of each shader, with `MGE_XE_GPU_TIME=1`, its passes in the census, and
            // its note in the pass report: one name for each. A shader is noted in a frame whose
            // chain runs, so a frame without the chain shows no shader as unknown.
            let shader_name = nirender_wgpu::stamps::name(&compiled.name);
            nirender_wgpu::pass_report::on_request(&[shader_name]);
            if !compiled.enabled {
                nirender_wgpu::pass_report::note_skipped(shader_name, "the shader is off");
                continue;
            }
            if compiled.disable_flags & environment_flags != 0 {
                nirender_wgpu::pass_report::note_skipped(shader_name, "its flags leave it out in this environment");
                continue;
            }
            nirender_wgpu::pass_report::note_ran(shader_name);
            self.shaders_run += 1;
            let stamps = scene.commands.stamps();
            let at = if stamps.on() {
                stamps.begin(encoder, shader_name, nirender_wgpu::stamps::StampKind::Detail)
            } else {
                nirender_wgpu::stamps::Stamp::NONE
            };
            let mut in_use: Vec<usize> = last.into_iter().collect();
            let mut targets: Vec<usize> = Vec::with_capacity(compiled.passes.len());
            for (number, pass) in compiled.passes.iter().enumerate() {
                let sink = view.pooled(device, pass.scale, pass.half_float, &in_use);
                in_use.push(sink);
                let size = (
                    view.size.0.div_ceil(pass.scale).max(1) as f32,
                    view.size.1.div_ceil(pass.scale).max(1) as f32,
                );
                let info = view.pass_info(device, &compiled.name, number).clone();
                scene
                    .queue
                    .write_buffer(&info, 0, bytemuck::cast_slice(&[size.0, size.1, 1.0 / size.0, 1.0 / size.1]));
                let lastshader_view = match last {
                    Some(index) => &view.pool[index].view,
                    None => picture,
                };
                let lastpass_view = match targets.last() {
                    Some(index) => &view.pool[*index].view,
                    None => lastshader_view,
                };
                let earlier = |i: usize| targets.get(i).map_or(&self.white, |index| &view.pool[*index].view);
                let mut entries = vec![
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: info.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(lastshader_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(lastpass_view),
                    },
                ];
                entries.extend((0..8).map(|i| wgpu::BindGroupEntry {
                    binding: i as u32 + 3,
                    resource: wgpu::BindingResource::TextureView(earlier(i)),
                }));
                // The group of this pass of this shader, by the name and the number, as its info.
                if !view.pass_groups.contains_key(compiled.name.as_str()) {
                    view.pass_groups.insert(compiled.name.clone(), Vec::new());
                }
                let kept = view
                    .pass_groups
                    .get_mut(compiled.name.as_str())
                    .expect("the entry was made above");
                if kept.len() <= number {
                    kept.resize_with(number + 1, KeptGroup::default);
                }
                let pass_group = kept[number].get(
                    device,
                    &wgpu::BindGroupDescriptor {
                        label: Some(&compiled.name),
                        layout: &self.pass_layout,
                        entries: &entries,
                    },
                );
                // A pass keeps what the texture held where it discards a pixel.
                let mut render = full_screen_pass(encoder, &view.pool[sink].view, wgpu::LoadOp::Load);
                render.set_pipeline(&pass.pipeline);
                render.set_bind_group(0, &frame_group, &[]);
                render.set_bind_group(1, &compiled.group, &[]);
                render.set_bind_group(2, &pass_group, &[]);
                render.draw(0..3, 0..1);
                drop(render);
                targets.push(sink);
            }
            stamps.end(encoder, at);
            // The output of the last pass is the input of the next shader.
            last = targets.last().copied();
        }
        self.chain = chain;
        last
    }
}

/// The format of `lastshader` of the first shader ([`PostView::lastshader`]) in every mode (W766
/// commit 5): the chain sees no 8-bit step before it.
const LASTSHADER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// A texture that a pass draws into and a shader reads.
fn make_texture(device: &wgpu::Device, size: (u32, u32), format: wgpu::TextureFormat) -> wgpu::Texture {
    device.counted_texture(&wgpu::TextureDescriptor {
        label: Some("post"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn texture(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
    dimension: wgpu::TextureViewDimension,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: dimension,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler(binding: u32, kind: wgpu::SamplerBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(kind),
        count: None,
    }
}

pub(super) fn full_screen_pipeline(
    device: &wgpu::Device,
    label: &str,
    source: &str,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let _long = nirender_wgpu::LongStep::begin();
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
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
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

/// A pass that covers `target`.
pub(super) fn full_screen_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("post"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

#[cfg(test)]
mod pack_tests;
#[cfg(test)]
mod shader_tests;
#[cfg(test)]
mod tests;
