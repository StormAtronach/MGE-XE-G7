//! The grass of the distant statics (`rendergrass.cpp` and `XE Mod Grass.fx` of the Direct3D 9
//! path): the places of a world space by cell and tile, the choice of the places of a view, the
//! records kept from call to call, the values of a frame, the pipelines and the groups, and the
//! draws of the main view and of the views of their own. The places come with the catalog of the
//! statics and their subsets from its resident pool (`statics.rs`).

use std::collections::HashMap;
use std::time::Instant;

use nirender_wgpu::SceneView;
use nirender_wgpu::objects::Create;
use nirender_wgpu::wgpu;

use super::{
    FAILED, Geometry, GrassParts, Resident, STATICS_VERTEX, Statics, Target, VERTEX, World, cells_around, grass_gpu, hidden,
    world_matrix,
};
use crate::renderer::core_files::{COMMON, GRASS, SHADOW};
use crate::renderer::sphere_in;

/// `MaxGrassElements` of the Direct3D 9 path: the grass records of a frame.
pub(super) const GRASS_RECORDS: usize = 16384;

/// The bytes of a grass record: three rows of four numbers.
pub(super) const GRASS_RECORD: usize = 64;

/// A place of a grass static.
pub(super) struct GrassPlace {
    pub(super) first_subset: u32,
    pub(super) subset_count: u32,
    pub(super) position: [f32; 3],
    pub(super) rotation: [f32; 3],
    pub(super) scale: f32,
    /// A sphere around the position that has all of the model.
    pub(super) radius: f32,
    /// The vis group of the place: 0 for none.
    pub(super) group: u16,
    /// What the layer of the save leaves of the tuft: [`GrassPlace::WHOLE`] for all of its size, 0 for none.
    pub(super) size: u8,
}

/// The edge of a tile of a grass cell, in units: a cell has 8 by 8 tiles.
const GRASS_TILE: f32 = 1024.0;

/// Why a place is not in the view.
#[derive(Debug, PartialEq)]
enum GrassMiss {
    TooFar,
    OutOfView,
}

impl GrassPlace {
    pub(super) const WHOLE: u8 = u8::MAX;

    /// [`size`](Self::size) as a part of the size that the plugin gives the tuft.
    pub(super) fn part(&self) -> f32 {
        self.size as f32 / Self::WHOLE as f32
    }

    /// The tile of the place: its row and its column, in tiles of [`GRASS_TILE`] units.
    fn tile(&self) -> (i32, i32) {
        (
            (self.position[1] / GRASS_TILE).floor() as i32,
            (self.position[0] / GRASS_TILE).floor() as i32,
        )
    }

    /// Why the place, with its radius times `growth`, is not in the view of the eye with the view
    /// range and the planes of the view: [`None`] when it is taken.
    fn miss(&self, eye: [f32; 3], range: f32, planes: &[[f32; 4]; 6], growth: f32) -> Option<GrassMiss> {
        let radius = self.radius * growth;
        let to = [
            self.position[0] - eye[0],
            self.position[1] - eye[1],
            self.position[2] - eye[2],
        ];
        let reach = range + radius;
        if to[0] * to[0] + to[1] * to[1] + to[2] * to[2] > reach * reach {
            return Some(GrassMiss::TooFar);
        }
        if !sphere_in(planes, self.position, radius) {
            return Some(GrassMiss::OutOfView);
        }
        None
    }
}

/// The grass past the view range of the game (W878): with the distance fewer places have their
/// grass, and those that keep it grow, so the ground stays covered.
#[derive(Clone, Copy, Debug)]
pub(super) struct Thin {
    /// All the grass is there up to this distance: the view range of the game.
    start: f32,
    /// No grass is there from this distance on.
    end: f32,
}

impl Thin {
    pub(super) fn new(start: f32, end: f32) -> Thin {
        Thin { start, end }
    }

    /// The part of the way to the end after which the last grass goes.
    pub(super) const FADE: f32 = 0.8;
    /// The powers of the distance with which a piece grows wide and tall. A piece that grew as
    /// fast as the distance would keep all of the cover, and look like a bush from the side.
    pub(super) const WIDE: f32 = 0.75;
    pub(super) const TALL: f32 = 0.35;

    /// The share of the places that keep their grass at `distance`: it falls with the square of
    /// the distance, so a ring twice as far has the same number of pieces for each degree.
    fn share(&self, distance: f32) -> f32 {
        if distance <= self.start {
            return 1.0;
        }
        let near = self.start / distance;
        let fade = (self.end - distance) / (self.end * (1.0 - Self::FADE));
        near * near * fade.clamp(0.0, 1.0)
    }

    /// The rank of a place, 0 to 1: the place keeps its grass while the share is over it. The
    /// steps of the golden ratio spread the ranks of places that follow each other.
    pub(super) fn rank(index: u32) -> f32 {
        (index.wrapping_mul(0x9E37_79B9) >> 8) as f32 / (1 << 24) as f32
    }

    /// How much wider and taller the grass of a place is at `distance`, or [`None`] when it has
    /// none. A piece shrinks into the ground before it goes, so none disappears at once.
    fn size(&self, index: u32, distance: f32) -> Option<[f32; 2]> {
        let (share, rank) = (self.share(distance), Self::rank(index));
        if share <= rank {
            return None;
        }
        let shown = ((share - rank) / ((rank / 0.85).min(1.0) - rank).max(1e-6)).min(1.0);
        let far = (distance / self.start).max(1.0);
        Some([far.powf(Self::WIDE) * shown, far.powf(Self::TALL) * shown])
    }

    /// The most that a piece grows.
    pub(super) fn growth(&self) -> f32 {
        (self.end / self.start).max(1.0).powf(Self::WIDE)
    }
}

/// A run of the places of a grass cell that lie in one tile, with the box of their positions and
/// the largest radius among them.
pub(super) struct GrassTile {
    first: u32,
    count: u32,
    min: [f32; 3],
    max: [f32; 3],
    /// The largest radius of its places.
    pub(super) radius: f32,
}

impl GrassTile {
    /// The tile of the places `members` (not empty), starting at `first` in the list of the cell.
    fn of(first: u32, members: &[&GrassPlace]) -> GrassTile {
        let mut tile = GrassTile {
            first,
            count: members.len() as u32,
            min: [f32::MAX; 3],
            max: [f32::MIN; 3],
            radius: 0.0,
        };
        for place in members {
            for axis in 0..3 {
                tile.min[axis] = tile.min[axis].min(place.position[axis]);
                tile.max[axis] = tile.max[axis].max(place.position[axis]);
            }
            tile.radius = tile.radius.max(place.radius);
        }
        tile
    }

    pub(super) fn range(&self) -> std::ops::Range<usize> {
        self.first as usize..(self.first + self.count) as usize
    }

    /// True when [`GrassPlace::miss`] is `Some` for every place of the tile. The range test takes
    /// the nearest point of the box in place of the position, and each plane test takes the
    /// corner of the box that lies farthest along the normal of the plane. Both use the largest
    /// radius in place of the radius. The operations are those of the place test and each is
    /// monotonic in the position and in the radius, so a place inside the box cannot pass where
    /// the box fails, in the numbers of the machine too.
    pub(super) fn misses(&self, eye: [f32; 3], range: f32, planes: &[[f32; 4]], growth: f32) -> bool {
        let radius = self.radius * growth;
        let to: [f32; 3] =
            core::array::from_fn(|axis| (self.min[axis] - eye[axis]).max(0.0).max(eye[axis] - self.max[axis]));
        let reach = range + radius;
        if to[0] * to[0] + to[1] * to[1] + to[2] * to[2] > reach * reach {
            return true;
        }
        planes.iter().any(|plane| {
            let corner: [f32; 3] =
                core::array::from_fn(|axis| if plane[axis] >= 0.0 { self.max[axis] } else { self.min[axis] });
            plane[0] * corner[0] + plane[1] * corner[1] + plane[2] * corner[2] + plane[3] < -radius
        })
    }
}

/// The grass places of one cell of the world, in tile order, with the tiles. The list holds
/// indexes into `Catalog::grass`.
#[derive(Default)]
pub(super) struct GrassCell {
    pub(super) places: Vec<u32>,
    pub(super) tiles: Vec<GrassTile>,
}

impl GrassCell {
    /// Orders the places by tile (row by row, and in the order of the catalog within a tile) and
    /// makes the tiles. Called once, when the catalog is made.
    fn make_tiles(&mut self, grass: &[GrassPlace]) {
        self.places.sort_by_key(|index| (grass[*index as usize].tile(), *index));
        self.tiles.clear();
        let mut first = 0;
        while first < self.places.len() {
            let tile = grass[self.places[first] as usize].tile();
            let end = first
                + self.places[first..]
                    .iter()
                    .take_while(|index| grass[**index as usize].tile() == tile)
                    .count();
            let members: Vec<&GrassPlace> = self.places[first..end].iter().map(|index| &grass[*index as usize]).collect();
            self.tiles.push(GrassTile::of(first as u32, &members));
            first = end;
        }
    }

    /// The places of the tiles that can have a place for the view, in the order of the cell, each
    /// with its position in the list of the cell.
    fn reachable<'a>(
        &'a self,
        eye: [f32; 3],
        range: f32,
        planes: &'a [[f32; 4]; 6],
        growth: f32,
    ) -> impl Iterator<Item = (usize, u32)> + 'a {
        self.tiles
            .iter()
            .filter(move |tile| !tile.misses(eye, range, planes, growth))
            .flat_map(move |tile| tile.range().map(move |at| (at, self.places[at])))
    }
}

/// The number of calls after which a cell that no call walks loses its records. A cell at the
/// edge of the reach keeps them while the eye moves to and fro across the edge of the cell.
const GRASS_KEEP_CALLS: u64 = 8;

/// The records of the places of one grass cell, each made when its place is first taken.
struct CellRecords {
    /// One for each place of the cell, in the order of [`GrassCell::places`].
    records: Vec<Option<[f32; 12]>>,
    /// The number of the last call that walked the cell.
    walked: u64,
}

impl CellRecords {
    /// The record of the place at `at` in the list of the cell. A record that is made adds to `made`.
    fn record(&mut self, at: usize, place: &GrassPlace, made: &mut u64) -> [f32; 12] {
        *self.records[at].get_or_insert_with(|| {
            *made += 1;
            grass_record(&world_matrix(place.position, place.rotation, place.scale))
        })
    }
}

/// The records of the grass places that the calls keep, by world space and cell. A record only
/// depends on its place, so the records stay valid until the catalog changes.
#[derive(Default)]
pub(super) struct GrassKept {
    worlds: HashMap<Vec<u8>, HashMap<(i32, i32), CellRecords>>,
    /// The number of the current call.
    call: u64,
}

/// The records of one world space during one call. The world space enters the map with its
/// first cell, so a call that makes no records (an interior with no grass) allocates nothing.
struct GrassKeep<'a> {
    worlds: &'a mut HashMap<Vec<u8>, HashMap<(i32, i32), CellRecords>>,
    world: &'a [u8],
    call: u64,
}

impl GrassKept {
    /// Starts a call in the world space `world`.
    fn begin<'a>(&'a mut self, world: &'a [u8]) -> GrassKeep<'a> {
        self.call += 1;
        GrassKeep {
            worlds: &mut self.worlds,
            world,
            call: self.call,
        }
    }

    /// Ends a call: the cells that no call walked in the last [`GRASS_KEEP_CALLS`] calls go, and
    /// the world spaces that have no cell left.
    fn end(&mut self) {
        let call = self.call;
        self.worlds.retain(|_, cells| {
            cells.retain(|_, cell| call - cell.walked <= GRASS_KEEP_CALLS);
            !cells.is_empty()
        });
    }

    /// The number of cells with records, and the bytes of their records.
    pub(super) fn size(&self) -> (usize, usize) {
        let cells = self.worlds.values().flat_map(|cells| cells.values());
        cells.fold((0, 0), |(count, bytes), cell| {
            (
                count + 1,
                bytes + cell.records.len() * std::mem::size_of::<Option<[f32; 12]>>(),
            )
        })
    }
}

impl GrassKeep<'_> {
    /// Marks the cell as walked by this call, when it has records.
    fn walk(&mut self, key: (i32, i32)) {
        if let Some(cell) = self.worlds.get_mut(self.world).and_then(|cells| cells.get_mut(&key)) {
            cell.walked = self.call;
        }
    }

    /// The records of the cell, empty when it has none yet, for a cell of `places` places.
    fn cell(&mut self, key: (i32, i32), places: usize) -> &mut CellRecords {
        let call = self.call;
        if !self.worlds.contains_key(self.world) {
            self.worlds.insert(self.world.to_vec(), HashMap::new());
        }
        let cells = self.worlds.get_mut(self.world).expect("the world space is inserted above");
        cells.entry(key).or_insert_with(|| CellRecords {
            records: vec![None; places],
            walked: call,
        })
    }
}

/// What a grass call sees: the eye, the view range of the game, the planes of the view, and the
/// most draws that the call may make.
struct GrassSight {
    eye: [f32; 3],
    range: f32,
    planes: [[f32; 4]; 6],
    limit: usize,
    /// The grass past the view range of the game, when there is some.
    thin: Option<Thin>,
    /// The far plane of the game, for the call before the world of the game: the grass that is
    /// wholly before it is left to the call at the end of that world.
    past: Option<[f32; 4]>,
}

/// What a grass call needs of a subset that is on the GPU.
struct GrassSubset {
    texture: u32,
    bent: f32,
}

/// One draw of a grass call: a subset of a place, with its record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GrassDraw {
    texture: u32,
    subset: u32,
    record: [f32; 12],
    bent: f32,
    /// How much wider and taller the grass is: 0 for the size of the model.
    size: [f32; 2],
}

/// A grass record with the axes of its model wider and taller.
fn grown(mut record: [f32; 12], size: [f32; 2]) -> [f32; 12] {
    for row in record.as_chunks_mut::<4>().0 {
        row[0] *= size[0];
        row[1] *= size[0];
        row[2] *= size[1];
    }
    record
}

impl World {
    /// Orders the places of each grass cell by tile and makes the tiles. Called once, when the
    /// catalog is made.
    pub(super) fn make_grass_tiles(&mut self, grass: &[GrassPlace]) {
        for cell in self.grass_cells.values_mut() {
            cell.make_tiles(grass);
        }
    }

    /// Chooses the grass draws for a view: each place in the cells within the range of the eye
    /// that is not hidden, is within the range and the planes, and has a subset on the GPU. The
    /// draws go to `draws`, at most `sight.limit` of them. Returns true when the limit cut the choice.
    #[allow(clippy::too_many_arguments)]
    fn choose_grass(
        &self,
        grass: &[GrassPlace],
        sight: &GrassSight,
        hidden: impl Fn(u16) -> bool,
        subset: impl Fn(u32) -> Option<GrassSubset>,
        draws: &mut Vec<GrassDraw>,
        counts: &mut GrassParts,
        mut keep: GrassKeep<'_>,
    ) -> bool {
        let eye = sight.eye;
        let growth = sight.thin.map_or(1.0, |thin| thin.growth());
        for (x, y) in cells_around(eye, sight.range) {
            let Some(cell) = self.grass_cells.get(&(x, y)) else { continue };
            keep.walk((x, y));
            let mut places = cell.reachable(eye, sight.range, &sight.planes, growth).peekable();
            if places.peek().is_none() {
                counts.skipped += cell.places.len() as u64;
                continue;
            }
            let kept = keep.cell((x, y), cell.places.len());
            let visited_before = counts.visited;
            for (at, index) in places {
                let place = &grass[index as usize];
                counts.visited += 1;
                if place.size == 0 || hidden(place.group) {
                    counts.hidden += 1;
                    continue;
                }
                let mut size = [place.part(); 2];
                if let Some(thin) = sight.thin {
                    let to: [f32; 3] = core::array::from_fn(|axis| place.position[axis] - eye[axis]);
                    let distance = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
                    if distance > thin.start {
                        let Some(grown) = thin.size(index, distance) else {
                            counts.too_far += 1;
                            continue;
                        };
                        size = grown.map(|grown| grown * place.part());
                    }
                }
                let place_growth = size[0].max(size[1]);
                if size == [1.0; 2] {
                    size = [0.0; 2];
                }
                if let Some(plane) = sight.past {
                    let p = place.position;
                    if plane[0] * p[0] + plane[1] * p[1] + plane[2] * p[2] + plane[3] > place.radius * place_growth {
                        counts.out_of_view += 1;
                        continue;
                    }
                }
                match place.miss(eye, sight.range, &sight.planes, place_growth) {
                    Some(GrassMiss::TooFar) => {
                        counts.too_far += 1;
                        continue;
                    }
                    Some(GrassMiss::OutOfView) => {
                        counts.out_of_view += 1;
                        continue;
                    }
                    None => {}
                }
                let draws_before = draws.len();
                let mut record = None;
                for id in place.first_subset..place.first_subset + place.subset_count {
                    let Some(on_gpu) = subset(id) else {
                        counts.subset_misses += 1;
                        continue;
                    };
                    if draws.len() == sight.limit {
                        return true;
                    }
                    let record = *record.get_or_insert_with(|| {
                        let record = kept.record(at, place, &mut counts.records_made);
                        if size == [0.0; 2] { record } else { grown(record, size) }
                    });
                    draws.push(GrassDraw {
                        texture: on_gpu.texture,
                        subset: id,
                        record,
                        bent: on_gpu.bent,
                        size,
                    });
                }
                counts.without_resident += (draws.len() == draws_before) as u64;
            }
            counts.skipped += cell.places.len() as u64 - (counts.visited - visited_before);
        }
        false
    }
}

/// The draws of a grass call in the order of the draw: by texture, then by subset, then by the
/// place in which the call found them. The key is a total order, so equal draws keep the order
/// of the choice and the same view gives the same records.
#[derive(Default)]
pub(super) struct GrassOrder {
    keys: Vec<(u32, u32, u32)>,
}

impl GrassOrder {
    /// Sorts the draws given as (texture, subset) in the order of their choice.
    fn sort(&mut self, draws: impl Iterator<Item = (u32, u32)>) {
        self.keys.clear();
        self.keys.extend(
            draws
                .enumerate()
                .map(|(index, (texture, subset))| (texture, subset, index as u32)),
        );
        // A stable sort on the texture and the subset: the draws start in the order of their choice, so equal ones keep it, and the key is a total order of (texture, subset, index).
        self.keys.sort_by_key(|key| (key.0, key.1));
    }
}

/// The hash of the record list of a grass call, as two numbers: `ordered` hashes the records in
/// the order of the draw, so a change of the order changes it; `unordered` adds the hashes of the
/// records, so it holds the set of the records and not their order. A record is the 16 floats that
/// go to the GPU, hashed by their bits. It is a proof that two builds draw the same grass: a
/// picture does not show the order of the draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GrassHash {
    ordered: u64,
    unordered: u64,
}

impl GrassHash {
    /// The floats of one record.
    const RECORD_FLOATS: usize = 16;
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x100_0000_01b3;

    /// The hash of `records`, the floats of whole records one after the other.
    fn of(records: &[f32]) -> GrassHash {
        let (whole, rest) = records.as_chunks::<{ Self::RECORD_FLOATS }>();
        debug_assert!(rest.is_empty());
        let mut hash = GrassHash {
            ordered: Self::FNV_OFFSET,
            unordered: 0,
        };
        for record in whole {
            let one = record.iter().fold(Self::FNV_OFFSET, |one, value| {
                (one ^ value.to_bits() as u64).wrapping_mul(Self::FNV_PRIME)
            });
            hash.ordered = (hash.ordered ^ one).wrapping_mul(Self::FNV_PRIME);
            hash.unordered = hash.unordered.wrapping_add(one);
        }
        hash
    }

    /// The report line of a call: the frame of the main view counted so far, the view it is for,
    /// the records drawn and whether the limit of records cut the choice.
    fn line(&self, frame: u64, main: bool, record_floats: usize, cut: bool) -> String {
        format!(
            "grass hash frame {} {}: {} records, cut {}, ordered {:016x}, unordered {:016x}",
            frame,
            if main { "main" } else { "view" },
            record_floats / Self::RECORD_FLOATS,
            cut,
            self.ordered,
            self.unordered
        )
    }
}

/// The places, the uniforms and the group of the grass for one call of a view of its own. The
/// writes of a call land before all commands of the frame (the one-submit rule), so each call
/// of a frame has a set of its own.
pub(super) struct GrassSet {
    records: wgpu::Buffer,
    uniforms: wgpu::Buffer,
    receiver: crate::renderer::shadow::ReceiverBuffer,
    group: wgpu::BindGroup,
}

/// The bytes of the buffers of one grass set: the places of a call, the uniforms and the values of
/// the shadow map.
pub(super) const GRASS_SET_BYTES: u64 = (GRASS_RECORDS * GRASS_RECORD) as u64
    + (size_of::<GrassUniforms>() + size_of::<crate::renderer::shadow::Receiver>()) as u64;

/// Where the grass of a call goes: the main view at the end of the world of the game, or a
/// view of its own (the `k`th call at the end of the world in the frame, D82 section 3.4f).
/// `Far` is the main view with the distant land, for the grass past the far plane of the game.
#[derive(Clone, Copy)]
pub enum GrassTarget {
    Main,
    Far,
    View(usize),
}

/// The values of a frame for the grass.
#[derive(Clone)]
pub struct GrassFrame {
    /// The position of the camera, and the view range of the game: the end of the grass.
    pub eye: [f32; 4],
    /// The fog colour of the near cells (the game view has the start and the end of their
    /// linear fog).
    pub fog_color: [f32; 4],
    pub sun_color: [f32; 4],
    pub ambient: [f32; 4],
    /// The smooth wind, and the time of the game in z.
    pub wind: [f32; 4],
    /// The position of the player, and 1 in w when it is known.
    pub foot: [f32; 4],
    pub planes: [[f32; 4]; 6],
    /// How far the grass goes: the view range of the game, or more (`distant_land.grass.distance`).
    pub end: f32,
    /// The far plane of the game, for the call with the distant land.
    pub past: Option<[f32; 4]>,
    /// The shadow map of the frame, when the frame has one.
    pub shadow: Option<GrassShadow>,
    /// The values of the shadow: the built-in ones or those of a core mod.
    pub shadow_values: crate::renderer::core_mods::ShadowValues,
}

/// The shadow map for the grass of a frame (`renderGrassInst` of the Direct3D 9 path).
#[derive(Clone)]
pub struct GrassShadow {
    /// The shadow map: a depth array of the cascades.
    pub map: std::rc::Rc<wgpu::TextureView>,
    /// The values of the map for the grass, for a position less the eye.
    pub receiver: crate::renderer::shadow::Receiver,
    /// The visibility of the sun, for the light that `shadowSunEstimate` gives.
    pub sun_vis: f32,
    /// The day of the hour (1 less the night): the shadow fades out through dusk and in
    /// through dawn, as the shadow of the ground under the grass does.
    pub day: f32,
    /// The camera is above the sea: the fog weakens the shadow less below it.
    pub above_sea: bool,
    /// The shadow of a blade ends as the shadow of the ground under it: the fade in the fog
    /// (tunable `grass.shadow`, 2). With 1, as the Direct3D 9 path: no fade.
    pub edge: bool,
    /// The temporal history of the shadow (`shadow_temporal.rs`) when it serves the frame: the
    /// main view's grass reads it, a view of its own does not.
    pub history: Option<crate::renderer::shadow_temporal::Receivers>,
}

/// A group of the main view's grass and the shadow map and the history that it binds.
pub(super) struct GrassGroup {
    pub(super) group: wgpu::BindGroup,
    pub(super) map: wgpu::TextureView,
    pub(super) history: wgpu::TextureView,
}

/// The groups of the main view's grass that are kept: the two histories with the map, and one
/// with no history.
pub(super) const GRASS_GROUPS_KEPT: usize = 3;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct GrassUniforms {
    /// x: the end of the grass. y: the distance from which it has the fog of the distant land.
    range: [f32; 4],
    fog_color: [f32; 4],
    sun_color: [f32; 4],
    ambient: [f32; 4],
    wind: [f32; 4],
    foot: [f32; 4],
    /// `shadecolor`, and `shade` of `shadowSunEstimate`.
    shade: [f32; 4],
    /// x: 1 with a shadow map. y: the light of the sun for `shadowSunEstimate` (the luminance
    /// of its colour, times 0.25 + 0.75 of its visibility, times the day of the hour as the
    /// ground gets it). z: 1 above the sea. w: 1 for the fade of the ground at the edge and in
    /// the fog.
    shadow: [f32; 4],
    /// The temporal history of the shadow: the matrix from a position less the eye to the screen
    /// of the history's frame (`Receivers::from_relative`), and its row (`Receivers::temporal`,
    /// x 0 where it does not serve).
    history: [f32; 16],
    temporal: [f32; 4],
}

/// The grass shader (`XE Mod Grass.fx`) with the shadow, the lighting and the grass hooks of
/// the session (`core_mods.rs`).
pub(in crate::renderer) fn grass_source(draw_hooks: &str, grass_hooks: &str) -> String {
    format!(
        "{}{}{}{}{}{}{grass_hooks}",
        crate::renderer::view::wgsl(),
        COMMON.part("scattering"),
        COMMON.part("fog"),
        GRASS.stored(None),
        SHADOW.part("receiver"),
        crate::renderer::lamp_grid::light_wgsl(draw_hooks)
    )
}

/// The units of the core mods whose hooks the grass takes, in the order of
/// [`GrassPipelines::new`]'s hook texts.
pub(super) const GRASS_UNITS: [crate::renderer::core_mods::ModFile; 3] = [
    crate::renderer::core_mods::ModFile::Shadow,
    crate::renderer::core_mods::ModFile::Lighting,
    crate::renderer::core_mods::ModFile::Grass,
];

/// The three columns of a world matrix of Direct3D that a position uses, as a grass record.
pub(super) fn grass_record(world: &[f32; 16]) -> [f32; 12] {
    [
        world[0], world[4], world[8], world[12], world[1], world[5], world[9], world[13], world[2], world[6], world[10],
        world[14],
    ]
}

/// The place of a grass blade in the records of a frame: its world matrix as four rows.
const GRASS_PLACE: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];

/// The three pipelines of the grass, made with the shadow hooks of one build.
pub(super) struct GrassPipelines {
    /// Into the pass of the game.
    pub(super) fill: wgpu::RenderPipeline,
    /// The same as lines, when the device has the line mode: for a frame in wireframe.
    pub(super) lines: Option<wgpu::RenderPipeline>,
    /// Into a pass with one sample (a view of its own into a rendered texture): no alpha to
    /// coverage.
    pub(super) picture: wgpu::RenderPipeline,
}

impl GrassPipelines {
    /// The pipelines of the grass shader with `hooks` (the texts of [`GRASS_UNITS`]), in
    /// `layout`.
    pub(super) fn new(
        target: &Target,
        layout: &wgpu::PipelineLayout,
        alpha_to_coverage: bool,
        hooks: &[String],
    ) -> GrassPipelines {
        let lines = target.device.features().contains(wgpu::Features::POLYGON_MODE_LINE);
        let source = grass_source(&hooks[..2].concat(), &hooks[2]);
        let module = target.device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grass"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let make = |polygon_mode: wgpu::PolygonMode, multisample: wgpu::MultisampleState| {
            grass_pipeline_of(
                target,
                layout,
                &module,
                &STATICS_VERTEX,
                &GRASS_PLACE,
                polygon_mode,
                multisample,
            )
        };
        GrassPipelines {
            fill: make(wgpu::PolygonMode::Fill, target.multisample(alpha_to_coverage)),
            lines: lines.then(|| make(wgpu::PolygonMode::Line, target.multisample(alpha_to_coverage))),
            picture: make(wgpu::PolygonMode::Fill, Default::default()),
        }
    }
}

/// The grass comes after the world of the game, so a blade can stand in front of a lamp: it covers
/// the glow there, which the picture holds as 1 less its alpha (`glow.rs` of the crate). The larger
/// alpha wins, so an edge with a coverage under 1 makes no glow of its own.
const COVERS_GLOW: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent::REPLACE,
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    },
};

/// A pipeline of the grass: `module`, the vertices and the places of the blades, and
/// `polygon_mode` and `multisample`.
fn grass_pipeline_of(
    target: &Target,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    vertex: &[wgpu::VertexAttribute],
    grass_place: &[wgpu::VertexAttribute],
    polygon_mode: wgpu::PolygonMode,
    multisample: wgpu::MultisampleState,
) -> wgpu::RenderPipeline {
    target.device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("grass"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: VERTEX as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: vertex,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: GRASS_RECORD as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: grass_place,
                }),
            ],
        },
        // `CullMode = none` of the grass pass: the two sides of a blade.
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            polygon_mode,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: target.depth_format,
            depth_write_enabled: Some(true),
            depth_compare: Some(nirender_wgpu::depth::compare(wgpu::CompareFunction::LessEqual)),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        // The alpha of the blade is the coverage of its pixel with `alpha_to_coverage`.
        multisample,
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(crate::renderer::core_files::STORED_FS),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[
                    ("ALPHA_TO_COVERAGE", multisample.alpha_to_coverage_enabled as u32 as f64),
                    target.keeps_above_1(),
                ],
                ..Default::default()
            },
            targets: &[Some(wgpu::ColorTargetState {
                format: target.target_format,
                blend: Some(COVERS_GLOW),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The frame group of the grass: its uniforms and the values of the shadow map, the sampler of its
/// textures, the shadow map with its comparison sampler, and the shadow's history with its sampler.
pub(super) fn make_grass_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    (uniforms, receiver): (&wgpu::Buffer, &crate::renderer::shadow::ReceiverBuffer),
    sampler: &wgpu::Sampler,
    (map, map_sampler): (&wgpu::TextureView, &wgpu::Sampler),
    (history, history_sampler): (&wgpu::TextureView, &wgpu::Sampler),
) -> wgpu::BindGroup {
    device.counted_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("grass"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(map),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(map_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(history),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(history_sampler),
            },
            receiver.entry(6),
        ],
    })
}

/// The buffers and the group of a grass call that is not that of the main view: no shadow.
fn make_grass_set(device: &wgpu::Device, gpu: &super::Gpu) -> GrassSet {
    let uniforms = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("grass, a call of its own"),
        size: size_of::<GrassUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let records = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("grass, the places of a call of its own"),
        size: (GRASS_RECORDS * GRASS_RECORD) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let receiver = crate::renderer::shadow::ReceiverBuffer::new(device);
    let group = make_grass_group(
        device,
        &gpu.grass_layout,
        (&uniforms, &receiver),
        &gpu.grass_sampler,
        (&gpu.grass_no_shadow, &gpu.grass_shadow_sampler),
        (&gpu.grass_no_history, &gpu.grass_history_sampler),
    );
    GrassSet {
        records,
        uniforms,
        receiver,
        group,
    }
}

impl Statics {
    /// Makes the pipelines of the statics and of the grass again with the hooks of the session
    /// now, after a reload of the core mods (`mge.reloadDistantLand`, W426). The guard is that of
    /// the first build: a file that fails on the device is dropped for its built-in hooks. Before
    /// the GPU objects of the statics are there it makes nothing: their build takes the hooks of
    /// the session then, and a build that already runs on its thread is followed by this one
    /// ([`Statics::finish_load`]).
    pub fn reload_pipelines(&mut self, scene: &SceneView) {
        if let Some(making) = self.making.as_mut() {
            making.is_old = true;
        }
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let target = &Target::of(scene);
        let alpha_to_coverage = self.alpha_to_coverage;
        let layout = &gpu.pipeline_layout;
        gpu.pipelines = self.core_mods.first_build(
            scene.device,
            crate::renderer::core_mods::STATICS_HOME,
            crate::renderer::core_mods::ModFile::Lighting,
            |hooks| super::statics_pipelines(target, layout, alpha_to_coverage, hooks),
        );
        let layout = &gpu.grass_pipeline_layout;
        let pipelines =
            self.core_mods
                .first_build_of(scene.device, crate::renderer::core_mods::GRASS_HOME, &GRASS_UNITS, |hooks| {
                    GrassPipelines::new(target, layout, alpha_to_coverage, hooks)
                });
        gpu.grass_pipeline = pipelines.fill;
        gpu.grass_pipeline_lines = pipelines.lines;
        gpu.grass_picture_pipeline = pipelines.picture;
    }

    /// Draws the grass of the frame into the pass: the places within the view range of the
    /// game that are in the view, one draw for each subset.
    pub fn draw_grass(&mut self, scene: &SceneView, pass: &mut wgpu::RenderPass<'static>, frame: &GrassFrame) {
        if self.failed {
            nirender_wgpu::pass_report::note_skipped(crate::renderer::part::GRASS, FAILED);
            return;
        }
        if !self.settings.grass {
            nirender_wgpu::pass_report::note_skipped(crate::renderer::part::GRASS, "the grass is off");
            return;
        }
        let started = Instant::now();
        let drawn = self.draw_grass_timed(scene, pass, frame, GrassTarget::Main);
        nirender_wgpu::pass_report::note_result(crate::renderer::part::GRASS, drawn);
        self.grass_stats.calls += 1;
        self.grass_stats.seconds += started.elapsed().as_secs_f64();
        self.grass_stats.drawn += self.grass_draws.len() as u64;
    }

    /// Draws the grass past the far plane of the game, with the distant land.
    pub fn draw_far_grass(&mut self, scene: &SceneView, pass: &mut wgpu::RenderPass<'static>, frame: &GrassFrame) {
        if self.failed || !self.settings.grass {
            return;
        }
        if let Some(gpu) = self.gpu.as_mut()
            && gpu.far_grass.is_none()
        {
            gpu.far_grass = Some(make_grass_set(scene.device, gpu));
        }
        let started = Instant::now();
        let _ = self.draw_grass_timed(scene, pass, frame, GrassTarget::Far);
        self.grass_stats.seconds += started.elapsed().as_secs_f64();
        self.grass_stats.drawn += self.grass_draws.len() as u64;
    }

    /// Draws the grass of a view of its own, the `k`th call at the end of the world in the
    /// frame: the view group `view::tier_game(k)` has the projection of the game, and the call
    /// has places, uniforms and a group of its own. The view has no shadow on its grass. The
    /// main view's grass counters stay as they are.
    pub fn draw_grass_view(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        frame: &GrassFrame,
        k: usize,
    ) {
        if self.failed {
            nirender_wgpu::pass_report::note_skipped(crate::renderer::part::GRASS, FAILED);
            return;
        }
        if !self.settings.grass {
            nirender_wgpu::pass_report::note_skipped(crate::renderer::part::GRASS, "the grass is off");
            return;
        }
        let drawn = self.draw_grass_timed(scene, pass, frame, GrassTarget::View(k));
        nirender_wgpu::pass_report::note_result(crate::renderer::part::GRASS, drawn);
    }

    /// Makes the grass set `k` of the views of their own when it is not made; returns the bytes
    /// of the set made, 0 when it was there or the statics have no GPU objects yet.
    pub fn ensure_grass_set(&mut self, device: &wgpu::Device, k: usize) -> u64 {
        let Some(gpu) = self.gpu.as_mut() else { return 0 };
        if gpu.grass_sets.len() <= k {
            gpu.grass_sets.resize_with(k + 1, || None);
        }
        let mut made = 0;
        if gpu.grass_sets[k].is_none() {
            made += GRASS_SET_BYTES;
            gpu.grass_sets[k] = Some(make_grass_set(device, gpu));
        }
        made
    }

    /// Draws the grass for `target`; returns the places drawn, or why it drew none: no catalog or
    /// GPU objects yet, no view group or set, or no grass in the world space.
    fn draw_grass_timed(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        frame: &GrassFrame,
        target: GrassTarget,
    ) -> Result<usize, nirender_wgpu::pass_report::Skip> {
        let main = matches!(target, GrassTarget::Main);
        // The shadow map is made once in a session: the group takes it at its first frame. The
        // history goes from one texture to the other in each frame: a group for each is kept. A
        // frame without a shadow keeps the group it had (its uniforms say that it has none).
        let history = frame.shadow.as_ref().and_then(|shadow| shadow.history.as_ref());
        let mut main_group = 0;
        if let (Some(gpu), true) = (self.gpu.as_mut(), main) {
            main_group = gpu.grass_groups.len() - 1;
            if let Some(shadow) = frame.shadow.as_ref() {
                let history = history.map_or(&gpu.grass_no_history, |history| &*history.history).clone();
                let found = gpu
                    .grass_groups
                    .iter()
                    .position(|kept| kept.map == *shadow.map && kept.history == history);
                main_group = match found {
                    Some(index) => index,
                    None => {
                        let group = make_grass_group(
                            scene.device,
                            &gpu.grass_layout,
                            (&gpu.grass_uniforms, &gpu.grass_receiver),
                            &gpu.grass_sampler,
                            (&shadow.map, &gpu.grass_shadow_sampler),
                            (&history, &gpu.grass_history_sampler),
                        );
                        if gpu.grass_groups.len() >= GRASS_GROUPS_KEPT {
                            gpu.grass_groups.remove(0);
                        }
                        gpu.grass_groups.push(GrassGroup {
                            group,
                            map: wgpu::TextureView::clone(&shadow.map),
                            history,
                        });
                        gpu.grass_groups.len() - 1
                    }
                };
            }
        }
        let on_gpu = self.choose_on_gpu(scene, frame, target);
        let mut counts = GrassParts::default();
        self.grass_draws.clear();
        if on_gpu.is_none()
            && let Some(catalog) = self.catalog.clone()
        {
            self.choose_on_cpu(frame, &catalog, main, &mut counts);
        }
        let (Some(catalog), Some(gpu)) = (self.catalog.clone(), self.gpu.as_ref()) else {
            return Err("no catalog or GPU objects of the statics yet");
        };
        let view_index = match target {
            GrassTarget::Main => crate::renderer::view::GAME,
            GrassTarget::Far => crate::renderer::view::MAIN,
            GrassTarget::View(k) => crate::renderer::view::tier_game(k),
        };
        let Some(view) = self.view_groups.get(view_index).and_then(Option::as_ref) else {
            return Err(crate::renderer::part::NOT_MADE);
        };
        let (records_buffer, uniforms_buffer, receiver, group) = match target {
            GrassTarget::Main => (
                &gpu.grass_records,
                &gpu.grass_uniforms,
                &gpu.grass_receiver,
                &gpu.grass_groups[main_group].group,
            ),
            GrassTarget::View(_) | GrassTarget::Far => match match target {
                GrassTarget::View(k) => gpu.grass_sets.get(k).and_then(Option::as_ref),
                _ => gpu.far_grass.as_ref(),
            } {
                Some(set) => (&set.records, &set.uniforms, &set.receiver, &set.group),
                None => return Err("the grass set of the view is not made"),
            },
        };
        if !catalog.worlds.contains_key(&self.world) {
            return Err("the world space has no grass");
        }
        let view_range = frame.eye[3];
        if main {
            self.grass_frames += 1;
        }
        let (records_buffer, empty) = match &on_gpu {
            Some((call, slots)) => (
                gpu.grass_gpu.as_ref().map_or(records_buffer, |chosen| chosen.records(*call)),
                slots.is_empty(),
            ),
            None => {
                scene
                    .queue
                    .write_buffer(records_buffer, 0, bytemuck::cast_slice(&self.grass_records));
                (records_buffer, self.grass_draws.is_empty())
            }
        };
        if empty {
            self.note_grass(main, &counts);
            return Ok(0);
        }
        let setup_started = Instant::now();
        let uniforms = GrassUniforms {
            // Without more distance the grass keeps the fog of the near cells to its end, also
            // the pieces that reach a little past the range.
            range: [
                frame.end,
                if frame.end > view_range { view_range } else { f32::MAX },
                0.0,
                0.0,
            ],
            fog_color: frame.fog_color,
            sun_color: frame.sun_color,
            ambient: frame.ambient,
            wind: frame.wind,
            foot: frame.foot,
            shade: frame.shadow_values.shade(),
            shadow: frame.shadow.as_ref().map_or([0.0; 4], |shadow| {
                let c = frame.sun_color;
                [
                    1.0,
                    crate::renderer::shadow::sun_light([c[0], c[1], c[2]], shadow.sun_vis, shadow.day),
                    shadow.above_sea as u32 as f32,
                    shadow.edge as u32 as f32,
                ]
            }),
            // The history is the main view's: a view of its own has none in its group.
            history: history
                .filter(|_| main)
                .map_or([0.0; 16], |history| history.values.from_relative),
            temporal: history.filter(|_| main).map_or([0.0; 4], |history| history.values.temporal),
        };
        scene.queue.write_buffer(uniforms_buffer, 0, bytemuck::bytes_of(&uniforms));
        if let Some(shadow) = &frame.shadow {
            receiver.write(scene.queue, &shadow.receiver);
        }

        // A pass with another count of samples than the main view's (a rendered texture) has the
        // pipeline for one sample, filled.
        let pipeline = if scene.samples != gpu.samples {
            &gpu.grass_picture_pipeline
        } else if scene.wireframe {
            gpu.grass_pipeline_lines.as_ref().unwrap_or(&gpu.grass_pipeline)
        } else {
            &gpu.grass_pipeline
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, group, &[]);
        pass.set_vertex_buffer(1, records_buffer.slice(..));
        counts.setup_seconds = setup_started.elapsed().as_secs_f64();
        let draw_started = Instant::now();
        if let (Some((call, slots)), Some(chosen)) = (&on_gpu, gpu.grass_gpu.as_ref()) {
            let mut bound = None;
            for &slot in slots {
                let subset = chosen.subsets[slot as usize];
                let texture = catalog.subsets[subset as usize].texture;
                let Some(Resident {
                    geometry: Geometry::Own { vertices, indexes },
                    ..
                }) = self.resident.get(&subset)
                else {
                    continue;
                };
                if bound.replace(texture) != Some(texture) {
                    pass.set_bind_group(2, &gpu.textures[texture as usize], &[]);
                }
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indexes.slice(..), wgpu::IndexFormat::Uint16);
                chosen.draw(pass, *call, slot);
            }
            return Ok(slots.len());
        }
        // One draw for each run of places with the same subset.
        let mut start = 0;
        while start < self.grass_order.keys.len() {
            let (texture, subset, _) = self.grass_order.keys[start];
            let mut end = start + 1;
            while end < self.grass_order.keys.len() && self.grass_order.keys[end].1 == subset {
                end += 1;
            }
            if let Some(Resident {
                geometry: Geometry::Own { vertices, indexes },
                faces,
                ..
            }) = self.resident.get(&subset)
            {
                pass.set_bind_group(2, &gpu.textures[texture as usize], &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indexes.slice(..), wgpu::IndexFormat::Uint16);
                pass.draw_indexed(0..faces[0] * 3, 0, start as u32..end as u32);
                counts.triangles += faces[0] as u64 * (end - start) as u64;
            }
            counts.runs += 1;
            start = end;
        }
        counts.draw_seconds = draw_started.elapsed().as_secs_f64();
        self.note_grass(main, &counts);
        if main {
            self.grass_drawn += self.grass_draws.len() as u64;
        }
        Ok(self.grass_draws.len())
    }

    /// Chooses the grass of the main view or of its far grass on the GPU, in a command buffer
    /// before the frame: the call and the slots to draw. [`None`] for a view of its own and
    /// without the GPU choice: the CPU then chooses.
    fn choose_on_gpu(&mut self, scene: &SceneView, frame: &GrassFrame, target: GrassTarget) -> Option<(usize, Vec<u32>)> {
        let (call, name) = match target {
            GrassTarget::Main => (grass_gpu::MAIN, "grass: the GPU cull"),
            GrassTarget::Far => (grass_gpu::FAR, "far grass: the GPU cull"),
            GrassTarget::View(_) => return None,
        };
        let catalog = self.catalog.clone()?;
        let chosen = self.gpu.as_mut()?.grass_gpu.as_mut()?;
        let world = catalog.worlds.get(&self.world)?;
        let sight = grass_gpu::Sight {
            eye: [frame.eye[0], frame.eye[1], frame.eye[2]],
            near: frame.eye[3],
            end: frame.end,
            planes: frame.planes,
            past: frame.past,
        };
        let (device, queue) = (scene.device, scene.queue);
        chosen.bring_pages(
            device,
            queue,
            scene.frame,
            (&self.world, world),
            &catalog.grass,
            &self.shown,
            &sight,
        );
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("grass, cull"),
        });
        let at = scene
            .commands
            .stamps()
            .begin(&mut encoder, name, nirender_wgpu::stamps::StampKind::Before);
        let resident = &self.resident;
        let slots = chosen.choose(device, queue, &mut encoder, call, world, &sight, |subset| {
            let r = resident.get(&subset)?;
            Some((r.faces[0] * 3, r.bent))
        });
        scene.commands.stamps().end(&mut encoder, at);
        scene.commands.defer(encoder.finish());
        Some((call, slots))
    }

    /// Chooses the grass of a call on the CPU and makes their records.
    fn choose_on_cpu(&mut self, frame: &GrassFrame, catalog: &super::Catalog, main: bool, counts: &mut GrassParts) {
        self.grass_records.clear();
        let Some(world) = catalog.worlds.get(&self.world) else {
            return;
        };
        let choose_started = Instant::now();
        let sight = GrassSight {
            eye: [frame.eye[0], frame.eye[1], frame.eye[2]],
            range: frame.end,
            planes: frame.planes,
            limit: GRASS_RECORDS,
            thin: (frame.end > frame.eye[3]).then(|| Thin::new(frame.eye[3], frame.end)),
            past: frame.past,
        };
        let keep = self.grass_kept.begin(&self.world);
        let (shown, resident) = (&self.shown, &self.resident);
        let cut = world.choose_grass(
            &catalog.grass,
            &sight,
            |group| hidden(shown, group),
            |subset| {
                let r = resident.get(&subset)?;
                Some(GrassSubset {
                    texture: catalog.subsets[subset as usize].texture,
                    bent: r.bent as u32 as f32,
                })
            },
            &mut self.grass_draws,
            counts,
            keep,
        );
        self.grass_kept.end();
        if main {
            self.grass_cut += cut as u64;
        }
        counts.choose_seconds = choose_started.elapsed().as_secs_f64();
        counts.draws = self.grass_draws.len() as u64;
        if self.grass_draws.is_empty() {
            return;
        }
        let sort_started = Instant::now();
        self.grass_order
            .sort(self.grass_draws.iter().map(|draw| (draw.texture, draw.subset)));
        counts.sort_seconds = sort_started.elapsed().as_secs_f64();
        let records_started = Instant::now();
        let draws = &self.grass_draws;
        self.grass_records.clear();
        self.grass_records
            .extend(self.grass_order.keys.iter().flat_map(|&(_, _, index)| {
                let draw = &draws[index as usize];
                draw.record.into_iter().chain([draw.bent, draw.size[0], draw.size[1], 0.0])
            }));
        if self.grass_hash {
            println!(
                "{}",
                GrassHash::of(&self.grass_records).line(self.grass_frames, main, self.grass_records.len(), cut)
            );
        }
        counts.records_seconds = records_started.elapsed().as_secs_f64();
    }

    /// Adds the counts of a grass call of the main view to the report; the calls of the views
    /// of their own stay out of it.
    fn note_grass(&mut self, main: bool, counts: &GrassParts) {
        if !main {
            return;
        }
        let parts = &mut self.grass_parts;
        parts.calls += 1;
        parts.visited += counts.visited;
        parts.skipped += counts.skipped;
        parts.records_made += counts.records_made;
        parts.hidden += counts.hidden;
        parts.too_far += counts.too_far;
        parts.out_of_view += counts.out_of_view;
        parts.without_resident += counts.without_resident;
        parts.subset_misses += counts.subset_misses;
        parts.draws += counts.draws;
        parts.runs += counts.runs;
        parts.triangles += counts.triangles;
        parts.choose_seconds += counts.choose_seconds;
        parts.sort_seconds += counts.sort_seconds;
        parts.records_seconds += counts.records_seconds;
        parts.setup_seconds += counts.setup_seconds;
        parts.draw_seconds += counts.draw_seconds;
        // The set line of the grass has the same counts under the names of the other sets.
        let stats = &mut self.grass_stats;
        stats.visited += counts.visited;
        stats.distance += counts.hidden + counts.too_far;
        stats.frustum += counts.out_of_view;
        stats.waiting += counts.without_resident;
        stats.runs += counts.runs;
        stats.triangles += counts.triangles;
    }

    /// The bytes that the grass set `k` would take now, 0 when it exists.
    pub fn grass_set_bytes_needed(&self, k: usize) -> u64 {
        match self.gpu.as_ref() {
            Some(gpu) if gpu.grass_sets.get(k).is_none_or(Option::is_none) => GRASS_SET_BYTES,
            _ => 0,
        }
    }

    /// Frees the grass set `k` of the views of their own.
    pub fn release_grass_set(&mut self, k: usize) {
        #[cfg(test)]
        {
            self.releases.grass_set += 1;
        }
        if let Some(grass) = self.gpu.as_mut().and_then(|gpu| gpu.grass_sets.get_mut(k)) {
            *grass = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{GrassParts, World, world_matrix};
    use super::{
        GRASS_KEEP_CALLS, GRASS_RECORDS, GrassDraw, GrassHash, GrassKept, GrassMiss, GrassOrder, GrassPlace, GrassSight,
        GrassSubset, GrassTile, Thin, grass_record,
    };
    use crate::renderer::CELL;

    /// A record of 16 floats that starts at `first` and rises by one.
    fn rising_record(first: f32) -> Vec<f32> {
        (0..16).map(|index| first + index as f32).collect()
    }

    /// The hash of known records. The numbers come from a second implementation of the hash (FNV-1a
    /// on the bits of the floats, written in Python), not from this one.
    #[test]
    fn the_record_hash_has_known_values() {
        assert_eq!(
            GrassHash::of(&[]),
            GrassHash {
                ordered: 0xcbf29ce484222325,
                unordered: 0
            }
        );
        assert_eq!(
            GrassHash::of(&[0.0; 16]),
            GrassHash {
                ordered: 0x1bfc788be40011c0,
                unordered: 0x88201fb960ff6465
            }
        );
        assert_eq!(
            GrassHash::of(&rising_record(0.0)),
            GrassHash {
                ordered: 0xebffe88ca04011c0,
                unordered: 0x9b3cfa2d13bf6465
            }
        );
        let two: Vec<f32> = [rising_record(0.0), rising_record(0.5)].concat();
        assert_eq!(
            GrassHash::of(&two),
            GrassHash {
                ordered: 0xd97f375d8634e75f,
                unordered: 0xd9548e063fdec8ca
            }
        );
    }

    /// Two records in the other order change the ordered hash and keep the unordered one: the
    /// hash shows a fault of the order that a picture does not show. A changed value, or a zero of
    /// the other sign, changes both.
    #[test]
    fn the_ordered_hash_sees_the_order_and_the_unordered_hash_does_not() {
        let forward: Vec<f32> = [rising_record(0.0), rising_record(0.5)].concat();
        let backward: Vec<f32> = [rising_record(0.5), rising_record(0.0)].concat();
        let (a, b) = (GrassHash::of(&forward), GrassHash::of(&backward));
        assert_ne!(a.ordered, b.ordered);
        assert_eq!(a.unordered, b.unordered);
        assert_eq!(
            b,
            GrassHash {
                ordered: 0x5e661f88f7f4e75f,
                unordered: 0xd9548e063fdec8ca
            }
        );

        let mut changed = forward.clone();
        changed[31] += 0.25;
        let c = GrassHash::of(&changed);
        assert_ne!(c.ordered, a.ordered);
        assert_ne!(c.unordered, a.unordered);

        let (zero, negative_zero) = (GrassHash::of(&[0.0; 16]), GrassHash::of(&[-0.0; 16]));
        assert_ne!(zero.ordered, negative_zero.ordered);
    }

    /// The report line keeps the form of the first measurement (the proof of the order of 2026-11-08),
    /// so that old and new lines compare.
    #[test]
    fn the_hash_line_has_the_form_of_the_first_measurement() {
        let hash = GrassHash::of(&rising_record(0.0));
        assert_eq!(
            hash.line(7, true, 16 * 3, true),
            "grass hash frame 7 main: 3 records, cut true, ordered ebffe88ca04011c0, unordered 9b3cfa2d13bf6465"
        );
        assert!(
            hash.line(1, false, 0, false)
                .starts_with("grass hash frame 1 view: 0 records, cut false, ordered ")
        );
    }

    /// A small generator of numbers for the tests: the same sequence on each run.
    fn lcg(state: &mut u64) -> f32 {
        *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*state >> 40) as f32) / (1u64 << 24) as f32
    }

    /// The grass places of the cells, as lists of indexes into the catalog.
    type CellLists = std::collections::HashMap<(i32, i32), Vec<u32>>;

    /// Random grass places in the cells around the cell (0, 0), with the places of each cell in
    /// the order of the catalog.
    fn random_catalog(state: &mut u64, places: usize) -> (CellLists, Vec<GrassPlace>) {
        let mut lists = CellLists::new();
        let mut grass = Vec::new();
        for _ in 0..places {
            let position = [
                lcg(state) * 3.0 * CELL - CELL,
                lcg(state) * 3.0 * CELL - CELL,
                lcg(state) * 2000.0 - 500.0,
            ];
            let cell = ((position[0] / CELL).floor() as i32, (position[1] / CELL).floor() as i32);
            lists.entry(cell).or_default().push(grass.len() as u32);
            grass.push(GrassPlace {
                first_subset: (lcg(state) * 7.0) as u32,
                subset_count: 1 + (lcg(state) * 2.0) as u32,
                position,
                rotation: [lcg(state), lcg(state), lcg(state) * 6.0],
                scale: 0.5 + lcg(state),
                radius: lcg(state) * 300.0,
                group: (lcg(state) * 5.0) as u16,
                size: GrassPlace::WHOLE,
            });
        }
        (lists, grass)
    }

    /// The world with the cells of `lists`, made as the catalog makes it: the places of each cell
    /// in tile order, with the tiles.
    fn world_of(lists: &CellLists, grass: &[GrassPlace]) -> World {
        let mut world = World::default();
        for (cell, list) in lists {
            world.grass_cells.entry(*cell).or_default().places = list.clone();
        }
        world.make_grass_tiles(grass);
        world
    }

    /// A world of random grass places, made as the catalog makes it.
    fn random_world(state: &mut u64, places: usize) -> (World, Vec<GrassPlace>) {
        let (lists, grass) = random_catalog(state, places);
        (world_of(&lists, &grass), grass)
    }

    /// The lists of the places of the cells of a world, in the order of the cells.
    fn lists_of(world: &World) -> CellLists {
        world
            .grass_cells
            .iter()
            .map(|(cell, grass_cell)| (*cell, grass_cell.places.clone()))
            .collect()
    }

    /// A view from a random eye with random planes.
    fn random_sight(state: &mut u64) -> GrassSight {
        let planes = core::array::from_fn(|_| {
            let n = [lcg(state) - 0.5, lcg(state) - 0.5, lcg(state) - 0.5];
            let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-3);
            [n[0] / length, n[1] / length, n[2] / length, lcg(state) * 6000.0 - 1500.0]
        });
        GrassSight {
            eye: [
                lcg(state) * 3.0 * CELL - CELL,
                lcg(state) * 3.0 * CELL - CELL,
                lcg(state) * 3000.0,
            ],
            range: 500.0 + lcg(state) * 7000.0,
            planes,
            limit: GRASS_RECORDS,
            thin: None,
            past: None,
        }
    }

    /// The subsets on the GPU in the tests: the ones whose number is not a multiple of 4.
    fn on_gpu(subset: u32) -> Option<GrassSubset> {
        (subset % 4 != 0).then(|| GrassSubset {
            texture: subset % 3,
            bent: (subset % 2) as f32,
        })
    }

    /// The group 3 is hidden in the tests.
    fn hidden_group(group: u16) -> bool {
        group == 3
    }

    /// The choice of the grass of 58fe62e: each place of the cells within reach, in the order of
    /// the lists, tested one by one, with its matrix made when it is taken.
    fn reference_choice(lists: &CellLists, grass: &[GrassPlace], sight: &GrassSight) -> (Vec<GrassDraw>, bool) {
        let mut draws: Vec<GrassDraw> = Vec::new();
        let eye = sight.eye;
        let (cell_x, cell_y) = ((eye[0] / CELL).floor() as i32, (eye[1] / CELL).floor() as i32);
        let cells = (sight.range / CELL).ceil() as i32;
        for y in cell_y - cells..=cell_y + cells {
            for x in cell_x - cells..=cell_x + cells {
                let Some(list) = lists.get(&(x, y)) else { continue };
                for index in list {
                    let place = &grass[*index as usize];
                    if hidden_group(place.group) {
                        continue;
                    }
                    let d = [
                        place.position[0] - eye[0],
                        place.position[1] - eye[1],
                        place.position[2] - eye[2],
                    ];
                    let reach = sight.range + place.radius;
                    if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > reach * reach {
                        continue;
                    }
                    let p = place.position;
                    if !sight
                        .planes
                        .iter()
                        .all(|plane| plane[0] * p[0] + plane[1] * p[1] + plane[2] * p[2] + plane[3] >= -place.radius)
                    {
                        continue;
                    }
                    for id in place.first_subset..place.first_subset + place.subset_count {
                        let Some(on_gpu) = on_gpu(id) else { continue };
                        if draws.len() == sight.limit {
                            return (draws, true);
                        }
                        let record = grass_record(&world_matrix(place.position, place.rotation, place.scale));
                        draws.push(GrassDraw {
                            texture: on_gpu.texture,
                            subset: id,
                            record,
                            bent: on_gpu.bent,
                            size: [0.0; 2],
                        });
                    }
                }
            }
        }
        (draws, false)
    }

    /// World::choose_grass takes the places that the reference takes, with the same records, over
    /// a random world and many views, with the cap of the call and with a small one. The reference
    /// walks the lists of the cells in tile order, so the cap is compared against tile order; the
    /// test of the tile order below compares with the order of the catalog, below the cap.
    #[test]
    fn the_grass_choice_equals_the_reference() {
        let mut state = 11;
        let (world, grass) = random_world(&mut state, 4000);
        let tile_lists = lists_of(&world);
        let mut kept = GrassKept::default();
        let (mut taken, mut cuts) = (0, 0);
        for round in 0..120 {
            let sight = GrassSight {
                limit: if round % 3 == 0 { 40 } else { GRASS_RECORDS },
                ..random_sight(&mut state)
            };
            let (expected, expected_cut) = reference_choice(&tile_lists, &grass, &sight);
            let mut draws = Vec::new();
            let mut counts = GrassParts::default();
            let cut = world.choose_grass(&grass, &sight, hidden_group, on_gpu, &mut draws, &mut counts, kept.begin(b""));
            kept.end();
            assert_eq!(draws, expected, "round {round}");
            assert_eq!(cut, expected_cut, "round {round}");
            taken += draws.len();
            cuts += cut as usize;
        }
        assert!(
            taken > 1000 && cuts > 5 && kept.size().0 > 0,
            "{taken} draws, {cuts} cuts, {} cells kept",
            kept.size().0
        );
    }

    /// A tuft that a layer made smaller keeps its place, and all three axes of its model are shorter.
    #[test]
    fn a_smaller_tuft_has_the_record_of_the_whole_one_times_its_size() {
        let mut state = 23;
        let (world, mut grass) = random_world(&mut state, 2000);
        let sight = GrassSight {
            range: 5000.0,
            ..open_sight(&mut state, [4000.0, 4000.0, 500.0])
        };
        let choose = |grass: &[GrassPlace]| {
            let (mut draws, mut counts) = (Vec::new(), GrassParts::default());
            let mut kept = GrassKept::default();
            world.choose_grass(grass, &sight, |_| false, on_gpu, &mut draws, &mut counts, kept.begin(b""));
            draws
        };
        let whole = choose(&grass);
        grass.iter_mut().for_each(|place| {
            place.size = 102;
            // The view takes the same places.
            place.radius *= 2.5;
        });
        let smaller = choose(&grass);
        assert!(whole.len() > 50, "{}", whole.len());
        assert_eq!(smaller.len(), whole.len());
        for (before, after) in whole.iter().zip(&smaller) {
            assert_eq!(after.size, [0.4; 2]);
            for (at, (a, b)) in before.record.iter().zip(&after.record).enumerate() {
                let expected = if at % 4 == 3 { *a } else { a * after.size[0] };
                assert!((expected - b).abs() <= 1e-4 * a.abs().max(1.0));
            }
        }
        grass.iter_mut().for_each(|place| place.size = 0);
        assert!(choose(&grass).is_empty());
    }

    /// The draws of a call as a sorted list of their bits: the order of the records is left out.
    fn sorted_bits(draws: &[GrassDraw]) -> Vec<Vec<u32>> {
        let mut bits: Vec<Vec<u32>> = draws
            .iter()
            .map(|draw| {
                let mut one = vec![draw.texture, draw.subset, draw.bent.to_bits()];
                one.extend(draw.record.iter().map(|value| value.to_bits()));
                one
            })
            .collect();
        bits.sort();
        bits
    }

    /// Restores the test of c5ba423 that 5efb335 dropped. A world made as the catalog makes it, with
    /// the cells in tile order and the tiles skipped, gives the draws of the walk over the cells in
    /// the order of the catalog, as a sorted list. No call is cut by the cap: at the cap the new
    /// order keeps other places, by design. Some calls come in another order, so that the test
    /// can fail.
    #[test]
    fn the_tile_order_keeps_the_draws_of_a_call_below_the_cap() {
        let mut state = 11;
        let (catalog_lists, grass) = random_catalog(&mut state, 4000);
        let world = world_of(&catalog_lists, &grass);
        let (mut taken, mut reordered) = (0, 0);
        for round in 0..120 {
            let sight = random_sight(&mut state);
            let (expected, expected_cut) = reference_choice(&catalog_lists, &grass, &sight);
            let mut draws = Vec::new();
            let cut = world.choose_grass(
                &grass,
                &sight,
                hidden_group,
                on_gpu,
                &mut draws,
                &mut GrassParts::default(),
                GrassKept::default().begin(b""),
            );
            assert!(!expected_cut && !cut, "round {round} is cut by the cap");
            assert_eq!(sorted_bits(&draws), sorted_bits(&expected), "round {round}");
            taken += draws.len();
            reordered += (draws != expected) as usize;
        }
        assert!(
            taken > 1000 && reordered > 20,
            "{taken} draws, {reordered} calls in another order"
        );
    }

    /// The cells of a world made as the catalog makes it hold the same places as the lists of the
    /// catalog, once each, and the tiles cover each list once: every place of a tile is in the tile
    /// (its box and its radius) and in one tile of the grid.
    #[test]
    fn make_tiles_keeps_every_place_of_the_catalog() {
        let mut state = 31;
        let (catalog_lists, grass) = random_catalog(&mut state, 4000);
        let world = world_of(&catalog_lists, &grass);
        assert_eq!(world.grass_cells.len(), catalog_lists.len());
        let mut biggest = 0;
        for (key, list) in &catalog_lists {
            let cell = &world.grass_cells[key];
            let (mut kept, mut expected) = (cell.places.clone(), list.clone());
            kept.sort_unstable();
            expected.sort_unstable();
            assert_eq!(kept, expected, "cell {key:?}");
            let mut next = 0;
            for tile in &cell.tiles {
                assert_eq!((tile.first as usize, tile.count > 0), (next, true), "cell {key:?}");
                let first = grass[cell.places[next] as usize].tile();
                for index in &cell.places[tile.range()] {
                    let place = &grass[*index as usize];
                    assert_eq!(place.tile(), first);
                    assert!(place.radius <= tile.radius);
                    assert!(
                        (0..3).all(|axis| tile.min[axis] <= place.position[axis] && place.position[axis] <= tile.max[axis])
                    );
                }
                next += tile.count as usize;
            }
            assert_eq!(next, cell.places.len(), "cell {key:?}");
            biggest = biggest.max(list.len());
        }
        assert!(biggest > 100, "the biggest cell has {biggest} places");
    }

    /// The tile skip changes nothing: the draws are those of the walk of every place of the cell,
    /// in the same order. Some rounds use a small cap, so that the cut falls in the middle of a walk.
    #[test]
    fn the_tile_skip_keeps_the_draws_and_their_order() {
        let mut state = 23;
        let (world, grass) = random_world(&mut state, 4000);
        let tile_lists = lists_of(&world);
        let mut kept = GrassKept::default();
        let (mut skipped, mut cuts, mut taken) = (0, 0, 0);
        for round in 0..200 {
            let sight = GrassSight {
                limit: if round % 2 == 0 { 25 } else { GRASS_RECORDS },
                ..random_sight(&mut state)
            };
            let (expected, expected_cut) = reference_choice(&tile_lists, &grass, &sight);
            let mut draws = Vec::new();
            let mut counts = GrassParts::default();
            let cut = world.choose_grass(&grass, &sight, hidden_group, on_gpu, &mut draws, &mut counts, kept.begin(b""));
            kept.end();
            assert_eq!(draws, expected, "round {round}");
            assert_eq!(cut, expected_cut, "round {round}");
            skipped += counts.skipped;
            cuts += cut as usize;
            taken += draws.len();
        }
        assert!(
            skipped > 5000 && cuts > 5 && taken > 1000,
            "{skipped} skipped, {cuts} cuts, {taken} draws"
        );
    }

    /// A tile is skipped only when no place of it is taken, in cells of random places, eyes, ranges
    /// and planes. The test counts that some tiles are skipped and some are not, so that it can fail.
    #[test]
    fn a_skipped_tile_has_no_place_that_is_taken() {
        let mut state = 7;
        let (mut skipped, mut kept) = (0, 0);
        for _ in 0..300 {
            let (world, grass) = random_world(&mut state, 200);
            let sight = random_sight(&mut state);
            for cell in world.grass_cells.values() {
                assert_eq!(
                    cell.tiles.iter().map(|tile| tile.count as usize).sum::<usize>(),
                    cell.places.len()
                );
                for tile in &cell.tiles {
                    let taken = cell.places[tile.range()].iter().any(|index| {
                        grass[*index as usize]
                            .miss(sight.eye, sight.range, &sight.planes, 1.0)
                            .is_none()
                    });
                    if tile.misses(sight.eye, sight.range, &sight.planes, 1.0) {
                        assert!(!taken);
                        skipped += 1;
                    } else {
                        kept += 1;
                    }
                }
            }
        }
        assert!(skipped > 100 && kept > 100, "{skipped} skipped, {kept} kept");
    }

    /// A plane that cuts the box of a tile diagonally keeps the tile when the corner of the box on
    /// the side of the normal is inside, even if the corner nearest to the plane is outside.
    #[test]
    fn a_plane_that_cuts_a_tile_diagonally_keeps_it() {
        let at = |x: f32, y: f32, radius: f32| GrassPlace {
            first_subset: 0,
            subset_count: 1,
            position: [x, y, 0.0],
            rotation: [0.0; 3],
            scale: 1.0,
            radius,
            group: 0,
            size: GrassPlace::WHOLE,
        };
        let grass = [at(10.0, 10.0, 0.0), at(1000.0, 1000.0, 0.0)];
        let tile = GrassTile::of(0, &[&grass[0], &grass[1]]);
        let side = std::f32::consts::FRAC_1_SQRT_2;
        let eye = [500.0, 500.0, 0.0];
        // The far corner (1000, 1000) is 414 units inside; the near corner (10, 10) is 986 outside.
        let cutting = [[side, side, 0.0, -1000.0]; 6];
        assert_eq!(grass[0].miss(eye, 5000.0, &cutting, 1.0), Some(GrassMiss::OutOfView));
        assert_eq!(grass[1].miss(eye, 5000.0, &cutting, 1.0), None);
        assert!(!tile.misses(eye, 5000.0, &cutting, 1.0));
        // The plane moved out by 600 units: every place of the tile is outside it.
        let outside = [[side, side, 0.0, -1600.0]; 6];
        assert_eq!(grass[1].miss(eye, 5000.0, &outside, 1.0), Some(GrassMiss::OutOfView));
        assert!(tile.misses(eye, 5000.0, &outside, 1.0));
        // The same plane with a radius of 200 on a place: it is taken, so the tile stays.
        let round = [at(10.0, 10.0, 0.0), at(1000.0, 1000.0, 200.0)];
        let tile = GrassTile::of(0, &[&round[0], &round[1]]);
        assert_eq!(round[1].miss(eye, 5000.0, &outside, 1.0), None);
        assert!(!tile.misses(eye, 5000.0, &outside, 1.0));
    }

    /// The tiles of a cell follow the tile grid, row by row, and keep the order of the catalog
    /// inside a tile.
    #[test]
    fn a_cell_orders_its_places_by_tile() {
        let at = |x: f32, y: f32, z: f32, radius: f32| GrassPlace {
            first_subset: 0,
            subset_count: 1,
            position: [x, y, z],
            rotation: [0.0; 3],
            scale: 1.0,
            radius,
            group: 0,
            size: GrassPlace::WHOLE,
        };
        let grass = vec![
            at(100.0, 1100.0, 0.0, 2.0),
            at(1100.0, 100.0, 0.0, 5.0),
            at(100.0, 100.0, 0.0, 9.0),
            at(1200.0, 200.0, 4.0, 1.0),
        ];
        let mut world = World::default();
        world.grass_cells.entry((0, 0)).or_default().places = vec![0, 1, 2, 3];
        world.make_grass_tiles(&grass);
        let cell = &world.grass_cells[&(0, 0)];
        assert_eq!(cell.places, vec![2, 1, 3, 0]);
        let spans: Vec<(u32, u32)> = cell.tiles.iter().map(|tile| (tile.first, tile.count)).collect();
        assert_eq!(spans, vec![(0, 1), (1, 2), (3, 1)]);
        assert_eq!(cell.tiles[1].radius, 5.0);
        assert_eq!(cell.tiles[1].max, [1200.0, 200.0, 4.0]);
    }

    /// One call of the kept-records tests: the draws, and the matrices that the call made.
    fn kept_call(world: &World, grass: &[GrassPlace], sight: &GrassSight, kept: &mut GrassKept) -> (usize, u64) {
        let (mut draws, mut counts) = (Vec::new(), GrassParts::default());
        world.choose_grass(grass, sight, hidden_group, on_gpu, &mut draws, &mut counts, kept.begin(b""));
        kept.end();
        (draws.len(), counts.records_made)
    }

    /// A sight in which every place passes the planes.
    fn open_sight(state: &mut u64, eye: [f32; 3]) -> GrassSight {
        GrassSight {
            eye,
            range: 1500.0,
            planes: [[0.0, 0.0, 0.0, 1.0]; 6],
            ..random_sight(state)
        }
    }

    /// A cell keeps its records over the next GRASS_KEEP_CALLS calls that do not walk it, loses
    /// them at the call after, and a second call over the same view makes no matrix.
    #[test]
    fn a_cell_keeps_its_records_for_a_while() {
        let mut state = 3;
        let (world, grass) = random_world(&mut state, 8000);
        let near = open_sight(&mut state, [4000.0, 4000.0, 500.0]);
        let far = GrassSight {
            eye: [4000.0 + 40.0 * CELL, 4000.0, 500.0],
            ..open_sight(&mut state, [0.0; 3])
        };
        let mut kept = GrassKept::default();
        let (drawn, made) = kept_call(&world, &grass, &near, &mut kept);
        assert!(drawn > 5 && made > 0, "{drawn} draws, {made} matrices");
        assert_eq!(kept_call(&world, &grass, &near, &mut kept), (drawn, 0));
        let size = kept.size();
        assert!(size.0 > 0 && size.1 > 0);
        for _ in 0..GRASS_KEEP_CALLS {
            assert_eq!(kept_call(&world, &grass, &far, &mut kept).0, 0);
            assert_eq!(kept.size(), size);
        }
        kept_call(&world, &grass, &far, &mut kept);
        assert_eq!(kept.size(), (0, 0));
        assert_eq!(kept_call(&world, &grass, &near, &mut kept), (drawn, made));
    }

    /// A call in a world space with no grass in reach (an interior) keeps nothing, and allocates
    /// no entry for its world space. A call with grass makes the entry with its first cell.
    #[test]
    fn a_call_with_no_grass_allocates_no_world_space() {
        let mut state = 5;
        let (interior, no_grass) = random_world(&mut state, 0);
        let sight = open_sight(&mut state, [4000.0, 4000.0, 500.0]);
        let mut kept = GrassKept::default();
        for _ in 0..3 {
            let (mut draws, mut counts) = (Vec::new(), GrassParts::default());
            interior.choose_grass(
                &no_grass,
                &sight,
                hidden_group,
                on_gpu,
                &mut draws,
                &mut counts,
                kept.begin(b"Balmora, Eve's House"),
            );
            kept.end();
            assert!(draws.is_empty());
        }
        assert_eq!(kept.worlds.capacity(), 0, "the map never held a world space");

        let (world, grass) = random_world(&mut state, 8000);
        let (drawn, _) = kept_call(&world, &grass, &sight, &mut kept);
        assert!(drawn > 0);
        assert_eq!(kept.worlds.len(), 1);
    }

    /// An eye that moves to and fro across the edge of a cell makes no matrix after its first two
    /// calls: each cell is walked at least once in two calls.
    #[test]
    fn a_walk_along_a_cell_edge_makes_no_matrix_again() {
        let mut state = 9;
        let (world, grass) = random_world(&mut state, 8000);
        let sights = [
            open_sight(&mut state, [CELL - 100.0, 4000.0, 500.0]),
            open_sight(&mut state, [CELL + 100.0, 4000.0, 500.0]),
        ];
        let mut kept = GrassKept::default();
        let mut made_late = 0;
        for call in 0..40 {
            let (drawn, made) = kept_call(&world, &grass, &sights[call % 2], &mut kept);
            assert!(drawn > 5, "call {call}: {drawn} draws");
            made_late += if call >= 2 { made } else { 0 };
        }
        assert_eq!(made_late, 0);
    }

    /// The draws of a grass call sort by texture, then by subset, then by the order of their
    /// choice, so that the order has no equal keys and the same call gives the same records.
    #[test]
    fn the_grass_draws_sort_by_texture_subset_and_choice() {
        let mut order = GrassOrder::default();
        order.sort([(2, 7), (1, 9), (2, 7), (1, 4), (1, 9), (2, 3)].into_iter());
        assert_eq!(
            order.keys,
            vec![(1, 4, 3), (1, 9, 1), (1, 9, 4), (2, 3, 5), (2, 7, 0), (2, 7, 2)]
        );
        // The keys are made again for the next call, not added to.
        order.sort([(5, 5)].into_iter());
        assert_eq!(order.keys, vec![(5, 5, 0)]);
    }

    /// The uniforms of the grass and of its shadow have the layout of the shader.
    /// A place keeps its grass or not by its distance alone, and once it is gone it does not come
    /// back farther away. The share falls with the square of the distance and is 0 at the end.
    #[test]
    fn far_grass_thins_out_and_does_not_come_back() {
        let thin = Thin {
            start: 7168.0,
            end: 21504.0,
        };
        let shown = |distance: f32| (0..10000).filter(|index| thin.size(*index, distance).is_some()).count();
        assert_eq!(shown(7168.0), 10000);
        assert!(shown(14336.0).abs_diff(2500) < 20, "{}", shown(14336.0));
        assert_eq!(shown(21504.0), 0);
        for index in 0..500 {
            let mut gone = false;
            for step in 0..400 {
                let size = thin.size(index, 7168.0 + step as f32 * 36.0);
                assert!(!(gone && size.is_some()), "the place {index} comes back");
                gone |= size.is_none();
                assert!(size.is_none_or(|size| size[0] <= thin.growth() && size[1] <= size[0]));
            }
        }
    }

    /// A choice with more distance has each draw of the choice without it, as it was, and more.
    #[test]
    fn more_distance_keeps_the_near_grass_as_it_is() {
        let mut state = 5;
        let (world, grass) = random_world(&mut state, 4000);
        let mut kept = GrassKept::default();
        let mut more = 0;
        for _ in 0..60 {
            let near = GrassSight {
                range: 3000.0,
                ..random_sight(&mut state)
            };
            let far = GrassSight {
                range: 9000.0,
                thin: Some(Thin {
                    start: 3000.0,
                    end: 9000.0,
                }),
                ..near
            };
            let mut choose = |sight: &GrassSight| {
                let mut draws = Vec::new();
                let mut counts = GrassParts::default();
                world.choose_grass(&grass, sight, hidden_group, on_gpu, &mut draws, &mut counts, kept.begin(b""));
                kept.end();
                draws
            };
            let (near_draws, far_draws) = (choose(&near), choose(&far));
            let inside = |draw: &&GrassDraw| {
                let to: f32 = (0..3).map(|axis| (draw.record[axis * 4 + 3] - near.eye[axis]).powi(2)).sum();
                to.sqrt() < 2999.0
            };
            let a: Vec<_> = near_draws.iter().filter(inside).collect();
            let b: Vec<_> = far_draws.iter().filter(inside).collect();
            assert_eq!(a, b);
            more += far_draws.len() - b.len();
        }
        assert!(more > 100, "{more}");
    }

    /// The GPU chooses the grass that the CPU chooses, with and without more distance: the same
    /// places and records near the eye, and the same far ones within the precision of the GPU.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_gpu_chooses_the_grass_of_the_cpu() {
        use crate::renderer::statics::grass_gpu::{FAR, GrassGpu, MAIN, Sight};
        use nirender_wgpu::wgpu;
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        let descriptor = wgpu::DeviceDescriptor {
            required_features: nirender_wgpu::required_features(),
            required_limits: nirender_wgpu::fixed_limits(),
            ..Default::default()
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))
            .map(nirender_wgpu::queue::Queue::pair)
            .expect("a device");
        let mut state = 11;
        let (world, mut grass) = random_world(&mut state, 6000);
        // What a layer leaves of some of them.
        for (place, size) in grass
            .iter_mut()
            .zip([GrassPlace::WHOLE, 102, GrassPlace::WHOLE, 0, 201].into_iter().cycle())
        {
            place.size = size;
        }
        let mut gpu = GrassGpu::new(&device, &grass, |subset| subset % 3);
        let shown = [1, 1, 1, 0, 1, 1, 1, 1];
        assert!(grass.iter().all(|place| (place.group as usize) < shown.len()));
        let mut kept = GrassKept::default();
        let (mut all, mut differ, mut smaller) = (0, 0, 0);
        for frame in 0..400 {
            let random = random_sight(&mut state);
            let end = if frame % 2 == 0 { random.range } else { random.range * 2.5 };
            let far = frame % 4 == 3;
            let sight = GrassSight {
                range: end,
                thin: (end > random.range).then(|| Thin::new(random.range, end)),
                past: far.then_some([1.0, 0.0, 0.0, -random.eye[0] - 500.0]),
                ..random
            };
            let mut draws = Vec::new();
            let mut counts = GrassParts::default();
            world.choose_grass(&grass, &sight, hidden_group, on_gpu, &mut draws, &mut counts, kept.begin(b""));
            kept.end();
            let seen = Sight {
                eye: sight.eye,
                near: random.range,
                end,
                planes: sight.planes,
                past: sight.past,
            };
            let call = if far { FAR } else { MAIN };
            // One cell comes in a frame: enough frames for all of them.
            for step in 0..50 {
                gpu.bring_pages(&device, &queue, frame * 50 + step, (b"", &world), &grass, &shown, &seen);
            }
            let mut encoder = device.create_command_encoder(&Default::default());
            let slots = gpu.choose(&device, &queue, &mut encoder, call, &world, &seen, |subset| {
                on_gpu(subset).map(|on_gpu| (30, on_gpu.bent > 0.0))
            });
            queue.submit([encoder.finish()]);
            let mut chosen: std::collections::HashMap<_, Vec<[f32; 16]>> = Default::default();
            if !slots.is_empty() {
                for (subset, record) in gpu.chosen(&device, &queue, call) {
                    let place = [record[3].to_bits(), record[7].to_bits(), record[11].to_bits()];
                    chosen.entry((subset, place)).or_default().push(record);
                }
            }
            all += draws.len();
            smaller += draws.iter().filter(|draw| draw.size == [102.0 / 255.0; 2]).count();
            for draw in &draws {
                let r = draw.record;
                let key = (draw.subset, [r[3].to_bits(), r[7].to_bits(), r[11].to_bits()]);
                let Some(record) = chosen.get_mut(&key).and_then(Vec::pop) else {
                    differ += 1;
                    continue;
                };
                let tolerance = if draw.size == [0.0; 2] { 0.0 } else { 0.01 };
                let expected = r.iter().chain([&draw.bent, &draw.size[0], &draw.size[1]]);
                for (a, b) in expected.zip(&record) {
                    assert!((a - b).abs() <= tolerance * a.abs().max(1.0), "{draw:?} {record:?}");
                }
            }
            differ += chosen.values().map(Vec::len).sum::<usize>();
        }
        assert!(all > 5000 && smaller > 500, "{all} {smaller}");
        // A place at the very edge of a test may fall on the other side.
        assert!(differ <= 3, "{differ} of {all}");
        assert!(gpu.take_stats(&device, &queue)[MAIN][0] > 0);
    }

    #[test]
    fn the_uniforms_have_the_layout_of_the_shader() {
        use nirender_wgpu::wgpu::naga;
        let hooks = crate::renderer::core_mods::CoreMods::built_in();
        let source = super::grass_source(&hooks.draw_hooks(), hooks.hooks(crate::renderer::core_mods::ModFile::Grass));
        let module = naga::front::wgsl::parse_str(&source).unwrap();
        let layout = |name: &str| {
            module
                .types
                .iter()
                .find_map(|(_, kind)| match &kind.inner {
                    naga::TypeInner::Struct { members, span } if kind.name.as_deref() == Some(name) => Some((
                        members
                            .iter()
                            .map(|member| (member.name.clone().unwrap(), member.offset as usize))
                            .collect::<Vec<_>>(),
                        *span as usize,
                    )),
                    _ => None,
                })
                .expect("the struct")
        };
        macro_rules! places {
            ($($field:ident),*) => {
                vec![$((stringify!($field).to_string(), std::mem::offset_of!(super::GrassUniforms, $field))),*]
            };
        }
        let (members, span) = layout("Grass");
        assert_eq!(
            members,
            places!(
                range, fog_color, sun_color, ambient, wind, foot, shade, shadow, history, temporal
            )
        );
        assert_eq!(span, size_of::<super::GrassUniforms>());
        assert_eq!(layout("ShadowReceiver").1, size_of::<crate::renderer::shadow::Receiver>());
    }
}
