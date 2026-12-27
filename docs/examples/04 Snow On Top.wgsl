//! interface: mge-xe-wgsl 1
//! passes: snow
//! category: scene
//! priority_adjust: 1000
//! mgeflags: 9
//! variables: amount f32 = 0.8

// White on the faces that look up. The normal comes from the model where the game has one, and from
// the depth everywhere else, for example on the distant land.

fn view_ray(tex: vec2f) -> vec3f {
    let place = vec2f(2.0 * tex.x - 1.0, 1.0 - 2.0 * tex.y);
    let in_view = vec3f(place / vec2f(mproj(0, 0), mproj(1, 1)), 1.0);
    return (vec4f(in_view, 0.0) * u.mview).xyz;
}

fn from_eye(pixel: vec2i) -> vec3f {
    let tex = (vec2f(pixel) + 0.5) * rcpres();
    return view_ray(tex) * min(textureLoad(depthframe, pixel, 0).r, 1e6);
}

fn normal_from_depth(pixel: vec2i) -> vec3f {
    let here = from_eye(pixel);
    let right = from_eye(pixel + vec2i(1, 0)) - here;
    let down = from_eye(pixel + vec2i(0, 1)) - here;
    let normal = normalize(cross(right, down));
    // Of the two sides of the face, take the one that the eye sees.
    return select(normal, -normal, dot(normal, here) > 0.0);
}

@fragment fn snow(in: Quad) -> @location(0) vec4f {
    let picture = textureSampleLevel(lastshader, point_clamp, in.tex, 0.0);
    let pixel = vec2i(in.position.xy);
    let depth = textureLoad(depthframe, pixel, 0).r;
    if depth > 1e6 {
        return picture;
    }
    let model = surface_normal(pixel);
    var normal = model.xyz;
    if model.w < 0.5 {
        normal = normal_from_depth(pixel);
    }
    let cover = smoothstep(0.5, 0.8, normal.z) * amount();
    let light = saturate3(u.sunamb.rgb + u.suncol.rgb * saturate(dot(normal, -u.sunvec.xyz)));
    return vec4f(mix(picture.rgb, light, cover), picture.a);
}
