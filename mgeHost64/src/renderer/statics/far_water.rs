//! The water among the distant statics: the water subsets of the places in view, which
//! `far_water` gives to the water (`water/volume.rs`).

use super::{Geometry, Resident, Statics, cells_around, hidden};
use crate::renderer::sphere_in;
use crate::renderer::water::FarWater;

impl Statics {
    /// The water among the distant statics of the frame: the water subsets within the
    /// draw distance that are in the view (`planes`), with their buffers. A merged one comes
    /// to the GPU as a merged static does. `loaded` is the range of x and y of the cells that
    /// the game has loaded: the game draws the meshes of their places near the camera.
    pub fn far_water(&mut self, eye: [f32; 3], planes: &[[f32; 4]; 6], loaded: [f32; 4]) -> Vec<FarWater> {
        let mut found = Vec::new();
        if self.failed || !self.settings.statics {
            return found;
        }
        let Some(catalog) = self.catalog.clone() else { return found };
        let Some(world) = catalog.worlds.get(&self.world) else {
            return found;
        };
        let reach = self.settings.draw_distance;
        let admit = self.ring();
        for (x, y) in cells_around(eye, admit) {
            let Some(list) = world.water_cells.get(&(x, y)) else {
                continue;
            };
            for index in list {
                let instance = &catalog.instances[*index as usize];
                if hidden(&self.shown, instance.group) {
                    continue;
                }
                let subset = &catalog.subsets[instance.subset as usize];
                let Some(look) = subset.look.as_deref() else { continue };
                let to = [
                    instance.center[0] - eye[0],
                    instance.center[1] - eye[1],
                    instance.center[2] - eye[2],
                ];
                if !subset.components.is_empty()
                    && (to[0] * to[0] + to[1] * to[1]).sqrt() <= admit + instance.radius
                    && self.may_ask(instance.subset)
                {
                    self.wanted.push(instance.subset);
                }
                let Some(Resident {
                    geometry: Geometry::Own { vertices, indexes },
                    faces,
                    ..
                }) = self.resident.get(&instance.subset)
                else {
                    continue;
                };
                let range = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
                if range > reach + instance.radius {
                    continue;
                }
                if !sphere_in(planes, instance.center, instance.radius) {
                    continue;
                }
                // The place of the reference is the translation of its world matrix.
                let (px, py) = (instance.world[12], instance.world[13]);
                found.push(FarWater {
                    vertices: vertices.clone(),
                    indexes: indexes.clone(),
                    triangles: faces[0],
                    world: instance.world,
                    look: *look,
                    loaded: px >= loaded[0] && py >= loaded[1] && px < loaded[2] && py < loaded[3],
                    texture: self
                        .gpu
                        .as_ref()
                        .and_then(|gpu| gpu.texture_views.get(subset.texture as usize).cloned()),
                });
            }
        }
        found
    }
}
