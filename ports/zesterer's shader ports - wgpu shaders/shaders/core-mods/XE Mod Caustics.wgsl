//! interface: mge-xe-core 1

// XE Mod Caustics.wgsl: the light under the sea and the water line on the shore, for the wgpu
// renderer of MGE XE, as a core mod. Put this file in Data Files/shaders/core-mods. It is a file
// of the pack "zesterer's shader ports".
//
// This is our own code. We wrote it from the descriptions of the techniques of zesterer's
// openmw-shaders on a page of our team (the light absorption under water, and the water line on
// beaches), not from their code (the owner's decision D1226). No code and no comment of their
// shaders is in this file. The numbers that come from a description are noted where they are.
//
// The pass of the sea caustics multiplies the picture at each pixel near or under the level of
// the sea by the factor of `caustics_factor`, before the plane of the sea draws over it. Three
// looks, each on here. To turn one off, set its constant to false. The built-in caustics stay.
// - The absorption: the light that reaches a pixel under the water gets less with the depth of
//   the pixel under the water line, by exp(-k * depth) for each colour, with k high for red, low
//   for green and very low for blue (the absorption of clear water). This is the depth under the
//   water line only, not the path of the view: the underwater fog of the renderer already gives
//   the path of the view.
// - The water line: a water height on the shore that moves with the time, a few units up and
//   down. Under it the ground gets a blue tint near the line, and a thin band just under it gets
//   brighter (the froth).
// - The wet band: between the water height now and the water height a short time before, where
//   the wave went back, the ground is darker (wet sand). The description makes the wet sand
//   shinier; this pass has the picture only, with no material, so it makes it darker.
// All three go out with the caustics, at the view range of the game.
//
// The factor multiplies the colour of the picture, so the froth can make a pixel at most twice
// as bright (the pass draws once at a caustics intensity of 1 or less).

const mod_absorption: bool = true;
const mod_water_line: bool = true;
const mod_wet_band: bool = true;

// The units of the world for each metre (the usual 70; the description gives about 0.014 m for
// each unit).
const mod_units_per_metre: f32 = 70.0;
// The absorption of clear water for each metre, red, green and blue (published values for
// about 650, 550 and 450 nm), times a strength for the look of the game.
const mod_absorption_per_metre: vec3f = vec3f(0.35, 0.06, 0.01);
const mod_absorption_strength: f32 = 1.0;

// The most height of the water line above the level of the sea, in units (the description gives
// 3 to 10).
const mod_wave_height: f32 = 6.0;
// The depth of the froth band under the water line, and the most brightness of the froth.
const mod_froth_depth: f32 = 3.0;
const mod_froth: f32 = 0.6;
// The depth under the water line where the blue tint ends, and the tint at the line.
const mod_tint_depth: f32 = 40.0;
const mod_tint: vec3f = vec3f(0.85, 0.95, 1.05);
// How long before now the wave of the wet band is, in units of the time of the waves, and how
// dark the wet band is.
const mod_wet_delay: f32 = 1.2;
const mod_wet: f32 = 0.8;

// The height of the water line at the place `xy` at the time `t`, -mod_wave_height to
// mod_wave_height: a slow wave in time, with a phase that changes slowly along the shore.
fn mod_water_height(xy: vec2f, t: f32) -> f32 {
    let phase = sin(xy.x * 0.0021 + t * 0.13) + sin(xy.y * 0.0017 - t * 0.11);
    let wave = 0.7 * sin(t * 0.9 + phase) + 0.3 * sin(t * 0.37 + 0.5 * phase);
    return mod_wave_height * wave;
}

// The factor of the absorption, the tint, the froth and the wet band, before the fade.
fn mod_water_light(p: CausticsPixel) -> vec3f {
    let t = caustics_time();
    let line = select(0.0, mod_water_height(p.under.xy, t), mod_water_line || mod_wet_band);
    // The depth under the water line now, in units: 0 above it.
    let depth = max(line - p.under.z, 0.0);
    var light = vec3f(1.0);
    if mod_absorption {
        light *= exp(-mod_absorption_per_metre * mod_absorption_strength * (depth / mod_units_per_metre));
    }
    if mod_water_line {
        // Each look starts at 0 at the line, so the line has no hard edge.
        let tint = smoothstep(0.0, mod_froth_depth, depth) * (1.0 - smoothstep(mod_froth_depth, mod_tint_depth, depth));
        light *= mix(vec3f(1.0), mod_tint, tint);
        let froth = smoothstep(0.0, 0.5 * mod_froth_depth, depth) * (1.0 - smoothstep(0.5 * mod_froth_depth, 2.0 * mod_froth_depth, depth));
        light *= 1.0 + mod_froth * froth;
    }
    if mod_wet_band {
        // Above the line now and under the line of a short time before, with soft edges.
        let before = mod_water_height(p.under.xy, t - mod_wet_delay);
        let wet = smoothstep(line, line + 1.0, p.under.z) * (1.0 - smoothstep(before - 1.0, before, p.under.z));
        light *= mix(1.0, mod_wet, wet);
    }
    return light;
}

// The factor that multiplies the picture at a pixel near or under the sea.
fn caustics_factor(p: CausticsPixel) -> vec3f {
    let water = mix(vec3f(1.0), mod_water_light(p), p.fade);
    return (1.0 + p.caustics) * water;
}

// How far above the level of the sea the pass covers: the highest water line.
fn caustics_reach() -> f32 {
    if mod_water_line || mod_wet_band {
        return mod_wave_height;
    }
    return 0.0;
}
