//! part: lights

// The falloff of a light of the game at a distance: 1 over its constant, linear and quadratic
// terms, as the fixed function of Direct3D 8 lights a vertex.
fn light_falloff(terms: vec3f, distance: f32, distance2: f32) -> f32 {
    return 1.0 / max(terms.x + terms.y * distance + terms.z * distance2, 0.0001);
}

// The fade of MGE XE: the light goes to zero over the last quarter of its end. end_inverse is 1
// over the end; 0 is no end.
fn light_end_fade(distance: f32, end_inverse: f32) -> f32 {
    var fade = clamp(4.0 * distance * end_inverse - 3.0, 0.0, 1.0);
    fade = 1.0 - fade * fade;
    return fade * fade;
}

// The whole light of a pixel with its brightest channel at most 1, as the fixed function of Direct3D 8
// keeps the light of a vertex. The channels go down together: cut one by one, the orange light near
// a lamp turns green.
fn light_within_limit(light: vec3f) -> vec3f {
    return light / max(max(light.r, max(light.g, light.b)), 1.0);
}

// The colours of a lit pixel for `material_color`: its diffuse and its ambient light, and the
// material with the vertex colour in the place that the draw gives it.
struct MaterialPixel {
    diffuse_light: vec3f,
    ambient_light: vec3f,
    diffuse: vec3f,
    ambient: vec3f,
    emissive: vec3f,
    alpha: f32,
}
//! part: point_light_falloff

// How strong a point or spot light is at a distance: its falloff (`terms`: the constant, the
// linear and the quadratic term), going to zero at its end (`end_inverse`: 1 over the distance
// where it ends, 0 for no end).
fn point_light_falloff(terms: vec3f, distance: f32, end_inverse: f32) -> f32 {
    return light_falloff(terms, distance, distance * distance) * light_end_fade(distance, end_inverse);
}
//! part: material_color

// The colour of a lit pixel before the texture stages.
fn material_color(p: MaterialPixel) -> vec4f {
    let light = p.diffuse * p.diffuse_light + p.ambient * p.ambient_light + p.emissive;
    return vec4f(light_within_limit(light), p.alpha);
}
//! part: sun_shadow_color

// The colour of a surface with the sun's shadow on it: `shadow` 0 to 1, and `tint` how much of
// each channel the full shadow takes.
fn sun_shadow_color(color: vec3f, shadow: f32, tint: vec3f) -> vec3f {
    return color * (1.0 - shadow * tint);
}
//! part: tone

// The tone curve of MGE XE for the colour `c`: 0 stays 0, 1 becomes 0.84, and 2.2 and more
// become 1. The draws call it in `mge` only; the global modes (Khronos PBR Neutral, no curve and
// AgX) tone at the end of the frame (`tone_step`).
fn tone_curve(c: vec3f) -> vec3f {
    let x = clamp(c, vec3f(0.0), vec3f(2.2));
    return (((0.0548303 * x - 0.189786) * x - 0.154732) * x + 1.12969) * x;
}

// The exposure of the tone step at the end of a global mode: fixed (the owner's Q5, W766).
const TONE_EXPOSURE: f32 = 1.0;

// The tone step at the end of a global mode (W766 commits 6 and 8; `choice` 1 Khronos PBR Neutral,
// 2 no curve, 3 AgX): the gamma value of the scene to linear light, times the exposure, the curve,
// and back to gamma values from 0 to 1. A value above 1 is light above white; a value below 0
// counts as 0.
fn tone_step(choice: f32, c: vec3f) -> vec3f {
    let linear = pow(max(c, vec3f(0.0)), vec3f(2.2)) * TONE_EXPOSURE;
    var toned = linear;
    if choice < 1.5 {
        toned = tone_pbr_neutral(linear);
    } else if choice > 2.5 {
        toned = tone_agx(linear);
    }
    return clamp(pow(max(toned, vec3f(0.0)), vec3f(1.0 / 2.2)), vec3f(0.0), vec3f(1.0));
}

// AgX (W766 commit 8): a WGSL port of AgXToneMapping of three.js
// (src/renderers/shaders/ShaderChunk/tonemapping_pars_fragment.glsl.js at commit 7b690028, MIT,
// third_party/agx_threejs), in its order, with the sigmoid of degree 7 of Filament
// (filament/src/ToneMapper.cpp:691-788 at commit 0880ea05, Apache-2.0, third_party/agx_filament).
// Both follow Blender's AgX with Rec. 2020 primaries. Linear Rec. 709 values in; linear values from
// 0 to 1 out. The matrices are written column by column, as in GLSL.
fn tone_agx(color_in: vec3f) -> vec3f {
    // three.js LINEAR_SRGB_TO_LINEAR_REC2020 and LINEAR_REC2020_TO_LINEAR_SRGB (ITU-R BT.2407).
    let srgb_to_rec2020 = mat3x3f(
        vec3f(0.6274, 0.0691, 0.0164),
        vec3f(0.3293, 0.9195, 0.0880),
        vec3f(0.0433, 0.0113, 0.8956),
    );
    let rec2020_to_srgb = mat3x3f(
        vec3f(1.6605, -0.1246, -0.0182),
        vec3f(-0.5876, 1.1329, -0.1006),
        vec3f(-0.0728, -0.0083, 1.1187),
    );
    // Filament ToneMapper.cpp:699-703: the inset matrix.
    let inset = mat3x3f(
        vec3f(0.856627153315983, 0.137318972929847, 0.11189821299995),
        vec3f(0.0951212405381588, 0.761241990602591, 0.0767994186031903),
        vec3f(0.0482516061458583, 0.101439036467562, 0.811302368396859),
    );
    // The inverse of Filament's AgXOutsetMatrixInv (ToneMapper.cpp:704-709), as three.js writes it.
    let outset = mat3x3f(
        vec3f(1.1271005818144368, -0.1413297634984383, -0.14132976349843826),
        vec3f(-0.11060664309660323, 1.157823702216272, -0.11060664309660294),
        vec3f(-0.016493938717834573, -0.016493938717834257, 1.2519364065950405),
    );
    // Filament ToneMapper.cpp:714-715: log2 of 2^-10 and of 2^6.5 times the middle grey 0.18.
    let min_ev = -12.47393;
    let max_ev = 4.026069;

    var v = inset * (srgb_to_rec2020 * max(color_in, vec3f(0.0)));
    v = log2(max(v, vec3f(1e-10)));
    v = clamp((v - vec3f(min_ev)) / (max_ev - min_ev), vec3f(0.0), vec3f(1.0));
    // Filament ToneMapper.cpp:718-730, agxDefaultContrastApprox: a fit of the default contrast.
    let x2 = v * v;
    let x4 = x2 * x2;
    let x6 = x4 * x2;
    v = -17.86 * x6 * v + 78.01 * x6 - 126.7 * x4 * v + 92.06 * x4 - 28.72 * x2 * v + 4.361 * x2
        - 0.1718 * v + vec3f(0.002857);
    v = pow(max(outset * v, vec3f(0.0)), vec3f(2.2));
    return clamp(rec2020_to_srgb * v, vec3f(0.0), vec3f(1.0));
}

// Khronos PBR Neutral: a WGSL port of PBRNeutralToneMapping in PBR_Neutral/pbrNeutral.glsl of
// https://github.com/KhronosGroup/ToneMapping (commit 180b1a7b), Copyright 2024 The Khronos
// Group, Inc., Apache-2.0 (third_party/khronos_pbr_neutral). Linear Rec. 709 values that are not
// negative in; linear values from 0 to 1 out.
fn tone_pbr_neutral(color_in: vec3f) -> vec3f {
    let start_compression = 0.8 - 0.04;
    let desaturation = 0.15;

    var color = color_in;
    let x = min(color.r, min(color.g, color.b));
    let offset = select(0.04, x - 6.25 * x * x, x < 0.08);
    color -= vec3f(offset);

    let peak = max(color.r, max(color.g, color.b));
    if peak < start_compression {
        return color;
    }

    let d = 1.0 - start_compression;
    let new_peak = 1.0 - d * d / (peak + d - start_compression);
    color *= new_peak / peak;

    let g = 1.0 - 1.0 / (desaturation * (peak - new_peak) + 1.0);
    return mix(color, vec3f(new_peak), g);
}
//! part: shade

// The shadow of the draw at the pixel: `RenderShadowsPS` of `XE Mod Shadow.fx`. From
// `extension_shade` for `extension_finish`.
var<private> shadow_v: f32;
// The debug view of the cascades (the variant VIEW_SHADOW_LAYERS): the cascade of the pixel
// (0 to 3, 4 past the last, -1 for a draw without the shadow test), the weight of the next
// cascade in it (`shadow_cascade_of`), and 1 where the map shadows it. Only that variant
// writes them.
var<private> shadow_layer: f32;
var<private> shadow_blend: f32;
var<private> shadow_hit: f32;
// The light that the pixel takes (`d + a` of `extension_shade`), for the debug view of the
// lights (the variant VIEW_LIGHTS); `light_term_set` when the draw is lit for each pixel.
// Only that variant writes them. A draw lit at its vertices has no light here, so the view
// shows its normal colour: a particle with the light of the original engine too.
var<private> light_term: vec3f;
var<private> light_term_set: bool;
// The light of the specular reflection of a PBR pixel (W755), in linear values: `extension_shade`
// makes it, and `extension_finish` adds it after the texture stages. The sun's part is kept
// apart, because the sun's shadow takes it (design W755 v3.2): `shadow_map_v` is the test of the
// cascades alone (1 in a full shadow), 0 for a draw without the sun's shadow.
var<private> pbr_specular: vec3f;
var<private> pbr_sun_specular: vec3f;
var<private> shadow_map_v: f32;
// The pixel took the PBR light of `extension_shade`, with the sun's shadow in it.
var<private> pbr_lit: bool;

// The library of the shadow hooks (`core_mods.rs`): the shadow map of the frame (the depth
// array of the extension with its comparison sampler, LessEqual: 1 lit), and its values
// (`Shadow::frame_values`, the rows FRAME_SHADOW_* of `frame_slots.rs`).
// With the receiver plane, the depth of the receiver's surface at the tap: the slope of the
// cascades' part times the tap's distance from the receiver's uv (0 without the plane).
fn shadow_map_compare(cascade: u32, uv: vec2f, depth: f32) -> f32 {
    let plane = min(depth + dot(shadow_plane_slope, uv - shadow_plane_uv), 1.0);
    return textureSampleCompareLevel(extension_shadow_map, extension_shadow_sampler, uv, cascade, plane);
}
// The temporal history of the sun's shadow (`shadow_temporal.rs`) at the point `p` of the view
// space of the draw: `extension_texture` is the history of the frame before, the row
// FRAME_SHADOW_TEMPORAL has x 1 when it serves this frame, y the clamp and z the tolerance of the
// distance, and the four rows from FRAME_SHADOW_HISTORY are the matrix from the view space of
// this frame to the screen of the history's frame. The history is the main view's: a draw with
// a clip plane (a reflection) or with a viewport of another size than the history's keeps
// `own`, and so does a draw of a view of its own whose point lands on a pixel of another
// distance. The helper's scene has no mark of the main view for every draw.
fn shadow_history(p: vec4f, own: f32) -> f32 {
    let temporal = frame.values[FRAME_SHADOW_TEMPORAL];
    if temporal.x < 0.5 || any(draw.clip_plane != vec4f(0.0)) {
        return own;
    }
    let size = vec2f(textureDimensions(extension_texture));
    if any(abs(size * abs(draw.pixel.xy) - 1.0) > vec2f(1e-3)) {
        return own;
    }
    let row = FRAME_SHADOW_HISTORY;
    let to_history = mat4x4f(frame.values[row], frame.values[row + 1u], frame.values[row + 2u], frame.values[row + 3u]);
    let place = shadow_history_place(to_history * p);
    if place.z <= 0.0 {
        return own;
    }
    let h = textureSampleLevel(extension_texture, extension_sampler, place.xy, 0.0).rg;
    return shadow_history_take(h, place.z, own, temporal);
}
// How much of the sun's shadow stays in the fog (`clear` 1 is no fog), as the overlay of the
// shadow: the square of `clear` above the sea (frame.values[FRAME_SHADOW_SUN].y 1), else four
// times that, at most 1.
fn shadow_fog_fade(clear: f32) -> f32 {
    let fogatt = clear * clear;
    return select(clamp(4.0 * fogatt, 0.0, 1.0), fogatt, frame.values[FRAME_SHADOW_SUN].y > 0.5);
}
// The `clear` of the pixel from its fog distance, as the crate's fragment stage makes it for
// `extension_finish`, for the shade before the stages.
fn pixel_clear(fog_distance: f32) -> f32 {
    let fog = draw_fog();
    if fog.z == 0.0 {
        return 1.0;
    }
    return clamp((fog.y - fog_distance) / max(fog.y - fog.x, 0.0001), 0.0, 1.0);
}

// The diffuse and the ambient light that one light gives a pixel at `p` with `normal`.
struct LightTerms {
    d: vec3f,
    a: vec3f,
}
fn light_terms(light: Light, normal: vec3f, p: vec3f) -> LightTerms {
    var terms = LightTerms(vec3f(0.0), vec3f(0.0));
    if light.position.w == 3.0 {
        terms.d = light.diffuse.rgb * clamp(dot(normal, -light.direction.xyz), 0.0, 1.0);
        terms.a = light.ambient.rgb;
    } else if (draw.counts.w & GAME_LIGHTS_BIT) != 0u {
        // The light of the game: the whole falloff, the range, the colour and the ambient
        // colour of the light, and the fade of MGE XE over the last quarter.
        let to_light = light.position.xyz - p;
        let distance2 = dot(to_light, to_light);
        let distance = sqrt(distance2);
        if distance <= light.direction.w {
            let lambert = clamp(dot(normal, to_light) / max(distance, 0.0001), 0.0, 1.0);
            var strength = point_light_falloff(light.attenuation.xyz, distance, light.cone.w);
            strength *= spot_cone(light, to_light / max(distance, 0.0001));
            terms.d = lambert * strength * light.diffuse.rgb;
            terms.a = strength * light.ambient.rgb;
        }
    } else {
        let to_light = light.position.xyz - p;
        let distance2 = dot(to_light, to_light);
        let distance = sqrt(distance2);
        let lambert = clamp(dot(normal, to_light) / max(distance, 0.0001), 0.0, 1.0);
        var strength = point_light_falloff(vec3f(light.attenuation.x, 0.0, light.attenuation.z), distance, light.cone.w);
        strength *= spot_cone(light, to_light / max(distance, 0.0001));
        terms.d = (lambert + light.ambient.x) * strength * light.diffuse.rgb;
    }
    return terms;
}

// The place of a direction in the six faces of a lamp's map: the face in z (+x, -x, +y, -y, +z,
// -z), and the texture coordinate in it.
fn lamp_face(ray: vec3f) -> vec3f {
    let a = abs(ray);
    if a.x >= a.y && a.x >= a.z {
        let s = select(ray.z, -ray.z, ray.x > 0.0);
        return vec3f(vec2f(s, -ray.y) / a.x * 0.5 + 0.5, select(1.0, 0.0, ray.x > 0.0));
    }
    if a.y >= a.z {
        let t = select(-ray.z, ray.z, ray.y > 0.0);
        return vec3f(vec2f(ray.x, t) / a.y * 0.5 + 0.5, select(3.0, 2.0, ray.y > 0.0));
    }
    let s = select(-ray.x, ray.x, ray.z > 0.0);
    return vec3f(vec2f(s, -ray.y) / a.z * 0.5 + 0.5, select(5.0, 4.0, ray.z > 0.0));
}
// The texels across a face, and the corner of a face in the layer of its lamp: three faces in a row,
// two rows (`face_area` of `point_light_shadows.rs`).
fn lamp_face_size() -> f32 {
    return f32(textureDimensions(extension_point_light_shadows).x / 3u);
}
fn lamp_corner(face: f32, size: f32) -> vec2f {
    let number = u32(face);
    return vec2f(f32(number % 3u), f32(number / 3u)) * size;
}
fn lamp_depth(place: vec3f, near: f32, far: f32) -> f32 {
    let z = max(max(max(place.x, place.y), place.z), near);
    return min(far / (far - near) * (1.0 - near / z), 1.0);
}
// The distance from the lamp of what the map holds in the direction `ray`: `lamp_depth` turned round.
fn lamp_caster(ray: vec3f, layer: u32, near: f32, far: f32) -> f32 {
    let face = lamp_face(ray);
    let size = lamp_face_size();
    let texel = vec2i(clamp(face.xy * size, vec2f(0.0), vec2f(size - 1.0)) + lamp_corner(face.z, size));
    let depth = textureLoad(extension_point_light_shadows, texel, layer, 0);
    let z = near / max(1.0 - depth * (far - near) / far, near / far);
    let a = abs(ray);
    return z * length(ray) / max(max(a.x, a.y), a.z);
}
// The rays of a soft edge: a spiral with even spaces in a disc around the direction from the lamp,
// turned by another angle in each pixel, so that few reads make a fine grain and no bands.
struct LampRays {
    ahead: vec3f,
    side: vec3f,
    up: vec3f,
    // The normal of the surface toward the lamp, and its distance along it.
    normal: vec3f,
    plane: f32,
    distance: f32,
    turn: f32,
}
// The offset of read `i` of `reads` in the disc of radius 1.
fn lamp_spiral(i: u32, reads: f32, turn: f32) -> vec2f {
    let angle = f32(i) * 2.3999632 + turn;
    return vec2f(cos(angle), sin(angle)) * sqrt((f32(i) + 0.5) / reads);
}
fn lamp_ray(rays: LampRays, offset: vec2f) -> vec3f {
    return rays.ahead + rays.side * offset.x + rays.up * offset.y;
}
// How far along `ray` the surface is.
fn lamp_reach(rays: LampRays, ray: vec3f) -> f32 {
    let along = dot(ray, rays.normal);
    return select(rays.distance, clamp(rays.plane / along, rays.distance * 0.7, rays.distance * 1.4), along < -0.001);
}
// Looks for what stands before the lamp, in the widest disc that an edge can have: x the share of
// the reads that found something, y the radius of the edge at the pixel, as a tangent from the lamp.
// From the pixel, a lamp of radius `size` covers a disc of this radius at a caster at the distance b:
// size * (1 / b - 1 / distance). Only a caster inside its own disc stops light here.
fn lamp_edge(rays: LampRays, least: f32, layer: u32, near: f32, far: f32) -> vec2f {
    let edge = frame.values[FRAME_POINT_LIGHT_SHADOW_EDGE];
    let widest = max(edge.y, least);
    let reads = max(edge.z, 1.0);
    var before = 0.0;
    var sum = 0.0;
    var found = 0.0;
    for (var i = 0u; i < u32(reads); i++) {
        let offset = lamp_spiral(i, reads, rays.turn) * widest;
        let ray = lamp_ray(rays, offset);
        let caster = lamp_caster(ray, layer, near, far);
        if caster >= lamp_reach(rays, ray) * length(ray) {
            continue;
        }
        before += 1.0;
        let radius = clamp(edge.x * (1.0 / caster - 1.0 / rays.distance), least, widest);
        if length(offset) <= radius {
            sum += radius;
            found += 1.0;
        }
    }
    // With no caster in its own disc the least edge is read: the search can miss a thin one.
    return vec2f(before / f32(u32(reads)), select(least, sum / max(found, 1.0), found > 0.0));
}
// The part of a lamp's light that reaches the pixel (`point_light_shadows.rs`): 1 with no shadow. The
// direction of a point light names the cube of its shadow map: x the cube plus 1 (0: none), y how
// far its shadow has faded in. `surface` is the normal of the triangle itself, toward the lamp or
// away from it: each read of the soft edge compares at the depth of that plane.
fn lamp_lit(light: Light, surface: vec3f, p: vec3f, pixel: vec2f) -> f32 {
    if light.direction.x < 0.5 || light.direction.y <= 0.0 || light.position.w != 1.0 || light.cone.w <= 0.0 {
        return 1.0;
    }
    let from_lamp = p - light.position.xyz;
    let distance = length(from_lamp);
    let near = frame.values[FRAME_POINT_LIGHT_SHADOW_STRENGTH].y;
    let far = 1.0 / light.cone.w;
    // x the softness in texels, y the reads, z the bias, w the normal offset in texels.
    let settings = frame.values[FRAME_POINT_LIGHT_SHADOWS];
    // The normal toward the lamp, and the size of a texel at the pixel.
    let n = select(surface, -surface, dot(surface, from_lamp) > 0.0);
    let size = lamp_face_size();
    let texel = 2.0 * distance / size;
    let facing = clamp(dot(n, -from_lamp) / max(distance, 0.001), 0.0, 1.0);
    let q = from_lamp + n * (settings.z + settings.w * texel * (3.0 - 2.0 * facing));
    let ahead = normalize(q);
    let side = normalize(cross(ahead, select(vec3f(0.0, 0.0, 1.0), vec3f(1.0, 0.0, 0.0), abs(ahead.z) > 0.9)));
    let layer = u32(light.direction.x) - 1u;
    var rays = LampRays(ahead, side, cross(side, ahead), n, dot(q, n), distance, 0.0);
    var radius = settings.x * 2.0 / size;
    if frame.values[FRAME_POINT_LIGHT_SHADOW_EDGE].x > 0.0 {
        // Interleaved gradient noise.
        rays.turn = 6.2831853 * fract(52.9829189 * fract(dot(pixel, vec2f(0.06711056, 0.00583715))));
        let edge = lamp_edge(rays, radius, layer, near, far);
        // All light or all dark round the pixel: no edge to read. This is most of the picture.
        if edge.x <= 0.0 || edge.x >= 1.0 {
            return mix(1.0, 1.0 - edge.x, light.direction.y);
        }
        radius = edge.y;
    }
    let reads = max(settings.y, 1.0);
    var lit = 0.0;
    for (var i = 0u; i < u32(reads); i++) {
        let ray = lamp_ray(rays, lamp_spiral(i, reads, rays.turn) * radius);
        let depth = lamp_depth(abs(ray) * lamp_reach(rays, ray), near, far);
        let face = lamp_face(ray);
        // Half a texel from the rim: the filter must not read the face beside it.
        let place = clamp(face.xy * size, vec2f(0.5), vec2f(size - 0.5)) + lamp_corner(face.z, size);
        lit += textureSampleCompareLevel(extension_point_light_shadows, extension_shadow_sampler, place / (size * vec2f(3.0, 2.0)), layer, depth);
    }
    return mix(1.0, lit / reads, light.direction.y);
}

// The part of a lamp's light that its own object lets out at `p`: the shade above it and the bowl
// below it stop the rest (`lamp_shade.rs` of the plugin). z of the direction of a point light has the
// degrees from straight up that are covered, 256 times those from straight down, and 65536 times
// the size of the object, whose own parts keep their light. 0 has no shade.
fn lamp_open(light: Light, p: vec3f) -> f32 {
    if light.direction.z <= 0.0 || light.position.w != 1.0 {
        return 1.0;
    }
    let word = u32(light.direction.z);
    let top = f32(word & 255u);
    let bottom = f32((word >> 8u) & 255u);
    let size = f32(word >> 16u);
    let ray = p - light.position.xyz;
    let distance = max(length(ray), 0.001);
    let angle = degrees(acos(clamp(ray.z / distance, -1.0, 1.0)));
    let edge = max(frame.values[FRAME_POINT_LIGHT_SHADOW_STRENGTH].w, 0.1);
    var open = 1.0;
    if top > 0.0 {
        open = smoothstep(top - edge, top + edge, angle);
    }
    if bottom > 0.0 {
        open *= smoothstep(bottom - edge, bottom + edge, 180.0 - angle);
    }
    return mix(1.0, open, smoothstep(size, size * 1.5 + 0.1, distance));
}

// The light `whole` of a pixel (diffuse and ambient) with `blocked` of it stopped before the pixel: how
// much of all the light stays, beside the blocked part itself. A strength above 1 makes the shadow
// darker than the lamp alone can: the light that stays goes down with the lamp's share of it, so the
// shadow ends where the lamp's light ends, and nothing outside it changes.
fn point_light_shadow_depth(whole: vec3f, blocked: vec3f, strength: f32) -> f32 {
    let more = strength - 1.0;
    let weights = vec3f(0.299, 0.587, 0.114);
    let taken = dot(blocked, weights);
    if more <= 0.0 || taken <= 0.0 {
        return 1.0;
    }
    return pow(clamp(1.0 - taken / max(dot(whole, weights), 0.0001), 0.0, 1.0), more);
}

// The PBR light (W755): the crate's `draw_pbr` draws, whose stage 0 has a normal map and a spec
// map. The light is summed in linear values: a colour of the game goes to the power 2.2, and the
// sum back to the power 1 / 2.2. The stages multiply the base texel by the shade colour in gamma
// values, and a power of a product is the product of the powers, so the stage gives the base
// texel in linear values times the light (design W755 section 3.2).
fn pbr_linear(c: vec3f) -> vec3f {
    return pow(max(c, vec3f(0.0)), vec3f(2.2));
}
fn pbr_gamma(c: vec3f) -> vec3f {
    return pow(max(c, vec3f(0.0)), vec3f(1.0 / 2.2));
}

// The surface of a PBR pixel: the normal from the normal map, the direction to the camera, the
// colour of the reflection at a right angle and at a flat one, the GGX alpha (the spec map's
// roughness squared), the metal part, and the parts of the diffuse and the ambient light that the
// surface shows.
struct PbrSurface {
    n: vec3f,
    v: vec3f,
    f0: vec3f,
    f90: vec3f,
    alpha: f32,
    metal: f32,
    diffuse: f32,
    ambient: f32,
}
// The maps with a roughness: the reflection is 0.04 for a surface that is not metal and the base
// colour for a metal, which has no diffuse light. The occlusion takes from the ambient light only.
//
// The maps with a smoothness were painted for zesterer's shaders, where a smooth surface swaps its
// diffuse light for a white reflection, as strong as the base texture is bright. With another
// formula the highlights of these sets are weak, or grey on a dark texture.
fn pbr_surface(normal: vec3f, p: vec3f) -> PbrSurface {
    let maps = pbr_spec();
    let metal = clamp(maps.r, 0.0, 1.0);
    let base = pbr_linear(pbr_base().rgb);
    // The direction to the camera. The view matrix turns the world (`turn`) and then moves it
    // (its last column), so the eye is at minus the move turned back.
    let view = draw.view;
    let turn = mat3x3f(view[0].xyz, view[1].xyz, view[2].xyz);
    let eye = -(transpose(turn) * view[3].xyz);
    let to_camera = eye - p;
    // A smaller alpha gives a highlight of one pixel from a point light.
    let roughness = clamp(maps.g, 0.0, 1.0);
    let alpha = max(roughness * roughness, 0.02);
    let n = pbr_normal(normal);
    let v = normalize(to_camera + vec3f(0.0, 0.0, 1e-20));
    let dull = 1.0 - metal;
    if pbr_smoothness() {
        let strength = vec3f((1.0 - alpha) * pbr_texture_brightness(pbr_base().rgb));
        return PbrSurface(n, v, strength, strength, alpha, metal, dull * alpha, 1.0);
    }
    let occlusion = clamp(maps.b, 0.0, 1.0);
    return PbrSurface(n, v, mix(vec3f(0.04), base, metal), vec3f(1.0), alpha, metal, dull, dull * occlusion);
}

// How strong the reflection of a set with a smoothness is for the colour of its base texture, in
// gamma values: the brightest channel, with the dark values lifted.
fn pbr_texture_brightness(color: vec3f) -> f32 {
    let brightest = clamp(max(color.r, max(color.g, color.b)), 0.0, 1.0);
    return 1.2 * (1.0 - pow(1.0 - brightest, 1.5));
}

// The specular reflection of one light of direction `l`, for the light that reaches the surface
// at a right angle: GGX (Trowbridge-Reitz) for the spread of the micro-facets, Smith with the
// Schlick-GGX form for their shadows, Schlick for the Fresnel term. The diffuse light of the
// game's light has no 1 / pi (the convention of games, so a white surface lit by a light of colour
// c shows c), so the reflection is pi times the textbook BRDF, and the pi of the GGX term goes.
// The bright light divides both by pi (`pbr_light_terms`).
fn pbr_reflection(s: PbrSurface, l: vec3f) -> vec3f {
    let h = normalize(l + s.v + vec3f(0.0, 0.0, 1e-20));
    let n_l = max(dot(s.n, l), 0.0);
    let n_v = max(dot(s.n, s.v), 1e-4);
    let n_h = max(dot(s.n, h), 0.0);
    let v_h = max(dot(s.v, h), 0.0);
    let a2 = s.alpha * s.alpha;
    let spread = n_h * n_h * (a2 - 1.0) + 1.0;
    let facets = a2 / max(spread * spread, 1e-8);
    let k = s.alpha * 0.5;
    let shadows = (n_l / (n_l * (1.0 - k) + k)) * (n_v / (n_v * (1.0 - k) + k));
    let fresnel = s.f0 + (s.f90 - s.f0) * pow(1.0 - v_h, 5.0);
    return fresnel * (facets * shadows / max(4.0 * n_l * n_v, 1e-4));
}

// The diffuse light, the specular light and the ambient light that one light gives a PBR pixel at
// `p`, in linear values: the same reach, cone and fade as `light_terms`.
// `distant_land.pbr_lights` (PBR_BRIGHT_BIT of `counts.w`):
// - game: the falloff of the game. The game scales a light's colour by the strength in gamma
//   values, so in linear values the strength goes to the power 2.2, and one light alone keeps
//   its strength of the light without PBR.
// - bright: the colour of a light and of the sun 2.4 times as strong before it goes to linear
//   values, a falloff of 1 / ((d^2 + 16) * linear^2) with the light's linear number of the
//   falloff, half the specular light on a surface that is not metal, and the diffuse and the
//   specular light divided by pi (as OpenMW's PBR shaders). A light with no linear number keeps
//   the falloff of the game. The ambient light of a light is not divided.
struct PbrTerms {
    d: vec3f,
    s: vec3f,
    a: vec3f,
}
fn pbr_light_terms(light: Light, s: PbrSurface, p: vec3f) -> PbrTerms {
    var terms = PbrTerms(vec3f(0.0), vec3f(0.0), vec3f(0.0));
    let bright = (draw.counts.w & PBR_BRIGHT_BIT) != 0u;
    var l: vec3f;
    // The strength of the light in linear values.
    var strength = 1.0;
    // The part of an original light that does not depend on the normal (`light_terms`).
    var flat_part = 0.0;
    if light.position.w == 3.0 {
        l = normalize(-light.direction.xyz + vec3f(0.0, 0.0, 1e-20));
        terms.a = pbr_linear(light.ambient.rgb);
    } else {
        let to_light = light.position.xyz - p;
        let distance2 = dot(to_light, to_light);
        let distance = sqrt(distance2);
        l = to_light / max(distance, 0.0001);
        if (draw.counts.w & GAME_LIGHTS_BIT) != 0u {
            if distance > light.direction.w {
                return terms;
            }
            let linear = light.attenuation.y;
            let falloff = point_light_falloff(light.attenuation.xyz, distance, light.cone.w);
            if bright && linear > 0.0 {
                // A falloff of its own: it takes what the hook makes of the game's falloff, which
                // is the fade at the light's end without a mod.
                let shape = falloff / light_falloff(light.attenuation.xyz, distance, distance2);
                strength = pow(max(shape, 0.0), 2.2) / ((distance2 + 16.0) * linear * linear);
            } else {
                strength = pow(max(falloff, 0.0), 2.2);
            }
        } else {
            let falloff = point_light_falloff(vec3f(light.attenuation.x, 0.0, light.attenuation.z), distance, light.cone.w);
            strength = pow(max(falloff, 0.0), 2.2);
            flat_part = light.ambient.x;
        }
        strength *= pow(max(spot_cone(light, l), 0.0), 2.2);
        if (draw.counts.w & GAME_LIGHTS_BIT) != 0u {
            terms.a = strength * pbr_linear(light.ambient.rgb);
        }
    }
    let colour_scale = select(1.0, 2.4, bright);
    let brdf_scale = select(1.0, 0.31830988, bright);
    let radiance = strength * brdf_scale * pbr_linear(colour_scale * light.diffuse.rgb);
    let specular_weight = select(1.0, mix(0.5, 1.0, s.metal), bright);
    let n_l = clamp(dot(s.n, l), 0.0, 1.0);
    terms.d = (n_l + flat_part) * radiance;
    let reflection = n_l * pbr_reflection(s, l);
    if pbr_smoothness() {
        // The sets with a smoothness expect this light in gamma values.
        terms.s = radiance * pbr_linear(reflection);
    } else {
        terms.s = radiance * reflection * specular_weight;
    }
    return terms;
}

// The colour of a lit PBR draw before the texture stages, in linear values: `lit_color` with
// the material's colours to the power 2.2.
fn pbr_material_color(d: vec3f, a: vec3f, vertex_color: vec4f) -> vec4f {
    if draw.more.x == 1u {
        return vec4f(pbr_linear(vertex_color.rgb) * (d + a) + pbr_linear(draw.material_emissive.rgb), vertex_color.a);
    }
    if draw.more.y == 1u {
        return vec4f(pbr_linear(draw.material_diffuse.rgb) * d + pbr_linear(draw.material_ambient.rgb) * a + pbr_linear(vertex_color.rgb), draw.material_diffuse.a);
    }
    return vec4f(pbr_linear(draw.material_diffuse.rgb) * d + pbr_linear(draw.material_ambient.rgb) * a + pbr_linear(draw.material_emissive.rgb), draw.material_diffuse.a);
}

// The diffuse colour of a lit PBR draw in linear values, as `pbr_material_color` takes it: the
// vertex colour when the draw takes its diffuse colour from the vertices, otherwise the
// material's diffuse colour. It multiplies the sun's specular light as it multiplies the sun's
// diffuse light (design W755 v3.5 A). The colour is clamped to 0..1, so the highlight never gets
// stronger: with multisampling, a pixel on the edge of a triangle reads the vertex colour at its
// centre, outside the triangle, where the colour can be above 1.
fn pbr_diffuse_color(vertex_color: vec4f) -> vec3f {
    var color = draw.material_diffuse.rgb;
    if draw.more.x == 1u {
        color = vertex_color.rgb;
    }
    return pbr_linear(clamp(color, vec3f(0.0), vec3f(1.0)));
}

// The alpha that `extension_shade` gives the pixel, without its light: the renderer tests it before the
// light. Keep it in step with `extension_shade` and `lit_color`.
fn extension_shade_alpha(in: VertexOut) -> f32 {
    let vertex_stage_color = (draw.counts.w & NO_LIGHTS_BIT) != 0u && !draw_pbr() && (draw.light_range.w & FLAT_BIT) == 0u;
    if (draw.counts.w & SHADE_LIGHTS_BIT) == 0u || (draw.flags.x != 0u && vertex_stage_color) {
        return in.color.a;
    }
    if draw.flags.x == 0u || draw.more.x == 1u {
        return in.vertex_color.a;
    }
    return draw.material_diffuse.a;
}

fn extension_shade(in: VertexOut) -> vec4f {
    shadow_v = 0.0;
    shadow_map_v = 0.0;
    pbr_specular = vec3f(0.0);
    pbr_sun_specular = vec3f(0.0);
    pbr_lit = false;
    if DEBUG_VIEW == VIEW_SHADOW_LAYERS {
        shadow_layer = -1.0;
        shadow_hit = 0.0;
    }
    if (draw.counts.w & SUN_SHADOW_BIT) != 0u {
        // The light that the sun gives the pixel, as shadowSunEstimate: the sun of the draw
        // is in draw.extension[5] (its direction) and [7].x (its colour and visibility). A
        // draw without normals has a zero normal, as a missing input of a shader of
        // Direct3D 9 reads.
        var normal = vec3f(0.0);
        if draw.flags.y != 0u {
            normal = normalize(in.world_normal + vec3f(0.0, 0.0, 1e-20));
        }
        let facing = clamp(dot(normal, -draw.extension[5].xyz), 0.0, 1.0);
        let x = facing * draw.extension[7].x;
        var light = x / (frame.values[FRAME_SHADOW_SHADE].w + x);
        // The shadow of the cascades, from the view space of the draw: the cascade of the
        // distance along the view axis. The normal offset in the same space, larger where the
        // surface faces away from the sun (`shadow_cascade_amount`).
        let view_position = draw.view * vec4f(in.world_position, 1.0);
        let offset = draw.view * vec4f(normal * (1.0 - facing), 0.0);
        // The receiver plane (frame.values[FRAME_SHADOW_SUN].z: 1 on, 0 off): the change of the
        // point over a pixel, for the depth of each tap (the part `cascades`).
        shadow_receiver_dx = dpdx(view_position.xyz) * frame.values[FRAME_SHADOW_SUN].z;
        shadow_receiver_dy = dpdy(view_position.xyz) * frame.values[FRAME_SHADOW_SUN].z;
        let along = abs(view_position.z);
        if DEBUG_VIEW == VIEW_SHADOW_LAYERS {
            let choice = shadow_cascade_of(along);
            shadow_layer = choice.x;
            shadow_blend = choice.y;
        }
        // With the history of the frame before where it serves (`shadow_history`).
        let v = shadow_of_cascades_temporal(along, view_position, offset);
        if v > 0.0 {
            if DEBUG_VIEW == VIEW_SHADOW_LAYERS {
                shadow_hit = 1.0;
            }
            shadow_v = v * light;
            shadow_map_v = v;
        }
    }
    if (draw.counts.w & SHADE_LIGHTS_BIT) == 0u {
        // No light for each pixel: the colour of the vertex stage.
        return in.color;
    }
    if draw.flags.x == 0u {
        return in.vertex_color;
    }
    // A draw with no lights of any source (the renderer's NO_LIGHTS_BIT): no lookup
    // of the clusters, no lights of the world, no loop. The bit is a fact of the stage key, so
    // the stage shader of such a draw has none of that code.
    let no_lights = (draw.counts.w & NO_LIGHTS_BIT) != 0u;
    // The PBR light (W755): a fact of the stage key (the crate's PBR_BIT) and of the frame
    // (PER_PIXEL_BIT).
    let pbr = draw_pbr();
    // Such a draw that is not flat-shaded: the vertex stage made its colour from the scene's
    // ambient light (`extension_no_lights_shade`). The sun's shadow above stays for each pixel.
    // Flat shading (FLAT_BIT of `light_range.w`) is a fact of the stage key too. A PBR draw takes
    // the ambient light at the pixel, with the occlusion of its spec map.
    if no_lights && !pbr && (draw.light_range.w & FLAT_BIT) == 0u {
        light_term = draw.scene_ambient.rgb;
        light_term_set = true;
        return in.color;
    }
    // A lit draw without normals: a zero normal, as the fixed function and a shader of
    // Direct3D 9 have it. The lights give it their ambient light and no diffuse light.
    var normal = vec3f(0.0);
    if draw.flags.y != 0u {
        normal = normalize(in.world_normal + vec3f(0.0, 0.0, 1e-20));
    }
    var d = vec3f(0.0);
    var a = draw.scene_ambient.rgb;
    var specular = vec3f(0.0);
    // The part of `d` that something between a lamp and the pixel stops, and the part that the lamp's
    // own shade stops. x how dark a shadow is, z the same for a shade.
    var blocked = vec3f(0.0);
    var shaded = vec3f(0.0);
    let dark = frame.values[FRAME_POINT_LIGHT_SHADOW_STRENGTH];
    let taken = clamp(dark, vec4f(0.0), vec4f(1.0));
    // The sun's light of a PBR draw, apart: the sun's shadow takes it (design W755 v3.4 B).
    var sun_diffuse = vec3f(0.0);
    var sun_specular = vec3f(0.0);
    var surface: PbrSurface;
    if pbr {
        surface = pbr_surface(normal, in.world_position);
        a = pbr_linear(a);
    }
    // The lights of the world (`world_lights_here`): the point lights with an end of the
    // cluster of the pixel, in place of the draw's own lights with an end. The draw keeps its
    // directional lights and its point lights with no end (`cone.w` 0): the engine's own and
    // the world's that meet its bound, which the host puts in its list (W587).
    let world = !no_lights && world_lights_here();
    // The lights of the draw, or of the cluster of the pixel when the frame has clusters.
    var first = draw.light_range.x;
    var count = select(draw.light_range.y, 0u, no_lights);
    var clustered = false;
    if !no_lights && !world && (draw.light_range.w & CLUSTER_LIGHTS_BIT) != 0u {
        let view_z = (draw.view * vec4f(in.world_position, 1.0)).z;
        let cluster = cluster_lights(in.clip.xy, view_z);
        if clusters.grid.w != 0u {
            first = cluster.x;
            count = cluster.y;
            clustered = true;
        }
    }
    for (var i = 0u; i < count; i++) {
        var at = first + i;
        if clustered {
            // The slot of the light in the masks of the draws, and its index: the pixel
            // takes the light only when the draw has it (the lights of its effect state).
            let entry = cluster_indexes[at];
            let slot = entry >> 16u;
            if (draw.light_mask[slot >> 7u][(slot >> 5u) & 3u] & (1u << (slot & 31u))) == 0u {
                continue;
            }
            at = entry & 0xFFFFu;
        }
        let light = lights[at];
        if world && light.position.w != 3.0 && light.cone.w > 0.0 {
            continue;
        }
        if pbr {
            let terms = pbr_light_terms(light, surface, in.world_position);
            // The game's only directional light is the sun (the weather's sky light).
            if light.position.w == 3.0 {
                sun_diffuse += terms.d;
                sun_specular += terms.s;
            } else {
                d += terms.d;
                specular += terms.s;
            }
            a += terms.a;
            continue;
        }
        let terms = light_terms(light, normal, in.world_position);
        d += terms.d;
        a += terms.a;
    }
    if world {
        let view_z = (draw.view * vec4f(in.world_position, 1.0)).z;
        let cluster = world_cluster(in.clip.xy, view_z);
        // The normal of the triangle, for the shadows of the lamps.
        let triangle = cross(dpdx(in.world_position), dpdy(in.world_position));
        let face = triangle / max(length(triangle), 1e-12);
        for (var i = 0u; i < cluster.y; i++) {
            let light = world_light(cluster.x + i);
            if pbr {
                let terms = pbr_light_terms(light, surface, in.world_position);
                var lit = 1.0;
                var open = 1.0;
                if any(terms.d + terms.s > vec3f(0.00001)) {
                    lit = lamp_lit(light, face, in.world_position, in.clip.xy);
                    open = lamp_open(light, in.world_position);
                }
                d += terms.d;
                blocked += terms.d * open * (1.0 - lit);
                shaded += terms.d * (1.0 - open);
                specular += terms.s * mix(1.0, lit, taken.x) * mix(1.0, open, taken.z);
                a += terms.a;
                continue;
            }
            let terms = light_terms(light, normal, in.world_position);
            var lit = 1.0;
            var open = 1.0;
            if any(terms.d > vec3f(0.002)) {
                lit = lamp_lit(light, face, in.world_position, in.clip.xy);
                open = lamp_open(light, in.world_position);
            }
            d += terms.d;
            blocked += terms.d * open * (1.0 - lit);
            shaded += terms.d * (1.0 - open);
            a += terms.a;
        }
    }
    if pbr {
        // In the sun's shadow only the ambient light and the other lights stay: the test of the
        // cascades alone, with the fade of the shadow in the fog. A PBR draw gets no overlay.
        d += sun_diffuse * (1.0 - shadow_map_v * shadow_fog_fade(pixel_clear(in.fog)));
    }
    if world {
        let stays = point_light_shadow_depth(d + a, blocked, dark.x) * point_light_shadow_depth(d + a, shaded, dark.z);
        d = (d - blocked * taken.x - shaded * taken.z) * stays;
        a *= stays;
        specular *= stays;
    }
    if DEBUG_VIEW == VIEW_LIGHTS {
        light_term = d + a;
        light_term_set = true;
    }
    if pbr {
        // The stages multiply the result by the base texel, so it is in gamma values.
        var lit = pbr_material_color(d * surface.diffuse, a * surface.ambient, in.vertex_color);
        // The bright light of `distant_land.pbr_lights` goes above 1 by design.
        if (draw.counts.w & PBR_BRIGHT_BIT) == 0u {
            lit = vec4f(light_within_limit(lit.rgb), lit.a);
        }
        pbr_specular = specular;
        pbr_sun_specular = sun_specular * pbr_diffuse_color(in.vertex_color);
        pbr_lit = true;
        return vec4f(pbr_gamma(lit.rgb), lit.a);
    }
    return lit_color(d, a, in.vertex_color);
}

// The colour of a lit draw before the texture stages, from its diffuse light `d` and its
// ambient light `a`: the three ways of a material with a vertex colour, then `material_color`.
fn lit_color(d: vec3f, a: vec3f, vertex_color: vec4f) -> vec4f {
    if draw.more.x == 1u {
        return material_color(MaterialPixel(d, a, vertex_color.rgb, vertex_color.rgb, draw.material_emissive.rgb, vertex_color.a));
    }
    let emissive = select(draw.material_emissive.rgb, vertex_color.rgb, draw.more.y == 1u);
    return material_color(MaterialPixel(d, a, draw.material_diffuse.rgb, draw.material_ambient.rgb, emissive, draw.material_diffuse.a));
}

// The colour of a draw lit for each pixel with no lights (the renderer's NO_LIGHTS_BIT), in the
// vertex stage: no diffuse light and the scene's ambient light, as `extension_shade` makes it
// at a pixel. The renderer calls it for such a draw that is not flat-shaded, and
// `extension_shade` takes the colour. A draw that this shade does not light for each pixel
// keeps the vertex stage's colour.
fn extension_no_lights_shade(vertex_color: vec4f, color: vec4f) -> vec4f {
    if (draw.counts.w & SHADED_BIT) == 0u || (draw.counts.w & SHADE_LIGHTS_BIT) == 0u || draw.flags.x == 0u {
        return color;
    }
    return lit_color(vec3f(0.0), draw.scene_ambient.rgb, vertex_color);
}

// What the water leaves of a light under water, for each colour: the light goes as the fog
// comes (`clear` 1 is no fog), and a colour that the water has less of goes first, so the
// light takes the colour of the water. A grey fog makes it darker only.
// The parameter water.light.colour (frame.values[FRAME_WATER_LIGHT].x) makes the difference of the colours
// stronger. The way through the water is from the camera: the fog under water starts behind
// the camera (it is also the haze of the water around it), so its own `clear` is less than
// 1 at the camera.
fn water_transmission(clear: f32) -> vec3f {
    if draw.fog.z == 0.0 {
        return vec3f(1.0);
    }
    let distance = max(draw.fog.y - clear * (draw.fog.y - draw.fog.x), 0.0);
    let left = clamp(1.0 - distance / max(draw.fog.y, 1.0), 0.0, 1.0);
    let water = max(draw.fog_color.rgb, vec3f(1e-3));
    let rate = pow(vec3f(max(water.r, max(water.g, water.b))) / water, vec3f(max(frame.values[FRAME_WATER_LIGHT].x, 1.0)));
    return pow(vec3f(left), min(rate, vec3f(16.0)));
}

// The tone curve of `render.tone_curve` for a colour with light for each pixel (`tone_curve`;
// the curve of MGE XE by default), in the mode mge only: in a global mode (`MGE_XE_TONE_AT_END`, W766
// commit 6) the colour goes on with its light above 1, and the tone step at the end of the frame
// tones it. Then the shadow, as the overlay of the Direct3D 9 path:
// the colour times 1 - v * shadecolor, with the light in the fog and the alpha of a draw that
// blends; not on a pixel with the PBR light, whose shadow takes the sun's light in
// `extension_shade`.
fn extension_finish(color: vec3f, alpha: f32, clear: f32) -> vec4f {
    var out: vec4f;
    let under_water = (draw.counts.w & UNDER_WATER_BITS) == UNDER_WATER_BITS;
    // The shadow fades in the fog: the overlay below and the sun's highlight of a PBR draw.
    let shadow_fade = shadow_fog_fade(clear);
    if (draw.counts.w & SHADE_LIGHTS_BIT) != 0u {
        var shaded = color;
        if draw_pbr() {
            // The specular light of the PBR shade after the stages, in linear values; the sun's
            // part goes where the map has the sun's shadow. Then the same curve as every draw
            // lit for each pixel.
            let sun_specular = pbr_sun_specular * (1.0 - shadow_map_v * shadow_fade);
            shaded = pbr_gamma(pbr_linear(color) + pbr_specular + sun_specular);
        }
        var lit = shaded;
        if !MGE_XE_TONE_AT_END {
            lit = tone_curve(shaded);
        }
        if under_water {
            out = vec4f(lit * water_transmission(clear), alpha);
        } else {
            out = vec4f(fogged(lit, clear), alpha);
        }
    } else if under_water {
        out = vec4f(color * water_transmission(clear), alpha);
    } else {
        out = vec4f(fogged(color, clear), alpha);
    }
    // So the shadow colour of a shadow shader mod acts only on draws without PBR maps (design
    // W755 v3.4 B).
    if (draw.counts.w & SUN_SHADOW_BIT) != 0u && shadow_v > 0.0 && !pbr_lit {
        var v = shadow_v * shadow_fade;
        if (draw.counts.w & SUN_SHADOW_ALPHA_BIT) != 0u {
            v *= alpha;
        }
        if v >= 2.0 / 255.0 {
            out = vec4f(sun_shadow_color(out.rgb, v, frame.values[FRAME_SHADOW_SHADE].xyz), out.a);
        }
    }
    if DEBUG_VIEW == VIEW_LIGHTS && light_term_set {
        // The debug view of the lights (the debug view `lights`).
        return vec4f(light_term, alpha);
    }
    if DEBUG_VIEW == VIEW_SHADOW_LAYERS {
        // The debug view of the cascades (the debug view `shadow-layers`): red, green, blue and
        // yellow, the mix of two in a blend band, and black past the last cascade.
        if shadow_layer < -0.5 {
            return vec4f(0.3, 0.3, 0.3, out.a);
        }
        let colors = array<vec3f, 5>(
            vec3f(1.0, 0.0, 0.0),
            vec3f(0.0, 1.0, 0.0),
            vec3f(0.0, 0.0, 1.0),
            vec3f(1.0, 1.0, 0.0),
            vec3f(0.0),
        );
        let cascade = min(u32(shadow_layer), 4u);
        let c = mix(colors[cascade], colors[min(cascade + 1u, 4u)], shadow_blend);
        return vec4f(c * (1.0 - 0.6 * shadow_hit), out.a);
    }
    return out;
}
