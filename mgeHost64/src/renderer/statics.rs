//! The distant statics of the wgpu renderer mode.
//!
//! The data is that of the generator: 128 files `statics/static_meshes_NNN` (the format is
//! in `distantland_formats::distant_statics`) and `statics/usage.data` with the places of the
//! statics in the world. This module reads the tables of the files, and reads the vertices
//! and the indexes of a subset when it needs them.
//!
//! There are two kinds of static, as in the Direct3D 9 path (`distantstatics.cpp`):
//!
//! - An ordinary static is one mesh for many places. All of them are on the GPU from the
//!   start; they are a small part of the data.
//! - A merged static has the statics of one exterior cell in one mesh, with one place. It is
//!   most of the data. A reader thread gets the bytes of a merged subset when the camera
//!   comes within the requested ring: the draw distance and a margin of whole cells, two at
//!   the start (the tunable `statics.margin`, `want_near`). Then
//!   `distant_land.statics_residency` decides: "auto" keeps it until the merged subsets pass
//!   a high mark and then takes off the ones wanted least recently (`trim_resident`); "near"
//!   drops it when the camera is farther than the ring and one more cell
//!   (`frame_work`, every 30 frames); "all" asks for all of a world space when they fit under
//!   the high mark. A subset of another world space (an interior cell with statics has its
//!   own coordinates) counts as the farthest (`distance_here`). The merged
//!   subsets on the GPU stay under a cap, as in the IPC host mode of old: what the memory budget of
//!   the GPU (read by `nirender_wgpu::gpu::memory_budget`, which
//!   `MGE_XE_GPU_BUDGET_MB` replaces for a test) leaves after the memory in use and a margin, lowered
//!   when other programs take memory; without a budget, `distant_land.statics_fallback_cap_mb`.
//!   When the cap is full, a merged subset farther from the camera goes for a nearer one.
//!
//! A merged subset has three levels of detail. Its triangles are in components, each with
//! the radius of the model that it came from. The reader puts the triangles of the largest
//! models first, so that a draw with fewer triangles has only the large models.
//!
//! The shader is `StaticExteriorVS` and `StaticPS` of `XE Mod Statics.fx`: the texture
//! coordinate of a vertex goes into a rectangle of an atlas page that the palette of the
//! subset names, the light of the sun is for each vertex, and a static goes away near the
//! camera where the game draws the real one.
//!
//! The grass is in the same files: a static of the type grass, with places in `usage.data`
//! as the others. It is never merged and has no palette. The grass of a frame is one draw
//! for each subset, with one record for each place (`rendergrass.cpp`): at most 16384
//! records, out to the view range of the game. The shader is that of `XE Mod Grass.fx`: the
//! wind, the grass that the player pushes away, the light of the sun from the two sides, and
//! the shadow map of the frame ([`GrassShadow`]), which ends on a blade as on the ground under
//! it (tunable `grass.shadow`). The grass is in `grass.rs`.
//!
//! An interior cell with statics in `usage.data` is a world space of its own, with its
//! places and its grass; the renderer selects it by the name of the cell. In a plain
//! interior cell the statics have the linear fog of the game (`StaticInteriorVS`), given
//! by the flags of the frame.
//!
//! A subset with a water flag is not a static: it is the surface of a water volume beyond the
//! cells that the game has loaded (flag 0x04, 0x08 for one that reflects the sky only), or a
//! dry space (0x10). They have places of their own, and `far_water` (`far_water.rs`) gives
//! those in view to the water (`water/volume.rs`).
//!
//! A place can be in a vis group of `usage.data`: a journal entry, a global variable or a
//! unique object of the game shows or hides all the places of the group. MGE XE finds the
//! state of the groups when the player goes into another cell and sends it in a record
//! (`set_groups`); a place of a hidden group is not drawn, not in the shadow map, and not
//! given to the water. The generator never merges a place of a group.
//!
//! The places of a frame are chosen on the GPU when the device can draw from it (`cull.rs`):
//! a compute pass tests each place as the loop of the CPU does, and one indirect call for each
//! texture draws them from pools of geometry. Without the features of the device, the CPU
//! chooses them and draws each place from the same pools.
//!
//! No test against the land hides a place.

use nirender_wgpu::objects::{Create, CreateView};
use std::collections::{HashMap, HashSet};
use std::fs::File;

use nirender_wgpu::pass_report::Skip;

/// The skips of the statics that more than one call answers.
const FAILED: Skip = "the distant statics failed";
const NO_CATALOG: Skip = "no catalog of the distant statics";
const NO_WORLD: Skip = "no world space of the cell among the distant statics";
const OFF: Skip = "the distant statics are off";
const NO_GPU: Skip = "no GPU state of the statics";

/// The changes of the distant statics in the count of the GPU objects
/// ([`Statics::take_change`]). The baseline gate reads the name of [`ARRIVAL`]
/// (`tools/validate_retained.py` of nirender-plugin).
pub(super) const ARRIVAL: &str = "an arrival of distant statics";
pub(super) const POOLS_RESERVED: &str = "the pools of distant statics reserved";
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use distantland::mge_xe::distant_statics::{STATIC_VERTEX_STRIDE, StaticTables, load_static_tables};
use distantland::mge_xe::usage_data::{ObjectTable, load_usage_data};
use distantland_foundation::output::{STATIC_MESH_SHARD_COUNT, STATIC_MESH_SHARD_ID_WIDTH, static_mesh_shard_file_name};
use mge_config::{ConfigDocument, StaticsResidency};
use nirender_wgpu::SceneView;
use nirender_wgpu::matrix::multiply;
use nirender_wgpu::wgpu;

use super::core_files::{SHADOWMAP, STATICS};
use super::water::Look;
use super::{CELL, dds_texture, sphere_in};

mod cull;
mod far_water;
mod grass;
mod grass_gpu;
mod ground;
mod layer;
mod map_tile;

pub(super) use grass::grass_source;
use grass::{
    GRASS_RECORD, GRASS_RECORDS, GRASS_SET_BYTES, GRASS_UNITS, GrassCell, GrassDraw, GrassGroup, GrassKept, GrassOrder,
    GrassPipelines, GrassPlace, GrassSet, GrassUniforms, make_grass_group,
};
pub use grass::{GrassFrame, GrassShadow};

/// The change of a frame beside the making of the GPU objects ([`Statics::take_change`]).
const MAKING: &str = "the GPU objects of the distant statics";

/// The bytes of a vertex and of a triangle in a file.
const VERTEX: usize = STATIC_VERTEX_STRIDE;
const TRIANGLE: usize = 6;
/// `staticHandoff`, `staticHandoffBand` and `staticHandoffCull` of `XE Mod Statics.fx`.
const HANDOFF: f32 = 1800.0;
const HANDOFF_BAND: f32 = 512.0;
const HANDOFF_CULL: f32 = 1024.0;
/// The bands of the near distance of the arrivals in the view, one cell each; the last band
/// holds that distance and farther.
const VIEW_BANDS: usize = 10;

/// Merged subsets that arrived since the last report, by the distance of their place.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ArrivalCounts {
    /// All of them.
    all: u64,
    /// Those with their place inside the draw distance: they came late.
    inside: u64,
    /// Those of them past the handoff: the view shows them late.
    shown_late: u64,
    /// The nearest near distance of one inside the draw distance.
    nearest: f32,
    /// Those with their place in the main view, by the near distance of the place in cells.
    view: [u64; VIEW_BANDS],
}

impl Default for ArrivalCounts {
    fn default() -> Self {
        ArrivalCounts {
            all: 0,
            inside: 0,
            shown_late: 0,
            nearest: f32::MAX,
            view: [0; VIEW_BANDS],
        }
    }
}

impl ArrivalCounts {
    /// Counts one arrival. `near`: the near distance of its place from the camera.
    fn add(&mut self, near: f32, in_view: bool, past_handoff: bool, draw_distance: f32) {
        self.all += 1;
        if in_view {
            self.view[((near.max(0.0) / CELL) as usize).min(VIEW_BANDS - 1)] += 1;
        }
        if near >= draw_distance {
            return;
        }
        self.inside += 1;
        self.nearest = self.nearest.min(near.max(0.0));
        if past_handoff {
            self.shown_late += 1;
        }
    }

    /// The nearest near distance for the report: 0 when none came inside the draw distance.
    fn nearest_seen(&self) -> f32 {
        if self.inside > 0 { self.nearest } else { 0.0 }
    }
}
/// The work of one frame for subsets that arrive from the reader thread.
const ARRIVALS_IN_FRAME: usize = 24;
const ARRIVAL_BYTES_IN_FRAME: usize = 16 << 20;
/// The threads that read the subsets from their files. One read 266 MB in 0.4 s, which was most of
/// the wait of a load in Balmora.
const READERS: usize = 4;
/// The time that a frame of a wait ([`Statics::prefetch`]) works on the arrivals. The engine draws
/// its loading bar each 50 ms at most (`ui_updateLoadingBar`, 0x5DEF50), and the game waits
/// meanwhile, so a limit for each frame, as in play, would leave most of the wait without work.
const WAIT_WORK: Duration = Duration::from_millis(45);
/// The bytes of the arrivals that one submit of a wait takes: they hold down the memory of the
/// uploads.
const WAIT_BYTES_IN_SUBMIT: usize = 64 << 20;
/// The cap of the merged subsets from the memory budget, as `DistantLand` of the IPC host
/// mode of old made it: the margin is an eighth of the budget, from 256 MB to 1 GB; a new sample
/// each half second; the cap goes down at the fourth lower sample in a row.
const HEADROOM_LEAST: u64 = 256 << 20;
const HEADROOM_MOST: u64 = 1 << 30;
const BUDGET_SAMPLE: Duration = Duration::from_millis(500);
const LOWER_SAMPLES: u32 = 4;
/// The cap goes up again at the twentieth higher sample in a row (10 seconds), so a short dip
/// of another program's memory does not raise it.
const HIGHER_SAMPLES: u32 = 20;
/// The least dead band of the cap ([`cap_move`]).
const CAP_BAND_LEAST: u64 = 64 << 20;
/// With `distant_land.statics_residency` "auto" or "all": a merged subset that the camera
/// wanted in the last minute stays, and the trim goes down to 85 % of the high mark, so the
/// next trim is not at the next arrival.
const KEEP_SECONDS: f32 = 60.0;
const LOW_MARK_TWENTIETHS: u64 = 17;
/// The margin of the requested ring at the start, in cells beyond the draw distance: the start
/// value of the tunable `statics.margin` (a test checks that the two agree).
const RING_MARGIN_CELLS: f32 = 2.0;
/// The largest margin that the tunable gives, in cells.
const RING_MARGIN_MOST: f32 = 4.0;

/// An IEEE half float (the positions of a statics vertex) as f32.
fn half(bytes: &[u8], at: usize) -> f32 {
    half::f16::from_bits(u16::from_le_bytes([bytes[at], bytes[at + 1]])).to_f32()
}

/// A grass subset has bent normals when at least this share of the corners of its triangles
/// have a normal that points against the face of the triangle (by its winding). A normal of
/// the geometry never does; an author's bent normal (up, or away from the clump) does on one
/// triangle of each pair: the grass of Fantasia Grass Mod has each blade twice, with the two
/// windings and the same normal. The scan of its 402 models (2026-10-20): about 0.5 in the 342
/// bent ones, at most 0.25 in the ordinary ones, 0.27 to 0.39 in four partly bent ones.
const BENT_SHARE: f32 = 0.3;

/// The share of the corners whose normal points against the face of their triangle, for the
/// vertices ([`VERTEX`] bytes each: the position as half floats, then the normal as bytes) and
/// the triangles (three u16 each) of a subset; [`None`] without a triangle of some area.
fn normal_alignment(vertices: &[u8], indexes: &[u8]) -> Option<f32> {
    let count = vertices.len() / VERTEX;
    let position = |v: usize| {
        [
            half(vertices, v * VERTEX),
            half(vertices, v * VERTEX + 2),
            half(vertices, v * VERTEX + 4),
        ]
    };
    let normal = |v: usize| -> [f32; 3] { core::array::from_fn(|i| vertices[v * VERTEX + 8 + i] as f32 / 127.5 - 1.0) };
    let (mut corners, mut against) = (0u32, 0u32);
    for triangle in indexes.chunks_exact(TRIANGLE) {
        let corner: [usize; 3] =
            core::array::from_fn(|i| u16::from_le_bytes([triangle[2 * i], triangle[2 * i + 1]]) as usize);
        if corner.iter().any(|&v| v >= count) {
            continue;
        }
        let [a, b, c] = corner.map(position);
        let (e1, e2) = (
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
            [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
        );
        let face = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let area = (face[0] * face[0] + face[1] * face[1] + face[2] * face[2]).sqrt();
        if area < 1e-6 {
            continue;
        }
        for v in corner {
            let n = normal(v);
            let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if length > 1e-3 {
                corners += 1;
                against += ((n[0] * face[0] + n[1] * face[1] + n[2] * face[2]) / (length * area) < 0.0) as u32;
            }
        }
    }
    (corners > 0).then(|| against as f32 / corners as f32)
}

/// One part of a merged subset: triangles of one source model.
#[derive(Clone, Copy)]
struct Component {
    first_triangle: u32,
    triangle_count: u32,
    /// 0 near, 1 far, 2 very far: the trees of the Direct3D 9 path.
    tier: u8,
    /// The number of its reference among the members of the merged mesh.
    member: u32,
}

struct Subset {
    shard: u16,
    vertex_offset: u64,
    index_offset: u64,
    vertex_count: u32,
    triangle_count: u32,
    has_alpha: bool,
    animate_uv: bool,
    /// 0: a static. 1: water that reflects the scene, 2: water that reflects the sky only,
    /// 3: a dry space.
    water: u8,
    /// The look of water: its look line, or the standard look of its kind. Boxed because a
    /// `Look` is 144 bytes and only a water subset (`water` 1 or 2) has one: inline it made
    /// every ordinary static and grass subset of `Catalog::subsets` 232 bytes in place of 88.
    look: Option<Box<Look>>,
    /// The sphere of the subset in the space of its model: the centre and the radius.
    sphere: [f32; 4],
    /// Its pool, which has one texture ([`Catalog::pool_textures`]).
    texture: u32,
    /// The place of its first palette entry in the palette buffer.
    palette: u32,
    components: Vec<Component>,
    /// A subset of a grass static: drawn by the grass, from buffers of its own.
    grass: bool,
}

/// A subset stays small: a world holds one for each subset of each static it loads, and they
/// are walked by the draws. The look of the water is behind a box for this ([`Subset::look`]);
/// holding it inline again would make this 232.
const _: () = assert!(size_of::<Subset>() == 88);

impl Subset {
    /// True for a subset that the draws of the statics use: in the pools of the textures.
    fn pooled(&self) -> bool {
        self.water == 0 && !self.grass
    }
    /// The bytes of its vertices and triangles in the file.
    fn bytes(&self) -> u64 {
        self.vertex_count as u64 * VERTEX as u64 + self.triangle_count as u64 * TRIANGLE as u64
    }
}

#[derive(Clone, Copy)]
struct Static {
    kind: u32,
    radius: f32,
    center: [f32; 3],
    first_subset: u32,
    subset_count: u32,
}

/// A subset of a static at one place in the world.
#[derive(Debug)]
struct Instance {
    subset: u32,
    /// The world matrix, row after row, as Direct3D has it.
    world: [f32; 16],
    center: [f32; 3],
    radius: f32,
    /// 0 near, 1 far, 2 very far.
    tier: u8,
    /// The vis group of the place: 0 for none.
    group: u16,
}

/// The places of one world space: the exterior, or one interior cell.
#[derive(Default)]
struct World {
    /// The places of the water subsets, by cell: as `cells`.
    water_cells: HashMap<(i32, i32), Vec<u32>>,
    /// The instances by the cell of their centre.
    cells: HashMap<(i32, i32), Vec<u32>>,
    /// The grass places by the cell of their position.
    grass_cells: HashMap<(i32, i32), GrassCell>,
    /// The places of merged subsets in `cells`.
    merged: Vec<u32>,
}

/// The cells `(x, y)` round the cell of `eye`, `ceil(reach / CELL)` of them on each side, row
/// after row: those that a place within `reach` of the eye in x and y can be in.
fn cells_around(eye: [f32; 3], reach: f32) -> impl Iterator<Item = (i32, i32)> {
    let (cell_x, cell_y) = ((eye[0] / CELL).floor() as i32, (eye[1] / CELL).floor() as i32);
    let cells = (reach / CELL).ceil() as i32;
    (cell_y - cells..=cell_y + cells).flat_map(move |y| (cell_x - cells..=cell_x + cells).map(move |x| (x, y)))
}

/// All that the files say without their vertices and indexes.
struct Catalog {
    folder: PathBuf,
    /// Shared with the reader threads.
    subsets: Arc<Vec<Subset>>,
    /// The places of the files, then those that the layer of a save adds ([`layer`]).
    instances: Vec<Instance>,
    file_instances: usize,
    /// The world spaces by their name: the exterior has the empty name, an interior cell has
    /// its name as the game has it.
    worlds: HashMap<Vec<u8>, World>,
    textures: Vec<String>,
    /// The texture of each pool ([`PoolTextures`]), an index of `textures`.
    pool_textures: Vec<u32>,
    palettes: Vec<[f32; 4]>,
    /// The one place of each merged subset.
    merged_place: HashMap<u32, u32>,
    grass: Vec<GrassPlace>,
    /// The vis groups of `usage.data` and the group 0 (no group).
    groups: usize,
    ordinary_bytes: u64,
    merged_bytes: u64,
    /// What the layer of a save needs: the models, the objects of the plugins, the instances of
    /// each exterior place by its number, and the settings of the load.
    statics: Vec<Static>,
    objects: ObjectTable,
    place_instances: HashMap<u32, core::ops::Range<u32>>,
    /// What mods switch between, in the order of their list.
    switches: Vec<distantland::mge_xe::usage_data::Switch>,
    settings: Settings,
}

/// The settings of MGE XE for the statics, in the units of the game.
#[derive(Clone, Copy)]
struct Settings {
    statics: bool,
    grass: bool,
    band_ends: [f32; 3],
    far_min_size: f32,
    very_far_min_size: f32,
    draw_distance: f32,
}

/// Every subset that a world space uses: of its places (merged ones too), of its water
/// places and of its grass places. Empty for a world space that the catalog does not have.
fn world_subsets(catalog: &Catalog, name: &[u8]) -> HashSet<u32> {
    let Some(world) = catalog.worlds.get(name) else {
        return HashSet::new();
    };
    let places = world.cells.values().chain(world.water_cells.values()).flatten();
    let grass = world.grass_cells.values().flat_map(|cell| &cell.places).flat_map(|i| {
        let place = &catalog.grass[*i as usize];
        place.first_subset..place.first_subset + place.subset_count
    });
    places.map(|i| catalog.instances[*i as usize].subset).chain(grass).collect()
}

/// The tier of a model with this radius and this type of the generator: 1, 2 and 3 are fixed
/// tiers, 6 is a building (its radius counts two times).
fn tier_of(kind: u32, radius: f32, settings: &Settings) -> Option<u8> {
    match kind {
        1 => Some(0),
        2 => Some(1),
        3 => Some(2),
        4 => None,
        _ => {
            let radius = if kind == 6 { radius * 2.0 } else { radius };
            Some(if radius <= settings.far_min_size {
                0
            } else if radius <= settings.very_far_min_size {
                1
            } else {
                2
            })
        }
    }
}

/// The world matrix of a place of `usage.data`: scale, then the three rotations with the
/// angles negated, then the position (as `read_distant_statics` of the IPC host mode of old).
fn world_matrix(position: [f32; 3], rotation: [f32; 3], scale: f32) -> [f32; 16] {
    let (sx, cx) = (-rotation[0]).sin_cos();
    let (sy, cy) = (-rotation[1]).sin_cos();
    let (sz, cz) = (-rotation[2]).sin_cos();
    let scaling = [
        scale, 0.0, 0.0, 0.0, 0.0, scale, 0.0, 0.0, 0.0, 0.0, scale, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let about_z = [cz, sz, 0.0, 0.0, -sz, cz, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let about_y = [cy, 0.0, -sy, 0.0, 0.0, 1.0, 0.0, 0.0, sy, 0.0, cy, 0.0, 0.0, 0.0, 0.0, 1.0];
    let about_x = [1.0, 0.0, 0.0, 0.0, 0.0, cx, sx, 0.0, 0.0, -sx, cx, 0.0, 0.0, 0.0, 0.0, 1.0];
    let mut world = multiply(&multiply(&multiply(&scaling, &about_z), &about_y), &about_x);
    world[12] = position[0];
    world[13] = position[1];
    world[14] = position[2];
    world
}

/// A point of a model at a place: `point * world`.
fn transform(world: &[f32; 16], point: [f32; 3]) -> [f32; 3] {
    core::array::from_fn(|i| point[0] * world[i] + point[1] * world[4 + i] + point[2] * world[8 + i] + world[12 + i])
}

/// Why the catalog of the statics did not load.
enum CatalogError {
    /// A file is not there or cannot be read: no distant statics.
    Missing(String),
    /// The data has what this build does not know: distant land is off, and it must be
    /// generated again.
    Rejected(String),
}

impl From<String> for CatalogError {
    fn from(problem: String) -> Self {
        CatalogError::Missing(problem)
    }
}

/// The tables of one statics file, through the formats crate: the generator's own reader, with
/// every check of the file's layout and ranges (risk 9: a bad index in a table panicked the
/// helper's own reader). A file that cannot be read leaves the statics off (`Missing`); a file
/// that the crate refuses is data that this build cannot use (`Rejected`), with its reason.
fn read_tables(path: &Path) -> Result<StaticTables, CatalogError> {
    load_static_tables(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::InvalidData => CatalogError::Rejected(format!(
            "{}: {error}: generate distant land again in MGEXEgui.exe",
            path.display()
        )),
        _ => CatalogError::Missing(format!("{}: {error}", path.display())),
    })
}

/// The problem with the statics files in `folder` (the distant land folder), if the formats
/// crate refuses one: for the loader of the land, which must not draw from data that the statics
/// reject. It reads the tables only, not the geometry. A file that cannot be read is the problem
/// of the loader of the statics, not of this check.
pub(super) fn tables_problem_in(folder: &Path) -> Option<String> {
    (0..STATIC_MESH_SHARD_COUNT).find_map(|shard| {
        match read_tables(&folder.join("statics").join(static_mesh_shard_file_name(shard))) {
            Err(CatalogError::Rejected(problem)) => Some(problem),
            _ => None,
        }
    })
}

/// The most bytes of the subsets of one pool. A pool grows into a new buffer, with the old one
/// there until the copy is done. The merged subsets of one texture reach gigabytes, and the GPU
/// then had no memory for both.
const POOL_BYTES: u64 = 256 << 20;

/// The pools of the subsets, each with its texture (an index of [`Catalog::textures`]). A
/// texture with more than [`POOL_BYTES`] of subsets has more than one.
#[derive(Default)]
struct PoolTextures {
    textures: Vec<u32>,
    /// The pool of each texture that takes subsets now, with the bytes in it.
    open: HashMap<u32, (u32, u64)>,
}

impl PoolTextures {
    /// The pool for the next subset of a texture.
    fn place(&mut self, texture: u32, bytes: u64) -> u32 {
        if let Some((pool, used)) = self.open.get_mut(&texture)
            && *used + bytes <= POOL_BYTES
        {
            *used += bytes;
            return *pool;
        }
        let pool = self.textures.len() as u32;
        self.textures.push(texture);
        self.open.insert(texture, (pool, bytes));
        pool
    }
}

/// Reads the tables of the 128 files and the places of `usage.data`.
fn read_catalog(folder: &Path, settings: &Settings) -> Result<Catalog, CatalogError> {
    let statics_folder = folder.join("statics");
    let mut statics: Vec<Static> = Vec::new();
    let mut subsets: Vec<Subset> = Vec::new();
    let mut textures: Vec<String> = Vec::new();
    let mut texture_ids: HashMap<String, u32> = HashMap::new();
    let mut pools = PoolTextures::default();
    // The first entry is for a subset without a palette: all of the texture.
    let mut palettes: Vec<[f32; 4]> = vec![[0.0, 1.0, 0.0, 1.0]];
    let (mut ordinary_bytes, mut merged_bytes) = (0u64, 0u64);

    for shard in 0..STATIC_MESH_SHARD_COUNT {
        let path = statics_folder.join(static_mesh_shard_file_name(shard));
        let tables = read_tables(&path)?;
        let subset_base = subsets.len() as u32;

        for subset in tables.statics.iter().flat_map(|model| &model.subsets) {
            let record = &subset.record;
            let name = subset.texture.to_string();
            let texture = *texture_ids.entry(name.clone()).or_insert_with(|| {
                textures.push(name);
                textures.len() as u32 - 1
            });
            let water = subset.water();
            // The look line of a water subset: empty for one without a line of its own.
            let line = (!subset.water_look.is_empty()).then_some(&*subset.water_look);
            let look = matches!(water, 1 | 2).then(|| Box::new(Look::of_distant(water, line)));
            let palette = if subset.palette.is_empty() {
                0
            } else {
                let at = palettes.len() as u32;
                palettes.extend(subset.palette.iter().map(|entry| entry.bound));
                at
            };
            let components: Vec<Component> = subset
                .components
                .iter()
                .map(|component| Component {
                    first_triangle: component.first_triangle,
                    triangle_count: component.triangle_count,
                    tier: tier_of(u32::from(component.classification), component.radius, settings).unwrap_or(0),
                    member: component.member(),
                })
                .collect();
            let bytes = record.vertex_count as u64 * VERTEX as u64 + record.triangle_count as u64 * TRIANGLE as u64;
            if components.is_empty() {
                ordinary_bytes += bytes;
            } else {
                merged_bytes += bytes;
            }
            let sphere = record.sphere;
            subsets.push(Subset {
                shard: shard as u16,
                vertex_offset: record.vertex_offset,
                index_offset: record.index_offset,
                vertex_count: record.vertex_count,
                triangle_count: record.triangle_count,
                has_alpha: record.flags & 1 != 0,
                animate_uv: record.flags & 2 != 0,
                water,
                look,
                sphere: [sphere.center.x, sphere.center.y, sphere.center.z, sphere.radius],
                texture: pools.place(texture, bytes),
                palette,
                components,
                grass: false,
            });
        }
        for model in &tables.statics {
            let sphere = model.record.sphere;
            statics.push(Static {
                kind: model.record.static_type,
                radius: sphere.radius,
                center: [sphere.center.x, sphere.center.y, sphere.center.z],
                first_subset: subset_base + model.record.first_subset_index,
                subset_count: model.record.subset_count,
            });
        }
    }

    for model in statics.iter().filter(|model| model.kind == 4) {
        for subset in subsets
            .iter_mut()
            .skip(model.first_subset as usize)
            .take(model.subset_count as usize)
        {
            subset.grass = true;
        }
    }

    // The places. `usage.data` has the static of a place as its number in all the files, in
    // their order.
    let usage = load_usage_data(&statics_folder.join("usage.data")).map_err(|error| format!("usage.data: {error}"))?;
    if usage.num_meshes as usize != statics.len() {
        return Err(format!(
            "usage.data is for {} statics and the files have {}",
            usage.num_meshes,
            statics.len()
        )
        .into());
    }
    let mut instances: Vec<Instance> = Vec::new();
    let mut worlds: HashMap<Vec<u8>, World> = HashMap::new();
    let mut merged_place: HashMap<u32, u32> = HashMap::new();
    let mut place_instances = HashMap::new();
    // The places of the exterior, then those of each interior cell that has statics.
    let exterior = (&[][..], &usage.exterior);
    let interiors = usage
        .interiors
        .iter()
        .map(|interior| (unpadded(&interior.name), &interior.references));
    let world_places = core::iter::once(exterior).chain(interiors);
    // The grass places are counted first: a list of millions that grows by doubling keeps room for
    // up to twice as many.
    let is_grass = |id: u32| settings.grass && statics.get(id as usize).is_some_and(|model| model.kind == 4);
    let grass_count = world_places
        .clone()
        .flat_map(|(_, places)| places)
        .filter(|place| is_grass(place.id))
        .count();
    let mut grass: Vec<GrassPlace> = Vec::with_capacity(grass_count);
    for (name, places) in world_places {
        let world_space = worlds.entry(name.to_vec()).or_default();
        for (number, place) in (0u32..).zip(places) {
            let Some(model) = statics.get(place.id as usize) else {
                continue;
            };
            if model.kind == 4 {
                // Grass: one record for the place. Its world matrix is made when it is drawn.
                if settings.grass {
                    let center = (model.center[0].powi(2) + model.center[1].powi(2) + model.center[2].powi(2)).sqrt();
                    world_space
                        .grass_cells
                        .entry(cell_of(&[place.location.x, place.location.y, 0.0]))
                        .or_default()
                        .places
                        .push(grass.len() as u32);
                    grass.push(GrassPlace {
                        first_subset: model.first_subset,
                        subset_count: model.subset_count,
                        position: [place.location.x, place.location.y, place.location.z],
                        rotation: [place.rotation.x, place.rotation.y, place.rotation.z],
                        scale: place.scale,
                        radius: (center + model.radius) * place.scale,
                        group: place.vis_index,
                        size: GrassPlace::WHOLE,
                    });
                }
                continue;
            }
            if !settings.statics {
                continue;
            }
            let Some(tier) = tier_of(model.kind, model.radius * place.scale, settings) else {
                continue;
            };
            let world = world_matrix(
                [place.location.x, place.location.y, place.location.z],
                [place.rotation.x, place.rotation.y, place.rotation.z],
                place.scale,
            );
            let first_instance = instances.len() as u32;
            for subset in model.first_subset..model.first_subset + model.subset_count {
                let Some(instance) = place_of(model, &subsets, subset, &world, place.scale, tier, place.vis_index) else {
                    continue;
                };
                let s = &subsets[subset as usize];
                let list = if s.water != 0 {
                    &mut world_space.water_cells
                } else {
                    &mut world_space.cells
                };
                list.entry(cell_of(&instance.center))
                    .or_default()
                    .push(instances.len() as u32);
                if !s.components.is_empty() {
                    merged_place.insert(subset, instances.len() as u32);
                    if s.water == 0 {
                        world_space.merged.push(instances.len() as u32);
                    }
                }
                instances.push(instance);
            }
            if name.is_empty() {
                place_instances.insert(number, first_instance..instances.len() as u32);
            }
        }
    }
    for world in worlds.values_mut() {
        world.make_grass_tiles(&grass);
    }
    let groups = usage.vis_groups.len() + 1;
    Ok(Catalog {
        folder: folder.to_path_buf(),
        subsets: Arc::new(subsets),
        file_instances: instances.len(),
        instances,
        worlds,
        textures,
        pool_textures: pools.textures,
        palettes,
        merged_place,
        grass,
        groups,
        ordinary_bytes,
        merged_bytes,
        statics,
        switches: usage.objects.switches(),
        objects: usage.objects,
        place_instances,
        settings: *settings,
    })
}

/// The cell of a position.
fn cell_of(position: &[f32; 3]) -> (i32, i32) {
    let [x, y] = cell_at([position[0], position[1]]);
    (x, y)
}

/// The place of the subset `subset` of `model` with the matrix `world`; [`None`] for a subset
/// without triangles. A building counts as one object: each of its subsets has the bounds of the
/// model.
fn place_of(
    model: &Static,
    subsets: &[Subset],
    subset: u32,
    world: &[f32; 16],
    scale: f32,
    tier: u8,
    group: u16,
) -> Option<Instance> {
    let s = subsets.get(subset as usize)?;
    if s.vertex_count == 0 || s.triangle_count == 0 {
        return None;
    }
    let (center, radius) = if model.kind == 6 {
        (model.center, model.radius)
    } else {
        ([s.sphere[0], s.sphere[1], s.sphere[2]], s.sphere[3])
    };
    Some(Instance {
        subset,
        world: *world,
        center: transform(world, center),
        radius: radius * scale,
        tier,
        group,
    })
}

/// The work of the grass calls of the main view since the last report, by what the loop does:
/// the places it meets and drops, the draws it makes, and the time of its parts.
#[derive(Default, Clone, Copy)]
struct GrassParts {
    calls: u64,
    /// The places walked, in the tiles that can have a place for the view.
    visited: u64,
    /// The places of the cells within reach that sit in a tile skipped as a whole.
    skipped: u64,
    /// The matrices made: the places taken that had no record kept.
    records_made: u64,
    /// Of the places walked: hidden by a vis group, beyond the view range, out of the view.
    hidden: u64,
    too_far: u64,
    out_of_view: u64,
    /// Of the places in the view: with no subset on the GPU, and the subsets missing.
    without_resident: u64,
    subset_misses: u64,
    /// The draws (a place with one subset) and the runs of one subset after the sort.
    draws: u64,
    runs: u64,
    triangles: u64,
    /// The seconds of the choice of the places (with the matrix of each), the
    /// sort, the records and their write, the uniforms and the pipeline, and the draw loop.
    choose_seconds: f64,
    sort_seconds: f64,
    records_seconds: f64,
    setup_seconds: f64,
    draw_seconds: f64,
}

/// The work of the draws of one set (the main view, the mirror, the four cascades of the shadow
/// map) since the last report (`statics report` of `nirender.tune`).
#[derive(Default, Clone, Copy)]
struct SetStats {
    calls: u64,
    seconds: f64,
    /// The places in the cells within reach.
    visited: u64,
    /// Out of the band of their tier, or before the handoff.
    distance: u64,
    /// Out of the view.
    frustum: u64,
    /// The subset is not on the GPU (yet, or not near enough for a merged one).
    waiting: u64,
    drawn: u64,
    triangles: u64,
    /// Runs of draws of one subset after the sort: the draws that one draw for a range of
    /// places would make.
    runs: u64,
    /// The places that the rule of the loaded cells skips, and their triangles ([`LoadedCells`]).
    loaded: u64,
    loaded_triangles: u64,
}

/// The work of a wait on the loading screen (a teleport or a game load), from its first
/// frame with no world to the end of the wait ([`Statics::take_wait`]).
#[derive(Default, Clone, Copy)]
struct WaitStats {
    /// The frames with no world, and the time of the arrivals in them: all and the longest.
    frames: u32,
    upload_seconds: f64,
    longest_upload: f64,
    /// The subsets asked for from the reader thread, and their bytes.
    asked: u32,
    asked_bytes: u64,
    /// The subsets that arrived, their bytes, and those of them that were on the GPU before
    /// in the session (a return to a place reads them again).
    arrived: u32,
    arrived_bytes: u64,
    again: u32,
}

/// The sets of a frame that exist from the start: the main view, the mirror and the four
/// cascades of the shadow map. The sets of the views of their own ([`tier_set`]) follow, a list
/// that grows with the places and the spares (D82 caps, design B).
pub const FIXED_SETS: usize = 6;

/// The sets of the cascades of the shadow map: the numbers of their views
/// ([`super::view::SHADOW`]).
pub const SHADOW_SETS: [usize; super::shadow::CASCADES] = super::view::SHADOW;

/// The set of the view of its own in the set `k` of the views of their own (a place, or a
/// spare: [`super::view::TierViews`]).
pub const fn tier_set(k: usize) -> usize {
    FIXED_SETS + k
}

/// The names of the fixed sets, for the report.
const SET_NAMES: [&str; FIXED_SETS] = ["view", "mirror", "shadow 1", "shadow 2", "shadow 3", "shadow 4"];

/// The view group of the set `set` of the statics, when it is made.
fn group_of(view_groups: &[Option<wgpu::BindGroup>], set: usize) -> Option<&wgpu::BindGroup> {
    view_groups.get(super::view::group_of_set(set)).and_then(Option::as_ref)
}

/// Marks the set `set` as chosen by `prepare` for the frame.
fn mark_prepared(prepared: &mut Vec<bool>, set: usize) {
    if prepared.len() <= set {
        prepared.resize(set + 1, false);
    }
    prepared[set] = true;
}

/// Counts a cull of the set `set` for the report.
fn count_culled(culled: &mut Vec<u64>, set: usize) {
    if culled.len() <= set {
        culled.resize(set + 1, 0);
    }
    culled[set] += 1;
}

/// The sets culled since the last report, for its `prepare` line: each fixed set, so that a set
/// with no cull shows 0, and a set of a view of its own only when it was culled.
fn culled_text(culled: &[u64], name: impl Fn(usize) -> String) -> String {
    (0..culled.len().max(FIXED_SETS))
        .filter_map(|set| {
            let count = culled.get(set).copied().unwrap_or(0);
            (set < FIXED_SETS || count > 0).then(|| format!("{}: {count}", name(set)))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// True when the place of a group is hidden: `shown` has a byte for each group, 0 for a hidden
/// one. A place without a group (0) is always shown, and so is each place before the first
/// record. A place that the layer of the save hides has a group of its own ([`layer`]).
fn hidden(shown: &[u8], group: u16) -> bool {
    group == layer::HIDDEN_GROUP || group != 0 && shown.get(group as usize) == Some(&0)
}

/// A name of `usage.data` or of the environment without the zeros that pad it.
pub fn unpadded(name: &[u8]) -> &[u8] {
    &name[..name.iter().rposition(|&byte| byte != 0).map_or(0, |last| last + 1)]
}

/// A subset that the reader threads read.
struct Ask {
    subset: u32,
    /// The members of a merged subset whose triangles are left out.
    without: layer::Members,
}

/// The bytes of a subset, from the reader thread.
struct Arrival {
    subset: u32,
    /// As in the [`Ask`].
    without: layer::Members,
    /// The reader could not open the shard of the subset or read its bytes: the rest is
    /// empty, and the subset is not asked for again.
    unreadable: bool,
    vertices: Vec<u8>,
    indexes: Vec<u8>,
    /// The triangles of the three levels of detail: all, far, very far.
    faces: [u32; 3],
    /// A grass subset with bent normals ([`BENT_SHARE`]): lit by its normal as the author
    /// made it, not turned to the side that the camera sees.
    bent: bool,
}

impl Arrival {
    fn unreadable(Ask { subset, without }: Ask) -> Arrival {
        Arrival {
            subset,
            without,
            unreadable: true,
            vertices: Vec::new(),
            indexes: Vec::new(),
            faces: [0; 3],
            bent: false,
        }
    }
}

/// Reads the vertices and the indexes of the subsets that the renderer asks for. The indexes
/// of a merged subset come out with the triangles of the very far tier first, then those of
/// the far tier, then the rest. A subset that cannot be read gets an answer too
/// ([`Arrival::unreadable`]): every request is answered. [`READERS`] threads run it on the same
/// requests, so the arrivals can come in another order than the requests.
fn reader(folder: PathBuf, subsets: Arc<Vec<Subset>>, requests: Arc<Mutex<Receiver<Ask>>>, arrivals: Sender<Arrival>) {
    // A shard that could not be opened is remembered as None: its subsets are answered
    // without another try.
    let mut files: HashMap<u16, Option<File>> = HashMap::new();
    loop {
        // The guard goes before the read. The other threads wait for it or for the next request.
        let next = requests.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(ask) = next else { return };
        let arrival = read_subset(&folder, &subsets, &mut files, &ask).unwrap_or_else(|| Arrival::unreadable(ask));
        if arrivals.send(arrival).is_err() {
            return;
        }
    }
}

/// The bytes of one subset from its shard; [`None`] when the shard cannot be opened, or the
/// read fails or ends short (a truncated shard would arrive zero-filled otherwise).
fn read_subset(folder: &Path, subsets: &[Subset], files: &mut HashMap<u16, Option<File>>, ask: &Ask) -> Option<Arrival> {
    let s = &subsets[ask.subset as usize];
    let file = files
        .entry(s.shard)
        .or_insert_with(|| {
            // The name as static_mesh_shard_file_name makes it, without its range check: a
            // panic here would stop the helper.
            let name = format!("static_meshes_{:0width$}", s.shard, width = STATIC_MESH_SHARD_ID_WIDTH);
            File::open(folder.join("statics").join(name)).ok()
        })
        .as_ref()?;
    let mut vertices = vec![0u8; s.vertex_count as usize * VERTEX];
    let mut source = vec![0u8; s.triangle_count as usize * TRIANGLE];
    read_whole(file, &mut vertices, s.vertex_offset)?;
    read_whole(file, &mut source, s.index_offset)?;
    let mut faces = [s.triangle_count; 3];
    let indexes = if s.components.is_empty() {
        source
    } else {
        let mut ordered = Vec::with_capacity(source.len());
        let mut counts = [0u32; 3];
        for tier in [2u8, 1, 0] {
            for component in s.components.iter().filter(|c| c.tier == tier) {
                if ask.without.binary_search(&component.member).is_ok() {
                    continue;
                }
                let from = component.first_triangle as usize * TRIANGLE;
                let to = from + component.triangle_count as usize * TRIANGLE;
                if let Some(bytes) = source.get(from..to) {
                    ordered.extend_from_slice(bytes);
                    counts[tier as usize] += component.triangle_count;
                }
            }
        }
        faces = [counts[0] + counts[1] + counts[2], counts[2] + counts[1], counts[2]];
        if ordered.is_empty() && !ask.without.is_empty() {
            // All of it is hidden: one triangle without an area stands for it, so that the subset
            // counts as read.
            ordered.resize(TRIANGLE, 0);
            faces = [1; 3];
        }
        ordered
    };
    let bent = s.grass && normal_alignment(&vertices, &indexes).is_some_and(|share| share >= BENT_SHARE);
    Some(Arrival {
        subset: ask.subset,
        without: ask.without.clone(),
        unreadable: false,
        vertices,
        indexes,
        faces,
        bent,
    })
}

/// Fills `buffer` from `file` at `offset`; [`None`] on an error or when the file ends first.
fn read_whole(file: &File, buffer: &mut [u8], offset: u64) -> Option<()> {
    let mut done = 0;
    while done < buffer.len() {
        let count = file.seek_read(&mut buffer[done..], offset + done as u64).ok()?;
        if count == 0 {
            return None;
        }
        done += count;
    }
    Some(())
}

/// The distance from the camera to the centre of a place, across the ground.
fn flat_distance(instance: &Instance, eye: [f32; 3]) -> f32 {
    ((instance.center[0] - eye[0]).powi(2) + (instance.center[1] - eye[1]).powi(2)).sqrt()
}

/// The cap of the merged subsets from a memory budget, as `mergedCapCandidate` of the IPC
/// host mode of old: what the budget leaves after the memory in use and a margin, and the merged
/// bytes on the GPU, which the memory in use counts already. Without them the merged subsets
/// would make their own cap smaller.
pub(super) fn cap_from_budget(budget: u64, used: u64, merged: u64) -> u64 {
    let headroom = (budget / 8).clamp(HEADROOM_LEAST, HEADROOM_MOST);
    merged.saturating_add(budget.saturating_sub(used).saturating_sub(headroom))
}

/// The log line of a memory decision of the merged subsets in a frame: what was done, to how
/// many, their bytes on the GPU before and after, and the limit that decided it. One line for
/// each decision of a frame, not one for each subset, so the log stays quiet in a walk.
fn memory_event(stamp: &str, what: &str, count: u32, before: u64, after: u64, limit: &str) -> String {
    format!(
        "distant statics: {stamp}: {count} merged subsets {what}, {:.0} MB to {:.0} MB on the GPU ({limit})",
        before as f64 / 1e6,
        after as f64 / 1e6
    )
}

/// When a memory decision happened, for its log line: the renderer's frame and the performance
/// counter of Windows, the clock of PresentMon's `--qpc_time`, so that a summary finds the
/// frames that the player saw after it.
fn event_stamp(frame: u64, qpc: i64) -> String {
    format!("frame {frame}, qpc {qpc}")
}

/// The performance counter of Windows now.
fn qpc() -> i64 {
    let mut count = 0;
    // SAFETY: the call writes one number into `count`, a valid i64.
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut count) };
    count
}

/// The limit of a [`memory_event`] in bytes, with its name: "none" for no limit.
fn bytes_limit(name: &str, bytes: u64) -> String {
    if bytes >= u64::MAX / 2 {
        format!("{name} none")
    } else {
        format!("{name} {:.0} MB", bytes as f64 / 1e6)
    }
}

/// Whether a new value of the cap from the memory budget is lower (-1) or higher (1) than the
/// cap, or the same (0): a move within a dead band of the larger of 64 MB and 1 % of the
/// budget is the same. The budget's samples move by a few megabytes from frame to frame; a
/// merged subset is a few megabytes, and the margin of the cap (an eighth of the budget, at
/// least 256 MB) holds the band.
fn cap_move(cap: u64, candidate: u64, budget: u64) -> i32 {
    let band = CAP_BAND_LEAST.max(budget / 100);
    if candidate > cap.saturating_add(band) {
        1
    } else if candidate.saturating_add(band) < cap {
        -1
    } else {
        0
    }
}

/// The merged subsets that the trim takes off: `candidates` are (the time the camera last
/// wanted it, the distance from the camera, the subset, its bytes). The least recently wanted
/// go first, the farthest first among equals, until the bytes on the GPU are at most `low`.
fn pick_trim(mut candidates: Vec<(f32, f32, u32, u64)>, mut bytes: u64, low: u64) -> Vec<u32> {
    candidates.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)));
    let mut gone = Vec::new();
    for (_, _, subset, size) in candidates {
        if bytes <= low {
            break;
        }
        gone.push(subset);
        bytes = bytes.saturating_sub(size);
    }
    gone
}

/// The choice of the cap of the merged subsets. `wanted` and `on_gpu` are (distance from the
/// camera, subset, bytes); `wanted` is the nearest first, and `used` is the bytes on the GPU
/// and asked for. Gives the subsets to ask for, the subsets to take off the GPU for them, and
/// whether a wanted subset must wait. A subset on the GPU goes only for a nearer one, and only
/// when that makes enough room.
fn plan_merged(
    wanted: &[(f32, u32, u64)],
    mut on_gpu: Vec<(f32, u32, u64)>,
    mut used: u64,
    cap: u64,
) -> (Vec<u32>, Vec<u32>, bool) {
    on_gpu.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let (mut admit, mut evict) = (Vec::new(), Vec::new());
    let mut end = on_gpu.len();
    for &(near, subset, bytes) in wanted {
        let (mut cut, mut free) = (end, cap.saturating_sub(used));
        while free < bytes && cut > 0 && on_gpu[cut - 1].0 > near {
            cut -= 1;
            free += on_gpu[cut].2;
        }
        if free < bytes {
            return (admit, evict, true);
        }
        for &(_, gone, gone_bytes) in &on_gpu[cut..end] {
            evict.push(gone);
            used -= gone_bytes;
        }
        end = cut;
        admit.push(subset);
        used += bytes;
    }
    (admit, evict, false)
}

/// The geometry of a subset on the GPU: buffers of its own (the grass and the water), or a slot
/// in the pool of its texture (the statics).
enum Geometry {
    Own { vertices: wgpu::Buffer, indexes: wgpu::Buffer },
    Pool(cull::Slot),
}

struct Resident {
    geometry: Geometry,
    faces: [u32; 3],
    bytes: u64,
    /// The last time on the clock of [`Statics`], in seconds, that the camera was within the
    /// requested ring of a merged subset (`want_near`): the trim takes the least recent first.
    wanted_at: f32,
    /// A grass subset with bent normals ([`Arrival::bent`]).
    bent: bool,
    /// The members that its triangles do not have ([`Ask::without`]).
    without: layer::Members,
}

/// What the loader thread gives to the renderer: the catalog, and the bytes of the texture
/// files in the order of the catalog ([`None`] for a file that is not there).
struct Loaded {
    catalog: Arc<Catalog>,
    textures: Vec<Option<Vec<u8>>>,
}

/// What the pipelines and the textures of the statics take of a frame ([`SceneView`]), as values of
/// their own: a thread can hold it.
#[derive(Clone)]
struct Target {
    device: wgpu::Device,
    queue: nirender_wgpu::queue::Queue,
    target_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    samples: u32,
    tone_at_end: bool,
}

impl Target {
    fn of(scene: &SceneView) -> Target {
        Target {
            device: scene.device.clone(),
            queue: scene.queue.clone(),
            target_format: scene.target_format,
            depth_format: scene.depth_format,
            samples: scene.samples,
            tone_at_end: scene.tone_at_end,
        }
    }

    /// As [`SceneView::multisample`].
    fn multisample(&self, alpha_to_coverage: bool) -> wgpu::MultisampleState {
        wgpu::MultisampleState {
            count: self.samples,
            mask: !0,
            alpha_to_coverage_enabled: alpha_to_coverage && self.samples > 1,
        }
    }

    /// As [`nirender_wgpu::keeps_above_1_constant`].
    fn keeps_above_1(&self) -> (&'static str, f64) {
        (nirender_wgpu::KEEPS_ABOVE_1, f64::from(u8::from(self.tone_at_end)))
    }
}

/// The GPU objects of the catalog, in the making on a thread of their own ([`Statics::start_making`]).
/// A drop waits for the end of the thread: a program that ends in the middle of a build with the
/// hooks of a core mod would leave its build marker, and the next start would not use the mod.
struct Making {
    catalog: Arc<Catalog>,
    made: Receiver<Gpu>,
    thread: Option<thread::JoinHandle<()>>,
    /// The hooks of the core mods or the tone changed after the start: the pipelines are made
    /// again when the objects are taken.
    is_old: bool,
}

impl Drop for Making {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The answer of a loader thread that a test sends when it wants: [`Statics::with_late_catalog`].
#[cfg(test)]
pub struct LateCatalog {
    sender: Sender<Result<Loaded, CatalogError>>,
    loaded: Loaded,
}

#[cfg(test)]
impl LateCatalog {
    /// Sends the catalog, as the loader thread does when it is done.
    pub fn arrive(self) {
        self.sender.send(Ok(self.loaded)).expect("the statics take the answer");
    }
}

/// The buffers of one draw of the statics in a frame: the main view, and the reflection in
/// the water. A write of a buffer is before all commands of the frame, so each draw of a
/// frame has its own.
struct BufferSet {
    group: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
}

/// The pipelines of the statics that draw their colour, made with the lighting hooks of one
/// build ([`statics_pipelines`]).
struct StaticsPipelines {
    fill: wgpu::RenderPipeline,
    /// The same with the other side culled: for the reflection, where the mirror turns the
    /// winding of each triangle.
    mirror: wgpu::RenderPipeline,
    /// The two as lines, when the device has the line mode: for a frame in which the game
    /// draws in wireframe ([`SceneView::wireframe`]).
    lines: Option<wgpu::RenderPipeline>,
    mirror_lines: Option<wgpu::RenderPipeline>,
    /// The same as `fill` for a pass with one sample: a view of its own into a texture.
    picture: wgpu::RenderPipeline,
}

struct Gpu {
    pipelines: StaticsPipelines,
    /// The layout of `pipelines`: a reload of the core mods makes them again in it
    /// ([`Statics::reload_pipelines`]).
    pipeline_layout: wgpu::PipelineLayout,
    /// The depth from the sun into the shadow map.
    shadow_pipeline: wgpu::RenderPipeline,
    /// The main view, the reflection, the four cascades of the shadow map ([`FIXED_SETS`]), and the
    /// views of their own, by the number of the set; `None` for a set not made yet or freed.
    sets: Vec<Option<BufferSet>>,
    /// The set of the map tiles, the same values for all of them (`statics/map_tile.rs`): made at
    /// the first tile.
    tile_set: Option<BufferSet>,
    /// What a set of the views of their own needs to make its uniforms and its group
    /// ([`Gpu::make_buffer_set`]): the layout of group 1, the palettes and the sampler.
    set_layout: wgpu::BindGroupLayout,
    palettes: wgpu::Buffer,
    set_sampler: wgpu::Sampler,
    /// The samples of the pipeline of the frame: a draw into a pass with another count (a
    /// rendered texture has one) takes the pipeline of a picture.
    samples: u32,
    /// The values of all places for the draws: the world matrix and the values of the subset.
    instances: wgpu::Buffer,
    /// The geometry of the statics, by texture.
    pools: cull::Pools,
    /// The choice of the places on the GPU, when the device can do it.
    culling: Option<cull::Culling>,
    textures: Vec<wgpu::BindGroup>,
    /// The same textures, for a water shader of a mod on far water.
    texture_views: Vec<wgpu::TextureView>,
    grass_pipeline: wgpu::RenderPipeline,
    grass_pipeline_lines: Option<wgpu::RenderPipeline>,
    /// The grass into a pass with one sample (a view of its own into a rendered texture): no
    /// alpha to coverage.
    grass_picture_pipeline: wgpu::RenderPipeline,
    /// The layout of the three grass pipelines: a reload of the core mods makes them again in it
    /// ([`Statics::reload_pipelines`]).
    grass_pipeline_layout: wgpu::PipelineLayout,
    /// The values of the grass of the views of their own, one set for each call at the end of
    /// the world in a frame (by the number of the set of the views of their own, as
    /// [`tier_set`] less [`FIXED_SETS`]), made when a call first needs it; `None` while it is
    /// not made, or after it was freed.
    grass_sets: Vec<Option<GrassSet>>,
    /// The buffers of the grass past the view range of the game, made at its first call.
    far_grass: Option<GrassSet>,
    /// The choice of the grass on the GPU, when the device can do it.
    grass_gpu: Option<grass_gpu::GrassGpu>,
    /// The map of one texel at depth 1 that stands for the shadow map in the group of a view of
    /// its own (`nirender_wgpu::no_shadow_map`).
    grass_no_shadow: wgpu::TextureView,
    /// The history of one texel that stands for the shadow's temporal history in a group of a
    /// frame without one (`shadow_temporal::no_history`).
    grass_no_history: wgpu::TextureView,
    /// The groups of the main view's grass, with the shadow map and the history that each binds:
    /// the map of one texel and no history until the first frame with them. The history goes
    /// from one of its two textures to the other in each frame (`shadow_temporal.rs`), so the
    /// last `GRASS_GROUPS_KEPT` groups are kept.
    grass_groups: Vec<GrassGroup>,
    grass_layout: wgpu::BindGroupLayout,
    grass_sampler: wgpu::Sampler,
    grass_shadow_sampler: wgpu::Sampler,
    /// The sampler of the history: linear, clamped (`shadow_temporal::history_sampler`).
    grass_history_sampler: wgpu::Sampler,
    grass_uniforms: wgpu::Buffer,
    grass_receiver: super::shadow::ReceiverBuffer,
    grass_records: wgpu::Buffer,
}

impl Gpu {
    /// The uniforms and the group of one set of the statics (group 1 of its pipelines).
    fn make_buffer_set(&self, device: &wgpu::Device) -> BufferSet {
        let uniforms = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("distant statics"),
            size: size_of::<SetUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("distant statics"),
            layout: &self.set_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.palettes.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.set_sampler),
                },
            ],
        });
        BufferSet { group, uniforms }
    }
}

/// The values of a set (group 1 of the statics shaders), and the share of a subset that is in.
fn set_wgsl() -> &'static str {
    STATICS.part("set")
}

/// The cell of the side [`CELL`] that a position is in, as the game gives a reference its cell.
fn cell_at([x, y]: [f32; 2]) -> [i32; 2] {
    [x, y].map(|v| (v / CELL).floor() as i32)
}

/// [`cell_at`] in one word for the cull shader: x in the low half, y in the high half, signed. The
/// game's cells are far inside 16 bits.
pub(super) fn packed_cell(position: [f32; 2]) -> u32 {
    let [x, y] = cell_at(position);
    (x as i16 as u16 as u32) | ((y as i16 as u16 as u32) << 16)
}

/// The active grid of the game: its loaded cells. The game's own shapes of these cells cast into
/// the shadow map from the helper's table, so the sets of the shadow map skip the distant statics
/// there, as they skip the distant terrain. A distant copy is a simpler mesh: next to the real
/// shape it shadowed the shape's own surface with straight-edged patches.
///
/// A place is in the cell of its own position. That is the cell of a reference in the game. A
/// merged static has the references of one cell and stands at the mean of their positions, so it
/// is in that cell too, wherever its mesh reaches.
///
/// The cost: a reference that the read of its cell did not take (`cell_casts.rs` of the plugin:
/// one that a script shows later) casts no shadow until it is in view once.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadedCells {
    /// The first cell in x and y, and the cell after the last; all 0 for none.
    cells: [i32; 4],
}

impl LoadedCells {
    /// The cells of `area` (`Environment::loaded_cells` of renderer.rs: min x, min y, max x, max
    /// y). An empty area (an interior) has none.
    pub fn new([x0, y0, x1, y1]: [f32; 4]) -> LoadedCells {
        if x1 <= x0 || y1 <= y0 {
            return LoadedCells::default();
        }
        let cell = |v: f32| (v / CELL).round() as i32;
        LoadedCells {
            cells: [x0, y0, x1, y1].map(cell),
        }
    }

    /// The place at this position is in the cells: as `in_loaded_cells` of the cull shader.
    fn has(&self, position: [f32; 2]) -> bool {
        let [x, y] = cell_at(position);
        let [x0, y0, x1, y1] = self.cells;
        (x0..x1).contains(&x) && (y0..y1).contains(&y)
    }

    /// The rule of `set`: this one for a set of the shadow map, none for every other set.
    fn for_set(self, set: usize) -> LoadedCells {
        if SHADOW_SETS.contains(&set) {
            self
        } else {
            LoadedCells::default()
        }
    }
}

/// The values of a set of the statics in a frame for its draws and its choice of places. Those
/// of its view (the matrix, the fog, the sun) are in its view group (`view::View`).
#[derive(Clone, Copy)]
pub struct Frame {
    /// The position of the camera, and the view range of the game (0 for a set without the
    /// handoff).
    pub eye: [f32; 4],
    pub planes: [[f32; 4]; 6],
    /// The end of the fog of the frame: nothing is drawn past it.
    pub fog_end: f32,
    /// Seconds, for a texture that moves.
    pub time: f32,
}

/// Group 1 of the statics shaders: `Set` of [`set_wgsl`].
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SetUniforms {
    range: [f32; 4],
    handoff: [f32; 4],
}

/// The statics in a view: after the view group and [`set_wgsl`].
/// The source of the shader of the distant statics: the view group, the light of the distant
/// lamps, the values of the set, the statics, and the fog with its scattering.
pub(super) fn shader_source(lighting_hooks: &str) -> String {
    format!(
        "{}{}{}{}{}{}",
        super::view::wgsl(),
        super::lamp_grid::light_wgsl(lighting_hooks),
        set_wgsl(),
        STATICS.stored(Some("statics")),
        super::scattering_function(),
        super::fog_function()
    )
}

/// The source of the shader of the casters of the shadow map (`StaticShadowVS` and
/// `StaticShadowPS` of `XE Shadowmap.fx`): the view group, the values of the set, and the
/// statics' part of the shadow map.
pub(super) fn shadow_source() -> String {
    format!("{}{}{}", super::view::wgsl(), set_wgsl(), SHADOWMAP.part("statics"))
}

/// How many times each part of a view's set was freed: for the test that a free of a set frees
/// every part ([`Statics::releases`]). Test builds only.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReleaseCounts {
    pub view_groups: u32,
    pub view_set: u32,
    pub grass_set: u32,
}

pub struct Statics {
    settings: Settings,
    /// The alpha of a static with an alpha test and of a blade of grass becomes the coverage
    /// of the samples of its pixel (`graphics.transparency_antialiasing`, with more than one
    /// sample): the `beginAlphaToCoverage` of the Direct3D 9 path around the statics and the
    /// grass.
    alpha_to_coverage: bool,
    /// The least level of detail of the casters of the last cascade of the shadow map (0, 1 or 2;
    /// the tunable `shadow.far_level`, [`Statics::set_far_level`]).
    far_level: u32,
    /// The loaded cells of the frame, for the shadow sets ([`Statics::set_loaded_cells`]).
    loaded: LoadedCells,
    /// The core mods of the session: the shadow hooks of the grass shader at its first build
    /// (`core_mods.rs`).
    core_mods: super::core_mods::Shared,
    loading: Option<Receiver<Result<Loaded, CatalogError>>>,
    /// The GPU objects of a catalog that came, until a frame takes them.
    making: Option<Making>,
    catalog: Option<Arc<Catalog>>,
    gpu: Option<Gpu>,
    requests: Option<Sender<Ask>>,
    arrivals: Option<Receiver<Arrival>>,
    resident: HashMap<u32, Resident>,
    requested: HashSet<u32>,
    resident_bytes: u64,
    /// The merged subsets that the draws want and that are not on the GPU or asked for.
    wanted: Vec<u32>,
    /// The bytes of the merged subsets on the GPU, and the most that may be.
    merged_bytes: u64,
    merged_cap: u64,
    /// `distant_land.statics_fallback_cap_mb` in bytes, [`u64::MAX`] for no cap.
    fallback_cap: u64,
    /// `distant_land.statics_residency`, and `distant_land.statics_resident_mb` in bytes (0:
    /// half of the first cap). See [`Statics::high_mark`].
    residency: StaticsResidency,
    resident_mark: u64,
    /// The first cap of the session: half of it is the automatic high mark. The cap that
    /// follows the budget falls as the statics' own pools grow, so half of it would chase
    /// the data down.
    first_cap: u64,
    /// With "all": the world space whose merged subsets were all asked for.
    all_world: Option<Vec<u8>>,
    /// The merged subsets of the world space of the frame. An interior cell with statics is a
    /// world space of its own, with its own coordinates: a distance from the camera to a
    /// subset of another world space means nothing, and such a subset counts as the farthest
    /// (`distance_here`).
    here: HashSet<u32>,
    /// The merged subsets that the trim took off.
    trimmed: u64,
    /// The time of the next sample of the memory budget, when the cap follows it, and the
    /// lower and higher samples in a row.
    next_budget_sample: Option<Instant>,
    lower_samples: u32,
    higher_samples: u32,
    lowered: u64,
    raised: u64,
    most_merged: u64,
    evicted: u64,
    capped_frames: u64,
    /// The number of the frame of this call (`SceneView::frame`), for the log lines of the
    /// memory decisions ([`memory_event`]).
    frame: u64,
    /// The last admission left wanted subsets waiting for the cap and asked for none.
    cap_waiting: bool,
    /// The draws of the frame: texture, subset, instance, triangles.
    draws: Vec<(u32, u32, u32, u32)>,
    /// The device and its queue, for the pools and the culling outside a draw.
    device: Option<wgpu::Device>,
    queue: Option<nirender_wgpu::queue::Queue>,
    /// The main view drew since the slots that went were last made free: a new frame.
    frame_ended: bool,
    /// A pool could not grow for a subset: said once.
    pool_full: bool,
    /// The subsets the reader thread could not read (a shard missing or unreadable): not asked
    /// for again. The first is said; the count is in the summary.
    unreadable: HashSet<u32>,
    /// The subsets that arrived and found no room in the pool of their texture (it cannot grow
    /// past the largest buffer of the device): not asked for again until a slot of that pool
    /// goes free.
    refused: HashSet<u32>,
    refused_count: u64,
    /// The sets that `prepare` chose for this frame, by the number of the set (a set past the
    /// end is not chosen).
    prepared: Vec<bool>,
    /// The view groups of the frame by their numbers (`None` for a group not made), and their
    /// layout (group 0 of the pipelines of the statics). The catalog loads when the layout is
    /// there.
    view_layout: Option<wgpu::BindGroupLayout>,
    view_groups: Vec<Option<wgpu::BindGroup>>,
    /// The places that the player allows for the views of their own: the sets of the views of
    /// their own from this number on are spares, for the names of the report.
    tier_places: usize,
    prepare_calls: u64,
    prepare_seconds: f64,
    /// The frames in which each set was culled since the last report, by the number of the set.
    culled_sets: Vec<u64>,
    /// The grass of the frame: texture, subset, record, 1 for bent normals.
    grass_draws: Vec<GrassDraw>,
    /// The draws of the call in the order of the draw, and their records, kept from call to call.
    grass_order: GrassOrder,
    grass_records: Vec<f32>,
    /// Each grass call reports the hash of its records (`MGE_XE_GRASS_HASH=1`), read once.
    grass_hash: bool,
    /// The clock of the residency: the time a merged subset was last wanted.
    clock: Instant,
    /// The margin of the requested ring, in whole cells beyond the draw distance
    /// ([`Statics::ring`]).
    margin_cells: f32,
    /// The arrivals are those of a wait on the loading screen, which works on them until this
    /// time ([`WAIT_WORK`]): they do not count as arrivals in play.
    prefetch_until: Option<Instant>,
    /// The first change of the distant statics since the last [`Statics::take_change`]: one of
    /// [`ARRIVAL`] and [`POOLS_RESERVED`].
    change: Option<&'static str>,
    grass_frames: u64,
    grass_drawn: u64,
    grass_cut: u64,
    /// The grass subsets that arrived, and those of them with bent normals.
    grass_arrived: u64,
    grass_bent: u64,
    frames: u64,
    drawn: u64,
    most_bytes: u64,
    failed: bool,
    /// The data has what this build does not know ([`CatalogError::Rejected`]).
    rejected: Option<String>,
    /// The loads complete before a frame, and all arrivals go to the GPU in the frame.
    pub synchronous: bool,
    /// The layer of the loaded save, whether the catalog still waits for it, and what it changed
    /// there ([`layer`]).
    layer: super::layer::Layer,
    layer_waits: bool,
    /// The band around an object of the layer where the grass thins out, in game units.
    grass_clearance: (f32, f32),
    /// The state of each switch of [`Catalog::switches`], a digit.
    switch_states: Vec<u8>,
    layer_applied: layer::Applied,
    /// The thread that makes the GPU objects for the added objects of a layer.
    layer_work: Option<layer::Work>,
    /// The name of the world space of the frame: empty for the exterior.
    world: Vec<u8>,
    /// A frame set the world space (`set_world`) at least one time. Before it, `world` is not
    /// the world space of a frame, and no subsets are asked for it.
    world_set: bool,
    /// The state of the vis groups from MGE XE: a byte for each group, 0 for a hidden one.
    /// Empty while the record is not there or is not for the groups of the catalog.
    shown: Vec<u8>,
    /// The record of the groups as it came, for a catalog that is not read yet.
    groups_record: Vec<u8>,
    /// The places of hidden groups that a frame did not draw, for the report.
    hidden_skipped: u64,
    /// The work for the map tiles (`statics/map_tile.rs`).
    tile_counts: map_tile::TileCounts,
    /// The work of each set since the last `report` (by the number of the set; it grows to the
    /// last set that drew), and of the grass.
    set_stats: Vec<SetStats>,
    grass_stats: SetStats,
    grass_parts: GrassParts,
    grass_kept: GrassKept,
    /// The view range of the game in the last main view ([`CullSet::eye`] w).
    game_range: f32,
    /// The merged subsets that arrived in world frames since the last `report`: in play (no
    /// wait open), and while a wait for the statics was open. Without
    /// `distant_land.wait_on_load` the frames of a wait show the world too.
    play: ArrivalCounts,
    waited: ArrivalCounts,
    /// A wait for the statics is open (`set_waiting`).
    waiting: bool,
    /// The planes of the last main view.
    view_planes: Option<[[f32; 4]; 6]>,
    /// The merged subsets that arrived in play and were on the GPU before in the session.
    play_again: u64,
    /// The subsets that were on the GPU at some time in the session.
    ever_arrived: HashSet<u32>,
    /// The work of the wait on the loading screen, from its first frame to `take_wait`.
    wait: Option<WaitStats>,
    #[cfg(test)]
    releases: ReleaseCounts,
}

impl Statics {
    /// Reads the settings and starts the load of the catalog and of the textures.
    /// `core_mods`: the core mods of the session, for the grass shader.
    pub fn start(document: &ConfigDocument, folder: PathBuf, core_mods: &super::core_mods::Shared) -> Statics {
        let (mut statics, sender) = Statics::waiting(document);
        statics.core_mods = core_mods.clone();
        let settings = statics.settings;
        thread::spawn(move || {
            let result = read_catalog(&folder, &settings).map(|catalog| {
                let mut textures: Vec<Option<Vec<u8>>> =
                    catalog.textures.iter().map(|name| read_texture(&folder, name)).collect();
                archive_textures(&folder, &catalog.textures, &mut textures);
                Loaded {
                    catalog: Arc::new(catalog),
                    textures,
                }
            });
            let _ = sender.send(result);
        });
        statics
    }

    /// The statics with the settings of `document`, before the catalog: it comes through the
    /// sender.
    fn waiting(document: &ConfigDocument) -> (Statics, Sender<Result<Loaded, CatalogError>>) {
        let land = &document.settings().distant_land;
        let settings = Settings {
            statics: land.statics,
            grass: land.render_grass,
            band_ends: [
                land.near_static_end * CELL,
                land.far_static_end * CELL,
                land.very_far_static_end * CELL,
            ],
            far_min_size: land.far_static_min_size,
            very_far_min_size: land.very_far_static_min_size,
            draw_distance: land.draw_distance * CELL,
        };
        let (sender, receiver) = channel();
        let statics = Statics {
            settings,
            alpha_to_coverage: document.settings().graphics.transparency_antialiasing,
            far_level: 0,
            loaded: LoadedCells::default(),
            core_mods: super::core_mods::Shared::built_in(),
            loading: Some(receiver),
            making: None,
            catalog: None,
            gpu: None,
            #[cfg(test)]
            releases: ReleaseCounts::default(),
            requests: None,
            arrivals: None,
            resident: HashMap::new(),
            requested: HashSet::new(),
            resident_bytes: 0,
            wanted: Vec::new(),
            merged_bytes: 0,
            merged_cap: u64::MAX,
            fallback_cap: match land.statics_fallback_cap_mb {
                0 => u64::MAX,
                mb => u64::from(mb) << 20,
            },
            residency: land.statics_residency,
            resident_mark: u64::from(land.statics_resident_mb) << 20,
            first_cap: u64::MAX,
            all_world: None,
            here: HashSet::new(),
            trimmed: 0,
            next_budget_sample: None,
            lower_samples: 0,
            higher_samples: 0,
            lowered: 0,
            raised: 0,
            most_merged: 0,
            evicted: 0,
            capped_frames: 0,
            frame: 0,
            cap_waiting: false,
            draws: Vec::new(),
            device: None,
            queue: None,
            frame_ended: false,
            pool_full: false,
            unreadable: HashSet::new(),
            refused: HashSet::new(),
            refused_count: 0,
            prepared: Vec::new(),
            view_layout: None,
            view_groups: Vec::new(),
            tier_places: 0,
            prepare_calls: 0,
            prepare_seconds: 0.0,
            culled_sets: Vec::new(),
            grass_draws: Vec::new(),
            grass_order: GrassOrder::default(),
            grass_records: Vec::new(),
            grass_hash: nirender_wgpu::switches::on("MGE_XE_GRASS_HASH") == Some(true),
            clock: Instant::now(),
            margin_cells: RING_MARGIN_CELLS,
            prefetch_until: None,
            change: None,
            grass_frames: 0,
            grass_drawn: 0,
            grass_cut: 0,
            grass_arrived: 0,
            grass_bent: 0,
            frames: 0,
            drawn: 0,
            most_bytes: 0,
            failed: false,
            rejected: None,
            synchronous: false,
            layer: Default::default(),
            layer_waits: false,
            grass_clearance: (0.0, 0.0),
            switch_states: Vec::new(),
            layer_applied: Default::default(),
            layer_work: None,
            world: Vec::new(),
            world_set: false,
            shown: Vec::new(),
            groups_record: Vec::new(),
            hidden_skipped: 0,
            tile_counts: Default::default(),
            set_stats: Vec::new(),
            grass_stats: SetStats::default(),
            grass_parts: GrassParts::default(),
            grass_kept: GrassKept::default(),
            game_range: 0.0,
            play: ArrivalCounts::default(),
            waited: ArrivalCounts::default(),
            waiting: false,
            view_planes: None,
            play_again: 0,
            ever_arrived: HashSet::new(),
            wait: None,
        };
        (statics, sender)
    }

    /// The statics with a catalog that comes when the test calls [`LateCatalog::arrive`]: one
    /// place of one subset in the interior cell `interior`, and the exterior with no place.
    #[cfg(test)]
    pub fn with_late_catalog(document: &ConfigDocument, interior: &[u8]) -> (Statics, LateCatalog) {
        let (statics, sender) = Statics::waiting(document);
        let subset = Subset {
            shard: 7,
            vertex_offset: 0,
            index_offset: 0,
            vertex_count: 3,
            triangle_count: 1,
            has_alpha: false,
            animate_uv: false,
            water: 0,
            look: None,
            sphere: [0.0, 0.0, 0.0, 64.0],
            texture: 0,
            palette: 0,
            components: Vec::new(),
            grass: false,
        };
        let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let place = Instance {
            subset: 0,
            world: identity,
            center: [0.0; 3],
            radius: 64.0,
            tier: 0,
            group: 0,
        };
        let mut cell = World::default();
        cell.cells.insert((0, 0), vec![0]);
        let worlds = HashMap::from([(Vec::new(), World::default()), (interior.to_vec(), cell)]);
        let catalog = Catalog {
            folder: std::env::temp_dir().join("mge-xe-late-catalog-no-shards"),
            subsets: Arc::new(vec![subset]),
            instances: vec![place],
            file_instances: 1,
            worlds,
            textures: vec!["late-catalog-missing.dds".to_string()],
            pool_textures: vec![0],
            palettes: vec![[1.0; 4]],
            merged_place: HashMap::new(),
            grass: Vec::new(),
            groups: 1,
            ordinary_bytes: 0,
            merged_bytes: 0,
            statics: Vec::new(),
            objects: ObjectTable::default(),
            place_instances: HashMap::new(),
            switches: Vec::new(),
            settings: statics.settings,
        };
        let loaded = Loaded {
            catalog: Arc::new(catalog),
            textures: vec![None],
        };
        (statics, LateCatalog { sender, loaded })
    }

    /// [`Statics::finish_load`] until the GPU objects are there.
    #[cfg(test)]
    pub fn finish_load_now(&mut self, scene: &SceneView) {
        self.finish_load(scene);
        while self.making.is_some() {
            thread::sleep(Duration::from_millis(5));
            self.finish_load(scene);
        }
    }

    /// Prints the work of the draws for each call of each set since the last report, and
    /// starts again: the command `statics report <label>` of `nirender.tune`.
    pub fn report(&mut self, label: &str) {
        let names: Vec<String> = (0..self.set_stats.len()).map(|set| self.set_name(set)).collect();
        for (name, stats) in names
            .iter()
            .map(String::as_str)
            .zip(self.set_stats.iter())
            .chain(core::iter::once(("grass", &self.grass_stats)))
        {
            if stats.calls == 0 {
                continue;
            }
            let per = |n: u64| n as f64 / stats.calls as f64;
            println!(
                "statics report {label}: {name}: {} calls, {:.3} ms a call; places {:.0} visited, {:.0} out of their band, {:.0} out of the view, {:.0} not on the GPU, {:.0} drawn ({:.0} runs of one subset), {:.0} triangles; skipped in the loaded cells {:.0} places, {:.0} triangles",
                stats.calls,
                stats.seconds * 1000.0 / stats.calls as f64,
                per(stats.visited),
                per(stats.distance),
                per(stats.frustum),
                per(stats.waiting),
                per(stats.drawn),
                per(stats.runs),
                per(stats.triangles),
                per(stats.loaded),
                per(stats.loaded_triangles)
            );
        }
        let parts = &self.grass_parts;
        if parts.calls > 0 {
            let per = |n: u64| n as f64 / parts.calls as f64;
            let ms = |seconds: f64| seconds * 1000.0 / parts.calls as f64;
            println!(
                "statics report {label}: grass parts: {} calls; for each call {:.0} places visited and {:.0} skipped with their tile ({:.0} hidden, {:.0} beyond the range, {:.0} out of the view, {:.0} in the view with no subset on the GPU), {:.0} subsets missed, {:.0} draws in {:.0} runs of one subset, {:.0} triangles; ms for each call: choice of the places {:.3}, sort {:.3}, records and their write {:.3}, uniforms and pipeline {:.3}, draw loop {:.3}",
                parts.calls,
                per(parts.visited),
                per(parts.skipped),
                per(parts.hidden),
                per(parts.too_far),
                per(parts.out_of_view),
                per(parts.without_resident),
                per(parts.subset_misses),
                per(parts.draws),
                per(parts.runs),
                per(parts.triangles),
                ms(parts.choose_seconds),
                ms(parts.sort_seconds),
                ms(parts.records_seconds),
                ms(parts.setup_seconds),
                ms(parts.draw_seconds)
            );
            let (cells, bytes) = self.grass_kept.size();
            println!(
                "statics report {label}: grass kept: {cells} cells with records, {:.0} KiB; {:.2} matrices made for each call",
                bytes as f64 / 1024.0,
                per(parts.records_made)
            );
        }
        if self.prepare_calls > 0 {
            println!(
                "statics report {label}: prepare: {} calls, {:.3} ms a call (the work of the frame and the culling of its sets); frames with a cull, by set: {}",
                self.prepare_calls,
                self.prepare_seconds * 1000.0 / self.prepare_calls as f64,
                culled_text(&self.culled_sets, |set| self.set_name(set))
            );
        }
        self.prepare_calls = 0;
        self.prepare_seconds = 0.0;
        self.culled_sets.clear();
        let grass_calls = self.grass_stats.calls;
        if let (Some(gpu), Some(device), Some(queue)) = (self.gpu.as_mut(), self.device.as_ref(), self.queue.as_ref()) {
            if let Some(grass) = gpu.grass_gpu.as_mut()
                && grass_calls > 0
            {
                let (bytes, cells) = grass.size();
                let (brought, seconds) = grass.take_brought();
                let [main, far] = grass.take_stats(device, queue).map(|counts| counts.map(|n| n / grass_calls));
                println!(
                    "statics report {label}: grass (GPU): for each frame {} places and {} triangles near, {} places and {} triangles far, {} over the limit; {cells} cells in {:.0} MB; {brought} cells brought in {:.1} ms",
                    main[0],
                    main[1],
                    far[0],
                    far[1],
                    main[2] + far[2],
                    bytes as f64 / 1e6,
                    seconds * 1000.0
                );
            }
            if let Some(culling) = gpu.culling.as_ref() {
                for ((name, stats), counts) in names.iter().zip(self.set_stats.iter()).zip(culling.take_stats(device, queue))
                {
                    if stats.calls == 0 {
                        continue;
                    }
                    let per = |n: u32| n as f64 / stats.calls as f64;
                    println!(
                        "statics report {label}: {name} (GPU): places {:.0} visited, {:.0} out of their band, {:.0} out of the view, {:.0} not on the GPU, {:.0} drawn, {:.0} triangles, {:.0} of hidden groups; skipped in the loaded cells {:.0} places, {:.0} triangles; pools {:.0} MB",
                        per(counts[0]),
                        per(counts[1]),
                        per(counts[2]),
                        per(counts[3]),
                        per(counts[4]),
                        (counts[5] as u64 | (counts[7] as u64) << 32) as f64 / stats.calls as f64,
                        per(counts[6]),
                        per(counts[8]),
                        (counts[9] as u64 | (counts[10] as u64) << 32) as f64 / stats.calls as f64,
                        gpu.pools.bytes as f64 / 1e6
                    );
                }
            }
        }
        let (play, waited) = (self.play, self.waited);
        if play.all > 0 || waited.all > 0 {
            println!(
                "statics report {label}: arrivals: {} merged subsets in play ({} of them on the GPU before), {} inside the draw distance of {:.0}, {} of them past the handoff (shown late), the nearest at {:.0}; {} more during a wait; in play and in the main view, by the near distance in cells (the last: {} and farther): {:?}",
                play.all,
                self.play_again,
                play.inside,
                self.settings.draw_distance,
                play.shown_late,
                play.nearest_seen(),
                waited.all,
                VIEW_BANDS - 1,
                play.view
            );
        }
        if waited.all > 0 {
            println!(
                "statics report {label}: arrivals during a wait: {} merged subsets in world frames, {} inside the draw distance of {:.0}, {} of them past the handoff (shown late), the nearest at {:.0}; in the main view, by the near distance in cells (the last: {} and farther): {:?}",
                waited.all,
                waited.inside,
                self.settings.draw_distance,
                waited.shown_late,
                waited.nearest_seen(),
                VIEW_BANDS - 1,
                waited.view
            );
        }
        self.play = ArrivalCounts::default();
        self.waited = ArrivalCounts::default();
        self.play_again = 0;
        self.set_stats.fill(SetStats::default());
        self.grass_stats = SetStats::default();
        self.grass_parts = GrassParts::default();
    }

    /// The catalog, its textures or their GPU objects are on their way, and a frame will take
    /// them ([`Statics::finish_load`]): the watchdog's allowance covers that frame
    /// (`Extension::loading`). Not with the statics off: then only a wait on a load takes them, and
    /// the allowance stays as it was.
    pub fn loading(&self) -> bool {
        (self.loading.is_some() || self.making.is_some()) && self.settings.statics
    }

    /// The catalog is loaded, and its GPU objects are there.
    pub fn loaded(&self) -> bool {
        self.loading.is_none() && self.catalog.is_some()
    }

    /// Nothing more comes of the load: the catalog is there, or it failed. A wait on a load does
    /// not wait for more.
    pub fn load_ended(&self) -> bool {
        self.failed || self.loaded()
    }

    /// The subsets near the camera are on the GPU: none is asked for from the reader thread,
    /// and none is wanted that the cap would let in. Subsets that wait for the cap count as
    /// there: they come when the camera comes nearer. The layer of the save is in place too.
    pub fn settled(&self) -> bool {
        let layered = !self.layer_waits && self.layer_work.is_none();
        let streamed = self.requested.is_empty() && (self.wanted.is_empty() || self.cap_waiting);
        self.failed || (self.loaded() && layered && streamed)
    }

    /// The reader thread ended (a panic): what it was asked for never comes. The statics are
    /// off, and a wait on a load does not wait for them.
    fn reader_ended(&mut self) {
        println!(
            "distant statics: off: the reader thread ended; {} subsets did not come",
            self.requested.len()
        );
        self.arrivals = None;
        self.requested.clear();
        self.failed = true;
    }

    /// Why the data was rejected, when it was: distant land must then be off.
    pub fn rejected(&self) -> Option<&str> {
        self.rejected.as_deref()
    }

    /// The state of the vis groups, from the record of MGE XE: a byte for each group, with
    /// the group 0 first; 0 is a hidden group. A record for another number of groups than
    /// the catalog has is from other files (the generator made them again after MGE XE read
    /// its groups): it is not used.
    pub fn set_groups(&mut self, shown: &[u8]) {
        self.groups_record = shown.to_vec();
        self.apply_groups();
    }

    fn apply_groups(&mut self) {
        let Some(catalog) = self.catalog.as_ref() else { return };
        if self.groups_record.len() == catalog.groups {
            self.shown = self.groups_record.clone();
            if let (Some(gpu), Some(device)) = (self.gpu.as_mut(), self.device.as_ref()) {
                if let Some(culling) = gpu.culling.as_mut() {
                    culling.set_groups(device, &self.shown);
                }
                if let Some(grass) = gpu.grass_gpu.as_mut() {
                    grass.groups_changed();
                }
            }
            let hidden = self.shown.iter().skip(1).filter(|shown| **shown == 0).count();
            println!("distant statics: vis groups: {hidden} of {} hidden", catalog.groups - 1);
        } else if !self.groups_record.is_empty() {
            self.shown.clear();
            println!(
                "distant statics: a record of {} vis groups for a catalog of {}; all are shown",
                self.groups_record.len(),
                catalog.groups
            );
        }
    }

    /// Sets the world space of the frame: the exterior with an empty name, or an interior
    /// cell with its name as the game has it. Returns true when the catalog has it; false
    /// before the catalog is read.
    pub fn set_world(&mut self, name: &[u8]) -> bool {
        if self.world != name || !self.world_set {
            let moved = self.world_set;
            self.world = name.to_vec();
            self.world_set = true;
            if moved {
                self.take_back_asks();
            }
            self.request_world();
            self.ask_changed();
            self.find_here();
        }
        self.catalog.as_ref().is_some_and(|catalog| catalog.worlds.contains_key(name))
    }

    /// At a change of world space, the asks for subsets that the new world space does not use
    /// are taken back: their arrivals are not taken, and a return asks for them again. So the
    /// statics are settled by the asks of the frame's world space only, also in an interior
    /// where no frame takes arrivals (W653). As MGE XE G7, which starts a new epoch of its
    /// residency at each cell and drops the older reads. A read already in the reader's queue
    /// is still made.
    fn take_back_asks(&mut self) {
        if self.requested.is_empty() {
            return;
        }
        let used = self
            .catalog
            .as_ref()
            .map(|catalog| world_subsets(catalog, &self.world))
            .unwrap_or_default();
        let before = self.requested.len();
        self.requested.retain(|subset| used.contains(subset));
        let taken_back = before - self.requested.len();
        if taken_back > 0 {
            println!(
                "distant statics: {taken_back} asked subsets of the world space before taken back at the change to '{}'",
                String::from_utf8_lossy(&self.world)
            );
        }
    }

    /// The merged subsets of the world space of the frame (`here`).
    fn find_here(&mut self) {
        self.here.clear();
        let Some(catalog) = self.catalog.as_ref() else { return };
        if let Some(world) = catalog.worlds.get(&self.world) {
            self.here
                .extend(world.merged.iter().map(|&index| catalog.instances[index as usize].subset));
        }
    }

    /// The distance from the camera to the place of a merged subset across the ground; the
    /// largest for a subset of another world space.
    fn distance_here(&self, catalog: &Catalog, subset: u32, eye: [f32; 3]) -> f32 {
        match (self.here.contains(&subset), catalog.merged_place.get(&subset)) {
            (true, Some(&index)) => flat_distance(&catalog.instances[index as usize], eye),
            _ => f32::INFINITY,
        }
    }

    /// Asks the reader thread for the ordinary subsets of the places of the world space of
    /// the frame that are not on the GPU. A merged subset comes when the camera is near it.
    /// Nothing before the first `set_world`: a catalog taken in a frame before its
    /// `set_world` asked for the exterior's subsets in an interior, where no frame takes
    /// their arrivals, and the wait for the statics did not end (W648 (b)).
    fn request_world(&mut self) {
        if !self.world_set {
            return;
        }
        let Some(catalog) = self.catalog.clone() else { return };
        let Some(world) = catalog.worlds.get(&self.world) else {
            return;
        };
        let mut wanted: Vec<u32> = world
            .cells
            .values()
            .chain(world.water_cells.values())
            .flatten()
            .map(|i| catalog.instances[*i as usize].subset)
            .filter(|s| catalog.subsets[*s as usize].components.is_empty())
            .collect();
        // The subsets of the grass too: they are never merged.
        wanted.extend(world.grass_cells.values().flat_map(|cell| &cell.places).flat_map(|i| {
            let place = &catalog.grass[*i as usize];
            place.first_subset..place.first_subset + place.subset_count
        }));
        wanted.sort_unstable();
        wanted.dedup();
        for subset in wanted {
            if self.may_ask(subset) {
                self.ask(subset);
            }
        }
    }

    /// The first cap of the merged subsets: from the memory budget of the GPU, else
    /// `distant_land.statics_fallback_cap_mb`. `MGE_XE_STATICS_CAP_MB` gives a fixed cap,
    /// for a test.
    fn select_cap(&mut self, device: &wgpu::Device) {
        if let Some(mb) =
            nirender_wgpu::switches::parsed("MGE_XE_STATICS_CAP_MB", "a number of MB", |mb| mb.parse::<u64>().ok())
        {
            self.merged_cap = mb << 20;
            println!("distant statics: the cap of the merged subsets is {mb} MB, from MGE_XE_STATICS_CAP_MB");
        } else if let Some((budget, used)) = nirender_wgpu::gpu::memory_budget(device) {
            self.merged_cap = cap_from_budget(budget, used, self.merged_bytes);
            self.next_budget_sample = Some(Instant::now() + BUDGET_SAMPLE);
            println!(
                "distant statics: the cap of the merged subsets is {:.0} MB, from the memory budget of the GPU ({:.0} MB, {:.0} MB in use)",
                self.merged_cap as f64 / 1e6,
                budget as f64 / 1e6,
                used as f64 / 1e6
            );
        } else {
            self.merged_cap = self.fallback_cap;
            if self.fallback_cap == u64::MAX {
                println!(
                    "distant statics: the GPU gives no memory budget; no cap of the merged subsets (distant_land.statics_fallback_cap_mb = 0)"
                );
            } else {
                println!(
                    "distant statics: the GPU gives no memory budget; the cap of the merged subsets is {} MB (distant_land.statics_fallback_cap_mb)",
                    self.fallback_cap >> 20
                );
            }
        }
        self.first_cap = self.merged_cap;
        let high = self.high_mark();
        println!(
            "distant statics: residency {:?}, the high mark of the merged subsets {}",
            self.residency,
            if high >= u64::MAX / 2 {
                "none".to_string()
            } else {
                format!(
                    "{:.0} MB ({})",
                    high as f64 / 1e6,
                    if self.resident_mark > 0 {
                        "distant_land.statics_resident_mb"
                    } else {
                        "half of the first cap"
                    }
                )
            }
        );
    }

    /// A new sample of the memory budget each half second, when the cap follows it. The cap
    /// goes down to the fourth lower value in a row, not to the least of them, so that a
    /// short peak of another program does not hold it low; it goes up again to the twentieth
    /// higher value in a row, when the other program gave its memory back. A value counts as
    /// lower or higher only beyond the dead band of [`cap_move`].
    fn sample_budget(&mut self, device: &wgpu::Device) {
        let Some(next) = self.next_budget_sample else { return };
        let now = Instant::now();
        if now < next {
            return;
        }
        self.next_budget_sample = Some(now + BUDGET_SAMPLE);
        let Some((budget, used)) = nirender_wgpu::gpu::memory_budget(device) else {
            self.lower_samples = 0;
            self.higher_samples = 0;
            return;
        };
        let candidate = cap_from_budget(budget, used, self.merged_bytes);
        let way = cap_move(self.merged_cap, candidate, budget);
        if way > 0 {
            self.lower_samples = 0;
            self.higher_samples += 1;
            if self.higher_samples >= HIGHER_SAMPLES {
                println!(
                    "distant statics: {}: the cap of the merged subsets goes up from {:.0} MB to {:.0} MB (budget {:.0} MB, {:.0} MB in use)",
                    self.stamp(),
                    self.merged_cap as f64 / 1e6,
                    candidate as f64 / 1e6,
                    budget as f64 / 1e6,
                    used as f64 / 1e6
                );
                self.merged_cap = candidate;
                self.higher_samples = 0;
                self.raised += 1;
            }
            return;
        }
        self.higher_samples = 0;
        if way == 0 {
            self.lower_samples = 0;
            return;
        }
        self.lower_samples += 1;
        if self.lower_samples < LOWER_SAMPLES {
            return;
        }
        println!(
            "distant statics: {}: the cap of the merged subsets goes down from {:.0} MB to {:.0} MB (budget {:.0} MB, {:.0} MB in use)",
            self.stamp(),
            self.merged_cap as f64 / 1e6,
            candidate as f64 / 1e6,
            budget as f64 / 1e6,
            used as f64 / 1e6
        );
        self.merged_cap = candidate;
        self.lower_samples = 0;
        self.lowered += 1;
    }

    /// Takes a subset off the GPU: its buffers go, or its slot in a pool is free from the next
    /// frame on, and the culling no longer draws it.
    fn take_off(&mut self, subset: u32) -> Option<Resident> {
        let resident = self.resident.remove(&subset)?;
        self.resident_bytes -= resident.bytes;
        if let Geometry::Pool(slot) = resident.geometry
            && let Some(gpu) = self.gpu.as_mut()
        {
            gpu.pools.remove(slot);
            if let (Some(culling), Some(queue)) = (gpu.culling.as_ref(), self.queue.as_ref()) {
                queue.write_buffer(
                    &culling.subsets,
                    subset as u64 * size_of::<cull::Subset>() as u64,
                    bytemuck::bytes_of(&cull::Subset::default()),
                );
            }
        }
        Some(resident)
    }

    /// True when `subset` may be asked for from the reader thread: it is not on the GPU, not
    /// asked for already, and neither unreadable nor refused by a full pool.
    fn may_ask(&self, subset: u32) -> bool {
        !self.resident.contains_key(&subset)
            && !self.requested.contains(&subset)
            && !self.unreadable.contains(&subset)
            && !self.refused.contains(&subset)
    }

    /// Takes the farthest merged subsets off the GPU while their bytes are over the cap: after
    /// the cap went down.
    fn pay_cap_debt(&mut self, catalog: &Catalog, eye: [f32; 3]) {
        if self.merged_bytes <= self.merged_cap {
            return;
        }
        let mut on_gpu: Vec<(f32, u32)> = self
            .resident
            .keys()
            .filter(|subset| catalog.merged_place.contains_key(subset))
            .map(|subset| (self.distance_here(catalog, *subset, eye), *subset))
            .collect();
        on_gpu.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let (before, mut count) = (self.merged_bytes, 0);
        for (_, subset) in on_gpu {
            if self.merged_bytes <= self.merged_cap {
                break;
            }
            if let Some(resident) = self.take_off(subset) {
                self.merged_bytes -= resident.bytes;
                self.evicted += 1;
                count += 1;
            }
        }
        if count > 0 {
            println!(
                "{}",
                memory_event(
                    &self.stamp(),
                    "taken off for the lower cap",
                    count,
                    before,
                    self.merged_bytes,
                    &bytes_limit("the cap", self.merged_cap)
                )
            );
        }
    }

    /// Asks the reader thread for the merged subsets that the draws want, the nearest first,
    /// while the merged bytes on the GPU and asked for stay under the cap. A merged subset on
    /// the GPU that is further from the camera than the one asked for goes to make room; when
    /// there is none, the rest wait until the camera comes nearer.
    fn admit_merged(&mut self, catalog: &Catalog, eye: [f32; 3]) {
        self.pay_cap_debt(catalog, eye);
        if self.wanted.is_empty() {
            return;
        }
        if self.requests.is_none() {
            self.wanted.clear();
            return;
        }
        let distance = |subset: u32| flat_distance(&catalog.instances[catalog.merged_place[&subset] as usize], eye);
        let mut pending = std::mem::take(&mut self.wanted);
        let mut wanted: Vec<(f32, u32, u64)> = pending
            .drain(..)
            .filter(|subset| self.may_ask(*subset))
            .map(|subset| (distance(subset), subset, catalog.subsets[subset as usize].bytes()))
            .collect();
        self.wanted = pending;
        wanted.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        wanted.dedup_by_key(|w| w.1);
        let asked: u64 = self
            .requested
            .iter()
            .filter(|subset| catalog.merged_place.contains_key(subset))
            .map(|subset| catalog.subsets[*subset as usize].bytes())
            .sum();
        let used = self.merged_bytes + asked;
        let (admit, evict, waiting) = if used + wanted.iter().map(|w| w.2).sum::<u64>() <= self.merged_cap {
            (wanted.iter().map(|w| w.1).collect(), Vec::new(), false)
        } else {
            let on_gpu = self
                .resident
                .iter()
                .filter(|(subset, _)| catalog.merged_place.contains_key(subset))
                .map(|(subset, resident)| (self.distance_here(catalog, *subset, eye), *subset, resident.bytes))
                .collect();
            plan_merged(&wanted, on_gpu, used, self.merged_cap)
        };
        let (before, mut count) = (self.merged_bytes, 0);
        for subset in evict {
            if let Some(resident) = self.take_off(subset) {
                self.merged_bytes -= resident.bytes;
                self.evicted += 1;
                count += 1;
            }
        }
        if count > 0 {
            println!(
                "{}",
                memory_event(
                    &self.stamp(),
                    "taken off for nearer ones",
                    count,
                    before,
                    self.merged_bytes,
                    &bytes_limit("the cap", self.merged_cap)
                )
            );
        }
        self.cap_waiting = waiting && admit.is_empty();
        for subset in admit {
            self.ask(subset);
        }
        self.capped_frames += waiting as u64;
    }

    /// The answer of the loader thread, once it is there. A loader thread that ended without
    /// an answer (a panic) is a failed load, not a load still to come: the statics are off,
    /// and their load no longer counts for the watchdog ([`Statics::loading`]).
    fn take_catalog(&mut self) -> Option<Result<Loaded, CatalogError>> {
        let receiver = self.loading.as_ref()?;
        let answer = if self.synchronous {
            receiver.recv().map_err(|_| TryRecvError::Disconnected)
        } else {
            receiver.try_recv()
        };
        match answer {
            Ok(result) => {
                self.loading = None;
                Some(result)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                println!("distant statics: off: the loader thread ended without an answer");
                self.loading = None;
                self.failed = true;
                None
            }
        }
    }

    /// Takes the catalog when the loader thread is done, has its GPU objects made on a thread, and
    /// takes these when they are there. Once a frame in any cell
    /// ([`DistantLand::frame`](super::DistantLand)), in the frames of the main menu, and in the
    /// statics' own frame work and wait; a call after the objects are taken does nothing. Needs the
    /// view layout of [`Statics::set_views`] first.
    pub fn finish_load(&mut self, scene: &SceneView) {
        self.start_making(scene);
        self.take_made(scene);
        if self.gpu.is_some() {
            self.apply_layer();
        }
    }

    /// Starts the making of the GPU objects when the catalog is there: 0.7 s of textures and
    /// pipelines on the owner's laptop, during which the frames go on. A replay makes them at once.
    fn start_making(&mut self, scene: &SceneView) {
        let Some(view_layout) = self.view_layout.clone() else { return };
        let Some(result) = self.take_catalog() else { return };
        let loaded = match result {
            Ok(loaded) => loaded,
            Err(CatalogError::Missing(problem)) => {
                println!("distant statics: not there: {problem}");
                self.failed = true;
                return;
            }
            Err(CatalogError::Rejected(problem)) => {
                println!("distant statics: rejected: {problem}");
                self.failed = true;
                self.rejected = Some(problem);
                return;
            }
        };
        let catalog = loaded.catalog.clone();
        self.select_cap(scene.device);
        println!(
            "distant statics: {} subsets ({} of water, {} dry spaces), {} places in the exterior and {} interior cells, {} grass places, {} textures in {} pools; {:.0} MB ordinary, {:.0} MB merged",
            catalog.subsets.len(),
            catalog.subsets.iter().filter(|s| matches!(s.water, 1 | 2)).count(),
            catalog.subsets.iter().filter(|s| s.water == 3).count(),
            catalog.instances.len(),
            catalog.worlds.len() - 1,
            catalog.grass.len(),
            catalog.textures.len(),
            catalog.pool_textures.len(),
            catalog.ordinary_bytes as f64 / 1e6,
            catalog.merged_bytes as f64 / 1e6
        );
        // The interior cells with a world space, for a test that needs one: the first 12.
        let mut interiors: Vec<&[u8]> = catalog
            .worlds
            .keys()
            .map(|name| name.as_slice())
            .filter(|name| !name.is_empty())
            .collect();
        interiors.sort();
        if !interiors.is_empty() {
            let shown = 12;
            let names: Vec<String> = interiors
                .iter()
                .take(shown)
                .map(|name| String::from_utf8_lossy(name).into_owned())
                .collect();
            println!(
                "distant statics: interior cells with statics: {}{}",
                names.join("; "),
                if interiors.len() > shown { "; ..." } else { "" }
            );
        }
        self.device = Some(scene.device.clone());
        self.queue = Some(scene.queue.clone());
        let target = Target::of(scene);
        let alpha_to_coverage = self.alpha_to_coverage;
        if self.synchronous {
            let gpu = super::timed("the distant statics' GPU objects", || {
                make_gpu(&target, &loaded, &view_layout, alpha_to_coverage, &self.core_mods)
            });
            self.take_on(catalog, gpu);
            return;
        }
        let core_mods = self.core_mods.clone();
        let (sender, made) = channel();
        let thread = thread::spawn(move || {
            let started = Instant::now();
            let gpu = make_gpu(&target, &loaded, &view_layout, alpha_to_coverage, &core_mods);
            println!(
                "distant statics: the GPU objects made on a thread in {:.3} s",
                started.elapsed().as_secs_f64()
            );
            let _ = sender.send(gpu);
        });
        self.making = Some(Making {
            catalog,
            made,
            thread: Some(thread),
            is_old: false,
        });
    }

    /// Takes the GPU objects from their thread when they are there. A thread that ended without
    /// them (a panic) is a failed load, as in [`Statics::take_catalog`].
    fn take_made(&mut self, scene: &SceneView) {
        let Some(making) = self.making.as_ref() else { return };
        let made = match making.made.try_recv() {
            Ok(gpu) => Some(gpu),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        let (catalog, is_old) = (making.catalog.clone(), making.is_old);
        self.making = None;
        let Some(gpu) = made else {
            println!("distant statics: off: the thread of the GPU objects ended without them");
            self.failed = true;
            return;
        };
        self.change = Some(MAKING);
        self.take_on(catalog, gpu);
        if is_old {
            self.reload_pipelines(scene);
        }
    }

    /// The catalog and its GPU objects are there: the statics can stream and draw from now.
    fn take_on(&mut self, catalog: Arc<Catalog>, gpu: Gpu) {
        self.gpu = Some(gpu);
        let (request_sender, request_receiver) = channel();
        let (arrival_sender, arrival_receiver) = channel();
        let request_receiver = Arc::new(Mutex::new(request_receiver));
        for _ in 0..READERS {
            let (folder, subsets) = (catalog.folder.clone(), catalog.subsets.clone());
            let (requests, arrivals) = (request_receiver.clone(), arrival_sender.clone());
            thread::spawn(move || reader(folder, subsets, requests, arrivals));
        }
        self.requests = Some(request_sender);
        self.arrivals = Some(arrival_receiver);
        // Without a layer too: what the other states of the switches show is hidden then.
        self.layer_waits |= !catalog.switches.is_empty();
        self.catalog = Some(catalog);
        self.grass_kept = GrassKept::default();
        // A record of the groups that came before the catalog.
        self.apply_groups();
        // All ordinary subsets that a place of the world space uses go to the GPU now.
        self.request_world();
        self.find_here();
    }

    /// The first change of the distant statics since the last call: subsets that came from the
    /// reader thread, or pools reserved for the subsets of a world space. The frame of the
    /// change has new content, as a frame with a new record has: it can make buffers.
    ///
    /// Each frame beside a thread that makes GPU objects is such a frame too: the count of the objects
    /// is one for all threads.
    pub fn take_change(&mut self) -> Option<&'static str> {
        self.change
            .take()
            .or(self.making.is_some().then_some(MAKING))
            .or(self.layer_work.is_some().then_some(layer::LAYER))
    }

    /// Makes the buffers of the subsets that the reader thread has ready, for a part of a frame.
    fn take_arrivals(&mut self, device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue, eye: [f32; 3]) {
        // Taken out for the loop, which can ask again.
        let Some(arrivals) = self.arrivals.take() else { return };
        let (most, most_bytes) = match self.prefetch_until {
            Some(_) => (usize::MAX, WAIT_BYTES_IN_SUBMIT),
            None => (ARRIVALS_IN_FRAME, ARRIVAL_BYTES_IN_FRAME),
        };
        let (mut count, mut bytes) = (0, 0);
        // The places of the merged subsets that arrived in play, counted after the loop.
        let mut in_play = Vec::new();
        let mut reader_ended = false;
        while self.synchronous || (count < most && bytes < most_bytes) {
            // Synchronous: all that was asked for comes now; every request is answered, so
            // the limit of time covers a dead reader thread only.
            let arrival = if self.synchronous {
                if self.requested.is_empty() {
                    break;
                }
                arrivals.recv_timeout(Duration::from_secs(5)).ok()
            } else if let Some(until) = self.prefetch_until {
                if self.requested.is_empty() {
                    break;
                }
                match arrivals.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    Ok(arrival) => Some(arrival),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => {
                        reader_ended = true;
                        None
                    }
                }
            } else {
                match arrivals.try_recv() {
                    Ok(arrival) => Some(arrival),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => {
                        reader_ended = true;
                        None
                    }
                }
            };
            let Some(arrival) = arrival else {
                if self.synchronous {
                    println!("distant statics: {} subsets did not come in time", self.requested.len());
                    self.requested.clear();
                }
                break;
            };
            // The camera can be far away again.
            if !self.requested.remove(&arrival.subset) {
                continue;
            }
            self.change.get_or_insert(ARRIVAL);
            if arrival.without != self.layer_applied.members_of(arrival.subset) {
                // Read for the layer before this one.
                self.ask(arrival.subset);
                continue;
            }
            // The subset can be there from an older layer.
            let replaced = self.take_off(arrival.subset);
            let Some(catalog) = self.catalog.as_ref() else { continue };
            let s = &catalog.subsets[arrival.subset as usize];
            // A subset with no triangles would be asked for again each frame: it goes with
            // the unreadable ones.
            if arrival.unreadable || arrival.indexes.is_empty() {
                if self.unreadable.is_empty() {
                    println!(
                        "distant statics: subset {} {} statics/static_meshes_{:03}; such a subset is not drawn and not asked for again (the count is in the summary)",
                        arrival.subset,
                        if arrival.unreadable {
                            "cannot be read from"
                        } else {
                            "has no triangles in"
                        },
                        s.shard
                    );
                }
                self.unreadable.insert(arrival.subset);
                continue;
            }
            let size = (arrival.vertices.len() + arrival.indexes.len()) as u64;
            let geometry = if s.pooled() {
                let Some(gpu) = self.gpu.as_mut() else { continue };
                let Some(slot) = gpu.pools.put(device, queue, s.texture, &arrival.vertices, &arrival.indexes) else {
                    if !self.pool_full {
                        self.pool_full = true;
                        println!(
                            "distant statics: {}: the pool of a texture cannot grow for a subset of {size} bytes (no memory, or the largest buffer); it is not drawn until a slot of the pool goes free",
                            self.stamp()
                        );
                    }
                    self.refused.insert(arrival.subset);
                    self.refused_count += 1;
                    continue;
                };
                if let Some(culling) = gpu.culling.as_ref() {
                    let entry = cull::Subset {
                        first_index: slot.first_index,
                        base_vertex: slot.base_vertex,
                        faces: arrival.faces,
                        resident: 1,
                        _pad: [0; 2],
                    };
                    queue.write_buffer(
                        &culling.subsets,
                        arrival.subset as u64 * size_of::<cull::Subset>() as u64,
                        bytemuck::bytes_of(&entry),
                    );
                }
                Geometry::Pool(slot)
            } else {
                let vertices = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("distant static, vertices"),
                    contents: &arrival.vertices,
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let indexes = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("distant static, indexes"),
                    contents: &arrival.indexes,
                    usage: wgpu::BufferUsages::INDEX,
                });
                Geometry::Own { vertices, indexes }
            };
            if s.grass {
                self.grass_arrived += 1;
                self.grass_bent += arrival.bent as u64;
            }
            let wanted_at = self.clock.elapsed().as_secs_f32();
            self.resident.insert(
                arrival.subset,
                Resident {
                    geometry,
                    faces: arrival.faces,
                    bytes: size,
                    wanted_at,
                    bent: arrival.bent,
                    without: arrival.without,
                },
            );
            self.resident_bytes += size;
            self.most_bytes = self.most_bytes.max(self.resident_bytes);
            let again = !self.ever_arrived.insert(arrival.subset);
            if let Some(wait) = self.wait.as_mut() {
                wait.arrived += 1;
                wait.arrived_bytes += size;
                wait.again += again as u32;
            }
            if let Some(&index) = self
                .catalog
                .as_ref()
                .and_then(|catalog| catalog.merged_place.get(&arrival.subset))
            {
                self.merged_bytes += size;
                self.merged_bytes -= replaced.as_ref().map_or(0, |old| old.bytes);
                self.most_merged = self.most_merged.max(self.merged_bytes);
                if self.prefetch_until.is_none() && replaced.is_none() {
                    in_play.push(index);
                    self.play_again += again as u64;
                }
            }
            count += 1;
            bytes += size as usize;
        }
        self.arrivals = Some(arrivals);
        for index in in_play {
            self.count_arrival(index, eye);
        }
        if reader_ended {
            self.reader_ended();
        }
    }

    /// Counts a merged subset that arrived in a world frame by the distance of its place, in
    /// play or in an open wait: inside the draw distance it came late, and past the handoff
    /// the view shows it late.
    fn count_arrival(&mut self, index: u32, eye: [f32; 3]) {
        let Some(catalog) = self.catalog.as_ref() else { return };
        let instance = &catalog.instances[index as usize];
        let flat = flat_distance(instance, eye);
        let in_view = self
            .view_planes
            .is_some_and(|planes| sphere_in(&planes, instance.center, instance.radius));
        let gone_before = self.game_range - HANDOFF - HANDOFF_BAND - HANDOFF_CULL;
        let past_handoff = flat + instance.radius >= gone_before;
        let counts = if self.waiting { &mut self.waited } else { &mut self.play };
        counts.add(flat - instance.radius, in_view, past_handoff, self.settings.draw_distance);
    }

    /// The least level of detail of the casters of the last cascade of the shadow map, from the
    /// tunable `shadow.far_level` in each frame: 0 the level of the range, 2 the coarsest.
    pub fn set_far_level(&mut self, level: u32) {
        self.far_level = level.min(2);
    }

    /// The loaded cells of the frame ([`LoadedCells`]), before the cull of its sets.
    pub fn set_loaded_cells(&mut self, loaded: LoadedCells) {
        self.loaded = loaded;
    }

    /// A wait for the statics is open: the merged subsets that arrive in it are counted apart
    /// from the arrivals in play.
    pub fn set_waiting(&mut self, waiting: bool) {
        self.waiting = waiting;
    }

    /// The margin of the requested ring, in whole cells beyond the draw distance (the tunable
    /// `statics.margin`), from 0 to [`RING_MARGIN_MOST`].
    pub fn set_margin(&mut self, cells: f32) {
        self.margin_cells = cells.round().clamp(0.0, RING_MARGIN_MOST);
    }

    /// The requested ring: a merged subset within this distance of the camera is asked for
    /// (`want_near`, `far_water`), and the trim of "auto" and "all" keeps it
    /// (`trim_resident`). "near" drops a subset one cell beyond it.
    fn ring(&self) -> f32 {
        self.settings.draw_distance + self.margin_cells * CELL
    }

    /// The statics and the grass on or off, from the settings record of MGE XE. A kind
    /// that the settings had off at the start is not in the catalog, and stays off. Statics
    /// that are off are not in the shadow map either.
    pub fn set_enabled(&mut self, statics: bool, grass: bool) {
        self.settings.statics = statics;
        self.settings.grass = grass;
    }

    /// The draw distance and the ends of the three tiers, in units, from the settings
    /// record of MGE XE; [`None`] keeps an end. The draw of a frame reads them, as the
    /// Direct3D 9 path reads them in each frame. The tier of a place stays the one of the
    /// load (the sizes of the tiers are for the load only).
    pub fn set_distances(&mut self, draw_distance: f32, band_ends: [Option<f32>; 3]) {
        self.settings.draw_distance = draw_distance;
        for (end, new) in self.settings.band_ends.iter_mut().zip(band_ends) {
            if let Some(new) = new {
                *end = new;
            }
        }
    }

    /// The view groups for the draws of this frame, one for each set (`view::MAIN` and the
    /// others have the numbers of the sets).
    pub fn set_views(&mut self, views: &super::view::ViewBinding) {
        if self.view_layout.is_none() {
            self.view_layout = Some(views.layout.clone());
        }
        self.view_groups.clear();
        self.view_groups.extend_from_slice(views.groups());
    }

    /// Takes the view groups of the set `set` of the views of their own from `views`, after
    /// [`ViewBinding::ensure_set`](super::view::ViewBinding::ensure_set) made them. The groups
    /// of the frame come with [`set_views`](Self::set_views); a set made later in the frame
    /// comes here.
    pub fn set_view_set(&mut self, views: &super::view::ViewBinding, set: usize) {
        for number in [super::view::tier(set), super::view::tier_game(set)] {
            if self.view_groups.len() <= number {
                self.view_groups.resize_with(number + 1, || None);
            }
            self.view_groups[number] = views.group(number).cloned();
        }
    }

    /// Tells the statics how many of the sets of the views of their own are places (the rest
    /// are spares), for the names of the report.
    pub fn set_places(&mut self, places: usize) {
        self.tier_places = places;
    }

    /// The name of the set `set` in the report.
    fn set_name(&self, set: usize) -> String {
        match set.checked_sub(FIXED_SETS) {
            None => SET_NAMES[set].to_string(),
            Some(k) if k < self.tier_places => format!("view of its own {}", k + 1),
            Some(k) => format!("spare {}", k + 1 - self.tier_places),
        }
    }

    /// The bytes that the cull buffers of the set `set` of the views of their own would take
    /// now, 0 when they exist or the statics cannot draw (no GPU culling, no world space).
    pub fn view_set_bytes_needed(&self, set: usize) -> u64 {
        let (Some(gpu), Some(catalog)) = (self.gpu.as_ref(), self.catalog.as_ref()) else {
            return 0;
        };
        let Some(culling) = gpu.culling.as_ref() else { return 0 };
        match (culling.has_world(&self.world), culling.has_set(tier_set(set))) {
            (true, true) => 0,
            (true, false) => culling.next_set_bytes(),
            // The list of the world space is not made yet: all the places of the catalog are
            // an upper bound of its length.
            (false, _) => cull::set_bytes(catalog.instances.len() as u32, catalog.pool_textures.len()),
        }
    }

    /// The bytes of the statics sets of the views of their own that exist: the cull buffers and
    /// the grass sets.
    pub fn views_bytes(&self) -> u64 {
        let Some(gpu) = self.gpu.as_ref() else { return 0 };
        gpu.culling.as_ref().map_or(0, cull::Culling::views_bytes)
            + gpu.grass_sets.iter().chain([&gpu.far_grass]).flatten().count() as u64 * GRASS_SET_BYTES
    }

    /// The frees of the parts of a set so far, counted by the freeing calls themselves.
    #[cfg(test)]
    pub fn releases(&self) -> ReleaseCounts {
        self.releases
    }

    /// Frees the statics set `k` of the views of their own: the uniforms and the group of group 1,
    /// and the cull buffers.
    pub fn release_view_set(&mut self, k: usize) {
        #[cfg(test)]
        {
            self.releases.view_set += 1;
        }
        let statics_set = tier_set(k);
        if let Some(gpu) = self.gpu.as_mut() {
            if let Some(buffers) = gpu.sets.get_mut(statics_set) {
                *buffers = None;
            }
            if let Some(culling) = gpu.culling.as_mut() {
                culling.release_set(statics_set);
            }
        }
        if let Some(prepared) = self.prepared.get_mut(statics_set) {
            *prepared = false;
        }
    }

    /// Forgets the two view groups of the set `k` of the views of their own, which the view
    /// binding freed ([`ViewBinding::release_set`](super::view::ViewBinding::release_set)).
    pub fn release_view_groups(&mut self, k: usize) {
        #[cfg(test)]
        {
            self.releases.view_groups += 1;
        }
        for number in [super::view::tier(k), super::view::tier_game(k)] {
            if let Some(group) = self.view_groups.get_mut(number) {
                *group = None;
            }
        }
    }

    /// Chooses the places of the sets of a frame on the GPU, in one command buffer before the
    /// passes that draw them, and does the work of the frame for the statics once: the main
    /// view first. A set chosen here is only drawn by `draw`; a set that is not here is chosen
    /// in its `draw`, as without this call.
    ///
    /// Answers why the cull did not run.
    pub fn prepare(&mut self, scene: &SceneView, sets: &[CullSet]) -> Result<(), Skip> {
        self.frame = scene.frame;
        self.prepared.fill(false);
        let first = sets.first().ok_or("no set to cull")?;
        if self.failed {
            return Err(FAILED);
        }
        if !self.settings.statics {
            return Err(OFF);
        }
        if first.set == 0 {
            self.view_planes = Some(first.planes);
        }
        let started = Instant::now();
        self.game_range = first.eye[3];
        let culled = self
            .frame_work(scene, [first.eye[0], first.eye[1], first.eye[2]], true)
            .and_then(|()| {
                let catalog = self.catalog.clone();
                match (catalog, self.gpu.as_mut()) {
                    (None, _) => Err(NO_CATALOG),
                    (_, None) => Err(NO_GPU),
                    (Some(catalog), Some(gpu)) => match (gpu.culling.as_mut(), catalog.worlds.get(&self.world)) {
                        (None, _) => Err("no GPU cull"),
                        (_, None) => Err(NO_WORLD),
                        (Some(culling), Some(world)) => {
                            if !culling.has_world(&self.world) {
                                culling.set_world(scene.device, &self.world, &world_places(&catalog, world));
                            }
                            Ok(())
                        }
                    },
                }
            })
            .map(|()| {
                self.cull_sets(
                    scene,
                    "distant statics, cull",
                    "distant statics: the GPU cull of all sets",
                    sets,
                );
                for cull_set in sets {
                    mark_prepared(&mut self.prepared, cull_set.set);
                    count_culled(&mut self.culled_sets, cull_set.set);
                }
            });
        self.prepare_calls += 1;
        self.prepare_seconds += started.elapsed().as_secs_f64();
        culled
    }

    /// Chooses the places of one view of its own on the GPU (`cull_set.set` from [`tier_set`]),
    /// in a command buffer of its own before the commands of the frame. It does no work of the
    /// frame (the arrivals, the residency, the budget): that is the main view's, and keyed to
    /// its eye, so a view far from the main eye draws only the subsets that are resident for
    /// that eye. The report line of the set counts these places as "not on the GPU". The buffers
    /// of the set are made by [`ensure_view_set`](Self::ensure_view_set) first. Answers why the
    /// statics cannot draw the set (off, failed, not a set of a view, no view group, no GPU
    /// state, no buffers of the set, no GPU culling of it).
    pub fn prepare_view(&mut self, scene: &SceneView, cull_set: &CullSet) -> Result<(), Skip> {
        if self.failed {
            return Err(FAILED);
        }
        if !self.settings.statics {
            return Err(OFF);
        }
        if cull_set.set < tier_set(0) {
            return Err("not a set of a view of its own");
        }
        // The view groups come with the main view's call, and the group of a set with its first
        // call (`set_view_set`); before them the draw has no group 0.
        group_of(&self.view_groups, cull_set.set).ok_or("no view group of the set")?;
        let gpu = self.gpu.as_mut().ok_or(NO_GPU)?;
        gpu.sets
            .get(cull_set.set)
            .and_then(Option::as_ref)
            .ok_or("no buffers of the set")?;
        let culling = gpu.culling.as_mut().ok_or("no GPU cull")?;
        if !culling.has_set(cull_set.set) {
            return Err("no GPU cull of the set");
        }
        self.cull_sets(
            scene,
            "distant statics, cull of a view of its own",
            "distant statics: the GPU cull of a view of its own",
            std::slice::from_ref(cull_set),
        );
        mark_prepared(&mut self.prepared, cull_set.set);
        count_culled(&mut self.culled_sets, cull_set.set);
        Ok(())
    }

    /// Puts the GPU cull of `cull_set` into `encoder` (for [`prepare`](Self::prepare),
    /// [`prepare_view`](Self::prepare_view) and a set that `draw` chooses itself): its values
    /// ([`cull_values`]) with the settings, the least level of the set and its rule of the
    /// loaded cells. Nothing without the GPU cull.
    fn encode_set(&self, scene: &SceneView, encoder: &mut wgpu::CommandEncoder, cull_set: &CullSet) {
        let Some(culling) = self.gpu.as_ref().and_then(|gpu| gpu.culling.as_ref()) else {
            return;
        };
        let values = cull_values(
            &self.settings,
            cull_set.planes,
            cull_set.eye,
            cull_set.fog_end,
            least_level(cull_set.set, self.far_level),
            self.loaded.for_set(cull_set.set),
        );
        culling.encode(scene.queue, encoder, cull_set.set, &values);
    }

    /// Puts the GPU cull of `sets` ([`encode_set`](Self::encode_set)) into a command buffer of
    /// its own, `label` with the time stamp `name`, that goes to the GPU before the commands of
    /// the frame that draw the sets.
    fn cull_sets(&self, scene: &SceneView, label: &str, name: &'static str, sets: &[CullSet]) {
        let mut encoder = scene
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(label) });
        let at = scene
            .commands
            .stamps()
            .begin(&mut encoder, name, nirender_wgpu::stamps::StampKind::Before);
        for cull_set in sets {
            self.encode_set(scene, &mut encoder, cull_set);
        }
        scene.commands.stamps().end(&mut encoder, at);
        scene.commands.defer(encoder.finish());
    }

    /// Makes what the statics need for the set `k` of the views of their own (its statics set is
    /// [`tier_set`]`(k)`): the list of the places of the world space when it is not there, the
    /// cull buffers, and the uniforms and the group of group 1. Returns the bytes of the cull
    /// buffers that this call made, or `None` when the statics cannot draw the set (off, failed,
    /// no catalog, no world space, no GPU culling). The caller makes it inside an out-of-memory
    /// scope and after the size rule (see [`view_set_bytes_needed`](Self::view_set_bytes_needed)).
    pub fn ensure_view_set(&mut self, device: &wgpu::Device, k: usize) -> Option<u64> {
        if self.failed || !self.settings.statics {
            return None;
        }
        let set = tier_set(k);
        let catalog = self.catalog.clone()?;
        let world = catalog.worlds.get(&self.world)?;
        let gpu = self.gpu.as_mut()?;
        let culling = gpu.culling.as_mut()?;
        if !culling.has_world(&self.world) {
            culling.set_world(device, &self.world, &world_places(&catalog, world));
        }
        let made = culling.ensure_set(device, set);
        if gpu.sets.len() <= set {
            gpu.sets.resize_with(set + 1, || None);
        }
        if gpu.sets[set].is_none() {
            gpu.sets[set] = Some(gpu.make_buffer_set(device));
        }
        Some(made)
    }

    /// Draws the statics of the frame into the pass. Returns the number of draws (0: nothing in
    /// view), or why the set was not drawn.
    pub fn draw(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        frame: &Frame,
        set: usize,
    ) -> Result<u32, Skip> {
        let started = Instant::now();
        let draws = self.draw_timed(scene, pass, frame, set);
        if self.set_stats.len() <= set {
            self.set_stats.resize(set + 1, SetStats::default());
        }
        let stats = &mut self.set_stats[set];
        stats.calls += 1;
        stats.seconds += started.elapsed().as_secs_f64();
        draws
    }

    /// The work of a frame before its draws: the load, the slots that are free again, the
    /// memory budget, the merged subsets that come and go, the arrivals. False when there is
    /// nothing to draw in the world space of the frame.
    /// The merged subsets near enough to `eye` come to the GPU: the ones that are not there
    /// and not asked for go into `wanted`.
    /// A merged subset on the GPU that is near enough is wanted now (`Resident::wanted_at`).
    /// With "all", every merged subset of the world space is wanted once, when they fit
    /// under the high mark.
    fn want_near(&mut self, catalog: &Catalog, eye: [f32; 3]) {
        let Some(world) = catalog.worlds.get(&self.world) else {
            return;
        };
        let admit = self.ring();
        let now = self.clock.elapsed().as_secs_f32();
        let all = self.residency == StaticsResidency::All && self.all_world.as_deref() != Some(self.world.as_slice());
        if all {
            self.all_world = Some(self.world.clone());
            let bytes: u64 = world
                .merged
                .iter()
                .map(|&index| catalog.subsets[catalog.instances[index as usize].subset as usize].bytes())
                .sum();
            let high = self.high_mark();
            if bytes <= high {
                println!(
                    "distant statics: residency all: the {:.0} MB of merged subsets of the world space fit under the high mark of {:.0} MB; all are asked for",
                    bytes as f64 / 1e6,
                    high as f64 / 1e6
                );
            } else {
                println!(
                    "distant statics: residency all: the {:.0} MB of merged subsets of the world space do not fit under the high mark of {:.0} MB; as auto",
                    bytes as f64 / 1e6,
                    high as f64 / 1e6
                );
            }
            if bytes <= high {
                // The pools grow once to hold them all, not in doublings (with doublings
                // 3175 MB of subsets took 4720 MB of pools, records entry 164).
                let mut room: HashMap<u32, (u32, u32)> = HashMap::new();
                for &index in &world.merged {
                    let instance = &catalog.instances[index as usize];
                    if !hidden(&self.shown, instance.group) && self.may_ask(instance.subset) {
                        self.wanted.push(instance.subset);
                        let s = &catalog.subsets[instance.subset as usize];
                        if s.pooled() {
                            let entry = room.entry(s.texture).or_default();
                            entry.0 += s.vertex_count;
                            entry.1 += (s.triangle_count * 3 + 1) & !1;
                        }
                    }
                }
                // The subsets asked for and not yet there take room in the same pools: the
                // ordinary subsets of the world space come in the same seconds.
                for &subset in &self.requested {
                    let s = &catalog.subsets[subset as usize];
                    if s.pooled() {
                        let entry = room.entry(s.texture).or_default();
                        entry.0 += s.vertex_count;
                        entry.1 += (s.triangle_count * 3 + 1) & !1;
                    }
                }
                if let (Some(gpu), Some(device), Some(queue)) =
                    (self.gpu.as_mut(), self.device.as_ref(), self.queue.as_ref())
                {
                    self.change.get_or_insert(POOLS_RESERVED);
                    for (texture, (vertices, indexes)) in room {
                        gpu.pools.reserve(device, queue, texture, vertices, indexes);
                    }
                }
            }
        }
        for &index in &world.merged {
            let instance = &catalog.instances[index as usize];
            if hidden(&self.shown, instance.group) || flat_distance(instance, eye) > admit + instance.radius {
                continue;
            }
            if let Some(resident) = self.resident.get_mut(&instance.subset) {
                resident.wanted_at = now;
            } else if self.may_ask(instance.subset) {
                self.wanted.push(instance.subset);
            }
        }
    }

    /// The frame and the time of a memory decision now ([`event_stamp`]).
    fn stamp(&self) -> String {
        event_stamp(self.frame, qpc())
    }

    /// The most bytes of merged subsets that stay on the GPU before the trim takes some off:
    /// `distant_land.statics_resident_mb`, or half of the first cap of the session; never over
    /// the cap as it is now (another program that takes memory lowers it).
    fn high_mark(&self) -> u64 {
        let mark = if self.resident_mark > 0 {
            self.resident_mark
        } else {
            self.first_cap / 2
        };
        mark.min(self.merged_cap)
    }

    /// With "auto" and "all": when the merged subsets on the GPU pass the high mark, the ones
    /// wanted least recently go (the farthest first among equals) down to the low mark. A
    /// subset wanted in the last minute or within the draw distance and one cell stays.
    fn trim_resident(&mut self, catalog: &Catalog, eye: [f32; 3]) {
        let high = self.high_mark();
        if self.merged_bytes <= high {
            return;
        }
        let low = high / 20 * LOW_MARK_TWENTIETHS;
        let now = self.clock.elapsed().as_secs_f32();
        let admit = self.ring();
        let candidates: Vec<(f32, f32, u32, u64)> = self
            .resident
            .iter()
            .filter_map(|(subset, resident)| {
                let instance = &catalog.instances[*catalog.merged_place.get(subset)? as usize];
                let distance = self.distance_here(catalog, *subset, eye);
                (now - resident.wanted_at > KEEP_SECONDS && distance > admit + instance.radius).then_some((
                    resident.wanted_at,
                    distance,
                    *subset,
                    resident.bytes,
                ))
            })
            .collect();
        let (before, mut count) = (self.merged_bytes, 0);
        for subset in pick_trim(candidates, self.merged_bytes, low) {
            if let Some(resident) = self.take_off(subset) {
                self.merged_bytes -= resident.bytes;
                self.trimmed += 1;
                count += 1;
            }
        }
        if count > 0 {
            println!(
                "{}",
                memory_event(
                    &self.stamp(),
                    "trimmed (wanted least recently)",
                    count,
                    before,
                    self.merged_bytes,
                    &bytes_limit("the high mark", high)
                )
            );
        }
    }

    /// The work of a frame with no world (a loading screen) for the place where the camera
    /// will be: the world space by its name (empty for the exterior) and the eye. The
    /// subsets near it are asked for and taken as in a frame, so a wait on the loading screen
    /// ends when they are there (`settled`).
    pub fn prefetch(&mut self, scene: &SceneView, world: &[u8], eye: [f32; 3]) {
        self.frame = scene.frame;
        // At the first load of a session the catalog comes in a frame with no world.
        self.finish_load(scene);
        if self.failed || !self.loaded() {
            return;
        }
        let wait = self.wait.get_or_insert_default();
        wait.frames += 1;
        self.set_world(world);
        let Some(catalog) = self.catalog.clone() else { return };
        // Wanted first, so that the first frame of the wait asks for all of the place.
        self.want_near(&catalog, eye);
        self.admit_merged(&catalog, eye);
        let started = Instant::now();
        let until = started + WAIT_WORK;
        self.prefetch_until = Some(until);
        loop {
            self.take_arrivals(scene.device, scene.queue, eye);
            if self.failed || self.requested.is_empty() || Instant::now() >= until {
                break;
            }
            // The bytes of one submit are taken: the GPU copies them while the next ones come.
            nirender_wgpu::gpu::submit(scene.queue, []);
        }
        let seconds = started.elapsed().as_secs_f64();
        if let Some(wait) = self.wait.as_mut() {
            wait.upload_seconds += seconds;
            wait.longest_upload = wait.longest_upload.max(seconds);
        }
        self.prefetch_until = None;
    }

    /// The work of the wait on the loading screen that ends, as a text for the log, and the
    /// start of the next one. None when no frame with no world came.
    pub fn take_wait(&mut self) -> Option<String> {
        let wait = self.wait.take()?;
        Some(format!(
            "{} frames with no world, the arrivals in them {:.1} ms (the longest frame {:.1} ms); {} subsets asked for ({:.1} MB), {} arrived ({:.1} MB), {} of them on the GPU before",
            wait.frames,
            wait.upload_seconds * 1000.0,
            wait.longest_upload * 1000.0,
            wait.asked,
            wait.asked_bytes as f64 / 1e6,
            wait.arrived,
            wait.arrived_bytes as f64 / 1e6,
            wait.again
        ))
    }

    /// The work of the frame for the statics. Answers why the statics cannot draw: no catalog, or
    /// no world space of the cell in it.
    fn frame_work(&mut self, scene: &SceneView, eye: [f32; 3], main: bool) -> Result<(), Skip> {
        self.frame = scene.frame;
        self.finish_load(scene);
        // The slots that went in the frame before are free: the draws that read them are done.
        if self.frame_ended {
            self.frame_ended = false;
            if let Some(gpu) = self.gpu.as_mut() {
                let freed = gpu.pools.next_frame();
                // Those pools have room again: the subsets they refused may be asked for.
                if let (false, Some(catalog)) = (freed.is_empty(), self.catalog.as_ref()) {
                    self.refused
                        .retain(|refused| !freed.contains(&catalog.subsets[*refused as usize].texture));
                }
            }
        }
        // The merged subsets that the draws before wanted are asked for before the arrivals
        // are taken: a subset that the shadow map wants comes in time for the main view of the
        // same frame. The budget is sampled once in a frame, with the main view.
        if let Some(catalog) = self.catalog.clone() {
            if main {
                self.sample_budget(scene.device);
            }
            self.admit_merged(&catalog, eye);
        }
        self.take_arrivals(scene.device, scene.queue, eye);
        let catalog = self.catalog.clone().ok_or(NO_CATALOG)?;
        if !catalog.worlds.contains_key(&self.world) {
            return Err(NO_WORLD);
        }
        self.want_near(&catalog, eye);
        let retain = self.ring() + CELL;
        // With "auto" and "all" the merged subsets stay until the high mark (`trim_resident`).
        if self.frames % 30 == 0 && self.residency != StaticsResidency::Near {
            self.trim_resident(&catalog, eye);
        }
        // With "near" the merged subsets that are too far go away. The check is for all of
        // them, because the camera can go a long way in one frame.
        if self.frames % 30 == 0 && self.residency == StaticsResidency::Near {
            let far: Vec<u32> = self
                .resident
                .keys()
                .copied()
                .filter(|subset| {
                    catalog.merged_place.get(subset).is_some_and(|index| {
                        let instance = &catalog.instances[*index as usize];
                        flat_distance(instance, eye) > retain + instance.radius
                    })
                })
                .collect();
            let (before, mut count) = (self.merged_bytes, 0);
            for subset in far {
                if let Some(resident) = self.take_off(subset) {
                    self.merged_bytes -= resident.bytes;
                    count += 1;
                }
            }
            if count > 0 {
                let limit = format!("farther than {retain:.0} units and the subset's radius");
                println!(
                    "{}",
                    memory_event(&self.stamp(), "taken off, too far", count, before, self.merged_bytes, &limit)
                );
            }
        }
        self.frames += 1;
        if main {
            self.frame_ended = true;
        }
        Ok(())
    }

    /// Binds what the draws of a set read: its pipeline, its uniforms and the places. Gives false
    /// when the set has no uniforms (a set of the views of their own that is not made): nothing
    /// is bound then.
    fn bind_set(
        gpu: &Gpu,
        view_group: Option<&wgpu::BindGroup>,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        frame: &Frame,
        set: usize,
    ) -> bool {
        let Some(buffers) = gpu.sets.get(set).and_then(Option::as_ref) else {
            return false;
        };
        if let Some(view_group) = view_group {
            pass.set_bind_group(0, view_group, &[]);
        }
        scene
            .queue
            .write_buffer(&buffers.uniforms, 0, bytemuck::bytes_of(&uniforms_of(frame)));
        // Lines when the game draws in wireframe (see `SceneView::wireframe`), as MGE XE on
        // Direct3D 9 draws with the fill mode the engine left; the shadow map stays filled.
        // A pass with another count of samples than the main view's (a rendered texture) has the
        // pipeline for one sample, filled: the lines pipeline has the samples of the frame.
        let own_samples = scene.samples != gpu.samples;
        let (fill, lines) = match set {
            1 => (&gpu.pipelines.mirror, &gpu.pipelines.mirror_lines),
            _ if own_samples => (&gpu.pipelines.picture, &None),
            _ => (&gpu.pipelines.fill, &gpu.pipelines.lines),
        };
        let shadow = SHADOW_SETS.contains(&set);
        pass.set_pipeline(if shadow {
            &gpu.shadow_pipeline
        } else if scene.wireframe {
            lines.as_ref().unwrap_or(fill)
        } else {
            fill
        });
        pass.set_bind_group(1, &buffers.group, &[]);
        pass.set_vertex_buffer(1, gpu.instances.slice(..));
        true
    }

    /// The indirect draws of a set that the GPU chose.
    fn draw_chosen(
        gpu: &Gpu,
        view_group: Option<&wgpu::BindGroup>,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        frame: &Frame,
        set: usize,
    ) -> u32 {
        let Some(culling) = gpu.culling.as_ref() else { return 0 };
        if !Self::bind_set(gpu, view_group, scene, pass, frame, set) {
            return 0;
        }
        let (pools, textures) = (&gpu.pools, &gpu.textures);
        culling.draw(set, pass, |pass, texture| {
            let Some((vertices, indexes)) = pools.buffers(texture) else {
                return false;
            };
            pass.set_bind_group(2, &textures[texture as usize], &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indexes.slice(..), wgpu::IndexFormat::Uint16);
            true
        })
    }

    fn draw_timed(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        frame: &Frame,
        set: usize,
    ) -> Result<u32, Skip> {
        if self.failed {
            return Err(FAILED);
        }
        if !self.settings.statics {
            return Err(OFF);
        }
        // Chosen in `prepare`: only the draws.
        if self.prepared.get(set).copied().unwrap_or(false) {
            self.prepared[set] = false;
            let gpu = self.gpu.as_ref().ok_or(NO_GPU)?;
            return Ok(Self::draw_chosen(
                gpu,
                group_of(&self.view_groups, set),
                scene,
                pass,
                frame,
                set,
            ));
        }
        let eye = [frame.eye[0], frame.eye[1], frame.eye[2]];
        if set == 0 {
            self.view_planes = Some(frame.planes);
        }
        self.frame_work(scene, eye, set == 0)?;
        let catalog = self.catalog.clone().ok_or(NO_CATALOG)?;
        let world = catalog.worlds.get(&self.world).ok_or(NO_WORLD)?;
        let settings = self.settings;

        // The places chosen on the GPU, in a command buffer of this set, before the commands
        // of the frame that draw them.
        if let Some(culling) = self.gpu.as_mut().and_then(|gpu| gpu.culling.as_mut()) {
            if !culling.has_world(&self.world) {
                culling.set_world(scene.device, &self.world, &world_places(&catalog, world));
            }
            let name = match set {
                0 => "distant statics: the GPU cull of the view",
                1 => "distant statics: the GPU cull of the mirror",
                _ => "distant statics: the GPU cull of a shadow layer",
            };
            let cull_set = CullSet {
                set,
                planes: frame.planes,
                eye: frame.eye,
                fog_end: frame.fog_end,
            };
            self.cull_sets(scene, "distant statics, cull", name, &[cull_set]);
            let gpu = self.gpu.as_ref().ok_or(NO_GPU)?;
            return Ok(Self::draw_chosen(
                gpu,
                group_of(&self.view_groups, set),
                scene,
                pass,
                frame,
                set,
            ));
        }

        // The places chosen on the CPU.
        let least = least_level(set, self.far_level) as usize;
        let loaded = self.loaded.for_set(set);
        let gone_before = frame.eye[3] - HANDOFF - HANDOFF_BAND - HANDOFF_CULL;
        let admit = settings.draw_distance + CELL;
        self.draws.clear();
        let mut stats = SetStats::default();
        let reach = settings.band_ends[2].max(admit) + CELL;
        for (x, y) in cells_around(eye, reach) {
            let Some(list) = world.cells.get(&(x, y)) else { continue };
            for index in list {
                let instance = &catalog.instances[*index as usize];
                if hidden(&self.shown, instance.group) {
                    self.hidden_skipped += 1;
                    continue;
                }
                stats.visited += 1;
                let subset = &catalog.subsets[instance.subset as usize];
                let to = [
                    instance.center[0] - eye[0],
                    instance.center[1] - eye[1],
                    instance.center[2] - eye[2],
                ];
                let range = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
                let Some(resident) = self.resident.get(&instance.subset) else {
                    stats.waiting += 1;
                    continue;
                };
                // The band of the tier of the place, and the end of the fog.
                let band_end = settings.band_ends[instance.tier as usize].min(frame.fog_end);
                if range > band_end + instance.radius || range + instance.radius < gone_before {
                    stats.distance += 1;
                    continue;
                }
                if !sphere_in(&frame.planes, instance.center, instance.radius) {
                    stats.frustum += 1;
                    continue;
                }
                // The level of detail by the distance, raised to the set's least level
                // ([`raised_faces`]).
                let level = if range <= settings.band_ends[0] + instance.radius {
                    0
                } else if range <= settings.band_ends[1] + instance.radius {
                    1
                } else {
                    2
                };
                let faces = raised_faces(resident.faces, level, least);
                if faces != 0 && loaded.has([instance.world[12], instance.world[13]]) {
                    stats.loaded += 1;
                    stats.loaded_triangles += faces as u64;
                    continue;
                }
                if faces != 0 {
                    self.draws.push((subset.texture, instance.subset, *index, faces));
                    stats.triangles += faces as u64;
                }
            }
        }
        self.draws.sort_unstable();
        stats.drawn = self.draws.len() as u64;
        stats.runs = self
            .draws
            .iter()
            .zip(self.draws.iter().skip(1))
            .filter(|(a, b)| (a.0, a.1) != (b.0, b.1))
            .count() as u64
            + (!self.draws.is_empty()) as u64;
        if let Some(total) = self.set_stats.get_mut(set) {
            for (sum, add) in [
                (&mut total.visited, stats.visited),
                (&mut total.distance, stats.distance),
                (&mut total.frustum, stats.frustum),
                (&mut total.waiting, stats.waiting),
                (&mut total.drawn, stats.drawn),
                (&mut total.triangles, stats.triangles),
                (&mut total.runs, stats.runs),
                (&mut total.loaded, stats.loaded),
                (&mut total.loaded_triangles, stats.loaded_triangles),
            ] {
                *sum += add;
            }
        }
        if self.draws.is_empty() {
            return Ok(0);
        }
        let gpu = self.gpu.as_ref().ok_or(NO_GPU)?;
        if !Self::bind_set(gpu, group_of(&self.view_groups, set), scene, pass, frame, set) {
            return Err("no uniforms of the set (a set of a view that is not made)");
        }
        let mut texture = u32::MAX;
        for &(draw_texture, subset, instance, faces) in &self.draws {
            let Some(Resident {
                geometry: Geometry::Pool(slot),
                ..
            }) = self.resident.get(&subset)
            else {
                continue;
            };
            if draw_texture != texture {
                let Some((vertices, indexes)) = gpu.pools.buffers(draw_texture) else {
                    continue;
                };
                texture = draw_texture;
                pass.set_bind_group(2, &gpu.textures[texture as usize], &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indexes.slice(..), wgpu::IndexFormat::Uint16);
            }
            pass.draw_indexed(
                slot.first_index..slot.first_index + faces * 3,
                slot.base_vertex as i32,
                instance..instance + 1,
            );
        }
        self.drawn += self.draws.len() as u64;
        Ok(self.draws.len() as u32)
    }
}

/// The places of the statics of a world space for the culling on the GPU: texture and place,
/// sorted by texture, subset and place (the order of the draws of the CPU).
fn world_places(catalog: &Catalog, world: &World) -> Vec<(u32, u32)> {
    let places = world.cells.values().flatten();
    by_texture(
        &catalog.subsets,
        places.map(|&index| (index, catalog.instances[index as usize].subset)),
    )
}

/// The places (with their subset) sorted by texture, subset and place: each texture and place.
fn by_texture(subsets: &[Subset], places: impl Iterator<Item = (u32, u32)>) -> Vec<(u32, u32)> {
    let mut places: Vec<(u32, u32, u32)> = places
        .map(|(index, subset)| (subsets[subset as usize].texture, subset, index))
        .collect();
    places.sort_unstable();
    places.iter().map(|&(texture, _, index)| (texture, index)).collect()
}

/// The places for the choice on the GPU.
fn cull_places<'a>(instances: impl Iterator<Item = &'a Instance>) -> Vec<cull::Place> {
    let place = |instance: &Instance| cull::Place {
        center: instance.center,
        radius: instance.radius,
        subset: instance.subset,
        tier: instance.tier as u32,
        group: instance.group as u32,
        cell: packed_cell([instance.world[12], instance.world[13]]),
    };
    instances.map(place).collect()
}

/// The values of every place for the draws, once: the world matrix and the values of the subset. A
/// draw names its place by its first instance.
fn instance_buffer<'a>(
    device: &wgpu::Device,
    subsets: &[Subset],
    instances: impl Iterator<Item = &'a Instance>,
) -> wgpu::Buffer {
    let mut data: Vec<f32> = Vec::with_capacity(instances.size_hint().0.max(1) * 20);
    for instance in instances {
        let s = &subsets[instance.subset as usize];
        data.extend_from_slice(&instance.world);
        data.extend_from_slice(&[
            s.palette as f32,
            s.has_alpha as u32 as f32,
            s.animate_uv as u32 as f32,
            instance.subset as f32,
        ]);
    }
    if data.is_empty() {
        data.resize(20, 0.0);
    }
    device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("distant statics, the places"),
        contents: bytemuck::cast_slice(&data),
        usage: wgpu::BufferUsages::VERTEX,
    })
}

/// The values of the culling of a set: the planes, the eye with the view range of the game in
/// w, the ends of the tiers and of the fog, the handoff, and the least level of detail of the
/// set's places (`least_level`, [`least_level`]; in `limits.z`), and the loaded cells that the set
/// skips (`loaded`).
fn cull_values(
    settings: &Settings,
    planes: [[f32; 4]; 6],
    eye: [f32; 4],
    fog_end: f32,
    least_level: u32,
    loaded: LoadedCells,
) -> cull::CullUniforms {
    cull::CullUniforms {
        planes,
        eye: [eye[0], eye[1], eye[2], 0.0],
        bands: [settings.band_ends[0], settings.band_ends[1], settings.band_ends[2], fog_end],
        limits: [eye[3] - HANDOFF - HANDOFF_BAND - HANDOFF_CULL, 0.0, least_level as f32, 0.0],
        counts: [0; 4],
        loaded: loaded.cells,
    }
}

/// The least level of detail of the places of `set`: `far_level` for the casters of the last
/// cascade of the shadow map, whose texels are too large to show the finer levels (W437 step 2),
/// 0 (the level of the range) for every other set.
fn least_level(set: usize, far_level: u32) -> u32 {
    if set == SHADOW_SETS[super::shadow::CASCADES - 1] {
        far_level
    } else {
        0
    }
}

/// The triangles of a place whose range gives `level`, raised to the set's least level `least`:
/// the triangles of `least`, or of the next finer level when it has none, never finer than
/// `level`. A place with no triangles at `level` stays without. The shader of the cull does the
/// same (`fn cull` of `cull.rs`).
fn raised_faces(faces: [u32; 3], level: usize, least: usize) -> u32 {
    if faces[level] == 0 || least <= level {
        return faces[level];
    }
    (level..=least.min(2))
        .rev()
        .map(|at| faces[at])
        .find(|&count| count != 0)
        .unwrap_or(0)
}

/// The values of the draws of a set (group 1).
fn uniforms_of(frame: &Frame) -> SetUniforms {
    SetUniforms {
        range: [frame.eye[3], 0.0, 0.0, 0.0],
        handoff: [frame.time, frame.eye[3] - HANDOFF, HANDOFF_BAND, HANDOFF_CULL],
    }
}

/// A set for [`Statics::prepare`]: its number (0 the main view, 1 the mirror, 2 and 3 the
/// layers of the shadow map), the planes of its view, the eye with the view range of the game
/// in w (0 for a set without the handoff), and the end of its fog.
pub struct CullSet {
    pub set: usize,
    pub planes: [[f32; 4]; 6],
    pub eye: [f32; 4],
    pub fog_end: f32,
}

impl Drop for Statics {
    fn drop(&mut self) {
        println!(
            "distant statics: {} frames, {:.0} draws in a frame as a mean, at most {:.0} MB of buffers on the GPU",
            self.frames,
            self.drawn as f64 / self.frames.max(1) as f64,
            self.most_bytes as f64 / 1e6
        );
        println!(
            "distant statics: at most {:.0} MB of merged subsets on the GPU, the cap at the end {}; the cap went down {} times and up {} times, {} subsets taken off for nearer ones, {} frames in which some waited; residency {:?}, the high mark {}, {} subsets trimmed",
            self.most_merged as f64 / 1e6,
            if self.merged_cap == u64::MAX {
                "none".to_string()
            } else {
                format!("{:.0} MB", self.merged_cap as f64 / 1e6)
            },
            self.lowered,
            self.raised,
            self.evicted,
            self.capped_frames,
            self.residency,
            if self.high_mark() >= u64::MAX / 2 {
                "none".to_string()
            } else {
                format!("{:.0} MB", self.high_mark() as f64 / 1e6)
            },
            self.trimmed
        );
        if !self.unreadable.is_empty() || self.refused_count > 0 {
            println!(
                "distant statics: {} subsets could not be read, {} arrivals found no room in a full pool",
                self.unreadable.len(),
                self.refused_count
            );
        }
        println!(
            "grass: {} frames, {:.0} records in a frame as a mean, {} frames with more than {GRASS_RECORDS}; {} subsets arrived, {} of them with bent normals",
            self.grass_frames,
            self.grass_drawn as f64 / self.grass_frames.max(1) as f64,
            self.grass_cut,
            self.grass_arrived,
            self.grass_bent
        );
        println!(
            "distant statics: {} places of hidden vis groups not drawn",
            self.hidden_skipped
        );
        self.report("end");
    }
}

/// Reads a texture file of a subset: from the textures of the distant land, then from the
/// textures of the game. The name can have another extension than the file.
fn read_texture(folder: &Path, name: &str) -> Option<Vec<u8>> {
    let as_dds = Path::new(name).with_extension("dds");
    let data_files = folder.parent()?;
    for candidate in [
        folder.join("statics").join("textures").join(&as_dds),
        data_files.join("textures").join(&as_dds),
        folder.join("statics").join("textures").join(name),
        data_files.join("textures").join(name),
    ] {
        if let Ok(bytes) = std::fs::read(&candidate) {
            return Some(bytes);
        }
    }
    None
}

/// Reads the textures that are not loose files from the archives of the game, with the file
/// system layer of the generator: it knows the archives of `Morrowind.ini` and the rule for
/// a texture name with another extension.
fn archive_textures(folder: &Path, names: &[String], textures: &mut [Option<Vec<u8>>]) {
    if textures.iter().all(Option::is_some) {
        return;
    }
    // The folder of the game: two above the distant land, or MGE_XE_GAME_DIR for a replay
    // where the distant land is elsewhere.
    let game = match nirender_wgpu::switches::path("MGE_XE_GAME_DIR") {
        Some(dir) => dir,
        None => match folder.parent().and_then(Path::parent) {
            Some(game) => game.to_path_buf(),
            None => return,
        },
    };
    let options = distantland::vfs::VfsLoadOptions {
        morrowind_ini: Some(game.join("Morrowind.ini")),
        ..Default::default()
    };
    let files = match distantland::vfs::Vfs::load(&options) {
        Ok(files) => files,
        Err(problem) => {
            println!("distant statics: the archives of the game are not read: {problem}");
            return;
        }
    };
    for (name, texture) in names.iter().zip(textures.iter_mut()).filter(|(_, texture)| texture.is_none()) {
        if let Some(asset) = files.resolve_texture(name) {
            *texture = files.read_asset_bytes(&asset).ok().map(|bytes| bytes.into_owned());
        }
    }
}

fn make_gpu(
    target: &Target,
    loaded: &Loaded,
    view_layout: &wgpu::BindGroupLayout,
    alpha_to_coverage: bool,
    core_mods: &super::core_mods::Shared,
) -> Gpu {
    let device = &target.device;
    let catalog = &loaded.catalog;
    let make_uniforms = || {
        device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("distant statics"),
            size: size_of::<SetUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    let uniform_buffers: [wgpu::Buffer; FIXED_SETS] = core::array::from_fn(|_| make_uniforms());
    let palettes = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("distant statics, the palettes"),
        contents: bytemuck::cast_slice(&catalog.palettes),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let sampler = device.counted_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: 8,
        ..Default::default()
    });
    let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("distant statics"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let texture_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("distant statics, textures"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    });
    let groups = uniform_buffers.each_ref().map(|uniforms| {
        device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("distant statics"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: palettes.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        })
    });

    // A texture that is not there, or that this program does not read, is white.
    let white = device
        .counted_texture_with_data(
            &target.queue,
            &wgpu::TextureDescriptor {
                label: Some("distant statics, no texture"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::MipMajor,
            &[255, 255, 255, 255],
        )
        .counted_view(&Default::default());
    let mut missing = Vec::new();
    let mut texture_views = Vec::with_capacity(catalog.textures.len());
    for (name, bytes) in catalog.textures.iter().zip(&loaded.textures) {
        let view = match bytes.as_ref().map(|bytes| dds_texture(device, &target.queue, name, bytes)) {
            Some(Ok(view)) => view,
            Some(Err(problem)) => {
                missing.push(problem);
                white.clone()
            }
            None => {
                missing.push(format!("{name}: no file"));
                white.clone()
            }
        };
        texture_views.push(view);
    }
    let texture_views: Vec<wgpu::TextureView> = catalog
        .pool_textures
        .iter()
        .map(|&texture| texture_views[texture as usize].clone())
        .collect();
    let textures = texture_views
        .iter()
        .map(|view| {
            device.counted_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("distant statics, textures"),
                layout: &texture_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                }],
            })
        })
        .collect();
    if !missing.is_empty() {
        println!(
            "distant statics: {} textures are white: {}",
            missing.len(),
            missing.iter().take(6).cloned().collect::<Vec<_>>().join("; ")
        );
    }

    // Group 0: the view group of the set (`view::ViewBinding`); group 1: the values of the
    // set; group 2: the textures of a draw.
    let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("distant statics"),
        bind_group_layouts: &[Some(view_layout), Some(&layout), Some(&texture_layout)],
        immediate_size: 0,
    });
    let pipelines = core_mods.first_build(
        device,
        super::core_mods::STATICS_HOME,
        super::core_mods::ModFile::Lighting,
        |hooks| statics_pipelines(target, &pipeline_layout, alpha_to_coverage, hooks),
    );
    let vertex = STATICS_VERTEX;
    let place = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4];
    // The casters of the shadow map (`StaticShadowVS` and `StaticShadowPS` of `XE Shadowmap.fx`):
    // the same vertices and places, the depth from the sun. After the view group and
    // [`set_wgsl`] (the matrix of the layer in `view_projection`).
    let shadow_source = shadow_source();
    let shadow_module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("distant statics shadow"),
        source: wgpu::ShaderSource::Wgsl(shadow_source.into()),
    });
    let shadow_pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("distant statics shadow"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shadow_module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: VERTEX as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &vertex,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 80,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &place,
                }),
            ],
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            unclipped_depth: super::shadow::unclipped_depth(device),
            ..Default::default()
        },
        depth_stencil: Some(super::shadow::caster_depth()),
        multisample: Default::default(),
        // The alpha test of a caster; no colour.
        fragment: Some(wgpu::FragmentState {
            module: &shadow_module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[],
        }),
        multiview_mask: None,
        cache: None,
    });
    let sets: Vec<Option<BufferSet>> = groups
        .into_iter()
        .zip(uniform_buffers)
        .map(|(group, uniforms)| Some(BufferSet { group, uniforms }))
        .collect();

    let instances = instance_buffer(device, &catalog.subsets, catalog.instances.iter());
    let pools = cull::Pools::new(catalog.pool_textures.len(), device);
    let culling = if cull::supported(device) {
        println!("distant statics: the places are chosen on the GPU");
        Some(cull::Culling::new(
            device,
            &cull_places(catalog.instances.iter()),
            catalog.subsets.len(),
            catalog.pool_textures.len(),
        ))
    } else {
        println!(
            "distant statics: the places are chosen on the CPU (the device has no first instance or count for indirect draws)"
        );
        None
    };

    // The grass: its own uniforms and shader, and the textures of the statics.
    let grass_uniforms = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("grass"),
        size: size_of::<GrassUniforms>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let grass_receiver = super::shadow::ReceiverBuffer::new(device);
    let grass_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("grass"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: super::shadow::MAP_BINDING,
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: super::shadow_temporal::HISTORY_BINDING,
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: super::shadow::ReceiverBuffer::BINDING,
                count: None,
            },
        ],
    });
    // The shadow map is made at the first frame with shadows; until then the group has a
    // map of one texel at depth 1 in its place (the shader reads no shadow without a map). The
    // same for the shadow's history.
    let grass_shadow_sampler = nirender_wgpu::shadow_compare_sampler(device);
    let grass_history_sampler = super::shadow_temporal::history_sampler(device);
    let no_shadow = wgpu::TextureView::clone(&nirender_wgpu::no_shadow_map(device, &target.queue));
    let no_history = wgpu::TextureView::clone(&super::shadow_temporal::no_history(device));
    let grass_group = GrassGroup {
        group: make_grass_group(
            device,
            &grass_layout,
            (&grass_uniforms, &grass_receiver),
            &sampler,
            (&no_shadow, &grass_shadow_sampler),
            (&no_history, &grass_history_sampler),
        ),
        map: no_shadow.clone(),
        history: no_history.clone(),
    };
    let grass_pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("grass"),
        bind_group_layouts: &[Some(view_layout), Some(&grass_layout), Some(&texture_layout)],
        immediate_size: 0,
    });
    // The grass takes the shadow hooks of the session at its first build (W317): a core mod
    // that fails there on the device gives way to the built-in hooks.
    let GrassPipelines {
        fill: grass_pipeline,
        lines: grass_pipeline_lines,
        picture: grass_picture_pipeline,
    } = core_mods.first_build_of(device, super::core_mods::GRASS_HOME, &GRASS_UNITS, |hooks| {
        GrassPipelines::new(target, &grass_pipeline_layout, alpha_to_coverage, hooks)
    });
    let grass_records = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("grass, the places of a frame"),
        size: (GRASS_RECORDS * GRASS_RECORD) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    // `MGE_XE_GRASS_CPU` keeps the choice on the CPU, to compare the two.
    let grass_gpu = (culling.is_some() && !catalog.grass.is_empty() && std::env::var_os("MGE_XE_GRASS_CPU").is_none())
        .then(|| grass_gpu::GrassGpu::new(device, &catalog.grass, |subset| catalog.subsets[subset as usize].texture));
    println!("grass: chosen on the {}", if grass_gpu.is_some() { "GPU" } else { "CPU" });
    Gpu {
        pipelines,
        pipeline_layout,
        shadow_pipeline,
        sets,
        tile_set: None,
        set_layout: layout,
        palettes,
        set_sampler: sampler.clone(),
        samples: target.samples,
        textures,
        texture_views,
        instances,
        pools,
        culling,
        grass_pipeline,
        grass_pipeline_lines,
        grass_picture_pipeline,
        grass_pipeline_layout,
        grass_sets: Vec::new(),
        far_grass: None,
        grass_gpu,
        grass_no_shadow: no_shadow,
        grass_no_history: no_history,
        grass_groups: vec![grass_group],
        grass_layout,
        grass_sampler: sampler,
        grass_shadow_sampler,
        grass_history_sampler,
        grass_uniforms,
        grass_receiver,
        grass_records,
    }
}

/// The pipelines of the distant statics with `lighting_hooks`, in `layout`.
fn statics_pipelines(
    target: &Target,
    layout: &wgpu::PipelineLayout,
    alpha_to_coverage: bool,
    lighting_hooks: &str,
) -> StaticsPipelines {
    let source = shader_source(lighting_hooks);
    let module = target.device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("distant statics"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let make_pipeline = |cull: wgpu::Face,
                         polygon_mode: wgpu::PolygonMode,
                         multisample: wgpu::MultisampleState,
                         write_mask: wgpu::ColorWrites| {
        statics_pipeline(target, &module, layout, cull, polygon_mode, multisample, write_mask)
    };
    let fill = make_pipeline(
        wgpu::Face::Back,
        wgpu::PolygonMode::Fill,
        target.multisample(alpha_to_coverage),
        wgpu::ColorWrites::COLOR,
    );
    let mirror = make_pipeline(
        wgpu::Face::Front,
        wgpu::PolygonMode::Fill,
        Default::default(),
        wgpu::ColorWrites::ALL,
    );
    // A view of its own into a rendered texture: one sample, the winding of the game.
    let picture = make_pipeline(
        wgpu::Face::Back,
        wgpu::PolygonMode::Fill,
        Default::default(),
        wgpu::ColorWrites::COLOR,
    );
    // The same as lines, for a frame in which the game draws in wireframe (see
    // `SceneView::wireframe`); a device without the line mode draws them filled then.
    let line_mode = target.device.features().contains(wgpu::Features::POLYGON_MODE_LINE);
    let lines = line_mode.then(|| {
        make_pipeline(
            wgpu::Face::Back,
            wgpu::PolygonMode::Line,
            target.multisample(alpha_to_coverage),
            wgpu::ColorWrites::COLOR,
        )
    });
    let mirror_lines = line_mode.then(|| {
        make_pipeline(
            wgpu::Face::Front,
            wgpu::PolygonMode::Line,
            Default::default(),
            wgpu::ColorWrites::ALL,
        )
    });
    StaticsPipelines {
        fill,
        mirror,
        lines,
        mirror_lines,
        picture,
    }
}

/// A pipeline of the distant statics in `module` and `layout` ([`statics_pipelines`]). The statics of
/// the frame go into the pass of the game (its samples, the alpha as the coverage with the alpha
/// to coverage of `multisample`; the alpha of the back buffer stays 1, as a target of the game
/// without alpha gives). The mirror of the water is a texture of this program, with one sample.
fn statics_pipeline(
    target: &Target,
    module: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    cull: wgpu::Face,
    polygon_mode: wgpu::PolygonMode,
    multisample: wgpu::MultisampleState,
    write_mask: wgpu::ColorWrites,
) -> wgpu::RenderPipeline {
    let vertex = STATICS_VERTEX;
    let place = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4];
    target.device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("distant statics"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: VERTEX as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &vertex,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 80,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &place,
                }),
            ],
        },
        // `CullMode = CW` of the pass of MGE XE: a triangle with its corners clockwise on
        // the screen is not drawn.
        primitive: wgpu::PrimitiveState {
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(cull),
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
        multisample,
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(super::core_files::STORED_FS),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[
                    ("ALPHA_TO_COVERAGE", multisample.alpha_to_coverage_enabled as u32 as f64),
                    target.keeps_above_1(),
                ],
                ..Default::default()
            },
            targets: &[Some(wgpu::ColorTargetState {
                format: target.target_format,
                blend: None,
                write_mask,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The vertex of a statics file, 20 bytes: the position and the palette number as four half
/// floats, the normal, the colour, and the texture coordinate as two half floats.
const STATICS_VERTEX: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float16x4, 1 => Unorm8x4, 2 => Unorm8x4, 3 => Float16x2];

#[cfg(test)]
mod shader_tests {
    #[test]
    fn the_set_struct_has_the_fields_of_its_wgsl() {
        let text = crate::renderer::core_files::STATICS.part("set");
        crate::renderer::shared_structs::assert_shared!(text, "Set", super::SetUniforms: range, handoff);
    }

    use super::set_wgsl;
    use crate::renderer::core_files::SHADOWMAP;

    /// The shaders of the distant statics compile as the device checks them: the statics of
    /// a set, their caster of the shadow map, and the grass.
    #[test]
    fn the_shaders_of_the_statics_are_valid() {
        let check = crate::renderer::shader_check::check;
        let view = crate::renderer::view::wgsl();
        check(
            "distant statics",
            &super::shader_source(
                crate::renderer::core_mods::CoreMods::built_in().hooks(crate::renderer::core_mods::ModFile::Lighting),
            ),
        )
        .unwrap();
        check(
            "distant statics shadow",
            &format!("{view}{}{}", set_wgsl(), SHADOWMAP.part("statics")),
        )
        .unwrap();
        // The statics take no core mod (D498, test 7): no hook name, so the lamps' haze in
        // their fog stays as built.
        let statics = super::shader_source(
            crate::renderer::core_mods::CoreMods::built_in().hooks(crate::renderer::core_mods::ModFile::Lighting),
        );
        for hook in crate::renderer::core_mods::hook_names() {
            assert!(!statics.contains(hook), "the statics' shader names the hook {hook}");
        }
        check(
            "grass",
            &super::grass_source(
                &crate::renderer::core_mods::CoreMods::built_in().draw_hooks(),
                crate::renderer::core_mods::CoreMods::built_in().hooks(crate::renderer::core_mods::ModFile::Grass),
            ),
        )
        .unwrap();
        let stored = crate::renderer::shader_check::assert_entry_returns_through_the_store;
        let entry = crate::renderer::core_files::STORED_FS;
        stored(
            "distant statics",
            &super::shader_source(
                crate::renderer::core_mods::CoreMods::built_in().hooks(crate::renderer::core_mods::ModFile::Lighting),
            ),
            entry,
        );
        let built_in = crate::renderer::core_mods::CoreMods::built_in();
        stored(
            "grass",
            &super::grass_source(
                &built_in.draw_hooks(),
                built_in.hooks(crate::renderer::core_mods::ModFile::Grass),
            ),
            entry,
        );
    }
}

#[cfg(test)]
mod cull_value_tests {
    use super::{
        HANDOFF, HANDOFF_BAND, HANDOFF_CULL, LoadedCells, SHADOW_SETS, Settings, cull_values, least_level, packed_cell,
        raised_faces,
    };

    fn settings() -> Settings {
        Settings {
            statics: true,
            grass: true,
            band_ends: [8192.0, 16384.0, 32768.0],
            far_min_size: 400.0,
            very_far_min_size: 800.0,
            draw_distance: 65536.0,
        }
    }

    /// limits.x is the handoff of the eye, and limits.y is 0.
    #[test]
    fn the_limits_hold_the_handoff() {
        let values = cull_values(
            &settings(),
            [[0.0; 4]; 6],
            [1.0, 2.0, 3.0, 7168.0],
            50000.0,
            0,
            LoadedCells::default(),
        );
        assert_eq!(values.limits, [7168.0 - HANDOFF - HANDOFF_BAND - HANDOFF_CULL, 0.0, 0.0, 0.0]);
        assert_eq!(values.eye, [1.0, 2.0, 3.0, 0.0]);
    }

    /// W437 step 2: the least level goes into limits.z for the last cascade's set only; the
    /// main view, the mirror and cascades 0 to 2 keep the level of the range.
    #[test]
    fn the_least_level_goes_to_the_last_cascade_only() {
        let last = SHADOW_SETS[3];
        assert_eq!(least_level(last, 2), 2);
        for set in [0, 1, SHADOW_SETS[0], SHADOW_SETS[1], SHADOW_SETS[2], 9] {
            assert_eq!(least_level(set, 2), 0, "set {set}");
        }
        let none = LoadedCells::default();
        let values = cull_values(&settings(), [[0.0; 4]; 6], [0.0; 4], 1.0e9, least_level(last, 2), none);
        assert_eq!(values.limits[2], 2.0);
        let main = cull_values(&settings(), [[0.0; 4]; 6], [0.0; 4], 1.0e9, least_level(0, 2), none);
        assert_eq!(main.limits[2], 0.0);
    }

    /// The loaded cells are for the shadow sets only. A place is in them by the cell of its own
    /// position, from the low edge on and up to the high edge. An interior (an empty area) has none.
    #[test]
    fn the_loaded_cells_are_for_the_shadow_sets_only() {
        let area = [-8192.0, 0.0, 16384.0, 24576.0];
        let loaded = LoadedCells::new(area);
        assert!(loaded.has([-8192.0, 0.0]) && loaded.has([16383.0, 24575.0]));
        assert!(!loaded.has([16384.0, 100.0]) && !loaded.has([0.0, -1.0]) && !loaded.has([-8193.0, 0.0]));
        assert_eq!(LoadedCells::new([0.0; 4]), LoadedCells::default());
        assert!(!LoadedCells::default().has([0.0; 2]));

        for set in SHADOW_SETS {
            let values = cull_values(&settings(), [[0.0; 4]; 6], [0.0; 4], 1.0e9, 0, loaded.for_set(set));
            assert_eq!(values.loaded, [-1, 0, 2, 3], "set {set}");
        }
        // The main view and the mirror skip nothing by this rule.
        for set in [0, 1] {
            let values = cull_values(&settings(), [[0.0; 4]; 6], [0.0; 4], 1.0e9, 0, loaded.for_set(set));
            assert_eq!(values.loaded, [0; 4], "set {set}");
        }
    }

    /// The word of a place for the cull shader: x in the low half and y in the high half, signed.
    #[test]
    fn a_places_cell_is_packed_with_its_signs() {
        let unpacked = |position| {
            let packed = packed_cell(position) as i32;
            [(packed << 16) >> 16, packed >> 16]
        };
        for (position, cell) in [
            ([0.0, 0.0], [0, 0]),
            ([-1.0, 8192.0], [-1, 1]),
            ([-12107.0, -68105.0], [-2, -9]),
            ([50841.0, -420906.0], [6, -52]),
        ] {
            assert_eq!(unpacked(position), cell, "{position:?}");
        }
    }

    /// The rule of the CPU walk, as the shader's: raised to the least level, a level with no
    /// triangles keeps the next finer one, never finer than the level of the range, and a place
    /// with no triangles at that level stays without.
    #[test]
    fn the_raised_level_falls_back_to_finer_ones_only_down_to_the_range() {
        assert_eq!(raised_faces([100, 40, 10], 0, 0), 100);
        assert_eq!(raised_faces([100, 40, 10], 0, 2), 10);
        assert_eq!(raised_faces([100, 40, 0], 0, 2), 40);
        assert_eq!(raised_faces([100, 0, 0], 0, 2), 100);
        assert_eq!(raised_faces([100, 0, 10], 0, 1), 100);
        assert_eq!(raised_faces([100, 40, 0], 1, 2), 40);
        // A far place with no faces2 draws nothing, also with a least level.
        assert_eq!(raised_faces([100, 40, 0], 2, 2), 0);
        assert_eq!(raised_faces([100, 40, 0], 2, 0), 0);
        // A least level finer than the range changes nothing.
        assert_eq!(raised_faces([100, 40, 10], 2, 1), 10);
    }
}

#[cfg(test)]
mod tests {
    use super::CELL;
    use super::{FIXED_SETS, SET_NAMES, cells_around, count_culled, culled_text};

    /// The cells round the eye's cell, row after row: one cell on each side for a reach up to
    /// a cell, two past it, and the cell of an eye below 0 is the one below.
    #[test]
    fn the_cells_around_the_eye_are_the_square_round_its_cell() {
        let cells: Vec<(i32, i32)> = cells_around([10.0, 10.0, 0.0], CELL).collect();
        assert_eq!(cells.len(), 9);
        assert_eq!(cells.first(), Some(&(-1, -1)));
        assert_eq!(cells[1], (0, -1));
        assert_eq!(cells.last(), Some(&(1, 1)));
        assert_eq!(cells_around([10.0, 10.0, 0.0], CELL + 1.0).count(), 25);
        assert_eq!(cells_around([-10.0, 5.0 * CELL, 0.0], 0.0).collect::<Vec<_>>(), [(-1, 5)]);
    }

    /// The name of a set as `Statics::set_name` gives it with no spares.
    fn set_name(set: usize) -> String {
        SET_NAMES.get(set).map_or_else(
            || format!("view of its own {}", set - FIXED_SETS + 1),
            |name| (*name).to_owned(),
        )
    }

    /// The count of the culled sets (W374): a frame without the mirror's set counts the other
    /// sets only, the mirror's set shows 0 when it was never culled, and a set of a view of its
    /// own shows only when it was culled.
    #[test]
    fn the_culled_sets_are_counted_by_set() {
        let mut culled = Vec::new();
        for set in [0, 2, 3] {
            count_culled(&mut culled, set);
        }
        assert_eq!(
            culled_text(&culled, set_name),
            "view: 1, mirror: 0, shadow 1: 1, shadow 2: 1, shadow 3: 0, shadow 4: 0"
        );
        for set in [0, 1, 2, 3, 4, 5] {
            count_culled(&mut culled, set);
        }
        assert_eq!(
            culled_text(&culled, set_name),
            "view: 2, mirror: 1, shadow 1: 2, shadow 2: 2, shadow 3: 1, shadow 4: 1"
        );
        count_culled(&mut culled, FIXED_SETS + 1);
        assert_eq!(
            culled_text(&culled, set_name),
            "view: 2, mirror: 1, shadow 1: 2, shadow 2: 2, shadow 3: 1, shadow 4: 1, view of its own 2: 1"
        );
        assert_eq!(
            culled_text(&[], set_name),
            "view: 0, mirror: 0, shadow 1: 0, shadow 2: 0, shadow 3: 0, shadow 4: 0"
        );
    }

    /// The margin of the requested ring starts at the start value of the tunable
    /// `statics.margin`, and the tunable's range is the range that `Statics::set_margin` takes.
    #[test]
    fn the_ring_margin_starts_at_the_tunable() {
        use super::super::tunables::{STATICS_MARGIN, Tunables};
        let tunables = Tunables::new();
        assert_eq!(tunables.get(STATICS_MARGIN), super::RING_MARGIN_CELLS);
        let mut most = Tunables::new();
        most.start_at(STATICS_MARGIN, 99.0);
        assert_eq!(most.get(STATICS_MARGIN), super::RING_MARGIN_MOST);
    }

    /// An arrival counts in all, in its view band when in the view, and inside the draw
    /// distance only when its near distance is below it; past the handoff only then.
    #[test]
    fn an_arrival_is_split_by_its_distance() {
        let draw = 7.0 * CELL;
        let mut counts = super::ArrivalCounts::default();
        counts.add(9.5 * CELL, true, true, draw);
        assert_eq!((counts.all, counts.inside, counts.shown_late), (1, 0, 0));
        assert_eq!(counts.view[9], 1);
        assert_eq!(counts.nearest_seen(), 0.0);
        counts.add(2.5 * CELL, false, true, draw);
        counts.add(1000.0, true, false, draw);
        assert_eq!((counts.all, counts.inside, counts.shown_late), (3, 2, 1));
        assert_eq!(counts.view[0], 1);
        assert_eq!(counts.nearest_seen(), 1000.0);
    }

    /// The arrivals of an open wait get the same split as those in play, in their own
    /// counts (W53, verdict 582 C8): without `distant_land.wait_on_load` the player sees the
    /// frames of the wait. Null: the same arrival with no wait open counts in play only.
    #[test]
    fn the_arrivals_of_a_wait_are_split_as_in_play() {
        let folder = std::env::temp_dir().join(format!("statics-wait-split-{}", std::process::id()));
        let document = mge_config::ConfigDocument::open(folder.join("absent.toml"));
        let (mut statics, late) = super::Statics::with_late_catalog(&document, b"cell");
        statics.catalog = Some(late.loaded.catalog.clone());
        statics.settings.draw_distance = 7.0 * CELL;
        // The one place: center 0, radius 64. From this eye its near distance is 936, and the
        // game's range puts it past the handoff.
        statics.game_range = 3000.0;
        let eye = [1000.0, 0.0, 0.0];

        statics.set_waiting(true);
        statics.count_arrival(0, eye);
        assert_eq!(statics.play, super::ArrivalCounts::default());
        assert_eq!(
            (statics.waited.all, statics.waited.inside, statics.waited.shown_late),
            (1, 1, 1)
        );
        assert_eq!(statics.waited.nearest_seen(), 936.0);

        statics.set_waiting(false);
        statics.count_arrival(0, eye);
        assert_eq!((statics.play.all, statics.play.inside, statics.play.shown_late), (1, 1, 1));
        assert_eq!(statics.waited.all, 1);
    }

    use super::{
        BENT_SHARE, CatalogError, VERTEX, bytes_limit, cap_from_budget, cap_move, event_stamp, half, hidden, memory_event,
        normal_alignment, pick_trim, plan_merged, qpc, read_tables,
    };

    const MB: u64 = 1 << 20;

    /// The statics' load counts for the watchdog's allowance while its catalog is on the way,
    /// only with the statics on, and no longer once a frame took it.
    #[test]
    fn the_statics_load_counts_while_the_catalog_is_on_its_way() {
        let folder = std::env::temp_dir().join(format!("statics-loading-{}", std::process::id()));
        let document = mge_config::ConfigDocument::open(folder.join("absent.toml"));
        let mut statics = super::Statics::start(&document, folder, &crate::renderer::core_mods::Shared::built_in());
        statics.settings.statics = true;
        assert!(statics.loading());
        statics.settings.statics = false;
        assert!(!statics.loading());
        statics.settings.statics = true;
        statics.loading = None;
        assert!(!statics.loading());
    }

    /// A loader thread that ends without an answer turns the statics off, and their load no
    /// longer counts; one that has not answered yet still counts.
    #[test]
    fn a_loader_thread_that_ends_without_an_answer_is_a_failed_load() {
        let folder = std::env::temp_dir().join(format!("statics-disconnected-{}", std::process::id()));
        let document = mge_config::ConfigDocument::open(folder.join("absent.toml"));
        let mut statics = super::Statics::start(&document, folder, &crate::renderer::core_mods::Shared::built_in());
        statics.settings.statics = true;
        let (sender, receiver) = std::sync::mpsc::channel();
        statics.loading = Some(receiver);
        assert!(statics.take_catalog().is_none());
        assert!(statics.loading() && !statics.failed);
        drop(sender);
        assert!(statics.take_catalog().is_none());
        assert!(!statics.loading() && statics.failed);
    }

    /// A failed catalog (a missing statics file, with the terrain there) ends the wait of a load:
    /// before, the wait's clock started again at each frame, and the wait had no end. While the
    /// catalog is on its way, the wait goes on.
    #[test]
    fn a_failed_catalog_ends_the_wait_of_a_load() {
        use nirender_wgpu::Extension;
        let root = std::env::temp_dir().join(format!("statics-wait-{}", std::process::id()));
        let document = mge_config::ConfigDocument::open(root.join("absent.toml"));
        let mut land = super::super::DistantLand::start(&root, false);
        land.loading = None;
        land.generation = None;
        land.statics = Some(super::Statics::start(
            &document,
            root.join("distantland"),
            &crate::renderer::core_mods::Shared::built_in(),
        ));
        land.arrival = Some((std::time::Instant::now(), 2));
        assert!(land.messages().is_empty());
        assert!(land.arrival.is_some(), "the catalog is on its way");
        let statics = land.statics.as_mut().unwrap();
        statics.loading = None;
        statics.failed = true;
        let messages = land.messages();
        assert!(land.arrival.is_none(), "the wait ended");
        let (kind, words) = &messages[0];
        assert_eq!(*kind, super::super::MESSAGE_DISTANT_LAND);
        assert_eq!(u32::from_le_bytes(words[4..8].try_into().unwrap()), super::super::ARRIVED);
    }

    /// A reader thread that ended: what it was asked for never comes, so a wait on a load
    /// must not wait for it, and the arrivals are not looked at again.
    #[test]
    fn a_reader_thread_that_ends_turns_the_statics_off_and_ends_the_wait() {
        let folder = std::env::temp_dir().join(format!("statics-reader-{}", std::process::id()));
        let document = mge_config::ConfigDocument::open(folder.join("absent.toml"));
        let mut statics = super::Statics::start(&document, folder, &crate::renderer::core_mods::Shared::built_in());
        let (_sender, receiver) = std::sync::mpsc::channel();
        statics.arrivals = Some(receiver);
        statics.requested.insert(7);
        assert!(!statics.settled());
        statics.reader_ended();
        assert!(statics.settled() && statics.failed && statics.requested.is_empty() && statics.arrivals.is_none());
    }

    #[test]
    fn a_memory_event_line_names_its_frame_its_time_its_count_and_its_bytes() {
        let line = memory_event(
            &event_stamp(1234, 56_789),
            "taken off for nearer ones",
            3,
            3_200_000_000,
            3_150_000_000,
            &bytes_limit("the cap", 3_160_000_000),
        );
        assert_eq!(
            line,
            "distant statics: frame 1234, qpc 56789: 3 merged subsets taken off for nearer ones, 3200 MB to 3150 MB on the GPU (the cap 3160 MB)"
        );
        let none = memory_event(
            &event_stamp(7, 1),
            "trimmed (wanted least recently)",
            1,
            2_000_000,
            1_000_000,
            &bytes_limit("the high mark", u64::MAX),
        );
        assert!(none.ends_with("(the high mark none)"), "{none}");
        let far = memory_event(
            &event_stamp(9, 1),
            "taken off, too far",
            2,
            5_000_000,
            3_000_000,
            "farther than 26624 units and the subset's radius",
        );
        assert!(
            far.ends_with("5 MB to 3 MB on the GPU (farther than 26624 units and the subset's radius)"),
            "{far}"
        );
    }

    /// The time of an event is the performance counter: it runs, and it does not go back.
    #[test]
    fn the_time_of_a_memory_event_is_the_running_performance_counter() {
        let first = qpc();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let second = qpc();
        assert!(first > 0 && second > first, "{first} then {second}");
    }

    /// A value that a half float holds exactly (0 or a normal number), as its bits.
    fn to_half(value: f32) -> u16 {
        if value == 0.0 {
            return 0;
        }
        let bits = value.to_bits();
        let sign = (bits >> 16) & 0x8000;
        let exponent = ((bits >> 23) & 0xFF) - 112;
        (sign | (exponent << 10) | ((bits >> 13) & 0x3FF)) as u16
    }

    /// A statics vertex: the position as half floats (and the palette number 0), the normal
    /// as bytes, a white colour, the texture coordinate 0.
    fn vertex(position: [f32; 3], normal: [f32; 3]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(VERTEX);
        for p in position {
            bytes.extend_from_slice(&to_half(p).to_le_bytes());
        }
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend(normal.map(|n| ((n + 1.0) * 127.5).round() as u8));
        bytes.push(0);
        bytes.extend_from_slice(&[255; 4]);
        bytes.extend_from_slice(&[0; 4]);
        bytes
    }

    #[test]
    fn a_half_float_decodes() {
        for value in [0.0f32, 1.0, -2.5, 65504.0, 123.375, 0.5] {
            assert_eq!(half(&to_half(value).to_le_bytes(), 0), value);
        }
        // The smallest subnormal and infinity.
        assert_eq!(half(&1u16.to_le_bytes(), 0), 1.0 / 16_777_216.0);
        assert_eq!(half(&0x7C00u16.to_le_bytes(), 0), f32::INFINITY);
    }

    /// An upright blade drawn on both sides, as two windings of its two triangles (the face of
    /// the first winding faces -y). Ordinary: each winding has vertices of its own with the
    /// normal of its face. Bent, as Fantasia Grass Mod has it: both windings share vertices with
    /// a normal that leans up and out, so it points against the faces of one winding.
    #[test]
    fn bent_normals_are_told_from_the_normals_of_the_faces() {
        let corners = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 30.0], [10.0, 0.0, 30.0]];
        let triangles = |list: &[u16]| -> Vec<u8> { list.iter().flat_map(|i| i.to_le_bytes()).collect() };
        // Ordinary: vertices 0 to 3 face -y, 4 to 7 (the same places) face +y.
        let mut ordinary: Vec<u8> = corners.iter().flat_map(|&p| vertex(p, [0.0, -1.0, 0.0])).collect();
        ordinary.extend(corners.iter().flat_map(|&p| vertex(p, [0.0, 1.0, 0.0])));
        let ordinary_triangles = triangles(&[0, 1, 2, 1, 3, 2, 4, 6, 5, 5, 6, 7]);
        assert_eq!(normal_alignment(&ordinary, &ordinary_triangles), Some(0.0));
        // Bent: four shared vertices, both windings.
        let bent: Vec<u8> = corners.iter().flat_map(|&p| vertex(p, [0.0, -0.5, 0.866])).collect();
        let share = normal_alignment(&bent, &triangles(&[0, 1, 2, 1, 3, 2, 0, 2, 1, 1, 2, 3])).unwrap();
        assert!((share - 0.5).abs() < 1e-6 && share >= BENT_SHARE, "{share}");
        assert_eq!(normal_alignment(&ordinary, &[]), None);
    }

    /// A statics file that the formats crate refuses is rejected with its reason, never a
    /// panic (risk 9: a palette range past the table panicked the helper's own reader); a file
    /// that is not there is missing.
    #[test]
    fn a_bad_statics_file_is_rejected_with_its_reason() {
        use distantland::mge_xe::distant_statics::{
            HEADER_SIZE, PackedDistantStatic, PackedSubset, PackedVertex, SUBSET_RECORD_SIZE, StaticMeshesFileHeader,
            StaticType, SubsetRecord, UvBoundRecord,
        };
        let subset = PackedSubset {
            texture: "a.dds".into(),
            vertices: vec![PackedVertex::default(); 3],
            triangles: vec![[0, 1, 2]],
            palette: vec![UvBoundRecord {
                bound: [0.0, 1.0, 0.0, 1.0],
            }],
            ..Default::default()
        };
        let mut statics = distantland::mge_xe::PackedDistantStatics::default();
        statics.insert(
            "a.nif".into(),
            PackedDistantStatic {
                static_type: StaticType::StaticNear,
                subsets: vec![subset],
                ..Default::default()
            },
        );
        let mut bytes = distantland::mge_xe::serialize_static_meshes(&statics).unwrap();

        let folder = std::env::temp_dir().join(format!("mgehost64-statics-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("static_meshes_000");
        std::fs::write(&path, &bytes).unwrap();
        assert!(read_tables(&path).is_ok());

        let header: StaticMeshesFileHeader = bytemuck::pod_read_unaligned(&bytes[..HEADER_SIZE]);
        let at = header.subset_table_offset as usize;
        let mut record: SubsetRecord = bytemuck::pod_read_unaligned(&bytes[at..at + SUBSET_RECORD_SIZE]);
        record.palette_count = 1000;
        bytes[at..at + SUBSET_RECORD_SIZE].copy_from_slice(bytemuck::bytes_of(&record));
        std::fs::write(&path, &bytes).unwrap();
        match read_tables(&path) {
            Err(CatalogError::Rejected(problem)) => assert!(
                problem.contains("palette range") && problem.contains("generate distant land again"),
                "{problem}"
            ),
            _ => panic!("a palette range past the table was not rejected"),
        }

        assert!(matches!(
            read_tables(&folder.join("static_meshes_001")),
            Err(CatalogError::Missing(_))
        ));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_texture_with_much_geometry_has_more_than_one_pool() {
        let mut pools = super::PoolTextures::default();
        assert_eq!(pools.place(7, 200 * MB), 0);
        assert_eq!(pools.place(3, 200 * MB), 1);
        assert_eq!(pools.place(7, 56 * MB), 0);
        assert_eq!(pools.place(7, 1), 2);
        // A subset over the limit has a pool of its own.
        assert_eq!(pools.place(7, 300 * MB), 3);
        assert_eq!(pools.place(3, 1), 1);
        assert_eq!(pools.textures, [7, 3, 7, 7]);
    }

    #[test]
    fn the_cap_leaves_a_margin_of_an_eighth_of_the_budget() {
        // 8 GB: the margin is 1 GB; 4 GB in use, 100 MB of it merged.
        assert_eq!(cap_from_budget(8192 * MB, 4096 * MB, 100 * MB), 100 * MB + 3072 * MB);
        // 4 GB: the margin is 512 MB.
        assert_eq!(cap_from_budget(4096 * MB, 1024 * MB, 0), 2560 * MB);
    }

    #[test]
    fn the_margin_is_256_mb_at_least_and_1_gb_at_most() {
        assert_eq!(cap_from_budget(1024 * MB, 0, 0), 768 * MB);
        assert_eq!(cap_from_budget(32768 * MB, 0, 0), 31744 * MB);
    }

    #[test]
    fn a_full_budget_leaves_the_merged_bytes_on_the_gpu() {
        assert_eq!(cap_from_budget(4096 * MB, 5000 * MB, 300 * MB), 300 * MB);
    }

    #[test]
    fn the_cap_moves_only_beyond_its_dead_band() {
        // A budget of 11718 MB: the band is 1 % of it, 117 MB.
        let budget = 11718 * MB;
        assert_eq!(cap_move(7882 * MB, 7891 * MB, budget), 0);
        assert_eq!(cap_move(7882 * MB, 7882 * MB - 100 * MB, budget), 0);
        assert_eq!(cap_move(7882 * MB, 7882 * MB + 200 * MB, budget), 1);
        assert_eq!(cap_move(7882 * MB, 6472 * MB, budget), -1);
        // A budget of 4096 MB: the band is the least, 64 MB.
        assert_eq!(cap_move(2000 * MB, 2050 * MB, 4096 * MB), 0);
        assert_eq!(cap_move(2000 * MB, 2070 * MB, 4096 * MB), 1);
    }

    #[test]
    fn the_trim_takes_the_least_recently_wanted_first_down_to_the_low_mark() {
        // (wanted at, distance, subset, bytes): 3 was wanted longest ago, then 1 and 2 at the
        // same time, 2 farther.
        let candidates = vec![
            (50.0, 9000.0, 1, 30),
            (50.0, 20000.0, 2, 30),
            (10.0, 5000.0, 3, 30),
            (90.0, 30000.0, 4, 30),
        ];
        assert_eq!(pick_trim(candidates.clone(), 200, 140), vec![3, 2]);
        assert_eq!(pick_trim(candidates.clone(), 200, 200), Vec::<u32>::new());
        assert_eq!(pick_trim(candidates, 200, 0), vec![3, 2, 1, 4]);
    }

    #[test]
    fn all_wanted_fit_under_the_cap() {
        let (admit, evict, waiting) = plan_merged(&[(1.0, 7, 30), (2.0, 8, 30)], vec![(5.0, 1, 30)], 30, 100);
        assert_eq!((admit, evict, waiting), (vec![7, 8], vec![], false));
    }

    #[test]
    fn a_further_subset_goes_for_a_nearer_one() {
        let (admit, evict, waiting) = plan_merged(&[(1.0, 7, 40)], vec![(3.0, 1, 30), (9.0, 2, 30), (8.0, 3, 30)], 90, 100);
        assert_eq!((admit, evict, waiting), (vec![7], vec![2], false));
    }

    #[test]
    fn a_nearer_subset_stays_and_the_wanted_one_waits() {
        let (admit, evict, waiting) = plan_merged(&[(1.0, 7, 30), (6.0, 8, 30)], vec![(3.0, 1, 30), (5.0, 2, 30)], 60, 100);
        assert_eq!((admit, evict, waiting), (vec![7], vec![], true));
    }

    #[test]
    fn nothing_goes_when_it_does_not_make_enough_room() {
        let (admit, evict, waiting) = plan_merged(&[(1.0, 7, 80)], vec![(0.5, 1, 50), (9.0, 2, 30)], 80, 100);
        assert_eq!((admit, evict, waiting), (vec![], vec![], true));
    }

    #[test]
    fn a_subset_larger_than_the_cap_waits() {
        let (admit, evict, waiting) = plan_merged(&[(1.0, 7, 200)], vec![(9.0, 2, 30)], 30, 100);
        assert_eq!((admit, evict, waiting), (vec![], vec![], true));
    }
    #[test]
    fn a_place_of_a_hidden_group_is_hidden() {
        let shown = [1, 1, 0, 1];
        assert!(hidden(&shown, 2));
        assert!(!hidden(&shown, 1));
        assert!(!hidden(&shown, 3));
    }

    #[test]
    fn a_place_without_a_group_or_record_is_shown() {
        assert!(!hidden(&[0, 0], 0));
        assert!(!hidden(&[], 2));
        assert!(!hidden(&[1, 0], 9));
    }
}

#[cfg(test)]
mod reader_tests {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::mpsc::channel;

    use super::{Catalog, Instance, Subset, World, read_whole, reader};

    /// A read past the end of the shard is a failure, not a zero-filled buffer.
    #[test]
    fn a_short_read_is_a_failure() {
        let path = std::env::temp_dir().join("mge-xe-reader-test-short.bin");
        std::fs::write(&path, [7u8; 10]).unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let mut whole = [0u8; 4];
        assert_eq!(read_whole(&file, &mut whole, 6), Some(()));
        assert_eq!(whole, [7; 4]);
        let mut short = [0u8; 16];
        assert_eq!(read_whole(&file, &mut short, 0), None);
        assert_eq!(read_whole(&file, &mut whole, 10), None);
        drop(file);
        let _ = std::fs::remove_file(path);
    }

    /// A catalog of one subset in shard 7 of a folder that has no shards.
    pub(super) fn catalog_of_a_missing_shard() -> Catalog {
        let subset = Subset {
            shard: 7,
            vertex_offset: 0,
            index_offset: 0,
            vertex_count: 3,
            triangle_count: 1,
            has_alpha: false,
            animate_uv: false,
            water: 0,
            look: None,
            sphere: [0.0; 4],
            texture: 0,
            palette: 0,
            components: Vec::new(),
            grass: false,
        };
        Catalog {
            folder: std::env::temp_dir().join("mge-xe-reader-test-no-shards"),
            subsets: Arc::new(vec![subset]),
            instances: Vec::new(),
            file_instances: 0,
            worlds: HashMap::new(),
            textures: Vec::new(),
            pool_textures: Vec::new(),
            palettes: Vec::new(),
            merged_place: HashMap::new(),
            grass: Vec::new(),
            groups: 1,
            ordinary_bytes: 0,
            merged_bytes: 0,
            statics: Vec::new(),
            objects: Default::default(),
            place_instances: HashMap::new(),
            switches: Vec::new(),
            settings: super::Settings {
                statics: true,
                grass: true,
                band_ends: [1.0e5; 3],
                far_min_size: 300.0,
                very_far_min_size: 800.0,
                draw_distance: 1.0e5,
            },
        }
    }

    /// W648 (b): the statics ask for the ordinary subsets of a world space only once a frame
    /// set it. The take of the catalog before the first `set_world` asks for nothing; the first
    /// `set_world` asks, also for the exterior, whose name is the empty first value. A
    /// `set_world` before the catalog, and the take after it, ask as before. On the code
    /// before the fix, the take with no world set asks for the exterior's subset: the first
    /// assert fails there.
    #[test]
    fn the_statics_ask_for_a_world_space_only_once_a_frame_set_it() {
        let catalog = || {
            let mut catalog = catalog_of_a_missing_shard();
            catalog.instances.push(Instance {
                subset: 0,
                world: [0.0; 16],
                center: [0.0; 3],
                radius: 1.0,
                tier: 0,
                group: 0,
            });
            let mut exterior = World::default();
            exterior.cells.insert((0, 0), vec![0]);
            catalog.worlds.insert(Vec::new(), exterior);
            Arc::new(catalog)
        };
        let folder = std::env::temp_dir().join(format!("statics-world-set-{}", std::process::id()));
        let document = mge_config::ConfigDocument::open(folder.join("absent.toml"));
        let core_mods = crate::renderer::core_mods::Shared::built_in();

        // The catalog comes first, as in the first world frame of a new game.
        let mut statics = super::Statics::start(&document, folder.clone(), &core_mods);
        let (requests, _reader) = channel();
        statics.requests = Some(requests);
        statics.catalog = Some(catalog());
        statics.request_world();
        assert!(statics.requested.is_empty(), "no world space set yet: nothing asked");
        statics.set_world(b"Imperial Prison Ship");
        assert!(statics.requested.is_empty(), "an interior with no statics: nothing asked");
        statics.set_world(b"");
        assert!(statics.requested.contains(&0), "the exterior: its ordinary subset asked");

        // The world space comes first: the exterior, the empty name, before the catalog.
        let mut statics = super::Statics::start(&document, folder, &core_mods);
        assert!(!statics.set_world(b""), "no catalog yet");
        let (requests, _reader) = channel();
        statics.requests = Some(requests);
        statics.catalog = Some(catalog());
        statics.request_world();
        assert!(
            statics.requested.contains(&0),
            "the take of the catalog asks for the exterior"
        );
    }

    /// W653: a change of world space takes back the asks that the new world space does not use,
    /// and keeps the ones it uses; a return asks again. On the code before W653 the asks of the
    /// exterior stay in an interior with no statics, and the statics are not settled there: the
    /// first assert after the move fails there.
    #[test]
    fn a_change_of_world_space_takes_back_the_asks_it_does_not_use() {
        let mut catalog = catalog_of_a_missing_shard();
        let one = || Arc::into_inner(catalog_of_a_missing_shard().subsets).unwrap().remove(0);
        catalog.subsets = Arc::new(vec![one(), one()]);
        for subset in [0, 1] {
            catalog.instances.push(Instance {
                subset,
                world: [0.0; 16],
                center: [0.0; 3],
                radius: 1.0,
                tier: 0,
                group: 0,
            });
        }
        // The exterior uses subsets 0 and 1; the interior "Inn" uses subset 1 only.
        let mut exterior = World::default();
        exterior.cells.insert((0, 0), vec![0, 1]);
        catalog.worlds.insert(Vec::new(), exterior);
        let mut inn = World::default();
        inn.cells.insert((0, 0), vec![1]);
        catalog.worlds.insert(b"Inn".to_vec(), inn);

        let folder = std::env::temp_dir().join(format!("statics-take-back-{}", std::process::id()));
        let document = mge_config::ConfigDocument::open(folder.join("absent.toml"));
        let mut statics = super::Statics::start(&document, folder, &crate::renderer::core_mods::Shared::built_in());
        let (requests, _reader) = channel();
        statics.requests = Some(requests);
        statics.catalog = Some(Arc::new(catalog));
        // The catalog is taken: its load no longer counts.
        statics.loading = None;
        statics.set_world(b"");
        assert_eq!(statics.requested.len(), 2, "the exterior asks for its two subsets");

        statics.set_world(b"Imperial Prison Ship");
        assert!(
            statics.requested.is_empty(),
            "an interior with no statics: the asks are taken back"
        );
        assert!(statics.settled(), "and the statics are settled there");

        statics.set_world(b"");
        assert_eq!(statics.requested.len(), 2, "the return asks again");
        statics.set_world(b"Inn");
        assert!(
            statics.requested.contains(&1) && !statics.requested.contains(&0),
            "the Inn keeps the ask of the subset that it uses"
        );
    }

    /// A request the reader cannot serve is answered, as unreadable: the renderer takes the
    /// subset out of the ones asked for, and asks for it no more.
    #[test]
    fn a_subset_of_a_missing_shard_is_answered_as_unreadable() {
        let (requests, request_receiver) = channel();
        let (arrival_sender, arrivals) = channel();
        let catalog = catalog_of_a_missing_shard();
        let request_receiver = Arc::new(std::sync::Mutex::new(request_receiver));
        let thread = std::thread::spawn(move || reader(catalog.folder, catalog.subsets, request_receiver, arrival_sender));
        let ask = super::Ask {
            subset: 0,
            without: Default::default(),
        };
        requests.send(ask).unwrap();
        drop(requests);
        let arrival = arrivals
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("an answer for the unreadable subset");
        assert_eq!(arrival.subset, 0);
        assert!(arrival.unreadable);
        assert!(arrival.vertices.is_empty() && arrival.indexes.is_empty());
        thread.join().unwrap();
    }
}
