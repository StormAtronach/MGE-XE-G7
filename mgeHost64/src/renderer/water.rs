//! The water of MGE XE: the plane in place of the water plane of the game, with a reflection
//! of the sky and the distant land, the refraction of the picture so far, and the depth of
//! the game for the shore. `XE Mod Water.fx`; the port specification is in
//! `moreFPS/docs/plans/mge-xe-water-port-spec.md`. With the dynamic waves
//! (`DYNAMIC_RIPPLES` of the effect file, a setting that a mod can change here while the
//! game runs): a finer plane that the waves move, and the ripples of `ripples.rs` in its
//! normal. The shading that each surface of water shares is in `water/shading.rs`; this file
//! has the frame's resources (the reflection, the waves) and the plane.

use mge_config::ReflectionResolution;
use nirender_wgpu::gpu::KeptGroup;
use nirender_wgpu::objects::{Create, CreateView};
use nirender_wgpu::{Replay, ReplayView, SceneView, wgpu};

use super::core_files::WATER;
use nirender_wgpu::matrix::multiply;

/// The size of the textures of the reflection.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ReflectionSize {
    /// The width and the height of the colour and the depth, in pixels.
    side: u32,
    /// The levels of the colour, for the blur that is sharp at the waterline.
    levels: u32,
}

impl ReflectionSize {
    /// Full is the size of the Direct3D 9 path. The last level of each size is 32 x 32.
    fn of(resolution: ReflectionResolution) -> Self {
        let (side, levels) = match resolution {
            ReflectionResolution::Full => (1024, 6),
            ReflectionResolution::Half => (512, 5),
        };
        Self { side, levels }
    }

    /// The last level, which the blur does not go past (`water.projection.w`).
    fn last_level(self) -> f32 {
        (self.levels - 1) as f32
    }
}

/// The near plane of the distant land, as the Direct3D 9 path has it.
const NEAR: f32 = 4.0;
/// How near the level of the water the eye in a dry space has the plane edge-on
/// (`kDrySpaceLevelMargin`).
const DRY_LEVEL_MARGIN: f32 = 40.0;

mod shading;
use shading::Uniforms;
mod dry;
mod volume;
pub use dry::read_masks;
pub(super) use shading::{caustic_strength, caustics, water_normal};
pub(super) use volume::pool_check;
pub use volume::{FarWater, Look, VolumeLight, VolumeLook, marked as volume_marked};

/// The shader of the draws that mark the dry spaces.
pub(super) fn dry_source() -> String {
    dry::shader()
}

/// The shader of the surfaces of the water volumes with the standard look, `draw_hooks` and the
/// hooks of sea mods in `pool`.
pub(super) fn volume_source(draw_hooks: &str, pool: &super::core_mods::PoolHooks) -> String {
    volume::standard_source(draw_hooks, pool)
}

/// The shader of the plane: the shared shading, the entry points of the plane, the struct and
/// the library of the water hooks, and `water_hooks`: the water hooks of the session
/// (`core_mods.rs`).
pub(super) fn plane_source(water_hooks: &str) -> String {
    format!(
        "{}{}{}{}{}{}{}{}",
        super::view::wgsl(),
        nirender_wgpu::depth::wgsl(),
        super::scattering_function(),
        shading::common(),
        super::core_mods::WATER_INTERFACE,
        WATER.stored(Some("plane")),
        WATER.part("library"),
        water_hooks
    )
}

/// The bindings of the plane's group 1 that the vertices have (the layout of
/// [`Water::new`]): the values of the water, the wave texture and its sampler. The
/// view group's values `u` are binding 0 of group 0.
const VERTEX_BINDINGS: [(u32, u32); 4] = [(0, 0), (1, 0), (1, 3), (1, 4)];

/// The check of the plane's shader with the water hooks `water_hooks`, as the device checks it
/// ([`shader_check::check`](super::shader_check::check)), and one more: the vertex entry reads
/// only the bindings that the layout gives the vertices ([`VERTEX_BINDINGS`]). A `water_vertex`
/// that calls a function for the pixel only fails here, and not in the build of the pipeline.
pub(super) fn plane_check(water_hooks: &str) -> Result<(), String> {
    use nirender_wgpu::wgpu::naga;
    let source = plane_source(water_hooks);
    let module = super::shader_check::check("water plane", &source)?;
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|error| format!("water plane: {}", error.emit_to_string(&source)))?;
    let Some(vertex) = module
        .entry_points
        .iter()
        .position(|entry| entry.stage == naga::ShaderStage::Vertex)
    else {
        return Err("water plane: no vertex entry".to_string());
    };
    let uses = info.get_entry_point(vertex);
    for (handle, variable) in module.global_variables.iter() {
        let Some(binding) = &variable.binding else {
            continue;
        };
        if !uses[handle].is_empty() && !VERTEX_BINDINGS.contains(&(binding.group, binding.binding)) {
            return Err(format!(
                "water plane: the vertices read `{}`, which only the pixels have: water_vertex calls a function of the library for the pixel only",
                variable.name.as_deref().unwrap_or("?")
            ));
        }
    }
    Ok(())
}

/// The built-in `water_vertex` (`WaterVS`): a hook of `XE Mod Water` (`core_mods.rs`), the
/// place of a vertex of the plane.
pub(super) fn water_vertex() -> &'static str {
    WATER.part("water_vertex")
}

/// The built-in `water_color` (`WaterPS`): a hook of `XE Mod Water` (`core_mods.rs`), the
/// colour of the plane seen from above. It shows the terms of the debug view `water`.
pub(super) fn water_color() -> &'static str {
    WATER.part("water_color")
}

/// The built-in `underwater_color` (`UnderwaterPS`): a hook of `XE Mod Water` (`core_mods.rs`),
/// the plane seen from under the water. The surfaces of the water volumes call `underwater`
/// itself.
pub(super) fn underwater_color() -> &'static str {
    WATER.part("underwater_color")
}

/// The values of the sun and of the wind for the water shader: `sun_col` of the built-in
/// shading (the sun's colour times the sunlight factor of `sunVis`, and the wind factor in w),
/// then `sunCol` and `windVec` of Direct3D 9 as they are, for the water hooks. `sun_color` is
/// the game's.
fn sun_and_wind(sun_color: [f32; 3], sun_vis: f32, wind: [f32; 2]) -> [[f32; 4]; 3] {
    let sunlight = 1.0 - (1.0 - sun_vis).powi(2);
    let wind_factor = ((wind[0] * wind[0] + wind[1] * wind[1]).sqrt() + 1.5) / 140.0;
    let [r, g, b] = sun_color;
    [
        [r * sunlight, g * sunlight, b * sunlight, wind_factor],
        [r, g, b, 0.0],
        [wind[0], wind[1], 0.0, 0.0],
    ]
}

/// The modes of the water shader: the debug term (the debug view `water`), 1 under the water,
/// and 1 in a plain interior (not an exterior, not an interior that behaves like one), for
/// `water_is_interior` of the water hooks.
fn modes(debug: f32, underwater: bool, like_exterior: bool) -> [f32; 4] {
    [
        debug,
        if underwater { 1.0 } else { 0.0 },
        if like_exterior { 0.0 } else { 1.0 },
        0.0,
    ]
}

/// What the water needs from the environment and the frame.
pub struct WaterFrame {
    /// The height of the surface (`Environment::surface_level`).
    pub water_level: f32,
    /// The height of the mirror of the reflection (`Environment::mirror_level`).
    pub mirror_level: f32,
    pub underwater: bool,
    /// The cell is an exterior or an interior that behaves like one (`IntLikeExterior`).
    /// Without distant land its reflection is then the colour of the horizon
    /// (`DistantLand::clearReflection`).
    pub like_exterior: bool,
    pub time: f32,
    /// The direction to the sun (z negated when the sun is not visible), its visibility.
    pub sun_pos: [f32; 3],
    pub sun_vis: f32,
    pub sun_color: [f32; 3],
    pub sky_color: [f32; 3],
    pub fog_color_far: [f32; 3],
    pub nice_weather: f32,
    pub wind: [f32; 2],
    /// The draw distance of the distant land, in units.
    pub draw_distance: f32,
    /// The projection of the distant land (`DistantLand::land_projection`): the water
    /// among the distant statics is drawn with it, and its depth is that of the land.
    pub land_projection: [f32; 16],
    /// The view depth where the plane ends, in an interior and under the water (the clip
    /// plane of `renderStageWater`); [`None`] for no end.
    pub view_end: Option<f32>,
    /// The camera is in a dry space (`MGE_WaterDrySet`).
    pub camera_dry: bool,
    /// The wave height of the settings (0 to 250), with the dynamic waves; [`None`] without.
    pub wave_height: Option<f32>,
    /// The blur of the reflection (`distant_land.water.blur_reflections`).
    pub blur_reflections: bool,
    /// With the blur: the one that is sharp at the waterline
    /// (`distant_land.water.blur_contact_hardening`), not the six reads of MGE XE.
    pub blur_contact: bool,
    /// The numbers of that blur (tunables.rs): the angle of the cone of the mirror without
    /// wind in radians, what the wind adds, and the most height of the blur for its width.
    pub blur_tune: [f32; 3],
}

/// A disc of triangles around the camera: a centre, then rings of `segments` vertices at
/// the radius that `radius` gives for each ring. The local z is -1 (the plane lies at the
/// water level less 1).
fn disc(segments: usize, rings: usize, radius: impl Fn(usize) -> f32) -> (Vec<[f32; 3]>, Vec<u16>) {
    let mut vertices: Vec<[f32; 3]> = vec![[0.0, 0.0, -1.0]];
    for t in 0..rings {
        let r = radius(t);
        for s in 0..segments {
            let angle = 2.0 * std::f32::consts::PI * s as f32 / segments as f32;
            vertices.push([r * angle.cos(), r * angle.sin(), -1.0]);
        }
    }
    let mut indexes: Vec<u16> = Vec::new();
    for s in 0..segments {
        indexes.extend_from_slice(&[0, (1 + s) as u16, (1 + (s + 1) % segments) as u16]);
    }
    for t in 1..rings {
        let base = 1 + segments * (t - 1);
        for s in 0..segments {
            let s2 = (s + 1) % segments;
            indexes.extend_from_slice(&[(base + s) as u16, (segments + base + s) as u16, (base + s2) as u16]);
            indexes.extend_from_slice(&[
                (segments + base + s) as u16,
                (segments + base + s2) as u16,
                (base + s2) as u16,
            ]);
        }
    }
    (vertices, indexes)
}

/// The disc without the dynamic waves: 15 rings of 16 vertices, the rings further apart.
fn coarse_disc() -> (Vec<[f32; 3]>, Vec<u16>) {
    disc(16, 15, |t| 4096.0 * (1.0 + (t * t) as f32))
}

/// The disc with the dynamic waves: 120 rings of 150 vertices, dense near the camera (the
/// waves move its vertices), and the last ring past the horizon.
fn fine_disc() -> (Vec<[f32; 3]>, Vec<u16>) {
    const RINGS: usize = 120;
    disc(150, RINGS, |t| {
        if t + 1 == RINGS {
            return 500_000.0;
        }
        let r = t as f32 / RINGS as f32;
        9600.0 * (0.9 * r.powi(3) + 0.1 * r)
    })
}

/// The callers of `Water::frame_group`, each with a kept group of its own: they bind other
/// uniforms or another picture or depth, and one slot for all would make a group at each call.
/// The volumes before the sea plane and those at the end of the world read the picture and
/// the depth at two points of the frame.
#[derive(Clone, Copy)]
enum GroupSlot {
    Plane = 0,
    VolumesBeforePlane = 1,
    VolumesAfterPlane = 2,
    DryCut = 3,
}

/// The pipelines of the plane from one shader text.
struct PlanePipelines {
    fill: wgpu::RenderPipeline,
    /// The same as lines, when the device has the line mode: for a frame in which the game
    /// draws in wireframe ([`SceneView::wireframe`]).
    lines: Option<wgpu::RenderPipeline>,
    /// The plane outside the dry spaces.
    cut: wgpu::RenderPipeline,
}

impl PlanePipelines {
    fn new(scene: &SceneView, layout: &wgpu::PipelineLayout, label: &str, source: &str) -> PlanePipelines {
        let device = scene.device;
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x3];
        let make_pipeline = |polygon_mode: wgpu::PolygonMode, stencil: wgpu::StencilState| {
            device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 12,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    polygon_mode,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: scene.depth_format,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(nirender_wgpu::depth::compare(wgpu::CompareFunction::LessEqual)),
                    stencil,
                    bias: Default::default(),
                }),
                multisample: scene.multisample(false),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(super::core_files::STORED_FS),
                    // The tone mode of the session for the store (W766 commit 6).
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[nirender_wgpu::keeps_above_1_constant(scene)],
                        ..Default::default()
                    },
                    targets: &[Some(wgpu::ColorTargetState {
                        format: scene.target_format,
                        blend: None,
                        // The alpha 1: the water covers the glow of what is under it.
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        PlanePipelines {
            fill: make_pipeline(wgpu::PolygonMode::Fill, Default::default()),
            lines: device
                .features()
                .contains(wgpu::Features::POLYGON_MODE_LINE)
                .then(|| make_pipeline(wgpu::PolygonMode::Line, Default::default())),
            // Drawn only outside the dry spaces.
            cut: make_pipeline(wgpu::PolygonMode::Fill, dry::outside()),
        }
    }
}

pub struct Water {
    plane: PlanePipelines,
    /// The plane's pipelines of the debug view `water`, while the view is on
    /// ([`Water::set_debug`]).
    debug_plane: Option<PlanePipelines>,
    /// The plane's text for the debug view: the hooks of the view (`CoreMods::water_debug_hooks`)
    /// and `WATER_DEBUG` true; None when the text has no one `WATER_DEBUG` line.
    debug_source: Option<String>,
    plane_layout: wgpu::PipelineLayout,
    /// The dry spaces, and the count of their faces.
    dry: dry::Dry,
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    /// The values of the frame for the surfaces of water volumes: they are drawn before the
    /// plane in the same frame, and a write of the buffer is done before the frame runs.
    volume_uniforms: wgpu::Buffer,
    /// The surfaces of water volumes near the camera.
    volumes: volume::Volumes,
    vertices: wgpu::Buffer,
    indexes: wgpu::Buffer,
    index_count: u32,
    /// The finer disc of the dynamic waves.
    fine_vertices: wgpu::Buffer,
    fine_indexes: wgpu::Buffer,
    fine_index_count: u32,
    /// One pixel of zeros, in the place of the ripples without the dynamic waves.
    flat: wgpu::TextureView,
    waves: wgpu::TextureView,
    clamp_sampler: wgpu::Sampler,
    wave_sampler: wgpu::Sampler,
    /// The size of the reflection textures that were made.
    reflection_size: ReflectionSize,
    /// The reflection with its levels, for the water shader.
    reflection_view: wgpu::TextureView,
    /// Each level of the reflection alone: the first is the target of the mirror pass.
    reflection_levels: Vec<wgpu::TextureView>,
    /// A level as the source of the next one.
    level_groups: Vec<wgpu::BindGroup>,
    level_pipeline: wgpu::RenderPipeline,
    /// The levels are made in this frame: the blur that is sharp at the waterline is on.
    levels_wanted: bool,
    reflection_depth: wgpu::TextureView,
    /// The depth of the mirror pass alone, for the water shader.
    reflection_depth_read: wgpu::TextureView,
    /// One pixel of depth 1, in the place of the depth of the distant land without it.
    no_land: wgpu::TextureView,
    /// True when the reflection of this frame is made.
    reflected: bool,
    /// The term of the debug view `water` (0: off), set for each frame ([`Water::set_debug`]):
    /// a look at one term of the shader.
    debug: f32,
    /// The groups of `frame_group`, one for each [`GroupSlot`], kept while what they bind stays
    /// the same. A cell: the callers hold other fields of the water while they ask.
    groups: std::cell::RefCell<[KeptGroup; 4]>,
}

impl Water {
    /// Makes the plane, the pipeline and the reflection target. `waves` is the DDS file of
    /// the wave texture, a volume of 32-bit pixels. `view_layout` is that of the view group
    /// (`view.rs`), group 0 of each pipeline of the water.
    /// `core_mods`: the core mods of the session, the water hooks for the plane and the shadow
    /// hooks for the surfaces of the water volumes, each taken at the first build of its home.
    /// `resolution`: the size of the reflection.
    pub fn new(
        scene: &SceneView,
        waves: &[u8],
        view_layout: &wgpu::BindGroupLayout,
        core_mods: &super::core_mods::Shared,
        resolution: ReflectionResolution,
    ) -> Result<Water, String> {
        let device = scene.device;
        let waves = wave_texture(scene, waves)?;
        let (vertices, indexes) = coarse_disc();
        let (fine_vertices, fine_indexes) = fine_disc();
        let vertex_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water"),
            contents: bytemuck::cast_slice(&indexes),
            usage: wgpu::BufferUsages::INDEX,
        });
        let fine_vertex_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water fine"),
            contents: bytemuck::cast_slice(&fine_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let fine_index_buffer = device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water fine"),
            contents: bytemuck::cast_slice(&fine_indexes),
            usage: wgpu::BufferUsages::INDEX,
        });
        let flat = device
            .counted_texture_with_data(
                scene.queue,
                &wgpu::TextureDescriptor {
                    label: Some("water flat ripples"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                },
                wgpu::util::TextureDataOrder::MipMajor,
                &[0u8; 8],
            )
            .counted_view(&Default::default());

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
        let sampler = |binding, kind| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(kind),
            count: None,
        };
        let mut entries = vec![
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
            texture(
                1,
                wgpu::TextureSampleType::Float { filterable: true },
                wgpu::TextureViewDimension::D2,
            ),
            sampler(2, wgpu::SamplerBindingType::Filtering),
            // The vertices read the wave texture too, with the dynamic waves.
            wgpu::BindGroupLayoutEntry {
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ..texture(
                    3,
                    wgpu::TextureSampleType::Float { filterable: true },
                    wgpu::TextureViewDimension::D3,
                )
            },
            wgpu::BindGroupLayoutEntry {
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ..sampler(4, wgpu::SamplerBindingType::Filtering)
            },
            texture(
                5,
                wgpu::TextureSampleType::Float { filterable: true },
                wgpu::TextureViewDimension::D2,
            ),
            texture(6, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2),
            texture(
                7,
                wgpu::TextureSampleType::Float { filterable: true },
                wgpu::TextureViewDimension::D2,
            ),
            texture(
                8,
                wgpu::TextureSampleType::Float { filterable: true },
                wgpu::TextureViewDimension::D2,
            ),
            texture(9, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2),
            texture(10, wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2),
        ];
        // The light of the frame, for the surfaces of water volumes.
        entries.extend(volume::Volumes::light_layout_entries());
        let layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water"),
            entries: &entries,
        });
        let pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("water"),
            bind_group_layouts: &[Some(view_layout), Some(&layout)],
            immediate_size: 0,
        });
        let plane = core_mods.first_build(
            device,
            super::core_mods::WATER_PLANE_HOME,
            super::core_mods::ModFile::Water,
            |water_hooks| PlanePipelines::new(scene, &pipeline_layout, "water", &plane_source(water_hooks)),
        );
        // After the plane: a file that failed there leaves the debug view the built-in hooks.
        let debug_source = shading::debug_source(&plane_source(&core_mods.water_debug_hooks()));
        let uniforms = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("water"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let volume_uniforms = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("water volume"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let volumes = volume::Volumes::new(scene, view_layout, &layout, core_mods);
        let dry = dry::Dry::new(scene, view_layout, &layout);
        // Between two levels too: the blur that is sharp at the waterline reads the levels
        // of the reflection. Each other read names the first level.
        let clamp_sampler = device.counted_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let wave_sampler = device.counted_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let wanted = ReflectionSize::of(resolution);
        let target = |format, levels| {
            device.counted_texture(&wgpu::TextureDescriptor {
                label: Some("water reflection"),
                size: wgpu::Extent3d {
                    width: wanted.side,
                    height: wanted.side,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let reflection = target(scene.target_format, wanted.levels);
        let reflection_size = ReflectionSize {
            side: reflection.width(),
            levels: reflection.mip_level_count(),
        };
        println!(
            "water reflection: {} x {}, {} levels",
            reflection.width(),
            reflection.height(),
            reflection.mip_level_count()
        );
        let reflection_view = reflection.counted_view(&Default::default());
        let reflection_levels: Vec<wgpu::TextureView> = (0..reflection_size.levels)
            .map(|level| {
                reflection.counted_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let depth_texture = target(scene.depth_format, 1);
        let reflection_depth = depth_texture.counted_view(&Default::default());
        let reflection_depth_read = depth_texture.counted_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        // A depth texture takes no write of the queue: a pass clears it to 1.
        let no_land = device
            .counted_texture(&wgpu::TextureDescriptor {
                label: Some("water no land"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .counted_view(&Default::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("water no land"),
        });
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("water no land"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &no_land,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(nirender_wgpu::depth::clear(1.0)),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        scene.commands.defer(encoder.finish());
        // The levels of the reflection: each from the level before.
        let level_layout = device.counted_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water reflection level"),
            entries: &[
                texture(
                    0,
                    wgpu::TextureSampleType::Float { filterable: true },
                    wgpu::TextureViewDimension::D2,
                ),
                sampler(1, wgpu::SamplerBindingType::Filtering),
            ],
        });
        let level_groups: Vec<wgpu::BindGroup> = reflection_levels[..reflection_levels.len() - 1]
            .iter()
            .map(|source| {
                device.counted_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("water reflection level"),
                    layout: &level_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(source),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&clamp_sampler),
                        },
                    ],
                })
            })
            .collect();
        let level_module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("water reflection level"),
            source: wgpu::ShaderSource::Wgsl(WATER.part("level").into()),
        });
        let level_pipeline_layout = device.counted_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("water reflection level"),
            bind_group_layouts: &[Some(&level_layout)],
            immediate_size: 0,
        });
        let level_pipeline = device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("water reflection level"),
            layout: Some(&level_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &level_module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &level_module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: scene.target_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Ok(Water {
            groups: std::cell::RefCell::new(Default::default()),
            plane,
            debug_plane: None,
            debug_source,
            plane_layout: pipeline_layout,
            dry,
            layout,
            uniforms,
            volume_uniforms,
            volumes,
            vertices: vertex_buffer,
            indexes: index_buffer,
            index_count: indexes.len() as u32,
            fine_vertices: fine_vertex_buffer,
            fine_indexes: fine_index_buffer,
            fine_index_count: fine_indexes.len() as u32,
            flat,
            waves,
            clamp_sampler,
            wave_sampler,
            reflection_size,
            reflection_view,
            reflection_levels,
            level_groups,
            level_pipeline,
            levels_wanted: false,
            reflection_depth,
            reflection_depth_read,
            no_land,
            reflected: false,
            debug: 0.0,
        })
    }

    /// True when the WGSL of a shader that joins the water's library reads the reflection
    /// ([`shading::REFLECTION_READERS`]).
    pub fn shader_reads_reflection(wgsl: &str) -> bool {
        shading::reads_reflection(wgsl)
    }

    /// True when the frame draws the reflection wherever the plane is: the frame is under water
    /// (the surfaces of water volumes read it from below), a shader of the session reads it
    /// (`readers`), or the debug view `water` is on (`water_view`: term 1 shows the reflection).
    pub fn reflection_kept_everywhere(underwater: bool, readers: bool, water_view: bool) -> bool {
        underwater || readers || water_view
    }

    /// True when a pixel of the plane can be in the view: the view's frustum, cut at `far`,
    /// reaches the heights that the plane takes. The plane is a disc around the camera at
    /// `water_level` less 1.1, and the dynamic waves move it by at most half of
    /// `wave_height`; it reaches past the far end of every view. `view` and `projection` are
    /// those of the main view, with the layout of Direct3D; the frustum is taken from the eye
    /// (no near plane), so the test only keeps more. A projection without perspective keeps
    /// the plane.
    pub fn plane_in_view(
        view: &[f32; 16],
        projection: &[f32; 16],
        eye_z: f32,
        water_level: f32,
        wave_height: f32,
        far: f32,
    ) -> bool {
        if projection[11] == 0.0 || projection[0] == 0.0 || projection[5] == 0.0 {
            return true;
        }
        // The heights of the plane, with a margin of 2 units for the rounding.
        let margin = 0.5 * wave_height.abs() + 2.0;
        let lowest = water_level - 1.1 - margin;
        let highest = water_level - 1.0 + margin;
        // The world z of the view's axes: right, up, forward.
        let (right, up, forward) = (view[8], view[9], view[10]);
        // The sides of the frustum at a view depth of 1 (the projection may be off centre).
        let xs = [(-1.0 - projection[8]) / projection[0], (1.0 - projection[8]) / projection[0]];
        let ys = [(-1.0 - projection[9]) / projection[5], (1.0 - projection[9]) / projection[5]];
        let (mut low, mut high) = (eye_z, eye_z);
        for x in xs {
            for y in ys {
                let z = eye_z + far * (forward + x * right + y * up);
                low = low.min(z);
                high = high.max(z);
            }
        }
        low <= highest && high >= lowest
    }

    /// The matrix that mirrors the world in the plane z = `mirror_level`, with the layout of
    /// Direct3D.
    pub fn mirror(mirror_level: f32) -> [f32; 16] {
        let mut m = [0.0f32; 16];
        m[0] = 1.0;
        m[5] = 1.0;
        m[10] = -1.0;
        m[14] = 2.0 * mirror_level;
        m[15] = 1.0;
        m
    }

    /// The world change of the sky's draws in the reflection (W641): the mirror in the plane
    /// z = `eye_height`, the camera's height in the game's world. The game draws its sky dome at
    /// the camera with a finite radius; a mirror in a plane through the camera keeps the dome at
    /// the camera and turns each direction from it, so the water shows a sky at infinity, as the
    /// Direct3D 9 path does (`renderReflectedSky`). The mirror in the water plane put the dome 2h
    /// below the camera, and its rim showed as a step on the water.
    pub fn sky_mirror(eye_height: f64) -> [f64; 16] {
        let mut m = [0.0f64; 16];
        m[0] = 1.0;
        m[5] = 1.0;
        m[10] = -1.0;
        m[14] = 2.0 * eye_height;
        m[15] = 1.0;
        m
    }

    /// The projection of the game with the far plane at the draw distance.
    pub fn far_projection(scene: &SceneView, draw_distance: f32) -> [f32; 16] {
        let mut projection = scene.projection;
        let far = draw_distance.max(NEAR * 2.0);
        projection[10] = far / (far - NEAR);
        projection[14] = -NEAR * far / (far - NEAR);
        projection
    }

    /// Starts the pass of the reflection: cleared to the colour of the horizon. Returns the
    /// pass and the mirrored view with the far projection. The caller calls `reflect_sky`,
    /// then draws the distant land and the statics, then ends the pass and submits the encoder.
    pub fn begin_reflection(
        &mut self,
        scene: &SceneView,
        encoder: &mut wgpu::CommandEncoder,
        frame: &WaterFrame,
    ) -> (wgpu::RenderPass<'static>, [f32; 16], [f32; 16]) {
        let clear = scene.fog_color;
        nirender_wgpu::gpu::note_other_pass(super::part::REFLECTION);
        let pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("water reflection"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.reflection_levels[0],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear[0] as f64,
                            g: clear[1] as f64,
                            b: clear[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.reflection_depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(nirender_wgpu::depth::clear(1.0)),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        let mirrored_view = multiply(&Self::mirror(frame.mirror_level), &scene.view);
        let projection = Self::far_projection(scene, frame.draw_distance);
        self.levels_wanted = frame.blur_reflections && frame.blur_contact;
        self.reflected = true;
        (pass, mirrored_view, projection)
    }

    /// Makes the levels of the reflection after the mirror pass, when the blur that is
    /// sharp at the waterline reads them. The caller ends the mirror pass first.
    pub fn finish_reflection(&self, encoder: &mut wgpu::CommandEncoder) {
        if !self.levels_wanted {
            return;
        }
        for (source, target) in self.level_groups.iter().zip(&self.reflection_levels[1..]) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("water reflection level"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.level_pipeline);
            pass.set_bind_group(0, source, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Fills the reflection with one colour (`clearReflection` of the Direct3D 9 path): a cell
    /// without the distant land, or an interior without `reflect_interiors`. Under the water,
    /// in an exterior and in an interior that behaves like an exterior, the colour is that of
    /// the horizon (the fog colour). In a plain interior above the water, it is the colour of
    /// [`fill_colour`]. With the blur that is sharp at the waterline, each level gets the
    /// colour, and the depth of the mirror says that all is far.
    pub fn fill_reflection(&mut self, scene: &SceneView, frame: &WaterFrame) {
        let color = fill_colour(
            frame.underwater || frame.like_exterior,
            scene.fog_color,
            scene.sun_color,
            scene.ambient,
        );
        let levels = if frame.blur_reflections && frame.blur_contact {
            self.reflection_levels.len()
        } else {
            1
        };
        let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("water reflection fill"),
        });
        for (index, level) in self.reflection_levels[..levels].iter().enumerate() {
            nirender_wgpu::gpu::note_other_pass(super::part::REFLECTION_FILL);
            encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("water reflection fill"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: level,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: color[0] as f64,
                            g: color[1] as f64,
                            b: color[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: (index == 0 && levels > 1).then(|| wgpu::RenderPassDepthStencilAttachment {
                    view: &self.reflection_depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(nirender_wgpu::depth::clear(1.0)),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0),
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        scene.commands.defer(encoder.finish());
        self.reflected = true;
    }

    /// The sky of the game in the reflection: its draws again, mirrored about the camera's height
    /// ([`Water::sky_mirror`]), above the water. The caller calls it first in the pass, on the
    /// cleared depth: the sky writes no depth (the game's sky root tests the depth and does not
    /// write it), so the land and the statics that follow are in front of it at any radius of
    /// the dome, as with Direct3D 9's dome at infinity.
    pub fn reflect_sky(
        &self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        replay: &mut dyn Replay,
        frame: &WaterFrame,
    ) {
        if frame.underwater {
            nirender_wgpu::pass_report::note_skipped(super::part::REFLECTED_SKY, "under water");
            return;
        }
        nirender_wgpu::pass_report::note_ran(super::part::REFLECTED_SKY);
        let projection = Self::far_projection(scene, frame.draw_distance);
        let view = Self::sky_view(
            self.reflection_size,
            scene.eye[2],
            projection,
            frame.mirror_level,
            frame.wave_height,
        );
        replay.replay(pass, &view);
    }

    /// How [`Water::reflect_sky`] draws the sky again, into a reflection of the size `size`.
    fn sky_view(
        size: ReflectionSize,
        eye_height: f64,
        projection: [f32; 16],
        mirror_level: f32,
        wave_height: Option<f32>,
    ) -> ReplayView {
        ReplayView {
            world: Some(Self::sky_mirror(eye_height)),
            view: None,
            projection: Some(projection),
            target_size: (size.side, size.side),
            // The reflection is a texture of this program, with one sample.
            samples: 1,
            flip_cull: true,
            // With the dynamic waves the plane can be lower by half of the wave height.
            clip_plane: Some([
                0.0,
                0.0,
                1.0,
                -(mirror_level as f64) + 0.5 * wave_height.unwrap_or(0.0) as f64,
            ]),
            opaque_only: false,
            translucent_only: false,
            // The sky is first on the cleared depth, so the test changes nothing here; it
            // keeps each draw's write flag (no write for the sky).
            force_depth_test: true,
            classes: ReplayView::SKY,
        }
    }

    /// The 3D wave texture, for the post-processing shaders.
    pub fn waves(&self) -> wgpu::TextureView {
        self.waves.clone()
    }

    /// The planes of the view of the reflection, for the cull of the distant land.
    pub fn reflection_planes(mirrored_view: &[f32; 16], projection: &[f32; 16]) -> [[f32; 4]; 6] {
        nirender_wgpu::view_planes(mirrored_view, projection)
    }

    /// Writes the values of the frame and makes the group of the shared shading (group 1): the
    /// values, the reflection, the waves, the picture and the depth of the scene, and the
    /// light of the frame for the surfaces of water volumes (`light`; none for the plane).
    /// `ripples` has the textures of the dynamic waves; they count when the frame has a wave
    /// height. The values go into `uniforms`. [`None`] without the depth, or without the
    /// picture unless `picture` is false (a draw that does not read it: the count of the dry
    /// spaces). `slot`: the caller's kept group.
    #[allow(clippy::too_many_arguments)]
    fn frame_group(
        &self,
        scene: &SceneView,
        frame: &WaterFrame,
        ripples: Option<&super::ripples::Ripples>,
        uniforms_buffer: &wgpu::Buffer,
        picture: bool,
        light: Option<&VolumeLight>,
        slot: GroupSlot,
    ) -> Result<wgpu::BindGroup, nirender_wgpu::pass_report::Skip> {
        let depth = scene.depth.ok_or("no copy of the depth")?;
        let picture = if picture {
            scene.picture.ok_or("no copy of the picture")?
        } else {
            &self.flat
        };
        let dynamic = frame.wave_height.zip(ripples);
        let eye = scene.eye.map(|v| v as f32);
        let [sun_col, sun_color, wind] = sun_and_wind(frame.sun_color, frame.sun_vis, frame.wind);
        let wind_factor = sun_col[3];
        let uniforms = Uniforms {
            view: scene.view,
            world: [eye[0], eye[1], frame.water_level, 0.0],
            time: [frame.time, 0.0, 0.0, 0.0],
            sun_pos: [frame.sun_pos[0], frame.sun_pos[1], frame.sun_pos[2], frame.sun_vis],
            sun_col,
            sky_col: [frame.sky_color[0], frame.sky_color[1], frame.sky_color[2], frame.nice_weather],
            modes: modes(self.debug, frame.underwater, frame.like_exterior),
            projection: {
                let [a, b] = nirender_wgpu::depth::terms(&scene.projection);
                [a, b, frame.blur_tune[2], self.reflection_size.last_level()]
            },
            size: [
                scene.target_size.0 as f32,
                scene.target_size.1 as f32,
                frame.view_end.unwrap_or(0.0),
                match (frame.blur_reflections, frame.blur_contact) {
                    (false, _) => 0.0,
                    (true, false) => 1.0,
                    (true, true) => 2.0,
                },
            ],
            wave: dynamic.map_or([0.0; 4], |(height, ripples)| {
                [ripples.origin[0], ripples.origin[1], height, 1.0]
            }),
            mirror: {
                let projection = Self::far_projection(scene, frame.draw_distance);
                // The cone of the mirror: wider with more wind, as the waves are.
                let [a, b] = nirender_wgpu::depth::terms(&projection);
                [
                    a,
                    b,
                    scene.projection[0],
                    frame.blur_tune[0] + frame.blur_tune[1] * wind_factor,
                ]
            },
            land: {
                // The depth of the distant land, and the clip depth of the plane: the near plane
                // of the game and the far plane of the distant land.
                let [land_a, land_b] = nirender_wgpu::depth::terms(&frame.land_projection);
                // The planes from the projections as the game and the land have them (the depth
                // terms are those of the GPU's convention).
                let near = -scene.projection[14] / scene.projection[10];
                let far = frame.land_projection[14] / (1.0 - frame.land_projection[10]);
                let [plane_a, plane_b] = nirender_wgpu::depth::plane_terms(far / (far - near), -near * far / (far - near));
                [land_a, land_b, plane_a, plane_b]
            },
            sun_color,
            wind,
        };
        scene.queue.write_buffer(uniforms_buffer, 0, bytemuck::bytes_of(&uniforms));
        // Taken apart by name, so that an entry more in the layout cannot be left out here.
        let [lighting, map, lights, clusters, table, indexes, compare, receiver] = self.volumes.light_entries(scene, light);
        let group = self.groups.borrow_mut()[slot as usize].get(
            scene.device,
            &wgpu::BindGroupDescriptor {
                label: Some("water"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&self.reflection_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.clamp_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&self.waves),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.wave_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(picture),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 7,
                        resource: wgpu::BindingResource::TextureView(
                            dynamic.map_or(&self.flat, |(_, ripples)| ripples.rain_view()),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 8,
                        resource: wgpu::BindingResource::TextureView(
                            dynamic.map_or(&self.flat, |(_, ripples)| ripples.player_view()),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: wgpu::BindingResource::TextureView(&self.reflection_depth_read),
                    },
                    wgpu::BindGroupEntry {
                        binding: 10,
                        resource: wgpu::BindingResource::TextureView(scene.before_depth.unwrap_or(&self.no_land)),
                    },
                    lighting,
                    map,
                    lights,
                    clusters,
                    table,
                    indexes,
                    compare,
                    receiver,
                ],
            },
        );
        Ok(group)
    }

    /// Draws the plane in place of the water plane of the game. `view` is the group of the
    /// game view. `ripples` has the textures of the dynamic waves; they count when the frame
    /// has a wave height.
    pub fn draw(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        view: &wgpu::BindGroup,
        frame: &WaterFrame,
        ripples: Option<&super::ripples::Ripples>,
    ) -> Result<(), nirender_wgpu::pass_report::Skip> {
        let group = self.frame_group(scene, frame, ripples, &self.uniforms, true, None, GroupSlot::Plane)?;
        let dynamic = frame.wave_height.zip(ripples);
        // The dry spaces cut the plane, but not from under the water (`renderStageWater`).
        let cut = self.dry.any() && !frame.underwater;
        let eye = scene.eye.map(|v| v as f32);
        if cut && frame.camera_dry && (eye[2] - frame.water_level).abs() < DRY_LEVEL_MARGIN {
            // The eye is in a dry space at the level of the water: the waves put the plane
            // now over the eye and now under it, and the side that the count is made for is
            // not sure. The plane is edge-on and is left out.
            return Err("the eye is in a dry space at the level of the water");
        }
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &group, &[]);
        let plane = self.debug_plane.as_ref().unwrap_or(&self.plane);
        if cut {
            self.dry.zero(pass);
            self.dry.count_plane(pass);
            pass.set_pipeline(&plane.cut);
            pass.set_stencil_reference(0);
        } else {
            pass.set_pipeline(if scene.wireframe {
                plane.lines.as_ref().unwrap_or(&plane.fill)
            } else {
                &plane.fill
            });
        }
        // The finer disc with the dynamic waves: the waves move its vertices.
        let (vertices, indexes, index_count) = if dynamic.is_some() {
            (&self.fine_vertices, &self.fine_indexes, self.fine_index_count)
        } else {
            (&self.vertices, &self.indexes, self.index_count)
        };
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indexes.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..index_count, 0, 0..1);
        if cut {
            self.dry.zero(pass);
        }
        self.reflected = false;
        Ok(())
    }

    /// The triangles of the dry spaces, three corners each, in the world.
    pub fn set_masks(&mut self, scene: &SceneView, corners: &[[f32; 3]]) {
        self.dry.set_masks(scene, corners);
    }
}

impl Water {
    /// Draws the surfaces of water volumes among the shapes that the renderer held for the
    /// extension, with the picture and the depth of the scene so far. `view` is the group of
    /// the game view. `before_plane`: the sea plane of the frame comes after these surfaces.
    /// Returns the number drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_volumes(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        view: &wgpu::BindGroup,
        frame: &WaterFrame,
        ripples: Option<&super::ripples::Ripples>,
        held: &[nirender_wgpu::HeldDraw],
        far: &[FarWater],
        look: &VolumeLook,
        looks: &std::collections::HashMap<u32, Look>,
        light: &VolumeLight,
        before_plane: bool,
    ) -> usize {
        if far.is_empty() && held.is_empty() {
            nirender_wgpu::pass_report::note_skipped(super::part::VOLUMES, "no surface of a water volume");
            return 0;
        }
        let slot = if before_plane {
            GroupSlot::VolumesBeforePlane
        } else {
            GroupSlot::VolumesAfterPlane
        };
        let group = match self.frame_group(scene, frame, ripples, &self.volume_uniforms, true, Some(light), slot) {
            Ok(group) => group,
            Err(reason) => {
                nirender_wgpu::pass_report::note_skipped(super::part::VOLUMES, reason);
                return 0;
            }
        };
        nirender_wgpu::pass_report::note_ran(super::part::VOLUMES);
        // The dry spaces cut the surfaces near the camera, but not from under the water.
        let dry = (self.dry.any() && !frame.underwater).then_some(&self.dry);
        self.volumes
            .draw(scene, pass, view, &group, held, far, look, looks, dry, before_plane)
    }

    /// The stencil test of a pixel outside the dry spaces, for a pass that the count cuts.
    pub fn dry_cut() -> wgpu::StencilState {
        dry::outside()
    }

    /// Draws the caustics under the sea on the picture of the game, outside the dry spaces:
    /// the faces of the dry spaces behind the depth of the game are counted first, so a point
    /// inside one (the floor of a hold under the level of the sea) has none, wherever the eye
    /// is. Reads the depth of the game only: the caustics multiply the picture by a blend.
    /// `view` is the group of the game view.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_sea_caustics(
        &mut self,
        scene: &SceneView,
        pass: &mut wgpu::RenderPass<'static>,
        view: &wgpu::BindGroup,
        frame: &WaterFrame,
        ripples: Option<&super::ripples::Ripples>,
        caustics: &mut super::caustics::Caustics,
        caustics_frame: &super::caustics::CausticsFrame,
    ) -> Result<(), nirender_wgpu::pass_report::Skip> {
        let depth = scene.depth.ok_or("no copy of the depth")?;
        // The cut is asked for only where there are dry spaces; without its group the caustics
        // are drawn without it.
        let group = if self.dry.any() {
            nirender_wgpu::pass_report::on_request(&[super::part::CAUSTICS_DRY_CUT]);
            nirender_wgpu::pass_report::note_result(
                super::part::CAUSTICS_DRY_CUT,
                self.frame_group(scene, frame, ripples, &self.volume_uniforms, false, None, GroupSlot::DryCut),
            )
        } else {
            None
        };
        pass.set_bind_group(0, view, &[]);
        if let Some(group) = group.as_ref() {
            pass.set_bind_group(1, group, &[]);
            self.dry.zero(pass);
            self.dry.count_behind(pass);
        }
        caustics.draw(scene, pass, depth, &self.waves, caustics_frame, group.is_some());
        if let Some(group) = group.as_ref() {
            pass.set_bind_group(1, group, &[]);
            self.dry.zero(pass);
        }
        Ok(())
    }

    /// The start of a frame, for the surfaces of water volumes.
    pub fn start_frame(&mut self) {
        self.volumes.start_frame();
    }

    /// The term of the debug view `water` for this frame (0: off). The first frame with the
    /// view makes the plane's pipelines of the view, and a frame without it drops them; the
    /// volumes do the same with theirs.
    pub fn set_debug(&mut self, scene: &SceneView, term: f32) {
        self.debug = term;
        let on = term != 0.0;
        if !on {
            self.debug_plane = None;
        } else if self.debug_plane.is_none()
            && let Some(source) = &self.debug_source
        {
            let _long = nirender_wgpu::LongStep::begin();
            self.debug_plane = Some(PlanePipelines::new(scene, &self.plane_layout, "water, debug view", source));
        }
        self.volumes.set_debug(on);
    }

    /// True when the water shader of a mod of this name has been asked for before.
    pub fn knows_water_shader(&self, name: &str) -> bool {
        self.volumes.knows_shader(name)
    }

    /// Adds the water shader of a mod from its file ([`None`]: there is none). A shader that
    /// fails has the standard look, and the reason is returned.
    pub fn add_water_shader(&mut self, device: &wgpu::Device, name: &str, file: Option<&str>) -> Result<(), String> {
        self.volumes.add_shader(device, name, file)
    }

    /// The water among the distant statics drawn since the start.
    pub fn far_drawn(&self) -> u64 {
        self.volumes.far_drawn
    }

    /// The surfaces of water volumes drawn since the start.
    pub fn volumes_drawn(&self) -> u64 {
        self.volumes.drawn
    }
}

/// The path of the wave texture under `Data Files`.
pub(super) const WAVE_FILE: &str = "textures/MGE/water_NRM.dds";

/// The bytes of the wave texture file, read at the start when the settings want the water or
/// the post chain, else at the first need: the first water object or the first post chain,
/// whenever in the session that comes. Its only owner; a missing file is a fact of the
/// session, not a setting, and is not read again.
#[derive(Debug, Default, PartialEq)]
pub(super) enum WaveFile {
    #[default]
    NotTried,
    Loaded(Vec<u8>),
    Missing,
}

impl WaveFile {
    /// The bytes, read with `read` at the first call; `None` when the file is missing. The
    /// call that finds it missing writes the one log line.
    pub(super) fn get(&mut self, read: impl FnOnce() -> Option<Vec<u8>>) -> Option<&[u8]> {
        if *self == Self::NotTried {
            *self = match read() {
                Some(bytes) => Self::Loaded(bytes),
                None => {
                    println!(
                        "water: the wave texture {WAVE_FILE} was not found: no water of Numidium, and the post shaders get a flat wave texture"
                    );
                    Self::Missing
                }
            };
        }
        match self {
            Self::Loaded(bytes) => Some(bytes),
            Self::NotTried | Self::Missing => None,
        }
    }
}

/// The width, the height and the depth of the wave texture: a DDS volume of 32-bit BGRA
/// pixels, its first level only, after the 128 bytes of the head.
pub(super) fn wave_size(dds: &[u8]) -> Result<(u32, u32, u32), String> {
    use ddsfile::D3DFormat;
    let header = super::dds_header("the wave texture", dds)?;
    let (height, width) = (header.height, header.width);
    let format = D3DFormat::try_from_pixel_format(&header.spf);
    let (Some(depth), Some(D3DFormat::A8R8G8B8 | D3DFormat::X8R8G8B8)) = (header.depth, format) else {
        return Err("the wave texture is not a volume of 32-bit BGRA pixels".into());
    };
    let depth = depth.max(1);
    if dds.len() < 128 + (width * height * depth * 4) as usize {
        return Err("the wave texture is too short".into());
    }
    Ok((width, height, depth))
}

/// The wave texture ([`wave_size`]).
pub(super) fn wave_texture(scene: &SceneView, dds: &[u8]) -> Result<wgpu::TextureView, String> {
    let (width, height, depth) = wave_size(dds)?;
    let bytes = (width * height * depth * 4) as usize;
    let texture = scene.device.counted_texture_with_data(
        scene.queue,
        &wgpu::TextureDescriptor {
            label: Some("water waves"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: depth,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        wgpu::util::TextureDataOrder::MipMajor,
        &dds[128..128 + bytes],
    );
    Ok(texture.counted_view(&Default::default()))
}

/// A wave texture of one flat normal (0, 0, 1), for the post shaders when water_NRM.dds is
/// missing or not readable.
pub(super) fn flat_wave_texture(scene: &SceneView) -> wgpu::TextureView {
    let texture = scene.device.counted_texture_with_data(
        scene.queue,
        &wgpu::TextureDescriptor {
            label: Some("water waves, flat"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        wgpu::util::TextureDataOrder::MipMajor,
        // B, G, R, A: the normal (0.5, 0.5, 1) of a texel.
        &[255, 128, 128, 255],
    );
    texture.counted_view(&Default::default())
}

/// The one colour of the reflection, as `clearReflection` of the Direct3D 9 path has it. With
/// `horizon` (under the water, an exterior, an interior that behaves like an exterior) it is
/// the fog colour: Direct3D 9 takes the colour of the game's clear of the frame, and
/// `water_frame_of` takes the fog colour for the horizon of an interior too. In a plain
/// interior it is the sun colour plus the ambient light of the device, clamped to 1.
/// - The sun colour of a plain interior is the cell's sun colour
///   (`DataHandler::setupInteriorLighting` 0x48A2D0, `Cell::getSunColour` 0x4E20F0).
/// - The ambient light of the device sums only the ambient lights
///   (`NiDX8LightManager::updateLights` 0x6BB6C0). The sun light's own ambient (the cell's
///   ambient colour) is not part of it, and Direct3D 9 does not add it.
pub(super) fn fill_colour(horizon: bool, fog_color: [f32; 4], sun_color: [f32; 3], ambient: [f32; 3]) -> [f32; 3] {
    if horizon {
        return [fog_color[0], fog_color[1], fog_color[2]];
    }
    core::array::from_fn(|i| (sun_color[i] + ambient[i]).min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::core_mods::ModFile;
    use crate::renderer::core_mods::{self, CoreMods};

    /// W766 commit 6 (the Architect's condition 2): each module whose store keeps its values
    /// above 1 in a global tone mode (the design's 3.2 list and item 6 of the brief: the distant
    /// land, the distant statics, the grass, the water plane, the water volume, and the distant
    /// lights' glows and smoke), and the blend, whose output is scene light (the Architect's ruling
    /// of 2026-12-14), has the keeping store once. With its constant processed for the
    /// entry of its fragment stage, false and true, the branch of the lower bound in
    /// `mge_xe_store` is off and on. nirender's GPU test gives the store's numbers.
    #[test]
    fn the_listed_modules_keep_values_above_1_only_in_a_global_mode() {
        use nirender_wgpu::wgpu::naga::{self, Expression, Literal, Statement};
        let built_in = CoreMods::built_in();
        let keeping = nirender_wgpu::store_keeping_wgsl();
        let wrapped = super::super::core_files::STORED_FS;
        for (name, source, entry) in [
            (
                "distant land",
                super::super::land_source(built_in.hooks(ModFile::Lighting)),
                wrapped,
            ),
            (
                "distant statics",
                super::super::statics::shader_source(built_in.hooks(ModFile::Lighting)),
                wrapped,
            ),
            (
                "grass",
                super::super::statics::grass_source(&built_in.draw_hooks(), built_in.hooks(ModFile::Grass)),
                wrapped,
            ),
            ("water plane", plane_source(built_in.hooks(ModFile::Water)), wrapped),
            (
                "water volume",
                volume::standard_source(&built_in.draw_hooks(), &Default::default()),
                wrapped,
            ),
            ("distant glows", super::super::distant_lights::glow_source(), "fs"),
            ("distant smoke", super::super::distant_lights::smoke_source(), "fs"),
            ("blend", super::super::blend::shader(), "fs"),
        ] {
            assert_eq!(source.matches(keeping.as_str()).count(), 1, "{name}: the keeping store once");
            let module = naga::front::wgsl::parse_str(&source)
                .unwrap_or_else(|error| panic!("{name}: {}", error.emit_to_string(&source)));
            let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|error| panic!("{name}: {error:?}"));
            for keeps in [false, true] {
                let constants: naga::back::PipelineConstants =
                    [(nirender_wgpu::KEEPS_ABOVE_1.to_string(), f64::from(u8::from(keeps)))]
                        .into_iter()
                        .collect();
                let stage_entry = Some((naga::ShaderStage::Fragment, entry));
                let (processed, _) =
                    naga::back::pipeline_constants::process_overrides(&module, &info, stage_entry, &constants)
                        .unwrap_or_else(|error| panic!("{name}, {keeps}: {error:?}"));
                let store = processed
                    .functions
                    .iter()
                    .map(|(_, function)| function)
                    .find(|function| function.name.as_deref() == Some("mge_xe_store"))
                    .unwrap_or_else(|| panic!("{name}: no mge_xe_store"));
                // The first branch of the store is the lower bound's.
                let condition = store
                    .body
                    .iter()
                    .find_map(|statement| match statement {
                        Statement::If { condition, .. } => Some(*condition),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{name}: the store has no branch"));
                let value = match &store.expressions[condition] {
                    Expression::Literal(Literal::Bool(value)) => *value,
                    Expression::Constant(constant) => {
                        match &processed.global_expressions[processed.constants[*constant].init] {
                            Expression::Literal(Literal::Bool(value)) => *value,
                            other => panic!("{name}, {keeps}: the constant is {other:?}"),
                        }
                    }
                    other => panic!("{name}, {keeps}: the branch's condition is {other:?}"),
                };
                assert_eq!(value, keeps, "{name}: the lower bound alone with the constant {keeps}");
            }
        }
    }

    /// W641: the sky's world change for a camera at height e is the mirror about z = e: a point
    /// at the camera's height stays, and a point 100 above it goes to 100 below it; x and y stay.
    /// The null: the water's mirror at another level moves the point at the camera's height.
    #[test]
    fn the_sky_mirror_is_about_the_cameras_height() {
        let e = 12_345.5f64;
        let apply = |m: &[f64; 16], p: [f64; 3]| {
            // Row vectors, as Direct3D: p' = p x m.
            [
                p[0] * m[0] + p[1] * m[4] + p[2] * m[8] + m[12],
                p[0] * m[1] + p[1] * m[5] + p[2] * m[9] + m[13],
                p[0] * m[2] + p[1] * m[6] + p[2] * m[10] + m[14],
            ]
        };
        let sky = Water::sky_mirror(e);
        assert_eq!(apply(&sky, [10.0, -20.0, e]), [10.0, -20.0, e]);
        assert_eq!(apply(&sky, [10.0, -20.0, e + 100.0]), [10.0, -20.0, e - 100.0]);
        let water = Water::mirror(0.0).map(f64::from);
        assert_ne!(apply(&water, [10.0, -20.0, e]), [10.0, -20.0, e]);
    }

    /// W299: each value of `reflection_resolution` has its size, its levels and the value of
    /// the shader, and its last level is 32 x 32. The sky goes into a target of that size.
    #[test]
    fn each_reflection_resolution_has_its_size_levels_and_sky_target() {
        for (resolution, side, levels, last_level) in [
            (ReflectionResolution::Full, 1024, 6, 5.0),
            (ReflectionResolution::Half, 512, 5, 4.0),
        ] {
            let size = ReflectionSize::of(resolution);
            assert_eq!(size, ReflectionSize { side, levels });
            assert_eq!(size.last_level(), last_level);
            assert_eq!(size.side >> (size.levels - 1), 32);
            let sky = Water::sky_view(size, 0.0, [0.0; 16], 0.0, None);
            assert_eq!(sky.target_size, (side, side));
        }
    }

    /// W299: the blur that is sharp at the waterline stops at the last level that was made
    /// (`water.projection.w`), and no more at a fixed level.
    #[test]
    fn the_blur_stops_at_the_last_level_that_was_made() {
        let level = "let level = clamp(log2(max(radius.x * f32(textureDimensions(reflection).x), 1.0)), 0.0,";
        assert!(WATER.part("common").contains(&format!("{level} water.projection.w);")));
        assert!(!WATER.part("common").contains(&format!("{level} 5.0);")));
    }

    /// A view of Direct3D (row vectors) from `eye`, turned up from the horizon by `pitch`
    /// degrees, looking north; and a projection of 75 degrees up and down, 16:9.
    fn camera(eye_z: f32, pitch: f32) -> ([f32; 16], [f32; 16]) {
        let p = pitch.to_radians();
        let forward = [0.0, p.cos(), p.sin()];
        let right = [1.0, 0.0, 0.0];
        let up = [0.0, -p.sin(), p.cos()];
        let eye = [0.0, 0.0, eye_z];
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let view = [
            right[0],
            up[0],
            forward[0],
            0.0,
            right[1],
            up[1],
            forward[1],
            0.0,
            right[2],
            up[2],
            forward[2],
            0.0,
            -dot(right, eye),
            -dot(up, eye),
            -dot(forward, eye),
            1.0,
        ];
        let y_scale = 1.0 / (37.5f32).to_radians().tan();
        let (near, far) = (1.0, 100_000.0);
        let mut projection = [0.0; 16];
        projection[0] = y_scale * 9.0 / 16.0;
        projection[5] = y_scale;
        projection[10] = far / (far - near);
        projection[11] = 1.0;
        projection[14] = -near * far / (far - near);
        (view, projection)
    }

    #[test]
    fn the_plane_is_in_view_unless_the_frustum_misses_its_heights() {
        let far = 100_000.0;
        let in_view = |eye_z: f32, pitch: f32, waves: f32| {
            let (view, projection) = camera(eye_z, pitch);
            Water::plane_in_view(&view, &projection, eye_z, 0.0, waves, far)
        };
        // Above the water: looking down, level, or a little up, the lower side of the
        // frustum reaches the plane.
        assert!(in_view(500.0, -45.0, 0.0));
        assert!(in_view(500.0, 0.0, 0.0));
        assert!(in_view(500.0, 30.0, 0.0), "the lowest ray goes 7.5 degrees down");
        // Looking up past half of the view angle: every ray climbs.
        assert!(!in_view(500.0, 40.0, 0.0));
        assert!(!in_view(500.0, 90.0, 0.0));
        // Just above the plane at a grazing angle: the dynamic waves' margin keeps it.
        assert!(!in_view(20.0, 40.0, 0.0));
        assert!(in_view(20.0, 40.0, 60.0));
        // Under the plane and looking down: out of view (a frame under water keeps the
        // reflection by its own rule).
        assert!(!in_view(-500.0, -40.0, 0.0));
        assert!(in_view(-500.0, 0.0, 0.0));
    }

    #[test]
    fn the_end_of_the_plane_and_other_projections() {
        // Looking down a little from high up, the frustum ends before it reaches the water.
        let (view, projection) = camera(20_000.0, -30.0);
        assert!(Water::plane_in_view(&view, &projection, 20_000.0, 0.0, 0.0, 100_000.0));
        assert!(!Water::plane_in_view(&view, &projection, 20_000.0, 0.0, 0.0, 1_000.0));
        // A projection without perspective keeps the plane.
        let mut orthographic = projection;
        orthographic[11] = 0.0;
        assert!(Water::plane_in_view(&view, &orthographic, 20_000.0, 0.0, 0.0, 1_000.0));
    }

    /// At night the sun's colour of the hooks is the colour of the game (`sunCol`), not 0 as
    /// the built-in's colour with the sunlight factor is: a mod tells an exterior at night from
    /// an interior by it. The wind is `windVec` as it is.
    #[test]
    fn the_hooks_read_the_sun_colour_and_the_wind_of_the_game() {
        let [sun_col, sun_color, wind] = sun_and_wind([0.1, 0.12, 0.2], 0.0, [3.0, -4.0]);
        assert_eq!(&sun_col[..3], &[0.0, 0.0, 0.0]);
        assert!(sun_color[0] > 0.003 && sun_color[..3] == [0.1, 0.12, 0.2]);
        assert_eq!(sun_col[3], (5.0 + 1.5) / 140.0);
        assert_eq!(&wind[..2], &[3.0, -4.0]);
        // By day the built-in's colour takes the sunlight factor of the visibility.
        let [sun_col, ..] = sun_and_wind([0.5, 0.5, 0.5], 0.5, [0.0, 0.0]);
        assert_eq!(sun_col[0], 0.5 * 0.75);
        let source = plane_source(CoreMods::built_in().hooks(ModFile::Water));
        assert!(
            source.contains("fn water_sun_color() -> vec3f {\n    return water.sun_color.rgb;")
                && source.contains("return water.wind.xy;")
        );
    }

    /// `water_is_interior` is true in a plain interior only: an exterior and an interior that
    /// behaves like one (`IntLikeExterior`) both have `like_exterior`.
    #[test]
    fn the_hooks_know_a_plain_interior() {
        // `like_exterior` of the water frame: false in a plain interior, true in an exterior and
        // in an interior that behaves like one.
        for (case, like_exterior, interior) in [
            ("plain interior", false, 1.0),
            ("exterior", true, 0.0),
            ("interior like an exterior", true, 0.0),
        ] {
            assert_eq!(modes(0.0, false, like_exterior)[2], interior, "{case}");
        }
        assert_eq!(modes(2.0, true, false), [2.0, 1.0, 1.0, 0.0]);
        let source = plane_source(CoreMods::built_in().hooks(ModFile::Water));
        assert!(source.contains("fn water_is_interior() -> bool {\n    return water.modes.z > 0.5;"));
    }

    /// The plane gives the library of the water hooks with the signatures of the interface.
    #[test]
    fn the_plane_gives_the_library_of_the_water_hooks() {
        let source = plane_source(CoreMods::built_in().hooks(ModFile::Water));
        assert_eq!(
            core_mods::library_differences(core_mods::WATER_LIBRARY, &source),
            Vec::<String>::new()
        );
    }

    /// The plane's entry returns its pixel with the colour of the store of "mge" (W766).
    #[test]
    fn the_plane_returns_through_the_store() {
        let source = plane_source(CoreMods::built_in().hooks(ModFile::Water));
        crate::renderer::shader_check::assert_entry_returns_through_the_store(
            "water plane",
            &source,
            crate::renderer::core_files::STORED_FS,
        );
    }

    /// The colour of a water file joins the plane only: without a `water_normal` in the file, the
    /// surfaces of the water volumes and the dry spaces are those with no mod.
    #[test]
    fn the_water_colour_of_a_mod_joins_the_plane_only() {
        let homes = [core_mods::Home {
            name: "water plane",
            check: plane_check,
        }];
        let mods = CoreMods::of_files(&[("Water.wgsl", &core_mods::marker_water_file())], &[], &homes, &[]);
        let plane = plane_source(mods.hooks(ModFile::Water));
        assert!(plane.contains("fn mod_marker("), "the mod's hook is not in the plane");
        crate::renderer::shader_check::check("water plane with the marker", &plane).unwrap();
        let built_in = CoreMods::built_in();
        let others = [
            ("volume", volume::standard_source(&mods.draw_hooks(), mods.pool_hooks())),
            ("dry", dry::shader()),
        ];
        for (name, source) in others {
            assert!(
                !source.contains("mod_marker") && !source.contains("fn water_color("),
                "{name}"
            );
            assert_eq!(source.matches("fn water_normal(").count(), 1, "{name}");
            assert!(source.contains(water_normal()), "{name}: not the built-in normal");
        }
        assert_eq!(
            volume::standard_source(&mods.draw_hooks(), mods.pool_hooks()),
            volume::standard_source(&built_in.draw_hooks(), &Default::default())
        );

        // The debug view of the plane: the built-in colour on the mod's text, and it compiles.
        let debug = shading::debug_source(&plane_source(mods.water_debug_hooks())).expect("the WATER_DEBUG line");
        assert!(debug.contains(water_color()) && debug.contains("fn mod_replaced_water_color("));
        crate::renderer::shader_check::check("water plane with the marker, debug view", &debug).unwrap();
    }

    /// The texts of the debug view `water` compile: the plane and the standard surface of a
    /// volume, with true on the one `WATER_DEBUG` line; the texts of normal play have false.
    #[test]
    fn the_debug_texts_of_the_water_are_valid() {
        let hooks = CoreMods::built_in();
        for (name, source) in [
            ("water plane", plane_source(hooks.water_debug_hooks())),
            (
                "water volume",
                volume::standard_source(&hooks.draw_hooks(), &Default::default()),
            ),
        ] {
            assert_eq!(source.matches("const WATER_DEBUG: bool = false;").count(), 1, "{name}");
            let debug = shading::debug_source(&source).expect("the WATER_DEBUG line");
            crate::renderer::shader_check::check(&format!("{name}, debug view"), &debug).unwrap();
        }
    }

    /// The debug view `water` keeps the reflection wherever the plane is: term 1 shows it.
    #[test]
    fn the_water_view_keeps_the_reflection() {
        assert!(Water::reflection_kept_everywhere(false, false, true));
        assert!(Water::reflection_kept_everywhere(true, false, false));
        assert!(Water::reflection_kept_everywhere(false, true, false));
        assert!(!Water::reflection_kept_everywhere(false, false, false));
    }

    #[test]
    fn a_plain_interior_fills_with_the_sun_and_the_ambient_of_the_device() {
        let fog = [0.1, 0.2, 0.3, 1.0];
        let sun = [30.0 / 255.0, 26.0 / 255.0, 19.0 / 255.0];
        // The Foreign Quarter Underworks: one sun light and no ambient light.
        assert_eq!(fill_colour(false, fog, sun, [0.0; 3]), sun);
        assert_eq!(fill_colour(false, fog, [0.75; 3], [0.5, 0.25, 0.0]), [1.0, 1.0, 0.75]);
        assert_eq!(fill_colour(true, fog, sun, [0.5; 3]), [0.1, 0.2, 0.3]);
    }

    /// The shaders of the water compile as the device checks them: the plane of the sea,
    /// and the level of the reflection.
    #[test]
    fn the_shaders_of_the_water_are_valid() {
        let check = crate::renderer::shader_check::check;
        let module = check(
            "water",
            &plane_source(super::super::core_mods::CoreMods::built_in().hooks(ModFile::Water)),
        )
        .unwrap();
        for entry in ["vs", super::super::core_files::STORED_FS] {
            assert!(module.entry_points.iter().any(|e| e.name == *entry), "no entry {entry}");
        }
        check("water reflection level", WATER.part("level")).unwrap();
    }

    #[test]
    fn the_discs_have_the_sizes_of_the_direct3d_9_path() {
        // numWaterVerts = resS * resT + 1; numWaterTris = 2 * resS * resT - resS.
        let (vertices, indexes) = coarse_disc();
        assert_eq!((vertices.len(), indexes.len()), (16 * 15 + 1, 3 * (2 * 16 * 15 - 16)));
        assert_eq!(vertices[1], [4096.0, 0.0, -1.0]);
        let (vertices, indexes) = fine_disc();
        assert_eq!((vertices.len(), indexes.len()), (150 * 120 + 1, 3 * (2 * 150 * 120 - 150)));
        // The first ring is at the centre, the last one past the horizon; each index is
        // one of the vertices.
        assert_eq!(vertices[1], [0.0, 0.0, -1.0]);
        assert_eq!(vertices[vertices.len() - 150][0], 500_000.0);
        assert!(indexes.iter().all(|i| (*i as usize) < vertices.len()));
        // The ring before the last is within the view range of the game times 1.2.
        let before = vertices[vertices.len() - 300][0];
        assert!(before > 8192.0 && before < 9600.0, "{before}");
    }

    /// W424: the wave file is read once, at the first need; a missing file stays missing.
    #[test]
    fn the_wave_file_is_read_once() {
        let mut found = WaveFile::default();
        assert_eq!(found.get(|| Some(vec![1, 2])), Some(&[1u8, 2][..]));
        assert_eq!(found.get(|| panic!("read again")), Some(&[1u8, 2][..]));

        let mut missing = WaveFile::default();
        assert_eq!(missing.get(|| None), None);
        assert_eq!(missing.get(|| panic!("read again")), None);
        assert_eq!(missing, WaveFile::Missing);
    }
}
