//! part: land

// The casters write only the depth from the sun: the shadow map is a depth texture
// (`shadow.rs`), with the depth 0 at the sun and 1 at the far end of the cascade's range. A
// caster nearer to the sun than the near plane: with the unclipped depth its pixels get the
// depth 0; else the range reaches far enough toward the sun (`shadow::unclipped_depth`).

@vertex fn vs(@location(0) position: vec3f, @location(1) normal: vec4f, @location(2) color: vec4f) -> @builtin(position) vec4f {
    return clip_of(position);
}
//! part: statics


struct In {
    @location(0) position: vec4f,
    @location(1) normal: vec4f,
    @location(2) color: vec4f,
    @location(3) coordinate: vec2f,
    @location(4) world0: vec4f,
    @location(5) world1: vec4f,
    @location(6) world2: vec4f,
    @location(7) world3: vec4f,
    @location(8) subset: vec4f,
}

struct Out {
    @builtin(position) position: vec4f,
    @location(0) coordinate: vec2f,
    @location(2) @interpolate(flat) bounds: vec4f,
    @location(3) @interpolate(flat) alpha_test: f32,
}

@vertex fn vs(in: In) -> Out {
    var out: Out;
    let world = in.position.x * in.world0.xyz + in.position.y * in.world1.xyz + in.position.z * in.world2.xyz + in.world3.xyz;
    out.position = clip_of(world);
    out.coordinate = in.coordinate;
    if in.subset.z > 0.5 {
        out.coordinate.y += fract(0.08 * set_values.handoff.x);
    }
    out.bounds = palettes[u32(in.subset.x) + u32(in.position.w)];
    out.alpha_test = in.subset.y;
    return out;
}

// The alpha test of a caster; the depth goes to the map with no colour.
@fragment fn fs(in: Out) {
    if in.alpha_test > 0.5 {
        let scale = in.bounds.yw - in.bounds.zx;
        let atlas = in.bounds.zx + fract(in.coordinate) * scale;
        let texel = textureSampleGrad(base_texture, base_sampler, atlas, dpdx(in.coordinate) * scale, dpdy(in.coordinate) * scale);
        if texel.a < 180.0 / 255.0 {
            discard;
        }
    }
}
