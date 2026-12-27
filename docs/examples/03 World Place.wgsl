//! interface: mge-xe-wgsl 1
//! passes: contours
//! category: scene
//! mgeflags: 9
//! variables: spacing f32 = 128, strength f32 = 0.6

// From a pixel to its place in the world, then lines of equal height on what the player sees.

// The direction from the eye through a place in the picture. Its part along the view axis is 1, so
// the direction times the depth is the way from the eye to the pixel.
fn view_ray(tex: vec2f) -> vec3f {
    let place = vec2f(2.0 * tex.x - 1.0, 1.0 - 2.0 * tex.y);
    let in_view = vec3f(place / vec2f(mproj(0, 0), mproj(1, 1)), 1.0);
    return (vec4f(in_view, 0.0) * u.mview).xyz;
}

@fragment fn contours(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let depth = textureSampleLevel(depthframe, point_clamp, in.tex, 0.0).r;
    let world = u.eyepos.xyz + view_ray(in.tex) * min(depth, 1e6);
    // `fwidth` needs uniform control flow, so it comes before every branch.
    let height = world.z / spacing();
    let width = max(fwidth(height), 1e-4);
    let to_line = abs(fract(height + 0.5) - 0.5);
    let line = (1.0 - smoothstep(width, 2.0 * width, to_line)) * strength();
    let near = step(depth, 30000.0);
    return vec4f(mix(picture.rgb, vec3f(1.0, 0.5, 0.1), line * near), picture.a);
}
