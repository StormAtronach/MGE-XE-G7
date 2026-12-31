//! The shadows of the game's own point lights (the tunable `point_lights.shadows`, off at the start):
//! walls, furniture and people stop their light. Below, a lamp is a point light of any object.
//!
//! The lamps that matter most to the camera get a cube of depths each. In a frame:
//!
//! 1. [`PointLightShadows::choose`], from the shade of the table's lights: which lamps have a cube, and
//!    how strong each shadow is. The pixel finds the cube in the direction of the light, which a
//!    point light does not use: x the cube plus 1 (0: no shadow), y how far the shadow has faded in.
//! 2. [`PointLightShadows::draw`], before the world: the cubes whose casters changed, in passes of their
//!    own that go to the GPU before the frame.
//!
//! A cube is drawn again only when a shape in the light of its lamp moves, comes or goes, or the
//! lamp moves ([`nirender_wgpu::Replay::lamp_casters`]). A lamp that gets a cube, that moves (a
//! carried torch) or that is close to the eye is drawn in the same frame. The other changes share
//! [`Inputs::per_frame`] cubes in a frame, the oldest first.
//!
//! Every number that is a choice of the look or of the cost is a tunable (`point_lights.shadows.*`).

use nirender_wgpu::objects::{Create, CreateView};
use nirender_wgpu::stamps::StampKind;
use nirender_wgpu::{Lamp, LightData, Replay, SceneView, TableCast, WorldLightSlot, WorldLightSlots, wgpu};
use std::rc::Rc;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// The faces in the order of the layers of a cube (+x, -x, +y, -y, +z, -z): the directions of the
/// face's right, its up and its middle, as a cube texture has them. `lamp_face` of the world shader
/// has the same rule. No cube texture: an array of them is not in what the renderer asks of a device.
const FACES: [[[f64; 3]; 3]; 6] = [
    [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
    [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
    [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
    [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
];

/// The rectangle of a face in the layer of its lamp (x, y, width, height), for faces of `size`
/// texels: three faces in a row, two rows. `lamp_corner` of the world shader has the same rule. A
/// lamp has one layer, so that its six faces are one pass: wgpu's work for a pass is most of the
/// processor time of these shadows.
fn face_area(face: usize, size: u32) -> [u32; 4] {
    let face = face as u32;
    [face % 3 * size, face / 3 * size, size, size]
}

/// The matrix from the world to the clip space of a face, with the layout of Direct3D.
fn face_matrix(face: usize, place: [f64; 3], near: f64, far: f64) -> [f64; 16] {
    let [right, up, ahead] = FACES[face];
    let scale = far / (far - near);
    let dot = |axis: [f64; 3]| (0..3).map(|i| axis[i] * place[i]).sum::<f64>();
    let mut m = [0.0; 16];
    for i in 0..3 {
        m[i * 4] = right[i];
        m[i * 4 + 1] = up[i];
        m[i * 4 + 2] = ahead[i] * scale;
        m[i * 4 + 3] = ahead[i];
    }
    m[12] = -dot(right);
    m[13] = -dot(up);
    m[14] = -dot(ahead) * scale - near * scale;
    m[15] = -dot(ahead);
    m
}

/// Puts the shade of each lamp into its light, for `lamp_open` of the world shader. A light keeps no
/// shade from the frame before. `below`: what is under the lamp covers its light too.
pub fn put_shades(lights: &mut [LightData], world: &WorldLightSlots, on: bool, below: bool) {
    for light in &world.slots {
        let mut shade = if on { light.shade } else { Default::default() };
        if !below {
            shade.bottom = 0;
        }
        if let Some(light) = lights.get_mut(light.slot as usize).filter(|light| light.position[3] == 1.0) {
            // Whole numbers below 2^24 are exact in a float. The size alone is no shade.
            let word = u32::from_le_bytes([shade.top, shade.bottom, shade.size, 0]);
            light.direction[2] = if word & 0xFFFF == 0 { 0.0 } else { word as f32 };
        }
    }
}

/// How far a lamp moves before it counts as moved. The place of a light is a 32-bit number from the
/// camera, so a camera that moves changes the last digits of the place of each lamp.
const MOVED: f64 = 0.01;

/// The distance between two places.
fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// Whether the cube of `lamp`, last drawn with the casters `drawn` and the lamp at `place`, is drawn
/// again: [`None`] when nothing changed, else whether it has to be in this frame. The cube of a lamp
/// that moved is wrong at once: a wall near the lamp puts a shadow on itself.
fn due_now(drawn: u64, place: [f64; 3], stamp: u64, lamp: &Lamp, eye: [f64; 3], close: f32) -> Option<bool> {
    let moved = distance(place, lamp.place) > MOVED;
    (moved || drawn != stamp).then(|| moved || distance(lamp.place, eye) <= close as f64)
}

/// The values of the tunables for a frame.
#[derive(Clone, Copy, Debug)]
pub struct Inputs {
    /// The cubes drawn again in a frame for casters that moved, of the lamps that are not close.
    pub per_frame: usize,
    /// A lamp within this distance of the eye is drawn again at each change, beside `per_frame`.
    pub close: f32,
    /// The seconds in which a shadow comes and goes when its lamp takes or loses a cube.
    pub fade: f32,
    /// A lamp that has a cube keeps it until another one matters this many times more.
    pub keep: f32,
    /// The near plane of a face, in world units: what is nearer to the lamp casts nothing.
    pub near: f32,
    /// The classes that cast.
    pub classes: u32,
}

/// A cube and the lamp that has it.
#[derive(Clone, Copy, Debug)]
struct Cube {
    /// The index of the light in the table.
    slot: u32,
    lamp: Lamp,
    /// How far the shadow is faded in.
    weight: f32,
    /// The lamp is among the chosen ones of this frame. Without it the shadow fades out.
    wanted: bool,
    /// The casters and the place of the last drawing, and its frame.
    drawn: Option<(u64, [f64; 3], u32)>,
}

pub struct PointLightShadows {
    cubes: Vec<Option<Cube>>,
    /// The texels across a face.
    size: u32,
    /// The near plane that the cubes were drawn with.
    near: Option<f32>,
    map: wgpu::Texture,
    pub map_view: Rc<wgpu::TextureView>,
    cast: wgpu::Texture,
    cast_view: wgpu::TextureView,
    /// The frame of the last choice: a second shade of the table in a frame takes the same one.
    chosen: Option<u32>,
    /// The cubes drawn since the last line of the log, their casters, and the frames.
    sums: (u32, u64, u32),
}

/// A light of the world that can have a cube.
#[derive(Clone, Copy, Debug)]
struct Candidate {
    slot: u32,
    lamp: Lamp,
    score: f32,
}

/// The lamps for `most` cubes: the best by score, where a lamp that has one counts `keep` times.
fn best(mut candidates: Vec<Candidate>, most: usize, keep: f32, has: impl Fn(u32) -> bool) -> Vec<Candidate> {
    for candidate in &mut candidates {
        if has(candidate.slot) {
            candidate.score *= keep;
        }
    }
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.slot.cmp(&b.slot)));
    candidates.truncate(most);
    candidates
}

/// How much a lamp matters: how large its light is as the camera sees it, times its brightness.
/// 1 or more times the brightness: the camera is in the light.
fn score(light: &LightData, reach: f32, distance: f32) -> f32 {
    let brightness = light.diffuse[0].max(light.diffuse[1]).max(light.diffuse[2]);
    brightness * reach / distance.max(reach * 0.25)
}

impl PointLightShadows {
    /// True when the maps are for `lamps` lamps with faces of `size` texels.
    pub fn fits(&self, lamps: usize, size: u32) -> bool {
        self.cubes.len() == lamps && self.size == size
    }

    pub fn new(device: &wgpu::Device, lamps: usize, size: u32) -> PointLightShadows {
        let texture = |label, usage, layers| {
            device.counted_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 3 * size,
                    height: 2 * size,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        // A pass cannot write a texture that the frame's group reads, so a cube is drawn into
        // `cast` and copied, as the sun's shadow map is.
        let map = texture(
            "point light shadows",
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            lamps as u32,
        );
        let cast = texture(
            "point light shadow cast",
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            1,
        );
        let map_view = Rc::new(map.counted_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        }));
        let cast_view = cast.counted_view(&Default::default());
        println!("point light shadows: on, {lamps} lamps with 6 faces of {size} texels");
        PointLightShadows {
            cubes: vec![None; lamps],
            size,
            near: None,
            map,
            map_view,
            cast,
            cast_view,
            chosen: None,
            sums: (0, 0, 0),
        }
    }

    /// Chooses the lamps of the frame, and writes the cube of each into its light. `lights` are
    /// the table's after the extension's shade.
    pub fn choose(
        &mut self,
        frame: u32,
        seconds: f32,
        eye: [f64; 3],
        lights: &mut [LightData],
        world: &WorldLightSlots,
        inputs: &Inputs,
    ) {
        if self.chosen != Some(frame) {
            self.chosen = Some(frame);
            if self.near.replace(inputs.near) != Some(inputs.near) {
                self.cubes.iter_mut().flatten().for_each(|cube| cube.drawn = None);
            }
            let candidates = world
                .slots
                .iter()
                .filter_map(|&WorldLightSlot { slot, owner, .. }| {
                    let light = lights.get(slot as usize)?;
                    // A light with no end is not in the clusters of the world.
                    if light.position[3] != 1.0 || light.cone[3] <= 0.0 {
                        return None;
                    }
                    let place: [f64; 3] = core::array::from_fn(|i| light.position[i] as f64 + world.origin[i]);
                    let reach = 1.0 / light.cone[3];
                    let score = score(light, reach, distance(place, eye) as f32);
                    let lamp = Lamp { place, reach, owner };
                    (score > 0.0 && reach > 2.0 * inputs.near).then_some(Candidate { slot, lamp, score })
                })
                .collect();
            self.take(candidates, seconds, inputs);
        }
        for (index, cube) in self.cubes.iter().enumerate() {
            let Some(cube) = cube else { continue };
            if let Some(light) = lights.get_mut(cube.slot as usize) {
                light.direction[0] = (index + 1) as f32;
                light.direction[1] = cube.weight;
            }
        }
    }

    /// Gives the cubes to the best of `candidates`, and moves the fades on.
    fn take(&mut self, candidates: Vec<Candidate>, seconds: f32, inputs: &Inputs) {
        let step = (seconds / inputs.fade.max(1e-3)).clamp(0.0, 1.0);
        // At an arrival no shadow fades in: the cell is there with its shadows at once.
        let arrival = !self
            .cubes
            .iter()
            .flatten()
            .any(|cube| candidates.iter().any(|c| c.slot == cube.slot));
        // A lamp that went out takes its shadow with it.
        for cube in &mut self.cubes {
            if cube.is_some_and(|cube| !candidates.iter().any(|c| c.slot == cube.slot)) {
                *cube = None;
            }
        }
        let cubes = &self.cubes;
        let best = best(candidates, cubes.len(), inputs.keep, |slot| {
            cubes.iter().flatten().any(|cube| cube.slot == slot && cube.wanted)
        });
        for cube in self.cubes.iter_mut().flatten() {
            cube.wanted = false;
        }
        for c in &best {
            if let Some(cube) = self.cubes.iter_mut().flatten().find(|cube| cube.slot == c.slot) {
                cube.wanted = true;
                cube.lamp = c.lamp;
            }
        }
        for place in &mut self.cubes {
            if let Some(cube) = place {
                cube.weight = (cube.weight + if cube.wanted { step } else { -step }).clamp(0.0, 1.0);
                if !cube.wanted && cube.weight <= 0.0 {
                    *place = None;
                }
            }
        }
        // A lamp with no free cube waits until one has faded out.
        for c in &best {
            if self.cubes.iter().flatten().any(|cube| cube.slot == c.slot) {
                continue;
            }
            let Some(free) = self.cubes.iter_mut().find(|cube| cube.is_none()) else {
                break;
            };
            *free = Some(Cube {
                slot: c.slot,
                lamp: c.lamp,
                weight: if arrival { 1.0 } else { 0.0 },
                wanted: true,
                drawn: None,
            });
        }
    }

    /// Draws the cubes whose casters changed.
    pub fn draw(&mut self, scene: &SceneView, replay: &mut dyn Replay, frame: u32, inputs: &Inputs) {
        let held: Vec<(usize, Lamp)> = self
            .cubes
            .iter()
            .enumerate()
            .filter_map(|(i, cube)| cube.map(|cube| (i, cube.lamp)))
            .collect();
        let lamps: Vec<Lamp> = held.iter().map(|&(_, lamp)| lamp).collect();
        let stamps = replay.lamp_casters(&lamps, inputs.classes);
        // The cubes to draw: first those that cannot wait, then the oldest.
        let mut due: Vec<(bool, u32, usize, u64)> = Vec::new();
        for (&(index, lamp), &stamp) in held.iter().zip(&stamps) {
            match self.cubes[index].and_then(|cube| cube.drawn) {
                None => due.push((false, 0, index, stamp)),
                Some((drawn, place, at)) => {
                    if let Some(now) = due_now(drawn, place, stamp, &lamp, scene.eye, inputs.close) {
                        due.push((!now, at, index, stamp));
                    }
                }
            }
        }
        due.sort_unstable();
        let at_once = due.iter().filter(|d| !d.0).count();
        due.truncate(at_once + inputs.per_frame);
        self.sums.2 += 1;
        if !due.is_empty() {
            let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("point light shadows"),
            });
            let at = scene
                .commands
                .stamps()
                .begin(&mut encoder, "point light shadows", StampKind::Before);
            for &(_, _, index, stamp) in &due {
                let Some(lamp) = self.cubes[index].map(|cube| cube.lamp) else {
                    continue;
                };
                let count = self.draw_cube(&mut encoder, scene, replay, index, &lamp, inputs);
                self.sums.1 += count.casters as u64;
                if let Some(cube) = self.cubes[index].as_mut().filter(|_| !count.no_slot) {
                    cube.drawn = Some((stamp, lamp.place, frame));
                }
                self.sums.0 += 1;
            }
            scene.commands.stamps().end(&mut encoder, at);
            scene.commands.defer(encoder.finish());
        }
        if self.sums.2 >= 600 {
            let (cubes, casters, frames) = std::mem::take(&mut self.sums);
            println!(
                "point light shadows: {} lamps, {:.2} cubes drawn in a frame, {:.0} casters in a cube",
                held.len(),
                cubes as f64 / frames as f64,
                casters as f64 / cubes.max(1) as f64
            );
        }
    }

    /// Draws the six faces of the cube `index` in one pass.
    fn draw_cube(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &SceneView,
        replay: &mut dyn Replay,
        index: usize,
        lamp: &Lamp,
        inputs: &Inputs,
    ) -> nirender_wgpu::CastCount {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("point light shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.cast_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        let faces: [_; 6] = core::array::from_fn(|face| {
            let cast = TableCast {
                view_projection: face_matrix(face, lamp.place, inputs.near as f64, lamp.reach as f64),
                depth_format: FORMAT,
                unclipped_depth: false,
                toward_sun: 0.0,
                // The bias is the receiver's, in the shader.
                depth_bias: wgpu::DepthBiasState::default(),
                classes: inputs.classes,
                eye: scene.eye,
                actor_distance: f32::MAX,
                cascade: 100 + (index * 6 + face) as u32,
                lamp: Some(*lamp),
            };
            (cast, face_area(face, self.size))
        });
        let count = replay.cast_table_views(&mut pass, &faces);
        drop(pass);
        encoder.copy_texture_to_texture(
            self.cast.as_image_copy(),
            wgpu::TexelCopyTextureInfo {
                texture: &self.map,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: index as u32,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: 3 * self.size,
                height: 2 * self.size,
                depth_or_array_layers: 1,
            },
        );
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shade_goes_into_a_point_light_only() {
        let mut lights: Vec<LightData> = vec![bytemuck::Zeroable::zeroed(); 3];
        lights[0].position[3] = 1.0;
        lights[1].position[3] = 2.0;
        lights[2].position[3] = 1.0;
        lights.iter_mut().for_each(|light| light.direction[2] = 0.5);
        let shade = |top, bottom, size| nirender_wgpu::LampShade { top, bottom, size };
        let of = |slot, shade| WorldLightSlot { slot, owner: 0, shade };
        let world = WorldLightSlots {
            origin: [0.0; 3],
            slots: vec![
                of(0, shade(180, 177, 255)),
                of(1, shade(1, 1, 1)),
                of(2, shade(0, 0, 9)),
                of(7, shade(1, 1, 1)),
            ],
        };
        put_shades(&mut lights, &world, true, true);
        let word = lights[0].direction[2] as u32;
        assert_eq!((word & 255, (word >> 8) & 255, word >> 16), (180, 177, 255));
        assert_eq!((lights[1].direction[2], lights[2].direction[2]), (0.5, 0.0));
        put_shades(&mut lights, &world, true, false);
        assert_eq!(lights[0].direction[2] as u32, 180 + (255 << 16));
        put_shades(&mut lights, &world, false, true);
        assert_eq!(lights[0].direction[2], 0.0);
    }

    fn clip(m: &[f64; 16], p: [f64; 3]) -> [f64; 4] {
        core::array::from_fn(|j| p[0] * m[j] + p[1] * m[4 + j] + p[2] * m[8 + j] + m[12 + j])
    }

    /// The face and the place in it (0 to 1, down) of a direction, by the rule of a cube texture
    /// (the table of the WebGPU, Vulkan and Direct3D specifications), as `lamp_face` of the shader.
    fn cube_place(r: [f64; 3]) -> (usize, f64, f64) {
        let a = r.map(f64::abs);
        let (face, s, t, m) = if a[0] >= a[1] && a[0] >= a[2] {
            if r[0] > 0.0 {
                (0, -r[2], -r[1], a[0])
            } else {
                (1, r[2], -r[1], a[0])
            }
        } else if a[1] >= a[2] {
            if r[1] > 0.0 {
                (2, r[0], r[2], a[1])
            } else {
                (3, r[0], -r[2], a[1])
            }
        } else if r[2] > 0.0 {
            (4, r[0], -r[1], a[2])
        } else {
            (5, -r[0], -r[1], a[2])
        };
        (face, (s / m + 1.0) / 2.0, (t / m + 1.0) / 2.0)
    }

    /// A point goes to the texel where the shader looks for it, on each face.
    #[test]
    fn a_face_draws_where_the_cube_reads() {
        let place = [1000.0, -2000.0, 300.0];
        for r in [
            [50.0, 20.0, -10.0],
            [-50.0, 20.0, -10.0],
            [12.0, 60.0, 25.0],
            [12.0, -60.0, 25.0],
            [-8.0, 14.0, 90.0],
            [-8.0, 14.0, -90.0],
        ] {
            let (face, u, v) = cube_place(r);
            let c = clip(
                &face_matrix(face, place, 4.0, 500.0),
                core::array::from_fn(|i| place[i] + r[i]),
            );
            let (x, y) = (c[0] / c[3], c[1] / c[3]);
            assert!((x * 0.5 + 0.5 - u).abs() < 1e-9, "face {face}: {x} for u {u}");
            assert!((0.5 - y * 0.5 - v).abs() < 1e-9, "face {face}: {y} for v {v}");
        }
    }

    /// The faces fill the layer of a lamp and none covers another one.
    #[test]
    fn the_faces_fill_the_layer() {
        let mut texels = vec![0; 3 * 2 * 16];
        for face in 0..6 {
            let [x, y, width, height] = face_area(face, 4);
            for row in y..y + height {
                for column in x..x + width {
                    texels[(row * 12 + column) as usize] += 1;
                }
            }
        }
        assert!(texels.iter().all(|&n| n == 1));
        assert_eq!((face_area(2, 4), face_area(4, 4)), ([8, 0, 4, 4], [4, 4, 4, 4]));
    }

    /// The depth is 0 at the near plane and 1 at the end of the light.
    #[test]
    fn the_depth_goes_from_the_near_plane_to_the_reach() {
        let m = face_matrix(4, [0.0; 3], 4.0, 500.0);
        for (z, depth) in [(4.0, 0.0), (500.0, 1.0)] {
            let c = clip(&m, [0.0, 0.0, z]);
            assert!((c[2] / c[3] - depth).abs() < 1e-9);
        }
    }

    fn candidate(slot: u32, score: f32) -> Candidate {
        Candidate {
            slot,
            lamp: Lamp {
                place: [0.0; 3],
                reach: 100.0,
                owner: 0,
            },
            score,
        }
    }

    /// A lamp keeps its cube against one that matters only a little more.
    #[test]
    fn a_lamp_keeps_its_cube() {
        let many = |last: f32| {
            let mut list: Vec<_> = (0..16).map(|slot| candidate(slot, 1.0)).collect();
            list.push(candidate(99, last));
            best(list, 16, 1.25, |slot| slot != 99)
        };
        assert!(many(1.1).iter().all(|c| c.slot != 99));
        assert!(many(1.5).iter().any(|c| c.slot == 99));
        assert_eq!(many(1.5).len(), 16);
    }

    /// The rounding of a place is no move, a lamp that moves cannot wait, and the casters can only
    /// where the lamp is far from the eye.
    #[test]
    fn a_moved_lamp_is_drawn_at_once() {
        let eye = [-9000.0, 0.0, 0.0];
        let lamp = |x: f64| Lamp {
            place: [x, 0.0, 0.0],
            ..candidate(0, 1.0).lamp
        };
        let due = |stamp, x, close| due_now(7, [0.0; 3], stamp, &lamp(x), eye, close);
        assert_eq!(due(7, 0.0005, 0.0), None);
        assert_eq!(due(7, 0.5, 0.0), Some(true));
        assert_eq!(due(8, 0.0, 512.0), Some(false));
        assert_eq!(due(8, 0.0, 9500.0), Some(true));
    }
}
