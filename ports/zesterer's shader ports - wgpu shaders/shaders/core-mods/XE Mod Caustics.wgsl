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
// The bright lines of the renderer's caustics take the sun of the weather, not the game's sun
// under water, which the game mixes with the colour of the water (`mod_open_sun_gain`).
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
// The most gain of the lines from the sun of the weather, and the most weight of the colour of
// the water in the game's sun for which the gain is taken.
const mod_most_gain: f32 = 8.0;
const mod_most_weight: f32 = 0.99;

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

// The gain of the bright lines of the caustics for each colour: the sun of the weather over the
// sun of the game. Under water the game mixes its sun with the colour of the water
// (Morrowind.ini [Weather] Underwater Color Weight, 0.85 by default), so its sun is about a
// quarter of the weather's at noon, and the picture that the factor multiplies is lit by it. The
// lines are light of the sun through the waves, so they take the sun of the weather (the owner's
// choice "Undimmed sun"). Above the water, and with no sun, the gain is 1.
fn mod_open_sun_gain() -> vec3f {
    let weight = caustics_underwater_weight();
    // At a weight near 1 the game's sun holds almost nothing of the weather's.
    if weight <= 0.0 || weight > mod_most_weight {
        return vec3f(1.0);
    }
    let sun = caustics_sun_color();
    let open = max((sun - weight * caustics_underwater_color()) / (1.0 - weight), vec3f(0.0));
    return min(open / max(sun, vec3f(1e-3)), vec3f(mod_most_gain));
}

// The factor that multiplies the picture at a pixel near or under the sea. The bright part of
// the built-in term takes the gain; its dark part (the shade between the lines, a share of the
// light that is there) stays as it is. A factor is at most 2 to the power of the draws of the
// pass, which come from the strength (two draws, a factor of 4, at an intensity of 50): a
// brighter line is cut there.
fn caustics_factor(p: CausticsPixel) -> vec3f {
    let water = mix(vec3f(1.0), mod_water_light(p), p.fade);
    let lines = max(p.caustics, 0.0) * mod_open_sun_gain() + min(p.caustics, 0.0);
    return (1.0 + lines) * water;
}

// How far above the level of the sea the pass covers: the highest water line.
fn caustics_reach() -> f32 {
    if mod_water_line || mod_wet_band {
        return mod_wave_height;
    }
    return 0.0;
}
