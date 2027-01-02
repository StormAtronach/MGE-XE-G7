//! The ground without grass in the layer of a save ([`ClearedGrass`]): a circle, or the bounding box of an
//! object as it stands there. Around the box the grass looks worn: in a band of uneven width there are fewer
//! and smaller tufts towards the object, and no tuft is so large that it reaches into it.
//!
//! The noise of the width, and the rule that one number thins the tufts and makes them smaller, are those of
//! Gardenfell by Robin Hjelte (`third_party/gardenfell`).

use super::{CELL, transform, world_matrix};
use crate::renderer::layer::ClearedGrass;

/// The size of the smallest tuft, as a part of its own size.
const SMALLEST: f32 = 0.4;

/// About how long a wide or a narrow part of a band is, in game units.
const PATCH: f32 = 260.0;

/// One cleared piece of ground: an upright box, and what is near it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Clearing {
    /// The direction of the first side of the rectangle. The other side is a quarter turn from it.
    side: [f32; 2],
    /// The box along the two sides and up. For a circle, its middle at all heights.
    min: [f32; 3],
    max: [f32; 3],
    /// No grass within this distance of the box.
    bare: f32,
    /// The mean distance in which the grass comes back, from where the smallest tuft has room.
    band: f32,
    /// How much that changes from place to place, 0 to 1.
    variation: f32,
}

impl Clearing {
    /// The settings `distant_land.grass.clearance` and `clearance_variation` are for an object that has none
    /// of its own.
    pub(super) fn new(ground: &ClearedGrass, (distance, uneven): (f32, f32)) -> Clearing {
        match *ground {
            ClearedGrass::Circle { at, radius } => Clearing {
                side: [1.0, 0.0],
                min: [at[0], at[1], f32::NEG_INFINITY],
                max: [at[0], at[1], f32::INFINITY],
                bare: radius,
                band: 0.0,
                variation: 0.0,
            },
            ClearedGrass::Object {
                at,
                turn,
                scale,
                min,
                max,
                clearance,
                variation,
            } => {
                let world = world_matrix(at, turn, scale);
                // The first axis of the object, from above. One that stands upright has no direction there.
                let length = world[0].hypot(world[1]);
                let side = if length > 0.1 * scale {
                    [world[0] / length, world[1] / length]
                } else {
                    [1.0, 0.0]
                };
                let mut clearing = Clearing {
                    side,
                    min: [f32::INFINITY; 3],
                    max: [f32::NEG_INFINITY; 3],
                    bare: 0.0,
                    band: clearance.unwrap_or(distance).max(0.0),
                    variation: variation.unwrap_or(uneven).clamp(0.0, 1.0),
                };
                // An object on a slope leans, so all corners count.
                for corner in 0..8 {
                    let corner = core::array::from_fn(|axis| if corner >> axis & 1 == 0 { min[axis] } else { max[axis] });
                    for (axis, along) in clearing.along(transform(&world, corner)).into_iter().enumerate() {
                        clearing.min[axis] = clearing.min[axis].min(along);
                        clearing.max[axis] = clearing.max[axis].max(along);
                    }
                }
                clearing
            }
        }
    }

    fn along(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let [a, b] = self.side;
        [x * a + y * b, y * a - x * b, z]
    }

    /// How far a place is from the box along each of its axes; 0 in it.
    fn gaps(&self, place: [f32; 3]) -> [f32; 3] {
        let along = self.along(place);
        core::array::from_fn(|axis| (self.min[axis] - along[axis]).max(along[axis] - self.max[axis]).max(0.0))
    }

    /// The size that a tuft at `place` keeps, as a part of its own: 1 for a whole one, 0 for none. Its blades
    /// are within `radius` of the place.
    pub(super) fn size(&self, place: [f32; 3], radius: f32) -> f32 {
        let [a, b, up] = self.gaps(place);
        // The ground below a bridge or a platform keeps its grass.
        let past = a.hypot(b).hypot(up) - self.bare;
        // The band starts where the smallest tuft has room.
        let free = past - SMALLEST * radius;
        if past <= 0.0 || free <= 0.0 {
            return 0.0;
        }
        let [x, y, _] = place;
        let wide = self.band * (1.0 + self.variation * (2.0 * patches([x / PATCH, y / PATCH]) - 1.0));
        let back = if free < wide { free / wide } else { 1.0 };
        if luck([x, y]) > back {
            return 0.0;
        }
        (SMALLEST + (1.0 - SMALLEST) * back).min(past / radius)
    }

    /// Whether a tuft of the cell with at most this radius can be another one in the clearing.
    pub(super) fn reaches(&self, (x, y): (i32, i32), radius: f32) -> bool {
        let [a, b, _] = self.gaps([(x as f32 + 0.5) * CELL, (y as f32 + 0.5) * CELL, 0.0]);
        a.hypot(b)
            <= self.bare
                + (self.band * (1.0 + self.variation) + SMALLEST * radius).max(radius)
                + CELL * core::f32::consts::FRAC_1_SQRT_2
    }
}

/// A number from 0 to 1 for two others, always the same one.
fn mixed(x: u32, y: u32) -> f32 {
    let mixed = (x ^ y.rotate_left(16)).wrapping_mul(0x9E37_79B1);
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85EB_CA77);
    (mixed >> 8) as f32 / (1u32 << 24) as f32
}

/// A number from 0 to 1 that a place always has: the band thins out with no pattern, and a tuft does
/// not come and go when another mod changes the layer.
fn luck([x, y]: [f32; 2]) -> f32 {
    mixed(x.to_bits(), y.to_bits())
}

/// A smooth noise from 0 to 1, with a value for each whole `x` and `y`.
fn smooth_noise([x, y]: [f32; 2]) -> f32 {
    let (left, low) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (ease(x - left), ease(y - low));
    let corner = |right: i32, up: i32| mixed((left as i32 + right) as u32, (low as i32 + up) as u32);
    let row = |up| corner(0, up) * (1.0 - u) + corner(1, up) * u;
    row(0) * (1.0 - v) + row(1) * v
}

/// The same with two finer ones on it, as `cfbm` of Gardenfell.
fn patches([x, y]: [f32; 2]) -> f32 {
    smooth_noise([x, y]) * 0.55
        + smooth_noise([x * 2.03 + 7.3, y * 2.03 - 3.1]) * 0.30
        + smooth_noise([x * 4.11 - 2.7, y * 4.11 + 5.9]) * 0.15
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 400 units long and 100 wide, with its origin at one end.
    fn tent(turn: [f32; 3]) -> ClearedGrass {
        tent_with(turn, None)
    }

    fn tent_with(turn: [f32; 3], clearance: Option<f32>) -> ClearedGrass {
        ClearedGrass::Object {
            at: [1000.0, 2000.0, 50.0],
            turn,
            scale: 1.0,
            min: [0.0, -50.0, 0.0],
            max: [400.0, 50.0, 150.0],
            clearance,
            variation: None,
        }
    }

    const TUFT: f32 = 20.0;
    const SETTING: (f32, f32) = (64.0, 1.0);

    fn random(state: &mut u32) -> f32 {
        *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*state >> 8) as f32 / (1u32 << 24) as f32
    }

    /// The sizes of 2000 tufts at the distance `past` from the long side of tents that stand in many places.
    fn sizes(clearance: f32, past: f32) -> Vec<f32> {
        let tufts = (0..2000).map(|step| {
            let at = [step as f32 * 611.0, step as f32 * -377.0, 0.0];
            let ground = ClearedGrass::Object {
                at,
                turn: [0.0; 3],
                scale: 1.0,
                min: [0.0, -50.0, 0.0],
                max: [400.0, 50.0, 150.0],
                clearance: Some(clearance),
                variation: None,
            };
            Clearing::new(&ground, SETTING).size([at[0] + 200.0, at[1] + 50.0 + past, 10.0], TUFT)
        });
        tufts.collect()
    }

    fn share(sizes: &[f32]) -> f32 {
        sizes.iter().filter(|&&size| size > 0.0).count() as f32 / sizes.len() as f32
    }

    #[test]
    fn the_ground_under_a_box_is_bare_and_the_grass_around_it_is_worn() {
        assert_eq!(share(&sizes(64.0, -1.0)), 0.0);
        let shares = [16.0, 32.0, 64.0, 96.0, 128.0].map(|past| share(&sizes(64.0, past)));
        assert!(shares.is_sorted() && shares[0] < 0.4 && shares[2] > 0.8, "{shares:?}");
        assert_eq!(shares[4], 1.0);
        // The ones that stay near the object are smaller.
        let mean = |past| {
            let kept: Vec<f32> = sizes(64.0, past).into_iter().filter(|&size| size > 0.0).collect();
            kept.iter().sum::<f32>() / kept.len() as f32
        };
        assert!(mean(24.0) < mean(64.0) && mean(64.0) < mean(128.0) && mean(128.0) == 1.0);
    }

    /// Without a variation the band has the same width everywhere.
    #[test]
    fn an_edge_can_be_even() {
        let size = |variation: f32, x: f32, past: f32| {
            let clearing = Clearing::new(&tent([0.0; 3]), (100.0, variation));
            clearing.size([x, 2050.0 + past, 60.0], 1.0)
        };
        let places = |variation: f32, past: f32| (0..400).map(move |x| size(variation, 1000.0 + x as f32, past));
        assert!(places(0.0, 99.0).all(|size| size == 0.0 || size > 0.98) && places(0.0, 101.0).all(|size| size == 1.0));
        assert!(places(0.5, 151.0).all(|size| size == 1.0) && places(1.0, 101.0).any(|size| size < 1.0));
    }

    /// No tuft reaches into the box, whatever the band is; one that is far enough away is whole.
    #[test]
    fn a_tuft_has_the_size_of_the_free_place() {
        let mut state = 5;
        let (mut smaller, mut whole) = (0, 0);
        for round in 0..20_000 {
            let mut next = |from: f32, to: f32| from + (to - from) * random(&mut state);
            let turn = [next(-0.3, 0.3), next(-0.3, 0.3), next(-3.0, 3.0)];
            let band = if round % 3 == 0 { 0.0 } else { next(0.0, 300.0) };
            let clearing = Clearing::new(&tent_with(turn, Some(band)), SETTING);
            let (place, radius) = (
                [next(200.0, 2200.0), next(1200.0, 2800.0), next(-300.0, 400.0)],
                next(5.0, 250.0),
            );
            let size = clearing.size(place, radius);
            let [a, b, up] = clearing.gaps(place);
            let distance = a.hypot(b).hypot(up);
            assert!(size * radius <= distance * 1.0001 && (size == 0.0 || (SMALLEST..=1.0).contains(&size)));
            assert!(
                size == 1.0 || distance < radius.max(band * 2.0 + SMALLEST * radius),
                "{size} at {distance}"
            );
            smaller += (size > 0.0 && size < 1.0) as u32;
            whole += (size == 1.0) as u32;
        }
        assert!(smaller > 500 && whole > 5000, "{smaller} {whole}");
    }

    #[test]
    fn the_ground_below_a_bridge_keeps_its_grass() {
        // The box is from 50 to 200 units high.
        let clearing = Clearing::new(&tent([0.0; 3]), SETTING);
        let size = |z: f32| clearing.size([1200.0, 2000.0, z], TUFT);
        assert_eq!([size(60.0), size(45.0), size(-200.0), size(400.0)], [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn an_object_can_have_a_distance_of_its_own() {
        let near = Clearing::new(&tent_with([0.0; 3], Some(0.0)), SETTING);
        let far = Clearing::new(&tent_with([0.0; 3], Some(200.0)), SETTING);
        assert_eq!((near.band, far.band), (0.0, 200.0));
        assert_eq!(near.variation, SETTING.1);
        let mut even = tent([0.0; 3]);
        if let ClearedGrass::Object { variation, .. } = &mut even {
            *variation = Some(0.0);
        }
        let even = Clearing::new(&even, SETTING);
        assert_eq!((even.band, even.variation), (64.0, 0.0));
        assert_eq!(Clearing::new(&tent([0.0; 3]), SETTING).band, 64.0);
        assert_eq!(share(&sizes(0.0, TUFT)), 1.0);
        assert!(share(&sizes(200.0, 100.0)) < 0.7);
    }

    /// The box turns with the object, as its mesh does.
    #[test]
    fn a_box_turns_and_leans_with_its_object() {
        for turn in [[0.0, 0.0, 0.7], [0.0, 0.0, -2.5], [0.2, -0.3, 1.2]] {
            let clearing = Clearing::new(&tent(turn), (0.0, 0.5));
            let world = world_matrix([1000.0, 2000.0, 50.0], turn, 1.0);
            let bare = |point| clearing.size(transform(&world, point), 1.0) == 0.0;
            assert!(bare([1.0, -49.0, 1.0]) && bare([399.0, 49.0, 149.0]), "{turn:?}");
            assert!(
                !bare([-80.0, 0.0, 0.0]) && !bare([480.0, 0.0, 0.0]) && !bare([200.0, 130.0, 0.0]),
                "{turn:?}"
            );
        }
        // Upright: the long side goes up, and the ground has the two short ones.
        let upright = Clearing::new(&tent([0.0, core::f32::consts::FRAC_PI_2, 0.0]), (0.0, 0.5));
        let size: [f32; 3] = core::array::from_fn(|axis| upright.max[axis] - upright.min[axis]);
        assert!(
            (size[0] - 150.0).abs() < 0.1 && (size[1] - 100.0).abs() < 0.1 && (size[2] - 400.0).abs() < 0.1,
            "{size:?}"
        );
    }

    #[test]
    fn a_circle_has_no_band_and_a_clearing_reaches_the_cells_it_touches() {
        let circle = Clearing::new(
            &ClearedGrass::Circle {
                at: [100.0, 100.0],
                radius: 300.0,
            },
            SETTING,
        );
        let size = |x: f32, z: f32| circle.size([x, 100.0, z], TUFT);
        assert_eq!([size(399.0, 9000.0), size(405.0, 0.0), size(421.0, -9000.0)], [0.0, 0.0, 1.0]);
        assert_eq!(size(410.0, 0.0), 0.5);
        assert!(circle.reaches((0, 0), TUFT) && circle.reaches((-1, 0), TUFT) && !circle.reaches((2, 0), TUFT));
        let [near, far] = [TUFT, CELL].map(|radius| circle.reaches((1, 0), radius) || circle.reaches((2, 0), radius));
        assert!(far && near == circle.reaches((1, 0), TUFT));
    }

    /// The width of a band is between nothing and two times its mean, and changes from place to place.
    #[test]
    fn the_noise_has_its_mean_in_the_middle() {
        let all: Vec<f32> = (0..40_000)
            .map(|i| patches([(i % 200) as f32 * 0.37 - 30.0, (i / 200) as f32 * 0.37]))
            .collect();
        let mean = all.iter().sum::<f32>() / all.len() as f32;
        let (low, high) = (
            all.iter().copied().fold(1.0, f32::min),
            all.iter().copied().fold(0.0, f32::max),
        );
        assert!(
            (mean - 0.5).abs() < 0.05 && low < 0.2 && high > 0.8 && low >= 0.0 && high <= 1.0,
            "{mean} {low} {high}"
        );
        // No step between two places that are close together.
        let steps =
            (0..10_000).map(|i| (patches([i as f32 * 0.001 - 5.0, 3.7]) - patches([i as f32 * 0.001 - 4.999, 3.7])).abs());
        assert!(steps.fold(0.0, f32::max) < 0.01);
    }
}
