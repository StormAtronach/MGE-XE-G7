//! The height of the land from above, one texture for the whole world: what a post shader reads
//! with `land_height` (post.rs, the ground mist). The GPU makes it one time, from the terrain
//! meshes of the distant land when they load, and nothing of it runs in a frame.
//!
//! Red is the height of the land, blurred a little, so that a ditch or a rock is not a step in
//! it. Green is the mean height of the wide surroundings: land under its green value lies in a
//! valley. The sea counts as land at the height 0, its level in every exterior.

use nirender_wgpu::objects::{Create, CreateView};
use nirender_wgpu::{SceneView, wgpu};

use super::Mesh;
use super::post::{full_screen_pass, full_screen_pipeline};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// The least size of a texel in world units: 16 for each side of a cell. The land has a vertex
/// each 128 units.
const TEXEL: f32 = 512.0;

/// The most texels on a side. A larger world gets larger texels.
const MOST_TEXELS: f32 = 2048.0;

/// The texels of sea around the land, so that the wide blur ends before the edge.
const MARGIN: f32 = 24.0;

/// The standard deviations of the two blurs in world units.
const NEAR_BLUR: f32 = 500.0;
const WIDE_BLUR: f32 = 4500.0;

/// The land from above: x to the right, y up in clip space, the height as the colour.
const HEIGHT_SHADER: &str = "
// xy the least corner of the map, zw 1 over its size, in world units.
@group(0) @binding(0) var<uniform> place: vec4f;

struct Out {
    @builtin(position) position: vec4f,
    @location(0) height: f32,
}

@vertex fn vs(@location(0) position: vec3f) -> Out {
    var out: Out;
    let at = (position.xy - place.xy) * place.zw;
    out.position = vec4f(2.0 * at - 1.0, 0.0, 1.0);
    out.height = position.z;
    return out;
}

@fragment fn fs(in: Out) -> @location(0) vec4f {
    let height = max(in.height, 0.0);
    return vec4f(height, height, 0.0, 1.0);
}
";

/// One axis of the two blurs: red with the near one, green with the wide one.
const BLUR_SHADER: &str = "
// xy the step of the axis in texels, z and w the standard deviations of the blurs in texels.
@group(0) @binding(0) var<uniform> blur: vec4f;
@group(0) @binding(1) var source: texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i32(index & 1u) * 4 - 1), f32(i32(index >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let last = vec2i(textureDimensions(source)) - 1;
    let reach = i32(ceil(2.5 * blur.w));
    var sum = vec2f(0.0);
    var weights = vec2f(0.0);
    for (var i = -reach; i <= reach; i++) {
        let texel = clamp(vec2i(at.xy) + i * vec2i(blur.xy), vec2i(0), last);
        let away = vec2f(f32(i)) / blur.zw;
        let weight = exp(-0.5 * away * away);
        sum += weight * textureLoad(source, texel, 0).rg;
        weights += weight;
    }
    return vec4f(sum / weights, 0.0, 1.0);
}
";

/// The place of the map in the world, from the bounds of the land.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    corner: [f32; 2],
    texel: f32,
    texels: [u32; 2],
}

impl Place {
    fn of(least: [f32; 2], most: [f32; 2]) -> Place {
        let side = (most[0] - least[0]).max(most[1] - least[1]).max(1.0);
        let texel = (side / (MOST_TEXELS - 2.0 * MARGIN)).max(TEXEL);
        Place {
            corner: least.map(|v| v - MARGIN * texel),
            texel,
            texels: core::array::from_fn(|i| {
                (((most[i] - least[i]) / texel).ceil() + 2.0 * MARGIN).clamp(1.0, MOST_TEXELS) as u32
            }),
        }
    }

    /// The least corner, and 1 over the size.
    fn values(&self) -> [f32; 4] {
        let over = |texels: u32| 1.0 / (texels as f32 * self.texel);
        [self.corner[0], self.corner[1], over(self.texels[0]), over(self.texels[1])]
    }
}

pub struct LandHeight {
    pub view: wgpu::TextureView,
    /// xy the least corner of the map in the world, zw 1 over its size.
    pub place: [f32; 4],
}

impl LandHeight {
    /// The map of `meshes`, whose vertices have the layout `vertex` and lie between the corners
    /// `least` and `most`. Its passes go to the GPU before the frame.
    pub fn new(
        scene: &SceneView,
        meshes: &[Mesh],
        vertex: wgpu::VertexBufferLayout<'_>,
        least: [f32; 2],
        most: [f32; 2],
    ) -> LandHeight {
        let device = scene.device;
        let place = Place::of(least, most);
        let uniform = |label, values: [f32; 4]| {
            device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(&values),
                usage: wgpu::BufferUsages::UNIFORM,
            })
        };
        let map = || {
            device
                .counted_texture(&wgpu::TextureDescriptor {
                    label: Some("land height"),
                    size: wgpu::Extent3d {
                        width: place.texels[0],
                        height: place.texels[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .counted_view(&Default::default())
        };
        let uniform_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("land height"),
        });

        // The heights.
        let height_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("land height"),
            entries: &[uniform_entry],
        });
        let height_pipeline = height_pipeline(device, &height_layout, vertex);
        let place_uniform = uniform("land height", place.values());
        let height_group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("land height"),
            layout: &height_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: place_uniform.as_entire_binding(),
            }],
        });
        let heights = map();
        {
            let mut pass = full_screen_pass(&mut encoder, &heights, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_pipeline(&height_pipeline);
            pass.set_bind_group(0, &height_group, &[]);
            for mesh in meshes {
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_index_buffer(mesh.indexes.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }
        }

        // The blurs, one axis after the other.
        let blur_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("land height blur"),
            entries: &[
                uniform_entry,
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let blur_pipeline = full_screen_pipeline(device, "land height blur", BLUR_SHADER, &blur_layout, FORMAT);
        let mut view = heights;
        for axis in [[1.0, 0.0], [0.0, 1.0]] {
            let values = [axis[0], axis[1], NEAR_BLUR / place.texel, WIDE_BLUR / place.texel];
            let blur_uniform = uniform("land height blur", values);
            let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("land height blur"),
                layout: &blur_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: blur_uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                ],
            });
            let target = map();
            let mut pass = full_screen_pass(&mut encoder, &target, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_pipeline(&blur_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            view = target;
        }
        scene.commands.defer(encoder.finish());
        println!(
            "distant land: the height map of the land has {} x {} texels of {:.0} units",
            place.texels[0], place.texels[1], place.texel
        );
        LandHeight {
            view,
            place: place.values(),
        }
    }
}

fn height_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    vertex: wgpu::VertexBufferLayout<'_>,
) -> wgpu::RenderPipeline {
    let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("land height"),
        source: wgpu::ShaderSource::Wgsl(HEIGHT_SHADER.into()),
    });
    let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("land height"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("land height"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: &[Some(vertex)],
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(FORMAT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shaders_of_the_height_map_are_valid() {
        let check = crate::renderer::shader_check::check;
        check("land height", HEIGHT_SHADER).unwrap();
        check("land height blur", BLUR_SHADER).unwrap();
    }

    /// The land lies inside the map with the margin around it, and a world too large for the
    /// least texel gets larger ones.
    #[test]
    fn the_map_holds_the_land_and_its_margin() {
        let vanilla = Place::of([-229376.0, -245760.0], [229376.0, 229376.0]);
        assert_eq!(vanilla.texel, TEXEL);
        assert_eq!(vanilla.texels, [896 + 48, 928 + 48]);
        let large = Place::of([-1.0e6, -5.0e5], [1.0e6, 5.0e5]);
        assert!(large.texel > TEXEL);
        assert!(large.texels.iter().all(|texels| *texels <= MOST_TEXELS as u32));
        for (place, least, most) in [
            (vanilla, [-229376.0, -245760.0], [229376.0, 229376.0]),
            (large, [-1.0e6, -5.0e5], [1.0e6, 5.0e5]),
        ] {
            let values = place.values();
            for i in 0..2 {
                let margin = 0.99 * MARGIN * place.texel * values[2 + i];
                assert!((least[i] - values[i]) * values[2 + i] >= margin);
                assert!((most[i] - values[i]) * values[2 + i] <= 1.0 - margin);
            }
        }
    }
}
