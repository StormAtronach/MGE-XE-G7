//! The map tiles that this program draws (record [`super::MAP_TILE_ID`]): one exterior cell of
//! the local map from straight above, from the distant land and the distant statics.
//!
//! At each crossing of a cell border the game draws up to five tiles, and nine at a new place (a
//! load, a door, a teleport): it moves the geometry of its loaded cells into the map, draws the
//! tiles and moves the geometry back, all in one frame of its main thread. With MWSE's override `MWSE_NATIVE_OVERRIDE_MAP_TILE_SOURCE` d3d8.dll takes
//! such a tile: the game then draws an empty picture, and the host asks here for the cell
//! ([`nirender_wgpu::Extension::draw_map_tile`]) before it copies the tile.
//!
//! The method and the numbers of the light are those of MGE XES (`maptiles.cpp`,
//! `maptile.h.fsl`), with the permission of its author; the scene that stays where it is is an
//! idea of StormAtronach, from MWSE.
//!
//! The draws are those of a view with one sample (the pipelines of a picture, with the core mods'
//! hooks), with a view group of their own: a fixed light, no fog, no lamps. A tile has no grass
//! and no water of a volume.

use super::lamp_grid::LampBinding;
use super::view::{self, View, ViewBinding};
use nirender_wgpu::SceneView;
use nirender_wgpu::objects::{Create, CreateView};
use nirender_wgpu::wgpu;

/// The light of a tile, white: the ambient light, and a sun from the west at 45 degrees. MGE XES
/// fitted them to the tiles of the game.
const AMBIENT: f32 = 0.305;
const SUN: f32 = 0.69;
/// The direction that the light of the sun goes.
const SUN_DIRECTION: [f32; 3] = [std::f32::consts::FRAC_1_SQRT_2, 0.0, -std::f32::consts::FRAC_1_SQRT_2];

/// The height of the camera over the sea, and the end of its view: more than any land.
const HEIGHT: f32 = 100_000.0;
const FAR: f32 = 2.0 * HEIGHT;
/// A distance past every view: where the fog of a tile starts.
const NO_FOG: f32 = 1.0e8;

/// The water over the sea bed, as the plain game draws it on Direct3D 8: a dark layer that hides
/// three quarters of the sea bed. A lighter share shows the step between the ground textures of two
/// cells, at the border of their tiles.
const WATER_WGSL: &str = r#"
// A triangle on the plane of the sea that covers the cell under the camera.
@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1));
    return clip_of(vec3f(u.eye.xy + corner * 4096.0, u.flags.w));
}

@fragment fn fs() -> @location(0) vec4f {
    return vec4f(0.094, 0.098, 0.094, 0.75);
}
"#;

/// The shader of the water of a tile.
pub(super) fn water_source() -> String {
    format!("{}{WATER_WGSL}", view::wgsl())
}

/// The view and the projection of the tile of `cell`, with the layout of Direct3D, and its eye:
/// over the centre of the cell, straight down, with the north at the top.
pub(super) fn camera(cell: [i32; 2]) -> ([f32; 16], [f32; 16], [f32; 3]) {
    let [x, y] = cell.map(|c| (c as f32 + 0.5) * super::CELL);
    let view = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, -x, -y, HEIGHT, 1.0,
    ];
    let half = super::CELL / 2.0;
    let projection = [
        1.0 / half,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0 / half,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0 / FAR,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    (view, projection, [x, y, HEIGHT])
}

/// The values of the view of a tile: `sea` is the height of the sea.
fn view_of(cell: [i32; 2], sea: f32) -> View {
    let (view, projection, eye) = camera(cell);
    let projection = nirender_wgpu::depth::gpu_projection(&projection);
    View {
        view_projection: nirender_wgpu::matrix::multiply(&view, &projection),
        eye: [eye[0], eye[1], eye[2], 0.0],
        fog_color: [0.0; 4],
        fog: [0.0, 1.0, NO_FOG, 2.0 * NO_FOG],
        flags: [0.0, 0.0, 0.0, sea],
        sun_direction: [SUN_DIRECTION[0], SUN_DIRECTION[1], SUN_DIRECTION[2], 0.0],
        sun_color: [SUN, SUN, SUN, 0.0],
        ambient: [AMBIENT, AMBIENT, AMBIENT, 0.0],
        sun_pos: [0.0; 4],
        sky: [0.0; 4],
        outscatter: [0.0; 4],
        inscatter: [0.0; 4],
        sun_altitude: [0.0; 4],
        relative: view::relative(&view, &projection, eye),
        debug: [0.0; 4],
        camera_z: [0.0, 0.0, -1.0, 0.0],
    }
}

/// What the tiles share. The picture and its depth are used again for each tile: the host copies
/// a tile before it asks for the next one.
pub(super) struct MapTiles {
    /// A grid without a lamp.
    no_lamps: LampBinding,
    water: wgpu::RenderPipeline,
    picture: Option<Picture>,
}

struct Picture {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl Picture {
    fn new(scene: &SceneView, size: (u32, u32)) -> Picture {
        let texture = |label, format, usage| {
            scene
                .device
                .counted_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .counted_view(&Default::default())
        };
        Picture {
            size,
            color: texture("map tile", scene.target_format, wgpu::TextureUsages::TEXTURE_BINDING),
            depth: texture("map tile, depth", scene.depth_format, wgpu::TextureUsages::empty()),
        }
    }
}

impl MapTiles {
    pub(super) fn new(scene: &SceneView, views: &ViewBinding) -> MapTiles {
        let device = scene.device;
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("map tile, water"),
            source: wgpu::ShaderSource::Wgsl(water_source().into()),
        });
        let layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("map tile, water"),
            bind_group_layouts: &[Some(&views.layout)],
            immediate_size: 0,
        });
        let water = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("map tile, water"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            // The land and the statics over the sea hide it.
            depth_stencil: Some(wgpu::DepthStencilState {
                format: scene.depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(nirender_wgpu::depth::compare(wgpu::CompareFunction::LessEqual)),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: scene.target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        MapTiles {
            no_lamps: LampBinding::new(device),
            water,
            picture: None,
        }
    }

    /// Draws the tile of `cell` into the picture of the tiles: `world` draws the land and the
    /// statics with the view group that it gets, and the water goes over them.
    pub(super) fn draw(
        &mut self,
        scene: &SceneView,
        views: &ViewBinding,
        cell: [i32; 2],
        sea: f32,
        size: (u32, u32),
        encoder: &mut wgpu::CommandEncoder,
        world: impl FnOnce(&mut wgpu::RenderPass<'static>, &wgpu::BindGroup),
    ) -> wgpu::TextureView {
        // The values in a buffer of its own: two tiles can be in one submit.
        let values = scene.device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("map tile, view"),
            contents: bytemuck::bytes_of(&view_of(cell, sea)),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = views.group_for(scene.device, &self.no_lamps, &values);
        if self.picture.as_ref().is_none_or(|picture| picture.size != size) {
            self.picture = None;
        }
        let picture = self.picture.get_or_insert_with(|| Picture::new(scene, size));
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("map tile"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &picture.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &picture.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(nirender_wgpu::depth::clear(1.0)),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: scene.depth_format.has_stencil_aspect().then_some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Discard,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        world(&mut pass, &group);
        pass.set_pipeline(&self.water);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        picture.color.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A point of the world in the clip space of a tile, as the GPU gets it.
    fn clip(cell: [i32; 2], point: [f32; 3]) -> [f32; 3] {
        let (view, projection, _) = camera(cell);
        let m = nirender_wgpu::matrix::multiply(&view, &projection);
        core::array::from_fn(|i| point[0] * m[i] + point[1] * m[4 + i] + point[2] * m[8 + i] + m[12 + i])
    }

    #[test]
    fn a_tile_has_its_cell_with_the_north_at_the_top() {
        let near = |got: [f32; 3], wanted: [f32; 2]| {
            assert!(
                (got[0] - wanted[0]).abs() < 1e-3 && (got[1] - wanted[1]).abs() < 1e-3,
                "{got:?}, not {wanted:?}"
            );
            assert!((0.0..=1.0).contains(&got[2]), "{got:?}");
        };
        // The south-west corner of the cell (-3, -2) is the lower left of its tile.
        near(clip([-3, -2], [-24576.0, -16384.0, 0.0]), [-1.0, -1.0]);
        near(clip([-3, -2], [-16384.0, -8192.0, 30000.0]), [1.0, 1.0]);
        // The higher point is nearer.
        assert!(clip([0, 0], [1.0, 1.0, 500.0])[2] < clip([0, 0], [1.0, 1.0, -500.0])[2]);
    }

    #[test]
    fn the_water_of_a_tile_is_valid_wgsl() {
        super::super::shader_check::check("map tile, water", &water_source()).expect("valid");
    }
}
