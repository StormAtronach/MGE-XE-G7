//! interface: mge-xe-wgsl 1
//! passes: dustfog
//! category: atmosphere
//! mgeflags: 14
//! variables: fogCenter vec3, fogRadius vec3, fogColor vec3, fogDensity f32

// The dust and the fog of Vapourmist 5.1.0 in interiors: the wgpu renderer's port of tew_dust.fx.
// Dust: vtastek v0.01a. Fog box: G7 and Safebox, adapted to MGEXE by tewlwolow.
// A ray from the eye marches through a grid of small moving motes; a hit in front of the scene
// adds a speck. Then the one box of fog that the mod's Lua sets goes over it, as three layers.
// The numbers that the .fx has as variables are constants here: the mod's Lua sets none of them.
// The Lua also sets waterlevel, but MGE XE writes its own value over it for each frame: here it is
// the renderer's too.
// The .fx reads depthframe with a linear filter; here it is read with point_clamp, a filter that
// depthframe takes.

// 0 is no motes, 20 the largest motes.
const DUST_DENSITY: f32 = 1.0;
const DUST_SIZE: f32 = 3.7;
const DUST_CELL_SIZE: f32 = 32.0;
const DUST_TIME_SCALE: f32 = 0.12;
const DUST_MOTION_SCALE: f32 = 6.0;

// The exponent of the shape: 1 a diamond, 2 a sphere, 4 and more a cube.
const DUST_SHAPE: f32 = 1.9;
const DUST_SHAPE_VARIATION: f32 = 0.35;

const DUST_MAX_STEPS: i32 = 128;
const DUST_MAX_DISTANCE: f32 = 1200.0;
const DUST_SURFACE_DISTANCE: f32 = 0.01;

const DUST_FADE_START: f32 = 20.0;
const DUST_FADE_END: f32 = 80.0;
const DUST_MATERIAL_BIAS: f32 = 0.4;
const DUST_OPACITY: f32 = 0.17;

// The colour of the dust where there is little fog.
const DUST_BASE_COLOR = vec3f(0.85, 0.82, 0.75);

// The dust gets less from the centre of the box up to this many heights of the box.
const DUST_HEIGHT_FALLOFF_RANGE: f32 = 1.5;
const DUST_HEIGHT_FALLOFF_STRENGTH: f32 = 0.65;

// How much larger the motes are near the floor, so that a short look down meets them.
const DUST_POOLING_BOOST: f32 = 1.5;

const DUST_GRID_ORIGIN = vec3f(-24900.0, -13000.0, 0.0);

const FOG_DENSITY_SCALE: f32 = 0.6;

// The place and the height of each fog layer, as parts of the height of the box.
const LAYER_CENTER_Z_FRAC = array<f32, 3>(-0.6, 0.2, 1.1);
const LAYER_RADIUS_Z_SCALE = array<f32, 3>(0.6, 1.0, 1.8);

const HEIGHT_FALLOFF_RATE: f32 = 0.0044;

// The slow noise that moves over the world.
const NOISE_SCALE: f32 = 0.00035;
const DRIFT_SPEED = vec2f(40.0, 22.0);
const DRIFT_MIN: f32 = 0.8;
const DRIFT_MAX: f32 = 1.2;

fn toView(tex: vec2f, depth: f32) -> vec3f {
    let res = rcpres();
    let invproj = 2.0 * tan(0.5 * radians(u.eyepos.w)) * vec2f(1.0, res.x / res.y);
    return vec3f(depth * (tex - 0.5) * invproj, depth);
}

// The way of the pixel in the world, 1 long along the view axis.
fn toWorld(tex: vec2f) -> vec3f {
    var v = vec3f(mview(0, 2), mview(1, 2), mview(2, 2));
    v += (1.0 / mproj(0, 0) * (2.0 * tex.x - 1.0)) * vec3f(mview(0, 0), mview(1, 0), mview(2, 0));
    v += (-1.0 / mproj(1, 1) * (2.0 * tex.y - 1.0)) * vec3f(mview(0, 1), mview(1, 1), mview(2, 1));
    return v;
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

// ---------------- dust ----------------

// The place in the grid of the motes of a point p relative to the eye: the cell is the whole
// part.
fn dustGrid(p: vec3f) -> vec3f {
    return (p + u.eyepos.xyz - DUST_GRID_ORIGIN - 2.0) / DUST_CELL_SIZE;
}

// The random number of the mote of a cell.
fn dustSeed(cell: vec3f) -> f32 {
    let h = fract(cell * 0.3183099 + 0.1) * 17.0;
    return fract(h.x * h.y * h.z * (h.x + h.y + h.z));
}

// How high a point p relative to the eye is over the centre of the fog box: 0 there and below,
// 1 at the end of the falloff.
fn dustHeight(p: vec3f) -> f32 {
    let above = max(0.0, p.z + u.eyepos.z - fogCenter().z);
    let range = max(1.0, fogRadius().z * DUST_HEIGHT_FALLOFF_RANGE);
    return smoothstep(0.0, 1.0, saturate(above / range));
}

fn sdSuperShape(p: vec3f, r: f32, n: f32) -> f32 {
    let q = pow(abs(p), vec3f(n));
    return pow(q.x + q.y + q.z, 1.0 / n) - r;
}

// The distance from p, relative to the eye, to the mote of its cell.
fn dustDistance(p: vec3f) -> f32 {
    let grid = dustGrid(p);
    let seed = dustSeed(floor(grid));
    var q = (fract(grid) - 0.5) * DUST_CELL_SIZE;

    // The mote moves in its cell, in a triangle wave.
    let time = u.sunvec.w * DUST_TIME_SCALE + seed * 6.2831;
    let phase = vec3f(-12450.0, -5200.0, 0.0) + time * vec3f(1.0, 1.3, 0.9);
    q -= (abs(fract(phase * 0.159155) * 4.0 - 2.0) - 1.0) * DUST_MOTION_SCALE;

    var radius = (0.1 + 0.4 * fract(seed * 43.123)) * DUST_SIZE;
    radius *= saturate(DUST_DENSITY / 20.0);
    radius *= mix(1.0 + DUST_POOLING_BOOST, 1.0, dustHeight(p));

    let shape_change = (fract(seed * 29.71) - 0.5) * 2.0 * DUST_SHAPE_VARIATION;
    return sdSuperShape(q, radius, max(1.0, DUST_SHAPE + shape_change));
}

// The distance along rd to the first mote, or more than max_range without one.
fn dustMarch(rd: vec3f, max_range: f32) -> f32 {
    var travelled = 0.0;
    for (var i = 0; i < DUST_MAX_STEPS; i++) {
        let to_mote = dustDistance(travelled * rd);
        if to_mote <= DUST_SURFACE_DISTANCE {
            return travelled;
        }

        // Half steps: the distance to the shape is not exact.
        travelled += max(to_mote, DUST_SURFACE_DISTANCE) * 0.5;
        if travelled > max_range {
            return travelled;
        }
    }
    return max_range + 1.0;
}

// The light that the dust adds, in linear values.
fn dustLight(ray: vec3f, scene_distance: f32) -> vec3f {
    // A mote behind the scene does not show, so the march ends at the scene.
    let rd = normalize(ray);
    let d = dustMarch(rd, min(DUST_MAX_DISTANCE, scene_distance));
    if d > DUST_MAX_DISTANCE || d > scene_distance {
        return vec3f(0.0);
    }

    let p = rd * d;
    let material = mix(0.85, 1.0, fract(dustSeed(floor(dustGrid(p))) * 37.719));
    let amount = smoothstep(DUST_FADE_START, DUST_FADE_END, d)
        * saturate(material - DUST_MATERIAL_BIAS)
        * DUST_OPACITY
        * mix(1.0, 1.0 - DUST_HEIGHT_FALLOFF_STRENGTH, dustHeight(p))
        * (1.0 - saturate(d / DUST_MAX_DISTANCE));

    let tint = mix(DUST_BASE_COLOR, fogColor(), saturate(fogDensity()));
    return tint * tint * amount;
}

// ---------------- fog ----------------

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
    let water = u.suncol.w - 5.0;
    let far_z = wpos.z + wdir.z * tF;
    if wpos.z > water && far_z < water {
        tF *= 1.0 - (water - far_z) / (wpos.z - far_z);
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

    return BoxFog(f * FOG_DENSITY_SCALE, tN);
}

// ---------------- the pass ----------------

@fragment fn dustfog(in: Quad) -> @location(0) vec4f {
    let tex = in.tex;
    let depth = textureSampleLevel(depthframe, point_clamp, tex, 0.0).r;
    var color = textureSampleLevel(lastshader, point_clamp, tex, 0.0).rgb;

    let pos = u.eyepos.xyz;
    let dir = toWorld(tex);
    let time = u.sunvec.w;

    // gamma -> linear
    color = pow(color, vec3f(2.2));

    color += dustLight(dir, length(toView(tex, depth)));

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
            var density = fog.density / length(radius) * fogDensity();

            // less fog in a layer above the centre of the box
            let above = max(0.0, center.z - fogCenter().z);
            density *= exp(-above * HEIGHT_FALLOFF_RATE);

            let entry = pos + dir * fog.near;
            let drift = noise2D((entry.xy + time * DRIFT_SPEED) * NOISE_SCALE);
            density *= mix(DRIFT_MIN, DRIFT_MAX, drift);

            color = mix(fogColor() * fogColor(), color, exp(-0.5 * density));
        }
    }

    // linear -> gamma
    color = pow(color, vec3f(1.0 / 2.2));

    // VPOS of the .fx is the whole number of the pixel.
    color += (interleavedGradientNoise(floor(in.position.xy)) - 0.5) / 128.0;

    return vec4f(color, 1.0);
}
