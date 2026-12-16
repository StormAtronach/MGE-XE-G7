//! part: shadow_filter

// The shadow amount, 0 to 1, of a receiver at `uv` (0 to 1 over the cascade) with the depth
// `depth` in a cascade: percentage-closer filtering. Each `shadow_map_compare` is one compare
// of the hardware with a bilinear filter of 2 x 2 texels. The filter is a tent of 3 x 3 texels
// (half width 1.5 texels on each axis, area 1) over the compares of the texels: 2 x 2
// bilinear taps, whose places and weights come from the place of `uv` in its texel
// (`mod_tent_taps`), give it exactly. With `shadow_kernel()` 1, one tap only (as OpenMW).
fn shadow_filter(cascade: u32, uv: vec2f, depth: f32) -> f32 {
    if shadow_kernel() < 2.0 {
        return 1.0 - shadow_map_compare(cascade, uv, depth);
    }
    let texel = shadow_texel();
    let x = mod_tent_taps(uv.x / texel);
    let y = mod_tent_taps(uv.y / texel);
    var lit = x.z * y.z * shadow_map_compare(cascade, vec2f(x.x, y.x) * texel, depth);
    lit += x.w * y.z * shadow_map_compare(cascade, vec2f(x.y, y.x) * texel, depth);
    lit += x.z * y.w * shadow_map_compare(cascade, vec2f(x.x, y.y) * texel, depth);
    lit += x.w * y.w * shadow_map_compare(cascade, vec2f(x.y, y.y) * texel, depth);
    return 1.0 - lit;
}

// The part of the tent (half width 1.5, area 1) left of `x`, in texels from its middle.
fn mod_tent_cdf(x: f32) -> f32 {
    let t = clamp(x, -1.5, 1.5);
    if t <= 0.0 {
        return (t + 1.5) * (t + 1.5) / 4.5;
    }
    return 1.0 - (1.5 - t) * (1.5 - t) / 4.5;
}

// The two bilinear taps on one axis of the tent at `u` (in texels; texel k covers k to k + 1):
// the places of the two taps (x, y, in texels) and their weights (z, w; the sum is 1). The tent
// covers the texels k0 to k0 + 3 with k0 = floor(u - 1.5), each with the weight of the tent over
// it. The first tap reads k0 and k0 + 1 with the fraction of their weights between their
// middles, the second k0 + 2 and k0 + 3.
fn mod_tent_taps(u: f32) -> vec4f {
    let k = floor(u - 1.5);
    let w0 = mod_tent_cdf(k + 1.0 - u) - mod_tent_cdf(k - u);
    let w1 = mod_tent_cdf(k + 2.0 - u) - mod_tent_cdf(k + 1.0 - u);
    let w2 = mod_tent_cdf(k + 3.0 - u) - mod_tent_cdf(k + 2.0 - u);
    let w3 = mod_tent_cdf(k + 4.0 - u) - mod_tent_cdf(k + 3.0 - u);
    let a = w0 + w1;
    let b = w2 + w3;
    return vec4f(k + 0.5 + w1 / max(a, 1e-6), k + 2.5 + w3 / max(b, 1e-6), a, b);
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
