//! The lit half of a window that Glow in the Dahrk switches at night, for the distant land.
//!
//! The lit window of the game is a stack of texture maps: a base, a dark map with the colour, a
//! detail map with the glass and sometimes a glow map, each on a UV set of its own. A distant
//! static has one texture. A window in the distant land is some pixels wide, so the colours of the
//! stack go into the vertices of the pane, and its texture is white. A large triangle is cut until
//! its vertices are close enough together for the colours to be right.

use glam::{Vec2, Vec3};
use image::RgbaImage;
use tes3::nif::NiStream;

use crate::Vfs;
use crate::model::{Subset, SubsetTexture, UvBound, Vertex};
use crate::nif::Geometry;
use crate::texture_io::decode_texture_rgba;
use crate::vfs::STATIC_WHITE_TEXTURE_KEY;

/// The slots of a texturing property.
const BASE: usize = 0;
const DARK: usize = 1;
const DETAIL: usize = 2;
const GLOW: usize = 4;

/// The size at which the maps are read: each texel is the mean of its part of the map.
const MAP_SIZE: u32 = 16;
/// The longest edge of a cut triangle, in parts of a map.
const LONGEST_EDGE: f32 = 0.25;
/// A triangle is cut into 4 at most this many times.
const MOST_CUTS: u32 = 3;

/// A map of the stack with the UVs of the shape for it.
struct Map<'a> {
    image: RgbaImage,
    uvs: &'a [Vec2],
}

impl<'a> Map<'a> {
    fn read(geometry: &Geometry<'a>, stream: &'a NiStream, vfs: &Vfs, slot: usize) -> Option<Self> {
        let (path, uv_set) = geometry.texture_map(stream, slot)?;
        // The engine takes the first set for a set that the shape does not have.
        let uvs = geometry.data.uv_set(uv_set).or_else(|| geometry.data.uv_set(0))?;
        let path = path.trim_start_matches('\\');
        let path = path.strip_prefix("textures").unwrap_or(path).trim_start_matches('\\');
        let asset = vfs.resolve_texture(path)?;
        let bytes = vfs.read_asset_bytes(&asset).ok()?;
        let image = decode_texture_rgba(asset.key, &bytes, MAP_SIZE).ok()?;
        Some(Self { image, uvs })
    }

    /// The UV at `weights` in `triangle`.
    fn uv(&self, triangle: [u16; 3], weights: Vec3) -> Vec2 {
        let [a, b, c] = triangle.map(|index| self.uvs[index as usize]);
        a * weights.x + b * weights.y + c * weights.z
    }

    /// The colour at `uv`, between the four texels around it. The map repeats.
    fn color(&self, uv: Vec2) -> Vec3 {
        let (width, height) = self.image.dimensions();
        let at = uv * Vec2::new(width as f32, height as f32) - 0.5;
        let (low, part) = (at.floor(), at - at.floor());
        let texel = |x: f32, y: f32| {
            let x = (low.x + x).rem_euclid(width as f32) as u32 % width;
            let y = (low.y + y).rem_euclid(height as f32) as u32 % height;
            let [r, g, b, _] = self.image.get_pixel(x, y).0;
            Vec3::new(r.into(), g.into(), b.into()) / 255.0
        };
        let upper = texel(0.0, 0.0).lerp(texel(1.0, 0.0), part.x);
        let lower = texel(0.0, 1.0).lerp(texel(1.0, 1.0), part.x);
        upper.lerp(lower, part.y)
    }

    fn longest_edge(&self, triangle: [u16; 3]) -> f32 {
        let [a, b, c] = triangle.map(|index| self.uvs[index as usize]);
        a.distance(b).max(b.distance(c)).max(c.distance(a))
    }
}

/// The subset of a shape of a lit window, or `None` for a shape without anything to draw. The rays
/// of light in front of a window are blended; they are left out.
pub(crate) fn lit_window(geometry: &Geometry<'_>, stream: &NiStream, vfs: &Vfs) -> Option<Subset> {
    if geometry.is_blended(stream) {
        return None;
    }
    let data = geometry.data;
    let map = |slot| Map::read(geometry, stream, vfs, slot);
    let base = map(BASE)?;
    let (dark, detail, glow) = (map(DARK), map(DETAIL), map(GLOW));
    let maps = || {
        [Some(&base), dark.as_ref(), detail.as_ref(), glow.as_ref()]
            .into_iter()
            .flatten()
    };

    let material = geometry.material_property(stream);
    let emissive = material.map_or(Vec3::ONE, |material| material.emissive_color);
    // A glow map is light whatever the material says.
    let strength = if glow.is_some() {
        1.0
    } else {
        emissive.max_element().clamp(0.0, 1.0)
    };
    let light = if strength > 0.0 { emissive / strength } else { Vec3::ONE };
    let color = |triangle, weights| {
        let at = |map: &Map<'_>| map.color(map.uv(triangle, weights));
        let dark = dark.as_ref().map_or(Vec3::ONE, at);
        let detail = detail.as_ref().map_or(Vec3::ONE, |map| at(map) * 2.0);
        let glow = glow.as_ref().map_or(Vec3::ZERO, at);
        (at(&base) * dark * detail * light + glow).clamp(Vec3::ZERO, Vec3::ONE)
    };

    let bound = UvBound {
        min_y: 0.0,
        max_x: 1.0,
        min_x: 0.0,
        max_y: 1.0,
    };
    let mut subset = Subset {
        uv_bounds: vec![bound],
        emissive: strength,
        texture: SubsetTexture::Source(vfs.resolve_static_texture_sym_or_error(STATIC_WHITE_TEXTURE_KEY)),
        ..Default::default()
    };
    for &triangle in &data.triangles {
        if triangle.iter().any(|&index| index as usize >= data.vertices.len()) {
            continue;
        }
        let corners = triangle.map(|index| geometry.transform.transform_point3(data.vertices[index as usize]));
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or_zero();
        if normal == Vec3::ZERO || !normal.is_finite() {
            continue;
        }
        let edge = maps().map(|map| map.longest_edge(triangle)).fold(0.0, f32::max);
        let cuts = (0..MOST_CUTS)
            .find(|&cuts| edge / (1 << cuts) as f32 <= LONGEST_EDGE)
            .unwrap_or(MOST_CUTS);
        let (points, triangles) = cut(1 << cuts);
        let first = subset.vertices.len();
        if first + points.len() > u16::MAX as usize {
            break;
        }
        subset.vertices.extend(points.iter().map(|&weights| Vertex {
            position: corners[0] * weights.x + corners[1] * weights.y + corners[2] * weights.z,
            normal,
            uv: Vec2::splat(0.5),
            color: color(triangle, weights).extend(1.0),
            uv_bound: bound,
        }));
        subset
            .triangles
            .extend(triangles.iter().map(|corners| corners.map(|corner| first as u16 + corner)));
    }
    (!subset.triangles.is_empty()).then_some(subset)
}

/// A triangle with each edge in `parts` parts: the weights of its three corners at each vertex, and
/// the small triangles, which turn as the large one does.
fn cut(parts: u16) -> (Vec<Vec3>, Vec<[u16; 3]>) {
    let at = |row: u16, place: u16| row * (row + 1) / 2 + place;
    let (mut points, mut triangles) = (Vec::new(), Vec::new());
    for row in 0..=parts {
        for place in 0..=row {
            let weights = Vec3::new((parts - row).into(), (row - place).into(), place.into());
            points.push(weights / f32::from(parts));
            if row < parts {
                triangles.push([at(row, place), at(row + 1, place), at(row + 1, place + 1)]);
                if place < row {
                    triangles.push([at(row, place), at(row + 1, place + 1), at(row, place + 1)]);
                }
            }
        }
    }
    (points, triangles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_triangle_covers_the_large_one_and_turns_as_it() {
        let corners = [Vec3::ZERO, Vec3::X * 4.0, Vec3::Y * 2.0];
        for cuts in 0..=MOST_CUTS {
            let (points, triangles) = cut(1 << cuts);
            assert_eq!(triangles.len(), 4usize.pow(cuts));
            let area: f32 = triangles
                .iter()
                .map(|triangle| {
                    let [a, b, c] = triangle.map(|at| {
                        let weights = points[at as usize];
                        corners[0] * weights.x + corners[1] * weights.y + corners[2] * weights.z
                    });
                    (b - a).cross(c - a).z / 2.0
                })
                .inspect(|&area| assert!(area > 0.0))
                .sum();
            assert!((area - 4.0).abs() < 1e-4);
        }
    }
}
