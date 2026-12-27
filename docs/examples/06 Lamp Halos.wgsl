//! interface: mge-xe-wgsl 1
//! passes: halos
//! category: lens
//! variables: strength f32 = 0.15, size f32 = 0.08

// A soft halo at each lamp that the eye can see.
@fragment fn halos(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let shape = vec2f(mproj(1, 1) / mproj(0, 0), 1.0);
    var glow = vec3f(0.0);
    for (var i = 0u; i < frame_light_info.count; i++) {
        let light = frame_lights[i];
        // Type 1 is a point light.
        if light.position.w != 1.0 {
            continue;
        }
        let from_eye = light.position.xyz + frame_light_info.offset.xyz;
        let depth = dot(from_eye, u.eyevec.xyz);
        if depth < 50.0 {
            continue;
        }
        let in_view = (u.mview * vec4f(from_eye, 0.0)).xy;
        let place = in_view / depth * vec2f(mproj(0, 0), mproj(1, 1));
        let tex = vec2f(0.5 + 0.5 * place.x, 0.5 - 0.5 * place.y);
        // The list also has lamps behind a wall, so compare with the depth at the lamp.
        let behind = textureSampleLevel(depthframe, point_clamp, tex, 0.0).r;
        if behind < depth - 40.0 {
            continue;
        }
        let away = length((in.tex - tex) * shape) / size();
        glow += light.diffuse.rgb * exp(-away * away * 4.0) * (1.0 - smoothstep(2000.0, 6000.0, depth));
    }
    return vec4f(picture.rgb + glow * strength(), picture.a);
}
