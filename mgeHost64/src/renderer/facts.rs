//! The rules for the facts of the world (W341 step C). Each rule is written once, here, and its
//! name says which reader it is for where two readers have different rules.
//!
//! These are pure functions, and what they make is not kept after the call of the extension that
//! made it. A reader calls them where it reads the values: with the environment record and the
//! [`DistantFacts`] of that moment, and with the scene of its own call. So two calls in one frame
//! can get different values. A second world scene in a frame brings a new record and no new
//! `frame`. A view of its own can come before the `frame` of its frame, and then has the newest
//! record with the [`DistantFacts`] of the last `frame`.
//!
//! There is no default for a frame without a record: each reader has its own.

use nirender_wgpu::SceneView;

use super::{DistantFacts, Environment, SceneLight};

/// The facts of an environment record that need no scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FrameFacts {
    /// The fog colour of the weather, as the record has it in each place. The far fog of a view
    /// of the land is another rule: in a plain interior it is the colour of the scene.
    pub record_far_fog: [f32; 3],
    /// Flag 1 of the record alone. A view of the land has another rule for its exponential fog.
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

/// The facts of a call that need its scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ViewFacts {
    pub eye: [f32; 3],
    /// The fog colour of the game, which MGE XE changes for the scattering.
    pub near_fog: [f32; 3],
    pub fog: FogRanges,
    /// The sun colour and the ambient light without the multipliers of the weather.
    pub sun_raw: [f32; 3],
    pub ambient_raw: [f32; 3],
}

impl ViewFacts {
    pub fn of(scene: &SceneView, environment: &Environment, distant: DistantFacts) -> ViewFacts {
        let [red, green, blue, _] = scene.fog_color;
        ViewFacts {
            eye: scene.eye.map(|v| v as f32),
            near_fog: [red, green, blue],
            fog: FogRanges::of_scene(scene, environment, distant),
            sun_raw: scene.sun_color,
            ambient_raw: SceneLight::of(scene).ambient(1.0),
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
    pub fn of_scene(scene: &SceneView, environment: &Environment, distant: DistantFacts) -> FogRanges {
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
