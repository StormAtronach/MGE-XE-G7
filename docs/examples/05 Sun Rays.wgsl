//! interface: mge-xe-wgsl 1
//! passes: march /2 f16, blend
//! category: atmosphere
//! mgeflags: 9
//! variables: strength f32 = 0.25

// Rays of light in the air. The first pass walks along the view ray at half size and counts how much
// of it the sun reaches. The second pass adds the result to the picture at full size.

const STEPS: i32 = 16;

fn view_ray(tex: vec2f) -> vec3f {
    let place = vec2f(2.0 * tex.x - 1.0, 1.0 - 2.0 * tex.y);
    let in_view = vec3f(place / vec2f(mproj(0, 0), mproj(1, 1)), 1.0);
    return (vec4f(in_view, 0.0) * u.mview).xyz;
}

// A different start for each pixel turns the bands between the steps into fine noise.
fn noise(pixel: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2f(0.06711056, 0.00583715))));
}

@fragment fn march(in: Quad) -> @location(0) vec4f {
    let depth = textureSampleLevel(depthframe, point_clamp, in.tex, 0.0).r;
    // Past the end of the shadow map `sun_shadow` gives 1, so the walk stops there. The end is 0 in a
    // frame without a shadow map.
    let end = min(depth, sun_shadow_end());
    if end <= 0.0 {
        return vec4f(0.0);
    }
    let ray = view_ray(in.tex);
    let start = noise(in.position.xy);
    var lit = 0.0;
    for (var i = 0; i < STEPS; i++) {
        let along = end * (f32(i) + start) / f32(STEPS);
        // The point is less the eye, as `sun_shadow` wants it.
        lit += sun_shadow(ray * along);
    }
    let thickness = 1.0 - exp(-end / 4000.0);
    return vec4f(vec3f(lit / f32(STEPS) * thickness), 1.0);
}

@fragment fn blend(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let light = textureSampleLevel(lastpass, linear_clamp, in.tex, 0.0).r;
    // More light when the player looks towards the sun.
    let towards = saturate(dot(normalize(view_ray(in.tex)), -u.sunvec.xyz));
    let glow = light * strength() * (0.2 + 0.8 * pow(towards, 8.0));
    return vec4f(picture.rgb + u.suncol.rgb * glow * u.eyevec.w, picture.a);
}
