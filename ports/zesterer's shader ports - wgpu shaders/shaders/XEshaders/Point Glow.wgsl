//! interface: mge-xe-wgsl 1
//! passes: glow
//! category: scene
//! mgeflags: 8
//! variables: intensity f32 = 0.35, falloff f32 = 1.175, spread f32 = 0.6, core f32 = 42, reach f32 = 5000, near_start f32 = 50, near_full f32 = 100, near_floor f32 = 0.2, radius_cut f32 = 1, spot_lights f32 = 0, mist_spread f32 = 0
//! settings: intensity, falloff, spread, core, reach, near_start, near_full, near_floor, radius_cut, spot_lights, mist_spread

// Point Glow.wgsl: a soft halo in the air around each light, for the wgpu renderer of MGE XE. A
// file of the pack "zesterer's shader ports". Put this file in Data Files/shaders/XEshaders and
// add "Point Glow" to the shader chain. The halo lights no surface: it is added to the picture.
//
// This is our own code. We wrote it from the description of the point glow of zesterer's mod
// Volumetric Clouds & Mist on a page of our team, not from their code (the owner's decision
// D1226). No code and no comment of their shader is in this file. Their repository has no
// licence file. The defaults of core and falloff are the documented default settings of their
// mod. The other defaults below are equal to its documented defaults.
//
// The settings are kept between game sessions in Point Glow.values.toml beside this file. A
// line of Lua sets one, for example mge.shaders.find({ name = "Point Glow" }).intensity = 0.5:
//   intensity    the strength of the halo (0.35)
//   falloff      the power of the squared distance in the profile: above 1, the halo falls a
//                little faster than 1 over the distance squared (1.175)
//   spread       the power of the profile: below 1, a wider and softer halo with a lower peak (0.6)
//   core         the least distance of the profile, in units of the game: the peak stays finite
//                at the light (42)
//   reach        lights farther along the view than this get no halo (5000)
//   near_start   a light nearer to the eye than this has the halo at near_floor (50)
//   near_full    a light farther from the eye than this has the full halo (100)
//   near_floor   the halo of a light near the eye, for the light that the player holds (0.2)
//   radius_cut   1: no halo outside the radius of the light, and a soft edge to 0 at it; 0: no cut
//   spot_lights  1: spot lights get a halo too; 0: point lights only
//   mist_spread  outside, a wider and dimmer halo in misty weather; 0 turns it off. The mist of
//                each weather is our own table in halo_mist
//
// Notes:
// - The lights are those of the frame: the lights that are on in the active cells whose sphere
//   meets the view, the nearest 64 (POST_SHADERS.md, "What a shader has").
// - The pass has no occlusion: a light just behind a thin wall, inside its radius, puts a halo on
//   the wall.
// - With Eternal Shine in the same chain, two glows add on one light. Use one of the two.
// - No halo under the water (mgeflags 8).

// The brightness of the profile: the profile's peak is small, so a large number gives the halo
// its strength with an intensity near 1.
const HALO_BRIGHTNESS: f32 = 100.0;

// A light of type `kind` (1 point, 2 spot, 3 directional) gets a halo: point lights, and spot
// lights when `spots`.
fn halo_takes(kind: f32, spots: bool) -> bool {
    if kind > 2.5 {
        return false;
    }
    return kind < 1.5 || spots;
}

// The radius of the cut: the game's light radius, or the range for a light without one; 0 for
// no cut.
fn halo_radius(game_radius: f32, range: f32, cut: bool) -> f32 {
    if !cut {
        return 0.0;
    }
    if game_radius > 0.0 {
        return game_radius;
    }
    return max(range, 0.0);
}

// The halo of one light at a pixel, without its colour. `centre` is the light relative to the
// eye, `dir` the eye ray (length 1), `far` the distance along the ray to the surface of the
// pixel, `radius` the cut (0 for none). `shape` is (core, falloff, spread, reach) and `near` is
// (near_start, near_full, near_floor).
fn halo_strength(centre: vec3f, dir: vec3f, far: f32, radius: f32, shape: vec4f, near: vec3f) -> f32 {
    // The point of the ray nearest to the light, between the eye and the surface: a light
    // behind the eye takes the eye, a light behind the surface takes the surface point.
    let light_along = dot(centre, dir);
    let t = clamp(light_along, 0.0, far);
    let off = centre - t * dir;
    let d2 = dot(off, off);
    var window = 1.0;
    if radius > 0.0 {
        let r2 = radius * radius;
        if d2 >= r2 {
            return 0.0;
        }
        window = 1.0 - d2 / r2;
    }
    let profile = pow(1.0 / (shape.x * shape.x + pow(d2, shape.y)), shape.z);
    // The far fade measures the light along the ray, also past the surface: a light just behind
    // a near wall fades by its own distance, not by the wall's.
    let far_fade = saturate(1.0 - max(light_along, 0.0) / shape.w);
    let eye = length(centre);
    let near_fade = mix(near.z, 1.0, saturate((eye - near.x) / max(near.y - near.x, 0.001)));
    return profile * window * far_fade * near_fade;
}

// The mist of the weather for the mist spread: our own table, 0 in an interior and without the
// weather of the game.
fn halo_mist() -> f32 {
    if u.sunamb.w > 0.5 || !weather_known() {
        return 0.0;
    }
    // Clear, cloudy, foggy, overcast, rain, thunder, ash, blight, snow, blizzard.
    return weather_mix(array<f32, 10>(0.0, 0.1, 1.0, 0.2, 0.4, 0.4, 0.5, 0.5, 0.4, 0.8));
}

// The eye ray of a point of the picture in the world, with a view depth of 1.
fn halo_eye_ray(tex: vec2f) -> vec3f {
    var v = vec3f(mview(0u, 2u), mview(1u, 2u), mview(2u, 2u));
    v += (1.0 / mproj(0u, 0u) * (2.0 * tex.x - 1.0)) * vec3f(mview(0u, 0u), mview(1u, 0u), mview(2u, 0u));
    v += (-1.0 / mproj(1u, 1u) * (2.0 * tex.y - 1.0)) * vec3f(mview(0u, 1u), mview(1u, 1u), mview(2u, 1u));
    return v;
}

// Half a level of 8 bits, up or down in the order of a 4 x 4 Bayer cell: no bands in the soft
// edge of a halo.
fn halo_dither(pixel: vec2f) -> f32 {
    let order = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let cell = vec2u(pixel) % 4u;
    return ((order[cell.y * 4u + cell.x] + 0.5) / 16.0 - 0.5) / 255.0;
}

// The knee of the soft limit, in display values (about 64 levels of 8 bits).
const HALO_KNEE: f32 = 0.25;

// The add of a halo `h` (display values, per channel): h itself up to the knee, and above it a
// soft limit that comes near 1 but never reaches it, so the core of a strong lamp is no hard
// white disc. The two parts meet at the knee with the same slope 1, so the weak part of the
// halo, all below the knee, is the plain add.
fn halo_knee(h: vec3f) -> vec3f {
    let x = max(h - vec3f(HALO_KNEE), vec3f(0.0)) / (1.0 - HALO_KNEE);
    let above = vec3f(HALO_KNEE) + (1.0 - HALO_KNEE) * x / (vec3f(1.0) + x);
    return select(h, above, h > vec3f(HALO_KNEE));
}

// The sky has no surface: its distance stops here.
const HALO_SKY: f32 = 1.0e7;

// The halos of all the lights of the frame, added to the picture's display values as they are,
// with the soft limit of halo_knee above the knee.
@fragment fn glow(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let count = frame_light_info.count;
    if count == 0u {
        return picture;
    }
    let ray = halo_eye_ray(in.tex);
    let along = length(ray);
    let dir = ray / along;
    let far = min(textureSampleLevel(depthframe, point_clamp, in.tex, 0.0).r, HALO_SKY) * along;
    let offset = frame_light_info.offset.xyz;
    let spots = spot_lights() > 0.5;
    let cut = radius_cut() > 0.5;
    var shape = vec4f(core(), falloff(), spread(), max(reach(), 1.0));
    if mist_spread() > 0.0 {
        shape.z = spread() / (1.0 + mist_spread() * halo_mist());
    }
    let near = vec3f(near_start(), near_full(), near_floor());
    var sum = vec3f(0.0);
    for (var i = 0u; i < count; i += 1u) {
        // The fields one by one: a copy of the whole record costs much more on the GPU.
        if !halo_takes(frame_lights[i].position.w, spots) {
            continue;
        }
        let radius = halo_radius(frame_lights[i].cone.z, frame_lights[i].direction.w, cut);
        let centre = frame_lights[i].position.xyz + offset;
        sum += frame_lights[i].diffuse.rgb * halo_strength(centre, dir, far, radius, shape, near);
    }
    let halo = sum * (intensity() * HALO_BRIGHTNESS);
    let lit = picture.rgb + halo_knee(halo);
    return vec4f(saturate3(lit + halo_dither(in.position.xy)), picture.a);
}
