//! The distant lights of the wgpu renderer: the light sources beyond the cells that the game has
//! loaded, from `distantland\lights.data` of the generator. The file has a block of sources for
//! the exterior and one for each interior that behaves like an exterior; a frame takes the block
//! of its cell (`lamp_grid::lamp_block_key`), the glows and the lamps' light the same one (W630).
//!
//! - The points of light (the code's "glows"): a compute pass chooses the sources of the frame's
//!   block with a mesh that are in the view, from the start of the game's blend (512 units before
//!   its far plane, `super::blend`) to the draw distance, and writes them into a list. Each
//!   point is a small disc that faces the camera, added to the picture, with the colour of the
//!   light and a paler core. A point fades in over the blend, as the game's lamp goes into the
//!   distant land, and is whole from the far plane. The main view draws the list two times:
//!   the points at and past the far plane before the world, against the depth of the land
//!   ([`GlowPart::PastTheGame`]); the points in the blend after the blend, against the depth of
//!   the game, over the game's lamp ([`GlowPart::InTheBlend`]). Two limits \[I\]: in the blend,
//!   the depth of the game still holds what the blend fades out, so a point behind a wall that
//!   is half faded is hidden whole; a view of its own draws all points before its world
//!   ([`GlowPart::All`]), so the game's lamp covers those in the blend. The generator puts a
//!   lamp at its light (the model's AttachLight node), as the engine does. A point stands in
//!   for a lamp's glass where the glass
//!   is too small to see: it shows only where the lamp's glowing part (the glow radius of its
//!   record in the lights file) is under 2 pixels across, and it is whole from 1 pixel. A point
//!   has a least size on the screen; it is dimmer then. It shows in the dark
//!   ([`super::lamp_grid::point_darkness`]), not under water, and the fog takes it as it takes
//!   the land. A point is steady; the light of a lamp that flickers or pulses moves on the
//!   ground ([`super::lamp_grid`]). The rules and numbers are those of the Worldspaces fork
//!   (the page `distant-lights-from-fork-2026-11-12.md`, section 2.6).
//! - The smoke: grey columns over the fires and the smoke effects far away. A compute pass
//!   chooses the smoke sources of the frame's block in the view over the same distances; each
//!   column has six puffs, quads that face the camera, each in its own place of a cycle of 17 to
//!   25 s of the simulation's time: it rises, drifts with the wind, grows, and fades in and out.
//!   A puff is blended over the picture, lit by the sun and the ambient light
//!   ([`smoke_ash`]), and the fog takes it as it takes the land. A column fades in over the
//!   blend by its source's distance, so the game's own smoke is used near, and the draws take
//!   it in the parts of the points, after the points ([`GlowPart`]). The smoke shows at day and
//!   at night, not under water. The rules and numbers are those of the fork (the page, section
//!   2.7); the tunables `lights.smoke.*` change four of them.
//! - The lamps of each block go to [`super::lamp_grid`], which makes the list and the grid of the
//!   light that the lamps give the distant land and statics.

use nirender_wgpu::objects::Create;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nirender_wgpu::pass_report::Skip;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use super::lamp_grid::{FileLamps, NO_RECORD, SourceLamp};
use super::layer::Layer;
use distantland::mge_xe::lights::{
    EXTERIOR_KEY, Key, LIGHT_LAMP_SIZE, LIGHT_SMOKE_SIZE, LIGHTS_FILE_NAME, LightBlock, SmokeSource, key, parse_lights,
};
use nirender_wgpu::SceneView;
use nirender_wgpu::wgpu;

/// The values of a source in the list of the glows: two rows of four numbers.
const GLOW_WORDS: u64 = 8;

/// The blend of the glows: they add their colour to the picture, One with One. The clamp of the float scene
/// reads it before their draws (W766).
const GLOW_BLEND: wgpu::BlendState = {
    let add = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    // The alpha of the scene holds 1 less the glow: a point raises the glow by its brightness.
    let raise = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState {
        color: add,
        alpha: raise,
    }
};

/// The blend of the smoke: wgpu's alpha blend over the picture.
const SMOKE_BLEND: wgpu::BlendState = wgpu::BlendState::ALPHA_BLENDING;

/// What the file has.
struct LightsFile {
    /// The sources of every block, one block after the other, as the file has them, 32 bytes
    /// each: the layout of `Source` of the shader.
    sources: Vec<u8>,
    source_count: u32,
    /// The place of each block's sources in `sources`, by the key of the block.
    ranges: BTreeMap<Key, SourceRange>,
    /// The smoke sources of every block, as `sources`: 16 bytes each, the layout of `Source` of
    /// the smoke's cull shader.
    smoke: Vec<u8>,
    smoke_count: u32,
    smoke_ranges: BTreeMap<Key, SourceRange>,
    /// The lamps of each block, for their light on the distant land and statics.
    lamps: BTreeMap<Key, Arc<FileLamps>>,
    /// The smoke sources of the exterior, for the layer of a save.
    exterior_smoke: Vec<SmokeSource>,
}

/// The sources of one block in the buffer of every block's sources: the first and their number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SourceRange {
    pub first: u32,
    pub count: u32,
}

/// The sources of the blocks, each block's bytes after the one before, and the place of each
/// block. A block without a source has no place.
fn join_sources(blocks: impl Iterator<Item = (Key, Vec<u8>, u32)>) -> (Vec<u8>, BTreeMap<Key, SourceRange>) {
    let mut bytes = Vec::new();
    let mut ranges = BTreeMap::new();
    let mut first = 0;
    for (key, block_bytes, count) in blocks {
        if count == 0 {
            continue;
        }
        bytes.extend_from_slice(&block_bytes);
        ranges.insert(key, SourceRange { first, count });
        first += count;
    }
    (bytes, ranges)
}

/// The lamps of a block with the values that their light and their points take.
fn source_lamps(block: &LightBlock) -> Vec<SourceLamp> {
    let lamp = |lamp: &distantland::mge_xe::lights::Lamp| SourceLamp {
        position: lamp.position,
        radius: lamp.radius,
        color: lamp.color,
        flags: lamp.flags,
        record: lamp.record,
        has_mesh: lamp.has_mesh,
        glow_radius: block
            .records
            .get(lamp.record as usize)
            .map_or(0.0, |record| record.glow_radius),
    };
    block.lamps.iter().map(lamp).collect()
}

/// The sources of the points of light, as `Source` of the cull shader has them: 32 bytes for
/// each lamp.
pub fn point_sources(lamps: &[SourceLamp]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(lamps.len() * LIGHT_LAMP_SIZE);
    for lamp in lamps {
        bytes.extend_from_slice(bytemuck::bytes_of(&lamp.position));
        bytes.extend_from_slice(&lamp.radius.to_le_bytes());
        bytes.extend_from_slice(&lamp.color);
        bytes.push(if lamp.has_mesh { 255 } else { 0 });
        bytes.extend_from_slice(&lamp.flags.to_le_bytes());
        bytes.extend_from_slice(&lamp.record.to_le_bytes());
        bytes.extend_from_slice(&lamp.glow_radius.to_le_bytes());
    }
    bytes
}

/// Reads `lights.data` through the formats crate, which checks each count and length against
/// the file's end and gives the reason of a refusal. The glows, the smoke and the lamps are those
/// of every block, each in the coordinates of its world space: the exterior's, and those of each
/// interior that behaves like an exterior (W630).
fn read(path: &Path) -> Result<LightsFile, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let lights = parse_lights(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    let (sources, ranges) = join_sources(lights.blocks.iter().map(|block| {
        (
            block.key.clone(),
            point_sources(&source_lamps(block)),
            block.lamps.len() as u32,
        )
    }));
    let (smoke, smoke_ranges) = join_sources(
        lights
            .blocks
            .iter()
            .map(|block| (block.key.clone(), block.smoke_bytes(), block.smoke.len() as u32)),
    );
    let exterior_smoke = lights.block(&EXTERIOR_KEY).map_or_else(Vec::new, |block| block.smoke.clone());
    Ok(LightsFile {
        exterior_smoke,
        source_count: ranges.values().map(|range| range.count).sum(),
        sources,
        ranges,
        smoke_count: smoke_ranges.values().map(|range| range.count).sum(),
        smoke,
        smoke_ranges,
        lamps: lights
            .blocks
            .iter()
            .filter(|block| !block.lamps.is_empty())
            .map(|block| {
                let lamps = FileLamps {
                    lamps: source_lamps(block),
                    record_ids: block.records.iter().map(|record| record.id.clone()).collect(),
                };
                (block.key.clone(), Arc::new(lamps))
            })
            .collect(),
    })
}

/// How far the light of a lamp can be from the place of its reference: the light node of a model.
const LIGHT_NODE_REACH: f32 = 256.0;

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum::<f32>().sqrt()
}

/// The lamps of the exterior with the layer of the save: without the lamp of each light that the layer hides,
/// which is the nearest one of its record, and with the lights that it adds.
fn layered_lamps(file: &FileLamps, layer: &Layer) -> FileLamps {
    let mut lamps = file.lamps.clone();
    for hidden in &layer.lamps {
        let id = key(&hidden.id);
        let nearest = (0..lamps.len())
            .filter(|&at| file.record_ids.get(lamps[at].record as usize) == Some(&id))
            .map(|at| (distance(lamps[at].position, hidden.at), at))
            .filter(|(distance, _)| *distance <= LIGHT_NODE_REACH)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, at)) = nearest {
            lamps.remove(at);
        }
    }
    lamps.extend(
        layer
            .lights
            .iter()
            .filter(|light| light.radius > 0.0)
            .map(|light| SourceLamp {
                position: light.at,
                radius: light.radius,
                color: light.color.map(|value| value.round() as u8),
                flags: light.flags,
                record: NO_RECORD,
                has_mesh: true,
                glow_radius: 0.0,
            }),
    );
    FileLamps {
        lamps,
        record_ids: file.record_ids.clone(),
    }
}

/// The bytes of the smoke sources of the exterior with the layer of the save. The smoke of a
/// reference is at its place.
fn layered_smoke(file: &[SmokeSource], layer: &Layer) -> Vec<u8> {
    let hidden = |source: &&SmokeSource| layer.lamps.iter().any(|lamp| distance(lamp.at, source.position) < 1.0);
    let own = file.iter().filter(|source| !hidden(source)).copied();
    let added = layer.smoke.iter().map(|smoke| SmokeSource {
        position: smoke.at,
        strength: smoke.strength,
    });
    own.chain(added)
        .flat_map(|source| {
            let [x, y, z] = source.position;
            [x, y, z, source.strength].map(f32::to_le_bytes)
        })
        .flatten()
        .collect()
}

const CULL_SHADER: &str = "
struct Cull {
    planes: array<vec4f, 6>,
    eye: vec4f,
    // x: where a glow starts (the start of the game's blend), y: where it is whole (the game's
    // far plane), z: the draw distance, w: not used.
    range: vec4f,
    // x: the sources of the cell's block, y: the first of them in `sources`.
    counts: vec4u,
}
struct Source {
    position: vec3f,
    radius: f32,
    color: u32,
    // The flags of the light record; the point is steady and does not read them.
    flags: u32,
    record: u32,
    // The radius of the glowing parts of the record's model; 0 when not known.
    glow_radius: f32,
}
@group(0) @binding(0) var<uniform> c: Cull;
@group(0) @binding(1) var<storage, read> sources: array<Source>;
@group(0) @binding(2) var<storage, read_write> glows: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> args: array<atomic<u32>, 4>;

@compute @workgroup_size(256)
fn cull(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if i >= c.counts.x {
        return;
    }
    let s = sources[c.counts.y + i];
    let color = unpack4x8unorm(s.color);
    // A light without a mesh has nothing that glows.
    if color.w < 0.5 {
        return;
    }
    let distance = length(s.position - c.eye.xyz);
    if distance < c.range.x || distance > c.range.z {
        return;
    }
    for (var k = 0u; k < 6u; k++) {
        let p = c.planes[k];
        if dot(p.xyz, s.position) + p.w < -s.radius {
            return;
        }
    }
    // The point is steady: the lamp's light on the ground moves (the page, section 2.4).
    let strength = smoothstep(c.range.x, c.range.y, distance);
    let slot = atomicAdd(&args[1], 1u);
    glows[slot * 2u] = vec4f(s.position, s.glow_radius);
    glows[slot * 2u + 1u] = vec4f(color.rgb, strength);
}
";

/// The points of light in a view: after the view group (`view::wgsl`). The
/// rules and numbers are those of the Worldspaces fork's `XE Distant Lights.fx` (the page,
/// section 2.6).
const GLOW_SHADER: &str = "
struct Glow {
    // x: the view range of the game.
    range: vec4f,
    // x: the size of a point across in units, y: the strength, z: the least size across in
    // pixels, w: the size across in pixels of a lamp's glowing part from which no point shows.
    point: vec4f,
    // x, y: the size of the picture; z: the pixels of one unit at a distance of one unit.
    screen: vec4f,
}
@group(1) @binding(0) var<uniform> g: Glow;
@group(1) @binding(1) var<storage, read> glows: array<vec4f>;

struct Out {
    @builtin(position) position: vec4f,
    @location(0) corner: vec2f,
    @location(1) color: vec3f,
    // How much the point shows: the brightness of white at its core.
    @location(2) shown: f32,
}

// All the points: a view of its own draws them before its world.
@vertex fn vs(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Out {
    return point(vertex, instance, 0.0);
}

// The points at and past the game's far plane: the main view draws them before the world,
// against the depth of the land.
@vertex fn vs_past(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Out {
    return point(vertex, instance, 1.0);
}

// The points before the game's far plane, in its blend: the main view draws them after the
// blend, against the depth of the game.
@vertex fn vs_blend(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Out {
    return point(vertex, instance, -1.0);
}

// The point of the glow `instance`. `side` is the side of the game's far plane (g.range.x) that
// the draw keeps: 1 at and past it, -1 before it, 0 both.
fn point(vertex: u32, instance: u32, side: f32) -> Out {
    let corners = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    // xyz: the lamp, w: the glow radius of its record; rgb: its colour, w: the fade in over the
    // blend.
    let place = glows[instance * 2u];
    let look = glows[instance * 2u + 1u];
    let past = length(place.xyz - u.eye.xyz) >= g.range.x;
    let on_side = side == 0.0 || (side > 0.0) == past;
    // Drawn 48 units nearer to the eye than the lamp, so that the lamp's own mesh does not
    // hide it.
    let to_lamp = place.xyz - u.eye.xyz;
    let centre = place.xyz - to_lamp / max(length(to_lamp), 1.0) * 48.0;
    var clip = clip_of(centre);
    let pixels_of_a_unit = g.screen.z / max(clip.w, 1.0);
    // Where the lamp's glowing part is large enough to see, the lamp shows as itself: no point
    // from g.point.w pixels across, a whole point from half of it. A glow radius of 0 has a
    // point at every distance.
    var shown = 1.0;
    if place.w > 0.0 {
        let glass = 2.0 * place.w * pixels_of_a_unit;
        shown = clamp(2.0 - 2.0 * glass / g.point.w, 0.0, 1.0);
    }
    // Never under the least size; a point drawn larger than it is gives the light of its size.
    let wanted = g.point.x * pixels_of_a_unit;
    let pixels = max(wanted, g.point.z);
    shown *= wanted / pixels * look.w * g.point.y * fog_left(length(place.xyz - u.eye.xyz), g.range.x);
    // Nothing to show, or a point of the other draw: the quad is collapsed.
    let kept = select(0.0, 1.0, shown > 0.002 && on_side);
    let corner = corners[vertex];
    var out: Out;
    out.position = vec4f(clip.xy + corner * kept * pixels / g.screen.xy * clip.w, clip.zw);
    out.corner = corner;
    out.color = look.rgb * shown;
    out.shown = shown;
    return out;
}

// A small bright point, as lamp glass or a flame looks from far: a disc with a soft rim and a
// paler core, no glow around it.
@fragment fn fs(in: Out) -> @location(0) vec4f {
    let r = length(in.corner);
    if r >= 1.0 {
        discard;
    }
    let disc = clamp((1.0 - r) * 4.0, 0.0, 1.0);
    let core = clamp(1.0 - r * 2.2, 0.0, 1.0);
    let color = in.color + (vec3f(in.shown) - in.color) * 0.6 * core;
    let light = color * disc * (0.75 + 0.5 * core);
    return mge_xe_store(vec4f(light, max(light.r, max(light.g, light.b))));
}
";

/// The choice of the smoke columns in view: the sources of the frame's block from the start of
/// the game's blend to the draw distance, each with its seed and its fade in. A kept column adds
/// [`SMOKE_PUFFS`] instances to the draw.
const SMOKE_CULL_SHADER: &str = "
struct Cull {
    planes: array<vec4f, 6>,
    eye: vec4f,
    // x: where a column starts (the start of the game's blend), y: where it is whole (the game's
    // far plane), z: the draw distance, w: the radius of a sphere about the source that holds
    // the whole column.
    range: vec4f,
    // x: the sources of the cell's block, y: the first of them in `sources`.
    counts: vec4u,
}
struct Source {
    position: vec3f,
    // 1 for a smoke effect, 0.5 for a fire.
    strength: f32,
}
@group(0) @binding(0) var<uniform> c: Cull;
@group(0) @binding(1) var<storage, read> sources: array<Source>;
@group(0) @binding(2) var<storage, read_write> columns: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> args: array<atomic<u32>, 4>;
// The puffs of a column: the pipeline's constant `SMOKE_PUFFS`.
override PUFFS: u32;

// The seed of a column, from its place: `hash` of the fork's distantlights.cpp, so that each
// column keeps its own cycle and drift.
fn seed(x: f32, y: f32) -> u32 {
    var h = (bitcast<u32>(i32(x)) * 73856093u) ^ (bitcast<u32>(i32(y)) * 19349663u);
    h ^= h >> 13u;
    h *= 0x5bd1e995u;
    return h ^ (h >> 15u);
}

@compute @workgroup_size(256)
fn cull(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if i >= c.counts.x {
        return;
    }
    let s = sources[c.counts.y + i];
    let distance = length(s.position - c.eye.xyz);
    if distance < c.range.x || distance > c.range.z {
        return;
    }
    for (var k = 0u; k < 6u; k++) {
        let p = c.planes[k];
        if dot(p.xyz, s.position) + p.w < -c.range.w {
            return;
        }
    }
    let h = seed(s.position.x, s.position.y);
    let slot = atomicAdd(&args[1], PUFFS) / PUFFS;
    columns[slot * 2u] = vec4f(s.position, s.strength);
    // The seed's three bytes, as the fork's vertex colour; the fade in by the source's distance,
    // as a point's, so that the game's own smoke is used near.
    let bytes = vec3f(f32(h & 255u), f32((h >> 8u) & 255u), f32((h >> 16u) & 255u)) / 255.0;
    columns[slot * 2u + 1u] = vec4f(bytes, smoothstep(c.range.x, c.range.y, distance));
}
";

/// The smoke over the fires and the smoke effects far away: after the view group
/// (`view::wgsl`). A puff is a quad that faces the camera; each column has
/// [`SMOKE_PUFFS`] puffs, each in its own place of a cycle of 17 to 25 s: it rises, drifts with
/// the wind, grows, and fades in and out. Grey, lit by the sun and the ambient light. The rules
/// and numbers are those of the Worldspaces fork's `XE Distant Lights.fx`, `SmokeVS` and
/// `SmokePS` (the page, section 2.7).
const SMOKE_SHADER: &str = "
struct Smoke {
    // x: the view range of the game, y: the time of the simulation in seconds, z: the largest
    // opacity of a puff, w: the rise of a column of strength 1.
    range: vec4f,
    // xy: the wind, z: the drift with the wind at its most, w: the half width of a puff at the
    // end of its cycle.
    wind: vec4f,
    // x, y: the scale of the view's x and y in the clip (the projection's first two diagonal
    // values); z: the puffs of a column.
    clip: vec4f,
    // rgb: the colour of the smoke in the light of the frame.
    ash: vec4f,
}
@group(1) @binding(0) var<uniform> s: Smoke;
@group(1) @binding(1) var<storage, read> columns: array<vec4f>;

struct Out {
    @builtin(position) position: vec4f,
    @location(0) corner: vec2f,
    @location(1) color: vec3f,
    @location(2) alpha: f32,
}

// All the puffs: a view of its own draws them before its world.
@vertex fn vs(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Out {
    return puff(vertex, instance, 0.0);
}

// The puffs of the columns at and past the game's far plane: the main view draws them before
// the world, against the depth of the land.
@vertex fn vs_past(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Out {
    return puff(vertex, instance, 1.0);
}

// The puffs of the columns before the game's far plane, in its blend: the main view draws them
// after the blend, against the depth of the game.
@vertex fn vs_blend(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Out {
    return puff(vertex, instance, -1.0);
}

// The puff `instance`: the column `instance / puffs`, its puff `instance % puffs`. `side` is the
// side of the game's far plane that the draw keeps, by the distance of the column's source, so
// that a column is in one draw: 1 at and past it, -1 before it, 0 both.
fn puff(vertex: u32, instance: u32, side: f32) -> Out {
    let corners = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    let puffs = u32(s.clip.z);
    let column = instance / puffs;
    let number = f32(instance % puffs);
    // xyz: the source, w: its strength; rgb: its seed, w: its fade in over the blend.
    let place = columns[column * 2u];
    let seed = columns[column * 2u + 1u];
    let strength = place.w;
    let past = length(place.xyz - u.eye.xyz) >= s.range.x;
    let on_side = side == 0.0 || (side > 0.0) == past;
    // The cycle: 0.05 turns in a second, from 0.8 to 1.2 times that by the seed.
    let phase = fract(s.range.y * 0.05 * (0.8 + 0.4 * seed.g) + seed.r + number / s.clip.z);
    // The wind's way, up to s.wind.z units over the cycle at a wind of 10, and up to 40 units
    // by the seed.
    let wind = length(s.wind.xy);
    let drift = (s.wind.xy / max(wind, 0.001) * s.wind.z * clamp(wind / 10.0, 0.0, 1.0) + (seed.gb - 0.5) * 80.0) * phase;
    let centre = place.xyz + vec3f(drift, 40.0 + phase * s.range.w * strength);
    let alpha = sin(phase * 3.14159265) * s.range.z * strength * seed.w * fog_left(length(centre - u.eye.xyz), s.range.x);
    // The half width: from a fifth of the end to the end, smaller for a weak column.
    let size = mix(s.wind.w * 0.2, s.wind.w, phase) * (0.5 + 0.5 * strength);
    // Nothing to show, or a puff of the other draw: the quad is collapsed.
    let kept = select(0.0, 1.0, alpha > 0.003 && on_side);
    let corner = corners[vertex];
    var clip = clip_of(centre);
    clip = vec4f(clip.xy + corner * kept * size * s.clip.xy, clip.zw);
    // In the blend, the far plane of the view is the game's. A puff that drifts past it keeps
    // its depth at that plane: the clip would take the whole puff away in one frame. Right for
    // both depth conventions.
    if side < 0.0 {
        clip.z = min(max(clip.z, 0.0), clip.w);
    }
    var out: Out;
    out.position = clip;
    out.corner = corner;
    out.color = s.ash.rgb;
    out.alpha = alpha;
    return out;
}

// A soft round puff, a little ragged so that no two puffs look alike.
@fragment fn fs(in: Out) -> @location(0) vec4f {
    var puff = clamp(1.0 - dot(in.corner, in.corner), 0.0, 1.0);
    puff *= puff;
    puff *= 0.75 + 0.25 * sin(in.corner.x * 5.1 + in.corner.y * 3.7 + s.range.y * 0.7);
    return mge_xe_store(vec4f(in.color, in.alpha * puff));
}
";

/// The puffs of one smoke column: the runtime's six, as the fork has them.
const SMOKE_PUFFS: u32 = 6;

/// The arguments of the draw before the cull: six corners for each sprite, and no sprites. The
/// cull adds the sprites to `instance_count`.
const SPRITE_ARGS: wgpu::util::DrawIndirectArgs = wgpu::util::DrawIndirectArgs {
    vertex_count: 6,
    instance_count: 0,
    first_vertex: 0,
    first_instance: 0,
};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CullUniforms {
    planes: [[f32; 4]; 6],
    eye: [f32; 4],
    range: [f32; 4],
    counts: [u32; 4],
}

/// The shader of the glows: the view group, [`GLOW_SHADER`] and the store that
/// keeps the values above 1 in a global tone mode (`nirender_wgpu::store_keeping_wgsl`, W766
/// commit 6; the store of "mge" in "mge"): a glow is a light.
pub(super) fn glow_source() -> String {
    format!("{}{GLOW_SHADER}{}", super::view::wgsl(), nirender_wgpu::store_keeping_wgsl())
}

/// The shader of the smoke: the view group, [`SMOKE_SHADER`] and the store that
/// keeps the values above 1 in a global tone mode (`nirender_wgpu::store_keeping_wgsl`, W766
/// commit 6): the smoke is lit by the sun and the ambient light, as the other lit draws.
pub(super) fn smoke_source() -> String {
    format!("{}{SMOKE_SHADER}{}", super::view::wgsl(), nirender_wgpu::store_keeping_wgsl())
}

/// Group 1 of the glows: `Glow` of [`GLOW_SHADER`].
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlowUniforms {
    range: [f32; 4],
    point: [f32; 4],
    screen: [f32; 4],
}

/// The values of a frame for the glows. Those of the view (the matrix, the fog) are in the
/// view group of the main view.
pub struct GlowFrame {
    /// The camera, and the view range of the game in w.
    pub eye: [f32; 4],
    pub planes: [[f32; 4]; 6],
    /// Where a glow starts and where it is whole: [`fade_band`].
    pub fade: [f32; 2],
    pub draw_distance: f32,
    /// The size of the picture, and the pixels of one unit at a distance of one unit.
    pub screen: [f32; 3],
    /// The point: its size across in world units, its strength (with the darkness in it), its
    /// least size across in pixels, and the size across in pixels of a lamp's glowing part from
    /// which no point shows.
    pub point: [f32; 4],
}

/// Group 1 of the smoke: `Smoke` of [`SMOKE_SHADER`].
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SmokeUniforms {
    range: [f32; 4],
    wind: [f32; 4],
    clip: [f32; 4],
    ash: [f32; 4],
}

/// The values of a frame for the smoke. Those of the view (the matrix, the fog) are in the view
/// group of the view.
pub struct SmokeFrame {
    /// The camera, and the view range of the game in w.
    pub eye: [f32; 4],
    pub planes: [[f32; 4]; 6],
    /// Where a column starts and where it is whole, by its source's distance: [`fade_band`].
    pub fade: [f32; 2],
    pub draw_distance: f32,
    /// The time of the simulation of the game, in seconds: the cycle of the puffs stops with it.
    pub time: f32,
    /// The wind of the environment record (the smooth wind of the game side).
    pub wind: [f32; 2],
    /// The projection's scale of the view's x and of its y (its first two diagonal values).
    pub clip: [f32; 2],
    /// The colour of the smoke in the light of the frame: [`smoke_ash`].
    pub ash: [f32; 3],
    /// The largest opacity of a puff, the rise of a column of strength 1, the size across of a
    /// puff at its end, and the drift with the wind at its most (the tunables `lights.smoke.*`).
    pub opacity: f32,
    pub rise: f32,
    pub size: f32,
    pub drift: f32,
}

impl SmokeFrame {
    /// The radius of a sphere about a source that holds its whole column, for the cull: the start
    /// 40 units up, the rise, the drift with the wind and by the seed (up to 40 units on each of x
    /// and y, so less than 60), and the half width of a puff at its end.
    fn reach(&self) -> f32 {
        40.0 + self.rise + self.drift + 60.0 + self.size * 0.5
    }

    fn uniforms(&self) -> SmokeUniforms {
        SmokeUniforms {
            range: [self.eye[3], self.time, self.opacity, self.rise],
            wind: [self.wind[0], self.wind[1], self.drift, self.size * 0.5],
            clip: [self.clip[0], self.clip[1], SMOKE_PUFFS as f32, 0.0],
            ash: [self.ash[0], self.ash[1], self.ash[2], 0.0],
        }
    }
}

/// The colour of the smoke from the light of a frame: grey ash in half of the sun's light (its
/// colour times its visibility) and the ambient light, as the fork's `SmokeVS`.
pub fn smoke_ash(sun_color: [f32; 3], sun_vis: f32, ambient: [f32; 3]) -> [f32; 3] {
    const GREY: [f32; 3] = [0.42, 0.40, 0.38];
    std::array::from_fn(|i| (sun_color[i] * sun_vis * 0.5 + ambient[i]) * GREY[i])
}

/// The buffers of one choice of glows and its draw: the main view's, and one for each view of
/// its own of a frame (the writes of a frame land before all its commands, so no two views can
/// share them).
struct GlowSet {
    cull_group: wgpu::BindGroup,
    cull_uniforms: wgpu::Buffer,
    args: wgpu::Buffer,
    /// Group 1 of the draw: the values of the glows ([`GlowUniforms`]) and the list.
    draw_group: wgpu::BindGroup,
    values: wgpu::Buffer,
    /// The bytes of the set's buffers on the GPU.
    bytes: u64,
}

/// Which of the chosen points a draw puts in the picture. The game's far plane is the view range
/// of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlowPart {
    /// The points at and past the game's far plane: the main view, before the world.
    PastTheGame,
    /// The points before the game's far plane, in its blend: the main view, after the blend.
    InTheBlend,
    /// All points: a view of its own, before its world.
    All,
}

/// What a set of sprites draws: the points of light, or the smoke. Each kind has its shaders,
/// its values, its blend and the labels of its GPU objects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Points,
    Smoke,
}

/// The labels of the GPU objects of a kind.
struct Labels {
    list: &'static str,
    args: &'static str,
    cull: &'static str,
    values: &'static str,
    sources: &'static str,
    /// The stamp of the cull in the GPU time.
    stamp: &'static str,
}

impl Kind {
    /// Both kinds, in the order in which they draw: the smoke goes over the points.
    pub const ALL: [Kind; 2] = [Kind::Points, Kind::Smoke];

    fn labels(self) -> Labels {
        match self {
            Kind::Points => Labels {
                list: "distant lights, the glows of a frame",
                args: "distant lights, the draw",
                cull: "distant lights, cull",
                values: "distant lights, glows",
                sources: "distant lights, the sources",
                stamp: "distant lights: the glow cull",
            },
            Kind::Smoke => Labels {
                list: "distant lights, the smoke of a frame",
                args: "distant lights, the smoke draw",
                cull: "distant lights, smoke cull",
                values: "distant lights, smoke",
                sources: "distant lights, the smoke sources",
                stamp: "distant lights: the smoke cull",
            },
        }
    }

    /// The bytes of a source.
    fn source_size(self) -> usize {
        match self {
            Kind::Points => LIGHT_LAMP_SIZE,
            Kind::Smoke => LIGHT_SMOKE_SIZE,
        }
    }

    /// The bytes of the values of a draw: group 1, binding 0.
    fn values_size(self) -> usize {
        match self {
            Kind::Points => size_of::<GlowUniforms>(),
            Kind::Smoke => size_of::<SmokeUniforms>(),
        }
    }

    fn cull_source(self) -> &'static str {
        match self {
            Kind::Points => CULL_SHADER,
            Kind::Smoke => SMOKE_CULL_SHADER,
        }
    }

    /// The override constants of the cull shader: the smoke's `PUFFS`.
    fn cull_constants(self) -> &'static [(&'static str, f64)] {
        match self {
            Kind::Points => &[],
            Kind::Smoke => &[("PUFFS", SMOKE_PUFFS as f64)],
        }
    }

    fn draw_source(self) -> String {
        match self {
            Kind::Points => glow_source(),
            Kind::Smoke => smoke_source(),
        }
    }

    /// The points are added to the picture; the smoke is blended over it.
    pub fn blend(self) -> wgpu::BlendState {
        match self {
            Kind::Points => GLOW_BLEND,
            Kind::Smoke => SMOKE_BLEND,
        }
    }
}

/// The sprites of one kind: the sources of every block, the cull, the draws and the sets.
struct Sprites {
    kind: Kind,
    cull: wgpu::ComputePipeline,
    /// The draws of the main view, in the pass of the game: [`GlowPart::PastTheGame`] and
    /// [`GlowPart::InTheBlend`].
    draw_past: wgpu::RenderPipeline,
    draw_blend: wgpu::RenderPipeline,
    /// [`GlowPart::All`] with the samples of the game's pass, and with one sample (a view of its
    /// own into a rendered texture).
    draw_all: wgpu::RenderPipeline,
    draw_picture: wgpu::RenderPipeline,
    /// The samples of the game's pass.
    samples: u32,
    /// The sources of every block, and the layouts that a set takes its groups from.
    source_buffer: wgpu::Buffer,
    cull_layout: wgpu::BindGroupLayout,
    draw_layout: wgpu::BindGroupLayout,
    /// Set 0 is the main view's; the next ones are made at the first use of a view of its own,
    /// and are `None` while they are not made (or after they were freed).
    sets: Vec<Option<GlowSet>>,
    /// The most sources of one block: the room of a set's list, as a frame culls one block.
    sources: u32,
    /// The place of each block's sources in `source_buffer`.
    ranges: BTreeMap<Key, SourceRange>,
    /// The sources that the place of each block has room for.
    rooms: BTreeMap<Key, u32>,
}

/// The bytes of the buffers of one set of `kind` for `sources` sources.
fn set_bytes(sources: u32, kind: Kind) -> u64 {
    u64::from(sources.max(1)) * GLOW_WORDS * 4 + 16 + (size_of::<CullUniforms>() + kind.values_size()) as u64
}

impl Sprites {
    /// The buffers of one set for `sources` sources, with the groups that read them.
    fn make_set(&self, device: &wgpu::Device) -> GlowSet {
        let labels = self.kind.labels();
        let list_bytes = u64::from(self.sources.max(1)) * GLOW_WORDS * 4;
        let list = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some(labels.list),
            size: list_bytes,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let args = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some(labels.args),
            size: size_of::<wgpu::util::DrawIndirectArgs>() as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_buffer = |label: &str, size: usize| {
            device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let cull_uniforms = uniform_buffer(labels.cull, size_of::<CullUniforms>());
        let values = uniform_buffer(labels.values, self.kind.values_size());
        let cull_group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(labels.cull),
            layout: &self.cull_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: cull_uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.source_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: list.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: args.as_entire_binding(),
                },
            ],
        });
        let draw_group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(labels.values),
            layout: &self.draw_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: values.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: list.as_entire_binding(),
                },
            ],
        });
        GlowSet {
            cull_group,
            cull_uniforms,
            args,
            draw_group,
            values,
            bytes: set_bytes(self.sources, self.kind),
        }
    }

    /// Gives the block `block` other sources. When there are more than its place has room for, the
    /// block moves behind the others in a larger buffer.
    fn set_sources(&mut self, device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue, block: &Key, sources: &[u8]) {
        let size = self.kind.source_size();
        let count = (sources.len() / size) as u32;
        let room = self.rooms.get(block).copied().unwrap_or(0);
        if count > room {
            let end = self.source_buffer.size();
            let room = count.next_power_of_two();
            let larger = device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some(self.kind.labels().sources),
                size: end + u64::from(room) * size as u64,
                usage: self.source_buffer.usage(),
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some(self.kind.labels().sources),
            });
            encoder.copy_buffer_to_buffer(&self.source_buffer, 0, &larger, 0, end);
            nirender_wgpu::gpu::submit(queue, [encoder.finish()]);
            self.source_buffer = larger;
            let first = (end / size as u64) as u32;
            self.ranges.insert(block.clone(), SourceRange { first, count });
            self.rooms.insert(block.clone(), room);
            // The sets name the buffer, and their lists have room for the largest block.
            self.sources = self.sources.max(room);
            for set in 0..self.sets.len() {
                if self.sets[set].is_some() {
                    self.sets[set] = Some(self.make_set(device));
                }
            }
        }
        let Some(range) = self.ranges.get_mut(block) else { return };
        range.count = count;
        queue.write_buffer(&self.source_buffer, u64::from(range.first) * size as u64, sources);
    }

    /// Makes the buffers of the set `set` when they are not there. Returns the bytes that this
    /// call made.
    fn ensure_set(&mut self, device: &wgpu::Device, set: usize) -> u64 {
        if self.sets.len() <= set {
            self.sets.resize_with(set + 1, || None);
        }
        if self.sets[set].is_some() {
            return 0;
        }
        let buffers = self.make_set(device);
        let bytes = buffers.bytes;
        self.sets[set] = Some(buffers);
        bytes
    }

    fn has_set(&self, set: usize) -> bool {
        self.sets.get(set).is_some_and(Option::is_some)
    }

    /// Chooses the sprites of the frame among the sources of `block` with the cull's values
    /// `cull` (its counts are set here) and the draw's `values`, in a command buffer of its own
    /// before the frame. Answers why it chose nothing: no buffers for `set`, or no sources in
    /// the block.
    fn prepare(
        &self,
        scene: &SceneView,
        mut cull: CullUniforms,
        values: &[u8],
        set: usize,
        block: &Key,
    ) -> Result<(), Skip> {
        let buffers = self.sets.get(set).and_then(Option::as_ref).ok_or(NO_SET)?;
        // Six corners for each sprite; the cull adds the sprites. Written before the block's
        // check, so that the draw of a block without sources draws none, not the sprites of an
        // earlier frame.
        scene.queue.write_buffer(&buffers.args, 0, SPRITE_ARGS.as_bytes());
        let range = self.ranges.get(block).ok_or(NO_BLOCK)?;
        cull.counts = [range.count, range.first, 0, 0];
        scene.queue.write_buffer(&buffers.cull_uniforms, 0, bytemuck::bytes_of(&cull));
        scene.queue.write_buffer(&buffers.values, 0, values);
        let labels = self.kind.labels();
        let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some(labels.cull),
        });
        let at = scene
            .commands
            .stamps()
            .begin(&mut encoder, labels.stamp, nirender_wgpu::stamps::StampKind::Before);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(labels.cull),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.cull);
            pass.set_bind_group(0, &buffers.cull_group, &[]);
            pass.dispatch_workgroups(range.count.div_ceil(256), 1, 1);
        }
        scene.commands.stamps().end(&mut encoder, at);
        scene.commands.defer(encoder.finish());
        Ok(())
    }

    /// Draws the `part` of the sprites chosen in `prepare`, as [`DistantLights::draw`].
    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'static>,
        view: &wgpu::BindGroup,
        set: usize,
        samples: u32,
        part: GlowPart,
    ) -> Result<(), Skip> {
        let buffers = self.sets.get(set).and_then(Option::as_ref).ok_or(NO_SET)?;
        pass.set_pipeline(match part {
            GlowPart::PastTheGame => &self.draw_past,
            GlowPart::InTheBlend => &self.draw_blend,
            GlowPart::All if samples == self.samples => &self.draw_all,
            GlowPart::All => &self.draw_picture,
        });
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &buffers.draw_group, &[]);
        pass.draw_indirect(&buffers.args, 0);
        Ok(())
    }
}

/// The values of the sprites of a kind for a view.
pub enum SpriteFrame {
    Points(GlowFrame),
    Smoke(SmokeFrame),
}

pub struct DistantLights {
    loading: Option<Receiver<Result<LightsFile, String>>>,
    /// The points of light, once the file is read.
    glows: Option<Sprites>,
    /// The smoke, once the file is read.
    smoke: Option<Sprites>,
    /// The lamps of the file's blocks, once the file is read, with the layer of the save.
    file_lamps: Option<BTreeMap<Key, Arc<FileLamps>>>,
    /// The lamps and the smoke of the exterior without the layer of the save.
    exterior: (Arc<FileLamps>, Vec<SmokeSource>),
    /// The layer of the loaded save, and whether the lamps and the smoke still wait for it.
    layer: Layer,
    layer_waits: bool,
}

impl DistantLights {
    /// Lights with the glows of `sources` sources made as the first frame makes them, with the
    /// main view's set: for the tests of the views of their own.
    #[cfg(test)]
    pub fn with_glows(scene: &SceneView, view_layout: &wgpu::BindGroupLayout, sources: u32) -> DistantLights {
        let ranges = BTreeMap::from([(
            distantland::mge_xe::lights::EXTERIOR_KEY,
            SourceRange {
                first: 0,
                count: sources,
            },
        )]);
        let bytes = vec![0; sources as usize * LIGHT_LAMP_SIZE];
        DistantLights {
            loading: None,
            glows: Some(make_sprites(scene, Kind::Points, &bytes, &ranges, view_layout)),
            smoke: None,
            file_lamps: None,
            exterior: Default::default(),
            layer: Layer::default(),
            layer_waits: false,
        }
    }

    /// Starts the read of `<folder>\lights.data`.
    pub fn start(folder: &Path) -> DistantLights {
        let path: PathBuf = folder.join(LIGHTS_FILE_NAME);
        let (sender, receiver) = channel();
        thread::spawn(move || {
            let _ = sender.send(read(&path));
        });
        DistantLights {
            loading: Some(receiver),
            glows: None,
            smoke: None,
            file_lamps: None,
            exterior: Default::default(),
            layer: Layer::default(),
            layer_waits: false,
        }
    }

    /// The layer of the loaded save: its lights and smoke, and the lights that it hides. It counts
    /// from the next [`DistantLights::poll`] on, or from the one that takes the file.
    pub fn set_layer(&mut self, layer: &Layer) {
        self.layer = layer.clone();
        self.layer_waits = true;
    }

    /// Puts a new layer into the lamps and the smoke of the exterior. True when there was one.
    fn apply_layer(&mut self, scene: &SceneView) -> bool {
        let Some(lamps) = self.file_lamps.as_mut().filter(|_| self.layer_waits) else {
            return false;
        };
        self.layer_waits = false;
        let (file_lamps, file_smoke) = &self.exterior;
        lamps.insert(EXTERIOR_KEY, Arc::new(layered_lamps(file_lamps, &self.layer)));
        if let Some(smoke) = self.smoke.as_mut() {
            let sources = layered_smoke(file_smoke, &self.layer);
            smoke.set_sources(scene.device, scene.queue, &EXTERIOR_KEY, &sources);
        }
        true
    }

    /// The answer of the thread that reads the file, once it is there. A thread that ended
    /// without an answer (a panic) is a failed read, not a read still to come.
    fn take_file(&mut self, synchronous: bool) -> Option<Result<LightsFile, String>> {
        let receiver = self.loading.as_ref()?;
        let answer = if synchronous {
            receiver.recv().map_err(|_| TryRecvError::Disconnected)
        } else {
            receiver.try_recv()
        };
        match answer {
            Ok(result) => {
                self.loading = None;
                Some(result)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.loading = None;
                Some(Err("the thread that reads the file ended without an answer".to_string()))
            }
        }
    }

    /// Takes the file when it has been read: the glows, whose pipeline takes the view group of
    /// `view_layout`, and the lamps ([`DistantLights::file_lamps`]); then a new layer of the save.
    /// True when the lamps are others than before.
    pub fn poll(&mut self, scene: &SceneView, view_layout: &wgpu::BindGroupLayout, synchronous: bool) -> bool {
        let Some(result) = self.take_file(synchronous) else {
            return self.apply_layer(scene);
        };
        let file = match result {
            Ok(file) => file,
            Err(problem) => {
                println!("distant lights: none ({problem})");
                return false;
            }
        };
        println!(
            "distant lights: {} light sources in {} blocks",
            file.source_count,
            file.ranges.len()
        );
        println!(
            "distant lights: {} smoke sources in {} blocks",
            file.smoke_count,
            file.smoke_ranges.len()
        );
        // Both, also for a file without one of them: a save can add lights and smoke.
        self.glows = Some(super::timed("the distant lights' pipeline", || {
            make_sprites(scene, Kind::Points, &file.sources, &file.ranges, view_layout)
        }));
        self.smoke = Some(super::timed("the distant smoke's pipeline", || {
            make_sprites(scene, Kind::Smoke, &file.smoke, &file.smoke_ranges, view_layout)
        }));
        let lamps = file.lamps.get(&EXTERIOR_KEY).cloned().unwrap_or_default();
        self.exterior = (lamps, file.exterior_smoke);
        self.file_lamps = Some(file.lamps);
        self.apply_layer(scene);
        true
    }

    /// Makes the draws again after a change of the tone mode; the sources and the sets stay.
    pub fn reload_pipelines(&mut self, scene: &SceneView, view_layout: &wgpu::BindGroupLayout) {
        for sprites in self.glows.iter_mut().chain(self.smoke.iter_mut()) {
            [sprites.draw_past, sprites.draw_blend, sprites.draw_all, sprites.draw_picture] =
                draw_pipelines(scene, sprites.kind, view_layout, &sprites.draw_layout);
        }
    }

    /// Takes the points of the block `block` with the values of the game's light records
    /// ([`super::lamp_grid::MadeLamps::points`]): the points of the same lamps as the light on the
    /// ground (audit C3). A record takes lamps away, and the layer of a save can add some.
    pub fn set_points(&mut self, device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue, block: &Key, points: &[u8]) {
        if let Some(glows) = self.glows.as_mut() {
            glows.set_sources(device, queue, block, points);
        }
    }

    /// The lamps of the file's blocks, by the key of the block; [`None`] until the file is read.
    pub fn file_lamps(&self) -> Option<&BTreeMap<Key, Arc<FileLamps>>> {
        self.file_lamps.as_ref()
    }

    /// The kinds that the file has: the points, the smoke, or both.
    fn kinds(&self) -> impl Iterator<Item = &Sprites> {
        self.glows.iter().chain(self.smoke.iter())
    }

    /// Makes the buffers of the set `set` (0 is the main view's, made with the sprites) for the
    /// points and for the smoke: a view of its own, which a frame without them does not pay for.
    /// Returns the bytes that this call made, 0 when the set was there or the file has neither.
    pub fn ensure_set(&mut self, device: &wgpu::Device, set: usize) -> u64 {
        let points = self.glows.as_mut().map_or(0, |glows| glows.ensure_set(device, set));
        let smoke = self.smoke.as_mut().map_or(0, |smoke| smoke.ensure_set(device, set));
        points + smoke
    }

    /// Frees the buffers of the set `set` of a view of its own.
    pub fn release_set(&mut self, set: usize) {
        for sprites in self.glows.iter_mut().chain(self.smoke.iter_mut()) {
            if let Some(buffers) = sprites.sets.get_mut(set) {
                *buffers = None;
            }
        }
    }

    /// The bytes that a new set takes, the points' and the smoke's; 0 with neither.
    pub fn next_set_bytes(&self) -> u64 {
        self.kinds().map(|sprites| set_bytes(sprites.sources, sprites.kind)).sum()
    }

    /// The bytes of the sets of the views of their own that exist (all sets but the main view's).
    pub fn views_bytes(&self) -> u64 {
        self.kinds()
            .map(|sprites| sprites.sets.iter().skip(1).flatten().map(|set| set.bytes).sum::<u64>())
            .sum()
    }

    /// True when the set `set` has its buffers, for each kind that the file has.
    pub fn has_set(&self, set: usize) -> bool {
        self.has_sprites() && self.kinds().all(|sprites| sprites.has_set(set))
    }

    /// True when the file has smoke sources in `block`.
    pub fn has_smoke_in(&self, block: &Key) -> bool {
        self.smoke
            .as_ref()
            .and_then(|smoke| smoke.ranges.get(block))
            .is_some_and(|range| range.count > 0)
    }

    /// True when the file has glows or smoke: a view of its own can have a set.
    pub fn has_sprites(&self) -> bool {
        self.glows.is_some() || self.smoke.is_some()
    }

    /// The sprites of `kind`, or why the file has none.
    fn sprites(&self, kind: Kind) -> Result<&Sprites, Skip> {
        match kind {
            Kind::Points => self.glows.as_ref().ok_or(NO_GLOWS),
            Kind::Smoke => self.smoke.as_ref().ok_or(NO_SMOKE),
        }
    }

    /// Chooses the sprites of the frame's kind among the sources of `block`, the block of the
    /// cell ([`super::lamp_grid::lamp_block_key`]), in a command buffer of its own before the
    /// frame. `set` is the main view's (0) or a view of its own's, which
    /// [`DistantLights::ensure_set`] made. Answers why it chose nothing: no sprites of the kind,
    /// no buffers for `set`, or no sources in the block.
    pub fn prepare(&self, scene: &SceneView, frame: &SpriteFrame, set: usize, block: &Key) -> Result<(), Skip> {
        match frame {
            SpriteFrame::Points(frame) => {
                let cull = CullUniforms {
                    planes: frame.planes,
                    eye: frame.eye,
                    range: [frame.fade[0], frame.fade[1], frame.draw_distance, 0.0],
                    counts: [0; 4],
                };
                let values = GlowUniforms {
                    range: [frame.eye[3], 0.0, 0.0, 0.0],
                    point: frame.point,
                    screen: [frame.screen[0], frame.screen[1], frame.screen[2], 0.0],
                };
                self.sprites(Kind::Points)?
                    .prepare(scene, cull, bytemuck::bytes_of(&values), set, block)
            }
            SpriteFrame::Smoke(frame) => {
                let cull = CullUniforms {
                    planes: frame.planes,
                    eye: frame.eye,
                    range: [frame.fade[0], frame.fade[1], frame.draw_distance, frame.reach()],
                    counts: [0; 4],
                };
                self.sprites(Kind::Smoke)?
                    .prepare(scene, cull, bytemuck::bytes_of(&frame.uniforms()), set, block)
            }
        }
    }

    /// Draws the `part` of the sprites of `kind` chosen in `prepare` into the pass, against the
    /// depth of the pass: before the world, the land and the statics; in the blend, the game.
    /// `view` is the view group of the view that draws (for the blend, the game view), `set` its
    /// set of buffers and `samples` the samples of the pass. Answers why it drew nothing, as
    /// [`DistantLights::prepare`].
    pub fn draw(
        &self,
        kind: Kind,
        pass: &mut wgpu::RenderPass<'static>,
        view: &wgpu::BindGroup,
        set: usize,
        samples: u32,
        part: GlowPart,
    ) -> Result<(), Skip> {
        self.sprites(kind)?.draw(pass, view, set, samples, part)
    }
}

/// The skips of the glows' and the smoke's calls.
const NO_GLOWS: Skip = "no glows (the lights' file is not read, or has none)";
const NO_SMOKE: Skip = "no smoke (the lights' file is not read, or has no smoke sources)";
const NO_SET: Skip = "no buffers for the set of the view";
const NO_BLOCK: Skip = "the lights' file has no sources for the cell's block";

/// The sprites of `kind` for the `sources` of every block, at the places `ranges`, with the
/// main view's set. The draw's pipeline takes the view group of `view_layout`.
fn make_sprites(
    scene: &SceneView,
    kind: Kind,
    sources: &[u8],
    ranges: &BTreeMap<Key, SourceRange>,
    view_layout: &wgpu::BindGroupLayout,
) -> Sprites {
    let device = scene.device;
    let labels = kind.labels();
    let none = [0u8; LIGHT_LAMP_SIZE];
    let source_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(labels.sources),
        contents: if sources.is_empty() { &none } else { sources },
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
    });
    let entry = |binding: u32, stage: wgpu::ShaderStages, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stage,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let compute = wgpu::ShaderStages::COMPUTE;
    let cull_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(labels.cull),
        entries: &[
            entry(0, compute, wgpu::BufferBindingType::Uniform),
            entry(1, compute, wgpu::BufferBindingType::Storage { read_only: true }),
            entry(2, compute, wgpu::BufferBindingType::Storage { read_only: false }),
            entry(3, compute, wgpu::BufferBindingType::Storage { read_only: false }),
        ],
    });
    let cull_module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(labels.cull),
        source: wgpu::ShaderSource::Wgsl(kind.cull_source().into()),
    });
    let cull_pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(labels.cull),
        bind_group_layouts: &[Some(&cull_layout)],
        immediate_size: 0,
    });
    let cull = device.counted_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(labels.cull),
        layout: Some(&cull_pipeline_layout),
        module: &cull_module,
        entry_point: Some("cull"),
        compilation_options: wgpu::PipelineCompilationOptions {
            constants: kind.cull_constants(),
            ..Default::default()
        },
        cache: None,
    });
    let draw_stages = wgpu::ShaderStages::VERTEX_FRAGMENT;
    let draw_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(labels.values),
        entries: &[
            entry(0, draw_stages, wgpu::BufferBindingType::Uniform),
            entry(
                1,
                wgpu::ShaderStages::VERTEX,
                wgpu::BufferBindingType::Storage { read_only: true },
            ),
        ],
    });
    let [draw_past, draw_blend, draw_all, draw_picture] = draw_pipelines(scene, kind, view_layout, &draw_layout);
    let mut sprites = Sprites {
        kind,
        cull,
        draw_past,
        draw_blend,
        draw_all,
        draw_picture,
        samples: scene.samples,
        source_buffer,
        cull_layout,
        draw_layout,
        sets: Vec::new(),
        sources: ranges.values().map(|range| range.count).max().unwrap_or(0),
        ranges: ranges.clone(),
        rooms: ranges.iter().map(|(key, range)| (key.clone(), range.count)).collect(),
    };
    let main = sprites.make_set(device);
    sprites.sets.push(Some(main));
    sprites
}

/// The draws of the sprites of `kind`: `draw_past`, `draw_blend`, `draw_all` and `draw_picture` of
/// [`Sprites`]. Their store follows the tone mode of `scene`.
fn draw_pipelines(
    scene: &SceneView,
    kind: Kind,
    view_layout: &wgpu::BindGroupLayout,
    draw_layout: &wgpu::BindGroupLayout,
) -> [wgpu::RenderPipeline; 4] {
    let (device, labels) = (scene.device, kind.labels());
    let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(labels.values),
        source: wgpu::ShaderSource::Wgsl(kind.draw_source().into()),
    });
    // Group 0: the view group of the view; group 1: the sprites.
    let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(labels.values),
        bind_group_layouts: &[Some(view_layout), Some(draw_layout)],
        immediate_size: 0,
    });
    let blend = kind.blend();
    // The sprites of the frame go into the pass of the game (its samples); a view of its own
    // into a rendered texture has one sample. The vertex entry chooses the part ([`GlowPart`]).
    let make_draw = |entry: &str, multisample: wgpu::MultisampleState, write_mask: wgpu::ColorWrites| {
        device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(labels.values),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: scene.depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(nirender_wgpu::depth::compare(wgpu::CompareFunction::LessEqual)),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                // The tone mode of the session for the store (W766 commit 6).
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[nirender_wgpu::keeps_above_1_constant(scene)],
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format: scene.target_format,
                    blend: Some(blend),
                    write_mask,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    [
        make_draw("vs_past", scene.multisample(false), wgpu::ColorWrites::ALL),
        make_draw("vs_blend", scene.multisample(false), wgpu::ColorWrites::ALL),
        make_draw("vs", scene.multisample(false), wgpu::ColorWrites::ALL),
        // The alpha of a rendered texture is its own.
        make_draw("vs", Default::default(), wgpu::ColorWrites::COLOR),
    ]
}

/// Where a point starts and where it is whole, for the view range of the game (its far plane):
/// the game's blend ([`super::blend::ZONE`]), in which the game's lamp goes into the distant
/// land. The cull gives a point the strength `smoothstep` of its distance over these two.
pub fn fade_band(view_range: f32) -> [f32; 2] {
    [view_range - super::blend::ZONE, view_range]
}

/// How much of the night there is, from the colour of the sun of the frame: 1 at night, 0 in
/// the day. The game gives the moonlight as the sun at night: (0.23, 0.38, 0.69) on a clear
/// night at 23:00, (1.0, 0.99, 0.93) at noon.
pub fn night_of(sun_color: [f32; 3]) -> f32 {
    let brightness = (sun_color[0] + sun_color[1] + sun_color[2]) / 3.0;
    let t = ((brightness - 0.45) / (0.8 - 0.45)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::shared_structs::assert_shared;
    use distantland::mge_xe::lights::EXTERIOR_KEY;

    #[test]
    fn the_structs_of_the_glows_and_of_the_smoke_have_the_fields_of_their_wgsl() {
        for text in [CULL_SHADER, SMOKE_CULL_SHADER] {
            assert_shared!(text, "Cull", CullUniforms: planes, eye, range, counts);
        }
        assert_shared!(GLOW_SHADER, "Glow", GlowUniforms: range, point, screen);
        assert_shared!(SMOKE_SHADER, "Smoke", SmokeUniforms: range, wind, clip, ash);
    }

    /// A hidden light takes its own lamp away, and not the lamp beside it when it has none.
    #[test]
    fn a_hidden_light_takes_the_lamp_of_its_record() {
        let lamp = |x: f32, record| SourceLamp {
            position: [x, 0.0, 0.0],
            radius: 100.0,
            color: [255; 3],
            flags: 0,
            record,
            has_mesh: true,
            glow_radius: 0.0,
        };
        let file = FileLamps {
            lamps: vec![lamp(0.0, 0), lamp(60.0, 1), lamp(1000.0, 1)],
            record_ids: vec![key(b"torch"), key(b"Lantern")],
        };
        let left = |id: &[u8]| {
            let layer = Layer {
                lamps: vec![super::super::layer::HiddenLamp {
                    at: [10.0, 0.0, 0.0],
                    id: id.to_vec(),
                }],
                ..Default::default()
            };
            let lamps = layered_lamps(&file, &layer).lamps;
            lamps.iter().map(|lamp| lamp.position[0]).collect::<Vec<_>>()
        };
        assert_eq!(left(b"LANTERN"), [0.0, 1000.0]);
        assert_eq!(left(b"light without a lamp"), [0.0, 60.0, 1000.0]);
    }

    /// A thread that ends without an answer is a failed read, once; one that has not answered
    /// yet is still to come.
    #[test]
    fn a_read_thread_that_ends_without_an_answer_is_a_failed_read() {
        let (sender, receiver) = channel();
        let mut lights = DistantLights {
            loading: Some(receiver),
            glows: None,
            smoke: None,
            file_lamps: None,
            exterior: Default::default(),
            layer: Layer::default(),
            layer_waits: false,
        };
        assert!(lights.take_file(false).is_none());
        assert!(lights.loading.is_some());
        drop(sender);
        assert!(matches!(lights.take_file(false), Some(Err(_))));
        assert!(lights.loading.is_none());
        assert!(lights.take_file(false).is_none());
    }

    /// The sources of every block go into one buffer, each block after the one before, with the
    /// place of each (W630): a frame culls the sources of its cell's block only. A block without
    /// a source has no place, so a frame in its cell culls none ([`NO_BLOCK`]).
    #[test]
    fn the_sources_of_every_block_are_joined_with_the_place_of_each() {
        let interior = distantland::mge_xe::lights::key(b"mournhold, plaza brindisi dorom");
        let empty = distantland::mge_xe::lights::key(b"mournhold, royal palace");
        let (bytes, ranges) = join_sources(
            [
                (EXTERIOR_KEY, vec![1; 64], 2),
                (empty.clone(), Vec::new(), 0),
                (interior.clone(), vec![2; 96], 3),
            ]
            .into_iter(),
        );
        assert_eq!(bytes.len(), 5 * 32);
        assert!(bytes[..64].iter().all(|&b| b == 1) && bytes[64..].iter().all(|&b| b == 2));
        assert_eq!(ranges.get(&EXTERIOR_KEY), Some(&SourceRange { first: 0, count: 2 }));
        assert_eq!(ranges.get(&interior), Some(&SourceRange { first: 2, count: 3 }));
        assert_eq!(ranges.get(&empty), None);
    }

    /// The sources of a block of an interior that behaves like an exterior carry the glow radius
    /// of each lamp's record in their last word, as the exterior's do (W449 step 6 with W630):
    /// the cull reads it for the glass rule of the point.
    #[test]
    fn the_sources_of_each_block_carry_the_glow_radius_of_their_record() {
        use distantland::mge_xe::lights::{Lamp, LampRecord};
        let lamp = |record: u32| Lamp {
            position: [1.0, 2.0, 3.0],
            radius: 256.0,
            color: [255, 200, 100],
            has_mesh: true,
            flags: 0,
            record,
        };
        let block = LightBlock {
            key: distantland::mge_xe::lights::key(b"mournhold, plaza brindisi dorom"),
            records: vec![
                LampRecord {
                    id: distantland::mge_xe::lights::key(b"light_de_lantern_01"),
                    glow_radius: 12.5,
                },
                LampRecord {
                    id: distantland::mge_xe::lights::key(b"light_fire_256"),
                    glow_radius: 0.0,
                },
            ],
            lamps: vec![lamp(0), lamp(1), lamp(0)],
            smoke: Vec::new(),
        };
        let sources = point_sources(&source_lamps(&block));
        assert_eq!(sources.len(), 3 * LIGHT_LAMP_SIZE);
        let (sources, _) = sources.as_chunks::<LIGHT_LAMP_SIZE>();
        let last_words: Vec<f32> = sources
            .iter()
            .map(|source| f32::from_le_bytes(source[LIGHT_LAMP_SIZE - 4..].try_into().unwrap()))
            .collect();
        assert_eq!(last_words, [12.5, 0.0, 12.5]);
        // The other words are the file's layout of each lamp.
        let file = block.lamp_bytes();
        let (file, _) = file.as_chunks::<LIGHT_LAMP_SIZE>();
        for (source, lamp) in sources.iter().zip(file) {
            assert_eq!(source[..LIGHT_LAMP_SIZE - 4], lamp[..LIGHT_LAMP_SIZE - 4]);
        }
    }

    /// The shaders of the distant lights compile as the device checks them: the cull of the
    /// glows in view, the glows, the cull of the smoke columns in view, and the smoke.
    #[test]
    fn the_shaders_of_the_lights_are_valid() {
        let check = crate::renderer::shader_check::check;
        check("distant lights, cull", CULL_SHADER).unwrap();
        check("distant lights, glows", &glow_source()).unwrap();
        check("distant lights, smoke cull", SMOKE_CULL_SHADER).unwrap();
        check("distant lights, smoke", &smoke_source()).unwrap();
        let stored = crate::renderer::shader_check::assert_entry_returns_through_the_store;
        stored("distant lights, glows", &glow_source(), "fs");
        stored("distant lights, smoke", &smoke_source(), "fs");
    }

    /// Each override constant of a cull shader gets its value from the pipeline: an override
    /// without a value fails the make of the pipeline, which the check of the module does not
    /// see (W771, verdict 1039 C2). The smoke's cull adds `PUFFS` values for each column, the
    /// puffs of the draw's values.
    #[test]
    fn the_pipeline_gives_each_override_of_a_cull_shader_its_value() {
        for kind in [Kind::Points, Kind::Smoke] {
            let module = crate::renderer::shader_check::check("a cull shader", kind.cull_source()).unwrap();
            let constants = kind.cull_constants();
            for (_, constant) in module.overrides.iter() {
                let name = constant.name.as_deref().unwrap();
                assert!(constants.iter().any(|(given, _)| *given == name), "{name} has no value");
            }
            assert_eq!(module.overrides.len(), constants.len());
        }
        assert_eq!(Kind::Smoke.cull_constants(), &[("PUFFS", SMOKE_PUFFS as f64)]);
        assert!(SMOKE_CULL_SHADER.contains("atomicAdd(&args[1], PUFFS) / PUFFS"));
    }

    /// The draw's arguments before the cull are the bytes that the hand-written words gave
    /// (W771), and `args[1]`, which the culls add to, is wgpu's `instance_count`.
    #[test]
    fn the_sprite_args_are_the_old_words() {
        assert_eq!(SPRITE_ARGS.as_bytes(), bytemuck::cast_slice::<u32, u8>(&[6, 0, 0, 0]));
        let counted = wgpu::util::DrawIndirectArgs {
            instance_count: 7,
            ..SPRITE_ARGS
        };
        assert_eq!(counted.as_bytes()[4..8], 7u32.to_le_bytes());
    }

    /// The smoke sources of every block go into one buffer in the file's layout, with the place
    /// of each, as the lamps' sources: a frame culls the columns of its cell's block only.
    #[test]
    fn the_smoke_sources_of_every_block_are_joined_in_the_files_layout() {
        use distantland::mge_xe::lights::{LIGHT_SMOKE_SIZE, SmokeSource};
        let interior = distantland::mge_xe::lights::key(b"mournhold, plaza brindisi dorom");
        let block = |key: Key, smoke: Vec<SmokeSource>| LightBlock {
            key,
            records: Vec::new(),
            lamps: Vec::new(),
            smoke,
        };
        let fire = SmokeSource {
            position: [10.0, -20.0, 30.0],
            strength: 0.5,
        };
        let chimney = SmokeSource {
            position: [-4096.5, 8192.25, 512.0],
            strength: 1.0,
        };
        let blocks = [
            block(EXTERIOR_KEY, vec![fire, chimney]),
            block(distantland::mge_xe::lights::key(b"mournhold, royal palace"), Vec::new()),
            block(interior.clone(), vec![fire]),
        ];
        let (bytes, ranges) = join_sources(
            blocks
                .iter()
                .map(|block| (block.key.clone(), block.smoke_bytes(), block.smoke.len() as u32)),
        );
        assert_eq!(bytes.len(), 3 * LIGHT_SMOKE_SIZE);
        assert_eq!(ranges.get(&EXTERIOR_KEY), Some(&SourceRange { first: 0, count: 2 }));
        assert_eq!(ranges.get(&interior), Some(&SourceRange { first: 2, count: 1 }));
        assert_eq!(ranges.len(), 2);
        let words: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| f32::from_le_bytes(*word))
            .collect();
        assert_eq!(
            words,
            [10.0, -20.0, 30.0, 0.5, -4096.5, 8192.25, 512.0, 1.0, 10.0, -20.0, 30.0, 0.5]
        );
    }

    /// The smoke is grey ash in half of the sun's light and the ambient light: dark at night,
    /// light grey at noon, and none of the sun when it is not visible.
    #[test]
    fn the_smoke_takes_half_of_the_sun_and_the_ambient_light() {
        let noon = smoke_ash([1.0, 1.0, 1.0], 1.0, [0.5, 0.5, 0.5]);
        assert_eq!(noon, [0.42, 0.40, 0.38]);
        let hidden = smoke_ash([1.0, 1.0, 1.0], 0.0, [0.5, 0.5, 0.5]);
        assert_eq!(hidden, [0.21, 0.20, 0.19]);
        let night = smoke_ash([0.23, 0.38, 0.69], 1.0, [0.1, 0.1, 0.15]);
        assert!(night.iter().zip(noon).all(|(night, noon)| *night < noon * 0.5));
    }

    /// The cull's sphere about a source holds the whole column of the fork's numbers: the start
    /// 40 units up, the rise of 700, the drift of 250 and 40 by the seed on each axis, and the
    /// half width 150 at the end. The uniforms carry the numbers in the shader's places.
    #[test]
    fn the_cull_sphere_holds_a_whole_column() {
        let frame = SmokeFrame {
            eye: [0.0, 0.0, 0.0, 7168.0],
            planes: [[0.0; 4]; 6],
            fade: fade_band(7168.0),
            draw_distance: 40960.0,
            time: 12.5,
            wind: [3.0, -4.0],
            clip: [1.2, 1.6],
            ash: [0.1, 0.2, 0.3],
            opacity: 0.35,
            rise: 700.0,
            size: 300.0,
            drift: 250.0,
        };
        let highest: f32 = 40.0 + 700.0 + 150.0;
        let widest = (250.0f32 + 40.0).hypot(40.0) + 150.0;
        assert!(frame.reach() >= highest.hypot(widest));
        let values = frame.uniforms();
        assert_eq!(values.range, [7168.0, 12.5, 0.35, 700.0]);
        assert_eq!(values.wind, [3.0, -4.0, 250.0, 150.0]);
        assert_eq!(values.clip, [1.2, 1.6, SMOKE_PUFFS as f32, 0.0]);
        assert_eq!(values.ash, [0.1, 0.2, 0.3, 0.0]);
    }

    /// The band of the points is the game's blend: a point starts 512 units before the game's
    /// far plane, is half there 256 units before it, and is whole at it and past it, so the two
    /// draws meet with no step. The strength is the cull's `smoothstep` (WGSL's definition).
    #[test]
    fn a_point_fades_in_over_the_games_blend() {
        let smoothstep = |edges: [f32; 2], x: f32| {
            let t = ((x - edges[0]) / (edges[1] - edges[0])).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let far = 7168.0;
        let band = fade_band(far);
        assert_eq!(band, [6656.0, 7168.0]);
        let strengths = [far - 600.0, far - 512.0, far - 256.0, far, far + 132.0].map(|d| smoothstep(band, d));
        assert_eq!(strengths, [0.0, 0.0, 0.5, 1.0, 1.0]);
    }

    #[test]
    fn the_night_is_whole_in_moonlight_and_gone_in_the_day() {
        assert_eq!(night_of([0.23137257, 0.3803922, 0.6901961]), 1.0);
        assert_eq!(night_of([1.0, 0.98823535, 0.9333334]), 0.0);
        let dusk = night_of([0.6, 0.6, 0.6]);
        assert!(dusk > 0.0 && dusk < 1.0);
    }
}
