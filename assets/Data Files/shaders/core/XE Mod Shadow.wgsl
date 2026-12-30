//! part: shadow_filter

// The shadow amount, 0 to 1, of a receiver at `uv` (0 to 1 over the cascade) with the depth
// `depth` in a cascade: percentage-closer filtering. Each `shadow_map_compare` is one compare
// of the hardware with a bilinear filter of 2 x 2 texels. The filter is a tent of n x n texels
// (n = `shadow_kernel()`, 3 or 5; half width n / 2 texels on each axis, area 1) over the
// compares of the texels: 2 x 2 (n 3) or 3 x 3 (n 5) bilinear taps, whose places and weights
// come from the place of `uv` in its texel (`mod_tent_taps`), give it exactly. With
// `shadow_kernel()` 1, one tap only (as OpenMW).
fn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32 {
    let kernel = shadow_kernel();
    if kernel < 2.0 {
        return 1.0 - shadow_map_compare(cascade, uv, depth);
    }
    let half_width = select(1.5, 2.5, kernel > 4.0);
    let taps = select(2u, 3u, kernel > 4.0);
    let texel = shadow_texel();
    var x = mod_tent_taps(uv.x / texel, half_width);
    var y = mod_tent_taps(uv.y / texel, half_width);
    var lit = 0.0;
    for (var j = 0u; j < taps; j++) {
        for (var i = 0u; i < taps; i++) {
            let place = vec2f(x[i].x, y[j].x) * texel;
            lit += x[i].y * y[j].y * shadow_map_compare(cascade, place, depth);
        }
    }
    return 1.0 - lit;
}

// The part of the tent (half width `h`, area 1) left of `x`, in texels from its middle.
fn mod_tent_cdf(x: f32, h: f32) -> f32 {
    let t = clamp(x, -h, h);
    if t <= 0.0 {
        return (t + h) * (t + h) / (2.0 * h * h);
    }
    return 1.0 - (h - t) * (h - t) / (2.0 * h * h);
}

// The three bilinear taps on one axis of the tent of half width `h` (1.5 or 2.5) at `u` (in
// texels; texel k covers k to k + 1): for each its place in texels (x) and its weight (y); the
// weights sum to 1. The tent covers the texels k0 to k0 + 5 with k0 = floor(u - h), each with
// the weight of the tent over it (0 past its end: for h 1.5 the third tap has the weight 0).
// Tap m reads the texels k0 + 2m and k0 + 2m + 1 with the fraction of their weights between
// their middles.
fn mod_tent_taps(u: f32, h: f32) -> array<vec2f, 3> {
    let k = floor(u - h);
    var taps: array<vec2f, 3>;
    for (var m = 0u; m < 3u; m++) {
        let first = k + 2.0 * f32(m);
        let a = mod_tent_cdf(first + 1.0 - u, h) - mod_tent_cdf(first - u, h);
        let b = mod_tent_cdf(first + 2.0 - u, h) - mod_tent_cdf(first + 1.0 - u, h);
        taps[m] = vec2f(first + 0.5 + b / max(a + b, 1e-6), a + b);
    }
    return taps;
}
//! part: cascades

// The shadow of the cascades of the map (not a hook; each home of the shadow hooks gets it). A
// pixel takes the cascade of its distance along the view axis; over the last part
// `shadow_band()` of a slice it blends with the next cascade, and the last cascade fades out to
// the draw distance.
//
// The depth of the map (`shadow.rs`, `cascade_matrix`): 0 at the sun side of a cascade's
// range, 1 at its far end. The casters keep the least depth (the compare LessEqual). A
// receiver is lit where its depth is less than or equal to the map's depth: the comparison
// sampler of each home has the compare LessEqual, and `shadow_map_compare` gives 1 there.

// The receiver plane (the setting `shadow.receiver_plane`): the home gives the change of the
// receiver's point over one pixel to the right (`shadow_receiver_dx`) and one pixel down
// (`shadow_receiver_dy`), in the space of `p`; a home without them keeps 0, and so has no plane.
// `shadow_cascade_amount` makes from them the change of the depth over the map
// (`shadow_plane_slope`, depth per unit of uv) at the receiver's uv (`shadow_plane_uv`). The
// `shadow_map_compare` of a home with the plane adds to the depth of each tap the slope times its
// distance from that uv, so the taps of the tent far from the middle compare at the depth of the
// receiver's surface there, not at the depth of its middle.
var<private> shadow_receiver_dx: vec3f;
var<private> shadow_receiver_dy: vec3f;
var<private> shadow_plane_uv: vec2f;
var<private> shadow_plane_slope: vec2f;

// The change of the depth over the map in a cascade (depth per unit of uv) of the receiver's
// point `q` at the place `s` (`shadow_place`), from the changes of `q` over a pixel. 0 where they
// are 0 or the surface is seen edge-on from the sun. At most a depth of 4 texels of the cascade
// in world units for each texel on each axis: a steeper surface faces the sun at under 14
// degrees, and its pixel-to-pixel changes are not a plane.
fn shadow_plane_slope_of(cascade: u32, q: vec4f, s: vec3f) -> vec2f {
    let sx = shadow_place(cascade, q + vec4f(shadow_receiver_dx, 0.0)) - s;
    let sy = shadow_place(cascade, q + vec4f(shadow_receiver_dy, 0.0)) - s;
    // As the uv of `shadow_cascade_amount`: u = 0.5 + 0.5 x, v = 0.5 - 0.5 y.
    let x = vec3f(0.5 * sx.x, -0.5 * sx.y, sx.z);
    let y = vec3f(0.5 * sy.x, -0.5 * sy.y, sy.z);
    let det = x.x * y.y - x.y * y.x;
    if abs(det) < 1e-14 {
        return vec2f(0.0);
    }
    let slope = vec2f(y.y * x.z - x.y * y.z, x.x * y.z - y.x * x.z) / det;
    let most = 4.0 * shadow_texel_size(cascade) / (16384.0 * shadow_depth_range(cascade) * shadow_texel());
    return clamp(slope, vec2f(-most), vec2f(most));
}

// The cascade of a pixel at the distance `z` along the view axis (4 past the last slice), and
// the weight of the next cascade in it, 0 before the band at the end of the slice and 1 at
// its end (`cascade_of` of shadow.rs).
fn shadow_cascade_of(z: f32) -> vec2f {
    var start = 0.0;
    for (var cascade = 0u; cascade < 4u; cascade++) {
        let end = shadow_slice_end(cascade);
        if z < end {
            let band = end - shadow_band() * (end - start);
            return vec2f(f32(cascade), clamp((z - band) / (end - band), 0.0, 1.0));
        }
        start = end;
    }
    return vec2f(4.0, 1.0);
}

// The shadow amount, 0 to 1, of the receiver's point `p` in a cascade; 0 past the last.
//
// The normal offset (against acne on surfaces that face away from the sun): the point moves
// along `n` by k x t x f, with k `shadow_normal_offset()` (in texels), t the size of a texel of
// the cascade in world units (`shadow_texel_size`), and f = 1 - clamp(dot(N, L), 0, 1) for the
// unit normal N and the unit vector L to the sun. The home gives `n` = N x f in the space of
// `p` (w 0), or 0 where it has no normal. Then the receiver bias `shadow_receiver_bias()` (in
// the unit of 16384 world units) moves the depth toward the sun. With the receiver plane, the
// depth also moves toward the sun by the slope over one texel on each axis: a bilinear compare
// reads texels up to one texel away from its place, at the depth of the place.
fn shadow_cascade_amount(cascade: u32, p: vec4f, n: vec4f) -> f32 {
    if cascade >= 4u {
        return 0.0;
    }
    let offset = shadow_normal_offset() * shadow_texel_size(cascade);
    let q = p + offset * vec4f(n.xyz, 0.0);
    let s = shadow_place(cascade, q);
    let uv = vec2f(0.5 + 0.5 * s.x, 0.5 - 0.5 * s.y);
    shadow_plane_uv = uv;
    shadow_plane_slope = shadow_plane_slope_of(cascade, q, s);
    let footprint = dot(abs(shadow_plane_slope), vec2f(shadow_texel()));
    // A point past the far end of the range compares as at the far end: lit where no caster is.
    let depth = min(s.z - shadow_receiver_bias() / shadow_depth_range(cascade) - footprint, 1.0);
    return shadow_filter(cascade, uv, depth);
}

// The shadow amount, 0 to 1, of a pixel at the distance `z` along the view axis, at the
// receiver's point `p` with the normal offset `n` (`shadow_cascade_amount`).
fn shadow_of_cascades(z: f32, p: vec4f, n: vec4f) -> f32 {
    let choice = shadow_cascade_of(z);
    let cascade = u32(choice.x);
    var v = shadow_cascade_amount(cascade, p, n);
    if choice.y > 0.0 {
        v = mix(v, shadow_cascade_amount(cascade + 1u, p, n), choice.y);
    }
    return v;
}

// The shadow of the cascades with the history of the frame before (`shadow_temporal.rs`): the
// home's `shadow_history` takes the history at the place of `p` in the picture of that frame
// within the clamp of the frame's own shadow, or the frame's own shadow where it has none. The
// homes call this where the history serves: the draws of the game and the grass.
fn shadow_of_cascades_temporal(z: f32, p: vec4f, n: vec4f) -> f32 {
    return shadow_history(p, shadow_of_cascades(z, p, n));
}

// The place in the history of a point whose clip place on the screen of the history's frame is
// `clip` (the home's matrix): xy its uv (0 to 1 over the picture, y down), z its distance along
// the view axis then (the clip w). z is 0 behind that camera or outside its picture.
fn shadow_history_place(clip: vec4f) -> vec3f {
    if clip.w <= 0.0 {
        return vec3f(0.0);
    }
    let uv = vec2f(0.5 + 0.5 * clip.x / clip.w, 0.5 - 0.5 * clip.y / clip.w);
    if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) {
        return vec3f(0.0);
    }
    return vec3f(uv, clip.w);
}

// The shadow of a point from the history `h` read at its place (r the shadow, g the distance of
// that pixel), with `distance` its own distance there (`shadow_history_place`) and `own` its
// own shadow of this frame. `temporal`: y the clamp, z the tolerance of the distance as a part
// of it. A pixel of the history at another distance is another surface: the point keeps
// `own`. Else the history, within the clamp of `own`.
fn shadow_history_take(h: vec2f, distance: f32, own: f32, temporal: vec4f) -> f32 {
    if distance <= 0.0 || abs(h.y - distance) > temporal.z * distance {
        return own;
    }
    return clamp(h.x, own - temporal.y, own + temporal.y);
}
//! part: receiver

// The shadow map for a shader that has its points less the eye: the grass and the surfaces of
// the water volumes. The shader declares the uniform `shadow_receiver` of this type, the depth
// array `shadow_map` and its comparison sampler `shadow_sampler`, and has a `shadow_history` of
// its own. The draws of the game have the same functions from the rows of their frame, with
// points in the view space.
struct ShadowReceiver {
    // From a point less the eye to each cascade.
    cascades: array<mat4x4f, 4>,
    // The far ends of the slices of the cascades along the view axis, and their depth ranges
    // / 16384.
    ends: vec4f,
    ranges: vec4f,
    // The view axis; w the band of the cascades.
    axis: vec4f,
    // The receiver bias in the unit of 16384 world units, the normal offset in texels, the
    // kernel (1, 3 or 5), and 1 over the resolution of a cascade.
    filter_values: vec4f,
    // The size of a texel of each cascade in world units.
    texels: vec4f,
}

// The library of the shadow hooks (`core_mods.rs`). The hooks and the shadow of the cascades
// join the shader after its text.
fn shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32 {
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, cascade, depth);
}
fn shadow_texel() -> f32 {
    return shadow_receiver.filter_values.w;
}
fn shadow_kernel() -> f32 {
    return shadow_receiver.filter_values.z;
}
fn shadow_normal_offset() -> f32 {
    return shadow_receiver.filter_values.y;
}
fn shadow_receiver_bias() -> f32 {
    return shadow_receiver.filter_values.x;
}
fn shadow_texel_size(cascade: u32) -> f32 {
    return shadow_receiver.texels[cascade];
}
fn shadow_depth_range(cascade: u32) -> f32 {
    return shadow_receiver.ranges[cascade];
}
fn shadow_slice_end(cascade: u32) -> f32 {
    return shadow_receiver.ends[cascade];
}
fn shadow_band() -> f32 {
    return shadow_receiver.axis.w;
}
// The point `p` (a position less the eye) in a cascade.
fn shadow_place(cascade: u32, p: vec4f) -> vec3f {
    let s = shadow_receiver.cascades[cascade] * p;
    return vec3f(s.xy, s.z / s.w);
}
//! part: frame_rows

// The library of the shadow hooks (`core_mods.rs`) from the rows FRAME_SHADOW_* of the frame, for a
// shader that has its points in the view space: the draws of the game, and the pass that makes the
// history of the shadow (`shadow_temporal.rs`). Each has its own `shadow_map_compare` and
// `shadow_history`.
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
// The point `p` in the view space of the draw, in a cascade: the matrices of cascades 0 and 1
// are in the four rows each from FRAME_SHADOW_CASCADES_01, those of cascades 2 and 3 from
// FRAME_SHADOW_CASCADES_23.
fn shadow_place(cascade: u32, p: vec4f) -> vec3f {
    let row = select(FRAME_SHADOW_CASCADES_01 + 4u * cascade, FRAME_SHADOW_CASCADES_23 + 4u * (cascade - 2u), cascade >= 2u);
    let s = mat4x4f(frame.values[row], frame.values[row + 1u], frame.values[row + 2u], frame.values[row + 3u]) * p;
    return vec3f(s.xy, s.z / s.w);
}
