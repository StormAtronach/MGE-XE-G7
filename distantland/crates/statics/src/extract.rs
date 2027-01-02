//! NIF input adapter that builds intermediate distant statics from mesh files.

use std::sync::Arc;
use std::time::Instant;

use bstr::ByteSlice as _;
use glam::{Vec2, Vec3, Vec4};
use hashbrown::HashMap;
use minsphere::BoundingSphereScratch;
use rayon::prelude::*;
use str_utils::*;
use tes3::nif::*;

use crate::map_stack::stacked_subset;
use crate::mge_xe::distant_statics::StaticType;
use crate::model::{DistantStatic, Subset, UvBound, Vertex, passes_min_radius};
use crate::nif::*;
use crate::overrides::StaticOverrides;
use crate::usage::info::NodeStates;
use crate::vfs::ResolvedAsset;
use crate::{DistantStatics, UsageInfo, Vfs};
use distantland_foundation::identity::{ContentIdentity, MeshResolutionFact, MeshResolutionRule};
use tracing::*;

/// The key of a state of a mesh's switch node. No file name has a `|`.
fn node_state_key(mesh: &str, node: &str, state: usize) -> String {
    format!("{mesh}|{node}|{state}")
}

/// The states of each mesh with a switch node, by the key of the mesh.
pub fn node_states(distant_statics: &DistantStatics) -> HashMap<String, NodeStates> {
    let mut nodes: HashMap<String, NodeStates> = HashMap::new();
    for (key, static_) in distant_statics {
        let Some(state) = static_.node_state else { continue };
        let Some((mesh, (node, _))) = key
            .split_once('|')
            .and_then(|(mesh, rest)| Some((mesh, rest.rsplit_once('|')?)))
        else {
            continue;
        };
        let states = &mut nodes.entry_ref(mesh).or_insert_with(|| NodeStates::new(node)).states;
        states.resize(states.len().max(state as usize + 1), None);
        states[state as usize] = Some(key.clone());
    }
    nodes
}

/// Identity facts captured while consuming one requested NIF.
pub struct MeshConsumption {
    /// Normalized mesh key requested by usage scanning.
    pub requested_key: String,
    /// Content identity when the resolved source bytes were read.
    pub identity: Option<ContentIdentity>,
    /// VFS resolution decision when the requested mesh resolved.
    pub resolution: Option<MeshResolutionFact>,
}

/// Builds distant statics and retains source identity facts for each requested mesh.
pub fn create_distant_statics_with_identities(
    usage: &UsageInfo<'_>,
    vfs: &Vfs,
    min_radius: f32,
    door_size_multiplier: f32,
    overrides: &StaticOverrides,
) -> (DistantStatics, Vec<MeshConsumption>) {
    let (mut distant_statics, identities): (DistantStatics, Vec<MeshConsumption>) = {
        let span = tracing::info_span!(
            "statics.process_nifs",
            report = true,
            requested_mesh_count = usage.mesh_scale_maximums.len() as u64,
            generated_static_count = tracing::field::Empty,
            identity_read_hash_worker_us = tracing::field::Empty,
            nif_parse_extract_worker_us = tracing::field::Empty
        );
        let _guard = span.enter();
        let extracted = usage
            .mesh_scale_maximums
            .par_iter()
            .map(|(rel_path, max_scale)| {
                let kept = usage.kept_meshes.contains(rel_path);
                let mut extraction = DistantStatic::from_nif_with_identity(
                    rel_path,
                    vfs,
                    *max_scale,
                    if kept { 0.0 } else { min_radius },
                    usage.door_meshes.contains(rel_path),
                    door_size_multiplier,
                    usage.forced_meshes.contains(rel_path),
                    usage.lamp_meshes.contains(rel_path),
                    overrides,
                );
                if kept {
                    let states = extraction.switch.iter_mut().flat_map(|switch| &mut switch.states);
                    for distant_static in states.chain([&mut extraction.distant_static]).flatten() {
                        distant_static.kept_whatever_size = true;
                    }
                }
                (rel_path.to_string(), extraction)
            })
            .collect::<Vec<_>>();

        let mut distant_statics = DistantStatics::default();
        let mut identities = Vec::with_capacity(extracted.len());
        let mut identity_read_hash_worker_us = 0_u64;
        let mut nif_parse_extract_worker_us = 0_u64;
        for (rel_path, extraction) in extracted {
            identity_read_hash_worker_us = identity_read_hash_worker_us.saturating_add(extraction.identity_read_hash_us);
            nif_parse_extract_worker_us = nif_parse_extract_worker_us.saturating_add(extraction.parse_extract_us);
            if let Some(distant_static) = extraction.distant_static {
                distant_statics.insert(rel_path.clone(), distant_static);
            }
            if let Some(switch) = extraction.switch {
                for (state, distant_static) in switch.states.into_iter().enumerate() {
                    if let Some(distant_static) = distant_static {
                        distant_statics.insert(node_state_key(&rel_path, &switch.node, state), distant_static);
                    }
                }
            }
            identities.push(MeshConsumption {
                requested_key: rel_path,
                identity: extraction.identity,
                resolution: extraction.resolution,
            });
        }

        span.record("generated_static_count", distant_statics.len() as u64);
        span.record("identity_read_hash_worker_us", identity_read_hash_worker_us);
        span.record("nif_parse_extract_worker_us", nif_parse_extract_worker_us);
        (distant_statics, identities)
    };

    distant_statics.sort_unstable_keys();
    (distant_statics, identities)
}

/// Result of one NIF extraction with consumption-boundary identity facts.
pub struct NifExtraction {
    /// Generated distant static, absent when parsing, filtering, or extraction rejects the mesh.
    pub distant_static: Option<DistantStatic>,
    /// The states of the mesh's switch node, when a mod named it in `switch_nodes`. They are not in
    /// `distant_static`.
    pub switch: Option<SwitchStates>,
    /// Content identity when the resolved source bytes were read successfully.
    pub identity: Option<ContentIdentity>,
    /// VFS resolution decision, retained even when reading or extraction later fails.
    pub resolution: Option<MeshResolutionFact>,
    /// Sum-of-worker time spent resolving, reading, and hashing the mesh source.
    pub identity_read_hash_us: u64,
    /// Sum-of-worker time spent parsing and extracting the NIF after its bytes are available.
    pub parse_extract_us: u64,
}

/// What a switch node shows.
pub struct SwitchStates {
    /// The name of the node.
    pub node: String,
    /// `None` for a state that shows nothing.
    pub states: Vec<Option<DistantStatic>>,
}

fn elapsed_micros(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
}

pub fn inferred_static_type(rel_path: &str) -> StaticType {
    // Note: Separators are always normalized by the vfs.
    if rel_path.starts_with_ignore_ascii_case("grass\\") {
        StaticType::StaticGrass
    } else if rel_path.starts_with_ignore_ascii_case("trees\\") {
        StaticType::StaticTree
    } else if rel_path.starts_with_ignore_ascii_case("x\\") {
        StaticType::StaticBuilding
    } else {
        StaticType::StaticAuto
    }
}

pub fn resolve_static_type(rel_path: &str, force_generate: bool, overrides: &StaticOverrides) -> Option<StaticType> {
    let override_entry = overrides.mesh_overrides.get(rel_path);
    if let Some(ovr) = override_entry
        && ovr.ignore
        && !force_generate
    {
        return None;
    }

    Some(match override_entry {
        Some(ovr) if !matches!(ovr.static_type, StaticType::StaticAuto) => ovr.static_type,
        _ => inferred_static_type(rel_path),
    })
}

fn average_emissive(material: &NiMaterialProperty) -> f32 {
    material.emissive_color.element_sum() / 3.0
}

/// The least average emissive of a lamp's glowing part (its glass or its flame): the value of
/// the Worldspaces fork. Lamp meshes have 0.6 to 1 there; dark parts are near 0.
pub const LAMP_GLOW_EMISSIVE: f32 = 0.3;

/// Whether a shape is a glowing part of a lamp.
fn glows(geometry: &Geometry<'_>, stream: &NiStream) -> bool {
    geometry
        .material_property(stream)
        .is_some_and(|material| average_emissive(material) >= LAMP_GLOW_EMISSIVE)
}

/// Whether a lamp's mesh has a glowing part. A shape under a billboard counts: the distant land
/// draws it as fixed geometry.
fn lamp_glows(stream: &NiStream, water: Option<MeshWater<'_>>) -> bool {
    visible_geometries(stream, water, None).any(|geometry| glows(&geometry, stream))
}

/// What the read of a lamp's model found: the radius of its drawn glowing parts, or the cause
/// that the lamp has no such radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LampGlow {
    /// The bound of the drawn glowing parts (the glass, the flame), in the model's units.
    Drawn(f32),
    /// No shape of the model glows.
    NoGlowingPart,
    /// The model is not found or cannot be read.
    NotRead,
}

impl LampGlow {
    /// The glow radius of the lamp's record: 0 for each cause other than [`LampGlow::Drawn`].
    pub fn radius(self) -> f32 {
        match self {
            LampGlow::Drawn(radius) => radius,
            LampGlow::NoGlowingPart | LampGlow::NotRead => 0.0,
        }
    }
}

/// What the read of a lamp's model found: its glowing parts, and the place of its light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampModel {
    pub glow: LampGlow,
    /// The place of the light in the model, as the engine finds it ([`attach_light_offset`]);
    /// `None` when the light is at the model's origin, and for a model that is not read.
    pub light_offset: Option<Vec3>,
}

/// Reads a lamp's model: the drawn glowing parts (its glass, its flame) with their bound or
/// the cause that there is none, and the place of its light.
pub fn lamp_model(rel_path: &str, vfs: &Vfs) -> LampModel {
    let not_read = LampModel {
        glow: LampGlow::NotRead,
        light_offset: None,
    };
    let Some(bytes) = vfs.resolve_mesh(rel_path).and_then(|asset| vfs.read_asset_bytes(&asset).ok()) else {
        return not_read;
    };
    let Ok(mut stream) = NiStream::from_bytes(&bytes) else {
        return not_read;
    };
    stream.apply_skin_deforms();
    clear_root_node_transforms(&mut stream);
    let mut scratch = BoundingSphereScratch::new();
    let drawn = visible_geometries(&stream, None, None)
        .filter(|geometry| glows(geometry, &stream))
        .map(|geometry| {
            geometry
                .object_space_bounding_sphere(&mut scratch)
                .transformed_by(&geometry.transform)
        })
        .reduce(|acc, bound| acc.merged_with(bound));
    let glow = match drawn {
        Some(bound) => LampGlow::Drawn(bound.radius),
        None => LampGlow::NoGlowingPart,
    };
    LampModel {
        glow,
        light_offset: attach_light_offset(&stream),
    }
}

#[derive(Default)]
struct TriangleSanitization {
    triangles: Vec<[u16; 3]>,
    dropped_out_of_bounds: usize,
    dropped_non_finite_position: usize,
    dropped_degenerate: usize,
}

impl TriangleSanitization {
    fn dropped_total(&self) -> usize {
        self.dropped_out_of_bounds + self.dropped_non_finite_position + self.dropped_degenerate
    }
}

fn sanitize_triangles(triangles: &[[u16; 3]], vertices: &[Vertex]) -> TriangleSanitization {
    let mut result = TriangleSanitization {
        triangles: Vec::with_capacity(triangles.len()),
        ..TriangleSanitization::default()
    };

    for &triangle in triangles {
        let [i0, i1, i2] = triangle.map(usize::from);
        let Some(v0) = vertices.get(i0) else {
            result.dropped_out_of_bounds += 1;
            continue;
        };
        let Some(v1) = vertices.get(i1) else {
            result.dropped_out_of_bounds += 1;
            continue;
        };
        let Some(v2) = vertices.get(i2) else {
            result.dropped_out_of_bounds += 1;
            continue;
        };

        if !(v0.position.is_finite() && v1.position.is_finite() && v2.position.is_finite()) {
            result.dropped_non_finite_position += 1;
            continue;
        }

        let face = (v1.position - v0.position).cross(v2.position - v0.position);
        if face.length_squared() < 1e-12 {
            result.dropped_degenerate += 1;
            continue;
        }

        result.triangles.push(triangle);
    }

    result
}

impl DistantStatic {
    /// Builds a distant static while retaining mesh resolution and content identity.
    pub fn from_nif_with_identity(
        rel_path: &str,
        vfs: &Vfs,
        max_scale: f32,
        min_radius: f32,
        is_door: bool,
        door_size_multiplier: f32,
        force_generate: bool,
        is_lamp: bool,
        overrides: &StaticOverrides,
    ) -> NifExtraction {
        let identity_started = Instant::now();
        let Some(asset) = near_mesh_with_switch(rel_path, vfs, overrides).or_else(|| vfs.resolve_mesh(rel_path)) else {
            trace!("NIF path not found in VFS: {:?}", rel_path);
            return NifExtraction {
                distant_static: None,
                switch: None,
                identity: None,
                resolution: None,
                identity_read_hash_us: elapsed_micros(identity_started),
                parse_extract_us: 0,
            };
        };
        let resolution = MeshResolutionFact {
            rule: asset
                .mesh_resolution_rule
                .expect("resolve_mesh always supplies a mesh resolution rule"),
            resolved_key: asset.key.to_owned(),
        };

        let Ok(bytes) = vfs.read_asset_bytes(&asset) else {
            trace!("Failed to load NIF bytes: {:?}", rel_path);
            return NifExtraction {
                distant_static: None,
                switch: None,
                identity: None,
                resolution: Some(resolution),
                identity_read_hash_us: elapsed_micros(identity_started),
                parse_extract_us: 0,
            };
        };
        let identity = ContentIdentity::from_bytes(&bytes);
        let identity_read_hash_us = elapsed_micros(identity_started);
        let extraction_started = Instant::now();
        let (distant_static, switch) = Self::from_nif_bytes(
            rel_path,
            &bytes,
            vfs,
            max_scale,
            min_radius,
            is_door,
            door_size_multiplier,
            force_generate,
            is_lamp,
            overrides,
        )
        .unwrap_or_default();

        NifExtraction {
            distant_static,
            switch,
            identity: Some(identity),
            resolution: Some(resolution),
            identity_read_hash_us,
            parse_extract_us: elapsed_micros(extraction_started),
        }
    }

    /// The static of a mesh without its switch node, and the states of the node.
    #[allow(clippy::too_many_arguments)]
    fn from_nif_bytes(
        rel_path: &str,
        bytes: &[u8],
        vfs: &Vfs,
        max_scale: f32,
        min_radius: f32,
        is_door: bool,
        door_size_multiplier: f32,
        force_generate: bool,
        is_lamp: bool,
        overrides: &StaticOverrides,
    ) -> Option<(Option<DistantStatic>, Option<SwitchStates>)> {
        let static_type = resolve_static_type(rel_path, force_generate, overrides)?;

        let Ok(mut stream) = NiStream::from_bytes(bytes) else {
            trace!("Failed to parse NIF: {:?}", rel_path);
            return None;
        };

        if stream.roots.is_empty() {
            trace!("NIF has no root nodes: {:?}", rel_path);
            return None;
        }

        stream.apply_skin_deforms();

        clear_root_node_transforms(&mut stream);
        normalize_texture_paths(&mut stream);

        let registered = overrides.mesh_overrides.get(rel_path);
        let registered_water = registered.and_then(|ovr| ovr.water);
        let registered_water_color = registered.and_then(|ovr| ovr.water_color);
        let registered_water_look = registered.and_then(|ovr| ovr.water_look.as_deref());
        let registered_dry_space = registered.and_then(|ovr| ovr.dry_space);
        let water = mesh_water(&stream, &overrides.water_names, registered_water, registered_dry_space);
        // What a mod adds to the distant land is one static.
        let switch = switch_node(&stream, &overrides.switch_nodes)
            .filter(|switch| switch.switches() && !overrides.addable_meshes.contains(rel_path));
        let shapes: Vec<_> = visible_geometries(&stream, water, switch.as_ref()).collect();
        if shapes.is_empty() {
            return None;
        }

        // Compute bounds only for visible geometries and cache each shared shape-data bound.
        let bounding_sphere = ({
            let mut sphere_scratch = BoundingSphereScratch::new();
            let mut object_space: HashMap<*const NiTriShapeData, NiBound> = HashMap::with_capacity(shapes.len());
            shapes
                .iter()
                .map(|geometry| {
                    let bound = *object_space
                        .entry(geometry.data_id())
                        .or_insert_with(|| geometry.object_space_bounding_sphere(&mut sphere_scratch));
                    bound.transformed_by(&geometry.transform)
                })
                .reduce(|acc, bound| acc.merged_with(bound))
        })?;

        // Radius is multiplied by reference scale, so filter against the maximum observed scale.
        // A lamp's mesh with a glowing part is kept whatever its size, so a lamp far away is
        // still a lamp with its glass lit. The glow is read only when the size does not pass.
        let passes = passes_min_radius(
            bounding_sphere.radius,
            static_type,
            is_door,
            max_scale,
            min_radius,
            door_size_multiplier,
        );
        let kept_as_lamp = !passes && is_lamp && lamp_glows(&stream, water);
        // The states from 1 on are stacks of maps, as the lit window of a house.
        let mut states = vec![Vec::new(); switch.as_ref().map_or(0, SwitchNode::state_count)];
        for geometry in &shapes {
            if let Some(state @ 1..) = geometry.state {
                states[state as usize].extend(stacked_subset(geometry, &stream, vfs));
            }
        }
        // A node whose other states show nothing is a part of its mesh in the state 0.
        let switch = switch.filter(|_| states.iter().any(|subsets| !subsets.is_empty()));
        if !passes && !kept_as_lamp && switch.is_none() {
            return None;
        }

        // TODO: Skip long or thin meshes based on bounding box?
        // TODO: Skip meshes with too low alpha threshold?

        let mut subsets = Vec::with_capacity(shapes.len());
        let water_surface = water.map_or(crate::model::SubsetWater::None, |water| water.surface);
        // The look line of the mesh entry comes before the look line in the mesh.
        let water_look = if water_surface.is_water() {
            match registered_water_look {
                Some(look) => stored_water_look(rel_path, look, "of the mesh entry"),
                None => mesh_water_look(&stream).and_then(|look| stored_water_look(rel_path, look, "of the water mesh")),
            }
        } else {
            None
        };
        let water_surface = WaterSurface {
            surface: water_surface,
            color: registered_water_color,
            opacity_from_vertices: water_look.as_deref().is_some_and(look_has_vertex_opacity),
            look: water_look,
        };

        for geometry in shapes.iter().filter(|geometry| matches!(geometry.state, None | Some(0))) {
            let Some(subset) = surface_subset(rel_path, geometry, &stream, vfs, &water_surface) else {
                continue;
            };
            if geometry.state.is_some() && switch.is_some() {
                states[0].push(subset);
            } else {
                subsets.push(subset);
            }
        }

        let make = |subsets: Vec<Subset>, node_state: Option<u32>| {
            let mut this = DistantStatic::default();
            this.static_type = static_type;
            this.max_scale = max_scale;
            this.is_door = is_door;
            this.kept_whatever_size = !passes;
            this.water_rules = water.is_some();
            this.node_state = node_state;
            this.least_radius = if switch.is_some() { bounding_sphere.radius } else { 0.0 };
            this.subsets = subsets;
            this.update_bounds();
            this
        };
        if subsets.is_empty() && switch.is_none() {
            trace!("NIF has no valid subsets above min radius: {:?}", rel_path);
            return None;
        }
        let base = (!subsets.is_empty()).then(|| make(subsets, None));
        let states = (0..)
            .zip(states)
            .map(|(state, subsets)| (!subsets.is_empty()).then(|| make(subsets, Some(state))))
            .collect();
        let switch = switch.map(|switch| SwitchStates {
            node: switch.name,
            states,
        });
        Some((base, switch))
    }
}

/// The mesh near the player in the place of its `_dist` mesh, when it has a node of `switch_nodes`. The
/// `_dist` meshes mostly show one of the states alone.
fn near_mesh_with_switch<'a>(rel_path: &str, vfs: &'a Vfs, overrides: &StaticOverrides) -> Option<ResolvedAsset<'a>> {
    if overrides.switch_nodes.is_empty() {
        return None;
    }
    let has_dist_mesh = vfs.resolve_mesh(rel_path)?.mesh_resolution_rule == Some(MeshResolutionRule::Dist);
    let near = vfs.resolve_near_mesh(rel_path).filter(|_| has_dist_mesh)?;
    let bytes = vfs.read_asset_bytes(&near).ok()?;
    // The search is cheap, the read of the mesh is not.
    if !overrides.switch_nodes.keys().any(|name| bytes.contains_str(name)) {
        return None;
    }
    let stream = NiStream::from_bytes(&bytes).ok()?;
    switch_node(&stream, &overrides.switch_nodes)?.switches().then_some(near)
}

/// How the surface of a water mesh is drawn.
struct WaterSurface {
    surface: crate::model::SubsetWater,
    color: Option<[f32; 3]>,
    look: Option<Arc<str>>,
    opacity_from_vertices: bool,
}

/// The subset of a shape with its first texture, or `None` for a shape without anything to draw.
fn surface_subset(
    rel_path: &str,
    geometry: &Geometry<'_>,
    stream: &NiStream,
    vfs: &Vfs,
    water: &WaterSurface,
) -> Option<Subset> {
    let data = geometry.data;
    let transform = geometry.transform;
    let mut subset = Subset::default();
    // A dry space in a water mesh is not a surface of that water.
    let subset_water = if geometry.dry_space {
        crate::model::SubsetWater::DrySpace
    } else {
        water.surface
    };

    // TODO: Verify how the engine handles slash prefixes - is `trim_matches` more appropriate?
    let texture_path = geometry
        .base_texture_path(stream)
        .unwrap_or_default()
        .trim_prefix("\\")
        .trim_prefix("textures")
        .trim_prefix("\\");
    // A dry space is never drawn, so the texture of its shape is not looked for.
    let texture_path = if geometry.dry_space { "" } else { texture_path };

    // The water pass reads no texture and no UVs, so a water subset is kept without them.
    // So is a dry space.
    if texture_path.is_empty() && !subset_water.is_kept_apart() {
        return None;
    }

    let uv_set = data.uv_set(0);
    if uv_set.is_none() && !subset_water.is_kept_apart() {
        debug!(
            mesh_path = rel_path,
            vertex_count = data.vertices.len(),
            uv_value_count = data.uv_sets.len(),
            "Skipped malformed NIF subset with incomplete UV set"
        );
        return None;
    }

    let has_normals = data.normals.len() == data.vertices.len();
    let has_colors = data.vertex_colors.len() == data.vertices.len();
    let material = geometry.material_property(stream);
    let material_color = material
        .map(|material| material.diffuse_color.extend(material.alpha))
        .unwrap_or(Vec4::ONE);
    // A water subset carries the colour of its water in the vertex colour, where the
    // water pass reads it: the registered colour, or the emissive colour of the
    // material. Black is water of the usual colour. The alpha is 1, or the alpha of the
    // vertex colour of the mesh when the look line has `opacity=vertex` and the shape has
    // vertex colours.
    let water_color = subset_water.is_water().then(|| {
        water
            .color
            .map(Vec3::from)
            .or_else(|| material.map(|material| material.emissive_color))
            .unwrap_or(Vec3::ZERO)
    });
    let water_alpha_from_vertices = water.opacity_from_vertices && has_colors;

    // Every vertex below gets the identity bound, so the subset's distinct set is that
    // one entry. Seeding it here rather than at the atlas stage makes the invariant
    // unconditional: `update_uv_bounds_from_maps` skips grass entirely and skips
    // `has_uv_controller` subsets, and an empty set *under*-counts — the one direction
    // that can let a merge exceed the palette cap.
    let identity_bound = UvBound {
        min_y: 0.0,
        max_x: 1.0,
        min_x: 0.0,
        max_y: 1.0,
    };
    subset.uv_bounds = vec![identity_bound];

    // `uv_set` holds exactly `data.vertices.len()` values, so every vertex is
    // written here; collecting sizes the buffer once instead of zero-filling it.
    // A water subset without UVs gets zero UVs.
    subset.vertices = data
        .vertices
        .iter()
        .enumerate()
        .map(|(i, position)| Vertex {
            position: transform.transform_point3(*position),
            normal: if has_normals {
                transform.transform_vector3(data.normals[i])
            } else {
                Vec3::Z
            },
            uv: uv_set.map_or(Vec2::ZERO, |uv_set| uv_set[i]),
            color: match water_color {
                Some(color) if water_alpha_from_vertices => color.extend(data.vertex_colors[i].w),
                Some(color) => color.extend(1.0),
                None if has_colors => data.vertex_colors[i],
                None => material_color,
            },
            uv_bound: identity_bound,
        })
        .collect();

    let sanitized = sanitize_triangles(&data.triangles, &subset.vertices);
    if sanitized.dropped_total() > 0 {
        debug!(
            mesh_path = rel_path,
            retained_triangle_count = sanitized.triangles.len(),
            dropped_out_of_bounds = sanitized.dropped_out_of_bounds,
            dropped_non_finite_position = sanitized.dropped_non_finite_position,
            dropped_degenerate = sanitized.dropped_degenerate,
            "Dropped malformed NIF triangles during static extraction"
        );
    }
    if sanitized.triangles.is_empty() {
        return None;
    }
    subset.triangles = sanitized.triangles;

    // Static texture resolution is total: unresolved or unsupported texture
    // references are remapped to the embedded visible error texture. So is the
    // empty path of a water subset without a texture: the file format has no
    // subset without a texture path.
    subset.texture = crate::SubsetTexture::Source(vfs.resolve_static_texture_sym_or_error(texture_path));

    // A dry space has only its shape: what its material says is of no use.
    if !geometry.dry_space {
        subset.has_alpha = geometry.has_alpha(stream);
        subset.has_uv_controller = geometry.has_uv_controller(stream);
        subset.water_look = water.look.clone();
        subset.emissive = material.map(average_emissive).unwrap_or(0.0);
    }
    subset.water = subset_water;

    Some(subset)
}

/// Returns the look line that the water subsets of a mesh carry. An empty text is no look line.
///
/// The file format takes at most `WATER_LOOK_MAX_LENGTH` bytes of ASCII. A look line that does
/// not fit is left out, with a warning. `origin` says where the look line comes from.
fn stored_water_look(rel_path: &str, look: &str, origin: &str) -> Option<Arc<str>> {
    if look.is_empty() {
        return None;
    }
    if let Some(fault) = water_look_fault(look) {
        warn!("{rel_path}: the look line {origin} {fault}. Distant water does not get the look");
        return None;
    }
    Some(look.into())
}

#[cfg(test)]
mod tests;
