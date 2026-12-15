//! The caustics of the sun under the sea: `XE Mod Caustics.fx`.
//!
//! A pass over the picture of the game at the end of its world scene, before the surfaces of
//! water volumes. For a pixel of the game under the level of the water, the light that the
//! waves send down modulates its colour (`water::caustics`, the function that the surfaces of
//! water volumes have too): brighter where the waves focus it, and darker in the mean, less
//! with the depth of the water and with the distance. Not in a dry space: the pass is drawn
//! with the count of the dry spaces in the stencil buffer (`water::Water::draw_sea_caustics`).
//!
//! The pass reads no copy of the picture: a blend multiplies the target by twice the colour
//! of the shader (`2 * colour * target`). The colour of an 8-bit target is at most 1, so one
//! draw multiplies by at most 2: a larger factor takes more draws (`draws`), each with the
//! part of the factor between 2^n and 2^(n+1).
//!
//! The hooks of `XE Mod Caustics.wgsl` (`core_mods`, [`CAUSTICS_INTERFACE`]) give the factor of
//! each channel and how far above the level the pass covers. The built-ins give the caustics
//! above. The draws stay those of the strength: a factor of a hook is at most 2^draws.

use nirender_wgpu::gpu::KeptGroup;
use nirender_wgpu::objects::Create;
use nirender_wgpu::{SceneView, wgpu};

use super::core_files::CAUSTICS;
use super::core_mods::{CAUSTICS_INTERFACE, fragment_entry};

/// The draws of the chain for a strength: the factor of a pixel is at most 1 + `strength`
/// (`water::caustics`), and each draw multiplies by at most 2.
fn draws(strength: f32) -> u32 {
    (1.0 + strength.max(0.0)).log2().ceil().max(1.0) as u32
}

/// The blend of the caustics: it multiplies the target, colour * target + target * colour; the
/// alpha is a replace. The clamp of the float scene reads it before each draw (W766).
pub(super) const BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Dst,
        dst_factor: wgpu::BlendFactor::Src,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::REPLACE,
};

/// The shader of the pass with the caustics hooks `hooks` (`core_mods::CoreMods::caustics_hooks`).
pub(super) fn shader(hooks: &str) -> String {
    format!(
        "{}{}{CAUSTICS_INTERFACE}{}{}{}{hooks}",
        super::view::wgsl(),
        nirender_wgpu::depth::wgsl(),
        CAUSTICS.stored(Some("caustics")),
        super::water::caustics(),
        super::blend::DISTANCE
    )
}

/// What the caustics need from the frame.
pub struct CausticsFrame {
    pub water_level: f32,
    /// The time of the waves, as the water has it.
    pub time: f32,
    pub sun_vis: f32,
    pub fog_color_far: [f32; 3],
    /// The view range of the game (the game view has the start and the end of its fog).
    pub near_view_range: f32,
    /// The colour of the sun as the engine gives it (the scene's, before the multipliers of
    /// MGE XE): under water it holds the colour of the water (`underwater`).
    pub sun_color: [f32; 3],
    /// The colour of the water, and the weight of it in the engine's sun in this frame
    /// ([`underwater_values`]).
    pub underwater: [f32; 4],
}

/// The `underwater` of the caustics: the colour of the water (Morrowind.ini `[Weather]`
/// Underwater Color), and the weight by which the engine mixed it into its sun in this frame,
/// `mixing`. The weight is 0 when the engine does not mix, and 0 in a scene with no sun: its sun
/// colour is 0 then, and a hook would take back no sun from it (verdict 1098 C1).
pub fn underwater_values(colour: [f32; 3], mixing: Option<f32>, sun: bool) -> [f32; 4] {
    let weight = mixing.filter(|_| sun).unwrap_or(0.0);
    [colour[0], colour[1], colour[2], weight]
}

pub struct Caustics {
    pipeline: wgpu::RenderPipeline,
    /// The same, outside the dry spaces.
    pipeline_cut: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    wave_sampler: wgpu::Sampler,
    /// The strength setting, `distant_land.water.caustics_intensity` (0 to 100). A mod can
    /// change it while the game runs: the renderer sets it before each draw.
    pub intensity: f32,
    /// The group of the draw, kept while what it binds stays the same.
    group: KeptGroup,
}

impl Caustics {
    /// `cut` is the stencil test of a pixel outside the dry spaces (`water::Water::dry_cut`).
    /// `view_layout` is that of the view group (`view.rs`), group 0 of the pipeline: the
    /// caller binds the group of the game view. `hooks` are the caustics hooks.
    pub fn new(
        scene: &SceneView,
        intensity: f32,
        cut: wgpu::StencilState,
        view_layout: &wgpu::BindGroupLayout,
        hooks: &str,
    ) -> Self {
        let device = scene.device;
        let texture = |binding, sample_type, dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: dimension,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("caustics"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2),
                texture(
                    2,
                    wgpu::TextureSampleType::Float { filterable: true },
                    wgpu::TextureViewDimension::D3,
                ),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let source = shader(hooks);
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("caustics"),
            source: wgpu::ShaderSource::Wgsl(source.as_str().into()),
        });
        let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("caustics"),
            bind_group_layouts: &[Some(view_layout), Some(&layout)],
            immediate_size: 0,
        });
        // In the pass of the world: no test of the depth and no write, and the stencil of the
        // dry spaces for the cut. The blend multiplies the target ([`BLEND`]).
        let modulate = BLEND;
        let make_pipeline = |stencil: wgpu::StencilState| {
            device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("caustics"),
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
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: scene.depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil,
                    bias: Default::default(),
                }),
                multisample: scene.multisample(false),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment_entry(&source, super::core_files::STORED_FS)),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: scene.target_format,
                        blend: Some(modulate),
                        write_mask: wgpu::ColorWrites::COLOR,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline(Default::default());
        let pipeline_cut = make_pipeline(cut);
        let uniforms = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("caustics"),
            size: 64 + 6 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let wave_sampler = device.counted_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            pipeline_cut,
            layout,
            uniforms,
            wave_sampler,
            intensity,
            group: KeptGroup::default(),
        }
    }

    /// Draws the caustics on the picture. `depth` is the depth of the draws of the game,
    /// `waves` the wave texture of the water. With `cut`, only outside the dry spaces: the
    /// caller has their count in the stencil.
    pub fn draw(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        depth: &wgpu::TextureView,
        waves: &wgpu::TextureView,
        frame: &CausticsFrame,
        cut: bool,
    ) {
        let strength = super::water::caustic_strength(self.intensity, frame.sun_vis, frame.fog_color_far);
        let mut values = [0.0f32; 16 + 24];
        values[..16].copy_from_slice(&scene.view);
        let [depth_a, depth_b] = nirender_wgpu::depth::terms(&scene.projection);
        values[16..20].copy_from_slice(&[scene.projection[0], scene.projection[5], depth_a, depth_b]);
        values[20..24].copy_from_slice(&[
            scene.target_size.0 as f32,
            scene.target_size.1 as f32,
            super::blend::ZONE,
            0.0,
        ]);
        values[24..28].copy_from_slice(&[frame.water_level, frame.time, 0.0, 0.0]);
        values[28..32].copy_from_slice(&[strength, frame.near_view_range, frame.sun_vis, 0.0]);
        let [r, g, b] = frame.sun_color;
        values[32..36].copy_from_slice(&[r, g, b, 0.0]);
        values[36..40].copy_from_slice(&frame.underwater);
        scene.queue.write_buffer(&self.uniforms, 0, bytemuck::cast_slice(&values));
        let group = self.group.get(
            scene.device,
            &wgpu::BindGroupDescriptor {
                label: Some("caustics"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(waves),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.wave_sampler),
                    },
                ],
            },
        );
        pass.set_pipeline(if cut { &self.pipeline_cut } else { &self.pipeline });
        pass.set_stencil_reference(0);
        pass.set_bind_group(1, &group, &[]);
        pass.draw(0..3, 0..draws(strength));
    }
}

#[cfg(test)]
mod tests {
    use crate::renderer::core_mods;

    /// The shader compiles: the WGSL is read and checked as the device does it.
    #[test]
    fn the_shader_is_valid() {
        let hooks = core_mods::CoreMods::built_in();
        crate::renderer::shader_check::check("caustics", &super::shader(hooks.caustics_hooks())).unwrap();
        crate::renderer::shader_check::assert_entry_returns_through_the_store(
            "caustics",
            &super::shader(hooks.caustics_hooks()),
            crate::renderer::core_files::STORED_FS,
        );
    }

    /// The library of the caustics hooks in the pass has the signatures of the stub that checks a
    /// file alone, and `CausticsPixel` is the crate's (the shader takes it from there).
    #[test]
    fn the_caustics_interface_is_the_pass_s() {
        let source = super::shader(core_mods::CoreMods::built_in().caustics_hooks());
        for interface in [core_mods::CAUSTICS_LIBRARY, core_mods::CAUSTICS_INTERFACE] {
            assert_eq!(core_mods::library_differences(interface, &source), Vec::<String>::new());
        }
        assert_eq!(source.matches("struct CausticsPixel").count(), 1);
    }

    /// The built-in hooks give the caustics as before the hooks: the factor is the same in each
    /// channel, `1 + caustics`, and the pass covers what is under the level only.
    #[test]
    fn the_built_in_hooks_are_the_caustics() {
        let source = super::shader(core_mods::CoreMods::built_in().caustics_hooks());
        assert!(source.contains("return vec3f(1.0 + p.caustics);"));
        assert!(source.contains("fn caustics_reach() -> f32 {\n    return 0.0;\n}"));
        assert_eq!(source.matches("fn caustics_factor(").count(), 1);
        assert_eq!(source.matches("fn caustics_reach(").count(), 1);
    }

    /// The weight of the water in the sun is the engine's while it mixes, and 0 when it does not
    /// or when the scene has no sun (verdict 1098 C1); the colour always goes.
    #[test]
    fn the_weight_of_the_water_needs_the_mix_and_a_sun() {
        let colour = [0.047, 0.118, 0.145];
        assert_eq!(
            super::underwater_values(colour, Some(0.85), true),
            [0.047, 0.118, 0.145, 0.85]
        );
        assert_eq!(
            super::underwater_values(colour, Some(0.85), false),
            [0.047, 0.118, 0.145, 0.0]
        );
        assert_eq!(super::underwater_values(colour, None, true), [0.047, 0.118, 0.145, 0.0]);
    }

    /// The chain has a draw for each doubling of the most factor, 1 + the strength: one to a
    /// strength of 1, two to 3 (the setting 50 gives at most 2.5), three to 7 (100 gives 5).
    #[test]
    fn the_draws_cover_the_factor() {
        assert_eq!(super::draws(0.0), 1);
        assert_eq!(super::draws(1.0), 1);
        assert_eq!(super::draws(1.01), 2);
        assert_eq!(super::draws(2.5), 2);
        assert_eq!(super::draws(3.0), 2);
        assert_eq!(super::draws(5.0), 3);
        assert_eq!(super::draws(-1.0), 1);
    }
}
