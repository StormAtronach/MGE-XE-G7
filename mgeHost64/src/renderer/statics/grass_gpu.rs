//! The grass chosen on the GPU (W878, step 2).
//!
//! The CPU chooses the tiles that can be in the view (`GrassTile::misses`), and the GPU tests
//! each place in them. The places of the cells around the eye are on the GPU, a page for each
//! cell: all the grass of a large world would be hundreds of megabytes.
//!
//! Three compute passes choose the grass of a call:
//!
//! - `cull`, a workgroup for each run of up to 64 items of a tile: the tests of
//!   `World::choose_grass`, and the count of the items of each subset.
//! - `sums`, one thread: the place of each subset in the records, and its indirect draw.
//! - `scatter`, as `cull`: the record of each chosen item.
//!
//! The draw is then one indirect call for each subset, with an instance for each place. The order
//! of the places of a subset is not fixed: the grass does not blend, so it does not show.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use nirender_wgpu::objects::Create;
use nirender_wgpu::ranges::Ranges;
use nirender_wgpu::wgpu;

use super::grass::{GRASS_RECORD, GrassPlace, Thin, grass_record};
use super::{CELL, World, cells_around, hidden, world_matrix};

/// The items of a workgroup: `GROUP` of the shader.
const GROUP: u32 = 64;
/// The most workgroups of a call.
const CHUNKS: usize = 8192;
/// The most records of a call: `RECORDS` of the shader.
const RECORDS: u32 = 65536;
/// The first size of the buffer of the items.
const FIRST_ITEMS: u32 = 1 << 18;
const DRAW: u64 = size_of::<wgpu::util::DrawIndexedIndirectArgs>() as u64;
/// The words of the report after the two counts of each subset: the records, the triangles (the
/// low and the high word), and the records past the limit.
const STATS: usize = 4;

/// A subset of a grass place on the GPU: `Item` of the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Item {
    record: [f32; 12],
    radius: f32,
    /// [`Thin::rank`] of the place.
    rank: f32,
    slot: u32,
    /// What the layer of the save leaves of the tuft.
    size: f32,
}

/// The values of a call: `Cull` of the shader.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    /// The planes of the view, and the far plane of the game turned round for the far grass.
    planes: [[f32; 4]; 7],
    eye: [f32; 4],
    /// x: the end of the grass. y: the distance from which it thins out.
    range: [f32; 4],
    /// x: the subsets.
    counts: [u32; 4],
}

const SHADER: &str = "
struct Cull {
    planes: array<vec4f, 7>,
    eye: vec4f,
    range: vec4f,
    counts: vec4u,
}
struct Item {
    row0: vec4f,
    row1: vec4f,
    row2: vec4f,
    radius: f32,
    rank: f32,
    slot: u32,
    // What the layer of the save leaves of the tuft; 1 for all of it.
    size: f32,
}
struct Draw {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}
const RECORDS = 65536u;
const GROUP = 64u;
@group(0) @binding(0) var<uniform> c: Cull;
@group(0) @binding(1) var<storage, read> items: array<Item>;
// The first item and the number of items of each workgroup.
@group(0) @binding(2) var<storage, read> chunks: array<vec2u>;
// The indexes of each subset, and 1 for a model with bent normals.
@group(0) @binding(3) var<storage, read> subsets: array<vec2u>;
@group(0) @binding(4) var<storage, read_write> flags: array<u32>;
// The items of each subset, the records written of each subset, and the counts of the report.
@group(0) @binding(5) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(6) var<storage, read_write> draws: array<Draw>;
@group(0) @binding(7) var<storage, read_write> records: array<mat4x4f>;

// `Thin::share` of grass.rs.
fn share(distance: f32) -> f32 {
    let near = c.range.y / distance;
    let fade = (c.range.x - distance) / (c.range.x * FADE_PART);
    return near * near * clamp(fade, 0.0, 1.0);
}

// `Thin::size`, for a place that is shown past the view range of the game.
fn size(rank: f32, distance: f32) -> vec2f {
    let shown = min((share(distance) - rank) / max(min(rank / 0.85, 1.0) - rank, 1e-6), 1.0);
    return pow(vec2f(distance / c.range.y), vec2f(WIDE, TALL)) * shown;
}

fn taken(item: Item) -> bool {
    if subsets[item.slot].x == 0u {
        return false;
    }
    let position = vec3f(item.row0.w, item.row1.w, item.row2.w);
    let to = position - c.eye.xyz;
    let distance = length(to);
    var radius = item.radius * item.size;
    if distance > c.range.y {
        if share(distance) <= item.rank {
            return false;
        }
        let grown = size(item.rank, distance);
        radius *= max(grown.x, grown.y);
    }
    let reach = c.range.x + radius;
    if dot(to, to) > reach * reach {
        return false;
    }
    for (var k = 0u; k < 7u; k++) {
        let p = c.planes[k];
        if dot(p.xyz, position) + p.w < -radius {
            return false;
        }
    }
    return true;
}

@compute @workgroup_size(64)
fn cull(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) t: u32) {
    let chunk = chunks[group.x];
    var flag = 0u;
    if t < chunk.y {
        let item = items[chunk.x + t];
        if taken(item) {
            flag = 1u;
            atomicAdd(&counts[item.slot], 1u);
        }
    }
    flags[group.x * GROUP + t] = flag;
}

@compute @workgroup_size(1)
fn sums() {
    let stats = c.counts.x * 2u;
    var first = 0u;
    for (var slot = 0u; slot < c.counts.x; slot++) {
        let wanted = atomicExchange(&counts[slot], 0u);
        atomicStore(&counts[c.counts.x + slot], 0u);
        let count = min(wanted, RECORDS - first);
        let indexes = subsets[slot].x;
        draws[slot] = Draw(indexes, count, 0u, 0, first);
        first += count;
        let triangles = indexes / 3u * count;
        let low = atomicAdd(&counts[stats + 1u], triangles);
        if low > 0xffffffffu - triangles {
            atomicAdd(&counts[stats + 2u], 1u);
        }
        atomicAdd(&counts[stats + 3u], wanted - count);
    }
    atomicAdd(&counts[stats], first);
}

@compute @workgroup_size(64)
fn scatter(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) t: u32) {
    if flags[group.x * GROUP + t] == 0u {
        return;
    }
    let item = items[chunks[group.x].x + t];
    let at = atomicAdd(&counts[c.counts.x + item.slot], 1u);
    if at >= draws[item.slot].instance_count {
        return;
    }
    let distance = length(vec3f(item.row0.w, item.row1.w, item.row2.w) - c.eye.xyz);
    var grown = vec2f(item.size);
    if distance > c.range.y {
        grown *= size(item.rank, distance);
    }
    let scale = vec4f(grown.xxy, 1.0);
    records[draws[item.slot].first_instance + at] = mat4x4f(
        item.row0 * scale,
        item.row1 * scale,
        item.row2 * scale,
        vec4f(f32(subsets[item.slot].y), select(grown, vec2f(0.0), all(grown == vec2f(1.0))), 0.0),
    );
}
";

/// The shader with the numbers of [`Thin`].
fn source() -> String {
    format!(
        "const FADE_PART = {:?};\nconst WIDE = {:?};\nconst TALL = {:?};\n{SHADER}",
        1.0 - Thin::FADE,
        Thin::WIDE,
        Thin::TALL
    )
}

/// The places of a cell on the GPU.
struct Page {
    items: std::ops::Range<u32>,
    /// For each tile of the cell: its items, and the slots of their subsets.
    tiles: Vec<(std::ops::Range<u32>, Vec<u32>)>,
}

/// The buffers of a call.
struct Call {
    uniforms: wgpu::Buffer,
    chunks: wgpu::Buffer,
    flags: wgpu::Buffer,
    counts: wgpu::Buffer,
    draws: wgpu::Buffer,
    records: wgpu::Buffer,
    group: Option<wgpu::BindGroup>,
}

/// What a call sees.
pub(super) struct Sight {
    pub eye: [f32; 3],
    /// The view range of the game, and the end of the grass.
    pub near: f32,
    pub end: f32,
    pub planes: [[f32; 4]; 6],
    /// The far plane of the game, for the far grass.
    pub past: Option<[f32; 4]>,
}

/// The calls that the GPU chooses: the grass of the main view and its far grass.
pub(super) const MAIN: usize = 0;
pub(super) const FAR: usize = 1;

pub(super) struct GrassGpu {
    layout: wgpu::BindGroupLayout,
    cull: wgpu::ComputePipeline,
    sums: wgpu::ComputePipeline,
    scatter: wgpu::ComputePipeline,
    items: wgpu::Buffer,
    ranges: Ranges,
    most_items: u32,
    full: bool,
    pages: HashMap<(i32, i32), Page>,
    world: Vec<u8>,
    /// The frame that the pages are for: the calls of one frame share them.
    frame: Option<u64>,
    /// The subsets of the grass, by texture, and the slot of each.
    pub subsets: Vec<u32>,
    slots: HashMap<u32, u32>,
    /// Some grass is in a vis group.
    grouped: bool,
    table: Vec<[u32; 2]>,
    table_buffer: wgpu::Buffer,
    calls: [Call; 2],
    chunks: Vec<[u32; 2]>,
    used: Vec<bool>,
    /// The cells brought since the last report, and their time on the CPU.
    brought: (u64, f64),
}

fn items_buffer(device: &wgpu::Device, count: u32) -> wgpu::Buffer {
    device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("grass, the places near the eye"),
        size: count as u64 * size_of::<Item>() as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// The distance on the ground from the eye to the cell.
fn cell_distance(eye: [f32; 3], (x, y): (i32, i32)) -> f32 {
    let away = |at: f32, cell: i32| (cell as f32 * CELL - at).max(at - (cell + 1) as f32 * CELL).max(0.0);
    away(eye[0], x).hypot(away(eye[1], y))
}

impl GrassGpu {
    /// `texture` gives the texture of a subset. The grass is drawn texture after texture.
    pub fn new(device: &wgpu::Device, grass: &[GrassPlace], texture: impl Fn(u32) -> u32) -> GrassGpu {
        let mut subsets: Vec<u32> = grass
            .iter()
            .map(|place| (place.first_subset, place.subset_count))
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .flat_map(|(first, count)| first..first + count)
            .collect();
        subsets.sort_by_key(|subset| (texture(*subset), *subset));
        subsets.dedup();
        let slots = subsets
            .iter()
            .enumerate()
            .map(|(slot, subset)| (*subset, slot as u32))
            .collect();
        let count = subsets.len().max(1);
        let entry = |binding: u32, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let write = wgpu::BufferBindingType::Storage { read_only: false };
        let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grass, cull"),
            entries: &[
                entry(0, wgpu::BufferBindingType::Uniform),
                entry(1, read),
                entry(2, read),
                entry(3, read),
                entry(4, write),
                entry(5, write),
                entry(6, write),
                entry(7, write),
            ],
        });
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grass, cull"),
            source: wgpu::ShaderSource::Wgsl(source().into()),
        });
        let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grass, cull"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str| {
            device.counted_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("grass, cull"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| {
            device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as Usage;
        let call = || Call {
            uniforms: buffer(
                "grass, cull values",
                size_of::<Uniforms>() as u64,
                Usage::UNIFORM | Usage::COPY_DST,
            ),
            chunks: buffer(
                "grass, the tiles in view",
                CHUNKS as u64 * 8,
                Usage::STORAGE | Usage::COPY_DST,
            ),
            flags: buffer("grass, the chosen items", CHUNKS as u64 * GROUP as u64 * 4, Usage::STORAGE),
            counts: buffer(
                "grass, the counts of the subsets",
                (count * 2 + STATS) as u64 * 4,
                Usage::STORAGE | Usage::COPY_SRC | Usage::COPY_DST,
            ),
            draws: buffer(
                "grass, the draws",
                count as u64 * DRAW,
                Usage::STORAGE | Usage::INDIRECT | Usage::COPY_SRC,
            ),
            records: buffer(
                "grass, the chosen places",
                RECORDS as u64 * GRASS_RECORD as u64,
                Usage::STORAGE | Usage::VERTEX | Usage::COPY_SRC,
            ),
            group: None,
        };
        let limits = device.limits();
        let most_bytes = limits.max_buffer_size.min(limits.max_storage_buffer_binding_size);
        GrassGpu {
            cull: pipeline("cull"),
            sums: pipeline("sums"),
            scatter: pipeline("scatter"),
            items: items_buffer(device, FIRST_ITEMS),
            ranges: Ranges::new(FIRST_ITEMS),
            most_items: (most_bytes / size_of::<Item>() as u64).min(1 << 30) as u32,
            full: false,
            pages: HashMap::new(),
            world: Vec::new(),
            frame: None,
            slots,
            grouped: grass.iter().any(|place| place.group != 0),
            table: vec![[0; 2]; count],
            table_buffer: buffer("grass, the subsets", count as u64 * 8, Usage::STORAGE | Usage::COPY_DST),
            calls: [call(), call()],
            chunks: Vec::new(),
            used: vec![false; count],
            brought: (0, 0.0),
            subsets,
            layout,
        }
    }

    /// The state of the vis groups changed: the pages have no items of hidden places.
    pub fn groups_changed(&mut self) {
        if self.grouped {
            self.clear();
        }
    }

    /// Some tufts of these cells have another size: their pages are made again. The ones
    /// within the view range of the game come in the same frame.
    pub fn cells_changed(&mut self, cells: &[(i32, i32)]) {
        if !self.world.is_empty() {
            return;
        }
        for cell in cells {
            if let Some(page) = self.pages.remove(cell) {
                self.ranges.give(page.items);
                self.full = false;
                self.frame = None;
            }
        }
    }

    fn clear(&mut self) {
        for (_, page) in self.pages.drain() {
            self.ranges.give(page.items);
        }
        self.full = false;
        // The first call after it makes the pages again.
        self.frame = None;
    }

    /// Brings the pages to the eye, once for each frame. The cells within the view range of the
    /// game come at once, and of the others one in a frame, before they are in reach.
    #[allow(clippy::too_many_arguments)]
    pub fn bring_pages(
        &mut self,
        device: &wgpu::Device,
        queue: &nirender_wgpu::queue::Queue,
        frame: u64,
        (name, world): (&[u8], &World),
        grass: &[GrassPlace],
        shown: &[u8],
        sight: &Sight,
    ) {
        if self.world != name {
            self.clear();
            self.world = name.to_vec();
        }
        if self.frame.replace(frame) == Some(frame) {
            return;
        }
        let (pages, ranges) = (&mut self.pages, &mut self.ranges);
        pages.retain(|key, page| {
            let near = cell_distance(sight.eye, *key) <= sight.end + CELL;
            if !near {
                ranges.give(page.items.clone());
                self.full = false;
            }
            near
        });
        if self.full {
            return;
        }
        let reach = sight.end + CELL / 2.0;
        let mut missing: Vec<(f32, (i32, i32))> = cells_around(sight.eye, reach)
            .filter(|key| !self.pages.contains_key(key) && world.grass_cells.contains_key(key))
            .map(|key| (cell_distance(sight.eye, key), key))
            .filter(|(distance, _)| *distance <= reach)
            .collect();
        missing.sort_by(|a, b| a.0.total_cmp(&b.0));
        let all = self.pages.is_empty();
        for (number, (distance, key)) in missing.into_iter().enumerate() {
            if !all && number > 0 && distance > sight.near {
                break;
            }
            let started = std::time::Instant::now();
            if !self.put(device, queue, key, world, grass, shown) {
                println!("grass: no room on the GPU for more cells; the farthest have no grass");
                self.full = true;
                break;
            }
            self.brought.0 += 1;
            self.brought.1 += started.elapsed().as_secs_f64();
        }
    }

    /// Puts the places of a cell on the GPU; false when there is no room.
    fn put(
        &mut self,
        device: &wgpu::Device,
        queue: &nirender_wgpu::queue::Queue,
        key: (i32, i32),
        world: &World,
        grass: &[GrassPlace],
        shown: &[u8],
    ) -> bool {
        let cell = &world.grass_cells[&key];
        let mut items: Vec<Item> = Vec::with_capacity(cell.places.len());
        let mut tiles = Vec::with_capacity(cell.tiles.len());
        for tile in &cell.tiles {
            let first = items.len() as u32;
            for &index in &cell.places[tile.range()] {
                let place = &grass[index as usize];
                if place.size == 0 || hidden(shown, place.group) {
                    continue;
                }
                let record = grass_record(&world_matrix(place.position, place.rotation, place.scale));
                items.extend(
                    (place.first_subset..place.first_subset + place.subset_count).map(|subset| Item {
                        record,
                        radius: place.radius,
                        rank: Thin::rank(index),
                        slot: self.slots[&subset],
                        size: place.part(),
                    }),
                );
            }
            let mut slots: Vec<u32> = items[first as usize..].iter().map(|item| item.slot).collect();
            slots.sort_unstable();
            slots.dedup();
            tiles.push((first..items.len() as u32, slots));
        }
        let count = items.len() as u32;
        let range = match self.ranges.take(count) {
            Some(range) => range,
            None => {
                let old = self.ranges.size();
                let size = old.saturating_mul(2).max(old.saturating_add(count)).min(self.most_items);
                if size < old.saturating_add(count) {
                    return false;
                }
                let larger = items_buffer(device, size);
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("grass, the places grow"),
                });
                encoder.copy_buffer_to_buffer(&self.items, 0, &larger, 0, self.items.size());
                nirender_wgpu::gpu::submit(queue, [encoder.finish()]);
                self.items = larger;
                self.ranges.grow_to(size);
                for call in &mut self.calls {
                    call.group = None;
                }
                let Some(range) = self.ranges.take(count) else { return false };
                range
            }
        };
        queue.write_buffer(
            &self.items,
            range.start as u64 * size_of::<Item>() as u64,
            bytemuck::cast_slice(&items),
        );
        for (tile, _) in &mut tiles {
            *tile = tile.start + range.start..tile.end + range.start;
        }
        self.pages.insert(key, Page { items: range, tiles });
        true
    }

    /// Puts the choice of the grass for `sight` into `encoder`, which goes to the GPU before the
    /// draws. `subset` gives the number of indexes of a subset on the GPU, and whether its normals
    /// are bent. Returns the slots of the subsets to draw ([`draw`](Self::draw)).
    pub fn choose(
        &mut self,
        device: &wgpu::Device,
        queue: &nirender_wgpu::queue::Queue,
        encoder: &mut wgpu::CommandEncoder,
        call: usize,
        world: &World,
        sight: &Sight,
        subset: impl Fn(u32) -> Option<(u32, bool)>,
    ) -> Vec<u32> {
        // A place wholly before the far plane is behind the same plane turned round.
        let mut planes = [[0.0, 0.0, 0.0, 1.0]; 7];
        planes[..6].copy_from_slice(&sight.planes);
        if let Some(past) = sight.past {
            planes[6] = past.map(|value| -value);
        }
        // Without far grass nothing thins out, also not a piece that reaches past the range.
        let (start, growth) = if sight.end > sight.near {
            (sight.near, Thin::new(sight.near, sight.end).growth())
        } else {
            (f32::MAX, 1.0)
        };
        self.chunks.clear();
        self.used.fill(false);
        for key in cells_around(sight.eye, sight.end) {
            let (Some(page), Some(cell)) = (self.pages.get(&key), world.grass_cells.get(&key)) else {
                continue;
            };
            for (tile, (items, slots)) in cell.tiles.iter().zip(&page.tiles) {
                if items.is_empty() || tile.misses(sight.eye, sight.end, &planes, growth) {
                    continue;
                }
                self.chunks.extend(
                    items
                        .clone()
                        .step_by(GROUP as usize)
                        .map(|first| [first, GROUP.min(items.end - first)]),
                );
                for slot in slots {
                    self.used[*slot as usize] = true;
                }
            }
        }
        self.chunks.truncate(CHUNKS);
        if self.chunks.is_empty() {
            return Vec::new();
        }
        let mut changed = false;
        let mut draws = Vec::new();
        for (slot, id) in self.subsets.iter().enumerate().filter(|(slot, _)| self.used[*slot]) {
            let values = subset(*id).map_or([0; 2], |(indexes, bent)| [indexes, bent as u32]);
            changed |= std::mem::replace(&mut self.table[slot], values) != values;
            if values[0] > 0 {
                draws.push(slot as u32);
            }
        }
        if changed {
            queue.write_buffer(&self.table_buffer, 0, bytemuck::cast_slice(&self.table));
        }
        let call = &mut self.calls[call];
        queue.write_buffer(&call.chunks, 0, bytemuck::cast_slice(&self.chunks));
        queue.write_buffer(
            &call.uniforms,
            0,
            bytemuck::bytes_of(&Uniforms {
                planes,
                eye: [sight.eye[0], sight.eye[1], sight.eye[2], 0.0],
                range: [sight.end, start, 0.0, 0.0],
                counts: [self.subsets.len() as u32, 0, 0, 0],
            }),
        );
        let buffers = [
            &call.uniforms,
            &self.items,
            &call.chunks,
            &self.table_buffer,
            &call.flags,
            &call.counts,
            &call.draws,
            &call.records,
        ];
        let layout = &self.layout;
        let group = call.group.get_or_insert_with(|| {
            let entries = buffers.iter().enumerate().map(|(binding, buffer)| wgpu::BindGroupEntry {
                binding: binding as u32,
                resource: buffer.as_entire_binding(),
            });
            device.counted_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("grass, cull"),
                layout,
                entries: &entries.collect::<Vec<_>>(),
            })
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("grass, cull"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &*group, &[]);
        pass.set_pipeline(&self.cull);
        pass.dispatch_workgroups(self.chunks.len() as u32, 1, 1);
        pass.set_pipeline(&self.sums);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&self.scatter);
        pass.dispatch_workgroups(self.chunks.len() as u32, 1, 1);
        draws
    }

    /// The records of a call, for the vertex buffer of the places.
    pub fn records(&self, call: usize) -> &wgpu::Buffer {
        &self.calls[call].records
    }

    /// Draws a subset of a call: its vertices, indexes and texture are set.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'static>, call: usize, slot: u32) {
        pass.draw_indexed_indirect(&self.calls[call].draws, slot as u64 * DRAW);
    }

    /// The bytes of the places on the GPU, and the cells that have them.
    pub fn size(&self) -> (u64, usize) {
        (self.items.size(), self.pages.len())
    }

    /// The cells brought since the last time, and the seconds that they took on the CPU.
    pub fn take_brought(&mut self) -> (u64, f64) {
        std::mem::take(&mut self.brought)
    }

    /// The records, the triangles and the records past the limit of both calls since the last
    /// time, which starts them again. It waits for the GPU.
    pub fn take_stats(&self, device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue) -> [[u64; 3]; 2] {
        let size = STATS as u64 * 4;
        let start = self.subsets.len() as u64 * 8;
        core::array::from_fn(|call| {
            let counts = &self.calls[call].counts;
            let words: Vec<u32> = read_buffer(device, queue, counts, start, size, true);
            if words.len() < STATS {
                return [0; 3];
            }
            [words[0] as u64, words[1] as u64 | (words[2] as u64) << 32, words[3] as u64]
        })
    }
}

/// The words of a part of a buffer, which is then set to 0 with `clear`. It waits for the GPU.
fn read_buffer<T: Pod>(
    device: &wgpu::Device,
    queue: &nirender_wgpu::queue::Queue,
    buffer: &wgpu::Buffer,
    start: u64,
    size: u64,
    clear: bool,
) -> Vec<T> {
    let read = device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("grass, read"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("grass, read"),
    });
    encoder.copy_buffer_to_buffer(buffer, start, &read, 0, size);
    if clear {
        encoder.clear_buffer(buffer, start, Some(size));
    }
    nirender_wgpu::gpu::submit(queue, [encoder.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    nirender_wgpu::gpu::poll(device, wgpu::PollType::wait_indefinitely());
    match read.slice(..).get_mapped_range() {
        Ok(data) => bytemuck::pod_collect_to_vec(&data),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
impl GrassGpu {
    /// The chosen records of a call: the subset and the 16 numbers of each.
    pub fn chosen(&self, device: &wgpu::Device, queue: &nirender_wgpu::queue::Queue, call: usize) -> Vec<(u32, [f32; 16])> {
        let buffers = &self.calls[call];
        let draws: Vec<[u32; 5]> = read_buffer(device, queue, &buffers.draws, 0, buffers.draws.size(), false);
        let records: Vec<[f32; 16]> = read_buffer(device, queue, &buffers.records, 0, buffers.records.size(), false);
        draws
            .iter()
            .zip(&self.subsets)
            .flat_map(|(draw, subset)| {
                let first = draw[4] as usize;
                records[first..first + draw[1] as usize]
                    .iter()
                    .map(|record| (*subset, *record))
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    /// The structs of the buffers have the fields of the shader's. The shader has the record of an item
    /// as three rows.
    #[test]
    fn the_structs_of_the_cull_have_the_fields_of_their_wgsl() {
        use super::{Item, Uniforms};
        use crate::renderer::shared_structs::{assert_shared, rust_fields, wgsl_struct};
        assert_shared!(super::SHADER, "Cull", Uniforms: planes, eye, range, counts);
        let record = std::mem::offset_of!(Item, record);
        let mut fields: Vec<_> = (0..3).map(|row| (format!("row{row}"), record + row * 16, 16)).collect();
        fields.extend(rust_fields!(Item: radius, rank, slot, size));
        assert_eq!(wgsl_struct(super::SHADER, "Item"), (fields, size_of::<Item>()));
    }

    /// The compute shader compiles as the device checks it, and its draw has the size of the buffer's.
    #[test]
    fn the_cull_shader_of_the_grass_is_valid() {
        use nirender_wgpu::wgpu::naga::TypeInner;
        let module = crate::renderer::shader_check::check("grass, cull", &super::source()).unwrap();
        let span = |name: &str| {
            module.types.iter().find_map(|(_, kind)| match &kind.inner {
                TypeInner::Struct { span, .. } if kind.name.as_deref() == Some(name) => Some(*span as usize),
                _ => None,
            })
        };
        assert_eq!(span("Draw"), Some(super::DRAW as usize));
        assert!(super::SHADER.contains(&format!("RECORDS = {}u", super::RECORDS)));
        assert!(super::SHADER.contains(&format!("GROUP = {}u", super::GROUP)));
    }
}
