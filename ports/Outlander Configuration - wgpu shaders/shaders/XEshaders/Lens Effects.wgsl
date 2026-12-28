//! interface: mge-xe-wgsl 1
//! title: Lens distortion
//! passes: barrelvig
//! category: none
//! variables: zoom f32 = 1.08, distortion f32 = 0.01, edge_distortion f32 = 0.031, chroma_red f32 = 0.045, chroma_blue f32 = 0.045
//! settings: zoom, distortion, edge_distortion, chroma_red, chroma_blue

// Special Contrast
// vtastek
// v1

@fragment fn barrelvig(in: Quad) -> @location(0) vec4f {
    let ratio = rcpres().x / rcpres().y;
    let scaleFactor = 1.0 / zoom();

    //index of refraction of each color channel, causing chromatic dispersion
    let eta = vec3f(1.0 + chroma_red() * 0.09, 1.0 + chroma_red() * 0.06, 1.0 + chroma_red() * 0.03);
    let eta2 = vec3f(1.0 + chroma_blue() * 0.06, 1.0 + chroma_blue() * 0.06, 1.0 + chroma_blue() * 0.03);

    let tex = 2.0 * (in.tex - 0.5);

    // lens distortion coefficient
    let k = distortion();
    // cubic distortion value
    let kcube = edge_distortion();

    //APPLY DISTORTION
    let r2 = ratio * ratio * tex.x * tex.x + tex.y * tex.y;
    //compute the cubic distortion
    let f = 1.0 + r2 * (k + kcube * sqrt(r2));

    //Apply CA
    let rCoords = (f * eta.r * eta2.r) * scaleFactor * (tex * 0.5) + 0.5;
    let gCoords = (f * eta.g * eta2.g) * scaleFactor * (tex * 0.5) + 0.5;
    let bCoords = (f * eta.b * eta2.b) * scaleFactor * (tex * 0.5) + 0.5;

    let scene = vec3f(
        textureSampleLevel(lastshader, linear_clamp, rCoords, 0.0).r,
        textureSampleLevel(lastshader, linear_clamp, gCoords, 0.0).g,
        textureSampleLevel(lastshader, linear_clamp, bCoords, 0.0).b);
    return vec4f(scene, 1.0);
}
