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
// pixel takes the cascade of its distance along the view axis; over the last 10 % of a slice
// it blends with the next cascade, and the last cascade fades out to the draw distance.
//
// The depth of the map (`shadow.rs`, `cascade_matrix`): 0 at the sun side of a cascade's
// range, 1 at its far end. The casters keep the least depth (the compare LessEqual). A
// receiver is lit where its depth is less than or equal to the map's depth: the comparison
// sampler of each home has the compare LessEqual, and `shadow_map_compare` gives 1 there.

// The cascade of a pixel at the distance `z` along the view axis (4 past the last slice), and
// the weight of the next cascade in it, 0 before the band at the end of the slice and 1 at
// its end (`cascade_of` of shadow.rs).
fn shadow_cascade_of(z: f32) -> vec2f {
    var start = 0.0;
    for (var cascade = 0u; cascade < 4u; cascade++) {
        let end = shadow_slice_end(cascade);
        if z < end {
            let band = end - 0.1 * (end - start);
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
// the unit of 16384 world units) moves the depth toward the sun.
fn shadow_cascade_amount(cascade: u32, p: vec4f, n: vec4f) -> f32 {
    if cascade >= 4u {
        return 0.0;
    }
    let offset = shadow_normal_offset() * shadow_texel_size(cascade);
    let s = shadow_place(cascade, p + offset * vec4f(n.xyz, 0.0));
    let uv = vec2f(0.5 + 0.5 * s.x, 0.5 - 0.5 * s.y);
    // A point past the far end of the range compares as at the far end: lit where no caster is.
    let depth = min(s.z - shadow_receiver_bias() / shadow_depth_range(cascade), 1.0);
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
