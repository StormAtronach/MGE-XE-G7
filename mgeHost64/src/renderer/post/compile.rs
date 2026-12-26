//! The compile of a post shader, on the frame thread or on a thread of its own.
//!
//! The chain of the settings compiles on the frame thread, when the chain is made. A shader that
//! a mod loads or reloads in a live session compiles on the thread of [`Background`], so that no
//! frame waits for it; the thread also reads its files. The frame thread takes the result
//! ([`super::Post::take_made`]) and makes the textures and the group. A replay has no such
//! thread: each of its pictures needs all of its shaders.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Instant;

use nirender_wgpu::objects::Create;
use nirender_wgpu::wgpu;

use super::definition::*;
use super::status::{compiler_part, own_lines};
use super::{COMMON, CompiledPass, LastForm};

/// Gives the bytes of a file under `Data Files`, on the thread of [`Background`].
pub type Reader = Box<dyn Fn(&str) -> Option<Vec<u8>> + Send>;

/// A shader that compiled: its pipelines, and the bytes of its textures ([`None`]: no file).
pub(super) struct Made {
    pub(super) shader: Definition,
    pub(super) passes: Vec<CompiledPass>,
    pub(super) textures: Vec<(String, Option<Vec<u8>>)>,
}

/// What a compile needs of the chain.
#[derive(Clone)]
pub(super) struct Compiler {
    pub(super) device: wgpu::Device,
    pub(super) layout: wgpu::PipelineLayout,
}

impl Compiler {
    /// Compiles the shader `name` from its WGSL file. The error, for a name with no file, for a
    /// file whose first lines are not right and for a shader that does not compile, is the note of
    /// the status file; the log has it too.
    pub(super) fn compile(&self, name: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Made, String> {
        let started = Instant::now();
        let shader = Definition::of_chain_name(name, read).map_err(|skip| {
            println!("{}", skip.line);
            skip.note
        })?;
        let functions = variables_wgsl(&shader.variables);
        let (text, entries, form) = shader.compiled_text();
        if form == LastForm::Other {
            println!(
                "post: the last pass of the shader {} is not `@fragment fn <name>(in: Quad) -> @location(0) vec4f {{` of its own; its picture stays in 8 bits",
                shader.name
            );
        }
        let half_floats = shader.half_floats(form);
        let source = format!("{COMMON}\n{functions}\n{text}");
        // An error of the WGSL of a file, or a pass that is not a function of it, comes back
        // here and does not stop the program.
        let (passes, error) = nirender_wgpu::gpu::guarded(&self.device, || {
            let module = self.device.counted_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(&shader.name),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
            shader
                .passes
                .iter()
                .zip(&entries)
                .zip(&half_floats)
                .map(|(((_, scale, _), entry), half_float)| CompiledPass {
                    pipeline: self.pipeline(&shader.name, &module, entry, *half_float),
                    scale: *scale,
                    half_float: *half_float,
                })
                .collect()
        });
        if let Some(error) = error {
            // The lines of the message count the common part and the functions of the
            // variables first.
            let before = COMMON.lines().count() + functions.lines().count() + 2;
            println!(
                "post: the shader {} does not compile; skipped (its first line is the line {before} of the message):\n{error}",
                shader.name
            );
            // For the author: the line numbers of the file.
            return Err(own_lines(compiler_part(&error), before - 1));
        }
        let textures = shader
            .textures
            .iter()
            .map(|name| (name.clone(), read(&format!("textures/{name}"))))
            .collect();
        println!(
            "post: {}: compiled in {:.1} ms on the {}",
            shader.name,
            started.elapsed().as_secs_f64() * 1000.0,
            std::thread::current().name().unwrap_or("frame thread")
        );
        Ok(Made {
            shader,
            passes,
            textures,
        })
    }

    fn pipeline(&self, label: &str, module: &wgpu::ShaderModule, entry: &str, half_float: bool) -> wgpu::RenderPipeline {
        self.device.counted_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module,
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
                module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: if half_float {
                        wgpu::TextureFormat::Rgba16Float
                    } else {
                        wgpu::TextureFormat::Rgba8Unorm
                    },
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// A shader for the thread to make: its name, and the number of its reloads that asked for it.
struct Job {
    name: String,
    reloads: u32,
}

/// The answer to a [`Job`].
pub(super) struct Done {
    pub(super) name: String,
    pub(super) reloads: u32,
    pub(super) made: Result<Made, String>,
}

/// The thread that compiles the shaders of the mods, one after the other. It ends when this is
/// dropped.
pub(super) struct Background {
    jobs: Sender<Job>,
    done: Receiver<Done>,
    /// The names that the thread has and that did not come back, with their number of reloads.
    pending: Vec<(String, u32)>,
}

impl Background {
    /// Starts the thread; [`None`] when the system gives none.
    pub(super) fn start(compiler: Compiler, read: Reader) -> Option<Background> {
        let (jobs, job_receiver) = channel::<Job>();
        let (done_sender, done) = channel();
        let thread = std::thread::Builder::new().name("post shader thread".into());
        let started = thread.spawn(move || {
            for Job { name, reloads } in job_receiver {
                let made = compiler.compile(&name, &*read);
                if done_sender.send(Done { name, reloads, made }).is_err() {
                    break;
                }
            }
        });
        if let Err(problem) = started {
            println!("post: no thread for the shaders of the mods ({problem}); they compile in the frame");
            return None;
        }
        Some(Background {
            jobs,
            done,
            pending: Vec::new(),
        })
    }

    /// Asks for a shader. One that the thread has already is not asked again: when it comes back,
    /// the chain compares its number of reloads with the newest, and asks once more if a reload
    /// came in between. So a mod that reloads in each frame still gets its shader.
    pub(super) fn ask(&mut self, name: &str, reloads: u32) {
        if self.pending.iter().any(|(pending, _)| pending == name) {
            return;
        }
        // A thread that is gone takes nothing: `next` answers for it.
        let _ = self.jobs.send(Job {
            name: name.to_string(),
            reloads,
        });
        self.pending.push((name.to_string(), reloads));
    }

    /// The next shader that came back. A thread that ended (a panic) gives each shader that it
    /// still had as one that failed.
    pub(super) fn next(&mut self) -> Option<Done> {
        match self.done.try_recv() {
            Ok(done) => {
                self.pending.retain(|(pending, _)| *pending != done.name);
                Some(done)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => self.pending.pop().map(|(name, reloads)| {
                println!("post: {name}: the thread of the shaders ended; the shader does not run");
                Done {
                    name,
                    reloads,
                    made: Err("The compile of the shader stopped the thread of the shaders.".to_string()),
                }
            }),
        }
    }
}
