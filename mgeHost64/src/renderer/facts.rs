//! The rules for the facts of the world (W341 step C). Each rule is written once, here, and its
//! name says which reader it is for where two readers have different rules.
//!
//! These are pure functions, and what they make is not kept after the call of the extension that
//! made it. A reader calls them where it reads the values: with the environment record and the
//! [`DistantFacts`] of that moment, and with the scene of its own call. So two calls in one frame
//! can get different values. A second world scene in a frame brings a new record and no new
//! `frame`. A view of its own can come before the `frame` of its frame, and then has the newest
//! record with the [`DistantFacts`] of the last `frame`. The light with the multipliers of the
//! weather takes the light for each pixel of that moment too, and never the one that `frame` stored.
//!
//! There is no shared default for a frame without a record. A rule for one reader can have that
//! reader's value, as the far fog of a view has. Else the value is missing, and each reader has
//! its own.

use nirender_wgpu::SceneView;

use super::{DistantFacts, Environment, PerPixel, SceneLight};

/// The facts of an environment record that need no scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FrameFacts {
    /// The fog colour of the weather, as the record has it in each place: for the post chain and
    /// the sky. The other rules are [`ViewFacts::view_far_fog`] and [`ViewFacts::water_far_fog`].
    pub record_far_fog: [f32; 3],
    /// Flag 1 of the record alone, for the post chain. The other rule is
    /// [`ViewFacts::view_exponential_fog`].
    pub record_exponential_fog: bool,
    pub sun_pos: [f32; 3],
    pub sun_vis: f32,
    pub nice_weather: f32,
    pub night: f32,
    pub precipitation: f32,
    pub has_water: bool,
    /// [`Environment::surface_level`], also in a cell without water.
    pub water_level: f32,
    pub under_water: bool,
    pub time: f32,
}

impl FrameFacts {
    pub fn of(environment: &Environment) -> FrameFacts {
        FrameFacts {
            record_far_fog: environment.fog_col_far,
            record_exponential_fog: environment.flags & 1 != 0,
            sun_pos: environment.sun_pos,
            sun_vis: environment.sun_vis,
            nice_weather: environment.nice_weather,
            night: environment.night,
            precipitation: environment.precipitation,
            has_water: environment.has_water != 0,
            water_level: environment.surface_level(),
            under_water: environment.flags & 2 != 0,
            time: environment.time,
        }
    }
}

/// The facts of a call that need its scene. Without a record, a value that needs one is [`None`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ViewFacts {
    pub eye: [f32; 3],
    /// The fog colour of the game, which MGE XE changes for the scattering. The grass takes all
    /// four values.
    pub near_fog: [f32; 4],
    /// The far fog colour of a view of the land ([`view_far_fog`]).
    pub view_far_fog: [f32; 4],
    /// The exponential fog of a view of the land ([`view_exponential_fog`]).
    pub view_exponential_fog: bool,
    /// The far fog colour of the water ([`water_far_fog`]).
    pub water_far_fog: Option<[f32; 3]>,
    pub fog: Option<FogRanges>,
    /// The sun colour without the multiplier of the weather, for the post chain and the water in
    /// a plain interior. The other rules are those of [`LightFacts`].
    pub sun_raw: [f32; 3],
    /// The ambient light without the multiplier of the weather, for the post chain.
    pub ambient_raw: [f32; 3],
}

impl ViewFacts {
    pub fn of(scene: &SceneView, environment: Option<&Environment>, distant: DistantFacts) -> ViewFacts {
        let near_fog = scene.fog_color;
        ViewFacts {
            eye: scene.eye.map(|v| v as f32),
            near_fog,
            view_far_fog: view_far_fog(environment, scene.like_exterior, near_fog),
            view_exponential_fog: view_exponential_fog(environment, distant),
            water_far_fog: environment.map(|e| water_far_fog(e, scene.like_exterior, near_fog)),
            fog: environment.map(|e| FogRanges::of_scene(scene, e, distant)),
            sun_raw: scene.sun_color,
            ambient_raw: SceneLight::of(scene).ambient(1.0),
        }
    }
}

/// The far fog colour of a view of the land: that of the weather, with an alpha of 1, in a scene
/// like an exterior. In a plain interior, and without a record, it is the near fog colour.
fn view_far_fog(environment: Option<&Environment>, scene_like_exterior: bool, near_fog: [f32; 4]) -> [f32; 4] {
    match environment {
        Some(e) if scene_like_exterior => {
            let [red, green, blue] = e.fog_col_far;
            [red, green, blue, 1.0]
        }
        _ => near_fog,
    }
}

/// The exponential fog of a view of the land: flag 1, above the water (no flag 2), in a frame in
/// a place like an exterior. A plain interior cell has the linear fog of the game on the statics
/// (`StaticInteriorVS`), not the exponential curve. Without a record the fog is linear.
fn view_exponential_fog(environment: Option<&Environment>, distant: DistantFacts) -> bool {
    environment.is_some_and(|e| e.flags & 1 != 0 && e.flags & 2 == 0) && distant.like_exterior
}

/// The far fog colour of the water: that of the weather in a scene like an exterior. In a plain
/// interior it is the near fog colour, the colour of the horizon of the game.
fn water_far_fog(environment: &Environment, scene_like_exterior: bool, near_fog: [f32; 4]) -> [f32; 3] {
    if scene_like_exterior {
        environment.fog_col_far
    } else {
        let [red, green, blue, _] = near_fog;
        [red, green, blue]
    }
}

/// The light of a call with the multipliers of the weather ([`weather_multipliers`]). With a sun
/// direction, the two suns are equal, but they are two rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LightFacts {
    /// The sun colour of a view of the land and of the clouds in the sky. Without a sun
    /// direction it is 0.
    pub land_sun: [f32; 3],
    /// The sun colour of the grass, and of the water in a scene like an exterior, also without a
    /// sun direction.
    pub grass_sun: [f32; 3],
    /// The ambient light of a view of the land, the clouds and the grass.
    pub lit_ambient: [f32; 3],
}

impl LightFacts {
    /// `per_pixel` is the light for each pixel at the call of the reader.
    pub fn of(light: &SceneLight, per_pixel: Option<PerPixel>) -> LightFacts {
        let (sun_mult, ambient_mult) = weather_multipliers(per_pixel);
        let (land_sun, lit_ambient) = light.land(sun_mult, ambient_mult);
        LightFacts {
            land_sun,
            grass_sun: light.sun_color.map(|c| c * sun_mult),
            lit_ambient,
        }
    }
}

/// The weather's multipliers of the sun and the ambient light: those of the light for each pixel
/// while it is on in the cell, else 1 and 1. Direct3D 9 puts them into SunCol and SunAmb only
/// `if (isPPLActive)` (`DistantLand::setupCommonEffect`).
fn weather_multipliers(per_pixel: Option<PerPixel>) -> (f32, f32) {
    per_pixel.map_or((1.0, 1.0), |p| (p.sun, p.ambient))
}

/// The scattering of a view of the land, and of the water that reads the view: flag 8 of the
/// record, in a scene like an exterior. The flag says that distant land, the scattering and a
/// place like an exterior are on in the game. This does not need distant land in the frame. The
/// other rule is [`sky_scattering`].
pub(super) fn view_scattering(environment: &Environment, scene_like_exterior: bool) -> bool {
    environment.flags & 8 != 0 && scene_like_exterior
}

/// The scattering of the sky, which is also the rule for the sky of MGE XE: flag 8 of the record,
/// in a frame with distant land, with its terrain on the GPU, in a place like an exterior
/// (`renderStage0` of the Direct3D 9 path). The other rule is [`view_scattering`].
pub(super) fn sky_scattering(environment: &Environment, distant: DistantFacts) -> bool {
    environment.flags & 8 != 0 && distant.distant() && distant.like_exterior
}

/// The numbers that the scattering takes from a record. A reader makes them only after its own
/// test ([`view_scattering`] or [`sky_scattering`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ScatteringNumbers {
    /// The sky colour with the far scatter colour in it.
    pub sky: [f32; 3],
    /// The three values of the height of the sun.
    pub altitude: [f32; 3],
}

impl ScatteringNumbers {
    pub fn of(environment: &Environment) -> ScatteringNumbers {
        let sky_col = environment.sky_col;
        let far = environment.sky_scatter_far;
        let sun_height = environment.sun_pos[2];
        let altitude = (1.0 + sun_height).powi(10);
        ScatteringNumbers {
            sky: core::array::from_fn(|i| sky_col[i] + (far[i] - sky_col[i]) * far[3]),
            altitude: [
                2.8 + 4.3 / altitude.max(1e-6),
                (1.0 - (-1.9 * altitude).exp2()).clamp(0.0, 1.0),
                (-4.0 * sun_height).exp().clamp(0.0, 1.0) * altitude.clamp(0.0, 1.0),
            ],
        }
    }
}

/// The fog distances of a call.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FogRanges {
    pub start: f32,
    pub end: f32,
    pub exp_start: f32,
    pub exp_divisor: f32,
    pub near_start: f32,
    pub near_end: f32,
}

impl FogRanges {
    /// The fog distances of the call of `scene` ([`FogRanges::of`]).
    fn of_scene(scene: &SceneView, environment: &Environment, distant: DistantFacts) -> FogRanges {
        let game_fog = scene.fog_on.then_some((scene.fog_start, scene.fog_end));
        FogRanges::of(distant, environment, game_fog)
    }

    /// The fog distances of distant land in a cell with distant land, else the fog of the game,
    /// as `DistantLand::adjustFog` of the Direct3D 9 path has them (its condition is distant land
    /// on and a distant cell). The environment always has those of distant land. This holds for
    /// the water too: with distant water and no distant land its fog is the game's.
    ///
    /// `game_fog` is the start and the end of the game's fog in the scene of the call, or
    /// [`None`] with that fog off.
    fn of(distant: DistantFacts, environment: &Environment, game_fog: Option<(f32, f32)>) -> FogRanges {
        if distant.on && distant.cell {
            return FogRanges {
                start: environment.fog_start,
                end: environment.fog_end,
                exp_start: environment.fog_exp_start,
                exp_divisor: environment.fog_exp_divisor,
                near_start: environment.fog_near_start,
                near_end: environment.fog_near_end,
            };
        }
        // The game's fog off: its start and end are 0, full fog in these formulas. Distances
        // that no pixel reaches give no fog.
        let (start, end) = game_fog.unwrap_or((1.0e9, 2.0e9));
        let exp_start = start / 4.4;
        FogRanges {
            start,
            end,
            exp_start,
            exp_divisor: (end - exp_start) / 4.4,
            near_start: start,
            near_end: end,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The numbers are binary fractions or whole numbers, so the checks are exact.

    /// A record with another value in each field that the facts read.
    fn record() -> Environment {
        Environment {
            version: Environment::VERSION,
            fog_start: 100.0,
            fog_end: 200.0,
            fog_exp_start: 300.0,
            fog_exp_divisor: 400.0,
            fog_near_start: 500.0,
            fog_near_end: 600.0,
            nice_weather: 0.5,
            sun_pos: [0.5, 0.25, 0.75],
            fog_col_far: [0.125, 0.25, 0.375],
            time: 10.0,
            water_level: 32.0,
            sun_vis: 0.625,
            has_water: 1,
            precipitation: 1.5,
            night: 0.875,
            water_plane: 64.0,
            ..bytemuck::Zeroable::zeroed()
        }
    }

    const FOG_OF_THE_RECORD: FogRanges = FogRanges {
        start: 100.0,
        end: 200.0,
        exp_start: 300.0,
        exp_divisor: 400.0,
        near_start: 500.0,
        near_end: 600.0,
    };

    fn distant(on: bool, cell: bool) -> DistantFacts {
        DistantFacts {
            on,
            cell,
            terrain: true,
            like_exterior: true,
        }
    }

    /// Each fact has its own field of the record, and flags 1 and 2 are two facts: the exponential
    /// fog of the record stays on under water.
    #[test]
    fn the_facts_of_a_frame_are_the_values_of_the_record() {
        for (flags, record_exponential_fog, under_water) in
            [(0, false, false), (1, true, false), (2, false, true), (1 | 2, true, true)]
        {
            let expected = FrameFacts {
                record_far_fog: [0.125, 0.25, 0.375],
                record_exponential_fog,
                sun_pos: [0.5, 0.25, 0.75],
                sun_vis: 0.625,
                nice_weather: 0.5,
                night: 0.875,
                precipitation: 1.5,
                has_water: true,
                water_level: 64.0,
                under_water,
                time: 10.0,
            };
            assert_eq!(FrameFacts::of(&Environment { flags, ..record() }), expected, "flags {flags}");
        }
    }

    /// The level of the water is that of [`Environment::surface_level`]: the water plane, but the
    /// top of the volume that the camera is in (flag 16), and the cell's level without water.
    #[test]
    fn the_water_level_is_the_surface_of_the_record() {
        for (flags, has_water, level) in [(0, 1, 64.0), (16, 1, 32.0), (0, 0, 32.0)] {
            let facts = FrameFacts::of(&Environment {
                flags,
                has_water,
                ..record()
            });
            assert_eq!(
                (facts.has_water, facts.water_level),
                (has_water != 0, level),
                "flags {flags}, water {has_water}"
            );
        }
    }

    /// The near fog colour of the tests. Its alpha is not 1, and none of its values is one of the
    /// far fog colour of [`record`].
    const NEAR_FOG: [f32; 4] = [0.5, 0.625, 0.75, 0.25];

    /// The far fog of a view is the record's, with an alpha of 1, only in a scene like an
    /// exterior. In a plain interior, and without a record, it is all four near values.
    #[test]
    fn the_far_fog_of_a_view_is_the_records_in_a_scene_like_an_exterior() {
        let record = record();
        for (environment, like_exterior, expected) in [
            (Some(&record), true, [0.125, 0.25, 0.375, 1.0]),
            (Some(&record), false, NEAR_FOG),
            (None, true, NEAR_FOG),
            (None, false, NEAR_FOG),
        ] {
            assert_eq!(
                view_far_fog(environment, like_exterior, NEAR_FOG),
                expected,
                "a record: {}, like an exterior: {like_exterior}",
                environment.is_some()
            );
        }
    }

    /// The far fog of the water is the record's in a scene like an exterior, else the first three
    /// near values.
    #[test]
    fn the_far_fog_of_the_water_is_the_records_in_a_scene_like_an_exterior() {
        for (like_exterior, expected) in [(true, [0.125, 0.25, 0.375]), (false, [0.5, 0.625, 0.75])] {
            assert_eq!(
                water_far_fog(&record(), like_exterior, NEAR_FOG),
                expected,
                "like an exterior: {like_exterior}"
            );
        }
    }

    /// A view has the exponential fog with flag 1 and without flag 2, in a frame like an exterior.
    /// The other flags, distant land and its cell do not count, and without a record the fog is
    /// linear.
    #[test]
    fn the_exponential_fog_of_a_view_needs_flag_1_above_the_water_in_a_frame_like_an_exterior() {
        let records = [
            (0, false),
            (1, true),
            (2, false),
            (1 | 2, false),
            (1 | 8 | 16, true),
            (2 | 8 | 16, false),
        ];
        for like_exterior in [true, false] {
            for (on, cell) in [(false, false), (false, true), (true, false), (true, true)] {
                let facts = DistantFacts {
                    like_exterior,
                    ..distant(on, cell)
                };
                let case = format!("frame {like_exterior}, distant land on: {on}, a cell with it: {cell}");
                assert!(!view_exponential_fog(None, facts), "{case}: without a record");
                for (flags, above_water_with_flag_1) in records {
                    assert_eq!(
                        view_exponential_fog(Some(&Environment { flags, ..record() }), facts),
                        above_water_with_flag_1 && like_exterior,
                        "{case}, flags {flags}"
                    );
                }
            }
        }
    }

    /// A light for each pixel with the multipliers 2 and 1/2, and an end of the point lights that
    /// is neither of them.
    const PER_PIXEL: PerPixel = PerPixel {
        sun: 2.0,
        ambient: 0.5,
        fade: 1.75,
        original: false,
        bright: false,
    };

    /// The multipliers are the two numbers of the light for each pixel, and 1 and 1 without it.
    /// Its other values do not count.
    #[test]
    fn the_multipliers_are_one_without_the_light_for_each_pixel() {
        assert_eq!(weather_multipliers(None), (1.0, 1.0));
        for original in [false, true] {
            assert_eq!(
                weather_multipliers(Some(PerPixel { original, ..PER_PIXEL })),
                (2.0, 0.5),
                "original lights: {original}"
            );
        }
    }

    /// Without a sun direction, the sun of the land is 0, and the sun of the grass stays. The
    /// ambient light is the sum of both parts in each case. Each has its own multiplier.
    #[test]
    fn only_the_land_needs_a_sun_direction_for_its_sun() {
        let raw_sun = [0.75, 0.625, 0.5];
        for (per_pixel, sun, lit_ambient) in [
            (Some(PER_PIXEL), [1.5, 1.25, 1.0], [0.25, 0.3125, 0.5]),
            (None, raw_sun, [0.5, 0.625, 1.0]),
        ] {
            for (sun_direction, land_sun) in [(None, [0.0; 3]), (Some([0.0, 0.6, -0.8]), sun)] {
                let light = SceneLight {
                    sun_direction,
                    sun_color: raw_sun,
                    sun_ambient: [0.25, 0.375, 0.5],
                    ambient: [0.25, 0.25, 0.5],
                };
                assert_eq!(
                    LightFacts::of(&light, per_pixel),
                    LightFacts {
                        land_sun,
                        grass_sun: sun,
                        lit_ambient,
                    },
                    "per-pixel light: {}, direction {sun_direction:?}",
                    per_pixel.is_some()
                );
            }
        }
    }

    /// The two answers have one common input, flag 8. The scene decides the one of the view. The
    /// frame's distant land, its terrain on the GPU and its place decide the one of the sky. So
    /// each can be on without the other.
    #[test]
    fn the_scattering_of_the_view_and_of_the_sky_are_two_answers() {
        for flags in [0, 1 | 2 | 4 | 16, 8, 1 | 2 | 8 | 16] {
            let environment = Environment { flags, ..record() };
            let flag_8 = flags == 8 || flags == 1 | 2 | 8 | 16;
            for scene_like_exterior in [true, false] {
                assert_eq!(
                    view_scattering(&environment, scene_like_exterior),
                    flag_8 && scene_like_exterior,
                    "the view: flags {flags}, scene {scene_like_exterior}"
                );
            }
            for case in 0..16 {
                let facts = DistantFacts {
                    on: case & 1 != 0,
                    cell: case & 2 != 0,
                    terrain: case & 4 != 0,
                    like_exterior: case & 8 != 0,
                };
                assert_eq!(
                    sky_scattering(&environment, facts),
                    flag_8 && case == 15,
                    "the sky: flags {flags}, {facts:?}"
                );
            }
        }
    }

    /// The sky colour takes the far scatter colour by its fourth number. With the sun straight
    /// down, the altitude is 0: its limit holds the first value, and the other two are 0.
    #[test]
    fn the_numbers_of_the_scattering_are_those_of_the_record() {
        let numbers = ScatteringNumbers::of(&Environment {
            sun_pos: [0.0, 0.0, -1.0],
            sky_col: [0.0, 0.5, 1.0],
            sky_scatter_far: [1.0, 0.25, 0.5, 0.25],
            ..record()
        });
        assert_eq!(numbers.sky, [0.25, 0.4375, 0.875]);
        assert_eq!(numbers.altitude, [2.8 + 4.3 / 1e-6, 0.0, 0.0]);
    }

    /// The fog distances are the record's only with distant land on in a cell that has it. In the
    /// other cases they are the game's, and with the game's fog off no pixel reaches them.
    #[test]
    fn the_fog_distances_are_the_records_only_with_distant_land_in_the_cell() {
        let of_the_game = |start: f32, end: f32, exp_start: f32, exp_divisor: f32| FogRanges {
            start,
            end,
            exp_start,
            exp_divisor,
            near_start: start,
            near_end: end,
        };
        let exp_start_off = 1.0e9 / 4.4;
        let cases = [
            (Some((44.0, 54.0)), of_the_game(44.0, 54.0, 10.0, 10.0)),
            (Some((88.0, 108.0)), of_the_game(88.0, 108.0, 20.0, 20.0)),
            (None, of_the_game(1.0e9, 2.0e9, exp_start_off, (2.0e9 - exp_start_off) / 4.4)),
        ];
        for (game_fog, of_game) in cases {
            for (on, cell) in [(false, false), (false, true), (true, false), (true, true)] {
                let expected = if on && cell { FOG_OF_THE_RECORD } else { of_game };
                assert_eq!(
                    FogRanges::of(distant(on, cell), &record(), game_fog),
                    expected,
                    "the game's fog {game_fog:?}, distant land on: {on}, a cell with it: {cell}"
                );
            }
        }
    }

    /// Facts of distant land from an older frame go with a newer record. The distances are those
    /// of the newer record, and the older facts decide if they count.
    #[test]
    fn older_facts_of_distant_land_go_with_the_newer_record() {
        let newer = Environment {
            fog_start: 1100.0,
            fog_near_end: 1600.0,
            ..record()
        };
        let older = distant(true, true);
        assert_eq!(
            FogRanges::of(older, &newer, Some((44.0, 54.0))),
            FogRanges {
                start: 1100.0,
                near_end: 1600.0,
                ..FOG_OF_THE_RECORD
            },
            "distant land on in the older frame"
        );
        let older = distant(false, true);
        assert_eq!(
            FogRanges::of(older, &newer, Some((44.0, 54.0))).start,
            44.0,
            "distant land off in the older frame"
        );
    }
}
