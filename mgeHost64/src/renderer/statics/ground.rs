//! The ground without grass in the layer of a save ([`ClearedGrass`]): a circle, or the bounding box of an
//! object as it stands there, with a band around it where the grass thins out.

use super::{CELL, transform, world_matrix};
use crate::renderer::layer::ClearedGrass;

/// One cleared piece of ground, from above: a rectangle, and what is near it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Clearing {
    /// The direction of the first side of the rectangle. The other side is a quarter turn from it.
    side: [f32; 2],
    /// The rectangle along the two sides; only a point for a circle.
    min: [f32; 2],
    max: [f32; 2],
    /// No grass within this distance of the rectangle.
    bare: f32,
    /// Past `bare`, the distance in which the grass comes back.
    band: f32,
}

impl Clearing {
    /// `setting` is `distant_land.grass.clearance`, the band around an object that names none.
    pub(super) fn new(ground: &ClearedGrass, setting: f32) -> Clearing {
        match *ground {
            ClearedGrass::Circle { at, radius } => Clearing {
                side: [1.0, 0.0],
                min: at,
                max: at,
                bare: radius,
                band: 0.0,
            },
            ClearedGrass::Object {
                at,
                turn,
                scale,
                min,
                max,
                clearance,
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
                    min: [f32::INFINITY; 2],
                    max: [f32::NEG_INFINITY; 2],
                    bare: 0.0,
                    band: clearance.unwrap_or(setting).max(0.0),
                };
                // An object on a slope leans, so all corners count.
                for corner in 0..8 {
                    let corner = core::array::from_fn(|axis| if corner >> axis & 1 == 0 { min[axis] } else { max[axis] });
                    let [x, y, _] = transform(&world, corner);
                    for (axis, along) in clearing.along([x, y]).into_iter().enumerate() {
                        clearing.min[axis] = clearing.min[axis].min(along);
                        clearing.max[axis] = clearing.max[axis].max(along);
                    }
                }
                clearing
            }
        }
    }

    fn along(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [a, b] = self.side;
        [x * a + y * b, y * a - x * b]
    }

    /// From a place to the rectangle; 0 in it.
    fn distance(&self, place: [f32; 2]) -> f32 {
        let along = self.along(place);
        let past: [f32; 2] = core::array::from_fn(|i| (self.min[i] - along[i]).max(along[i] - self.max[i]).max(0.0));
        past[0].hypot(past[1])
    }

    /// Whether the grass at `place` goes.
    pub(super) fn has(&self, place: [f32; 2]) -> bool {
        let past = self.distance(place) - self.bare;
        past <= 0.0 || past < self.band * luck(place)
    }

    /// Whether some place of the cell can be in the clearing.
    pub(super) fn reaches(&self, (x, y): (i32, i32)) -> bool {
        let center = [(x as f32 + 0.5) * CELL, (y as f32 + 0.5) * CELL];
        self.distance(center) <= self.bare + self.band + CELL * core::f32::consts::FRAC_1_SQRT_2
    }
}

/// A number from 0 to 1 that a place always has: the band thins out with no pattern, and a blade does
/// not come and go when another mod changes the layer.
fn luck([x, y]: [f32; 2]) -> f32 {
    let mixed = (x.to_bits() ^ y.to_bits().rotate_left(16)).wrapping_mul(0x9E37_79B1);
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85EB_CA77);
    (mixed >> 8) as f32 / (1u32 << 24) as f32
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
        }
    }

    /// How much of the grass goes at the distance `past` from the long side of the tent.
    fn share(clearing: &Clearing, past: f32) -> f32 {
        let places = (0..1000).map(|step| [1000.0 + step as f32 * 0.4, 2050.0 + past]);
        places.filter(|&place| clearing.has(place)).count() as f32 / 1000.0
    }

    #[test]
    fn the_ground_under_a_box_is_bare_and_the_band_thins_out() {
        let clearing = Clearing::new(&tent([0.0; 3]), 64.0);
        assert_eq!(share(&clearing, -1.0), 1.0);
        assert!((share(&clearing, 16.0) - 0.75).abs() < 0.06, "{}", share(&clearing, 16.0));
        assert!((share(&clearing, 48.0) - 0.25).abs() < 0.06, "{}", share(&clearing, 48.0));
        assert_eq!(share(&clearing, 64.0), 0.0);
        // The corners are in the box, and the circle round the object would take this place too.
        assert!(clearing.has([1399.0, 2049.0]));
        assert!(!clearing.has([1000.0, 2300.0]));
        // Without a band the edge is the one of the box.
        let clearing = Clearing::new(&tent([0.0; 3]), 0.0);
        assert!(clearing.has([1200.0, 2049.0]) && !clearing.has([1200.0, 2051.0]));
    }

    #[test]
    fn an_object_can_have_a_distance_of_its_own() {
        let near = Clearing::new(&tent_with([0.0; 3], Some(0.0)), 64.0);
        let far = Clearing::new(&tent_with([0.0; 3], Some(200.0)), 64.0);
        assert_eq!(share(&near, 1.0), 0.0);
        assert!((share(&far, 100.0) - 0.5).abs() < 0.06, "{}", share(&far, 100.0));
        assert_eq!(near.band, 0.0);
    }

    /// The box turns with the object, as its mesh does.
    #[test]
    fn a_box_turns_and_leans_with_its_object() {
        for turn in [[0.0, 0.0, 0.7], [0.0, 0.0, -2.5], [0.2, -0.3, 1.2]] {
            let clearing = Clearing::new(&tent(turn), 0.0);
            let world = world_matrix([1000.0, 2000.0, 50.0], turn, 1.0);
            let at = |point| {
                let [x, y, _] = transform(&world, point);
                clearing.has([x, y])
            };
            assert!(at([1.0, -49.0, 1.0]) && at([399.0, 49.0, 149.0]), "{turn:?}");
            assert!(
                !at([-80.0, 0.0, 0.0]) && !at([480.0, 0.0, 0.0]) && !at([200.0, 130.0, 0.0]),
                "{turn:?}"
            );
        }
        // Upright: the long side goes up, and the ground has the two short ones.
        let upright = Clearing::new(&tent([0.0, core::f32::consts::FRAC_PI_2, 0.0]), 0.0);
        let size = [upright.max[0] - upright.min[0], upright.max[1] - upright.min[1]];
        assert!((size[0] - 150.0).abs() < 0.1 && (size[1] - 100.0).abs() < 0.1, "{size:?}");
    }

    #[test]
    fn a_circle_has_no_band_and_a_clearing_reaches_the_cells_it_touches() {
        let circle = Clearing::new(
            &ClearedGrass::Circle {
                at: [100.0, 100.0],
                radius: 300.0,
            },
            64.0,
        );
        assert!(circle.has([400.0, 100.0]) && !circle.has([401.0, 100.0]));
        assert!(circle.reaches((0, 0)) && circle.reaches((-1, 0)) && !circle.reaches((2, 0)));
    }
}
