//! The distant lamps for the light of each pixel of the distant land and statics: the lamps of
//! the lights file in a list, each with the three terms that the engine gives a near lamp of
//! its radius ([`LightSettings::terms`]) and the distance where its light ends, and a grid
//! across the ground where each small cell names the lamps that can reach it.
//!
//! The grid has two levels, because most of a large world has no lamp: one entry for each
//! exterior cell of the game (8192 units) between the first and the last lit cell, and a
//! second level of small cells only for a cell that a lamp reaches. A small cell has the list
//! of all its lamps up to the bound (the light limit of record 12, the most lights of a near
//! node). The size of a small cell is the largest of 1024, 512 and 256 units at which no list
//! is over the bound. At 256 units a list over the bound keeps its strongest lamps, and the
//! report counts the cells and the lamps that were left out.
//!
//! The list and the grid are made on the CPU one time for each lights file, record 12 and
//! setting of the light fade or of the original lights, and go to the GPU as two storage buffers
//! of the view group ([`LampBinding`]).
//!
//! The pixel shaders of the land and the statics add the light of the lamps of their small cell
//! (`lamp_light` of [`LAMP_LIGHT_WGSL`]) with the light functions of the near lights of the game
//! ([`super::LIGHT_FUNCTIONS`]): one light near and far. The lamps light when the frame is dark
//! enough ([`darkness_gate`]), and only in an exterior. The light of a lamp whose record
//! flickers or pulses moves with the game's time ([`LAMP_MOTION_WGSL`]). The design: the
//! Architect's page `distant-lights-from-fork-2026-11-12.md`, sections 2.1, 2.2, 2.4 and 2.8.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use std::time::Instant;

use nirender_wgpu::objects::Create;
use nirender_wgpu::wgpu;

use super::lamp_values::{LightRecord, LightRecords, LightSettings};
use super::{ORIGINAL_SHARED_CONSTANT, original_light};
use distantland::mge_xe::lights::{EXTERIOR_KEY, Key, key};

/// The side of an exterior cell of the game.
const CELL: f32 = 8192.0;
/// The sizes of a small cell that the grid tries, the largest first. Each divides [`CELL`].
const SIZES: [f32; 3] = [1024.0, 512.0, 256.0];
/// An exterior cell without lamps in the first level.
const NO_CELL: u32 = u32::MAX;
/// Without the light fade, a lamp ends where its falloff is this part of its light, at most
/// [`MOST_RADII`] times its radius: the end of the Worldspaces fork.
const LEAST_FALLOFF: f32 = 0.04;
const MOST_RADII: f32 = 4.0;
/// The end of a light, at most: as the near lights of `PerPixel::shade_lights`.
const MOST_END: f32 = 8192.0;
/// The radius of a light that the end takes at least: as `PerPixel::shade_lights`.
const LEAST_RADIUS: f32 = 16.0;
/// The brightness of the sun and the ambient light of a frame at which the lamps no longer
/// light, and the band below it where their light comes in: the darkness rule of the
/// Worldspaces fork (`dlNight`, 0.75), as a gate (the page, section 2.8).
const GATE_END: f32 = 0.75;
const GATE_BAND: f32 = 0.05;
/// The band of the points' darkness below [`GATE_END`]: the fork's (0.75 - 0.30).
const POINT_BAND: f32 = 0.45;

/// A lamp of the lights file, with the values that its light takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceLamp {
    pub position: [f32; 3],
    pub radius: f32,
    pub color: [u8; 3],
    /// The flags of the light record.
    pub flags: u32,
    /// The index of its light record in [`FileLamps::record_ids`].
    pub record: u32,
}

/// The lamps of the lights file's exterior block, and the ids of their light records.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileLamps {
    pub lamps: Vec<SourceLamp>,
    /// The ids of the light records, as the generator writes them
    /// (`distantland::mge_xe::lights::key`).
    pub record_ids: Vec<Key>,
}

/// The counts of the rebuilds of the lamps' list and grid in a session, for the line of the log
/// at its end: how long the frame thread and the worker worked in them, and how long a change of
/// their inputs (a new record 13, a new lights file) waited for its grid.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RebuildCounts {
    pub rebuilds: u32,
    frame_ms: f64,
    frame_ms_longest: f64,
    worker_ms: f64,
    worker_ms_longest: f64,
    /// The rebuilds that a change of the inputs waited for.
    changes: u32,
    delay_ms: f64,
    delay_ms_longest: f64,
    delay_frames: u64,
    delay_frames_longest: u64,
    /// The changes of the inputs that a newer change followed before their grid was in use.
    pub taken_over: u32,
    /// The rebuilds of another block than the cell's, dropped.
    pub other_block: u32,
}

impl RebuildCounts {
    /// One rebuild: the frame thread's time in it, the worker's, and the time and the frames
    /// since the change of the inputs that it was made for (none for a rebuild without such a
    /// change: a new block, a new setting, or a grid that a newer change waits after).
    pub fn note(&mut self, frame_ms: f64, worker_ms: f64, delay: Option<(f64, u64)>) {
        self.rebuilds += 1;
        self.frame_ms += frame_ms;
        self.frame_ms_longest = self.frame_ms_longest.max(frame_ms);
        self.worker_ms += worker_ms;
        self.worker_ms_longest = self.worker_ms_longest.max(worker_ms);
        if let Some((delay_ms, delay_frames)) = delay {
            self.changes += 1;
            self.delay_ms += delay_ms;
            self.delay_ms_longest = self.delay_ms_longest.max(delay_ms);
            self.delay_frames += delay_frames;
            self.delay_frames_longest = self.delay_frames_longest.max(delay_frames);
        }
    }

    /// The line of the log.
    pub fn line(&self) -> String {
        let mean = |sum: f64, count: u32| if count == 0 { 0.0 } else { sum / f64::from(count) };
        format!(
            "distant lamps: {} rebuilds of the list and the grid; the frame thread's time in them: mean {:.3} ms, longest {:.3} ms; \
             the worker's: mean {:.3} ms, longest {:.3} ms; from a change of their inputs to the grid in use ({} changes; \
             at the start with the wait for the light settings and a cell with lamps): \
             mean {:.3} ms and {:.1} frames, longest {:.3} ms and {} frames; {} changes followed by a newer one before their grid; \
             {} rebuilds of another block dropped",
            self.rebuilds,
            mean(self.frame_ms, self.rebuilds),
            self.frame_ms_longest,
            mean(self.worker_ms, self.rebuilds),
            self.worker_ms_longest,
            self.changes,
            mean(self.delay_ms, self.changes),
            mean(self.delay_frames as f64, self.changes),
            self.delay_ms_longest,
            self.delay_frames_longest,
            self.taken_over,
            self.other_block
        )
    }
}

/// What a list and a grid of lamps are made for: the light settings, the near lights of the
/// cell, the block of the lights file, and the number of the change of their inputs (a new
/// record 13, a new lights file).
#[derive(Clone, Debug, PartialEq)]
pub struct LampKey {
    pub settings: LightSettings,
    pub near: NearLights,
    pub block: Key,
    pub inputs: u64,
}

/// A list and a grid of lamps, with the game's values that they took and the time of each part
/// on the worker.
pub struct MadeLamps {
    pub grid: LampGrid,
    pub values: GameValues,
    pub values_ms: f64,
    pub lamps_ms: f64,
    pub grid_ms: f64,
}

impl MadeLamps {
    /// The list and the grid of the file's lamps `lamps` of a block, with the game's values of
    /// `records`, as the near lights `near` of the cell and the settings of record 12.
    pub fn make(lamps: &FileLamps, records: Option<&LightRecords>, settings: &LightSettings, near: NearLights) -> MadeLamps {
        let mut clock = Instant::now();
        let mut lap = || {
            let now = Instant::now();
            let ms = (now - clock).as_secs_f64() * 1000.0;
            clock = now;
            ms
        };
        let (lamps, values) = lamps.with_game_values(records);
        let values_ms = lap();
        let gpu = gpu_lamps(&lamps, settings, near);
        let lamps_ms = lap();
        let grid = build_original(gpu, settings.light_limit as usize, near.original);
        let grid_ms = lap();
        MadeLamps {
            grid,
            values,
            values_ms,
            lamps_ms,
            grid_ms,
        }
    }

    /// The time of the worker.
    pub fn worker_ms(&self) -> f64 {
        self.values_ms + self.lamps_ms + self.grid_ms
    }
}

/// What a rebuild on the worker gives: the list and the grid of its key, or the key alone when
/// the worker ended without them (a panic).
pub type Rebuild = Result<(LampKey, MadeLamps), LampKey>;

/// The worker that makes the lamps' lists and grids, one at a time, as the lights file is read
/// (`distant_lights.rs`): the frame thread only takes the buffers of a finished one in. A change
/// that comes while one is made does not wait in a queue: when it is done, the caller starts
/// the newest.
#[derive(Default)]
pub struct LampBuilder {
    running: Option<(LampKey, Receiver<MadeLamps>)>,
}

impl LampBuilder {
    /// The key of the rebuild that runs.
    pub fn running(&self) -> Option<&LampKey> {
        self.running.as_ref().map(|(key, _)| key)
    }

    /// Starts the rebuild of `key` on a worker thread. The inputs are shared, not copied.
    pub fn start(&mut self, key: LampKey, lamps: Arc<FileLamps>, records: Option<Arc<LightRecords>>) {
        let (sender, receiver) = channel();
        let (settings, near) = (key.settings, key.near);
        thread::spawn(move || {
            let made = MadeLamps::make(&lamps, records.as_deref(), &settings, near);
            // The receiver is gone only when the helper ends.
            let _ = sender.send(made);
        });
        self.running = Some((key, receiver));
    }

    /// The rebuild that the worker finished; with `wait` (a replay, whose loads are
    /// synchronous), it waits for the one that runs.
    pub fn finished(&mut self, wait: bool) -> Option<Rebuild> {
        let (_, receiver) = self.running.as_ref()?;
        let answer = if wait {
            receiver.recv().map_err(|_| TryRecvError::Disconnected)
        } else {
            receiver.try_recv()
        };
        match answer {
            Err(TryRecvError::Empty) => None,
            Ok(made) => self.running.take().map(|(key, _)| Ok((key, made))),
            Err(TryRecvError::Disconnected) => self.running.take().map(|(key, _)| Err(key)),
        }
    }
}

/// A finished rebuild for the frame thread to hand over: the list and the grid, and the time and
/// the frames since the change of the inputs that it was made for. None for a grid of older
/// inputs, and for a rebuild without such a change (a new block, a new setting).
pub struct HandOver {
    pub made: MadeLamps,
    pub delay: Option<(f64, u64)>,
}

/// What a finished rebuild gives the frame thread.
pub enum Finished {
    /// The list and the grid to put into the buffers.
    HandOver(HandOver),
    /// A list and a grid of another block than the cell's: the lamps of another world space,
    /// which must not light this one. Dropped.
    OtherBlock(LampKey),
    /// The worker ended without the list and the grid (a panic).
    Failed(LampKey),
}

/// The rebuilds of the lamps' list and grid: the worker, what the grid in use was made for, the
/// changes of the inputs, and the counts. One rebuild runs at a time. A change that comes while
/// one runs waits for it, then the newest inputs start: none waits in a queue. The rebuild of
/// older inputs is handed over all the same, so that a stream of changes faster than the worker
/// still gives a grid at each rebuild; the newest is never more than one rebuild away. A rebuild
/// of another block than the cell's is dropped, and the lamps light only while the grid in use is
/// of the cell's block ([`LampRebuilds::lit`]).
#[derive(Default)]
pub struct LampRebuilds {
    builder: LampBuilder,
    /// What the grid in use was made for; [`None`] before the first.
    made_for: Option<LampKey>,
    /// The key of the last rebuild that ended without the list and the grid: it does not start
    /// again until its inputs change. The grid in use stays.
    failed: Option<LampKey>,
    inputs: u64,
    /// When the newest change of the inputs came and its frame, until its grid is in use.
    changed: Option<(Instant, u64)>,
    pub counts: RebuildCounts,
}

impl LampRebuilds {
    /// The inputs of the lamps changed at the frame `frame`: a new lights file, other light
    /// records. A change whose grid is not in use yet is followed by this one.
    pub fn inputs_changed(&mut self, frame: u64) {
        if self.changed.is_some() {
            self.counts.taken_over += 1;
        }
        self.inputs += 1;
        self.changed = Some((Instant::now(), frame));
    }

    /// Starts the rebuild of the cell's lamps when none runs and the grid in use was made for
    /// other inputs. `lamps` gives the file's lamps of a block, only for a start. True when a
    /// rebuild started.
    pub fn want(
        &mut self,
        settings: LightSettings,
        near: NearLights,
        block: Key,
        lamps: impl FnOnce(&Key) -> Arc<FileLamps>,
        records: Option<Arc<LightRecords>>,
    ) -> bool {
        if self.builder.running().is_some() {
            return false;
        }
        let key = LampKey {
            settings,
            near,
            block,
            inputs: self.inputs,
        };
        if self.made_for.as_ref() == Some(&key) || self.failed.as_ref() == Some(&key) {
            return false;
        }
        let file = lamps(&key.block);
        self.builder.start(key, file, records);
        true
    }

    /// The rebuild that the worker finished; with `wait` (a replay, whose loads are synchronous),
    /// it waits for the one that runs. `frame` is the frame of now and `block` the cell's block
    /// ([`None`] in an interior without distant lamps, where a rebuild is handed over: it does
    /// not light there).
    pub fn finished(&mut self, wait: bool, frame: u64, block: Option<&Key>) -> Option<Finished> {
        let rebuild = self.builder.finished(wait)?;
        Some(self.take(rebuild, frame, block))
    }

    /// What a finished rebuild gives at the frame `frame` with the cell's block `block`: a
    /// rebuild that failed leaves the grid in use as it was, and the lamps light only where they
    /// lit before ([`LampRebuilds::lit`]).
    fn take(&mut self, rebuild: Rebuild, frame: u64, block: Option<&Key>) -> Finished {
        match rebuild {
            Err(key) => {
                self.failed = Some(key.clone());
                Finished::Failed(key)
            }
            Ok((key, _)) if block.is_some_and(|block| *block != key.block) => {
                self.counts.other_block += 1;
                Finished::OtherBlock(key)
            }
            Ok((key, made)) => {
                let delay = if key.inputs == self.inputs {
                    self.changed
                        .take()
                        .map(|(at, from)| (at.elapsed().as_secs_f64() * 1000.0, frame - from))
                } else {
                    None
                };
                self.made_for = Some(key);
                Finished::HandOver(HandOver { made, delay })
            }
        }
    }

    /// The lamps light the cell of the block `block`: the grid in use was made for it.
    pub fn lit(&self, block: Option<&Key>) -> bool {
        block.is_some_and(|block| self.made_for.as_ref().is_some_and(|made| made.block == *block))
    }

    /// The cell's block `block` when the lamps light it ([`LampRebuilds::lit`]), else [`None`]:
    /// the one answer of the lamps' light and of the glows of a frame (W630), so the two go on
    /// and off together at a change of the cell.
    pub fn lit_block(&self, block: Option<Key>) -> Option<Key> {
        block.filter(|block| self.lit(Some(block)))
    }
}

/// The key of the block of the lights file whose lamps light the cell of a frame: the
/// exterior's, or in an interior that is like an exterior the key of its name
/// (`interior_name` of the environment record, padded with zeros). [`None`] in another
/// interior, and in an interior without a name: it has no distant lamps.
pub fn lamp_block_key(interior: bool, like_exterior: bool, interior_name: &[u8]) -> Option<Key> {
    if !interior {
        return Some(EXTERIOR_KEY);
    }
    let name = super::statics::unpadded(interior_name);
    (like_exterior && !name.is_empty()).then(|| key(name))
}

/// The cell of the block `block` for a line of the log.
pub fn block_name(block: &Key) -> String {
    if *block == EXTERIOR_KEY {
        "the exterior".to_owned()
    } else {
        format!("the cell \"{block}\"")
    }
}

/// The flags of a light record that give a placed light no light of its own: a negative
/// light, and a light that is off by default (`EntityLight::createLightOnReference` 0x4D2833,
/// 0x4D28D6). The bits of `tes3::esp::LightFlags`.
const NEGATIVE: u32 = 0x4;
const OFF_BY_DEFAULT: u32 = 0x20;

/// What the game's light records changed in the file's lamps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameValues {
    /// The lamps of the file.
    pub lamps: usize,
    /// False before the game's records come, or while they are none (a record 13 with a count
    /// of 0, which d3d8.dll sends before the game has its records): the file's values stay.
    pub applied: bool,
    /// The lamps that take another radius or colour from the game.
    pub changed: usize,
    /// One of them: its id, and its radius and colour in the file and in the game.
    pub example: Option<String>,
    /// The lamps that the game's record gives no light: negative, off by default, black or
    /// without a radius.
    pub dropped: usize,
    /// The lamps whose record the game does not have: they keep the file's values.
    pub not_found: usize,
}

impl GameValues {
    /// The line of the log.
    pub fn describe(&self) -> String {
        if !self.applied {
            return format!(
                "distant lamps: {} lamps with the values of the lights file (no light records of the game yet)",
                self.lamps
            );
        }
        let mut line = format!(
            "distant lamps: {} lamps with the game's light records: {} changed",
            self.lamps, self.changed
        );
        if let Some(example) = &self.example {
            line += &format!(" (as {example})");
        }
        line += &format!(", {} dropped, {} not found", self.dropped, self.not_found);
        if self.not_found != 0 {
            line += " (warning: they keep the values of the file)";
        }
        line
    }
}

impl FileLamps {
    /// The lamps with the radius, the colour and the flags of the game's light records (the
    /// page, section 2.3). A record that is negative, off by default, black or without a radius
    /// drops its lamps. A record that the game does not have keeps the file's values. Without
    /// records, or with none, every lamp keeps the file's values.
    pub fn with_game_values(&self, records: Option<&LightRecords>) -> (Vec<SourceLamp>, GameValues) {
        let mut values = GameValues {
            lamps: self.lamps.len(),
            ..GameValues::default()
        };
        let Some(records) = records.filter(|records| records.count() > 0) else {
            return (self.lamps.clone(), values);
        };
        values.applied = true;
        let mut lamps = Vec::with_capacity(self.lamps.len());
        for lamp in &self.lamps {
            let id = self.record_ids.get(lamp.record as usize);
            let Some((id, game)) = id.and_then(|id| Some((id, records.get(id)?))) else {
                values.not_found += 1;
                lamps.push(*lamp);
                continue;
            };
            let Some(placed) = game_lamp(lamp, game) else {
                values.dropped += 1;
                continue;
            };
            if placed.radius != lamp.radius || placed.color != lamp.color {
                values.changed += 1;
                values.example.get_or_insert_with(|| {
                    format!(
                        "{id}: radius {} to {}, colour {:?} to {:?}",
                        lamp.radius, placed.radius, lamp.color, placed.color
                    )
                });
            }
            lamps.push(placed);
        }
        (lamps, values)
    }
}

/// A lamp with the values of the game's record; [`None`] when the record gives it no light.
fn game_lamp(lamp: &SourceLamp, game: &LightRecord) -> Option<SourceLamp> {
    let color = [game.color[0], game.color[1], game.color[2]];
    let no_light = game.flags & (NEGATIVE | OFF_BY_DEFAULT) != 0 || color == [0; 3] || game.radius <= 0;
    (!no_light).then_some(SourceLamp {
        radius: game.radius as f32,
        color,
        flags: game.flags,
        ..*lamp
    })
}

/// A lamp as the shaders read it: `Lamp` of [`LAMPS_WGSL`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuLamp {
    pub position: [f32; 3],
    /// The distance where the light ends.
    pub end: f32,
    /// The colour of the light, from 0 to 1.
    pub color: [f32; 3],
    /// The flags of the light record.
    pub flags: u32,
    /// The constant, linear and quadratic terms of the falloff.
    pub terms: [f32; 3],
    /// The part of the light that does not depend on the facing (only with the original
    /// lights).
    pub wrap: f32,
    /// The distance that the light moves along the camera's z axis (only with the original
    /// lights).
    pub bias: f32,
    /// The lamp's number from its place, from 0 to under 1, that puts its flicker and pulse out
    /// of step with the other lamps ([`lamp_phase`]).
    pub phase: f32,
    /// Not used: the lamp takes 64 bytes. The engine gives a placed lamp no ambient colour
    /// (`EntityLight::createLightOnReference` 0x4D29BC).
    pub pad: [f32; 2],
}

/// The values of the grid: `LampValues` of [`LAMPS_WGSL`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LampValues {
    /// The first exterior cell of the first level, and the number of cells in x and in y.
    pub grid: [i32; 4],
    /// The small cells on a side of an exterior cell, the first word of the second level and of
    /// the lists in the grid's words, and the number of lamps.
    pub counts: [u32; 4],
    /// x: the size of a small cell. y: the strength of the lamps' light in the frame (0: no
    /// light; written each frame). z: 1 for the original lights. w: not used.
    pub values: [f32; 4],
    /// The z axis of the camera of the frame, for the bias of the original lights.
    pub camera_z: [f32; 4],
    /// The haze of the lights in the fog (D498): x the strength k (0: none), y the power of the
    /// fog on it (1 / [`HAZE_REACH`]), z and w the widths of its ramps ([`HAZE_NEAR_WIDTH`],
    /// [`HAZE_FAR_WIDTH`]).
    pub haze: [f32; 4],
    /// x: the draw distance in units, where the haze ends. y: the height of the water plane of
    /// the cell; the air takes only the lights at or above it (D526). z, w: not used.
    pub haze_end: [f32; 4],
    /// The flicker and pulse of the lamps' light: x the time of the game in seconds, y the depth
    /// (0: none; [`MotionFrame`]). z, w: not used.
    pub motion: [f32; 4],
}

/// What a made grid has, for the log.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GridReport {
    pub lamps: usize,
    /// The size of a small cell, 0 without lamps.
    pub size: f32,
    /// The exterior cells that have a second level.
    pub lit_cells: usize,
    /// The longest list of a small cell.
    pub fullest: usize,
    /// The small cell of the longest list, in small cells from the world's origin (the first in
    /// the order of the cells among lists of the same length).
    pub fullest_at: (i32, i32),
    /// The bound of a list.
    pub bound: usize,
    /// The small cells whose lamps were over the bound at 256 units, and the lamps that their
    /// lists left out.
    pub cells_over: usize,
    pub left_out: usize,
    /// The bytes of the two storage buffers.
    pub lamp_bytes: usize,
    pub grid_bytes: usize,
}

impl GridReport {
    /// The line of the log.
    pub fn describe(&self) -> String {
        if self.lamps == 0 {
            return "distant lamps: none".to_string();
        }
        let (x, y) = (self.fullest_at.0 as f32 * self.size, self.fullest_at.1 as f32 * self.size);
        let mut line = format!(
            "distant lamps: {} lamps, cells of {} units in {} exterior cells, the fullest cell {} lamps at ({x}, {y}) \
             in exterior cell ({}, {}) (the bound {}); the lamps {} bytes, the grid {} bytes",
            self.lamps,
            self.size,
            self.lit_cells,
            self.fullest,
            (x / CELL).floor(),
            (y / CELL).floor(),
            self.bound,
            self.lamp_bytes,
            self.grid_bytes
        );
        if self.cells_over != 0 {
            line += &format!(
                "; warning: {} cells over the bound left out {} of their lamps",
                self.cells_over, self.left_out
            );
        }
        line
    }
}

/// The list of the lamps and the grid's words, ready for the GPU.
#[derive(Clone, Debug, PartialEq)]
pub struct LampGrid {
    pub lamps: Vec<GpuLamp>,
    /// The first level (an index of a lit cell, or [`NO_CELL`]), then for each lit cell the
    /// first entry and the count of each of its small cells, then the entries (lamp indices).
    pub words: Vec<u32>,
    pub values: LampValues,
    pub report: GridReport,
}

/// The distance where the light of a lamp ends: with the light fade (`fade` the number of
/// radii, more than 0), as a near light ends; without it, where its falloff is
/// [`LEAST_FALLOFF`], at most [`MOST_RADII`] radii.
pub fn end_of(radius: f32, terms: [f32; 3], fade: f32) -> f32 {
    if fade > 0.0 {
        return (fade * radius.max(LEAST_RADIUS)).min(MOST_END);
    }
    let most = MOST_RADII * radius.max(0.0);
    let [constant, linear, quadratic] = terms.map(f64::from);
    // constant + linear d + quadratic d^2 = 1 / LEAST_FALLOFF.
    let wanted = 1.0 / f64::from(LEAST_FALLOFF) - constant;
    if wanted <= 0.0 {
        return 0.0;
    }
    let distance = if quadratic > 0.0 {
        (-linear + (linear * linear + 4.0 * quadratic * wanted).sqrt()) / (2.0 * quadratic)
    } else if linear > 0.0 {
        wanted / linear
    } else {
        f64::INFINITY
    };
    (distance as f32).min(most)
}

/// How the near lights of a cell are made and drawn, which its distant lamps take too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NearLights {
    /// The number of radii where a light ends; 0 for no fade (the page, section 2.2).
    pub fade: f32,
    /// The lights as MGE XE on Direct3D 9 decodes them (`distant_land.per_pixel_original_lights`).
    pub original: bool,
    /// The engine makes the lights of the cell inside: an interior, one like an exterior too
    /// (the page, section 2.2). It changes the terms only with OutQuadInLin.
    pub interior: bool,
}

/// The lamps of a list, with their terms and ends, as the near lights `near` of the same
/// records. A lamp whose light ends at 0 has none. With the original lights, a lamp is packed as
/// a near light of the same record ([`original_light`]), with the constant that a draw's lights
/// share; its end stays.
pub fn gpu_lamps(source: &[SourceLamp], settings: &LightSettings, near: NearLights) -> Vec<GpuLamp> {
    source
        .iter()
        .filter_map(|lamp| {
            let radius = lamp.radius.max(0.0);
            // The record's radius is a whole number (0x4D2A4D).
            let terms = settings.terms(radius as u32, near.interior);
            let end = end_of(radius, terms, near.fade);
            let color = lamp.color.map(|c| f32::from(c) / 255.0);
            let mut gpu = GpuLamp {
                position: lamp.position,
                end,
                color,
                flags: lamp.flags,
                terms,
                phase: lamp_phase(lamp.position),
                ..GpuLamp::default()
            };
            if near.original {
                let mut shared_constant = ORIGINAL_SHARED_CONSTANT;
                let packed = original_light(terms, color, &mut shared_constant);
                gpu.color = packed.color;
                gpu.terms = [shared_constant, 0.0, packed.quadratic];
                gpu.wrap = packed.wrap;
                gpu.bias = packed.bias;
            }
            (end > 0.0).then_some(gpu)
        })
        .collect()
}

/// The darkness of a frame for the distant lamps, from one brightness of its sun and ambient
/// light ([`light_luminance`]), so that the lamps' light and the points of light agree on what
/// is dark (the page, section 2.8).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Darkness {
    pub luminance: f32,
    /// The strength of the lamps' light ([`darkness_gate`]).
    pub gate: f32,
    /// How much the points of light show ([`point_darkness`]).
    pub points: f32,
}

impl Darkness {
    /// The darkness of a frame from its sun's colour and visibility and its ambient light, the
    /// colours of the land.
    pub fn of(sun_color: [f32; 3], sun_vis: f32, ambient: [f32; 3]) -> Darkness {
        let luminance = light_luminance(sun_color, sun_vis, ambient);
        Darkness {
            luminance,
            gate: darkness_gate(luminance),
            points: point_darkness(luminance),
        }
    }
}

/// The strength of the lamps' light in a frame: 1 while the brightness of the sun (its colour
/// times its visibility) and the ambient light is under 0.70, 0 from 0.75 on. The brightness is
/// that of `dlNight` of the Worldspaces fork.
pub fn darkness_gate(luminance: f32) -> f32 {
    ((GATE_END - luminance) / GATE_BAND).clamp(0.0, 1.0)
}

/// How much the points of light show in a frame: `dlNight` of the Worldspaces fork, 1 at a
/// brightness of 0.30 or less, 0 at 0.75 or more, and in a line between. A point stands in for a
/// lamp's glass and has no near twin to differ from, so it keeps the fork's multiplier.
pub fn point_darkness(luminance: f32) -> f32 {
    ((GATE_END - luminance) / POINT_BAND).clamp(0.0, 1.0)
}

/// The number of a lamp from its place, from 0 to under 1: the place's hash of `dlAnimation` of
/// the Worldspaces fork, made on the CPU one time for each lamp.
pub fn lamp_phase(position: [f32; 3]) -> f32 {
    let [x, y, z] = position.map(f64::from);
    let wave = (x * 12.9898 + y * 78.233 + z * 37.719).sin() * 43758.5453;
    let phase = (wave - wave.floor()) as f32;
    // The rounding to f32 can give 1.
    if phase < 1.0 { phase } else { 0.0 }
}

/// The light of a lamp at a distance, for the choice of the lamps that a full list keeps.
fn strength_at(lamp: &GpuLamp, distance: f32) -> f32 {
    let [constant, linear, quadratic] = lamp.terms;
    let brightness = (lamp.color[0] + lamp.color[1] + lamp.color[2]) / 3.0;
    brightness / (constant + linear * distance + quadratic * distance * distance).max(0.0001)
}

/// The small cells of `size` that the circle of a lamp's end touches, with their lamps. The
/// circle is wider by the lamp's bias: with the original lights the shader moves the lamp by it
/// along the camera's z axis, which can lie across the ground.
fn lists_of(lamps: &[GpuLamp], size: f32) -> HashMap<(i32, i32), Vec<u32>> {
    let mut lists: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (index, lamp) in lamps.iter().enumerate() {
        let [x, y, _] = lamp.position;
        let end = lamp.end + lamp.bias.abs();
        let first = (((x - end) / size).floor() as i32, ((y - end) / size).floor() as i32);
        let last = (((x + end) / size).floor() as i32, ((y + end) / size).floor() as i32);
        for cy in first.1..=last.1 {
            for cx in first.0..=last.0 {
                // The nearest point of the cell to the lamp.
                let near_x = x.clamp(cx as f32 * size, (cx + 1) as f32 * size);
                let near_y = y.clamp(cy as f32 * size, (cy + 1) as f32 * size);
                let (dx, dy) = (x - near_x, y - near_y);
                if dx * dx + dy * dy < end * end {
                    lists.entry((cx, cy)).or_default().push(index as u32);
                }
            }
        }
    }
    lists
}

/// The list and the grid of `lamps`, each small cell with at most `bound` lamps.
pub fn build(lamps: Vec<GpuLamp>, bound: usize) -> LampGrid {
    build_lists(lamps, bound)
}

/// [`build`] for lamps packed for the original lights ([`gpu_lamps`] with `original`): the
/// shaders take the original light function.
pub fn build_original(lamps: Vec<GpuLamp>, bound: usize, original: bool) -> LampGrid {
    let mut grid = build_lists(lamps, bound);
    grid.values.values[2] = if original { 1.0 } else { 0.0 };
    grid
}

fn build_lists(lamps: Vec<GpuLamp>, bound: usize) -> LampGrid {
    let mut report = GridReport {
        lamps: lamps.len(),
        bound,
        ..GridReport::default()
    };
    if lamps.is_empty() || bound == 0 {
        return finish(lamps, 0, BTreeMap::new(), report);
    }

    // The largest size whose lists are all within the bound; else the smallest.
    let (size, mut lists) = SIZES
        .iter()
        .map(|&size| (size, lists_of(&lamps, size)))
        .find(|(size, lists)| *size == SIZES[SIZES.len() - 1] || lists.values().all(|list| list.len() <= bound))
        .expect("the last size is always taken");
    report.size = size;
    if let Some((at, list)) = lists.iter().max_by(|a, b| a.1.len().cmp(&b.1.len()).then(b.0.cmp(a.0))) {
        report.fullest = list.len();
        report.fullest_at = *at;
    }

    // A list over the bound keeps the lamps with the most light at the cell's centre.
    for ((cx, cy), list) in lists.iter_mut() {
        if list.len() <= bound {
            continue;
        }
        let centre = [(*cx as f32 + 0.5) * size, (*cy as f32 + 0.5) * size];
        let light = |index: &u32| {
            let lamp = &lamps[*index as usize];
            let (dx, dy) = (lamp.position[0] - centre[0], lamp.position[1] - centre[1]);
            strength_at(lamp, (dx * dx + dy * dy).sqrt())
        };
        list.sort_by(|a, b| light(b).total_cmp(&light(a)).then(a.cmp(b)));
        report.cells_over += 1;
        report.left_out += list.len() - bound;
        list.truncate(bound);
    }

    // The small cells by their exterior cell, in a fixed order.
    let side = (CELL / size) as i32;
    let mut cells: BTreeMap<(i32, i32), Vec<((i32, i32), Vec<u32>)>> = BTreeMap::new();
    for ((cx, cy), mut list) in lists {
        list.sort_unstable();
        let exterior = (cx.div_euclid(side), cy.div_euclid(side));
        cells
            .entry(exterior)
            .or_default()
            .push(((cx.rem_euclid(side), cy.rem_euclid(side)), list));
    }
    finish(lamps, side as u32, cells, report)
}

/// The words of the grid from the lists of the lit cells, and the values and the report.
fn finish(
    lamps: Vec<GpuLamp>,
    side: u32,
    cells: BTreeMap<(i32, i32), Vec<((i32, i32), Vec<u32>)>>,
    mut report: GridReport,
) -> LampGrid {
    let first = cells
        .keys()
        .fold((i32::MAX, i32::MAX), |(x, y), cell| (x.min(cell.0), y.min(cell.1)));
    let last = cells
        .keys()
        .fold((i32::MIN, i32::MIN), |(x, y), cell| (x.max(cell.0), y.max(cell.1)));
    let (width, height) = if cells.is_empty() {
        (0, 0)
    } else {
        (last.0 - first.0 + 1, last.1 - first.1 + 1)
    };

    let small = (side * side) as usize;
    let level2 = (width * height) as usize;
    let lists_at = level2 + 2 * small * cells.len();
    let mut words = vec![NO_CELL; lists_at];
    for (lit, (exterior, small_cells)) in cells.iter().enumerate() {
        words[((exterior.1 - first.1) * width + exterior.0 - first.0) as usize] = lit as u32;
        let block = level2 + 2 * small * lit;
        // A small cell without lamps has no entries.
        words[block..block + 2 * small].fill(0);
        for ((x, y), list) in small_cells {
            let pair = block + 2 * (*y as usize * side as usize + *x as usize);
            words[pair] = (words.len() - lists_at) as u32;
            words[pair + 1] = list.len() as u32;
            words.extend_from_slice(list);
        }
    }
    report.lit_cells = cells.len();
    // A storage buffer has at least one element.
    if words.is_empty() {
        words.push(NO_CELL);
    }
    let lamp_count = lamps.len();
    let mut lamps = lamps;
    if lamps.is_empty() {
        lamps.push(GpuLamp::default());
    }
    report.lamp_bytes = lamps.len() * size_of::<GpuLamp>();
    report.grid_bytes = words.len() * 4;
    let size = if side == 0 { 0.0 } else { CELL / side as f32 };
    LampGrid {
        values: LampValues {
            grid: [first.0, first.1, width, height].map(|v| if cells.is_empty() { 0 } else { v }),
            counts: [side, level2 as u32, lists_at as u32, lamp_count as u32],
            values: [size, 0.0, 0.0, 0.0],
            camera_z: [0.0; 4],
            haze: [0.0; 4],
            haze_end: [0.0; 4],
            motion: [0.0; 4],
        },
        lamps,
        words,
        report,
    }
}

/// The lamps of the view group: the bindings `first` to `first + 2` of a shader that starts
/// with the view group (`view::wgsl`).
const LAMPS_WGSL: &str = "
struct Lamp {
    position: vec3f,
    end: f32,
    color: vec3f,
    flags: u32,
    terms: vec3f,
    wrap: f32,
    bias: f32,
    phase: f32,
    pad1: f32,
    pad2: f32,
}
struct LampValues {
    // The first exterior cell of the grid, and its cells in x and y.
    grid: vec4i,
    // The small cells on a side of a cell, the first word of the second level and of the
    // lists, and the number of lamps.
    counts: vec4u,
    // x: the size of a small cell. y: the strength of the lamps' light in the frame. z: 1 for
    // the original lights. w: the view of MGE_XE_LAMP_VIEW: 1 the lamps' light alone, 2 times
    // the colour of the surface.
    values: vec4f,
    // The z axis of the camera, for the bias of the original lights.
    camera_z: vec4f,
    // The haze in the fog: x the strength k, y the power of the fog on it, z and w the widths
    // of its ramps after the view range and before the draw distance.
    haze: vec4f,
    // x: the draw distance, where the haze ends. y: the height of the water plane; the air
    // takes only the lights at or above it.
    haze_end: vec4f,
    // The flicker and pulse of the lamps: x the time of the game, y the depth (0: none).
    motion: vec4f,
}
@group(0) @binding(B0) var<uniform> lamp_values: LampValues;
@group(0) @binding(B1) var<storage, read> lamps: array<Lamp>;
@group(0) @binding(B2) var<storage, read> lamp_grid: array<u32>;
";

/// The flicker and pulse of a distant lamp's light (the page, section 2.4): `dlAnimation` of the
/// Worldspaces fork. The kind comes from the record's flags, the slow pulse first, then the pulse,
/// the slow flicker and the flicker; a fire's flag alone gives none. A pulse goes there and back in
/// 1 s (slow 2 s); a flicker goes from one random level to the next, 6 a second (slow 3). The
/// light goes down to 1 - depth of itself. A lamp's phase puts it out of step with the others. The
/// random levels come from a hash of whole numbers, not from the fork's `sin` of the step number,
/// so that every GPU gives the same levels; between two steps the light goes in a line from one
/// level to the next, as the fork's. The tests hold a CPU copy.
pub const LAMP_MOTION_WGSL: &str = "
// The flicker's hash of whole numbers (PCG).
fn lamp_level_hash(value: u32) -> u32 {
    let state = value * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

// The random level of a step of a lamp's flicker, from 0 to under 1, in 24 bits.
fn lamp_flicker_level(step: u32, seed: u32) -> f32 {
    return f32(lamp_level_hash(step ^ seed) >> 8u) / 16777216.0;
}

// The part of a lamp's light at the game's time: 1 without flicker or pulse, down to 1 - depth.
fn lamp_motion(flags: u32, phase: f32, time: f32, depth: f32) -> f32 {
    var level = 1.0;
    if (flags & 0x180u) != 0u {
        let rate = select(1.0, 0.5, (flags & 0x100u) != 0u);
        let x = time * rate + phase;
        level = abs(fract(x) * 2.0 - 1.0);
    } else if (flags & 0x48u) != 0u {
        let steps = select(6.0, 3.0, (flags & 0x40u) != 0u);
        let x = time * steps + phase * 17.0;
        let k = floor(x);
        let seed = bitcast<u32>(phase);
        let a = lamp_flicker_level(u32(k), seed);
        let b = lamp_flicker_level(u32(k) + 1u, seed);
        let t = x - k;
        level = a * (1.0 - t) + b * t;
    } else {
        return 1.0;
    }
    return 1.0 - depth * (1.0 - level);
}
";

/// The light of the lamps at a pixel, for a shader that starts with the view group and has
/// [`super::LIGHT_FUNCTIONS`]: the walk of the grid to the pixel's small cell, and each lamp of
/// its list by the light function of a near light of the game, with the facing and the fade over
/// the last quarter of the lamp's end. The same walk gives the light in the air for the haze
/// (D498), without the facing and only from the lights at or above the water plane (D526).
pub const LAMP_LIGHT_WGSL: &str = "
// The light of the distant lamps at p: on the surface with the normal, and in the air (no facing).
struct LampSums {
    surface: vec3f,
    air: vec3f,
}

// The light that the distant lamps give a pixel at p with the normal (of length 1).
fn lamp_light(p: vec3f, normal: vec3f) -> vec3f {
    return lamp_sums(p, normal).surface;
}

// The light of the distant lamps at p: one walk gives both sums.
fn lamp_sums(p: vec3f, normal: vec3f) -> LampSums {
    var sums = LampSums(vec3f(0.0), vec3f(0.0));
    let strength = lamp_values.values.y;
    if strength <= 0.0 {
        return sums;
    }
    let cell = vec2i(floor(p.xy / 8192.0)) - lamp_values.grid.xy;
    if any(cell < vec2i(0)) || any(cell >= lamp_values.grid.zw) {
        return sums;
    }
    let lit = lamp_grid[u32(cell.y * lamp_values.grid.z + cell.x)];
    if lit == 0xffffffffu {
        return sums;
    }
    let side = lamp_values.counts.x;
    let corner = vec2f(cell + lamp_values.grid.xy) * 8192.0;
    let local = min(vec2u(max((p.xy - corner) / lamp_values.values.x, vec2f(0.0))), vec2u(side - 1u));
    let pair = lamp_values.counts.y + 2u * (lit * side * side + local.y * side + local.x);
    let first = lamp_values.counts.z + lamp_grid[pair];
    let count = lamp_grid[pair + 1u];
    let original = lamp_values.values.z > 0.5;
    let haze_on = lamp_values.haze.x > 0.0;
    var sum = vec3f(0.0);
    var air = vec3f(0.0);
    for (var i = 0u; i < count; i++) {
        let lamp = lamps[lamp_grid[first + i]];
        let to_light = lamp.position + lamp.bias * lamp_values.camera_z.xyz - p;
        let distance2 = dot(to_light, to_light);
        let distance = sqrt(distance2);
        if distance >= lamp.end {
            continue;
        }
        let lambert = clamp(dot(normal, to_light) / max(distance, 0.0001), 0.0, 1.0);
        let fade = light_end_fade(distance, 1.0 / lamp.end);
        // The air takes a light only at or above the water plane; the surface takes every light.
        let with_air = haze_on && lamp.position.z >= lamp_values.haze_end.y;
        // The light of the lamp at the game's time: its flicker or pulse, for the surface and the air.
        let shine = lamp.color * lamp_motion(lamp.flags, lamp.phase, lamp_values.motion.x, lamp_values.motion.y);
        if original {
            let falloff = light_original_falloff(lamp.terms.x, lamp.terms.z, distance2) * fade;
            sum += (lambert + lamp.wrap) * falloff * shine;
            if with_air {
                air += falloff * shine;
            }
        } else {
            // The order of the products of the surface's sum is the one without the haze.
            let falloff = light_falloff(lamp.terms, distance, distance2);
            sum += lambert * falloff * fade * shine;
            if with_air {
                air += falloff * fade * shine;
            }
        }
    }
    sums.surface = sum * strength;
    sums.air = air * strength;
    return sums;
}
";

/// `MGE_XE_LAMP_VIEW=1`: the land and the distant statics show the light of the distant lamps
/// alone, without their colour, their texture, the sun and the fog; `2`: the light times the
/// colour and the texture, without the sun and the fog. For the test of the lamps' light. 0
/// without the switch. Read once.
pub fn lamp_view() -> u32 {
    static VIEW: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *VIEW.get_or_init(|| nirender_wgpu::switches::number("MGE_XE_LAMP_VIEW", 0u32).min(2))
}

/// The reach of the lamps' haze (D534): the haze fades with the fog to the power 1 / reach.
/// Section 12.2 of the design page of the distant lights.
pub const HAZE_REACH: f32 = 4.0;

/// The width in units of the ramp that brings the haze in after the game's view range.
/// Section 12.2 of the design page of the distant lights.
pub const HAZE_NEAR_WIDTH: f32 = 4096.0;

/// The width in units of the ramp that takes the haze out before the draw distance.
/// Section 12.2 of the design page of the distant lights.
pub const HAZE_FAR_WIDTH: f32 = 8192.0;

/// The values of the lamps' haze in a frame (D498).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HazeFrame {
    /// The strength k of the haze, the tunable `lights.lamps.haze`; 0 has none.
    pub k: f32,
    /// The draw distance in units, where the haze ends.
    pub draw_distance: f32,
    /// The height of the water plane (`sea_plane`); the air takes only the lights at or above
    /// it (D526). The lowest float when there is no plane, so that every light counts.
    pub water_plane: f32,
}

/// The log line of the lamps' haze: at the first frame, and again when k or the water plane
/// changes. Empty at the start, so that the first frame prints for every value.
#[derive(Debug, Default)]
pub struct HazeRoute {
    /// k and the water plane of the last line, as bits, so that each value compares as itself.
    last: Option<(u32, u32)>,
}

impl HazeRoute {
    /// The line for the haze of this frame, when it is the first or a value changed. `source`
    /// names where k comes from.
    pub fn line(&mut self, haze: &HazeFrame, source: &str) -> Option<String> {
        let key = (haze.k.to_bits(), haze.water_plane.to_bits());
        if self.last == Some(key) {
            return None;
        }
        self.last = Some(key);
        let plane = if haze.water_plane == f32::MIN {
            "no water plane: the air takes every light".to_string()
        } else {
            format!("the air takes the lights at or above the water plane {}", haze.water_plane)
        };
        Some(format!(
            "lamps' haze: k {} ({source}), reach {HAZE_REACH}, near {HAZE_NEAR_WIDTH}, far {HAZE_FAR_WIDTH}; {plane}",
            haze.k
        ))
    }
}

/// `MGE_XE_LAMP_HAZE=<k>`: the start of the tunable `lights.lamps.haze`, the strength of the
/// lamps' haze in the fog, for a replay (0 turns the haze off). None without the switch, or
/// with a value that is not a number of 0 or more, which the log names. Read once.
pub fn haze_switch() -> Option<f32> {
    static HAZE: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *HAZE.get_or_init(|| {
        nirender_wgpu::switches::parsed("MGE_XE_LAMP_HAZE", "a number of 0 or more", |text| {
            text.trim().parse::<f32>().ok().filter(|k| *k >= 0.0)
        })
    })
}

/// The values of the lamps' flicker and pulse in a frame (the page, section 2.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionFrame {
    /// The time of the game in seconds: the simulation time, which stops in a menu.
    pub time: f32,
    /// The depth, the tunable `lights.lamps.flicker`; 0 has none.
    pub depth: f32,
}

/// The log line of the lamps' flicker: at the first frame, and again when the depth changes.
#[derive(Debug, Default)]
pub struct FlickerRoute {
    /// The depth of the last line, as bits.
    last: Option<u32>,
}

impl FlickerRoute {
    /// The line for the flicker of this frame, when it is the first or the depth changed.
    /// `source` names where the depth comes from.
    pub fn line(&mut self, depth: f32, source: &str) -> Option<String> {
        if self.last == Some(depth.to_bits()) {
            return None;
        }
        self.last = Some(depth.to_bits());
        Some(format!("lamps' flicker: depth {depth} ({source})"))
    }
}

/// `MGE_XE_LAMP_FLICKER=<depth>`: the start of the tunable `lights.lamps.flicker`, the depth of the
/// flicker and pulse of the lamps' light, for a replay (0 turns them off). None without the switch,
/// or with a value that is not a number from 0 to 1, which the log names. Read once.
pub fn flicker_switch() -> Option<f32> {
    static FLICKER: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *FLICKER.get_or_init(|| {
        nirender_wgpu::switches::parsed("MGE_XE_LAMP_FLICKER", "a number from 0 to 1", |text| {
            text.trim().parse::<f32>().ok().filter(|depth| (0.0..=1.0).contains(depth))
        })
    })
}

/// The brightness of the sun (its colour times its visibility) and the ambient light that
/// [`darkness_gate`] takes.
pub fn light_luminance(sun_color: [f32; 3], sun_vis: f32, ambient: [f32; 3]) -> f32 {
    let light: [f32; 3] = core::array::from_fn(|i| sun_color[i] * sun_vis + ambient[i]);
    0.299 * light[0] + 0.587 * light[1] + 0.114 * light[2]
}

/// The code of the lamps' light for a shader of the view group: [`super::LIGHT_FUNCTIONS`],
/// [`LAMP_MOTION_WGSL`] and [`LAMP_LIGHT_WGSL`].
pub fn light_wgsl() -> String {
    format!("{}{LAMP_MOTION_WGSL}{LAMP_LIGHT_WGSL}", super::LIGHT_FUNCTIONS)
}

/// [`LAMPS_WGSL`] with the bindings from `first`.
pub fn wgsl_at(first: u32) -> String {
    (0..3).fold(LAMPS_WGSL.to_string(), |code, i| {
        code.replace(&format!("B{i}"), &(first + i).to_string())
    })
}

/// The buffers of the lamps that the view group binds: the values, the lamps and the grid.
pub struct LampBinding {
    values: wgpu::Buffer,
    lamps: wgpu::Buffer,
    grid: wgpu::Buffer,
    /// One more each time the buffers are made again, so that a group with these bindings
    /// (`entries`) is made again.
    pub generation: u64,
    /// The values in the buffer.
    current: LampValues,
}

impl LampBinding {
    /// The layout of the three bindings of the lamps, from the binding `first`. Only the pixel
    /// shaders read them.
    pub fn layout_entries(first: u32) -> [wgpu::BindGroupLayoutEntry; 3] {
        let buffer = |binding: u32, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let storage = wgpu::BufferBindingType::Storage { read_only: true };
        [
            buffer(first, wgpu::BufferBindingType::Uniform),
            buffer(first + 1, storage),
            buffer(first + 2, storage),
        ]
    }

    /// The three bindings of the lamps, from the binding `first`.
    pub fn entries(&self, first: u32) -> [wgpu::BindGroupEntry<'_>; 3] {
        [
            wgpu::BindGroupEntry {
                binding: first,
                resource: self.values.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: first + 1,
                resource: self.lamps.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: first + 2,
                resource: self.grid.as_entire_binding(),
            },
        ]
    }

    /// The binding with no lamps.
    pub fn new(device: &wgpu::Device) -> LampBinding {
        let empty = build(Vec::new(), 0);
        let (values, lamps, grid) = Self::buffers(device, &empty.values, &empty.lamps, &empty.words);
        LampBinding {
            values,
            lamps,
            grid,
            generation: 0,
            current: empty.values,
        }
    }

    fn buffers(
        device: &wgpu::Device,
        values: &LampValues,
        lamps: &[GpuLamp],
        words: &[u32],
    ) -> (wgpu::Buffer, wgpu::Buffer, wgpu::Buffer) {
        let make = |label: &str, contents: &[u8], usage: wgpu::BufferUsages| {
            device.counted_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        (
            make(
                "distant lamps, values",
                bytemuck::bytes_of(values),
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            ),
            make(
                "distant lamps, the list",
                bytemuck::cast_slice(lamps),
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            ),
            make(
                "distant lamps, the grid",
                bytemuck::cast_slice(words),
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            ),
        )
    }

    /// The lamps and the grid of `grid`: written into the buffers when they fit there, else in
    /// new buffers, which the view groups then take (`generation`). True for new buffers.
    pub fn set(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, grid: &LampGrid) -> bool {
        let mut values = grid.values;
        (values.values[1], values.camera_z) = (self.current.values[1], self.current.camera_z);
        (values.haze, values.haze_end) = (self.current.haze, self.current.haze_end);
        values.motion = self.current.motion;
        self.current = values;
        let (lamps, words): (&[u8], &[u8]) = (bytemuck::cast_slice(&grid.lamps), bytemuck::cast_slice(&grid.words));
        if lamps.len() as u64 <= self.lamps.size() && words.len() as u64 <= self.grid.size() {
            queue.write_buffer(&self.values, 0, bytemuck::bytes_of(&values));
            queue.write_buffer(&self.lamps, 0, lamps);
            queue.write_buffer(&self.grid, 0, words);
            return false;
        }
        (self.values, self.lamps, self.grid) = Self::buffers(device, &values, &grid.lamps, &grid.words);
        self.generation += 1;
        true
    }

    /// The values of the frame: the strength of the lamps' light (0 for none), the z axis of
    /// the camera, and for their haze in the fog its strength (0 for none), the draw distance,
    /// where it ends, and the height of the water plane, under which a light has no haze; the
    /// time and the depth of the flicker and pulse. The buffer is written only when they change:
    /// while the game's time runs, at each frame.
    pub fn set_frame(
        &mut self,
        queue: &wgpu::Queue,
        strength: f32,
        camera_z: [f32; 3],
        haze: HazeFrame,
        motion: MotionFrame,
    ) {
        if self.current.take_frame(strength, camera_z, haze, motion) {
            queue.write_buffer(&self.values, 0, bytemuck::bytes_of(&self.current));
        }
    }
}

impl LampValues {
    /// Takes the values of a frame ([`LampBinding::set_frame`]); true when one changed.
    fn take_frame(&mut self, strength: f32, camera_z: [f32; 3], haze: HazeFrame, motion: MotionFrame) -> bool {
        let camera_z = [camera_z[0], camera_z[1], camera_z[2], 0.0];
        let view = lamp_view() as f32;
        let haze_values = [haze.k, 1.0 / HAZE_REACH, HAZE_NEAR_WIDTH, HAZE_FAR_WIDTH];
        let haze_end = [haze.draw_distance, haze.water_plane, 0.0, 0.0];
        let motion = [motion.time, motion.depth, 0.0, 0.0];
        if self.values[1] == strength
            && self.values[3] == view
            && self.camera_z == camera_z
            && self.haze == haze_values
            && self.haze_end == haze_end
            && self.motion == motion
        {
            return false;
        }
        self.values[1] = strength;
        self.values[3] = view;
        self.camera_z = camera_z;
        self.haze = haze_values;
        self.haze_end = haze_end;
        self.motion = motion;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The record's flags that move a lamp's light: flicker, slow flicker, pulse, slow pulse.
    const FLICKER: u32 = 0x8;
    const FLICKER_SLOW: u32 = 0x40;
    const PULSE: u32 = 0x80;
    const PULSE_SLOW: u32 = 0x100;

    /// The depth of the flicker and pulse of the lamps at the start of the tunable
    /// `lights.lamps.flicker`: the light goes down to 0.6 of itself (the Worldspaces fork's
    /// `dlAnimationDepth`; the game's own goes to a quarter).
    const FLICKER_DEPTH: f32 = 0.4;

    /// The hash of the flicker's random levels: PCG (O'Neill), on whole numbers, so that every GPU
    /// and the CPU give the same level.
    fn level_hash(value: u32) -> u32 {
        let state = value.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
        (word >> 22) ^ word
    }

    /// The random level of the step `step` of a lamp's flicker, from 0 to under 1, in 24 bits.
    fn flicker_level(step: u32, seed: u32) -> f32 {
        (level_hash(step ^ seed) >> 8) as f32 / 16_777_216.0
    }

    /// The part of a lamp's light at the time `time` of the game: the CPU copy of `lamp_motion` of
    /// [`LAMP_MOTION_WGSL`], with the same operations in the same order.
    fn lamp_motion(flags: u32, phase: f32, time: f32, depth: f32) -> f32 {
        let level = if flags & (PULSE | PULSE_SLOW) != 0 {
            let rate = if flags & PULSE_SLOW != 0 { 0.5 } else { 1.0 };
            let x = time * rate + phase;
            ((x - x.floor()) * 2.0 - 1.0).abs()
        } else if flags & (FLICKER | FLICKER_SLOW) != 0 {
            let steps = if flags & FLICKER_SLOW != 0 { 3.0 } else { 6.0 };
            let x = time * steps + phase * 17.0;
            let k = x.floor();
            let seed = phase.to_bits();
            let a = flicker_level(k as u32, seed);
            let b = flicker_level((k as u32).wrapping_add(1), seed);
            let t = x - k;
            a * (1.0 - t) + b * t
        } else {
            return 1.0;
        };
        1.0 - depth * (1.0 - level)
    }

    /// The near lights of an exterior with the fade of 1.75 radii, and with the original lights.
    const FADED: NearLights = NearLights {
        fade: 1.75,
        original: false,
        interior: false,
    };
    const ORIGINAL: NearLights = NearLights { original: true, ..FADED };

    /// Outlander-test's settings: a constant of 0.36 and a quadratic term of 3.25 by method 2.
    fn outlander_test() -> LightSettings {
        LightSettings {
            flags: 1 | 4,
            linear_method: 1,
            quadratic_method: 2,
            constant: 0.36,
            linear: 0.0,
            quadratic: 3.25,
            linear_radius_multiplier: 1.0,
            quadratic_radius_multiplier: 1.0,
            out_quad_in_lin: false,
            light_limit_asked: 48,
            light_limit: 48,
        }
    }

    /// Morrowind75testing's settings: the linear term only, 3 by method 1.
    fn morrowind75testing() -> LightSettings {
        LightSettings {
            flags: 2,
            constant: 0.0,
            linear: 3.0,
            quadratic: 0.0,
            ..outlander_test()
        }
    }

    fn lamp(x: f32, y: f32, radius: f32) -> SourceLamp {
        SourceLamp {
            position: [x, y, 0.0],
            radius,
            color: [255, 200, 100],
            flags: 0,
            record: 0,
        }
    }

    /// Record 13 with the records `(id, radius, colour, flags)`, as d3d8.dll sends it.
    fn record_13(records: &[(&str, i32, [u8; 4], u32)]) -> LightRecords {
        let mut bytes = Vec::new();
        for word in [1, records.len() as u32] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        for (id, radius, color, flags) in records {
            bytes.extend_from_slice(&radius.to_le_bytes());
            bytes.extend_from_slice(color);
            bytes.extend_from_slice(&flags.to_le_bytes());
            bytes.extend_from_slice(&(id.len() as u32).to_le_bytes());
            bytes.extend_from_slice(id.as_bytes());
            bytes.resize(bytes.len().next_multiple_of(4), 0);
        }
        LightRecords::read(&bytes).unwrap()
    }

    /// Five lamps of the records 0 to 4 of the file.
    fn file_lamps() -> FileLamps {
        FileLamps {
            lamps: (0..5)
                .map(|i| SourceLamp {
                    record: i,
                    ..lamp(i as f32 * 1000.0, 0.0, 128.0)
                })
                .collect(),
            record_ids: ["light_com_lantern", "light_negative", "light_off", "light_black", "light_mod"]
                .map(|id| key(id.as_bytes()))
                .to_vec(),
        }
    }

    /// The game's record replaces the radius, the colour and the flags of a lamp of the file
    /// (Let There Be Darkness changes the records when the game starts).
    #[test]
    fn the_game_record_replaces_a_lamps_radius_and_colour() {
        let file = file_lamps();
        let records = record_13(&[("Light_Com_Lantern", 256, [180, 120, 60, 0], 8)]);
        let (lamps, values) = file.with_game_values(Some(&records));
        assert_eq!(lamps.len(), 5);
        assert_eq!(lamps[0].radius, 256.0);
        assert_eq!(lamps[0].color, [180, 120, 60]);
        assert_eq!(lamps[0].flags, 8);
        assert_eq!(lamps[0].position, file.lamps[0].position);
        // The records that the game does not have keep the file's values.
        assert_eq!(lamps[1..], file.lamps[1..]);
        assert!(values.applied);
        assert_eq!((values.changed, values.dropped, values.not_found), (1, 0, 4));
        let line = values.describe();
        assert!(line.contains("light_com_lantern: radius 128 to 256"), "{line}");
        assert!(line.contains("warning:"), "{line}");
    }

    /// A record that is negative, off by default, black or without a radius drops its lamps.
    #[test]
    fn a_record_without_a_light_drops_its_lamps() {
        let records = record_13(&[
            ("light_com_lantern", 128, [255, 200, 100, 0], 0),
            ("light_negative", 128, [255, 200, 100, 0], NEGATIVE),
            ("light_off", 128, [255, 200, 100, 0], OFF_BY_DEFAULT),
            ("light_black", 128, [0, 0, 0, 255], 0),
            ("light_mod", 0, [255, 200, 100, 0], 0),
        ]);
        let (lamps, values) = file_lamps().with_game_values(Some(&records));
        assert_eq!(lamps, file_lamps().lamps[..1]);
        assert_eq!((values.changed, values.dropped, values.not_found), (0, 4, 0));
        assert!(!values.describe().contains("warning:"));
    }

    #[test]
    fn the_counts_of_the_rebuilds_give_the_mean_and_the_longest() {
        let mut counts = RebuildCounts::default();
        assert!(counts.line().starts_with("distant lamps: 0 rebuilds"), "{}", counts.line());
        counts.note(0.5, 8.0, Some((20.0, 1)));
        counts.note(0.25, 6.0, None);
        counts.taken_over = 3;
        let line = counts.line();
        assert!(line.contains("2 rebuilds"), "{line}");
        assert!(
            line.contains("frame thread's time in them: mean 0.375 ms, longest 0.500 ms"),
            "{line}"
        );
        assert!(line.contains("the worker's: mean 7.000 ms, longest 8.000 ms"), "{line}");
        // The delay is of the rebuilds that a change waited for only.
        assert!(
            line.contains("(1 changes; at the start with the wait for the light settings and a cell with lamps): mean 20.000 ms and 1.0 frames, longest 20.000 ms and 1 frames"),
            "{line}"
        );
        assert!(line.contains("3 changes followed by a newer one"), "{line}");
        assert!(line.contains("0 rebuilds of another block dropped"), "{line}");
    }

    fn lamp_key(inputs: u64) -> LampKey {
        LampKey {
            settings: outlander_test(),
            near: FADED,
            block: EXTERIOR_KEY,
            inputs,
        }
    }

    /// The worker makes the list and the grid that the frame thread made before, and gives them
    /// with their key; one rebuild at a time.
    #[test]
    fn the_worker_makes_the_grid_of_its_key() {
        let file = Arc::new(file_lamps());
        let records = Arc::new(record_13(&[("light_com_lantern", 256, [180, 120, 60, 0], 0)]));
        let mut builder = LampBuilder::default();
        assert!(builder.finished(true).is_none());
        builder.start(lamp_key(7), Arc::clone(&file), Some(Arc::clone(&records)));
        assert_eq!(builder.running(), Some(&lamp_key(7)));
        let Some(Ok((made_for, made))) = builder.finished(true) else {
            panic!("no rebuild")
        };
        assert_eq!(made_for, lamp_key(7));
        assert!(builder.running().is_none());
        let (lamps, values) = file.with_game_values(Some(&records));
        let inline = build_original(gpu_lamps(&lamps, &outlander_test(), FADED), 48, false);
        // The lists of a grid sit in the order of a hash map; their lamps do not.
        assert_eq!(made.grid.lamps, inline.lamps);
        assert_eq!(made.grid.words.len(), inline.words.len());
        for lamp in &inline.lamps {
            let [x, y, _] = lamp.position;
            assert_eq!(lamps_at(&made.grid, x, y), lamps_at(&inline, x, y));
        }
        assert_eq!(made.values, values);
        assert!(made.worker_ms() >= 0.0);
    }

    /// A newer change of the inputs while a rebuild runs: it waits; the rebuild of the older
    /// inputs is handed over, then the newest starts, and the grid in use at the end is the
    /// newest one's. The older change counts as followed by a newer one. A change of the block
    /// takes the same path.
    #[test]
    fn a_change_during_a_rebuild_is_made_after_it_with_the_newest_inputs() {
        let file = Arc::new(file_lamps());
        let lamps = |_: &Key| Arc::clone(&file);
        let record = |radius| Some(Arc::new(record_13(&[("light_com_lantern", radius, [180, 120, 60, 0], 0)])));
        let end = |radius: u32| end_of(radius as f32, outlander_test().terms(radius, false), 1.75);
        let mut rebuilds = LampRebuilds::default();

        rebuilds.inputs_changed(0);
        assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, record(256)));
        // The second record comes while the first rebuild runs: no second rebuild starts.
        rebuilds.inputs_changed(1);
        assert!(!rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, record(512)));

        let hand_over = |finished: Option<Finished>| match finished {
            Some(Finished::HandOver(hand_over)) => hand_over,
            _ => panic!("no hand-over"),
        };
        let older = hand_over(rebuilds.finished(true, 2, Some(&EXTERIOR_KEY)));
        assert_eq!(older.made.grid.lamps[0].end, end(256));
        assert_eq!(older.delay, None);
        assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, record(512)));
        let newer = hand_over(rebuilds.finished(true, 3, Some(&EXTERIOR_KEY)));
        assert_eq!(newer.made.grid.lamps[0].end, end(512));
        assert_eq!(newer.delay.map(|(_, frames)| frames), Some(2));
        // The grid in use is the newest one's: nothing more to make.
        assert!(!rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, record(512)));
        assert_eq!(rebuilds.counts.taken_over, 1);
        assert!(rebuilds.lit(Some(&EXTERIOR_KEY)));
    }

    /// A rebuild that ends without the list and the grid (a panic of the worker) leaves the grid
    /// in use as it was: the lamps of the block before do not light the new block, and the same
    /// key does not start again until its inputs change.
    #[test]
    fn a_failed_rebuild_keeps_the_grid_in_use_and_does_not_start_again() {
        let file = Arc::new(file_lamps());
        let lamps = |_: &Key| Arc::clone(&file);
        let interior = key(b"mournhold, temple");
        let mut rebuilds = LampRebuilds::default();
        assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, None));
        assert!(matches!(
            rebuilds.finished(true, 1, Some(&EXTERIOR_KEY)),
            Some(Finished::HandOver(_))
        ));

        // The player goes into an interior like an exterior, and the worker of its rebuild ends
        // without a grid.
        let failed = LampKey {
            settings: outlander_test(),
            near: FADED,
            block: interior.clone(),
            inputs: 0,
        };
        assert!(matches!(rebuilds.take(Err(failed), 2, Some(&interior)), Finished::Failed(_)));
        assert!(!rebuilds.lit(Some(&interior)));
        assert!(rebuilds.lit(Some(&EXTERIOR_KEY)));
        assert!(!rebuilds.want(outlander_test(), FADED, interior.clone(), lamps, None));

        // New inputs start it again, and then its lamps light.
        rebuilds.inputs_changed(3);
        assert!(rebuilds.want(outlander_test(), FADED, interior.clone(), lamps, None));
        assert!(matches!(
            rebuilds.finished(true, 4, Some(&interior)),
            Some(Finished::HandOver(_))
        ));
        assert!(rebuilds.lit(Some(&interior)));
    }

    /// A change of the block while a rebuild runs: the rebuild of the old block is dropped and
    /// counted, and from the change until the grid of the new block is in use no lamp lights.
    #[test]
    fn the_lamps_of_another_block_do_not_light_the_cell() {
        let file = Arc::new(file_lamps());
        let lamps = |_: &Key| Arc::clone(&file);
        let interior = key(b"mournhold, temple");
        let mut rebuilds = LampRebuilds::default();
        assert!(!rebuilds.lit(Some(&EXTERIOR_KEY)));
        assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, None));
        assert!(matches!(
            rebuilds.finished(true, 1, Some(&EXTERIOR_KEY)),
            Some(Finished::HandOver(_))
        ));
        assert!(rebuilds.lit(Some(&EXTERIOR_KEY)));
        // An interior without distant lamps: the grid stays, and it does not light.
        assert!(!rebuilds.lit(None));

        // Another change in the exterior, then the player goes into an interior like an
        // exterior while its rebuild runs.
        rebuilds.inputs_changed(2);
        assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, None));
        assert!(!rebuilds.lit(Some(&interior)));
        assert!(!rebuilds.want(outlander_test(), FADED, interior.clone(), lamps, None));
        assert!(matches!(
            rebuilds.finished(true, 3, Some(&interior)),
            Some(Finished::OtherBlock(_))
        ));
        assert_eq!(rebuilds.counts.other_block, 1);
        assert!(!rebuilds.lit(Some(&interior)));
        // The rebuild of the interior's block, then its lamps light.
        assert!(rebuilds.want(outlander_test(), FADED, interior.clone(), lamps, None));
        assert!(matches!(
            rebuilds.finished(true, 4, Some(&interior)),
            Some(Finished::HandOver(_))
        ));
        assert!(rebuilds.lit(Some(&interior)));
        assert!(!rebuilds.lit(Some(&EXTERIOR_KEY)));
    }

    /// The glows and the lamps' light of a frame take one answer, `lit_block` (W630): the cell's
    /// block while its grid is in use. The cases: the exterior; an interior like an exterior
    /// with a name, while the grid is still the exterior's (the block changed, its grid not in use
    /// yet) and then with its own grid; an interior like an exterior without a name; another
    /// interior. Each answer is also the block whose glows the frame culls.
    #[test]
    fn the_glows_and_the_lamps_light_with_one_block() {
        let file = Arc::new(file_lamps());
        let lamps = |_: &Key| Arc::clone(&file);
        let mut name = [0u8; 64];
        name[..17].copy_from_slice(b"Mournhold, Temple");
        let interior = key(b"mournhold, temple");
        let mut rebuilds = LampRebuilds::default();
        assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, None));
        assert!(matches!(
            rebuilds.finished(true, 1, Some(&EXTERIOR_KEY)),
            Some(Finished::HandOver(_))
        ));

        let exterior = lamp_block_key(false, true, &[0; 64]);
        assert_eq!(rebuilds.lit_block(exterior), Some(EXTERIOR_KEY));

        // The player goes into the interior like an exterior: off until its grid is in use.
        let like = lamp_block_key(true, true, &name);
        assert_eq!(like, Some(interior.clone()));
        assert_eq!(
            rebuilds.lit_block(like.clone()),
            None,
            "the block changed, its grid is not in use yet"
        );
        assert!(rebuilds.want(outlander_test(), FADED, interior.clone(), lamps, None));
        assert!(matches!(
            rebuilds.finished(true, 2, Some(&interior)),
            Some(Finished::HandOver(_))
        ));
        assert_eq!(rebuilds.lit_block(like), Some(interior));

        // No name, or not like an exterior: no block, so no glows and no light.
        assert_eq!(rebuilds.lit_block(lamp_block_key(true, true, &[0; 64])), None);
        assert_eq!(rebuilds.lit_block(lamp_block_key(true, false, &name)), None);
    }

    /// The block of a cell: the exterior's; an interior like an exterior by its name, with A to
    /// Z lowered (the key of the generator); none in another interior.
    #[test]
    fn an_interior_like_an_exterior_takes_the_block_of_its_name() {
        let mut name = [0u8; 64];
        name[..17].copy_from_slice(b"Mournhold, Temple");
        let block = lamp_block_key(true, true, &name).unwrap();
        assert_eq!(block.as_bytes(), b"mournhold, temple");
        assert_eq!(block, key(b"mournhold, temple"));
        assert_eq!(block_name(&block), "the cell \"mournhold, temple\"");
        assert_eq!(lamp_block_key(false, true, &name), Some(EXTERIOR_KEY));
        assert_eq!(block_name(&EXTERIOR_KEY), "the exterior");
        assert_eq!(lamp_block_key(true, false, &name), None);
        // Without the environment record's name, no block: the empty key is the exterior's.
        assert_eq!(lamp_block_key(true, true, &[0; 64]), None);
    }

    /// Before the game has its records, d3d8.dll sends record 13 with a count of 0 (8 bytes):
    /// every lamp keeps the file's values, and none is changed or dropped.
    #[test]
    fn a_record_13_with_no_records_keeps_the_files_values() {
        let file = file_lamps();
        for records in [None, Some(record_13(&[]))] {
            let (lamps, values) = file.with_game_values(records.as_ref());
            assert_eq!(lamps, file.lamps);
            assert!(!values.applied);
            assert_eq!((values.changed, values.dropped, values.not_found), (0, 0, 0));
            assert!(values.describe().contains("no light records of the game yet"));
        }
    }

    #[test]
    fn the_end_with_the_fade_is_the_near_lights_end() {
        assert_eq!(end_of(400.0, [0.0, 0.0075, 0.0], 1.75), 700.0);
        // As shade_lights: a radius of at least 16, an end of at most 8192.
        assert_eq!(end_of(4.0, [0.0, 0.75, 0.0], 1.75), 28.0);
        assert_eq!(end_of(9000.0, [0.0, 0.0, 0.0], 1.75), 8192.0);
    }

    #[test]
    fn the_end_without_the_fade_is_where_the_falloff_is_a_25th() {
        // Outlander-test: 1 / (0.36 + 3.25 (d/r)^2) = 0.04 at d = 2.75 r (the fork's reach).
        let terms = outlander_test().terms(450, false);
        let end = end_of(450.0, terms, 0.0);
        assert!((end / 450.0 - 2.7535).abs() < 0.001, "{end}");
        // Morrowind75testing: r / (3 d) = 0.04 at d = 8.3 r, so the most, 4 radii.
        let terms = morrowind75testing().terms(300, false);
        assert_eq!(end_of(300.0, terms, 0.0), 1200.0);
        // A constant that is never under 25: no light that ends.
        assert_eq!(end_of(300.0, [30.0, 0.0, 0.0], 0.0), 0.0);
        // No falloff at all: the most.
        assert_eq!(end_of(300.0, [1.0, 0.0, 0.0], 0.0), 1200.0);
    }

    #[test]
    fn a_lamp_takes_the_terms_of_a_near_lamp_of_its_radius() {
        let settings = outlander_test();
        let lamps = gpu_lamps(&[lamp(100.0, 200.0, 450.0)], &settings, FADED);
        assert_eq!(lamps.len(), 1);
        assert_eq!(lamps[0].terms, settings.terms(450, false));
        assert_eq!(lamps[0].end, 787.5);
        assert_eq!(lamps[0].color, [1.0, 200.0 / 255.0, 100.0 / 255.0]);
        // A radius of 0 ends at once without the fade, and at 16 radii x 1.75 with it.
        assert!(gpu_lamps(&[lamp(0.0, 0.0, 0.0)], &settings, NearLights { fade: 0.0, ..FADED }).is_empty());
        assert_eq!(gpu_lamps(&[lamp(0.0, 0.0, 0.0)], &settings, FADED)[0].end, 28.0);
    }

    /// The lamps that a world position finds through the grid, as the shader walks it.
    fn lamps_at(grid: &LampGrid, x: f32, y: f32) -> Vec<u32> {
        let values = grid.values;
        let [x0, y0, width, height] = values.grid;
        let [side, level2, lists_at, _] = values.counts;
        let size = values.values[0];
        let cell = ((x / CELL).floor() as i32 - x0, (y / CELL).floor() as i32 - y0);
        if cell.0 < 0 || cell.1 < 0 || cell.0 >= width || cell.1 >= height {
            return Vec::new();
        }
        let lit = grid.words[(cell.1 * width + cell.0) as usize];
        if lit == NO_CELL {
            return Vec::new();
        }
        let local_x = ((x - (cell.0 + x0) as f32 * CELL) / size).floor() as u32;
        let local_y = ((y - (cell.1 + y0) as f32 * CELL) / size).floor() as u32;
        let pair = (level2 + 2 * (lit * side * side + local_y * side + local_x)) as usize;
        let (start, count) = (grid.words[pair], grid.words[pair + 1]);
        let from = (lists_at + start) as usize;
        grid.words[from..from + count as usize].to_vec()
    }

    #[test]
    fn a_point_finds_every_lamp_whose_end_covers_it() {
        let settings = outlander_test();
        // Lamps in three exterior cells, two of them far apart, one on a border of cells.
        let source = [
            lamp(100.0, 100.0, 200.0),
            lamp(500.0, 300.0, 300.0),
            lamp(8192.0, 50.0, 256.0),
            lamp(-40000.0, 90000.0, 128.0),
        ];
        let lamps = gpu_lamps(&source, &settings, FADED);
        let grid = build(lamps.clone(), 48);
        assert_eq!(grid.report.size, 1024.0);
        assert_eq!(grid.report.cells_over, 0);
        // At points around each lamp, the grid's list has every lamp that reaches the point.
        for x in (-41000..10000).step_by(97) {
            for y in [-500, 0, 99, 300, 700, 89600, 90000, 90400] {
                let (x, y) = (x as f32, y as f32);
                let found = lamps_at(&grid, x, y);
                for (index, lamp) in lamps.iter().enumerate() {
                    let (dx, dy) = (lamp.position[0] - x, lamp.position[1] - y);
                    if dx * dx + dy * dy < lamp.end * lamp.end {
                        assert!(found.contains(&(index as u32)), "lamp {index} at {x}, {y}");
                    }
                }
            }
        }
        // The far lamp makes a grid of many empty cells. Only the 8 cells that a lamp reaches
        // have a second level.
        assert_eq!(grid.report.lit_cells, 8, "{:?}", grid.report);
        assert!(grid.report.describe().contains("4 lamps, cells of 1024 units"));
        // Three small cells have both lamps near the origin; the first of them in the order of
        // the cells is named.
        assert_eq!((grid.report.fullest, grid.report.fullest_at), (2, (-1, 0)));
        assert!(
            grid.report
                .describe()
                .contains("the fullest cell 2 lamps at (-1024, 0) in exterior cell (-1, 0)"),
            "{}",
            grid.report.describe()
        );
    }

    /// With the original lights and a falloff of the linear form, a lamp has a bias of 25 and the
    /// shader moves it by that along the camera's z axis. A point that the moved lamp reaches
    /// finds the lamp in its list, also past a border of the small cells that the circle of the
    /// end alone does not cross.
    #[test]
    fn a_point_finds_an_original_lamp_moved_by_its_bias() {
        let settings = morrowind75testing();
        let end = gpu_lamps(&[lamp(0.0, 0.0, 200.0)], &settings, ORIGINAL)[0].end;
        // The end ends 10 units before the border of the small cells at x = 1024.
        let lamps = gpu_lamps(&[lamp(1024.0 - end - 10.0, 500.0, 200.0)], &settings, ORIGINAL);
        let moved = lamps[0];
        assert_eq!(moved.bias, 25.0);
        let grid = build(lamps.clone(), 48);
        assert_eq!(grid.report.size, 1024.0);
        for step in 0..360 {
            let (sin, cos) = (step as f32).to_radians().sin_cos();
            // The camera's z axis across the ground in this direction, and a point just inside
            // the end of the lamp moved by it.
            let reach = moved.bias + moved.end * 0.999;
            let (x, y) = (moved.position[0] + reach * cos, moved.position[1] + reach * sin);
            assert!(lamps_at(&grid, x, y).contains(&0), "{x}, {y}");
        }
    }

    #[test]
    fn a_full_place_takes_a_smaller_cell_and_then_counts_what_it_leaves_out() {
        let settings = outlander_test();
        // 60 lamps over 1000 units: no list of 1024 units is within 48.
        let spread: Vec<SourceLamp> = (0..60).map(|i| lamp((i * 16) as f32, 300.0, 64.0)).collect();
        let grid = build(gpu_lamps(&spread, &settings, FADED), 48);
        assert!(grid.report.size < 1024.0, "{:?}", grid.report);
        assert_eq!(grid.report.cells_over, 0);
        assert!(grid.report.fullest <= 48);
        // 60 lamps on one point: no size helps; each list keeps 48 and the report says so.
        let piled: Vec<SourceLamp> = (0..60)
            .map(|i| SourceLamp {
                color: [i as u8 * 4, 0, 0],
                ..lamp(300.0, 300.0, 64.0)
            })
            .collect();
        let grid = build(gpu_lamps(&piled, &settings, FADED), 48);
        assert_eq!(grid.report.size, 256.0);
        assert!(grid.report.cells_over > 0);
        assert_eq!(grid.report.left_out, 12 * grid.report.cells_over);
        // The brightest lamps stay: the 12 darkest (0 to 11) are left out.
        let kept = lamps_at(&grid, 300.0, 300.0);
        assert_eq!(kept.len(), 48);
        assert!(kept.iter().all(|&index| index >= 12));
        assert!(grid.report.describe().contains("warning:"));
    }

    #[test]
    fn the_bound_is_the_light_limit_in_force() {
        let settings = outlander_test();
        let ten: Vec<SourceLamp> = (0..10).map(|i| lamp(300.0 + i as f32, 300.0, 64.0)).collect();
        let grid = build(gpu_lamps(&ten, &settings, FADED), 7);
        assert_eq!(grid.report.bound, 7);
        assert_eq!(lamps_at(&grid, 300.0, 300.0).len(), 7);
    }

    #[test]
    fn no_lamps_make_buffers_of_one_element() {
        let grid = build(Vec::new(), 48);
        assert_eq!(grid.lamps.len(), 1);
        assert_eq!(grid.words, vec![NO_CELL]);
        assert_eq!(grid.values.counts[3], 0);
        assert_eq!(grid.values.grid, [0; 4]);
        assert_eq!(grid.report.describe(), "distant lamps: none");
    }

    #[test]
    fn the_lamp_is_64_bytes_and_the_wgsl_names_its_bindings() {
        assert_eq!(size_of::<GpuLamp>(), 64);
        assert_eq!(size_of::<LampValues>(), 112);
        let code = wgsl_at(1);
        assert!(code.contains("@group(0) @binding(1) var<uniform> lamp_values"));
        assert!(code.contains("@group(0) @binding(3) var<storage, read> lamp_grid"));
        assert!(!code.contains("@binding(B"));
    }

    /// The light settings of a record of 12 that `PerPixel::shade_lights` gets as a near
    /// light of the game: the terms of the engine, the colour of the record.
    fn near_light(settings: &LightSettings, radius: u32, color: [f32; 3]) -> super::super::LightData {
        let [c, l, q] = settings.terms(radius, false);
        super::super::LightData {
            diffuse: [color[0], color[1], color[2], 0.0],
            ambient: [0.0; 4],
            position: [0.0, 0.0, 0.0, 1.0],
            direction: [0.0, 0.0, 0.0, 1.0e9],
            attenuation: [c, l, q, 0.0],
            cone: [0.0, 0.0, radius as f32, 0.0],
        }
    }

    /// With OutQuadInLin, a lamp of the exterior takes the quadratic term and a lamp of an
    /// interior's block the linear term, as the near lamps of the same radius there.
    #[test]
    fn a_lamp_takes_the_terms_of_the_inside_or_the_outside_of_its_block() {
        // The constant only, and OutQuadInLin with a linear and a quadratic value.
        let settings = LightSettings {
            flags: 1,
            out_quad_in_lin: true,
            linear: 3.0,
            ..outlander_test()
        };
        let outside = gpu_lamps(&[lamp(0.0, 0.0, 300.0)], &settings, FADED)[0].terms;
        let inside = gpu_lamps(&[lamp(0.0, 0.0, 300.0)], &settings, NearLights { interior: true, ..FADED })[0].terms;
        assert_eq!(outside, settings.terms(300, false));
        assert_eq!(inside, settings.terms(300, true));
        assert!(outside[2] > 0.0 && outside[1] == 0.0, "{outside:?}");
        assert!(inside[1] > 0.0 && inside[2] == 0.0, "{inside:?}");
    }

    /// With the original lights, a lamp is packed as a near light of the same record and the
    /// same settings: its colour, its wrap, its quadratic term, its bias and the shared
    /// constant, for the forms of the two test installs.
    #[test]
    fn an_original_lamp_is_packed_as_a_near_light_of_its_record() {
        for settings in [outlander_test(), morrowind75testing()] {
            let lamps = gpu_lamps(&[lamp(0.0, 0.0, 450.0)], &settings, ORIGINAL);
            let color = [1.0, 200.0 / 255.0, 100.0 / 255.0];
            let mut near = [near_light(&settings, 450, color)];
            let per_pixel = super::super::PerPixel {
                sun: 1.0,
                ambient: 1.0,
                fade: 1.75,
                original: true,
                bright: false,
            };
            per_pixel.shade_lights(&mut near, [0.0, 0.0, 1.0], false);
            let [near] = near;
            let lamp = lamps[0];
            assert_eq!(lamp.color, [near.diffuse[0], near.diffuse[1], near.diffuse[2]]);
            assert_eq!(lamp.wrap, near.ambient[0]);
            assert_eq!(lamp.terms, [near.attenuation[0], 0.0, near.attenuation[2]]);
            assert!((lamp.end * near.cone[3] - 1.0).abs() < 1e-6, "{} {}", lamp.end, near.cone[3]);
            // The bias moves the near light along the camera's z axis (here 0, 0, 1).
            assert_eq!(lamp.bias, near.position[2]);
        }
        // Outlander-test's form keeps the constant 0.36; the linear form shares 0.33.
        assert_eq!(
            gpu_lamps(&[lamp(0.0, 0.0, 450.0)], &outlander_test(), ORIGINAL)[0].terms[0],
            0.36
        );
        let linear = gpu_lamps(&[lamp(0.0, 0.0, 450.0)], &morrowind75testing(), ORIGINAL)[0];
        assert_eq!(linear.terms[0], ORIGINAL_SHARED_CONSTANT);
        assert_eq!(linear.bias, 25.0);
    }

    #[test]
    fn the_lamps_light_at_night_and_come_in_below_three_quarters() {
        let gate = |sun: [f32; 3], sun_vis: f32, ambient: [f32; 3]| Darkness::of(sun, sun_vis, ambient).gate;
        // A clear night at 23:00: the moonlight as the sun.
        assert_eq!(gate([0.23, 0.38, 0.69], 1.0, [0.1, 0.1, 0.12]), 1.0);
        // Noon: none.
        assert_eq!(gate([1.0, 0.99, 0.93], 1.0, [0.3, 0.3, 0.3]), 0.0);
        // A storm by day: the sun hidden, a dark ambient light.
        assert_eq!(gate([1.0, 1.0, 1.0], 0.0, [0.4, 0.4, 0.4]), 1.0);
        // In the band: a part.
        let band = gate([0.0; 3], 0.0, [0.725; 3]);
        assert!(band > 0.0 && band < 1.0, "{band}");
    }

    /// The lamps' gate and the points' darkness read one brightness (the Architect's condition
    /// on W449 step 6): at 0.30 both are whole, at 0.5 the gate is whole and the points are
    /// 0.556, at 0.75 both are 0.
    #[test]
    fn the_gate_and_the_points_read_one_brightness() {
        for (grey, gate, points) in [(0.30, 1.0, 1.0), (0.5, 1.0, 0.25 / 0.45), (0.75, 0.0, 0.0)] {
            // With the sun hidden, the brightness is the grey of the ambient light.
            let darkness = Darkness::of([1.0; 3], 0.0, [grey; 3]);
            assert!((darkness.luminance - grey).abs() < 1e-6, "{darkness:?}");
            assert!((darkness.gate - gate).abs() < 1e-5, "{darkness:?}");
            assert!((darkness.points - points).abs() < 1e-5, "{darkness:?}");
            assert_eq!(darkness.gate, darkness_gate(darkness.luminance));
            assert_eq!(darkness.points, point_darkness(darkness.luminance));
        }
    }

    /// The shaders of the land and the statics compile with the lamps' light, as the device
    /// checks them, in the view group.
    #[test]
    fn the_lamps_light_is_valid_wgsl() {
        let code = format!(
            "{}{}\n@fragment fn fs(@location(0) p: vec3f) -> @location(0) vec4f {{ return vec4f(lamp_light(p, vec3f(0.0, 0.0, 1.0)), 1.0); }}",
            super::super::view::wgsl(),
            light_wgsl()
        );
        crate::renderer::shader_check::check("the lamps' light", &code).unwrap();
    }

    /// The line of the lamps' haze comes at the first frame for every water plane, 0 and the
    /// lowest float included, and again only when k or the plane changes.
    #[test]
    fn the_haze_line_comes_first_and_on_each_change() {
        let frame = |k: f32, water_plane: f32| HazeFrame {
            k,
            draw_distance: 8192.0 * 10.0,
            water_plane,
        };
        for plane in [0.0, -1.0, f32::MIN] {
            let mut route = HazeRoute::default();
            assert!(route.line(&frame(0.5, plane), "the tunable").is_some(), "plane {plane}");
            assert_eq!(route.line(&frame(0.5, plane), "the tunable"), None, "plane {plane}");
        }

        let mut route = HazeRoute::default();
        assert_eq!(
            route.line(&frame(0.5, -1.0), "the tunable").as_deref(),
            Some(
                "lamps' haze: k 0.5 (the tunable), reach 4, near 4096, far 8192; the air takes the lights at or above \
                 the water plane -1"
            )
        );
        assert_eq!(
            route.line(&frame(0.5, f32::MIN), "the tunable").as_deref(),
            Some(
                "lamps' haze: k 0.5 (the tunable), reach 4, near 4096, far 8192; no water plane: the air takes every light"
            )
        );
        assert!(route.line(&frame(0.0, f32::MIN), "the tunable").is_some());
        assert_eq!(route.line(&frame(0.0, f32::MIN), "the tunable"), None);
        // The draw distance alone does not change the line.
        assert_eq!(
            route.line(
                &HazeFrame {
                    draw_distance: 1.0,
                    ..frame(0.0, f32::MIN)
                },
                "the tunable"
            ),
            None
        );
    }

    /// The times of the flicker tests, to 10 hours of play.
    const MOTION_TIMES: [f32; 6] = [0.0, 0.25, 1.0, 3600.0, 36_000.0, 36_000.5];

    /// The kind of a lamp's motion comes from its flags in the order of the Worldspaces fork: the
    /// slow pulse first, then the pulse, the slow flicker and the flicker. A fire's flag alone and
    /// the other flags give none.
    #[test]
    fn the_motion_takes_the_first_kind_of_the_forks_order() {
        let same = |flags: u32, kind: u32| {
            (0..200).all(|i| {
                let time = i as f32 * 0.037;
                lamp_motion(flags, 0.3, time, 1.0) == lamp_motion(kind, 0.3, time, 1.0)
            })
        };
        assert!(same(FLICKER | PULSE_SLOW, PULSE_SLOW));
        assert!(same(PULSE | PULSE_SLOW, PULSE_SLOW));
        assert!(same(FLICKER_SLOW | PULSE, PULSE));
        assert!(same(FLICKER | FLICKER_SLOW, FLICKER_SLOW));
        assert!(same(FLICKER | 0x10, FLICKER));
        // The four kinds differ.
        let kinds = [FLICKER, FLICKER_SLOW, PULSE, PULSE_SLOW];
        for (i, a) in kinds.iter().enumerate() {
            for b in &kinds[i + 1..] {
                assert!(!same(*a, *b), "{a:#x} and {b:#x} move alike");
            }
        }
        for flags in [0, 0x1, 0x2, 0x10, 0x10 | 0x1] {
            assert!(
                MOTION_TIMES.iter().all(|&time| lamp_motion(flags, 0.3, time, 1.0) == 1.0),
                "{flags:#x}"
            );
        }
    }

    /// The pulse goes there and back in 1 s (slow 2 s) between 1 and 1 - depth; the flicker stays
    /// between them and takes a new level 6 times a second (slow 3); depth 0 has no motion.
    #[test]
    fn the_motion_has_the_forks_timing_and_depth() {
        let pulse = |time: f32| lamp_motion(PULSE, 0.0, time, FLICKER_DEPTH);
        assert_eq!(pulse(0.0), 1.0);
        assert!((pulse(0.25) - 0.8).abs() < 1e-6, "{}", pulse(0.25));
        assert!((pulse(0.5) - 0.6).abs() < 1e-6, "{}", pulse(0.5));
        assert!((pulse(1.0) - 1.0).abs() < 1e-6, "{}", pulse(1.0));
        let slow = |time: f32| lamp_motion(PULSE_SLOW, 0.0, time, FLICKER_DEPTH);
        assert!((slow(0.5) - 0.8).abs() < 1e-6, "{}", slow(0.5));
        assert!((slow(1.0) - 0.6).abs() < 1e-6, "{}", slow(1.0));

        for flags in [FLICKER, FLICKER_SLOW] {
            for i in 0..10_000 {
                let light = lamp_motion(flags, 0.71, i as f32 * 0.0137, FLICKER_DEPTH);
                assert!((0.6 - 1e-6..=1.0).contains(&light), "{flags:#x} at {i}: {light}");
            }
        }

        // Between two levels the light goes in a line; it bends only where a new level starts.
        for (flags, steps) in [(FLICKER, 6), (FLICKER_SLOW, 3)] {
            let light = |time: f32| lamp_motion(flags, 0.0, time, 1.0);
            let half = 1.0 / 240.0;
            let bends: Vec<u32> = (1..=120u32)
                .filter(|&j| {
                    let time = j as f32 / 120.0;
                    (light(time - half) + light(time + half) - 2.0 * light(time)).abs() > 1e-4
                })
                .collect();
            let starts: Vec<u32> = (1..=steps).map(|k| k * 120 / steps).collect();
            assert_eq!(bends, starts, "{flags:#x}");
        }

        for flags in [FLICKER, FLICKER_SLOW, PULSE, PULSE_SLOW] {
            for time in MOTION_TIMES {
                assert_eq!(lamp_motion(flags, 0.42, time, 0.0), 1.0, "{flags:#x} at {time}");
            }
        }
    }

    /// The phase of a lamp is a number of its place: the same place gives the same phase, and the
    /// places of a town give phases across 0 to 1.
    #[test]
    fn the_phase_of_a_lamp_comes_from_its_place() {
        let place = |i: u32| [-20_000.0 + (i % 40) as f32 * 128.0, 50_000.0 + (i / 40) as f32 * 128.0, 300.0];
        assert_eq!(lamp_phase(place(7)).to_bits(), lamp_phase(place(7)).to_bits());
        let phases: Vec<f32> = (0..1000).map(|i| lamp_phase(place(i))).collect();
        assert!(phases.iter().all(|phase| (0.0..1.0).contains(phase)));
        let mut bits: Vec<u32> = phases.iter().map(|phase| phase.to_bits()).collect();
        bits.sort_unstable();
        bits.dedup();
        assert_eq!(bits.len(), 1000, "two places have one phase");
        let mean = phases.iter().sum::<f32>() / 1000.0;
        assert!((0.4..0.6).contains(&mean), "{mean}");
        // The list of the GPU takes it.
        let source = SourceLamp {
            position: place(7),
            radius: 256.0,
            color: [255, 200, 100],
            flags: FLICKER_SLOW,
            record: 0,
        };
        let gpu = gpu_lamps(&[source], &morrowind75testing(), FADED);
        assert_eq!(gpu[0].phase.to_bits(), lamp_phase(place(7)).to_bits());
    }

    /// The values of a frame take the time and the depth, and a frame with only a new time
    /// writes again.
    #[test]
    fn a_frame_with_a_new_time_writes_the_values() {
        let haze = HazeFrame {
            k: 0.5,
            draw_distance: 81_920.0,
            water_plane: -1.0,
        };
        let motion = MotionFrame {
            time: 13.25,
            depth: FLICKER_DEPTH,
        };
        let mut values = LampValues::default();
        assert!(values.take_frame(1.0, [0.0, 0.0, 1.0], haze, motion));
        assert_eq!(values.motion, [13.25, FLICKER_DEPTH, 0.0, 0.0]);
        assert!(!values.take_frame(1.0, [0.0, 0.0, 1.0], haze, motion));
        let later = MotionFrame { time: 13.27, ..motion };
        assert!(values.take_frame(1.0, [0.0, 0.0, 1.0], haze, later));
        assert_eq!(values.motion[0], 13.27);
        let none = MotionFrame { depth: 0.0, ..later };
        assert!(values.take_frame(1.0, [0.0, 0.0, 1.0], haze, none));
        assert_eq!(values.motion[1], 0.0);
    }

    /// The line of the lamps' flicker comes at the first frame and again only when the depth
    /// changes.
    #[test]
    fn the_flicker_line_comes_first_and_on_each_change() {
        let mut route = FlickerRoute::default();
        assert_eq!(
            route.line(0.4, "the tunable").as_deref(),
            Some("lamps' flicker: depth 0.4 (the tunable)")
        );
        assert_eq!(route.line(0.4, "the tunable"), None);
        assert_eq!(
            route.line(0.0, "MGE_XE_LAMP_FLICKER at the start").as_deref(),
            Some("lamps' flicker: depth 0 (MGE_XE_LAMP_FLICKER at the start)")
        );
    }

    /// The GPU's `lamp_motion` ([`LAMP_MOTION_WGSL`]) gives the light of the CPU's copy for each
    /// kind, 4 phases and times to 10 hours. The bound is the rounding of f32 at the time: the GPU
    /// may fuse a product and a sum, which rounds once in place of twice. A case whose flicker is
    /// within that rounding of the start of a new level is left out and counted.
    /// `cargo test -p mgeHost64 -- --ignored`.
    #[test]
    #[ignore = "needs a GPU"]
    fn the_gpu_and_the_cpu_give_one_motion() {
        #[repr(C)]
        #[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
        struct Case {
            flags: u32,
            phase: f32,
            time: f32,
            depth: f32,
        }
        let mut cases = Vec::new();
        for flags in [FLICKER, FLICKER_SLOW, PULSE, PULSE_SLOW, 0x10, 0] {
            for phase in [0.0, 0.123, 0.5, 0.987] {
                for time in MOTION_TIMES {
                    cases.push(Case {
                        flags,
                        phase,
                        time,
                        depth: FLICKER_DEPTH,
                    });
                }
            }
        }
        let code = format!(
            "{LAMP_MOTION_WGSL}
struct Case {{ flags: u32, phase: f32, time: f32, depth: f32 }}
@group(0) @binding(0) var<storage, read> cases: array<Case>;
@group(0) @binding(1) var<storage, read_write> lights: array<f32>;
@compute @workgroup_size(64) fn main(@builtin(global_invocation_id) id: vec3u) {{
    if id.x >= arrayLength(&cases) {{ return; }}
    let c = cases[id.x];
    lights[id.x] = lamp_motion(c.flags, c.phase, c.time, c.depth);
}}"
        );

        let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
        let module = device.counted_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("lamp motion test"),
            source: wgpu::ShaderSource::Wgsl(code.into()),
        });
        let pipeline = device.counted_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("lamp motion test"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let bytes = (cases.len() * 4) as u64;
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| {
            device.counted_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let input = buffer(
            "cases",
            (cases.len() * size_of::<Case>()) as u64,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let output = buffer("lights", bytes, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let readback = buffer("readback", bytes, wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        queue.write_buffer(&input, 0, bytemuck::cast_slice(&cases));
        let group = device.counted_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lamp motion test"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups((cases.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, bytes);
        queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).expect("the readback");
        let mapped = readback.slice(..).get_mapped_range().expect("the lights mapped");
        let gpu: Vec<f32> = bytemuck::cast_slice(&mapped[..]).to_vec();

        let mut largest = 0.0f32;
        for (case, gpu) in cases.iter().zip(&gpu) {
            let cpu = lamp_motion(case.flags, case.phase, case.time, case.depth);
            // The rounding of the motion's position at this time: it is near time * 6 + 17. The
            // light is continuous at the start of a level, so a shift of the position by the
            // rounding moves it by at most the depth times the rounding.
            let x = case.time * 6.0 + 17.0;
            let rounding = 4.0 * (f32::from_bits(x.to_bits() + 1) - x);
            let bound = case.depth * 2.0 * rounding + 1e-6;
            largest = largest.max((gpu - cpu).abs());
            assert!(
                (gpu - cpu).abs() <= bound,
                "flags {:#x}, phase {}, time {}: GPU {gpu}, CPU {cpu}, bound {bound}",
                case.flags,
                case.phase,
                case.time
            );
        }
        println!(
            "the GPU and the CPU agree on {} cases; the largest difference {largest}",
            cases.len()
        );
    }
}
