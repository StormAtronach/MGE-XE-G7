//! interface: mge-xe-wgsl 1
//! passes: draw
//! category: atmosphere
//! mgeflags: 9
//! variables: fogCenter vec3, fogRadius vec3, fogColor vec3, fogDensity f32

// The mist of Vapourmist 5.1.0 outdoors: the wgpu renderer's port of tew_fogbox.fx.
// Adapted to MGEXE by G7 and Safebox, modified by tewlwolow.
// The mod's Lua sets one box of fog; the shader draws it as three layers, one above the other.
// The .fx reads depthframe with a linear filter; here it is read with point_clamp, a filter that
// depthframe takes.

// The fog ends at this height, a little under the sea.
const WATER_LEVEL: f32 = -5.0;

// The place and the height of each layer, as parts of the height of the box.
const LAYER_CENTER_Z_FRAC = array<f32, 3>(-0.5, 0.0, 0.6);
const LAYER_RADIUS_Z_SCALE = array<f32, 3>(0.5, 0.85, 1.3);

const HEIGHT_FALLOFF_RATE: f32 = 0.0025;

// The slow noise that moves over the world.
const NOISE_SCALE: f32 = 0.00035;
const DRIFT_SPEED = vec2f(40.0, 22.0);
const DRIFT_MIN: f32 = 0.8;
const DRIFT_MAX: f32 = 1.2;

const SUN_GLOW_EXPONENT: f32 = 5.0;
const SUN_GLOW_STRENGTH: f32 = 0.15;

const FOG_OPACITY: f32 = 0.8;

// The way of the pixel in the world, 1 long along the view axis.
fn toWorld(tex: vec2f) -> vec3f {
    var v = vec3f(mview(0, 2), mview(1, 2), mview(2, 2));
    v += (1.0 / mproj(0, 0) * (2.0 * tex.x - 1.0)) * vec3f(mview(0, 0), mview(1, 0), mview(2, 0));
    v += (-1.0 / mproj(1, 1) * (2.0 * tex.y - 1.0)) * vec3f(mview(0, 1), mview(1, 1), mview(2, 1));
    return v;
}

struct BoxFog {
    density: f32,
    // The distance along the ray where it goes into the box.
    near: f32,
}

// The fog between the eye and the depth of the pixel, in a box with the centre p and the half
// size r: https://www.shadertoy.com/view/Ml3GR8
fn boxDensity(wpos: vec3f, wdir: vec3f, p: vec3f, r: vec3f, dbuffer: f32) -> BoxFog {
    let d = wdir;
    var o = wpos - p;

    // ray-box intersection
    let m = 1.0 / d;
    let n = m * o;
    let k = abs(m) * r;
    let ta = -n - k;
    let tb = -n + k;
    var tN = max(max(ta.x, ta.y), ta.z);
    var tF = min(min(tb.x, tb.y), tb.z);

    // not in the way, behind the eye or behind the scene
    if tN > tF || tF < 0.0 || tN > dbuffer {
        return BoxFog(0.0, 0.0);
    }

    tN = max(tN, 0.0);

    // The part under the water has no fog.
    let far_z = wpos.z + wdir.z * tF;
    if wpos.z > WATER_LEVEL && far_z < WATER_LEVEL {
        tF *= 1.0 - (WATER_LEVEL - far_z) / (wpos.z - far_z);
    }
    tF = min(tF, dbuffer);

    // The density is [1-(x/rx)^2] * [1-(y/ry)^2] * [1-(z/rz)^2]: a polynomial of degree 6 along
    // the ray, with an exact integral from the place where the ray goes into the box.
    o += tN * d;
    let a = 1.0 - (o * o) / (r * r);
    let b = -2.0 * (o * d) / (r * r);
    let c = -(d * d) / (r * r);

    let t1 = tF - tN;
    let t2 = t1 * t1;
    let t3 = t2 * t1;
    let t4 = t2 * t2;
    let t5 = t2 * t3;
    let t6 = t3 * t3;
    let t7 = t3 * t4;

    let f = (t1 / 1.0) * (a.x * a.y * a.z)
        + (t2 / 2.0) * (a.x * a.y * b.z + a.x * b.y * a.z + b.x * a.y * a.z)
        + (t3 / 3.0) * (a.x * a.y * c.z + a.x * b.y * b.z + a.x * c.y * a.z + b.x * a.y * b.z + b.x * b.y * a.z + c.x * a.y * a.z)
        + (t4 / 4.0) * (a.x * b.y * c.z + a.x * c.y * b.z + b.x * a.y * c.z + b.x * b.y * b.z + b.x * c.y * a.z + c.x * a.y * b.z + c.x * b.y * a.z)
        + (t5 / 5.0) * (a.x * c.y * c.z + b.x * b.y * c.z + b.x * c.y * b.z + c.x * a.y * c.z + c.x * b.y * b.z + c.x * c.y * a.z)
        + (t6 / 6.0) * (b.x * c.y * c.z + c.x * b.y * c.z + c.x * c.y * b.z)
        + (t7 / 7.0) * (c.x * c.y * c.z);

    return BoxFog(f, tN);
}

fn hash21(cell: vec2f) -> f32 {
    var p = fract(cell * vec2f(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}

fn noise2D(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);

    let a = hash21(i);
    let b = hash21(i + vec2f(1.0, 0.0));
    let c = hash21(i + vec2f(0.0, 1.0));
    let d = hash21(i + vec2f(1.0, 1.0));

    let s = f * f * (3.0 - 2.0 * f);
    return mix(mix(a, b, s.x), mix(c, d, s.x), s.y);
}

fn interleavedGradientNoise(pixel: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2f(0.06711056, 0.00583715))));
}

@fragment fn draw(in: Quad) -> @location(0) vec4f {
    let tex = in.tex;
    let depth = textureSampleLevel(depthframe, point_clamp, tex, 0.0).r;
    var color = textureSampleLevel(lastshader, point_clamp, tex, 0.0).rgb;

    let pos = u.eyepos.xyz;
    let dir = toWorld(tex);
    let time = u.sunvec.w;

    // gamma -> linear
    color = pow(color, vec3f(2.2));

    // the glow of the sun in the fog
    let sunpos = u.sunpos.xyz;
    var sun_dir = vec3f(0.0, 0.0, 1.0);
    if dot(sunpos, sunpos) > 0.0001 {
        sun_dir = normalize(sunpos);
    }
    let sun_dot = saturate(dot(normalize(dir), sun_dir));
    let sun_glow = pow(sun_dot, SUN_GLOW_EXPONENT) * SUN_GLOW_STRENGTH * saturate(u.eyevec.w);
    let lit_fog = saturate3(fogColor() * 0.65 + u.suncol.xyz * sun_glow);

    if fogDensity() > 0.0 {
        for (var i = 0; i < 3; i++) {
            var center = fogCenter();
            center.z += LAYER_CENTER_Z_FRAC[i] * fogRadius().z;

            var radius = fogRadius();
            radius.z *= LAYER_RADIUS_Z_SCALE[i];

            let fog = boxDensity(pos, dir, center, radius, depth);
            if fog.density <= 0.0 {
                continue;
            }
            var density = fog.density / length(radius) * fogDensity() * FOG_OPACITY;

            // less fog in a layer above the centre of the box
            let above = max(0.0, center.z - fogCenter().z);
            density *= exp(-above * HEIGHT_FALLOFF_RATE);

            let entry = pos + dir * fog.near;
            let drift = noise2D((entry.xy + time * DRIFT_SPEED) * NOISE_SCALE);
            density *= mix(DRIFT_MIN, DRIFT_MAX, drift);

            color = mix(lit_fog * lit_fog, color, exp(-0.8 * density));
        }
    }

    // linear -> gamma
    color = pow(max(color, vec3f(0.0)), vec3f(1.0 / 2.2));

    // VPOS of the .fx is the whole number of the pixel.
    color += (interleavedGradientNoise(floor(in.position.xy)) - 0.5) / 128.0;

    return vec4f(color, 1.0);
}
