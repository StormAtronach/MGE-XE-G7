//! interface: mge-xe-water-wgsl 1

// A water shader: the standard water with white foam where it is shallow. It goes into
// `Data Files/shaders/water/`, and a surface uses it when its look has `shader=water_foam`.
fn water_shader(surface: WaterSurface) -> vec4f {
    let look = surface_look(surface);
    var shade = shade_water(surface, look);
    let wave = 0.5 + 0.5 * sin(surface.world.x * 0.05 + surface.world.y * 0.04 + water_time());
    let foam = 1.0 - smoothstep(4.0, 12.0 + 8.0 * wave, shade.water_depth);
    let white = fog_apply(vec3f(0.85), shade.fog);
    shade.colour = mix(shade.colour, white, 0.7 * foam);
    return finish_water(surface, shade, look);
}
