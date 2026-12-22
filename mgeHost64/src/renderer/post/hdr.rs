//! The eye adaptation: the brightness of the picture, measured over some frames, and the point that
//! follows it.

use super::*;

/// The HDR measure of MGE XE (`PostShaders::evalAdaptHDR`): the picture before the chain
/// goes into 512 x 512 pixels and then by halves to 1 pixel, which is read back some frames
/// later; its luminance moves the adaptation point of each frame, the `HDR` of a shader.
pub(super) struct Hdr {
    pub(super) texture: wgpu::Texture,
    /// The levels of the texture, 512 x 512 to 1 x 1.
    pub(super) levels: Vec<wgpu::TextureView>,
    pub(super) pipeline: wgpu::RenderPipeline,
    pub(super) buffer: wgpu::Buffer,
    /// The last luminance read, 0.5 before the first one.
    pub(super) luminance: f32,
    pub(super) point: [f32; 4],
    /// The step of the point from the clock of the game.
    pub(super) clock: HdrClock,
    /// The call of the cycle that comes next.
    pub(super) cycle: HdrCycle,
    /// Set by the callback of the map, from the call that asks for the map to the call that reads.
    pub(super) mapped: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The newest submit at the call that asks for the map: it holds the commands of the copy,
    /// and the read waits for it, not for the submits of the frames after it.
    pub(super) copy_submission: Option<wgpu::SubmissionIndex>,
    /// `render.hdr_reaction_time`, seconds.
    pub(super) reaction: f32,
}

/// What a call of [`Hdr::frame`] does in the cycle of the measure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum HdrAction {
    /// Downsample the picture and copy the pixel into the buffer, in the commands of the frame.
    Copy,
    /// Ask for the map of the buffer, when the commands of the copy are with the GPU.
    Map,
    /// Nothing: the GPU works.
    Wait,
    /// Read the pixel that the copy made.
    Read,
}

/// The calls of the cycle, in the order of `PostShaders::evalAdaptHDR` of MGE XE (HDR_IDLE,
/// HDR_DOWNSAMPLING, HDR_WAITING, HDR_READY_TO_READ): the pixel is read at the third call after
/// its copy, whatever the progress of the GPU.
pub(super) const HDR_CYCLE: [HdrAction; 4] = [HdrAction::Copy, HdrAction::Map, HdrAction::Wait, HdrAction::Read];

#[derive(Default)]
pub(super) struct HdrCycle {
    pub(super) next: usize,
}

impl HdrCycle {
    pub(super) fn step(&mut self) -> HdrAction {
        let action = HDR_CYCLE[self.next];
        self.next = (self.next + 1) % HDR_CYCLE.len();
        action
    }

    /// The call that was just stepped comes again at the next call.
    pub(super) fn repeat(&mut self) {
        self.next = (self.next + HDR_CYCLE.len() - 1) % HDR_CYCLE.len();
    }
}

/// The longest wait of the read for the GPU. A GPU that is slower than this (a hang) does not
/// hold the helper: the read comes again at the next call.
pub(super) const HDR_MOST_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

/// The wait of the read: until the submit `copy` has run, for at most [`HDR_MOST_WAIT`].
pub(super) fn hdr_wait(copy: Option<wgpu::SubmissionIndex>) -> wgpu::PollType {
    wgpu::PollType::Wait {
        submission_index: copy,
        timeout: Some(HDR_MOST_WAIT),
    }
}

/// The longest step of the point, in seconds. A step above it is a load or a jump of the clock,
/// not a frame: the clamp is that of the ripples (`MOST_FRAME_TIME`).
pub(super) const HDR_MOST_STEP: f32 = 0.5;

/// The step of the point: the time that the clock of the game (`Environment::time`) advanced
/// since the call before, as MGE XE takes the frame time of the game.
#[derive(Default)]
pub(super) struct HdrClock {
    pub(super) last: Option<f32>,
}

impl HdrClock {
    /// The step to the time `time`: 0 for the first call, for a clock that stands (a menu) and for a
    /// clock that goes back (a load); at most [`HDR_MOST_STEP`].
    pub(super) fn step(&mut self, time: f32) -> f32 {
        let step = self.last.map_or(0.0, |last| time - last);
        self.last = Some(time);
        if step > 0.0 { step.min(HDR_MOST_STEP) } else { 0.0 }
    }
}

impl Hdr {
    pub(super) fn new(device: &wgpu::Device, blit_layout: &wgpu::BindGroupLayout) -> Hdr {
        let texture = device.counted_texture(&wgpu::TextureDescriptor {
            label: Some("post hdr"),
            size: wgpu::Extent3d {
                width: 512,
                height: 512,
                depth_or_array_layers: 1,
            },
            mip_level_count: 10,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let levels = (0..10)
            .map(|level| {
                texture.counted_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let pipeline = full_screen_pipeline(device, "post hdr", BLIT_SHADER, blit_layout, wgpu::TextureFormat::Rgba8Unorm);
        let buffer = device.counted_buffer(&wgpu::BufferDescriptor {
            label: Some("post hdr"),
            size: 4,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Hdr {
            texture,
            levels,
            pipeline,
            buffer,
            luminance: 0.5,
            point: [1.0; 4],
            clock: HdrClock::default(),
            cycle: HdrCycle::default(),
            mapped: None,
            copy_submission: None,
            // Post::run sets the value of the settings before each frame.
            reaction: 1.0,
        }
    }

    /// One frame of the measure, at the time `time` of the clock of the game. Returns the
    /// adaptation point.
    pub(super) fn frame(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        picture: &wgpu::TextureView,
        blit_layout: &wgpu::BindGroupLayout,
        linear: &wgpu::Sampler,
        environment_flags: u32,
        time: f32,
    ) -> [f32; 4] {
        use std::sync::atomic::{AtomicBool, Ordering};
        match self.cycle.step() {
            HdrAction::Copy => {
                // A linear copy into each level is the linear `StretchRect` of Direct3D 9:
                // the mean of 2 x 2 pixels from the second level on.
                let mut source = picture;
                for level in &self.levels {
                    let group = nirender_wgpu::gpu::frame_group(
                        device,
                        &wgpu::BindGroupDescriptor {
                            label: Some("post hdr"),
                            layout: blit_layout,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::TextureView(source),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::Sampler(linear),
                                },
                            ],
                        },
                    );
                    let mut pass = full_screen_pass(encoder, level, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
                    pass.set_pipeline(&self.pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.draw(0..3, 0..1);
                    drop(pass);
                    source = level;
                }
                encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.texture,
                        mip_level: 9,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &self.buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: None,
                            rows_per_image: None,
                        },
                    },
                    wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                );
            }
            HdrAction::Map => {
                let ready = std::sync::Arc::new(AtomicBool::new(false));
                let flag = ready.clone();
                self.buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
                    if result.is_ok() {
                        flag.store(true, Ordering::Relaxed);
                    }
                });
                self.mapped = Some(ready);
                self.copy_submission = nirender_wgpu::gpu::last_submission();
            }
            HdrAction::Wait => {}
            HdrAction::Read => {
                // The read is at this call. When the GPU has not finished the copy, the call waits
                // for the submit that holds it, as `LockRect` of Direct3D 9 does, so the value does
                // not depend on the progress of the GPU. The wait has a limit: when it ends before
                // the copy, the map stays and the read comes again at the next call (the buffer
                // is not copied into while the map is open).
                if let Some(ready) = self.mapped.take() {
                    if !ready.load(Ordering::Relaxed) {
                        nirender_wgpu::gpu::poll(device, hdr_wait(self.copy_submission.clone()));
                    }
                    if ready.load(Ordering::Relaxed) {
                        if let Ok(pixel) = self.buffer.slice(..).get_mapped_range() {
                            let (r, g, b) = (pixel[0] as f32 / 255.0, pixel[1] as f32 / 255.0, pixel[2] as f32 / 255.0);
                            self.luminance = 0.27 * r + 0.67 * g + 0.06 * b;
                        }
                        self.buffer.unmap();
                        self.copy_submission = None;
                    } else {
                        self.mapped = Some(ready);
                        self.cycle.repeat();
                    }
                }
            }
        }
        // Each frame: the point follows the luminance with the reaction time. The scale is
        // for an exterior and an interior that behaves as one (the flags 2 and 4).
        let dt = self.clock.step(time);
        let scale = if environment_flags & 6 != 0 { 2.5 } else { 1.0 };
        let lambda = (-dt / self.reaction).exp();
        let p = &mut self.point;
        p[3] = self.luminance;
        p[2] = p[3] * scale + (p[2] - p[3] * scale) * lambda;
        p[1] = p[3] + (p[1] - p[3]) * lambda;
        p[0] = p[2] / scale;
        *p
    }
}
