// The grass of MGE XE in the wgpu renderer: `GrassInstVS` and `GrassPS` of `XE Mod Grass.fx`.
//
// One draw for each grass subset, with one instance record for each place. A blade moves
// with the wind and away from the player, the sun lights it from the two sides, and it
// takes the shadow map of the frame.
//
// The side of a blade that the camera sees comes from its triangle, in the fragment shader.
// `GrassInstVS` took it for each vertex, from the sign of the eye vector against the
// smoothed normal of the vertex: on a curved blade the camera crosses the plane of each
// vertex normal at a different place, so parts of a blade went from the light of the sun
// to the back light (0.3 of it) and back as the camera moved, a band of shade that slid along
// the blade (the owner, 2026-10-20: a fault of the Direct3D 9 path; changed on purpose).
// A model whose normals are bent on purpose (up, or away from the clump: `BENT_SHARE` of
// statics.rs, found when the subset arrives) is lit by its normal as the author made it.
//
// A core mod `XE Mod Grass.wgsl` (`core_mods.rs`) may change three parts of a blade through
// the grass hooks: how far a vertex sinks (`grass_sink`), the move of the wind
// (`grass_sway`) and the sun light (`grass_light`). The built-ins join this shader after its
// text and give MGE XE's grass. The looks of Remiros' Groundcover are such a core mod: the
// pack `ports/Remiros Groundcover - wgpu shaders`.

// The view group (`view.rs`, group 0) comes before this code: the game view in `u`, with the
// linear fog of the near cells in `u.fog.zw`. The values of the grass are in group 1.
struct Grass {
    // x: the end of the grass (the view range of the game).
    range: vec4f,
    // The fog colour of the near cells.
    fog_color: vec4f,
    // The light of the sun of the game and the ambient light, also in a frame without a
    // direction of the sun (the view has none of them then).
    sun_color: vec4f,
    ambient: vec4f,
    // xy: the wind; z: the time of the game.
    wind: vec4f,
    // xyz: the position of the player; w: 1 when it is known.
    foot: vec4f,
    // The matrices from a position less the eye to the four cascades of the shadow map, the
    // far ends of their slices along the view axis, their depth ranges / 16384, and the view
    // axis.
    shadow_cascades: array<mat4x4f, 4>,
    cascade_ends: vec4f,
    cascade_ranges: vec4f,
    view_axis: vec4f,
    // The receiver bias in the unit of 16384 world units, the normal offset in texels, the
    // kernel (1, 3 or 5), and 1 over the resolution of a cascade (`Shadow::filter_values`).
    filter_values: vec4f,
    // The size of a texel of each cascade in world units.
    cascade_texels: vec4f,
    // shadecolor, and shade of shadowSunEstimate.
    shade: vec4f,
    // x: 1 with a shadow map. y: the light of the sun for shadowSunEstimate. z: 1 above the
    // sea. w: 1 to end the shadow as on the ground (in the fog).
    shadow: vec4f,
    // The temporal history of the shadow (`shadow_temporal.rs`): the matrix from a position less
    // the eye to the clip place on the screen of the history's frame, and x 1 when the history
    // serves this frame, y the clamp around the blade's own shadow, z the tolerance of the
    // distance.
    history: mat4x4f,
    temporal: vec4f,
}
@group(1) @binding(0) var<uniform> g: Grass;
@group(1) @binding(1) var base_sampler: sampler;
@group(1) @binding(2) var shadow_map: texture_depth_2d_array;
@group(1) @binding(3) var shadow_sampler: sampler_comparison;
// The history of the frame before (r the shadow, g the distance of the pixel), linear and clamped.
@group(1) @binding(4) var shadow_history_texture: texture_2d<f32>;
@group(1) @binding(5) var shadow_history_sampler: sampler;
@group(2) @binding(0) var base_texture: texture_2d<f32>;

struct In {
    @location(0) position: vec4f,
    @location(1) normal: vec4f,
    // The vertex colour, in the byte order of D3DCOLOR: z is the red.
    @location(2) color: vec4f,
    @location(3) coordinate: vec2f,
    // The world matrix of the place: its three columns that a position uses.
    @location(4) world0: vec4f,
    @location(5) world1: vec4f,
    @location(6) world2: vec4f,
    // x: 1 for a model with bent normals.
    @location(7) model: vec4f,
}

struct Out {
    @builtin(position) position: vec4f,
    // The normal in the space of the world (through the world matrix, not of length 1).
    @location(0) normal: vec3f,
    @location(1) coordinate: vec2f,
    @location(2) fog: f32,
    // The position less the eye: its derivatives give the plane of the triangle, and the
    // shadow of the cascades takes it.
    @location(4) relative: vec3f,
    // The red of the vertex colour, for the grass hooks.
    @location(7) red: f32,
    // 1 for a model with bent normals.
    @location(8) @interpolate(flat) bent: f32,
}

// The library of the shadow hooks (`core_mods.rs`): the shadow map of the frame and its
// values. The hooks and the shadow of the cascades join this shader after its text.
fn shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32 {
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, cascade, depth);
}
fn shadow_texel() -> f32 {
    return g.filter_values.w;
}
fn shadow_kernel() -> f32 {
    return g.filter_values.z;
}
fn shadow_normal_offset() -> f32 {
    return g.filter_values.y;
}
fn shadow_receiver_bias() -> f32 {
    return g.filter_values.x;
}
fn shadow_texel_size(cascade: u32) -> f32 {
    return g.cascade_texels[cascade];
}
fn shadow_depth_range(cascade: u32) -> f32 {
    return g.cascade_ranges[cascade];
}
fn shadow_slice_end(cascade: u32) -> f32 {
    return g.cascade_ends[cascade];
}
fn shadow_band() -> f32 {
    return g.view_axis.w;
}
// The point `p` (a position less the eye) in a cascade.
fn shadow_place(cascade: u32, p: vec4f) -> vec3f {
    let s = g.shadow_cascades[cascade] * p;
    return vec3f(s.xy, s.z / s.w);
}
// The history of the shadow at the point `p` (a position less the eye), within the clamp of the
// blade's own shadow `own`; `own` where it does not serve (the main view only).
fn shadow_history(p: vec4f, own: f32) -> f32 {
    if g.temporal.x < 0.5 {
        return own;
    }
    let place = shadow_history_place(g.history * p);
    if place.z <= 0.0 {
        return own;
    }
    let h = textureSampleLevel(shadow_history_texture, shadow_history_sampler, place.xy, 0.0).rg;
    return shadow_history_take(h, place.z, own, g.temporal);
}

// grassDisplacement: the wind in four waves, and the grass that the player pushes away. The
// height of a vertex in its model is the weight.
fn displacement(world: vec3f, height: f32) -> vec2f {
    let time = g.wind.z;
    let speed = length(g.wind.xy);
    let displace = 2.0 * g.wind.xy + 0.1;
    var harmonics = vec2f(0.0);
    harmonics += (1.0 - 0.10 * speed) * sin(1.0 * time + world.xy / 1104.0);
    harmonics += (1.0 - 0.04 * speed) * cos(2.0 * time + world.xy / 751.0);
    harmonics += (1.0 + 0.14 * speed) * sin(3.0 * time + world.xy / 526.0);
    harmonics += (1.0 + 0.28 * speed) * sin(5.0 * time + world.xy / 209.0);
    var stomp = vec2f(0.0);
    if g.foot.w > 0.5 {
        var d = length(world.xy - g.foot.xy);
        let above = 0.06 * max(0.0, g.foot.z - world.z - 60.0);
        d += above * above;
        if d < 150.0 {
            stomp = (60.0 / max(d, 0.001) - 0.4) * (world.xy - g.foot.xy);
        }
    }
    return clamp(0.02 * height, 0.0, 1.0) * (harmonics * displace + stomp);
}

// The library of the grass hooks: bnoise of Remiros' shader, a smooth noise of one number,
// -1 to 1.
fn bnoise(x: f32) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let s = sign(fract(x / 2.0) - 0.5);
    let k = fract(i * 0.1731);
    return s * f * (f - 1.0) * ((16.0 * k - 4.0) * f * (f - 1.0) - 1.0);
}

@vertex fn vs(in: In) -> Out {
    var out: Out;
    let model = vec4f(in.position.xyz, 1.0);
    var world = vec3f(dot(model, in.world0), dot(model, in.world1), dot(model, in.world2));
    let red = in.color.z;
    // How far the vertex sinks, from its place before the wind moves it.
    let sink = grass_sink(world, u.eye.xyz, g.range.x);
    let moved = grass_sway(displacement(world, in.position.z), red);
    world = vec3f(world.xy + moved, world.z - sink);
    out.position = clip_of(world);
    // The normal goes through the world matrix and is not made of length 1 again.
    let n = vec4f(normalize(in.normal.xyz * 2.0 - 1.0), 0.0);
    out.normal = vec3f(dot(n, in.world0), dot(n, in.world1), dot(n, in.world2));
    let to_vertex = world - u.eye.xyz;
    out.relative = to_vertex;
    out.red = red;
    out.coordinate = in.coordinate;
    // fogMWScalar: the linear fog of the near cells.
    out.fog = clamp((u.fog.w - length(to_vertex)) / max(u.fog.w - u.fog.z, 1.0), 0.0, 1.0);
    out.bent = in.model.x;
    return out;
}

// True for the pipeline with multisampling and alpha to coverage (a pipeline constant).
override ALPHA_TO_COVERAGE: bool = false;

@fragment fn fs(in: Out) -> @location(0) vec4f {
    let texel = textureSample(base_texture, base_sampler, in.coordinate);
    // The plane of the triangle, turned to the camera (the eye is at 0 in `relative`), and
    // the normal of the blade on the side that the camera sees: it changes only where the
    // camera crosses the plane of the triangle. A bent normal stays as it is.
    let plane = cross(dpdx(in.relative), dpdy(in.relative));
    let toward = select(-plane, plane, dot(plane, -in.relative) > 0.0);
    let turned = select(-in.normal, in.normal, dot(in.normal, toward) >= 0.0);
    let seen = select(turned, in.normal, in.bent > 0.5);
    // The light of the sun for the side that the camera sees.
    let facing = dot(seen, -u.sun_direction.xyz);
    // The light of the vertex normal, which a hook may take for a part of a blade.
    let lambert = grass_light(facing, dot(in.normal, -u.sun_direction.xyz), in.red);
    let light_color = g.sun_color.rgb * lambert + g.ambient.rgb;
    // shadowSunEstimate of the light of the blade.
    let x = lambert * g.shadow.y;
    let light = x / (g.shade.w + x);
    // GrassPS discards below 64; then the alpha test of the pass (AlphaRef 128) cuts, or,
    // with alpha to coverage, which turns the alpha test off, the coverage
    // calc_coverage(a, 128 / 255, 4) of `XE Common.fx` gives the samples of the pixel.
    if texel.a < 64.0 / 255.0 || (!ALPHA_TO_COVERAGE && texel.a < 128.0 / 255.0) {
        discard;
    }
    let coverage = clamp(4.0 * (texel.a - 128.0 / 255.0) + 128.0 / 255.0, 0.0, 1.0);
    var color = texel.rgb * light_color;
    // The shadow, as GrassPS: the shadow of the cascades times the light of the sun, towards
    // shadecolor.
    if g.shadow.x > 0.5 {
        let along = abs(dot(in.relative, g.view_axis.xyz));
        // The normal offset along the blade's up, with the angle of the sun to it.
        let up = 1.0 - clamp(-u.sun_direction.z, 0.0, 1.0);
        var v = shadow_of_cascades_temporal(along, vec4f(in.relative, 1.0), vec4f(0.0, 0.0, up, 0.0)) * light;
        if g.shadow.w > 0.5 {
            // As the ground under the blade (RenderShadowsPS): the fog weakens the shadow.
            let fogatt = in.fog * in.fog;
            v *= select(clamp(4.0 * fogatt, 0.0, 1.0), fogatt, g.shadow.z > 0.5);
        }
        color = sun_shadow_color(color, v, g.shade.rgb);
    }
    // The pipeline writes no alpha: the alpha is only the coverage.
    if fog_view_on() {
        return vec4f(vec3f(1.0 - in.fog), coverage);
    }
    return vec4f(mix(g.fog_color.rgb, color, in.fog), coverage);
}
