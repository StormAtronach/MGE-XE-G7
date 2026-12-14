//! The unit tests of `state::quadtree` (W803: moved out of its file without change, but the indent and
//! the paths of `include_str!`, which are one folder further up).
use super::*;
use crate::abi::D3dxMatrix;
use crate::state::horizon::horizon_culled_capped;
use crate::state::test_support::{test_frustum, test_frustum_with_extent};

struct FailingSink {
    pushed: usize,
    fail_after: usize,
}

impl MeshSink for FailingSink {
    fn push_mesh(&mut self, _mesh: RenderMesh) -> Result<(), HostError> {
        self.pushed += 1;
        if self.pushed > self.fail_after {
            return Err(HostError::listen("sink failure"));
        }
        Ok(())
    }
}

fn insert_test_mesh(
    tree: &mut QuadTree,
    sphere: BoundingSphere,
    box_value: BoundingBox,
    horizon_bounds: Option<HorizonMeshBounds>,
    transform: D3dxMatrix,
    has_alpha: bool,
    animate_uv: bool,
    tex: u32,
    verts: i32,
    v_buffer: u32,
    faces: i32,
    i_buffer: u32,
) -> MeshId {
    tree.insert_mesh(QuadTreeMesh::new(
        RenderMesh {
            enabled: 1,
            has_alpha: has_alpha as u8,
            animate_uv: animate_uv as u8,
            water: 0,
            tex,
            transform,
            verts,
            v_buffer,
            faces,
            i_buffer,
        },
        sphere,
        box_value,
        horizon_bounds,
    ))
}

fn add_test_mesh(tree: &mut QuadTree, tex: u32, x: f32, y: f32) -> MeshId {
    insert_test_mesh(
        tree,
        BoundingSphere {
            center: D3dxVector3 { x, y, z: 0.0 },
            radius: 5.0,
        },
        BoundingBox::default(),
        None,
        D3dxMatrix::identity(),
        false,
        false,
        tex,
        3,
        tex + 100,
        1,
        tex + 200,
    )
}

#[test]
fn coarse_traversal_emits_meshes_through_vec_sink() {
    let mut tree = QuadTree::default();
    tree.set_box(400.0, D3dxVector2::default());
    add_test_mesh(&mut tree, 10, 10.0, 10.0);
    add_test_mesh(&mut tree, 20, -10.0, 10.0);
    add_test_mesh(&mut tree, 30, -10.0, -10.0);

    let mut output = Vec::new();
    tree.get_visible_meshes_coarse(&test_frustum(), &mut output).unwrap();

    let textures: Vec<u32> = output.into_iter().map(|mesh| mesh.tex).collect();
    assert_eq!(textures, vec![10, 20, 30]);
}

#[test]
fn precise_traversal_emits_meshes_through_vec_sink() {
    let mut tree = QuadTree::default();
    tree.set_box(400.0, D3dxVector2::default());
    add_test_mesh(&mut tree, 10, 10.0, 10.0);
    add_test_mesh(&mut tree, 20, -10.0, 10.0);
    add_test_mesh(&mut tree, 30, -10.0, -10.0);
    tree.calc_volume();

    let mut output = Vec::new();
    let mut stats = HorizonCullStats::default();
    tree.get_visible_meshes_with_bands(
        &test_frustum(),
        D3dxVector4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 2000.0,
        },
        None,
        None,
        &mut output,
        &mut stats,
    )
    .unwrap();

    let textures: Vec<u32> = output.into_iter().map(|mesh| mesh.tex).collect();
    assert_eq!(textures, vec![10, 20, 30]);
}

#[test]
fn traversal_stops_when_sink_fails() {
    let mut tree = QuadTree::default();
    tree.set_box(400.0, D3dxVector2::default());
    add_test_mesh(&mut tree, 10, 10.0, 10.0);
    add_test_mesh(&mut tree, 20, -10.0, 10.0);
    add_test_mesh(&mut tree, 30, -10.0, -10.0);

    let mut sink = FailingSink {
        pushed: 0,
        fail_after: 1,
    };
    let error = tree.get_visible_meshes_coarse(&test_frustum(), &mut sink).unwrap_err();
    assert_eq!(sink.pushed, 2);
    assert!(matches!(error, HostError::Listen(_)));
}

#[test]
fn mesh_ids_remain_stable_across_arena_growth() {
    let mut tree = QuadTree::default();
    tree.set_box(4000.0, D3dxVector2::default());
    let first = add_test_mesh(&mut tree, 1, 0.0, 0.0);
    for index in 0..600 {
        add_test_mesh(&mut tree, index as u32 + 2, index as f32 + 50.0, index as f32 + 75.0);
    }

    let mesh = tree.mesh(first);
    assert_eq!(mesh.render_mesh.tex, 1);
    assert_eq!(mesh.render_mesh.v_buffer, 101);
}

#[test]
fn distributed_meshes_create_subnodes_and_remain_queryable() {
    let mut tree = QuadTree::default();
    tree.set_box(8192.0, D3dxVector2::default());
    for index in 0..2000 {
        let x = ((index % 50) as f32 * 120.0) - 3000.0;
        let y = ((index / 50) as f32 * 120.0) - 2400.0;
        add_test_mesh(&mut tree, index as u32 + 1, x, y);
    }

    tree.calc_volume();

    let mut output = Vec::new();
    tree.get_visible_meshes_coarse(&test_frustum_with_extent(10_000.0), &mut output)
        .unwrap();

    assert!(tree.node_count() > 1);
    assert_eq!(tree.mesh_count(), 2000);
    assert_eq!(output.len(), 2000);
}

fn make_test_bounds(max_z: f32) -> HorizonMeshBounds {
    HorizonMeshBounds {
        max_z,
        vertex_count: 0,
        footprint_xy: [(0.0, 0.0); 6],
        footprint_center: (0.0, 0.0),
        footprint_radius: 0.0,
    }
}

#[test]
fn degenerate_horizon_footprint_disc_falls_back_to_sphere() {
    let sphere = BoundingSphere {
        center: D3dxVector3 {
            x: 100.0,
            y: 200.0,
            z: 300.0,
        },
        radius: 40.0,
    };
    let mesh = QuadTreeMesh::new(
        RenderMesh {
            enabled: 1,
            has_alpha: 0,
            animate_uv: 0,
            water: 0,
            tex: 1,
            transform: D3dxMatrix::identity(),
            verts: 3,
            v_buffer: 101,
            faces: 1,
            i_buffer: 201,
        },
        sphere,
        BoundingBox::default(),
        Some(make_test_bounds(500.0)),
    );

    assert_eq!(mesh_horizon_disc(&mesh), ((100.0, 200.0), 40.0));
}

#[test]
fn node_prune_fires_output_empty() {
    let mut tree = QuadTree::default();
    tree.set_box(400.0, D3dxVector2::default());
    insert_test_mesh(
        &mut tree,
        BoundingSphere {
            center: D3dxVector3 {
                x: 100.0,
                y: 100.0,
                z: 0.0,
            },
            radius: 5.0,
        },
        BoundingBox::default(),
        Some(make_test_bounds(10.0)),
        D3dxMatrix::identity(),
        false,
        false,
        1,
        3,
        101,
        1,
        201,
    );
    tree.calc_volume();

    let table = HorizonTable {
        eye: D3dxVector3 { x: 0.0, y: 0.0, z: 50.0 },
        bin_count: 8,
        ring_count: 20,
        ring_step: 10.0,
        r_near: 0.0,
        bias_obj_z: 0.0,
        bias_z: 0.0,
        max_slope: vec![1.0; 8 * 20],
    };

    let mut output = Vec::new();
    let mut stats = HorizonCullStats::default();
    tree.get_visible_meshes_with_bands(
        &test_frustum(),
        D3dxVector4 {
            x: 0.0,
            y: 0.0,
            z: 50.0,
            w: 2000.0,
        },
        Some(&table),
        None,
        &mut output,
        &mut stats,
    )
    .unwrap();

    assert_eq!(output.len(), 0);
    assert_eq!(stats.nodes_pruned, 1);
    assert_eq!(stats.mesh_candidates, 0);
}

#[test]
fn node_prune_declines_on_tall_member() {
    let mut tree = QuadTree::default();
    tree.set_box(800.0, D3dxVector2::default());

    insert_test_mesh(
        &mut tree,
        BoundingSphere {
            center: D3dxVector3 {
                x: 200.0,
                y: 200.0,
                z: 0.0,
            },
            radius: 5.0,
        },
        BoundingBox::default(),
        Some(make_test_bounds(10.0)),
        D3dxMatrix::identity(),
        false,
        false,
        1,
        3,
        101,
        1,
        201,
    );

    insert_test_mesh(
        &mut tree,
        BoundingSphere {
            center: D3dxVector3 {
                x: 205.0,
                y: 205.0,
                z: 0.0,
            },
            radius: 5.0,
        },
        BoundingBox::default(),
        Some(make_test_bounds(500.0)),
        D3dxMatrix::identity(),
        false,
        false,
        2,
        3,
        102,
        1,
        202,
    );

    tree.calc_volume();

    let table = HorizonTable {
        eye: D3dxVector3 { x: 0.0, y: 0.0, z: 50.0 },
        bin_count: 8,
        ring_count: 20,
        ring_step: 10.0,
        r_near: 0.0,
        bias_obj_z: 0.0,
        bias_z: 0.0,
        max_slope: vec![1.0; 8 * 20],
    };

    let mut output = Vec::new();
    let mut stats = HorizonCullStats::default();
    tree.get_visible_meshes_with_bands(
        &test_frustum(),
        D3dxVector4 {
            x: 0.0,
            y: 0.0,
            z: 50.0,
            w: 2000.0,
        },
        Some(&table),
        None,
        &mut output,
        &mut stats,
    )
    .unwrap();

    assert_eq!(output.len(), 1);
    assert_eq!(output[0].tex, 2);
    assert_eq!(stats.nodes_pruned, 0);
    assert_eq!(stats.mesh_candidates, 2);
    assert_eq!(stats.meshes_culled, 1);
}

fn collect_meshes_no_node_prune<S: MeshSink>(
    tree: &QuadTree,
    node: NodeId,
    frustum: &ViewFrustum,
    view_sphere: D3dxVector4,
    horizon: Option<&HorizonTable>,
    output: &mut S,
    inside: bool,
) -> Result<(), HostError> {
    let node_ref = tree.node(node);
    let mut branch_inside = inside;
    if !branch_inside {
        match frustum.contains_sphere(&node_ref.sphere) {
            Containment::Outside => return Ok(()),
            Containment::Inside => branch_inside = true,
            Containment::Intersects => {}
        }
    }

    for child in node_ref.children.into_iter().flatten() {
        collect_meshes_no_node_prune(tree, child, frustum, view_sphere, horizon, output, branch_inside)?;
    }
    if node_ref.meshes.is_empty() {
        return Ok(());
    }

    let eye = D3dxVector3 {
        x: view_sphere.x,
        y: view_sphere.y,
        z: view_sphere.z,
    };
    for &mesh_id in &node_ref.meshes {
        let mesh = tree.mesh(mesh_id);
        if mesh.render_mesh.enabled == 0 {
            continue;
        }
        if !branch_inside {
            match frustum.contains_sphere(&mesh.sphere) {
                Containment::Outside => continue,
                Containment::Intersects => {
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
            if let Some(table) = horizon {
                let (disc_center, disc_radius) = mesh_horizon_disc(mesh);
                if horizon_culled_capped_xy(disc_center, disc_radius, mesh.horizon_bounds.max_z, table) {
                    continue;
                }
                if horizon_visible_capped_xy(disc_center, disc_radius, mesh.horizon_bounds.max_z, table) {
                    // The conservative accept skips the OBB fallback.
                } else {
                    if horizon_culled_bounds(&mesh.horizon_bounds, table) {
                        continue;
                    }
                }
            }
            output.push_mesh(mesh.render_mesh)?;
        }
    }
    Ok(())
}

#[test]
fn node_prune_equivalence_invariant() {
    let mut seed: u32 = 42;
    let mut rng = || {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        seed
    };
    let mut rand_f32 = |min: f32, max: f32| {
        let r = rng() as f32 / u32::MAX as f32;
        min + r * (max - min)
    };

    for trial in 0..20 {
        let mut tree = QuadTree::default();
        tree.set_box(8192.0, D3dxVector2::default());

        let elong_x = trial % 4 == 0;
        let elong_y = trial % 4 == 1;
        let wide_nodes = trial % 4 == 2;

        for i in 0..100 {
            let x = if elong_x {
                rand_f32(-3000.0, 3000.0)
            } else if elong_y {
                rand_f32(-10.0, 10.0)
            } else if wide_nodes {
                rand_f32(-4000.0, 4000.0)
            } else {
                rand_f32(-2000.0, 2000.0)
            };

            let y = if elong_x {
                rand_f32(-10.0, 10.0)
            } else if elong_y {
                rand_f32(-3000.0, 3000.0)
            } else if wide_nodes {
                rand_f32(-4000.0, 4000.0)
            } else {
                rand_f32(-2000.0, 2000.0)
            };

            let z = if trial % 3 == 0 {
                rand_f32(-200.0, -50.0) // negative delta bias
            } else if trial % 3 == 1 {
                0.0 // zero top delta bias
            } else {
                rand_f32(50.0, 200.0) // positive top delta bias
            };

            let radius = rand_f32(5.0, 150.0);
            let max_z = z + rand_f32(-20.0, 100.0);
            insert_test_mesh(
                &mut tree,
                BoundingSphere {
                    center: D3dxVector3 { x, y, z },
                    radius,
                },
                BoundingBox::default(),
                Some(make_test_bounds(max_z)),
                D3dxMatrix::identity(),
                false,
                false,
                i,
                3,
                100 + i,
                1,
                200 + i,
            );
        }
        tree.calc_volume();

        let eye = if trial % 5 == 0 {
            D3dxVector3 {
                x: rand_f32(-50.0, 50.0),
                y: rand_f32(-50.0, 50.0),
                z: rand_f32(10.0, 100.0),
            }
        } else if trial % 5 == 1 {
            D3dxVector3 {
                x: 0.0,
                y: rand_f32(-1000.0, -500.0),
                z: rand_f32(0.0, 100.0),
            }
        } else {
            D3dxVector3 {
                x: rand_f32(-200.0, 200.0),
                y: rand_f32(-200.0, 200.0),
                z: rand_f32(0.0, 200.0),
            }
        };
        let mut max_slope = vec![0.0; 8 * 10];
        for bin in 0..8 {
            let mut running = f32::NEG_INFINITY;
            for ring in 0..10 {
                let idx = bin * 10 + ring;
                let val = rand_f32(-0.5, 1.5);
                running = running.max(val);
                max_slope[idx] = running;
            }
        }
        let table = HorizonTable {
            eye,
            bin_count: 8,
            ring_count: 10,
            ring_step: if trial % 2 == 0 { 256.0 } else { 128.0 },
            r_near: 0.0,
            bias_obj_z: 0.0,
            bias_z: 0.0,
            max_slope,
        };

        let view_sphere = D3dxVector4 {
            x: eye.x,
            y: eye.y,
            z: eye.z,
            w: rand_f32(500.0, 3000.0),
        };

        let mut output_normal = Vec::new();
        let mut stats_normal = HorizonCullStats::default();
        tree.get_visible_meshes_with_bands(
            &test_frustum_with_extent(4000.0),
            view_sphere,
            Some(&table),
            None,
            &mut output_normal,
            &mut stats_normal,
        )
        .unwrap();

        let mut output_no_prune = Vec::new();
        collect_meshes_no_node_prune(
            &tree,
            tree.root,
            &test_frustum_with_extent(4000.0),
            view_sphere,
            Some(&table),
            &mut output_no_prune,
            false,
        )
        .unwrap();

        let normal_texs: Vec<u32> = output_normal.iter().map(|m| m.tex).collect();
        let no_prune_texs: Vec<u32> = output_no_prune.iter().map(|m| m.tex).collect();
        assert_eq!(normal_texs, no_prune_texs);
    }
}

#[test]
fn empty_degenerate_nodes() {
    let mut tree = QuadTree::default();
    tree.set_box(400.0, D3dxVector2::default());
    insert_test_mesh(
        &mut tree,
        BoundingSphere {
            center: D3dxVector3 {
                x: 10.0,
                y: 10.0,
                z: 0.0,
            },
            radius: 5.0,
        },
        BoundingBox::default(),
        Some(make_test_bounds(f32::INFINITY)),
        D3dxMatrix::identity(),
        false,
        false,
        1,
        3,
        101,
        1,
        201,
    );
    tree.calc_volume();

    let table = HorizonTable {
        eye: D3dxVector3 { x: 0.0, y: 0.0, z: 50.0 },
        bin_count: 8,
        ring_count: 20,
        ring_step: 10.0,
        r_near: 0.0,
        bias_obj_z: 0.0,
        bias_z: 0.0,
        max_slope: vec![1.0; 8 * 20],
    };

    let mut output = Vec::new();
    let mut stats = HorizonCullStats::default();
    tree.get_visible_meshes_with_bands(
        &test_frustum(),
        D3dxVector4 {
            x: 0.0,
            y: 0.0,
            z: 50.0,
            w: 2000.0,
        },
        Some(&table),
        None,
        &mut output,
        &mut stats,
    )
    .unwrap();

    assert_eq!(output.len(), 1);
    assert_eq!(stats.nodes_pruned, 0);
}

#[test]
fn below_eye_node_cull_soundness() {
    let mut tree = QuadTree::default();
    tree.set_box(1000.0, D3dxVector2::default());

    insert_test_mesh(
        &mut tree,
        BoundingSphere {
            center: D3dxVector3 {
                x: 200.0,
                y: 0.0,
                z: -10.0,
            },
            radius: 10.0,
        },
        BoundingBox::default(),
        Some(make_test_bounds(-10.0)),
        D3dxMatrix::identity(),
        false,
        false,
        1,
        3,
        101,
        1,
        201,
    );
    tree.calc_volume();

    let table = HorizonTable {
        eye: D3dxVector3 { x: 0.0, y: 0.0, z: 50.0 },
        bin_count: 8,
        ring_count: 10,
        ring_step: 100.0,
        r_near: 0.0,
        bias_obj_z: 0.0,
        bias_z: 0.0,
        max_slope: vec![-0.4; 8 * 10],
    };

    let mut output = Vec::new();
    let mut stats = HorizonCullStats::default();
    tree.get_visible_meshes_with_bands(
        &test_frustum(),
        D3dxVector4 {
            x: 0.0,
            y: 0.0,
            z: 50.0,
            w: 2000.0,
        },
        Some(&table),
        None,
        &mut output,
        &mut stats,
    )
    .unwrap();

    let mut output_no_prune = Vec::new();
    collect_meshes_no_node_prune(
        &tree,
        tree.root,
        &test_frustum(),
        D3dxVector4 {
            x: 0.0,
            y: 0.0,
            z: 50.0,
            w: 2000.0,
        },
        Some(&table),
        &mut output_no_prune,
        false,
    )
    .unwrap();

    assert_eq!(output.len(), output_no_prune.len());
}

#[test]
fn ring_eye_near_boundaries() {
    let mut tree = QuadTree::default();
    tree.set_box(400.0, D3dxVector2::default());
    insert_test_mesh(
        &mut tree,
        BoundingSphere {
            center: D3dxVector3 { x: 2.0, y: 0.0, z: 0.0 },
            radius: 5.0,
        },
        BoundingBox::default(),
        Some(make_test_bounds(10.0)),
        D3dxMatrix::identity(),
        false,
        false,
        1,
        3,
        101,
        1,
        201,
    );
    tree.calc_volume();

    let table = HorizonTable {
        eye: D3dxVector3 { x: 0.0, y: 0.0, z: 0.0 },
        bin_count: 8,
        ring_count: 5,
        ring_step: 10.0,
        r_near: 0.0,
        bias_obj_z: 0.0,
        bias_z: 0.0,
        max_slope: vec![1.0; 8 * 5],
    };

    let mut output = Vec::new();
    let mut stats = HorizonCullStats::default();
    tree.get_visible_meshes_with_bands(
        &test_frustum(),
        D3dxVector4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 2000.0,
        },
        Some(&table),
        None,
        &mut output,
        &mut stats,
    )
    .unwrap();

    assert_eq!(output.len(), 1);
    assert_eq!(stats.nodes_pruned, 0);
}

#[test]
fn post_optimize_monotonicity() {
    let mut tree = QuadTree::default();
    tree.set_box(1000.0, D3dxVector2::default());
    for i in 0..50 {
        insert_test_mesh(
            &mut tree,
            BoundingSphere {
                center: D3dxVector3 {
                    x: i as f32 * 10.0 - 250.0,
                    y: i as f32 * 5.0 - 125.0,
                    z: 0.0,
                },
                radius: 5.0,
            },
            BoundingBox::default(),
            Some(make_test_bounds(i as f32 * 2.0)),
            D3dxMatrix::identity(),
            false,
            false,
            i,
            3,
            100 + i,
            1,
            200 + i,
        );
    }
    tree.optimize();
    tree.calc_volume();

    fn verify_monotonicity(tree: &QuadTree, node_id: NodeId) -> (f32, bool) {
        let node = tree.node(node_id);
        let mut max_z = f32::NEG_INFINITY;
        let mut has_children = false;
        for child in node.children.into_iter().flatten() {
            has_children = true;
            let (child_max, _) = verify_monotonicity(tree, child);
            max_z = max_z.max(child_max);
        }
        if !has_children {
            for &mesh_id in &node.meshes {
                let mesh = tree.mesh(mesh_id);
                max_z = max_z.max(mesh.horizon_bounds.max_z);
            }
        } else {
            assert!(node.meshes.is_empty(), "Node has children but also direct meshes!");
        }
        assert!(
            node.max_z >= max_z,
            "Node max_z ({}) < child/mesh max_z ({})",
            node.max_z,
            max_z
        );
        (node.max_z, has_children)
    }

    verify_monotonicity(&tree, tree.root);
}

#[test]
fn node_xy_box_containment_invariant() {
    let mut tree = QuadTree::default();
    tree.set_box(2000.0, D3dxVector2::default());
    let mut seed: u32 = 12345;
    let mut rng = || {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        seed
    };
    let mut rand_f32 = |min: f32, max: f32| {
        let r = rng() as f32 / u32::MAX as f32;
        min + r * (max - min)
    };

    for i in 0..100 {
        let x = rand_f32(-1000.0, 1000.0);
        let y = rand_f32(-1000.0, 1000.0);
        let z = rand_f32(-100.0, 100.0);
        let radius = rand_f32(5.0, 50.0);
        insert_test_mesh(
            &mut tree,
            BoundingSphere {
                center: D3dxVector3 { x, y, z },
                radius,
            },
            BoundingBox::default(),
            Some(make_test_bounds(z + 10.0)),
            D3dxMatrix::identity(),
            false,
            false,
            i,
            3,
            100 + i,
            1,
            200 + i,
        );
    }
    tree.optimize();
    tree.calc_volume();

    fn verify_containment(tree: &QuadTree, node_id: NodeId) -> (D3dxVector2, D3dxVector2) {
        let node = tree.node(node_id);
        let mut expected_min = D3dxVector2 {
            x: f32::INFINITY,
            y: f32::INFINITY,
        };
        let mut expected_max = D3dxVector2 {
            x: f32::NEG_INFINITY,
            y: f32::NEG_INFINITY,
        };

        let mut has_children = false;
        for child in node.children.into_iter().flatten() {
            has_children = true;
            let (child_min, child_max) = verify_containment(tree, child);
            expected_min.x = expected_min.x.min(child_min.x);
            expected_min.y = expected_min.y.min(child_min.y);
            expected_max.x = expected_max.x.max(child_max.x);
            expected_max.y = expected_max.y.max(child_max.y);
        }
        if !has_children {
            for &mesh_id in &node.meshes {
                let mesh = tree.mesh(mesh_id);
                let cx = mesh.sphere.center.x;
                let cy = mesh.sphere.center.y;
                let r = mesh.sphere.radius;
                expected_min.x = expected_min.x.min(cx - r);
                expected_min.y = expected_min.y.min(cy - r);
                expected_max.x = expected_max.x.max(cx + r);
                expected_max.y = expected_max.y.max(cy + r);
            }
        } else {
            assert!(node.meshes.is_empty(), "Node has children but also direct meshes!");
        }

        if !node.sphere.empty() {
            assert!(node.xy_min.x <= expected_min.x + 1e-4);
            assert!(node.xy_min.y <= expected_min.y + 1e-4);
            assert!(node.xy_max.x >= expected_max.x - 1e-4);
            assert!(node.xy_max.y >= expected_max.y - 1e-4);
        }
        (node.xy_min, node.xy_max)
    }

    verify_containment(&tree, tree.root);
}

#[test]
fn node_prune_tighter_than_sphere() {
    let mut tree = QuadTree::default();
    tree.set_box(1000.0, D3dxVector2::default());
    insert_test_mesh(
        &mut tree,
        BoundingSphere {
            center: D3dxVector3 {
                x: 200.0,
                y: -100.0,
                z: 0.0,
            },
            radius: 10.0,
        },
        BoundingBox::default(),
        Some(make_test_bounds(0.0)),
        D3dxMatrix::identity(),
        false,
        false,
        1,
        3,
        101,
        1,
        201,
    );
    insert_test_mesh(
        &mut tree,
        BoundingSphere {
            center: D3dxVector3 {
                x: 200.0,
                y: 100.0,
                z: 0.0,
            },
            radius: 10.0,
        },
        BoundingBox::default(),
        Some(make_test_bounds(0.0)),
        D3dxMatrix::identity(),
        false,
        false,
        2,
        3,
        102,
        1,
        202,
    );
    tree.calc_volume();

    // The node sphere sees -0.25, while the tighter rectangle sees -0.20.
    let mut max_slope = vec![-0.25; 8 * 10];
    for bin in 0..8 {
        max_slope[bin * 10 + 1] = -0.25;
        for ring in 2..10 {
            max_slope[bin * 10 + ring] = -0.20;
        }
    }

    let table = HorizonTable {
        eye: D3dxVector3 { x: 0.0, y: 0.0, z: 50.0 },
        bin_count: 8,
        ring_count: 10,
        ring_step: 50.0,
        r_near: 0.0,
        bias_obj_z: 0.0,
        bias_z: 0.0,
        max_slope,
    };

    let mut output = Vec::new();
    let mut stats = HorizonCullStats::default();
    tree.get_visible_meshes_with_bands(
        &test_frustum(),
        D3dxVector4 {
            x: 0.0,
            y: 0.0,
            z: 50.0,
            w: 2000.0,
        },
        Some(&table),
        None,
        &mut output,
        &mut stats,
    )
    .unwrap();

    assert_eq!(output.len(), 0);
    assert_eq!(stats.nodes_pruned, 1);

    let node = tree.node(tree.root);
    let sphere_culled = horizon_culled_capped(node.sphere, node.max_z, &table);
    assert!(!sphere_culled, "Old sphere culling would have culled, but it shouldn't!");
}

#[test]
fn node_prune_non_finite_max_z_fails_open() {
    let mut tree = QuadTree::default();
    tree.set_box(400.0, D3dxVector2::default());
    insert_test_mesh(
        &mut tree,
        BoundingSphere {
            center: D3dxVector3 {
                x: 100.0,
                y: 0.0,
                z: 0.0,
            },
            radius: 10.0,
        },
        BoundingBox::default(),
        Some(make_test_bounds(f32::NEG_INFINITY)),
        D3dxMatrix::identity(),
        false,
        false,
        1,
        3,
        101,
        1,
        201,
    );
    tree.calc_volume();

    let table = HorizonTable {
        eye: D3dxVector3 { x: 0.0, y: 0.0, z: 50.0 },
        bin_count: 8,
        ring_count: 10,
        ring_step: 50.0,
        r_near: 0.0,
        bias_obj_z: 0.0,
        bias_z: 0.0,
        max_slope: vec![-10.0; 8 * 10], // very low slope, would cull anything if max_z was negative infinity
    };

    let mut output = Vec::new();
    let mut stats = HorizonCullStats::default();
    tree.get_visible_meshes_with_bands(
        &test_frustum(),
        D3dxVector4 {
            x: 0.0,
            y: 0.0,
            z: 50.0,
            w: 2000.0,
        },
        Some(&table),
        None,
        &mut output,
        &mut stats,
    )
    .unwrap();

    assert_eq!(stats.nodes_pruned, 0);
}
