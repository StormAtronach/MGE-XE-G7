//! The distant statics in a map tile (`super::super::map_tile`): the places over one cell of the
//! exterior, chosen on the CPU (a tile comes at a crossing of a cell border or at a new place, not
//! in each frame).

use super::{
    CELL, Catalog, FAILED, Frame, Geometry, NO_CATALOG, NO_GPU, NO_WORLD, OFF, Resident, Statics, hidden, uniforms_of,
};
use nirender_wgpu::SceneView;
use nirender_wgpu::pass_report::Skip;
use nirender_wgpu::wgpu;
use std::time::{Duration, Instant};

/// The cells round the cell of a tile whose places can reach into it.
const REACH: i32 = 2;
/// The end of the wait of a tile for the subsets over its cell: a guard against a disk that does
/// not answer. At a new place (a load, a door) the tiles come before the first view of it, so the
/// subsets are not on the GPU yet, and a tile waits until they are: it is drawn once, and what is
/// missing then is missing on the map from then on. In play the subsets of the cells round the
/// player are there.
const TILE_WAIT: Duration = Duration::from_secs(5);

/// The work for the map tiles of a session.
#[derive(Default)]
pub(super) struct TileCounts {
    /// The places over the tiles whose subset was not on the GPU at their draw.
    missing: u64,
    /// The tiles that waited for subsets, the time of all waits and of the longest.
    waits: u32,
    waited: Duration,
    longest: Duration,
}

/// The circle round `center` with `radius`, from above, touches the cell.
fn over_cell(cell: [i32; 2], center: [f32; 3], radius: f32) -> bool {
    let outside = |axis: usize| {
        let low = cell[axis] as f32 * CELL;
        (low - center[axis]).max(center[axis] - low - CELL).max(0.0)
    };
    let (x, y) = (outside(0), outside(1));
    x * x + y * y <= radius * radius
}

/// The places over `cell` of the exterior, each by its number in the catalog. The name of the
/// exterior is empty.
fn places_over(catalog: &Catalog, cell: [i32; 2]) -> impl Iterator<Item = u32> + '_ {
    let cells = catalog.worlds.get(&[][..]).map(|world| &world.cells);
    (cell[1] - REACH..=cell[1] + REACH)
        .flat_map(move |y| (cell[0] - REACH..=cell[0] + REACH).map(move |x| (x, y)))
        .filter_map(move |at| cells?.get(&at))
        .flatten()
        .copied()
        .filter(move |&index| {
            let instance = &catalog.instances[index as usize];
            over_cell(cell, instance.center, instance.radius)
        })
}

impl Statics {
    /// Brings the subsets over `cell` of the exterior to the GPU, with a wait ([`TILE_WAIT`]).
    /// A merged subset comes only when it fits under the cap.
    pub fn load_over_cell(&mut self, scene: &SceneView, cell: [i32; 2]) {
        let (Some(catalog), Some(requests)) = (self.catalog.clone(), self.requests.clone()) else {
            return;
        };
        if self.failed || !self.settings.statics || self.gpu.is_none() {
            return;
        }
        let mut wanted: Vec<u32> = places_over(&catalog, cell)
            .map(|index| catalog.instances[index as usize].subset)
            .filter(|subset| !self.resident.contains_key(subset))
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        let mut merged = self.merged_bytes;
        for &subset in &wanted {
            if catalog.merged_place.contains_key(&subset) {
                merged += catalog.subsets[subset as usize].bytes();
            }
            if merged <= self.merged_cap && self.may_ask(subset) {
                self.requested.insert(subset);
                let _ = requests.send(subset);
            }
        }
        let coming = |statics: &Statics| wanted.iter().any(|subset| statics.requested.contains(subset));
        if !coming(self) {
            return;
        }
        let started = Instant::now();
        let before = self.prefetch_until;
        // The arrivals are taken in short steps: others that were asked for before do not hold the tile.
        while coming(self) && !self.failed && started.elapsed() < TILE_WAIT {
            self.prefetch_until = Some(Instant::now() + Duration::from_millis(2));
            self.take_arrivals(scene.device, scene.queue, [0.0; 3]);
        }
        self.prefetch_until = before;
        let waited = started.elapsed();
        self.tile_counts.waits += 1;
        self.tile_counts.waited += waited;
        self.tile_counts.longest = self.tile_counts.longest.max(waited);
    }

    /// Draws the statics over `cell` of the exterior into the pass of a map tile, with the view
    /// group `view` of the tile: each at its finest level, without the handoff to the game.
    /// Returns the number of draws, or why there are none.
    pub fn draw_map_tile(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        view: &wgpu::BindGroup,
        cell: [i32; 2],
    ) -> Result<u32, Skip> {
        if self.failed {
            return Err(FAILED);
        }
        if !self.settings.statics {
            return Err(OFF);
        }
        let catalog = self.catalog.clone().ok_or(NO_CATALOG)?;
        let gpu = self.gpu.as_mut().ok_or(NO_GPU)?;
        if !catalog.worlds.contains_key(&[][..]) {
            return Err(NO_WORLD);
        }
        self.draws.clear();
        for index in places_over(&catalog, cell) {
            let instance = &catalog.instances[index as usize];
            if hidden(&self.shown, instance.group) {
                continue;
            }
            let Some(resident) = self.resident.get(&instance.subset) else {
                self.tile_counts.missing += 1;
                continue;
            };
            let faces = resident.faces[0];
            if faces != 0 {
                let texture = catalog.subsets[instance.subset as usize].texture;
                self.draws.push((texture, instance.subset, index, faces));
            }
        }
        self.draws.sort_unstable();
        // The values are the same for every tile, so one set serves all tiles of a submit.
        if gpu.tile_set.is_none() {
            let set = gpu.make_buffer_set(scene.device);
            let values = uniforms_of(&Frame {
                eye: [0.0; 4],
                planes: [[0.0; 4]; 6],
                fog_end: 0.0,
                time: 0.0,
            });
            scene.queue.write_buffer(&set.uniforms, 0, bytemuck::bytes_of(&values));
            gpu.tile_set = Some(set);
        }
        let set = gpu.tile_set.as_ref().ok_or(NO_GPU)?;
        pass.set_pipeline(&gpu.pipelines.picture);
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &set.group, &[]);
        pass.set_vertex_buffer(1, gpu.instances.slice(..));
        let mut bound = None;
        let mut drawn = 0;
        // The places of a subset that follow each other in the list are one draw.
        for run in self
            .draws
            .chunk_by(|a, b| (a.0, a.1) == (b.0, b.1) && a.2.checked_add(1) == Some(b.2))
        {
            let (texture, subset, first, faces) = run[0];
            let Some(Resident {
                geometry: Geometry::Pool(slot),
                ..
            }) = self.resident.get(&subset)
            else {
                continue;
            };
            if bound != Some(texture) {
                let Some((vertices, indexes)) = gpu.pools.buffers(texture) else {
                    continue;
                };
                bound = Some(texture);
                pass.set_bind_group(2, &gpu.textures[texture as usize], &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indexes.slice(..), wgpu::IndexFormat::Uint16);
            }
            pass.draw_indexed(
                slot.first_index..slot.first_index + faces * 3,
                slot.base_vertex as i32,
                first..first + run.len() as u32,
            );
            drawn += 1;
        }
        Ok(drawn)
    }

    /// The work for the map tiles of the session, for the report.
    pub fn tile_report(&self) -> String {
        let counts = &self.tile_counts;
        format!(
            "{} of them waited for statics, {:.1} ms in all, the longest {:.1} ms; {} places over them were not on the GPU",
            counts.waits,
            counts.waited.as_secs_f64() * 1000.0,
            counts.longest.as_secs_f64() * 1000.0,
            counts.missing
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_over_a_cell_that_its_circle_touches() {
        // The cell (-1, 0): x from -8192 to 0, y from 0 to 8192.
        let cell = [-1, 0];
        assert!(over_cell(cell, [-4000.0, 4000.0, 900.0], 0.0));
        assert!(over_cell(cell, [100.0, 4000.0, 0.0], 101.0));
        assert!(!over_cell(cell, [100.0, 4000.0, 0.0], 99.0));
        // By a corner the distance counts, not each axis by itself.
        assert!(!over_cell(cell, [80.0, 8272.0, 0.0], 100.0));
        assert!(over_cell(cell, [80.0, 8272.0, 0.0], 114.0));
    }
}
