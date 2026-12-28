//! interface: mge-xe-wgsl 1
//! title: CRT screen (curved)
//! passes: crt
//! category: final
//! variables: curve f32 = 1, curve_zoom f32 = 0.25, bloom_strength f32 = 0.8, blur_strength f32 = 0.2, black_level f32 = 0.05, refresh_line f32 = 1, scanline_strength f32 = 0.3, grain f32 = 0.02
//! settings: curve, curve_zoom, bloom_strength, blur_strength, black_level, refresh_line, scanline_strength, grain

// CRT Zoomed Out.wgsl: the wgpu renderer's port of CRT Zoomed Out.fx of the mod CRT Shader (md5 0be43971). The switches
// and strengths of the .fx are settings here, with the values of the file as it ships. A part of
// the .fx that has a strength has no switch of its own: 0 turns it off. The overscan is not
// ported: it is off in both files of the mod.

//------------------------------------------------------------
// Settings - Curve
const CURVE_INTENSITY = 1.0;

// Settings - Bloom
const BLOOM_OFFSET = 0.0015;

// Settings - Blur
const BLUR_MULTIPLIER = 1.05;
const BLUR_OFFSET = 0.003;

// Settings - Blacklevel: `black_level` is the floor. The .fx has 0.05 where its switch is on.

//------------------------------------------------------------

fn crt_read(uv: vec2f) -> vec3f {
    return textureSampleLevel(lastshader, linear_clamp, uv, 0.0).rgb;
}

fn transform_curve(uv_in: vec2f) -> vec2f {
    var uv = uv_in - 0.5; // off the centre of the screen
    let r = (uv.x * uv.x + uv.y * uv.y) * CURVE_INTENSITY; // the ratio
    uv *= 4.2 + r; // apply the ratio
    uv *= curve_zoom(); // zoom
    return uv + 0.5; // back to the centre
}

fn bloom(color: vec3f, uv: vec2f) -> vec3f {
    let b = color - crt_read(uv + vec2f(-BLOOM_OFFSET, 0.0));
    let mask = b * bloom_strength();
    return saturate3(color + mask);
}

// blurWeights of the .fx; the weight of the centre is 0.102.
fn blur_weight(i: i32) -> f32 {
    switch i {
        case 1: { return 0.092; }
        case 2: { return 0.081; }
        case 3: { return 0.071; }
        case 4: { return 0.061; }
        case 5: { return 0.051; }
        case 6: { return 0.041; }
        case 7: { return 0.031; }
        case 8: { return 0.021; }
        default: { return 0.0; }
    }
}

fn blur_h(uv: vec2f) -> vec3f {
    var screen = crt_read(uv) * 0.102;
    for (var i = 1; i < 9; i++) {
        screen += crt_read(uv + vec2f(f32(i) * BLUR_OFFSET, 0.0)) * blur_weight(i);
    }
    for (var i = 1; i < 9; i++) {
        screen += crt_read(uv + vec2f(-f32(i) * BLUR_OFFSET, 0.0)) * blur_weight(i);
    }
    return screen * BLUR_MULTIPLIER;
}

fn blur_v(uv: vec2f) -> vec3f {
    var screen = crt_read(uv) * 0.102;
    for (var i = 1; i < 9; i++) {
        screen += crt_read(uv + vec2f(0.0, f32(i) * BLUR_OFFSET)) * blur_weight(i);
    }
    for (var i = 1; i < 9; i++) {
        screen += crt_read(uv + vec2f(0.0, -f32(i) * BLUR_OFFSET)) * blur_weight(i);
    }
    return screen * BLUR_MULTIPLIER;
}

fn blur(color: vec3f, uv: vec2f) -> vec3f {
    let b = (blur_h(uv) + blur_v(uv)) / 2.0 - color;
    let mask = b * blur_strength();
    return saturate3(color + mask);
}

fn blacklevel(color_in: vec3f) -> vec3f {
    let level = vec3f(black_level());
    var color = color_in - level;
    color = saturate3(color);
    color += level;
    return saturate3(color);
}

// fmod of HLSL: the remainder with the sign of x (WGSL's % on floats is the same).
fn refresh_lines(color_in: vec3f, uv: vec2f, time: f32) -> vec3f {
    var color = color_in;
    let time_over = (time / 5.0) % 1.5 - 0.5;
    let tint = time_over - uv.y;
    if uv.y > time_over && uv.y - 0.03 < time_over {
        color += vec3f(tint * 2.0);
    }
    return saturate3(color);
}

fn square_wave(y: f32) -> f32 {
    return 1.0 - (y % 2.0) * scanline_strength();
}

// The .fx has a branch for dark pixels behind "&& false": it never runs, and is not ported.
fn with_scanlines(color: vec3f, pos: vec2f) -> vec3f {
    let wave = square_wave(pos.y);
    return saturate3(color * wave);
}

// The grain lookup table.
const A0 = 0.151015505647689;
const A1 = -0.5303572634357367;
const A2 = 1.365020122861334;
const B0 = 0.132089632343748;
const B1 = -0.7607324991323768;

fn permute(x_in: f32) -> f32 {
    let x = x_in * (34.0 * x_in + 1.0);
    return 289.0 * fract(x * 1.0 / 289.0);
}

fn film_grain(color: vec3f, uv: vec2f, time: f32) -> vec3f {
    let m = vec3f(uv, (time % 5.0) / 5.0) + 1.0;
    var state = permute(permute(m.x) + m.y) + m.z;
    // rand(state) of the .fx: permute the state, then its fraction over 41.
    state = permute(state);
    let p = 0.95 * fract(state / 41.0) + 0.025;
    let q = p - 0.5;
    let r2 = q * q;
    let g = q * (A2 + (A1 * r2 + A0) / (r2 * r2 + B1 * r2 + B0));
    return saturate3(color + vec3f(grain() * g));
}

@fragment fn crt(in: Quad) -> @location(0) vec4f {
    let time = u.sunvec.w;
    // VPOS of Direct3D 9: the integer coordinate of the pixel.
    let pos = floor(in.position.xy);
    var uv = in.tex;

    if curve() > 0.5 {
        uv = transform_curve(uv);
        // The outer box
        if uv.x < -0.025 || uv.y < -0.025 { return vec4f(0.0, 0.0, 0.0, 1.0); }
        if uv.x > 1.025 || uv.y > 1.025 { return vec4f(0.0, 0.0, 0.0, 1.0); }
        // The bezel
        if uv.x < -0.015 || uv.y < -0.015 { return vec4f(0.03, 0.03, 0.03, 1.0); }
        if uv.x > 1.015 || uv.y > 1.015 { return vec4f(0.03, 0.03, 0.03, 1.0); }
        // The border of the screen
        if uv.x < -0.001 || uv.y < -0.001 { return vec4f(0.0, 0.0, 0.0, 1.0); }
        if uv.x > 1.001 || uv.y > 1.001 { return vec4f(0.0, 0.0, 0.0, 1.0); }
    }

    // The screen uv is the glass of the CRT; without the overscan it is the uv of the reads.
    let screen_uv = uv;
    var color = textureSampleLevel(lastshader, linear_clamp, uv, 0.0);

    color = vec4f(bloom(color.rgb, uv), color.a);
    color = vec4f(blur(color.rgb, uv), color.a);
    color = vec4f(blacklevel(color.rgb), color.a);
    if refresh_line() > 0.5 {
        color = vec4f(refresh_lines(color.rgb, screen_uv, time), color.a);
    }
    color = vec4f(with_scanlines(color.rgb, pos), color.a);
    color = vec4f(film_grain(color.rgb, screen_uv, time), color.a);
    return color;
}
