//! interface: mge-xe-wgsl 1
//! passes: tint
//! category: final
//! variables: strength f32 = 0.5, colour vec3 = 1 0.8 0.6

// The smallest useful shader: one pass that reads the picture and gives it back in another colour.
@fragment fn tint(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let tinted = picture.rgb * colour();
    return vec4f(mix(picture.rgb, tinted, strength()), picture.a);
}
