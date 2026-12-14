//! part: caustics

// The view group (`view.rs`, group 0) comes before this code: the game view in `u`, with the
// camera, the direction of the sun and the linear fog of the near cells (`u.fog.zw`). The
// values of the caustics are in `c`, group 1.
struct Caustics {
    view: mat4x4f,
    // The two numbers of the projection for the width and the height, and the two that
    // give the depth.
    projection: vec4f,
    // The size of the picture, and the length of the blend into the distant land.
    size: vec4f,
    // x: the level of the water; y: the time of the waves.
    water: vec4f,
    // x: the strength; y: the view range of the game; z: the visibility of the sun.
    values: vec4f,
    // The colour of the sun as the engine gives it, before the multipliers of MGE XE.
    sun: vec4f,
    // The colour of the water, and its weight in the engine's sun in this frame (0 when the
    // engine does not mix it in, or with no sun).
    underwater: vec4f,
}
@group(1) @binding(0) var<uniform> c: Caustics;
@group(1) @binding(1) var depth: texture_depth_2d;
@group(1) @binding(2) var waves: texture_3d<f32>;
@group(1) @binding(3) var wave_sampler: sampler;

// The library of the caustics hooks (`core_mods::CAUSTICS_LIBRARY`).
fn caustics_time() -> f32 { return c.water.y; }
fn caustics_sun_direction() -> vec3f { return u.sun_direction.xyz; }
fn caustics_sun_visibility() -> f32 { return c.values.z; }
fn caustics_strength() -> f32 { return c.values.x; }
fn caustics_eye() -> vec3f { return u.eye.xyz; }
fn caustics_level() -> f32 { return c.water.x; }
fn caustics_sun_color() -> vec3f { return c.sun.rgb; }
fn caustics_underwater_color() -> vec3f { return c.underwater.rgb; }
fn caustics_underwater_weight() -> f32 { return c.underwater.w; }
// The level 0 of the texture, so that a hook can read it in any branch.
fn caustics_wave(coords: vec3f) -> vec4f { return textureSampleLevel(waves, wave_sampler, coords, 0.0); }

struct Corner {
    @builtin(position) position: vec4f,
    // The draw of the chain (the instance): see `draws`.
    @location(0) @interpolate(flat) step: u32,
}

@vertex fn vs(@builtin(vertex_index) index: u32, @builtin(instance_index) step: u32) -> Corner {
    // One triangle that covers the picture.
    return Corner(vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0), step);
}

@fragment fn fs(in: Corner) -> @location(0) vec4f {
    let position = in.position;
    let at = vec2i(position.xy);
    let d = textureLoad(depth, at, 0);
    // The depth of the pixel along the view of the camera. Nothing drawn, or past the view
    // range of the game: no caustics.
    if depth_empty(d) {
        discard;
    }
    let z = view_distance(d, c.projection.zw);
    if z > c.values.y {
        discard;
    }
    // The point of the pixel in the world: the ray of the pixel for a unit of view depth.
    let ndc = position.xy / c.size.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let ray = vec3f(c.view[0].z, c.view[1].z, c.view[2].z)
        + (ndc.x / c.projection.x) * vec3f(c.view[0].x, c.view[1].x, c.view[2].x)
        + (ndc.y / c.projection.y) * vec3f(c.view[0].y, c.view[1].y, c.view[2].y);
    var under = u.eye.xyz + ray * z;
    under.z -= c.water.x;
    // The built-in covers what is under the level only; a hook can reach above it.
    if under.z > caustics_reach() {
        discard;
    }
    let fog = clamp((u.fog.w - z) / (u.fog.w - u.fog.z), 0.0, 1.0);
    // The blend takes the picture of the game into the distant land over the last stretch
    // before the view range (`blend.rs`, drawn before this pass): the caustics go out with it.
    let bound = c.values.y - c.size.z;
    let kept = 1.0 - clamp((blend_distance(depth, at, c.projection.zw, c.projection.xy, c.size.xy, bound) - bound) / c.size.z, 0.0, 1.0);
    let caustics = caustic_light(under, u.sun_direction.xyz, c.water.y, z, c.values.x) * fog * kept;
    let factor = caustics_factor(CausticsPixel(under, z, caustics, fog * kept));
    // The draw `step` multiplies by the part of the factor between 2^step and 2^(step+1), in
    // each channel; the first one by all of it to 2, a darker pixel too. A factor under 0 is 0.
    let low = exp2(f32(in.step));
    let most = max(factor.x, max(factor.y, factor.z));
    if in.step > 0u && most <= low {
        discard;
    }
    let part = select(clamp(factor, vec3f(0.0), vec3f(2.0)), clamp(factor / low, vec3f(1.0), vec3f(2.0)), in.step > 0u);
    return vec4f(0.5 * part, 1.0);
}
