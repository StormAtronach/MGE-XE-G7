//! The shaders of the chain that run before the draws that blend over the solid world
//! (`before_blends: true` in the first lines of the file): ambient occlusion.
//!
//! Such a shader finds the light that the solid surfaces take from each other, from their depth.
//! Steam, smoke, flames and glass write no depth. On the finished picture the shader would darken
//! them too, by what is behind them. So it runs when the picture has the solid world only, and the
//! draws that blend go over the result.
//!
//! The picture has more than one sample there, and it can hold light above 1. So the shader does
//! not write the picture. It gets a white `lastshader`: its output is then the factor of each
//! pixel, and one draw multiplies the picture by it.

use nirender_wgpu::gpu::KeptGroup;
use nirender_wgpu::objects::Create;
use nirender_wgpu::{SceneView, wgpu};

use super::*;

/// The blend of the factor: target * factor, and the alpha of the target stays.
pub const FACTOR_BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Dst,
        dst_factor: wgpu::BlendFactor::Zero,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// The factor of a pixel, in 0..1: a shader here takes light away and adds none.
pub(super) const FACTOR_SHADER: &str = "
@group(0) @binding(0) var factor: texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index >> 1u) * 4 - 1);
    return vec4f(x, y, 0.0, 1.0);
}

@fragment fn fs(@builtin(position) position: vec4f) -> @location(0) vec4f {
    return vec4f(saturate(textureLoad(factor, vec2i(position.xy), 0).rgb), 1.0);
}
";

/// The draw that multiplies the picture by the factor.
pub(super) struct FactorDraw {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    samples: u32,
    kept: KeptGroup,
    /// The group of the factor of this picture.
    group: Option<wgpu::BindGroup>,
}

impl FactorDraw {
    fn new(scene: &SceneView) -> FactorDraw {
        const LABEL: &str = "post: the factor before the blends";
        let _long = nirender_wgpu::LongStep::begin();
        let device = scene.device;
        let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(LABEL),
            entries: &[texture(
                0,
                wgpu::TextureSampleType::Float { filterable: false },
                wgpu::TextureViewDimension::D2,
            )],
        });
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(LABEL),
            source: wgpu::ShaderSource::Wgsl(FACTOR_SHADER.into()),
        });
        let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(LABEL),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(LABEL),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            // In the pass of the world: no test of the depth and no write.
            depth_stencil: Some(wgpu::DepthStencilState {
                format: scene.depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: scene.multisample(false),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: scene.target_format,
                    blend: Some(FACTOR_BLEND),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        FactorDraw {
            pipeline,
            layout,
            samples: scene.samples,
            kept: KeptGroup::default(),
            group: None,
        }
    }
}

impl Post {
    /// A shader of the chain runs before the blends in this environment.
    pub fn runs_before_blends(&self, environment_flags: u32) -> bool {
        self.chain.iter().any(|c| c.before_blends && c.runs_in(environment_flags))
    }

    /// Runs the shaders of [`ChainPart::BeforeBlends`] on a white picture, for
    /// [`Post::draw_factor`]. `view` is a state of its own: the chain at the end of the frame
    /// writes that of the main view. False: no shader ran.
    #[allow(clippy::too_many_arguments)]
    pub fn run_before_blends(
        &mut self,
        view: &mut PostView,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        variables: &Variables,
        environment_flags: u32,
        distant: Option<[f32; 2]>,
        around: Around,
    ) -> bool {
        let Some(depth) = scene.depth else { return false };
        let device = scene.device;
        view.size_textures(device, scene.target_size);
        let (white, black) = (self.white.clone(), self.black.clone());
        let part = ChainPart::BeforeBlends;
        let last = self.draw_chain(
            view,
            scene,
            encoder,
            (&white, &black, depth, None),
            variables,
            environment_flags,
            distant,
            around,
            part,
        );
        let Some(last) = last else { return false };
        if self.factor_draw.as_ref().is_none_or(|draw| draw.samples != scene.samples) {
            self.factor_draw = Some(FactorDraw::new(scene));
        }
        let draw = self.factor_draw.as_mut().expect("made above");
        draw.group = Some(
            draw.kept
                .get(
                    device,
                    &wgpu::BindGroupDescriptor {
                        label: Some("post factor"),
                        layout: &draw.layout,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view.pool[last].view),
                        }],
                    },
                )
                .clone(),
        );
        true
    }

    /// Multiplies the picture of the open pass by the factor of [`Post::run_before_blends`].
    pub fn draw_factor(&self, pass: &mut wgpu::RenderPass<'static>) {
        let Some(draw) = self.factor_draw.as_ref() else { return };
        let Some(group) = draw.group.as_ref() else { return };
        pass.set_pipeline(&draw.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each shader of the chain runs one time in a picture, before the blends or at the end.
    #[test]
    fn a_shader_runs_one_time_in_a_picture() {
        for before_blends in [true, false] {
            let early = ChainPart::BeforeBlends.takes(before_blends);
            let late = |world_done| ChainPart::Picture { world_done }.takes(before_blends);
            assert_eq!(early, before_blends);
            assert_ne!(early, late(true));
            assert!(late(false), "a picture whose world had no such run has all");
        }
    }

    #[test]
    fn the_shader_of_the_factor_is_valid() {
        crate::renderer::shader_check::check("post factor", FACTOR_SHADER).unwrap();
    }
}
