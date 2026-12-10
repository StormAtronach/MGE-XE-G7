//! The automatic distances: the one rule that derives the static tiers and the fog ranges
//! from the draw distance or from the fog end.
//!
//! MGEXEgui applies it while `gui.auto_distances` is on. The game menu reads the same values
//! through d3d8.dll's export `MGE_AutoDistances` (`ffi::auto_distances`), which returns the
//! values and sets nothing.

use crate::{DRAW_DISTANCE_RANGE, DistantLandSettings, normalize_distant_land};

/// The value of `gui.auto_distance_mode`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AutoDistanceMode {
    /// The player sets the draw distance; the fog follows it.
    ByDrawDistance,
    /// The player sets the fog range; the draw distance follows the fog end.
    ByFogEnd,
    /// As `ByFogEnd`, and each static tier ends at the draw distance.
    NoPopIn,
}

impl AutoDistanceMode {
    /// The mode of a `gui.auto_distance_mode` value, or `None` outside 0 to 2.
    pub fn from_index(index: u32) -> Option<Self> {
        match index {
            0 => Some(Self::ByDrawDistance),
            1 => Some(Self::ByFogEnd),
            2 => Some(Self::NoPopIn),
            _ => None,
        }
    }

    /// True in the modes where the player sets the fog range and the draw distance follows it.
    pub fn follows_fog_end(self) -> bool {
        matches!(self, Self::ByFogEnd | Self::NoPopIn)
    }
}

/// The values that the automatic distances set, in cells. The C layout is `MgeAutoDistances`,
/// which the game menu's `autodistances.lua` declares for `MGE_AutoDistances`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AutoDistances {
    pub draw_distance: f32,
    pub near_static_end: f32,
    pub far_static_end: f32,
    pub very_far_static_end: f32,
    pub above_water_fog_start: f32,
    pub above_water_fog_end: f32,
    pub below_water_fog_start: f32,
    pub below_water_fog_end: f32,
    pub interior_fog_start: f32,
    pub interior_fog_end: f32,
}

impl AutoDistances {
    /// The derived values of `distant` in `mode`. The rule reads only the player's inputs of
    /// the mode: the draw distance, or the above-water fog range in the fog modes.
    ///
    /// The values pass through `normalize_distant_land`, so a save keeps them as they are.
    pub fn derive(mode: AutoDistanceMode, distant: &DistantLandSettings) -> Self {
        let source = if mode.follows_fog_end() {
            distant.fog.above_water_end
        } else {
            distant.draw_distance
        };
        let draw_distance = source.clamp(DRAW_DISTANCE_RANGE.0, DRAW_DISTANCE_RANGE.1);
        let minimum_static_distance = draw_distance.min(4.0);

        let (near_static_end, far_static_end, very_far_static_end) = if mode == AutoDistanceMode::NoPopIn {
            // Every tier runs to the draw distance, which is the fog end in this mode. The
            // renderer culls statics at the fog end, so the tier bands never change a static.
            (draw_distance, draw_distance, draw_distance)
        } else {
            (
                (draw_distance * 0.3).max(minimum_static_distance),
                (draw_distance * 0.67).max(minimum_static_distance),
                (draw_distance * 0.98).max(minimum_static_distance),
            )
        };
        let above_water_fog_start = if mode.follows_fog_end() {
            distant.fog.above_water_start
        } else {
            draw_distance * 0.24 + 0.4
        };

        let mut derived = distant.clone();
        derived.draw_distance = draw_distance;
        derived.near_static_end = near_static_end;
        derived.far_static_end = far_static_end;
        derived.very_far_static_end = very_far_static_end;
        derived.fog.above_water_start = above_water_fog_start;
        derived.fog.above_water_end = draw_distance;
        derived.fog.below_water_start = -0.5;
        derived.fog.below_water_end = 0.3;
        derived.fog.interior_start = 0.0;
        derived.fog.interior_end = draw_distance * 0.5 + 0.5;
        normalize_distant_land(&mut derived, &mut Vec::new());
        Self::of(&derived)
    }

    /// The derived values as they stand in `distant`.
    pub fn of(distant: &DistantLandSettings) -> Self {
        Self {
            draw_distance: distant.draw_distance,
            near_static_end: distant.near_static_end,
            far_static_end: distant.far_static_end,
            very_far_static_end: distant.very_far_static_end,
            above_water_fog_start: distant.fog.above_water_start,
            above_water_fog_end: distant.fog.above_water_end,
            below_water_fog_start: distant.fog.below_water_start,
            below_water_fog_end: distant.fog.below_water_end,
            interior_fog_start: distant.fog.interior_start,
            interior_fog_end: distant.fog.interior_end,
        }
    }

    /// Writes the values into `distant`.
    pub fn apply_to(&self, distant: &mut DistantLandSettings) {
        distant.draw_distance = self.draw_distance;
        distant.near_static_end = self.near_static_end;
        distant.far_static_end = self.far_static_end;
        distant.very_far_static_end = self.very_far_static_end;
        distant.fog.above_water_start = self.above_water_fog_start;
        distant.fog.above_water_end = self.above_water_fog_end;
        distant.fog.below_water_start = self.below_water_fog_start;
        distant.fog.below_water_end = self.below_water_fog_end;
        distant.fog.interior_start = self.interior_fog_start;
        distant.fog.interior_end = self.interior_fog_end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::{self, FfiStatus};

    fn inputs(draw_distance: f32, fog_start: f32, fog_end: f32) -> DistantLandSettings {
        let mut distant = DistantLandSettings::default();
        distant.draw_distance = draw_distance;
        distant.fog.above_water_start = fog_start;
        distant.fog.above_water_end = fog_end;
        distant
    }

    fn assert_near(actual: f32, expected: f32, name: &str) {
        assert!((actual - expected).abs() < 1e-5, "{name}: {actual} is not {expected}");
    }

    #[test]
    fn by_draw_distance_derives_the_fog_and_the_tiers() {
        let values = AutoDistances::derive(AutoDistanceMode::ByDrawDistance, &inputs(10.0, 99.0, 99.0));
        assert_near(values.draw_distance, 10.0, "draw");
        // 10 * 0.3 is below the floor of min(draw distance, 4) cells.
        assert_near(values.near_static_end, 4.0, "near");
        assert_near(values.far_static_end, 6.7, "far");
        assert_near(values.very_far_static_end, 9.8, "very far");
        assert_near(values.above_water_fog_start, 2.8, "fog start");
        assert_near(values.above_water_fog_end, 10.0, "fog end");
        assert_near(values.below_water_fog_start, -0.5, "below start");
        assert_near(values.below_water_fog_end, 0.3, "below end");
        assert_near(values.interior_fog_start, 0.0, "interior start");
        assert_near(values.interior_fog_end, 5.5, "interior end");
    }

    #[test]
    fn a_short_draw_distance_keeps_the_tiers_at_the_draw_distance() {
        let values = AutoDistances::derive(AutoDistanceMode::ByDrawDistance, &inputs(1.0, 0.0, 1.0));
        assert_near(values.near_static_end, 1.0, "near");
        assert_near(values.very_far_static_end, 1.0, "very far");
        // 1.0 * 0.24 + 0.4 is below the fog end; no correction.
        assert_near(values.above_water_fog_start, 0.64, "fog start");
    }

    #[test]
    fn the_fog_modes_follow_the_fog_end_and_keep_the_players_fog_start() {
        let by_fog = AutoDistances::derive(AutoDistanceMode::ByFogEnd, &inputs(50.0, 5.0, 20.0));
        assert_near(by_fog.draw_distance, 20.0, "draw");
        assert_near(by_fog.above_water_fog_start, 5.0, "fog start");
        assert_near(by_fog.near_static_end, 6.0, "near");

        let no_pop = AutoDistances::derive(AutoDistanceMode::NoPopIn, &inputs(50.0, 5.0, 20.0));
        assert_near(no_pop.near_static_end, 20.0, "near");
        assert_near(no_pop.far_static_end, 20.0, "far");
        assert_near(no_pop.very_far_static_end, 20.0, "very far");
    }

    #[test]
    fn the_derived_values_are_normalized() {
        // A fog start at the fog end goes 0.1 below it, as a save would correct it.
        let values = AutoDistances::derive(AutoDistanceMode::ByFogEnd, &inputs(50.0, 20.0, 20.0));
        assert_near(values.above_water_fog_start, 19.9, "fog start");

        // The fog end is clamped to the draw distance range.
        let values = AutoDistances::derive(AutoDistanceMode::ByFogEnd, &inputs(50.0, 5.0, 900.0));
        assert_near(values.draw_distance, DRAW_DISTANCE_RANGE.1, "draw");

        let mut saved = inputs(10.0, 0.0, 10.0);
        AutoDistances::derive(AutoDistanceMode::ByDrawDistance, &saved).apply_to(&mut saved);
        let before = AutoDistances::of(&saved);
        normalize_distant_land(&mut saved, &mut Vec::new());
        assert_eq!(AutoDistances::of(&saved), before);
    }

    #[test]
    fn the_ffi_entry_returns_the_values_of_the_rule() {
        let mut values = AutoDistances::default();
        // SAFETY: values is a live local.
        let status = unsafe { ffi::auto_distances(1, 50.0, 5.0, 20.0, &mut values) };
        assert_eq!(status, FfiStatus::Ok);
        assert_eq!(
            values,
            AutoDistances::derive(AutoDistanceMode::ByFogEnd, &inputs(50.0, 5.0, 20.0))
        );
    }

    #[test]
    fn the_ffi_entry_refuses_a_bad_argument_and_writes_nothing() {
        let untouched = AutoDistances {
            draw_distance: 7.0,
            ..AutoDistances::default()
        };
        let mut values = untouched;
        // SAFETY: values is a live local; a null output is the case under test.
        unsafe {
            assert_eq!(
                ffi::auto_distances(3, 10.0, 0.0, 10.0, &mut values),
                FfiStatus::InvalidArgument
            );
            assert_eq!(
                ffi::auto_distances(0, f32::NAN, 0.0, 10.0, &mut values),
                FfiStatus::InvalidArgument
            );
            assert_eq!(
                ffi::auto_distances(0, 10.0, 0.0, f32::INFINITY, &mut values),
                FfiStatus::InvalidArgument
            );
            assert_eq!(
                ffi::auto_distances(0, 10.0, 0.0, 10.0, std::ptr::null_mut()),
                FfiStatus::InvalidArgument
            );
        }
        assert_eq!(values, untouched);
    }
}
