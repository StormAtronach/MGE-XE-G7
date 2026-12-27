//! interface: mge-xe-wgsl 1
//! passes: pulse
//! category: final
//! variables: amount f32 = 0, colour vec3 = 0.6 0 0

// A red edge that a mod turns on from Lua. See "07 Lua Pulse.lua".
@fragment fn pulse(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let edge = smoothstep(0.3, 0.8, length(in.tex - 0.5));
    return vec4f(mix(picture.rgb, colour(), edge * saturate(amount())), picture.a);
}
