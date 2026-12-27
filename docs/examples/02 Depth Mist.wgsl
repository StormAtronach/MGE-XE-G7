//! interface: mge-xe-wgsl 1
//! passes: mist
//! category: atmosphere
//! mgeflags: 9
//! variables: density f32 = 0.0003, reach f32 = 20000

// Mist that gets thicker with the distance. `mgeflags: 9` is 1 (a plain interior) plus 8 (under
// water): the shader does not run there.
@fragment fn mist(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    // The distance along the view axis in game units. The sky has 1e38, so limit it.
    let depth = min(textureSampleLevel(depthframe, point_clamp, in.tex, 0.0).r, reach());
    let kept = exp(-depth * density());
    return vec4f(mix(u.fognearcol.rgb, picture.rgb, kept), picture.a);
}
