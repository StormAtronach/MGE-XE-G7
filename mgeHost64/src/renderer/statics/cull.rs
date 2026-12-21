//! The distant statics chosen and drawn from the GPU.
//!
//! The geometry of the statics that the draws use is in pools, one for each texture: a vertex
//! buffer and an index buffer with the subsets one after the other. A draw of a pool names its
//! subset by the first index and the first vertex, and its place by the first instance, so one
//! call draws all the places of a texture that are in view.
//!
//! The places of a world space are in a list on the GPU, sorted by texture, subset and place:
//! the order of the draws of the CPU. For each set of a frame (the main view, the mirror, the
//! four cascades of the shadow map) two compute passes choose the places:
//!
//! - `cull`, one thread for each place: the vis group, the subset on the GPU, the band of its
//!   tier and the end of the fog, the handoff to the game, the view, and the level of detail,
//!   as the loop of the CPU has them. It writes the triangles of the place, or 0.
//! - `compact`, one workgroup for each texture: a prefix sum over the places of the texture in
//!   the order of the list, which writes the indirect draws of the places with triangles one
//!   after the other, and their count. The order does not change from frame to frame.
//!
//! The draws are `multi_draw_indexed_indirect_count` calls, one for each texture.

use bytemuck::{Pod, Zeroable};
use nirender_wgpu::objects::Create;
use nirender_wgpu::ranges::Ranges;
use nirender_wgpu::wgpu;

/// The bytes of a vertex of a statics file.
const VERTEX: u64 = super::VERTEX as u64;
/// The places of a workgroup.
const GROUP: u32 = 256;
/// The first size of a pool, in vertices and in indexes.
const FIRST_VERTICES: u32 = 1 << 18;
const FIRST_INDEXES: u32 = 1 << 20;
/// The bytes of a draw's arguments, the shader's `Draw`: wgpu's indexed indirect arguments.
const DRAW: u64 = size_of::<wgpu::util::DrawIndexedIndirectArgs>() as u64;

/// The place of a subset in the pool of its texture.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub texture: u32,
    pub base_vertex: u32,
    pub first_index: u32,
    vertex_count: u32,
    /// The indexes in the pool: the indexes of the subset, made even.
    index_count: u32,
}

/// A pool: its ranges are in units, vertices or indexes (nirender's [`Ranges`], W773).
struct Pool {
    vertices: wgpu::Buffer,
    indexes: wgpu::Buffer,
    vertex_ranges: Ranges,
    index_ranges: Ranges,
}

/// The pools of the textures.
pub struct Pools {
    pools: Vec<Option<Pool>>,
    /// The largest buffer of the device.
    max_bytes: u64,
    /// The slots that went in this frame: the draws recorded in this frame can still read them.
    /// They are free at the start of the next frame.
    pending: Vec<Slot>,
    /// The bytes of the buffers of the pools.
    pub bytes: u64,
}

impl Pools {
    pub fn new(textures: usize, device: &wgpu::Device) -> Pools {
        Pools {
            pools: (0..textures).map(|_| None).collect(),
            max_bytes: device.limits().max_buffer_size,
            pending: Vec::new(),
            bytes: 0,
        }
    }

    /// The vertex and index buffers of a texture, when it has a pool.
    pub fn buffers(&self, texture: u32) -> Option<(&wgpu::Buffer, &wgpu::Buffer)> {
        self.pools
            .get(texture as usize)?
            .as_ref()
            .map(|pool| (&pool.vertices, &pool.indexes))
    }

    /// Puts the vertices and the indexes of a subset into the pool of its texture. [`None`] when
    /// the pool cannot grow to hold it (the largest buffer of the device).
    pub fn put(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: u32,
        vertices: &[u8],
        indexes: &[u8],
    ) -> Option<Slot> {
        let vertex_count = (vertices.len() as u64 / VERTEX) as u32;
        let index_count = (indexes.len() as u32 / 2 + 1) & !1;
        let pool = self.pools.get_mut(texture as usize)?;
        if pool.is_none() {
            let vertex_capacity = FIRST_VERTICES.max(vertex_count.next_power_of_two());
            let index_capacity = FIRST_INDEXES.max(index_count.next_power_of_two());
            *pool = Some(Pool {
                vertices: pool_buffer(device, vertex_capacity as u64 * VERTEX, wgpu::BufferUsages::VERTEX),
                indexes: pool_buffer(device, index_capacity as u64 * 2, wgpu::BufferUsages::INDEX),
                vertex_ranges: Ranges::new(vertex_capacity),
                index_ranges: Ranges::new(index_capacity),
            });
            self.bytes += vertex_capacity as u64 * VERTEX + index_capacity as u64 * 2;
        }
        let pool = pool.as_mut()?;
        let base_vertex = match pool.vertex_ranges.take(vertex_count) {
            Some(range) => range.start,
            None => {
                let grown = grow(
                    device,
                    queue,
                    &mut pool.vertices,
                    &mut pool.vertex_ranges,
                    vertex_count,
                    VERTEX,
                    self.max_bytes,
                )?;
                self.bytes += grown;
                pool.vertex_ranges.take(vertex_count)?.start
            }
        };
        let first_index = match pool.index_ranges.take(index_count) {
            Some(range) => range.start,
            None => match grow(
                device,
                queue,
                &mut pool.indexes,
                &mut pool.index_ranges,
                index_count,
                2,
                self.max_bytes,
            ) {
                Some(grown) => {
                    self.bytes += grown;
                    pool.index_ranges.take(index_count)?.start
                }
                None => {
                    pool.vertex_ranges.give(base_vertex..base_vertex + vertex_count);
                    return None;
                }
            },
        };
        queue.write_buffer(&pool.vertices, base_vertex as u64 * VERTEX, vertices);
        if indexes.len() % 4 == 0 {
            queue.write_buffer(&pool.indexes, first_index as u64 * 2, indexes);
        } else {
            let mut padded = indexes.to_vec();
            padded.extend_from_slice(&[0, 0]);
            queue.write_buffer(&pool.indexes, first_index as u64 * 2, &padded);
        }
        Some(Slot {
            texture,
            base_vertex,
            first_index,
            vertex_count,
            index_count,
        })
    }

    /// Room in the pool of a texture for this many more vertices and indexes (the indexes of
    /// each subset made even), in one growth to that size and not in doublings: for the
    /// subsets that are all asked for at once (`distant_land.statics_residency = "all"`). A
    /// subset that then finds no free range of its size grows the pool as before.
    pub fn reserve(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: u32,
        vertex_count: u32,
        index_count: u32,
    ) {
        let Some(pool) = self.pools.get_mut(texture as usize) else {
            return;
        };
        if pool.is_none() {
            // Multiples of 4 units, as `grow_to` makes them.
            let vertex_capacity = FIRST_VERTICES.max((vertex_count + 3) & !3);
            let index_capacity = FIRST_INDEXES.max((index_count + 3) & !3);
            *pool = Some(Pool {
                vertices: pool_buffer(device, vertex_capacity as u64 * VERTEX, wgpu::BufferUsages::VERTEX),
                indexes: pool_buffer(device, index_capacity as u64 * 2, wgpu::BufferUsages::INDEX),
                vertex_ranges: Ranges::new(vertex_capacity),
                index_ranges: Ranges::new(index_capacity),
            });
            self.bytes += vertex_capacity as u64 * VERTEX + index_capacity as u64 * 2;
            return;
        }
        let Some(pool) = pool.as_mut() else { return };
        let (free_vertices, free_indexes) = (pool.vertex_ranges.free_units(), pool.index_ranges.free_units());
        if vertex_count > free_vertices {
            let capacity = pool.vertex_ranges.size() as u64 + (vertex_count - free_vertices) as u64;
            if let Some(grown) = grow_to(
                device,
                queue,
                &mut pool.vertices,
                &mut pool.vertex_ranges,
                capacity,
                VERTEX,
                self.max_bytes,
            ) {
                self.bytes += grown;
            }
        }
        if index_count > free_indexes {
            let capacity = pool.index_ranges.size() as u64 + (index_count - free_indexes) as u64;
            if let Some(grown) = grow_to(
                device,
                queue,
                &mut pool.indexes,
                &mut pool.index_ranges,
                capacity,
                2,
                self.max_bytes,
            ) {
                self.bytes += grown;
            }
        }
    }

    /// The slot of a subset that left the GPU: free from the next frame on.
    pub fn remove(&mut self, slot: Slot) {
        self.pending.push(slot);
    }

    /// The start of a frame: the slots that went in the frame before are free. Returns the
    /// textures whose pools got room.
    pub fn next_frame(&mut self) -> Vec<u32> {
        let mut freed = Vec::new();
        for slot in self.pending.drain(..) {
            if let Some(Some(pool)) = self.pools.get_mut(slot.texture as usize) {
                pool.vertex_ranges
                    .give(slot.base_vertex..slot.base_vertex + slot.vertex_count);
                pool.index_ranges.give(slot.first_index..slot.first_index + slot.index_count);
                if !freed.contains(&slot.texture) {
                    freed.push(slot.texture);
                }
            }
        }
        freed
    }
}

fn pool_buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.counted_buffer(&wgpu::BufferDescriptor {
        label: Some("distant statics, a pool"),
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// A larger buffer for a pool, with the bytes of the old one: a quarter larger, or more when
/// `needed` does not fit in that. Not twice the size: a pool of the merged subsets of one
/// texture reaches gigabytes, and a doubling then leaves as much unused (records entry 166).
/// Gives the bytes added.
fn grow(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    ranges: &mut Ranges,
    needed: u32,
    unit: u64,
    max_bytes: u64,
) -> Option<u64> {
    let old = ranges.size() as u64;
    let wanted = old + (old / 4).max(needed as u64);
    if wanted.min(max_bytes / unit).min(u32::MAX as u64) < old + needed as u64 {
        return None;
    }
    grow_to(device, queue, buffer, ranges, wanted, unit, max_bytes)
}

/// A capacity of a pool in units: a multiple of 4 units, at most the largest buffer of the
/// device. A copy of a buffer and its size must be a multiple of 4 bytes, and an index is 2:
/// a copy that is not fails as a GPU error, and the pool then loses its subsets (records entry
/// 166).
fn aligned_capacity(capacity: u64, unit: u64, max_bytes: u64) -> u32 {
    let most = (max_bytes / unit).min(u32::MAX as u64) & !3;
    (((capacity + 3) & !3).min(most)) as u32
}

/// A buffer for a pool of `capacity` units (at most the largest buffer of the device), with
/// the bytes of the old one. Gives the bytes added; [`None`] when it would not be larger.
fn grow_to(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    ranges: &mut Ranges,
    capacity: u64,
    unit: u64,
    max_bytes: u64,
) -> Option<u64> {
    let old = ranges.size();
    let capacity = aligned_capacity(capacity, unit, max_bytes);
    if capacity <= old {
        return None;
    }
    let larger = pool_buffer(
        device,
        capacity as u64 * unit,
        buffer.usage() & (wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX),
    );
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("distant statics, a pool grows"),
    });
    encoder.copy_buffer_to_buffer(buffer, 0, &larger, 0, old as u64 * unit);
    nirender_wgpu::gpu::submit(queue, [encoder.finish()]);
    *buffer = larger;
    ranges.grow_to(capacity);
    Some((capacity - old) as u64 * unit)
}

/// A place on the GPU.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Place {
    pub center: [f32; 3],
    pub radius: f32,
    pub subset: u32,
    pub tier: u32,
    pub group: u32,
    pub _pad: u32,
}

/// A subset on the GPU: where it is in its pool, and its triangles for each level of detail.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Subset {
    pub first_index: u32,
    pub base_vertex: u32,
    pub faces: [u32; 3],
    pub resident: u32,
    pub _pad: [u32; 2],
}

/// The values of a set for the compute passes.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct CullUniforms {
    pub planes: [[f32; 4]; 6],
    pub eye: [f32; 4],
    /// The ends of the three tiers, and the end of the fog.
    pub bands: [f32; 4],
    /// x: the distance before which a static is gone (the handoff). y: 0, read by no shader. z:
    /// the least level of detail of the set's places (0, 1 or 2; [`super::raised_faces`]).
    pub limits: [f32; 4],
    /// x: the places in the list. y: the textures (the place of the counts of the work). z:
    /// the rule of the loaded cells (`LoadedCells` of statics.rs: 0 none, 1 count, 2 count and
    /// skip).
    pub counts: [u32; 4],
    /// The loaded cells of the rule: min x, min y, max x, max y.
    pub loaded: [f32; 4],
    /// The marked cells (`LoadedCells::marked` of statics.rs): the origin cell, the mask of the 3 x 3
    /// cells, and 0.
    pub marks: [i32; 4],
}

/// The counts of the work of a set, on the GPU: places visited, out of their band, out of the
/// view, not on the GPU, drawn, triangles (the low word), of hidden groups, triangles (the high
/// word); the places in the loaded cells that draw or that the rule skips, their triangles (the
/// low word, the high word); the places that the marked cells skip, their triangles (the low
/// word, the high word).
pub const STATS: usize = 14;

/// The cull's shader: [`SHADER`] with the side of a cell (`renderer::cell_wgsl`).
fn shader() -> String {
    format!("{}{SHADER}", crate::renderer::cell_wgsl())
}

const SHADER: &str = "
struct Cull {
    planes: array<vec4f, 6>,
    eye: vec4f,
    bands: vec4f,
    limits: vec4f,
    counts: vec4u,
    loaded: vec4f,
    marks: vec4i,
}
struct Place {
    center: vec3f,
    radius: f32,
    subset: u32,
    tier: u32,
    group: u32,
    pad: u32,
}
struct Subset {
    first_index: u32,
    base_vertex: u32,
    faces0: u32,
    faces1: u32,
    faces2: u32,
    resident: u32,
    pad0: u32,
    pad1: u32,
}
struct Draw {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}
@group(0) @binding(0) var<uniform> c: Cull;
@group(0) @binding(1) var<storage, read> places: array<Place>;
@group(0) @binding(2) var<storage, read> subsets: array<Subset>;
@group(0) @binding(3) var<storage, read> groups: array<u32>;
@group(0) @binding(4) var<storage, read> list: array<u32>;
@group(0) @binding(5) var<storage, read> buckets: array<vec2u>;
@group(0) @binding(6) var<storage, read_write> flags: array<u32>;
@group(0) @binding(7) var<storage, read_write> draws: array<Draw>;
// The draws of each texture, then the counts of the work (`STATS`, from c.counts.y on).
@group(0) @binding(8) var<storage, read_write> counts: array<atomic<u32>>;

// The place is in the loaded cells of the rule (`c.counts.z`, the area `c.loaded`): the helper's
// table casts the game's shapes there.
fn in_loaded_cells(center: vec3f) -> bool {
    return c.counts.z != 0u && all(center.xy >= c.loaded.xy) && all(center.xy < c.loaded.zw);
}

// The place is inside one marked cell (`c.marks`), with the margin of the map camera's view at
// its top: as `LoadedCells::marked` of statics.rs.
fn in_marked_cell(center: vec3f, radius: f32) -> bool {
    let mask = u32(c.marks.z);
    if mask == 0u {
        return false;
    }
    let margin = radius + CELL_SIDE / 2.0 * max(center.z + radius, 0.0) / 1.0e6;
    let low = vec2i(floor((center.xy - vec2f(margin)) / CELL_SIDE));
    let high = vec2i(floor((center.xy + vec2f(margin)) / CELL_SIDE));
    if any(low != high) {
        return false;
    }
    let cell = low - c.marks.xy;
    if any(cell < vec2i(0)) || any(cell > vec2i(2)) {
        return false;
    }
    return ((mask >> u32(3 * cell.y + cell.x)) & 1u) != 0u;
}

fn level_faces(s: Subset, level: u32) -> u32 {
    if level == 0u {
        return s.faces0;
    }
    if level == 1u {
        return s.faces1;
    }
    return s.faces2;
}

@compute @workgroup_size(256)
fn cull(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if i >= c.counts.x {
        return;
    }
    flags[i] = 0u;
    let place = places[list[i]];
    if place.group != 0u && place.group < arrayLength(&groups) && groups[place.group] == 0u {
        atomicAdd(&counts[c.counts.y + 6u], 1u);
        return;
    }
    atomicAdd(&counts[c.counts.y + 0u], 1u);
    let s = subsets[place.subset];
    if s.resident == 0u {
        atomicAdd(&counts[c.counts.y + 3u], 1u);
        return;
    }
    let range = length(place.center - c.eye.xyz);
    let band_end = min(c.bands[place.tier], c.bands.w);
    if range > band_end + place.radius || range + place.radius < c.limits.x {
        atomicAdd(&counts[c.counts.y + 1u], 1u);
        return;
    }
    for (var k = 0u; k < 6u; k++) {
        let p = c.planes[k];
        if dot(p.xyz, place.center) + p.w < -place.radius {
            atomicAdd(&counts[c.counts.y + 2u], 1u);
            return;
        }
    }
    var level = 2u;
    if range <= c.bands.x + place.radius {
        level = 0u;
    } else if range <= c.bands.y + place.radius {
        level = 1u;
    }
    var faces = level_faces(s, level);
    // The set's least level (`raised_faces` of statics.rs): a place that draws takes at least
    // that level; a level with no triangles keeps the next finer one, never finer than the
    // level of the range.
    let least = u32(c.limits.z);
    if faces != 0u && least > level {
        var raised = least;
        while level_faces(s, raised) == 0u && raised > level {
            raised -= 1u;
        }
        faces = level_faces(s, raised);
    }
    if faces != 0u && in_marked_cell(place.center, place.radius) {
        atomicAdd(&counts[c.counts.y + 11u], 1u);
        let low_marked = atomicAdd(&counts[c.counts.y + 12u], faces);
        if low_marked > 0xffffffffu - faces {
            atomicAdd(&counts[c.counts.y + 13u], 1u);
        }
        return;
    }
    if faces != 0u && in_loaded_cells(place.center) {
        atomicAdd(&counts[c.counts.y + 8u], 1u);
        let low_loaded = atomicAdd(&counts[c.counts.y + 9u], faces);
        if low_loaded > 0xffffffffu - faces {
            atomicAdd(&counts[c.counts.y + 10u], 1u);
        }
        if c.counts.z == 2u {
            return;
        }
    }
    if faces != 0u {
        flags[i] = faces;
        atomicAdd(&counts[c.counts.y + 4u], 1u);
        // The triangles in two words: the low word, and its carry in the high word (7).
        let low = atomicAdd(&counts[c.counts.y + 5u], faces);
        if low > 0xffffffffu - faces {
            atomicAdd(&counts[c.counts.y + 7u], 1u);
        }
    }
}

var<workgroup> scan: array<u32, 256>;
var<workgroup> base: u32;

@compute @workgroup_size(256)
fn compact(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) t: u32) {
    let bucket = buckets[group.x];
    if t == 0u {
        base = 0u;
    }
    workgroupBarrier();
    for (var chunk = 0u; chunk < bucket.y; chunk += 256u) {
        let j = chunk + t;
        var faces = 0u;
        if j < bucket.y {
            faces = flags[bucket.x + j];
        }
        let v = select(0u, 1u, faces != 0u);
        scan[t] = v;
        workgroupBarrier();
        for (var offset = 1u; offset < 256u; offset *= 2u) {
            var add = 0u;
            if t >= offset {
                add = scan[t - offset];
            }
            workgroupBarrier();
            scan[t] += add;
            workgroupBarrier();
        }
        let start = base;
        if v == 1u {
            let instance = list[bucket.x + j];
            let s = subsets[places[instance].subset];
            draws[bucket.x + start + scan[t] - 1u] = Draw(faces * 3u, 1u, s.first_index, i32(s.base_vertex), instance);
        }
        workgroupBarrier();
        if t == 255u {
            base = start + scan[255];
        }
        workgroupBarrier();
    }
    if t == 0u {
        atomicStore(&counts[group.x], base);
    }
}
";

/// The buffers of one set for the compute passes and the draws.
struct SetBuffers {
    uniforms: wgpu::Buffer,
    draws: wgpu::Buffer,
    /// The draws of each texture, then the counts of the work.
    counts: wgpu::Buffer,
    group: wgpu::BindGroup,
    /// The bytes of the set's buffers on the GPU.
    bytes: u64,
}

/// The sets that a list has from the start: the main view, the mirror and the four cascades
/// of the shadow map. The sets of the views of their own come with [`Culling::ensure_set`].
const FIXED_SETS: usize = super::FIXED_SETS;

/// The bytes of the buffers of one set of a list of `length` places and `textures` textures:
/// the flags and the draws have a slot for each place (24 bytes), and the counts have a word for
/// each texture and the work counts.
pub fn set_bytes(length: u32, textures: usize) -> u64 {
    u64::from(length.max(1)) * 24 + (textures + STATS) as u64 * 4
}

/// The list of the places of a world space, by texture.
struct WorldList {
    name: Vec<u8>,
    list: wgpu::Buffer,
    buckets: wgpu::Buffer,
    /// Start and length in the list for each texture.
    ranges: Vec<(u32, u32)>,
    length: u32,
    /// By the number of the set; `None` for a set of the views of their own that is not made
    /// (a place that no view holds yet, a spare that was freed).
    sets: Vec<Option<SetBuffers>>,
}

/// The compute passes and their buffers.
pub struct Culling {
    layout: wgpu::BindGroupLayout,
    cull: wgpu::ComputePipeline,
    compact: wgpu::ComputePipeline,
    places: wgpu::Buffer,
    pub subsets: wgpu::Buffer,
    groups: wgpu::Buffer,
    world: Option<WorldList>,
    textures: usize,
}

/// True when the device can choose and draw the statics from the GPU.
pub fn supported(device: &wgpu::Device) -> bool {
    device
        .features()
        .contains(wgpu::Features::INDIRECT_FIRST_INSTANCE | wgpu::Features::MULTI_DRAW_INDIRECT_COUNT)
}

impl Culling {
    pub fn new(device: &wgpu::Device, places: &[Place], subset_count: usize, textures: usize) -> Culling {
        let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("distant statics, cull"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(1, true),
                storage(2, true),
                storage(3, true),
                storage(4, true),
                storage(5, true),
                storage(6, false),
                storage(7, false),
                storage(8, false),
            ],
        });
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("distant statics, cull"),
            source: wgpu::ShaderSource::Wgsl(shader().into()),
        });
        let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("distant statics, cull"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let make = |entry: &str| {
            device.counted_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("distant statics, cull"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let places_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("distant statics, the places"),
            contents: if places.is_empty() {
                bytemuck::bytes_of(&[0u32; 8])
            } else {
                bytemuck::cast_slice(places)
            },
            usage: wgpu::BufferUsages::STORAGE,
        });
        let subsets = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("distant statics, the subsets"),
            size: (subset_count.max(1) * size_of::<Subset>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let groups = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("distant statics, the vis groups"),
            contents: bytemuck::bytes_of(&[1u32; 4]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        Culling {
            layout,
            cull: make("cull"),
            compact: make("compact"),
            places: places_buffer,
            subsets,
            groups,
            world: None,
            textures,
        }
    }

    /// The state of the vis groups: a value for each group, 0 for a hidden one; empty for all
    /// shown.
    pub fn set_groups(&mut self, device: &wgpu::Device, shown: &[u8]) {
        let values: Vec<u32> = if shown.is_empty() {
            vec![1; 4]
        } else {
            shown.iter().map(|&s| s as u32).collect()
        };
        self.groups = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("distant statics, the vis groups"),
            contents: bytemuck::cast_slice(&values),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        // The bind groups name the buffer: they are made again.
        if let Some(world) = self.world.take() {
            self.world = Some(self.make_world(
                device,
                world.name,
                &[],
                Some((world.list, world.buckets, world.ranges, world.length)),
            ));
        }
    }

    /// True when the list is that of this world space.
    pub fn has_world(&self, name: &[u8]) -> bool {
        self.world.as_ref().is_some_and(|world| world.name == name)
    }

    /// The list of a world space: `places` are the places of its statics sorted by texture,
    /// subset and place, with their texture.
    pub fn set_world(&mut self, device: &wgpu::Device, name: &[u8], places: &[(u32, u32)]) {
        if self.world.as_ref().is_some_and(|world| world.name == name) {
            return;
        }
        self.world = Some(self.make_world(device, name.to_vec(), places, None));
    }

    fn make_world(
        &self,
        device: &wgpu::Device,
        name: Vec<u8>,
        places: &[(u32, u32)],
        kept: Option<(wgpu::Buffer, wgpu::Buffer, Vec<(u32, u32)>, u32)>,
    ) -> WorldList {
        let (list, buckets, ranges, length) = kept.unwrap_or_else(|| {
            let mut ranges = vec![(0u32, 0u32); self.textures.max(1)];
            for (at, &(texture, _)) in places.iter().enumerate() {
                let range = &mut ranges[texture as usize];
                if range.1 == 0 {
                    range.0 = at as u32;
                }
                range.1 += 1;
            }
            let indexes: Vec<u32> = places.iter().map(|&(_, place)| place).collect();
            let list = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("distant statics, the places of a world space"),
                contents: if indexes.is_empty() {
                    bytemuck::bytes_of(&[0u32; 4])
                } else {
                    bytemuck::cast_slice(&indexes)
                },
                usage: wgpu::BufferUsages::STORAGE,
            });
            let pairs: Vec<[u32; 2]> = ranges.iter().map(|&(start, length)| [start, length]).collect();
            let buckets = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("distant statics, the textures of a world space"),
                contents: bytemuck::cast_slice(&pairs),
                usage: wgpu::BufferUsages::STORAGE,
            });
            (list, buckets, ranges, indexes.len() as u32)
        });
        let sets = (0..FIXED_SETS)
            .map(|_| Some(self.make_set(device, &list, &buckets, ranges.len(), length)))
            .collect();
        WorldList {
            name,
            list,
            buckets,
            ranges,
            length,
            sets,
        }
    }

    /// The buffers of one set of a world list: the values, the flags of the places, the draws
    /// and the counts. The flags and the draws have a slot for each place (24 bytes).
    fn make_set(
        &self,
        device: &wgpu::Device,
        list: &wgpu::Buffer,
        buckets: &wgpu::Buffer,
        textures: usize,
        length: u32,
    ) -> SetBuffers {
        let slots = u64::from(length.max(1));
        let make = |label: &str, size: u64, usage: wgpu::BufferUsages| {
            device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let uniforms = make(
            "distant statics, cull values",
            size_of::<CullUniforms>() as u64,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let flags = make(
            "distant statics, the triangles of each place",
            slots * 4,
            wgpu::BufferUsages::STORAGE,
        );
        let draws = make(
            "distant statics, the draws",
            slots * DRAW,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDIRECT,
        );
        let counts = make(
            "distant statics, the draws of each texture and the counts",
            (textures + STATS) as u64 * 4,
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        );
        let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("distant statics, cull of a world"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.places.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.subsets.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.groups.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: list.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: buckets.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: flags.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: draws.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: counts.as_entire_binding(),
                },
            ],
        });
        SetBuffers {
            uniforms,
            draws,
            counts,
            group,
            bytes: set_bytes(length, textures),
        }
    }

    /// Makes the buffers of the set `set` in the list of the world space, when it has none: a
    /// view of its own, which the frames with few of them do not pay for. Returns the bytes
    /// that this call made, 0 when the set was there or there is no world.
    pub fn ensure_set(&mut self, device: &wgpu::Device, set: usize) -> u64 {
        let Some(mut world) = self.world.take() else { return 0 };
        if world.sets.len() <= set {
            world.sets.resize_with(set + 1, || None);
        }
        let mut made = 0;
        if world.sets[set].is_none() {
            let buffers = self.make_set(device, &world.list, &world.buckets, world.ranges.len(), world.length);
            made = buffers.bytes;
            world.sets[set] = Some(buffers);
        }
        self.world = Some(world);
        made
    }

    /// Frees the buffers of the set `set` of a view of its own.
    pub fn release_set(&mut self, set: usize) {
        if let Some(buffers) = self.world.as_mut().and_then(|world| world.sets.get_mut(set)) {
            *buffers = None;
        }
    }

    /// True when the set `set` has its buffers in the list of the world space.
    pub fn has_set(&self, set: usize) -> bool {
        self.world
            .as_ref()
            .is_some_and(|world| world.sets.get(set).is_some_and(Option::is_some))
    }

    /// The bytes that a new set would take in the list of the world space now; 0 without a
    /// world.
    pub fn next_set_bytes(&self) -> u64 {
        self.world
            .as_ref()
            .map_or(0, |world| set_bytes(world.length, world.ranges.len()))
    }

    /// The bytes of the sets of the views of their own that exist (all sets from
    /// [`FIXED_SETS`] on).
    pub fn views_bytes(&self) -> u64 {
        self.world.as_ref().map_or(0, |world| {
            world.sets.iter().skip(FIXED_SETS).flatten().map(|set| set.bytes).sum()
        })
    }

    /// Runs the compute passes of a set in a command buffer of their own, before the commands
    /// of the frame that draw them.
    pub fn run(&self, scene: &nirender_wgpu::SceneView, set: usize, uniforms: &CullUniforms) {
        let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("distant statics, cull"),
        });
        let name = match set {
            0 => "distant statics: the GPU cull of the view",
            1 => "distant statics: the GPU cull of the mirror",
            _ => "distant statics: the GPU cull of a shadow layer",
        };
        let at = scene
            .commands
            .stamps()
            .begin(&mut encoder, name, nirender_wgpu::stamps::StampKind::Before);
        self.encode(scene.queue, &mut encoder, set, uniforms);
        scene.commands.stamps().end(&mut encoder, at);
        scene.commands.defer(encoder.finish());
    }

    /// Puts the compute passes of a set into `encoder`, which goes to the GPU before the
    /// commands that draw the set.
    pub fn encode(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, set: usize, uniforms: &CullUniforms) {
        let Some(world) = self.world.as_ref() else { return };
        let Some(buffers) = world.sets.get(set).and_then(Option::as_ref) else {
            return;
        };
        let mut values = *uniforms;
        values.counts[0] = world.length;
        values.counts[1] = world.ranges.len() as u32;
        queue.write_buffer(&buffers.uniforms, 0, bytemuck::bytes_of(&values));
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("distant statics, cull"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &buffers.group, &[]);
        if world.length > 0 {
            pass.set_pipeline(&self.cull);
            pass.dispatch_workgroups(world.length.div_ceil(GROUP), 1, 1);
        }
        pass.set_pipeline(&self.compact);
        pass.dispatch_workgroups(world.ranges.len() as u32, 1, 1);
    }

    /// Records the draws of a set: one indirect call for each texture with places. `bind`
    /// sets the texture of a texture and gives false when it has no pool.
    pub fn draw(
        &self,
        set: usize,
        pass: &mut wgpu::RenderPass<'static>,
        mut bind: impl FnMut(&mut wgpu::RenderPass<'static>, u32) -> bool,
    ) -> u32 {
        let Some(world) = self.world.as_ref() else { return 0 };
        let Some(buffers) = world.sets.get(set).and_then(Option::as_ref) else {
            return 0;
        };
        let mut calls = 0;
        for (texture, &(start, length)) in world.ranges.iter().enumerate() {
            if length == 0 || !bind(pass, texture as u32) {
                continue;
            }
            pass.multi_draw_indexed_indirect_count(
                &buffers.draws,
                start as u64 * DRAW,
                &buffers.counts,
                texture as u64 * 4,
                length,
            );
            calls += 1;
        }
        calls
    }

    /// Reads the counts of the sets since the last call, and sets them to 0. Waits for the GPU.
    /// A set with no buffers reads as zeros.
    pub fn take_stats(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<[u32; STATS]> {
        let Some(world) = self.world.as_ref() else { return Vec::new() };
        let size = STATS as u64 * 4;
        let read = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("distant statics, cull counts read"),
            size: size * world.sets.len() as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("distant statics, cull counts"),
        });
        for (at, buffers) in world.sets.iter().enumerate() {
            let Some(buffers) = buffers else { continue };
            let start = world.ranges.len() as u64 * 4;
            encoder.copy_buffer_to_buffer(&buffers.counts, start, &read, at as u64 * size, size);
            encoder.clear_buffer(&buffers.counts, start, Some(size));
        }
        nirender_wgpu::gpu::submit(queue, [encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        nirender_wgpu::gpu::poll(device, wgpu::PollType::wait_indefinitely());
        let Ok(data) = read.slice(..).get_mapped_range() else {
            return Vec::new();
        };
        let words: &[u32] = bytemuck::cast_slice(&data);
        words.chunks(STATS).map(|chunk| core::array::from_fn(|i| chunk[i])).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{CullUniforms, Culling, Place, Subset, wgpu};

    /// The compute shader of the cull compiles as the device checks it, with the 8 storage
    /// buffers of a stage that the limits allow.
    #[test]
    fn the_cull_shader_is_valid() {
        let module = crate::renderer::shader_check::check("distant statics, cull", &super::shader()).unwrap();
        for entry in ["cull", "compact"] {
            assert!(module.entry_points.iter().any(|e| e.name == *entry), "no entry {entry}");
        }
    }

    /// The shader's `Draw` has the fields of wgpu's indexed indirect arguments, in their order and
    /// at their offsets, and their size (W771, verdict 1039 C1): `draw` reads the buffer with
    /// that size for each draw.
    #[test]
    fn the_cull_shaders_draw_is_wgpus_indexed_indirect_args() {
        use wgpu::naga::TypeInner;
        let module = crate::renderer::shader_check::check("distant statics, cull", &super::shader()).unwrap();
        let (members, span) = module
            .types
            .iter()
            .find_map(|(_, kind)| match (&kind.inner, kind.name.as_deref()) {
                (TypeInner::Struct { members, span }, Some("Draw")) => Some((members, *span)),
                _ => None,
            })
            .expect("the struct Draw");
        let fields: Vec<(&str, u32)> = members.iter().map(|m| (m.name.as_deref().unwrap(), m.offset)).collect();
        let args = wgpu::util::DrawIndexedIndirectArgs {
            index_count: 1,
            instance_count: 2,
            first_index: 3,
            base_vertex: 4,
            first_instance: 5,
        };
        // The value of each field of wgpu's type, at the offset of the shader's field of that name.
        let bytes = args.as_bytes();
        let word = |offset: u32| u32::from_le_bytes(bytes[offset as usize..offset as usize + 4].try_into().unwrap());
        let expected = [
            "index_count",
            "instance_count",
            "first_index",
            "base_vertex",
            "first_instance",
        ];
        assert_eq!(fields.iter().map(|f| f.0).collect::<Vec<_>>(), expected);
        for (number, (_, offset)) in fields.iter().enumerate() {
            assert_eq!(word(*offset), number as u32 + 1, "{:?}", fields[number]);
        }
        assert_eq!(span as u64, super::DRAW);
    }

    /// W437 step 2: the least level of a set raises the level of the places that draw. A raised
    /// level with no triangles keeps the next finer one, never finer than the level of the range,
    /// and a place with no triangles at the level of its range draws nothing at any least level.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_least_level_raises_only_the_places_that_draw() {
        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
        // Three near places (the level of the range is 0) and one far place (level 2), all of tier 2,
        // in the middle of their cells in y.
        let place = |x: f32, subset: u32| Place {
            center: [x, 4096.0, 0.0],
            radius: 10.0,
            subset,
            tier: 2,
            group: 0,
            _pad: 0,
        };
        let places = [place(100.0, 0), place(100.0, 1), place(100.0, 2), place(10000.0, 1)];
        let subsets = [[100, 40, 10], [100, 40, 0], [100, 0, 0]].map(|faces| Subset {
            faces,
            resident: 1,
            ..Default::default()
        });
        let mut culling = Culling::new(&device, &places, subsets.len(), 1);
        queue.write_buffer(&culling.subsets, 0, bytemuck::cast_slice(&subsets));
        culling.set_world(&device, b"test", &[(0, 0), (0, 1), (0, 2), (0, 3)]);
        let set = 2;
        let drawn_marked = |least: f32, rule: u32, loaded: [f32; 4], marks: [i32; 4]| {
            let values = CullUniforms {
                planes: [[0.0, 0.0, 0.0, 1.0]; 6],
                eye: [0.0, 4096.0, 0.0, 0.0],
                bands: [1000.0, 5000.0, 1.0e6, 1.0e9],
                limits: [-1.0, 0.0, least, 0.0],
                counts: [0, 0, rule, 0],
                loaded,
                marks,
            };
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            culling.encode(&queue, &mut encoder, set, &values);
            queue.submit([encoder.finish()]);
            let counts = culling.take_stats(&device, &queue)[set];
            (counts[4], counts[5], counts[8], counts[9], counts[11], counts[12])
        };
        let drawn_loaded = |least: f32, rule: u32, loaded: [f32; 4]| {
            let (places, triangles, in_loaded, loaded_triangles, ..) = drawn_marked(least, rule, loaded, [0; 4]);
            (places, triangles, in_loaded, loaded_triangles)
        };
        let drawn = |least: f32| {
            let (places, triangles, ..) = drawn_loaded(least, 0, [0.0; 4]);
            (places, triangles)
        };
        // The level of the range: 100 + 100 + 100; the far place has no faces2.
        assert_eq!(drawn(0.0), (3, 300));
        // At least level 1: 40 + 40, and the third keeps its level 0 (no faces1).
        assert_eq!(drawn(1.0), (3, 180));
        // At least level 2: 10, then 40 (no faces2), then 100 (no faces2 or faces1).
        assert_eq!(drawn(2.0), (3, 150));
        // W437 8.1: the near places are in cell (0, 0), the far one in (1, 0). The count of the
        // loaded cells (0, 0) has the three near places; the skip counts them and draws none.
        // Loaded cells with only the far place count nothing: it draws nothing at its level.
        let near_cell = [0.0, 0.0, 8192.0, 8192.0];
        assert_eq!(drawn_loaded(0.0, 1, near_cell), (3, 300, 3, 300));
        assert_eq!(drawn_loaded(0.0, 2, near_cell), (0, 0, 3, 300));
        assert_eq!(drawn_loaded(0.0, 1, [8192.0, 0.0, 16384.0, 8192.0]), (3, 300, 0, 0));
        // W437 (e'): the marked cell (0, 0) of the grid from (-1, 0) skips the three near places
        // (x = 100, radius 10: inside the cell) before the count of the loaded cells.
        assert_eq!(drawn_marked(0.0, 1, near_cell, [-1, 0, 0b10, 0]), (0, 0, 0, 0, 3, 300));
        // Only cell (1, 0) marked: the far place has no triangles at its level, so nothing skips.
        assert_eq!(drawn_marked(0.0, 1, near_cell, [-1, 0, 0b100, 0]), (3, 300, 3, 300, 0, 0));
    }

    // The tests of the ranges of a pool are in nirender's host/src/ranges.rs since W773.

    #[test]
    fn a_pool_capacity_is_a_multiple_of_four_units_under_the_largest_buffer() {
        // 1638401 indexes would be an odd number of bytes over 4.
        assert_eq!(super::aligned_capacity(1_638_401, 2, 1 << 40), 1_638_404);
        assert_eq!(super::aligned_capacity(1_638_400, 2, 1 << 40), 1_638_400);
        // The largest buffer of 1 GB, 20 bytes a vertex: at most 53687088 vertices, a multiple of 4.
        assert_eq!(super::aligned_capacity(u32::MAX as u64, 20, 1 << 30), 53_687_088);
    }
}
