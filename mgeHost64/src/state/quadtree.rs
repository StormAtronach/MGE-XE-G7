#![allow(clippy::too_many_arguments)]

use la_arena::{Arena, Idx};

use crate::abi::{BoundingBox, BoundingSphere, Containment, D3dxVector2, D3dxVector3, D3dxVector4, RenderMesh, ViewFrustum};
use crate::error::HostError;
use crate::state::horizon::{
    HorizonCullStats, HorizonMeshBounds, HorizonTable, horizon_culled_bounds, horizon_culled_capped_xy, horizon_culled_rect,
    horizon_visible_capped_xy,
};

const QUADTREE_MAX_DEPTH: i32 = 10;
const QUADTREE_TARGET_LEAF_SIZE: usize = 15;
const QUADTREE_MIN_DIST: f32 = 20.0;

/// Stable arena index for one quadtree node.
pub type NodeId = Idx<QuadTreeNode>;
/// Stable arena index for one stored mesh.
pub type MeshId = Idx<QuadTreeMesh>;

/// Consumer of visible meshes produced by quadtree traversal.
pub trait MeshSink {
    /// Receives one renderable mesh.
    fn push_mesh(&mut self, mesh: RenderMesh) -> Result<(), HostError>;
}

impl MeshSink for Vec<RenderMesh> {
    fn push_mesh(&mut self, mesh: RenderMesh) -> Result<(), HostError> {
        self.push(mesh);
        Ok(())
    }
}

/// Raw near/far band endpoints used to choose cumulative static-LOD face counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TierBands {
    /// Near-static band end in world units.
    pub near_end: f32,
    /// Far-static band end in world units.
    pub far_end: f32,
}

/// One renderable mesh plus the bounds needed for culling.
#[derive(Clone, Copy, Debug)]
pub struct QuadTreeMesh {
    /// Mesh payload returned to the client when visible.
    pub render_mesh: RenderMesh,
    /// Independent GPU-residency gate; dynamic visibility remains in `render_mesh.enabled`.
    pub resident: bool,
    /// Bounding sphere used for coarse culling.
    pub sphere: BoundingSphere,
    /// Bounding box used for intersection refinement.
    pub box_value: BoundingBox,
    /// Precomputed XY footprint used by the horizon-culling OBB fallback.
    pub horizon_bounds: HorizonMeshBounds,
    /// Cumulative face count selected in the far-static band.
    pub far_faces: i32,
    /// Cumulative face count selected in the very-far-static band.
    pub very_far_faces: i32,
    /// Retained near-tier face count used to restore a streamed resource after admission.
    pub near_faces: i32,
    /// Retained far-tier face count while the drawable value is zeroed for non-residency.
    pub retained_far_faces: i32,
    /// Retained very-far-tier face count while the drawable value is zeroed for non-residency.
    pub retained_very_far_faces: i32,
}

impl QuadTreeMesh {
    /// Builds a mesh whose face count is unchanged across distance bands.
    pub fn new(
        render_mesh: RenderMesh,
        sphere: BoundingSphere,
        box_value: BoundingBox,
        horizon_bounds: Option<HorizonMeshBounds>,
    ) -> Self {
        let faces = render_mesh.faces;
        Self::with_lod(render_mesh, sphere, box_value, horizon_bounds, faces, faces)
    }

    /// Builds a mesh with cumulative face counts for the far distance bands.
    pub fn with_lod(
        render_mesh: RenderMesh,
        sphere: BoundingSphere,
        box_value: BoundingBox,
        horizon_bounds: Option<HorizonMeshBounds>,
        far_faces: i32,
        very_far_faces: i32,
    ) -> Self {
        let near_faces = render_mesh.faces;
        Self {
            render_mesh,
            resident: true,
            sphere,
            box_value,
            horizon_bounds: horizon_bounds.unwrap_or_else(|| HorizonMeshBounds::from_box(box_value)),
            far_faces,
            very_far_faces,
            near_faces,
            retained_far_faces: far_faces,
            retained_very_far_faces: very_far_faces,
        }
    }
}

fn mesh_horizon_disc(mesh: &QuadTreeMesh) -> ((f32, f32), f32) {
    mesh.horizon_bounds
        .footprint_circle()
        .unwrap_or(((mesh.sphere.center.x, mesh.sphere.center.y), mesh.sphere.radius))
}

/// One quadtree node containing child quadrants and directly attached meshes.
pub struct QuadTreeNode {
    /// Child nodes in quadrant order.
    pub children: [Option<NodeId>; 4],
    /// Extent of the node's 2D square in world-space XY coordinates.
    pub box_size: f32,
    /// XY center of the node's square bounds.
    pub box_center: D3dxVector2,
    /// Bounding sphere enclosing this node's descendants.
    pub sphere: BoundingSphere,
    /// Maximum mesh top-Z over this node's subtree, for the capped horizon prune.
    pub max_z: f32,
    /// Min XY corner of the subtree's footprint box (bbox-union of descendant mesh disc boxes).
    pub xy_min: D3dxVector2,
    /// Max XY corner of the subtree's footprint box.
    pub xy_max: D3dxVector2,
    /// Meshes stored directly in this node.
    pub meshes: Vec<MeshId>,
}

impl Default for QuadTreeNode {
    fn default() -> Self {
        Self {
            children: [None, None, None, None],
            box_size: 0.0,
            box_center: D3dxVector2::default(),
            sphere: BoundingSphere::default(),
            max_z: f32::NEG_INFINITY,
            xy_min: D3dxVector2 {
                x: f32::INFINITY,
                y: f32::INFINITY,
            },
            xy_max: D3dxVector2 {
                x: f32::NEG_INFINITY,
                y: f32::NEG_INFINITY,
            },
            meshes: Vec::new(),
        }
    }
}

/// Spatial index for distant statics and landscape meshes.
pub struct QuadTree {
    root: NodeId,
    nodes: Arena<QuadTreeNode>,
    meshes: Arena<QuadTreeMesh>,
}

impl Default for QuadTree {
    fn default() -> Self {
        let mut nodes = Arena::new();
        let root = nodes.alloc(QuadTreeNode::default());
        Self {
            root,
            nodes,
            meshes: Arena::new(),
        }
    }
}

impl QuadTree {
    fn node(&self, id: NodeId) -> &QuadTreeNode {
        &self.nodes[id]
    }

    fn node_mut(&mut self, id: NodeId) -> &mut QuadTreeNode {
        &mut self.nodes[id]
    }

    /// Returns the root node.
    /// Returns the mesh referenced by `id`.
    pub fn mesh(&self, id: MeshId) -> &QuadTreeMesh {
        &self.meshes[id]
    }

    /// Returns the mesh referenced by `id` mutably.
    pub fn mesh_mut(&mut self, id: MeshId) -> &mut QuadTreeMesh {
        &mut self.meshes[id]
    }

    /// Returns the enabled flag for a mesh, for assertions in tests.
    #[cfg(test)]
    pub(crate) fn mesh_enabled(&self, id: MeshId) -> u8 {
        self.mesh(id).render_mesh.enabled
    }

    /// Inserts one completed mesh into the tree and returns its stable `MeshId`.
    pub fn insert_mesh(&mut self, mesh: QuadTreeMesh) -> MeshId {
        let mesh = self.meshes.alloc(mesh);
        self.add_mesh_to_node(self.root, mesh, QUADTREE_MAX_DEPTH);
        mesh
    }

    /// Sets the root square used to partition new inserts.
    pub fn set_box(&mut self, size: f32, center: D3dxVector2) {
        let root = self.node_mut(self.root);
        root.box_size = size;
        root.box_center = center;
    }

    /// Collapses chains of single-child nodes left behind by insertion.
    pub fn optimize(&mut self) {
        let _ = self.optimize_node(self.root);
    }

    /// Recomputes bounding spheres and max_z bottom-up.
    pub fn calc_volume(&mut self) {
        let _ = self.calc_volume_node(self.root);
    }

    /// Traverses the tree with frustum, distance culling, and optional static-LOD tier selection.
    ///
    /// # Errors
    ///
    /// Propagates any error returned by `output`.
    pub fn get_visible_meshes_with_bands<S: MeshSink>(
        &self,
        frustum: &ViewFrustum,
        view_sphere: D3dxVector4,
        horizon: Option<&HorizonTable>,
        bands: Option<TierBands>,
        output: &mut S,
        stats: &mut HorizonCullStats,
    ) -> Result<(), HostError> {
        self.collect_visible_meshes_node(self.root, frustum, view_sphere, horizon, bands, output, stats, false)
    }

    /// Traverses the tree using only frustum culling.
    ///
    /// # Errors
    ///
    /// Propagates any error returned by `output`.
    pub fn get_visible_meshes_coarse<S: MeshSink>(&self, frustum: &ViewFrustum, output: &mut S) -> Result<(), HostError> {
        self.collect_visible_meshes_coarse_node(self.root, frustum, output, false)
    }

    /// Inserts a mesh into `node`, splitting downward when density thresholds are exceeded.
    fn add_mesh_to_node(&mut self, node: NodeId, mesh: MeshId, depth: i32) {
        let meshes_size = self.node(node).meshes.len();
        let children = self.node(node).children;
        if depth == 0 {
            self.node_mut(node).meshes.push(mesh);
            return;
        }
        if child_count(&children) == 0 && meshes_size < QUADTREE_TARGET_LEAF_SIZE {
            self.node_mut(node).meshes.push(mesh);
            return;
        }
        if let Some(&first_id) = self.node(node).meshes.first() {
            let first = self.mesh(first_id);
            let next = self.mesh(mesh);
            let diff = next.sphere.center - first.sphere.center;
            // Nearby meshes stay grouped even past the target leaf size so dense clusters do not
            // explode into very deep trees that offer little culling benefit.
            if diff.length() <= QUADTREE_MIN_DIST {
                self.node_mut(node).meshes.push(mesh);
                return;
            }
        }

        self.push_down(node, mesh, depth);
        let existing_meshes = std::mem::take(&mut self.node_mut(node).meshes);
        for existing_mesh in existing_meshes {
            self.push_down(node, existing_mesh, depth);
        }
    }

    /// Pushes a mesh into the appropriate child quadrant, creating the child on demand.
    fn push_down(&mut self, node: NodeId, mesh: MeshId, depth: i32) {
        let center = self.mesh(mesh).sphere.center;
        let (box_size, box_center, quadrant, existing_child) = {
            let node_ref = self.node(node);
            let quadrant = quadrant_for_center(node_ref.box_center, center);
            (node_ref.box_size, node_ref.box_center, quadrant, node_ref.children[quadrant])
        };

        let child = if let Some(child) = existing_child {
            child
        } else {
            let child_box_size = box_size / 2.0;
            let child_center = child_center_for_quadrant(box_center, box_size, quadrant);
            let child = self.nodes.alloc(QuadTreeNode {
                box_size: child_box_size,
                box_center: child_center,
                ..QuadTreeNode::default()
            });
            self.node_mut(node).children[quadrant] = Some(child);
            child
        };

        self.add_mesh_to_node(child, mesh, depth - 1);
    }

    /// Removes redundant single-child nodes after bulk insertion.
    fn optimize_node(&mut self, node: NodeId) -> bool {
        let children = self.node(node).children;
        for (quadrant, child) in children.into_iter().enumerate() {
            if let Some(child_id) = child
                && self.optimize_node(child_id)
            {
                let replacement = self.node(child_id).children.into_iter().flatten().next();
                self.node_mut(node).children[quadrant] = replacement;
            }
        }
        child_count(&self.node(node).children) == 1
    }

    /// Recomputes the bounding sphere, max_z, and XY bounds for `node` and returns them.
    fn calc_volume_node(&mut self, node: NodeId) -> (BoundingSphere, f32, D3dxVector2, D3dxVector2) {
        let children = self.node(node).children;
        debug_assert!(
            self.node(node).meshes.is_empty() || children.iter().all(|c| c.is_none()),
            "Node has both children and direct meshes!"
        );

        let mut sphere = BoundingSphere::default();
        let mut max_z = f32::NEG_INFINITY;
        let mut xy_min = D3dxVector2 {
            x: f32::INFINITY,
            y: f32::INFINITY,
        };
        let mut xy_max = D3dxVector2 {
            x: f32::NEG_INFINITY,
            y: f32::NEG_INFINITY,
        };
        let mut has_children = false;
        for child in children.into_iter().flatten() {
            has_children = true;
            let (child_sphere, child_max_z, child_xy_min, child_xy_max) = self.calc_volume_node(child);
            sphere = sphere.union_with(child_sphere);
            max_z = max_z.max(child_max_z);
            xy_min.x = xy_min.x.min(child_xy_min.x);
            xy_min.y = xy_min.y.min(child_xy_min.y);
            xy_max.x = xy_max.x.max(child_xy_max.x);
            xy_max.y = xy_max.y.max(child_xy_max.y);
        }
        if !has_children {
            let node_ref = self.node(node);
            for &mesh in &node_ref.meshes {
                let mesh_ref = self.mesh(mesh);
                sphere = sphere.union_with(mesh_ref.sphere);
                max_z = max_z.max(mesh_ref.horizon_bounds.max_z);
                let cx = mesh_ref.sphere.center.x;
                let cy = mesh_ref.sphere.center.y;
                let r = mesh_ref.sphere.radius;
                xy_min.x = xy_min.x.min(cx - r);
                xy_min.y = xy_min.y.min(cy - r);
                xy_max.x = xy_max.x.max(cx + r);
                xy_max.y = xy_max.y.max(cy + r);
            }
        }
        let node_mut = self.node_mut(node);
        node_mut.sphere = sphere;
        node_mut.max_z = max_z;
        node_mut.xy_min = xy_min;
        node_mut.xy_max = xy_max;
        (sphere, max_z, xy_min, xy_max)
    }

    /// Recursively emits visible meshes with frustum and radius culling.
    fn collect_visible_meshes_node<S: MeshSink>(
        &self,
        node: NodeId,
        frustum: &ViewFrustum,
        view_sphere: D3dxVector4,
        horizon: Option<&HorizonTable>,
        bands: Option<TierBands>,
        output: &mut S,
        stats: &mut HorizonCullStats,
        inside: bool,
    ) -> Result<(), HostError> {
        let node_ref = self.node(node);
        let mut branch_inside = inside;
        if !branch_inside {
            match frustum.contains_sphere(&node_ref.sphere) {
                Containment::Outside => return Ok(()),
                Containment::Inside => branch_inside = true,
                Containment::Intersects => {}
            }
        }
        let eye = D3dxVector3 {
            x: view_sphere.x,
            y: view_sphere.y,
            z: view_sphere.z,
        };
        if view_sphere.w.is_finite() && !node_ref.sphere.empty() {
            let diff = node_ref.sphere.center - eye;
            let range_squared = diff.x * diff.x + diff.y * diff.y + diff.z * diff.z;
            let view_limit = view_sphere.w + node_ref.sphere.radius;
            if range_squared > view_limit * view_limit {
                return Ok(());
            }
        }
        if let Some(table) = horizon
            && !node_ref.sphere.empty()
            && node_ref.max_z.is_finite()
            && horizon_culled_rect(node_ref.xy_min, node_ref.xy_max, node_ref.max_z, table)
        {
            stats.nodes_pruned += 1;
            return Ok(());
        }

        for child in node_ref.children.into_iter().flatten() {
            self.collect_visible_meshes_node(child, frustum, view_sphere, horizon, bands, output, stats, branch_inside)?;
        }
        if node_ref.meshes.is_empty() {
            return Ok(());
        }

        for &mesh_id in &node_ref.meshes {
            let mesh = self.mesh(mesh_id);
            if mesh.render_mesh.enabled == 0 || !mesh.resident {
                continue;
            }
            if !branch_inside {
                match frustum.contains_sphere(&mesh.sphere) {
                    Containment::Outside => continue,
                    Containment::Intersects => {
                        // Sphere tests are cheap but conservative. Refine intersecting meshes with
                        // the oriented box before doing the more expensive distance check.
                        if frustum.contains_box(&mesh.box_value) == Containment::Outside {
                            continue;
                        }
                    }
                    Containment::Inside => {}
                }
            }
            let diff = mesh.sphere.center - eye;
            let range_squared = diff.x * diff.x + diff.y * diff.y + diff.z * diff.z;
            let view_limit = view_sphere.w + mesh.sphere.radius;
            if range_squared <= view_limit * view_limit {
                if horizon.is_some() {
                    stats.mesh_candidates += 1;
                }
                if let Some(table) = horizon {
                    let (disc_center, disc_radius) = mesh_horizon_disc(mesh);
                    if horizon_culled_capped_xy(disc_center, disc_radius, mesh.horizon_bounds.max_z, table) {
                        stats.meshes_culled += 1;
                        continue;
                    }

                    if horizon_visible_capped_xy(disc_center, disc_radius, mesh.horizon_bounds.max_z, table) {
                        // Provably above the horizon: the OBB fallback would also keep it, so skip it.
                        stats.early_accepts += 1;
                    } else {
                        stats.obb_fallback_tests += 1;
                        if horizon_culled_bounds(&mesh.horizon_bounds, table) {
                            stats.meshes_culled += 1;
                            stats.obb_fallback_culled += 1;
                            continue;
                        }
                    }
                }
                let mut render_mesh = mesh.render_mesh;
                if let Some(bands) = bands {
                    let radius = mesh.sphere.radius;
                    let near_limit = bands.near_end + radius;
                    let far_limit = bands.far_end + radius;
                    render_mesh.faces = if range_squared <= near_limit * near_limit {
                        render_mesh.faces
                    } else if range_squared <= far_limit * far_limit {
                        mesh.far_faces
                    } else {
                        mesh.very_far_faces
                    };
                    if render_mesh.faces == 0 {
                        continue;
                    }
                }
                output.push_mesh(render_mesh)?;
            }
        }
        Ok(())
    }

    /// Recursively emits visible meshes using only coarse frustum tests.
    fn collect_visible_meshes_coarse_node<S: MeshSink>(
        &self,
        node: NodeId,
        frustum: &ViewFrustum,
        output: &mut S,
        inside: bool,
    ) -> Result<(), HostError> {
        let node_ref = self.node(node);
        let mut branch_inside = inside;
        if !branch_inside {
            match frustum.contains_sphere(&node_ref.sphere) {
                Containment::Outside => return Ok(()),
                Containment::Inside => branch_inside = true,
                Containment::Intersects => {}
            }
        }

        for child in node_ref.children.into_iter().flatten() {
            self.collect_visible_meshes_coarse_node(child, frustum, output, branch_inside)?;
        }
        for &mesh_id in &node_ref.meshes {
            let mesh = self.mesh(mesh_id);
            if mesh.render_mesh.enabled == 0 || !mesh.resident {
                continue;
            }
            if !branch_inside && frustum.contains_sphere(&mesh.sphere) == Containment::Outside {
                continue;
            }
            output.push_mesh(mesh.render_mesh)?;
        }
        Ok(())
    }

    #[cfg(test)]
    fn node_count(&self) -> usize {
        self.nodes.len()
    }

    #[cfg(test)]
    fn mesh_count(&self) -> usize {
        self.meshes.len()
    }
}

/// Counts how many child slots are populated.
fn child_count(children: &[Option<NodeId>; 4]) -> i32 {
    children.iter().flatten().count() as i32
}

/// Maps a mesh center to one of the four child quadrants.
fn quadrant_for_center(box_center: D3dxVector2, center: D3dxVector3) -> usize {
    if center.y > box_center.y {
        usize::from(center.x <= box_center.x)
    } else if center.x < box_center.x {
        2
    } else {
        3
    }
}

/// Returns the child-box center for a given quadrant.
fn child_center_for_quadrant(box_center: D3dxVector2, box_size: f32, quadrant: usize) -> D3dxVector2 {
    let quarter = box_size / 4.0;
    match quadrant {
        0 => D3dxVector2 {
            x: box_center.x + quarter,
            y: box_center.y + quarter,
        },
        1 => D3dxVector2 {
            x: box_center.x - quarter,
            y: box_center.y + quarter,
        },
        2 => D3dxVector2 {
            x: box_center.x - quarter,
            y: box_center.y - quarter,
        },
        _ => D3dxVector2 {
            x: box_center.x + quarter,
            y: box_center.y - quarter,
        },
    }
}

#[cfg(test)]
mod tests;
