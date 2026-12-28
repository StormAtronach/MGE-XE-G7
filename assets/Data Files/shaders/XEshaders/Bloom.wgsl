//! interface: mge-xe-wgsl 1
//! title: Bloom
//! passes: prefilter /2 f16, down /4 f16, down /8 f16, down /16 f16, down /32 f16, down /64 f16, up4 /32 f16, up3 /16 f16, up2 /8 f16, up1 /4 f16, up0 /2 f16, combine
//! category: sensor
//! variables: intensity f32 = 0.12, spread f32 = 1.5, limit f32 = 1
//! settings: intensity, spread, limit

// The bloom of what gives light of its own (`glowframe`): lamps, flames, lava, magic. A white wall
// in the sun gives none, and the sky and the sun give none.
// `spread` is the weight of each level against the level of half its width: more than 1 makes the
// halo wide. `intensity` is the strength of the bloom, and `limit` is how much a bright bloom is
// held back: it stays under 1 / limit.

fn at(t: vec2f) -> vec3f {
    return textureSampleLevel(lastpass, linear_clamp, t, 0.0).rgb;
}

// The 13 taps of a downsample by two: the centre, the four corners of the texel, and the
// four corners of the four texels around (the source is twice the size of the target).
fn down13(tex: vec2f, rcp: vec2f) -> vec3f {
    let a = at(tex + rcp * vec2f(-2.0, -2.0));
    let b = at(tex + rcp * vec2f(0.0, -2.0));
    let c = at(tex + rcp * vec2f(2.0, -2.0));
    let d = at(tex + rcp * vec2f(-2.0, 0.0));
    let e = at(tex);
    let f = at(tex + rcp * vec2f(2.0, 0.0));
    let g = at(tex + rcp * vec2f(-2.0, 2.0));
    let h = at(tex + rcp * vec2f(0.0, 2.0));
    let i = at(tex + rcp * vec2f(2.0, 2.0));
    let j = at(tex + rcp * vec2f(-1.0, -1.0));
    let k = at(tex + rcp * vec2f(1.0, -1.0));
    let l = at(tex + rcp * vec2f(-1.0, 1.0));
    let m = at(tex + rcp * vec2f(1.0, 1.0));
    return e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125;
}

// A 3 x 3 tent over the source, which is half the size of the target.
fn tent9(tex: vec2f, rcp: vec2f) -> vec3f {
    var sum = at(tex) * 4.0;
    sum += (at(tex + rcp * vec2f(-1.0, 0.0)) + at(tex + rcp * vec2f(1.0, 0.0)) + at(tex + rcp * vec2f(0.0, -1.0)) + at(tex + rcp * vec2f(0.0, 1.0))) * 2.0;
    sum += at(tex + rcp * vec2f(-1.0, -1.0)) + at(tex + rcp * vec2f(1.0, -1.0)) + at(tex + rcp * vec2f(-1.0, 1.0)) + at(tex + rcp * vec2f(1.0, 1.0));
    return sum / 16.0;
}

fn glow(tex: vec2f) -> vec3f {
    return textureSampleLevel(glowframe, linear_clamp, tex, 0.0).rgb;
}

// The first level: the light of its own at half size.
@fragment fn prefilter(in: Quad) -> @location(0) vec4f {
    let rcp = rcpres();
    let tex = in.tex;
    let a = glow(tex + rcp * vec2f(-2.0, -2.0));
    let b = glow(tex + rcp * vec2f(0.0, -2.0));
    let c = glow(tex + rcp * vec2f(2.0, -2.0));
    let d = glow(tex + rcp * vec2f(-2.0, 0.0));
    let e = glow(tex);
    let f = glow(tex + rcp * vec2f(2.0, 0.0));
    let g = glow(tex + rcp * vec2f(-2.0, 2.0));
    let h = glow(tex + rcp * vec2f(0.0, 2.0));
    let i = glow(tex + rcp * vec2f(2.0, 2.0));
    let j = glow(tex + rcp * vec2f(-1.0, -1.0));
    let k = glow(tex + rcp * vec2f(1.0, -1.0));
    let l = glow(tex + rcp * vec2f(-1.0, 1.0));
    let m = glow(tex + rcp * vec2f(1.0, 1.0));
    return vec4f(e * 0.125 + (a + c + g + i) * 0.03125 + (b + d + f + h) * 0.0625 + (j + k + l + m) * 0.125, 1.0);
}

// The next level: half the size of the pass before.
@fragment fn down(in: Quad) -> @location(0) vec4f {
    return vec4f(down13(in.tex, target_rcpres() * 0.5), 1.0);
}

// Up the chain: the wider level, smoothed by the tent and weighted, plus the level of this size.
@fragment fn up4(in: Quad) -> @location(0) vec4f {
    return vec4f(tent9(in.tex, target_rcpres() * 2.0) * spread() + textureSampleLevel(pass4, linear_clamp, in.tex, 0.0).rgb, 1.0);
}
@fragment fn up3(in: Quad) -> @location(0) vec4f {
    return vec4f(tent9(in.tex, target_rcpres() * 2.0) * spread() + textureSampleLevel(pass3, linear_clamp, in.tex, 0.0).rgb, 1.0);
}
@fragment fn up2(in: Quad) -> @location(0) vec4f {
    return vec4f(tent9(in.tex, target_rcpres() * 2.0) * spread() + textureSampleLevel(pass2, linear_clamp, in.tex, 0.0).rgb, 1.0);
}
@fragment fn up1(in: Quad) -> @location(0) vec4f {
    return vec4f(tent9(in.tex, target_rcpres() * 2.0) * spread() + textureSampleLevel(pass1, linear_clamp, in.tex, 0.0).rgb, 1.0);
}
@fragment fn up0(in: Quad) -> @location(0) vec4f {
    return vec4f(tent9(in.tex, target_rcpres() * 2.0) * spread() + textureSampleLevel(pass0, linear_clamp, in.tex, 0.0).rgb, 1.0);
}

// The picture plus the bloom. The limit works on the brightest channel, so the hue stays. A pixel
// that is bright already takes less: else a large flame near the camera blooms onto itself and
// turns plain white.
@fragment fn combine(in: Quad) -> @location(0) vec4f {
    let scene = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let bloom = tent9(in.tex, rcpres() * 2.0) * intensity();
    let brightest = max(bloom.r, max(bloom.g, bloom.b));
    let level = saturate(max(scene.r, max(scene.g, scene.b)));
    let room = 1.0 - level * level * level;
    return vec4f(scene.rgb + bloom * room / (1.0 + limit() * brightest), scene.a);
}
