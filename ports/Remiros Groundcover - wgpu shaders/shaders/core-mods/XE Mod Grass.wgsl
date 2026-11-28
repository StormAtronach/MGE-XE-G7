//! interface: mge-xe-core 1

// XE Mod Grass.wgsl: the looks of the grass shader of Remiros' Groundcover for the wgpu renderer
// of MGE XE, as a core mod. Put this file in Data Files/shaders/core-mods. The looks are Remiros'
// work, in MGE XE with Remiros' approval.
//
// Three looks, each on here. To turn one off, set its constant to false.
// - The soft end: near the end of the grass a blade sinks into the ground. The band starts at
//   5300 / 7300 of the end of the grass, and a noise moves it for each vertex. The numbers are
//   those of Remiros' shader for a grass range of 7300 units, scaled to the range of the frame.
// - The vertex colour sway: the red of the vertex colour weights the sway, so a part with no red
//   stays where it is (a root, a stone).
// - The wrap light: the sun light wraps past the side of a blade, and 0.4 of it comes through
//   from the back. With the vertex colour sway, only the parts with red over 0.5 get it; the
//   other parts are lit from one side.

const mod_soft_end: bool = true;
const mod_vertex_color_sway: bool = true;
const mod_wrap_lighting: bool = true;

// The wrap light: how far the light wraps past the side, its power, and the light through the
// back.
const mod_wrap_w: f32 = 0.6;
const mod_wrap_n: f32 = 1.5;
const mod_back_light: f32 = 0.4;

// How far a vertex sinks into the ground: `world` its place before the wind moves it, `eye` the
// place of the eye, `range` the end of the grass.
fn grass_sink(world: vec3f, eye: vec3f, range: f32) -> f32 {
    if !mod_soft_end {
        return 0.0;
    }
    let scale = range / 7300.0;
    let distance = length(world - eye) - 1900.0 * scale * clamp(bnoise(world.x + world.y), 0.0, 1.0);
    return 100.0 * smoothstep(5300.0 * scale, 7300.0 * scale, distance);
}

// The move of a vertex by the wind and the player, with the red of its vertex colour.
fn grass_sway(moved: vec2f, red: f32) -> vec2f {
    if mod_vertex_color_sway {
        return moved * red;
    }
    return moved;
}

// The sun light of a blade: `facing` for the side that the camera sees, `normal_light` for the
// vertex normal.
fn grass_light(facing: f32, normal_light: f32, red: f32) -> f32 {
    if !mod_wrap_lighting {
        // MGE XE's light: the other side gets a part (the back-scatter).
        var light = facing;
        if light < 0.0 {
            light *= -0.3;
        }
        return light;
    }
    if !mod_vertex_color_sway || red > 0.5 {
        // Remiros' wrap light, and the light through the back.
        let wrap = pow(clamp((facing + mod_wrap_w) / (1.0 + mod_wrap_w), 0.0, 1.0), mod_wrap_n) * (mod_wrap_n + 1.0) / (2.0 * (1.0 + mod_wrap_w)) + max(0.0, -facing) * mod_back_light;
        return max(0.0, wrap);
    }
    // A part without red: the light of one side.
    return max(0.0, normal_light);
}
