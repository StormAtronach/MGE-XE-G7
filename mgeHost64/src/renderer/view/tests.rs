//! The unit tests of `renderer::view` (W803: moved out of its file without change, but the indent and
//! the paths of `include_str!`, which are one folder further up).
use super::*;

/// The places of the views of their own in these tests (the player's setting).
const PLACES: usize = 4;

#[test]
fn the_view_struct_has_the_size_of_its_wgsl() {
    // A matrix, twelve vectors of four numbers, the relative matrix and the debug lane.
    assert_eq!(size_of::<View>(), 4 * (16 + 12 * 4 + 16 + 4));
    let view = crate::renderer::core_files::COMMON.part("view");
    assert_eq!(view.matches(": vec4f,").count(), 13);
    // The two matrices of the struct and the parameter of `clip_with`.
    assert_eq!(view.matches(": mat4x4f,").count(), 3);
}

/// The relative matrix gives the clip position of the absolute one, computed in f64.
#[test]
fn the_relative_matrix_gives_the_clip_position_of_the_view() {
    // A view with the camera at (19724, -74050, 353), turned 30 degrees about z.
    let (s, c) = (0.5f64, 0.75f64.sqrt());
    let eye = [19724.25f64, -74050.5, 353.75];
    let rot = [c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0];
    let mut view = [0.0f32; 16];
    for r in 0..3 {
        for k in 0..3 {
            view[r * 4 + k] = rot[r * 3 + k] as f32;
        }
    }
    for k in 0..3 {
        view[12 + k] = -(0..3).map(|r| eye[r] * rot[r * 3 + k]).sum::<f64>() as f32;
    }
    view[15] = 1.0;
    let projection = [
        0.9774, 0.0, 0.0, 0.0, 0.0, 1.7376, 0.0, 0.0, 0.0, 0.0, 1.0001, 1.0, 0.0, 0.0, -1.0001, 0.0,
    ];
    let eye32 = eye.map(|e| e as f32);
    let m = relative(&view, &projection, eye32);
    let world = [19760.0f64, -73930.0, 230.0];
    // The shader: the position less the eye in f32, then the matrix.
    let d: [f32; 3] = core::array::from_fn(|i| world[i] as f32 - eye32[i]);
    let clip: [f64; 4] =
        core::array::from_fn(|i| (0..3).map(|k| d[k] as f64 * m[k * 4 + i] as f64).sum::<f64>() + m[12 + i] as f64);
    // The same in f64 from the absolute position.
    let vs: [f64; 3] = core::array::from_fn(|k| (0..3).map(|r| (world[r] - eye[r]) * rot[r * 3 + k]).sum());
    let exact = [vs[0] * 0.9774, vs[1] * 1.7376, vs[2] * 1.0001 - 1.0001, vs[2]];
    let depth = |c: &[f64; 4]| c[2] / c[3];
    // The view translation rounds to f32 (about 0.004 units); the depth stays within
    // what 0.01 units of distance give at this range.
    let slope = 1.0001 / (vs[2] * vs[2]);
    assert!(
        (depth(&clip) - depth(&exact)).abs() < 0.01 * slope,
        "{} {}",
        depth(&clip),
        depth(&exact)
    );
}

/// A view of a camera at `eye`, turned 30 degrees about z and tilted 25 degrees about x, with the rotation that made it
/// (row `r`, column `k` at `r * 3 + k`). The tilt puts the position of the world into the depth row and the w row; a view
/// that only turns about z has no x or y in them, so far from the origin it cannot round them apart.
fn tilted_view(eye: [f64; 3]) -> ([f32; 16], [f64; 9]) {
    let (s, c) = (0.5f64, 0.75f64.sqrt());
    let (sp, cp) = 25f64.to_radians().sin_cos();
    let rot = [c, -s * cp, s * sp, s, c * cp, -c * sp, 0.0, sp, cp];
    let mut view = [0.0f32; 16];
    for r in 0..3 {
        for k in 0..3 {
            view[r * 4 + k] = rot[r * 3 + k] as f32;
        }
    }
    for k in 0..3 {
        view[12 + k] = -(0..3).map(|r| eye[r] * rot[r * 3 + k]).sum::<f64>() as f32;
    }
    view[15] = 1.0;
    (view, rot)
}

/// Far from the origin the relative matrix keeps the depth, and the absolute product in f32 loses it. The second half is the
/// planted fault of the far-origin fix (the product put back): the test must be able to fail, so it asserts the failure. The
/// eyes are at 74000 units from the origin (the grass flicker, records entry 45) and at 368000 units.
#[test]
fn the_relative_matrix_keeps_the_depth_far_from_the_origin_and_the_absolute_product_does_not() {
    let projection = [
        0.9774, 0.0, 0.0, 0.0, 0.0, 1.7376, 0.0, 0.0, 0.0, 0.0, 1.0001, 1.0, 0.0, 0.0, -1.0001, 0.0,
    ];
    for eye in [[19724.25f64, -74050.5, 353.75], [-6500.25, -368500.5, 353.75]] {
        let (view, rot) = tilted_view(eye);
        let eye32 = eye.map(|e| e as f32);
        let m = relative(&view, &projection, eye32);
        // The old shader: `view_projection` made in f32, times the absolute position in f32.
        let view_projection: [f32; 16] = core::array::from_fn(|i| {
            (0..4)
                .map(|k| view[i / 4 * 4 + k] as f64 * projection[k * 4 + i % 4] as f64)
                .sum::<f64>() as f32
        });
        for offset in [[36.0f64, 120.0, -123.75], [-60.0, 90.0, -30.0]] {
            let world: [f64; 3] = core::array::from_fn(|i| eye[i] + offset[i]);
            let vs: [f64; 3] = core::array::from_fn(|k| (0..3).map(|r| (world[r] - eye[r]) * rot[r * 3 + k]).sum());
            let exact = [vs[0] * 0.9774, vs[1] * 1.7376, vs[2] * 1.0001 - 1.0001, vs[2]];
            let depth = exact[2] / exact[3];
            let tolerance = 0.01 * 1.0001 / (vs[2] * vs[2]);

            let d: [f32; 3] = core::array::from_fn(|i| world[i] as f32 - eye32[i]);
            let clip: [f64; 4] =
                core::array::from_fn(|i| (0..3).map(|k| d[k] as f64 * m[k * 4 + i] as f64).sum::<f64>() + m[12 + i] as f64);
            let relative_error = (clip[2] / clip[3] - depth).abs();
            assert!(
                relative_error < tolerance,
                "eye {eye:?} offset {offset:?}: the relative matrix is off by {relative_error}, the limit is {tolerance}"
            );

            let absolute: [f32; 4] = core::array::from_fn(|i| {
                let mut sum = 0.0f32;
                for k in 0..3 {
                    sum += world[k] as f32 * view_projection[k * 4 + i];
                }
                sum + view_projection[12 + i]
            });
            let absolute_error = (absolute[2] as f64 / absolute[3] as f64 - depth).abs();
            assert!(
                absolute_error > tolerance,
                "eye {eye:?} offset {offset:?}: the absolute product is off by only {absolute_error}, so this test cannot see the fault"
            );
        }
    }
}

/// The sets of the statics take the groups of their views: the six fixed ones by their own
/// numbers, the views of their own after the game view, and no two sets share a group.
#[test]
fn each_set_of_the_statics_has_a_group_of_its_own() {
    // The fixed sets: the main view, the mirror and the four cascades of the shadow map.
    const FIXED: usize = 6;
    // The places and the spares of a session with the most places, and many spares.
    let sets = FIXED + MAX_PLACES + 200;
    let groups: Vec<usize> = (0..sets).map(group_of_set).collect();
    assert_eq!(&groups[..FIXED], &[MAIN, MIRROR, SHADOW[0], SHADOW[1], SHADOW[2], SHADOW[3]]);
    assert!(!groups.contains(&GAME));
    assert_eq!(groups[FIXED], tier(0));
    assert_eq!(*groups.last().unwrap(), tier(sets - FIXED - 1));
    // The groups of the land and of the game's projection, of every set: all different,
    // none of them a fixed view, and in the order of the sets.
    let mut all: Vec<usize> = (0..sets - FIXED).flat_map(|set| [tier(set), tier_game(set)]).collect();
    assert!(all.iter().all(|&group| group >= TIER_FIRST));
    assert!(all.windows(2).all(|pair| pair[0] < pair[1]));
    all.extend(groups[..FIXED].iter().copied().chain([GAME]));
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 2 * (sets - FIXED) + FIXED + 1);
    // The groups of the sets are the land's, one for each set of the statics.
    assert!((0..sets - FIXED).all(|set| group_of_set(FIXED + set) == tier(set)));
}

/// A call is keyed to the place of its view: the number it gets is the place, in any order of
/// the calls, and the calls at the start and at the end of the world are counted apart.
#[test]
fn a_call_gets_the_number_of_its_place_in_any_order() {
    let mut tier = TierViews::new(PLACES);
    assert_eq!(tier.claim(3, Some(2), 0).ok(), Some(2));
    assert_eq!(tier.claim_after(3, Some(0), 0).ok(), Some(0));
    assert_eq!(tier.claim(3, Some(0), 0).ok(), Some(0));
    assert_eq!(tier.claim_after(3, Some(2), 0).ok(), Some(2));
    // The next frame gives the same places the same numbers.
    assert_eq!(tier.claim(4, Some(0), 0).ok(), Some(0));
    assert_eq!(tier.claim(4, Some(2), 0).ok(), Some(2));
    assert_eq!((tier.calls, tier.calls_after), (4, 2));
    assert_eq!(
        (tier.refused, tier.repeated, tier.refused_after, tier.repeated_after),
        (0, 0, 0, 0)
    );
}

/// A view with no place, or a place above the cap, gets no call. A repeat of a place in one
/// frame (the host's `repeat` from 1) takes a spare set, because the place's buffers hold one
/// call's values; the spares of a frame go in the order of the first call, and a call with no
/// spare left is refused apart. A kind of call that comes later gets the spare that the first
/// call of the repeat took.
#[test]
fn a_call_without_a_place_is_refused_and_a_repeat_of_a_place_takes_a_spare() {
    let mut tier = TierViews::new(PLACES);
    assert_eq!(tier.claim(7, None, 0).ok(), None);
    assert_eq!(tier.claim(7, Some(PLACES as u8), 0).ok(), None);
    assert_eq!(tier.claim(7, Some(1), 0).ok(), Some(1));
    assert_eq!(tier.claim(7, Some(1), 1).ok(), Some(PLACES));
    assert_eq!(tier.claim(7, Some(1), 2).ok(), Some(PLACES + 1));
    // A repeat of another place takes the next spares.
    assert_eq!(tier.claim(7, Some(2), 0).ok(), Some(2));
    assert_eq!(tier.claim(7, Some(2), 1).ok(), Some(PLACES + 2));
    assert_eq!(tier.claim(7, Some(2), 2).ok(), Some(PLACES + 3));
    // There is no count cap on the spares: the 5th to the 8th repeat of one place in a frame
    // each have a spare of their own.
    let later: Vec<Option<usize>> = (3..=6).map(|repeat| tier.claim(7, Some(1), repeat).ok()).collect();
    assert_eq!(
        later,
        vec![Some(PLACES + 4), Some(PLACES + 5), Some(PLACES + 6), Some(PLACES + 7)]
    );
    // The calls at the end of the world count apart and take the same spares.
    assert_eq!(tier.claim_after(7, Some(1), 0).ok(), Some(1));
    assert_eq!(tier.claim_after(7, Some(1), 1).ok(), Some(PLACES));
    assert_eq!(tier.claim_after(7, Some(1), 6).ok(), Some(PLACES + 7));
    assert_eq!(tier.claim_after(7, None, 0).ok(), None);
    assert_eq!((tier.calls, tier.refused, tier.repeated), (10, 2, 0));
    assert_eq!((tier.calls_after, tier.refused_after, tier.repeated_after), (3, 1, 0));
    assert_eq!((tier.spare_calls, tier.spare_peak), (10, 8));
    // The next frame serves the place again, with its own set, and the spares start again.
    assert_eq!(
        (tier.claim(8, Some(1), 0).ok(), tier.claim_after(8, Some(1), 0).ok()),
        (Some(1), Some(1))
    );
    assert_eq!(tier.claim(8, Some(1), 1).ok(), Some(PLACES));
    // A second call of the same kind on the place's own set is a repeat that was not counted by
    // the host: refused apart.
    assert_eq!(tier.claim(8, Some(1), 0).ok(), None);
    assert_eq!(tier.repeated, 1);
    let line = tier.line();
    assert!(
        line.contains("refused") && line.contains("11 calls took a spare set"),
        "{line}"
    );
}

/// A place at or above the number of places that the player allows is refused, and the number
/// of places is clamped to the bound of the code.
#[test]
fn the_number_of_places_bounds_the_claims() {
    let mut tier = TierViews::new(2);
    assert_eq!(
        (tier.claim(1, Some(1), 0).ok(), tier.claim(1, Some(2), 0).ok()),
        (Some(1), None)
    );
    // The spares start at the number of places.
    assert_eq!(tier.claim(1, Some(1), 1).ok(), Some(2));
    let mut wide = TierViews::new(1000);
    assert_eq!(wide.places(), MAX_PLACES);
    assert_eq!(wide.claim(1, Some(MAX_PLACES as u8 - 1), 0).ok(), Some(MAX_PLACES - 1));
    assert_eq!(wide.claim(1, Some(MAX_PLACES as u8), 0).ok(), None);
    assert_eq!(wide.claim(1, Some(0), 1).ok(), Some(MAX_PLACES));
}

/// The view slot of a place is noted once: the same slot again is no change, another slot is.
#[test]
fn a_change_of_the_view_that_holds_a_place_is_noted() {
    let mut tier = TierViews::new(PLACES);
    assert!(tier.note_holder(0, 5));
    assert!(!tier.note_holder(0, 5));
    assert!(tier.note_holder(1, 5));
    assert!(tier.note_holder(0, 6));
    assert_eq!(tier.holder_changes, 3);
    assert!(tier.line().contains("3 changes of the view that holds a place"));
}

/// The post chain of a place goes once in a frame on the place's own state: a second call of
/// the place in the frame takes a spare, a view with no place or a place above the cap is
/// refused, and a later frame is served again. The calls at the start and at the end of the
/// world do not count against it.
#[test]
fn the_post_chain_of_a_place_goes_once_in_a_frame_on_its_own_state() {
    let mut tier = TierViews::new(PLACES);
    assert_eq!(tier.claim_post(10, Some(2), 0).ok(), Some(2));
    assert_eq!(tier.claim_post(10, Some(2), 1).ok(), Some(PLACES));
    assert_eq!(tier.claim_post(10, Some(0), 0).ok(), Some(0));
    assert_eq!(tier.claim_post(10, None, 0).ok(), None);
    assert_eq!(tier.claim_post(10, Some(PLACES as u8), 0).ok(), None);
    assert_eq!(tier.claim_post(11, Some(2), 0).ok(), Some(2));
    assert_eq!((tier.post_calls, tier.post_repeated, tier.post_refused), (4, 0, 2));
    assert_eq!(tier.claim(10, Some(2), 0).ok(), Some(2));
    assert_eq!(tier.claim_after(10, Some(2), 0).ok(), Some(2));
    let line = tier.post_line();
    assert!(line.contains("4 calls, 2 refused") && line.contains("or above 4"), "{line}");
}

/// A repeat holds one spare for all three kinds of call, also when a kind skips some scenes
/// (the coordinator's case: places 1 and 2 both repeat, and only place 2 runs the post chain
/// and the grass). Each kind numbers by (place, repeat), not by its own count, so the spare of
/// place 2's repeat is the same in every kind, whichever kind calls first.
#[test]
fn a_repeat_holds_one_spare_for_all_kinds_when_a_kind_skips_a_scene() {
    let mut tier = TierViews::new(PLACES);
    // The world start: place 1's repeat gets the first spare, place 2's the second.
    assert_eq!(tier.claim(7, Some(1), 0).ok(), Some(1));
    assert_eq!(tier.claim(7, Some(1), 1).ok(), Some(PLACES));
    assert_eq!(tier.claim(7, Some(2), 0).ok(), Some(2));
    assert_eq!(tier.claim(7, Some(2), 1).ok(), Some(PLACES + 1));
    // The post chain and the grass run on place 2 only: their repeat has the second spare
    // (counted by each kind alone it would be the first, place 1's).
    assert_eq!(tier.claim_post(7, Some(2), 0).ok(), Some(2));
    assert_eq!(tier.claim_post(7, Some(2), 1).ok(), Some(PLACES + 1));
    assert_eq!(tier.claim_after(7, Some(2), 0).ok(), Some(2));
    assert_eq!(tier.claim_after(7, Some(2), 1).ok(), Some(PLACES + 1));
    // The other way: the kind that skips place 1 comes first in the next frame.
    assert_eq!(tier.claim_post(8, Some(2), 1).ok(), Some(PLACES));
    assert_eq!(tier.claim(8, Some(1), 1).ok(), Some(PLACES + 1));
    assert_eq!(tier.claim(8, Some(2), 1).ok(), Some(PLACES));
    assert_eq!(tier.claim_after(8, Some(1), 1).ok(), Some(PLACES + 1));
}

/// A spare is listed as idle when no call of any kind used it for more than
/// [`SPARE_IDLE_FRAMES`] frames, once; a call of any kind marks it used, a place's own set is
/// never listed, and a spare that was listed starts again at its next call.
#[test]
fn an_idle_spare_is_listed_after_the_idle_frames_and_a_used_one_is_not() {
    let mut tier = TierViews::new(PLACES);
    // The first spare is used by the world start, the second by the grass only, a third by
    // the post chain only; a place's own set is called too.
    assert_eq!(tier.claim(100, Some(0), 0).ok(), Some(0));
    assert_eq!(tier.claim(100, Some(1), 1).ok(), Some(PLACES));
    assert_eq!(tier.claim_after(100, Some(2), 1).ok(), Some(PLACES + 1));
    assert_eq!(tier.claim_post(100, Some(3), 1).ok(), Some(PLACES + 2));
    // At the limit they stay; one frame later they go.
    assert!(tier.idle_spares(100 + SPARE_IDLE_FRAMES).is_empty());
    // A call of the grass marks the second spare used: it stays while the others go.
    assert_eq!(tier.claim_after(130, Some(1), 1).ok(), Some(PLACES));
    assert_eq!(tier.idle_spares(101 + SPARE_IDLE_FRAMES), vec![PLACES + 1, PLACES + 2]);
    // They are listed once.
    assert_eq!(tier.idle_spares(102 + SPARE_IDLE_FRAMES), Vec::<usize>::new());
    assert_eq!(tier.idle_spares(131 + SPARE_IDLE_FRAMES), vec![PLACES]);
    // A place's own set is not listed however old it is, and a spare starts again at its
    // next call.
    assert!(tier.idle_spares(100_000).is_empty());
    assert_eq!(tier.claim(100_001, Some(1), 1).ok(), Some(PLACES));
    assert!(tier.idle_spares(100_001 + SPARE_IDLE_FRAMES).is_empty());
    assert_eq!(tier.idle_spares(100_002 + SPARE_IDLE_FRAMES), vec![PLACES]);
    // A frame before the last call (a restarted counter) lists nothing.
    assert_eq!(tier.claim(200, Some(2), 1).ok(), Some(PLACES));
    assert!(tier.idle_spares(50).is_empty());
}

/// An idle spare forgets its holder, so that the next view that takes the number is noted as
/// a new holder.
#[test]
fn an_idle_spare_forgets_its_holder() {
    let mut tier = TierViews::new(PLACES);
    assert_eq!(tier.claim(10, Some(1), 1).ok(), Some(PLACES));
    assert!(tier.note_holder(PLACES, 5));
    assert!(!tier.note_holder(PLACES, 5));
    assert_eq!(tier.idle_spares(11 + SPARE_IDLE_FRAMES + 10), vec![PLACES]);
    assert!(tier.note_holder(PLACES, 5));
}

/// A test scope: `error` is what each pop reports.
struct FakeScope {
    error: bool,
    pushed: u32,
    popped: u32,
}

impl OomScope for FakeScope {
    fn push(&mut self) {
        self.pushed += 1;
    }

    fn pop_failed(&mut self) -> bool {
        self.popped += 1;
        self.error
    }
}

/// Counts its drops.
struct Probe(std::rc::Rc<std::cell::Cell<u32>>);

impl Drop for Probe {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

/// A creation in a scope that caught an out-of-memory error is dropped and gives `None`; a
/// creation in a clean scope is kept. A scope is pushed and popped once for each creation.
#[test]
fn a_creation_in_a_scope_that_caught_an_error_is_dropped() {
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut failing = FakeScope {
        error: true,
        pushed: 0,
        popped: 0,
    };
    assert!(within_scope(&mut failing, || Probe(drops.clone())).is_none());
    assert_eq!((failing.pushed, failing.popped, drops.get()), (1, 1, 1));
    let mut clean = FakeScope {
        error: false,
        pushed: 0,
        popped: 0,
    };
    let kept = within_scope(&mut clean, || Probe(drops.clone()));
    assert!(kept.is_some());
    assert_eq!((clean.pushed, clean.popped, drops.get()), (1, 1, 1));
}

/// The whole path of a creation: the size rule, the scope, and the hold. An error in the
/// scope drops the set, counts it, and holds the views: no new set is made, whatever the
/// bytes, until a set is freed. A set that the rule refuses is counted apart.
#[test]
fn an_error_in_the_scope_holds_the_views_until_a_set_is_freed() {
    let mut tier = TierViews::new(PLACES);
    let drops = std::rc::Rc::new(std::cell::Cell::new(0));
    let mut made = 0u32;
    // The steps of the caller (`DistantLand::make_for_set`), with a test scope.
    let mut make = |tier: &mut TierViews, error: bool, live: u64, wanted: u64, budget: u64| {
        if !tier.admit(live, wanted, budget) {
            return false;
        }
        let mut scope = FakeScope {
            error,
            pushed: 0,
            popped: 0,
        };
        match within_scope(&mut scope, || Probe(drops.clone())) {
            Some(_probe) => {
                made += 1;
                true
            }
            None => {
                tier.creation_failed();
                false
            }
        }
    };
    assert!(make(&mut tier, false, 0, 10, 100));
    // The size rule: 91 more bytes do not fit with 10 that exist.
    assert!(!make(&mut tier, false, 10, 91, 100));
    assert_eq!(tier.refused_budget, 1);
    // The error: the set is dropped and counted, and the views are held.
    assert!(!make(&mut tier, true, 10, 10, 100));
    assert_eq!((tier.creation_errors, tier.held(), drops.get()), (1, true, 2));
    // Held: a tiny set that fits is refused.
    assert!(!make(&mut tier, false, 10, 1, 100));
    assert_eq!(tier.refused_held, 1);
    // A free lets the next set through.
    tier.freed();
    assert!(!tier.held());
    assert!(make(&mut tier, false, 10, 1, 100));
    assert_eq!(made, 2);
    assert!(tier.line().contains("1 sets or growths refused by the size rule, 1 refused while held after an out-of-memory error, 1 creations caught an out-of-memory error"), "{}", tier.line());
}

/// The size rule: what exists plus what is wanted stays within the budget; no overflow.
#[test]
fn the_size_rule_admits_what_fits_within_the_budget() {
    assert!(admits(100, 50, 150));
    assert!(!admits(100, 51, 150));
    assert!(admits(0, 0, 0));
    // The sum saturates: it never wraps round to a small number.
    assert!(!admits(u64::MAX, 1, u64::MAX - 1));
}

/// The budget of the views: what the heap leaves after its use and the headroom of an eighth
/// (at least 256 MB, at most 1 GB), counted from the bytes that the views have; a fixed
/// amount where the heap is not known.
#[test]
fn the_budget_of_the_views_follows_the_heap_or_is_fixed() {
    let gb = 1u64 << 30;
    let mb = 1u64 << 20;
    assert_eq!(views_budget(None, 0), FIXED_BUDGET);
    assert_eq!(views_budget(None, 900 * mb), FIXED_BUDGET);
    // An 8 GB budget, 3 GB in use: the headroom is the most, 1 GB; 4 GB remain, and the 512 MB
    // that the views have (the use counts them) are theirs too.
    assert_eq!(views_budget(Some((8 * gb, 3 * gb)), 512 * mb), 4 * gb + 512 * mb);
    // A 1 GB budget: the headroom is the least, 256 MB.
    assert_eq!(views_budget(Some((gb, 200 * mb)), 0), gb - 200 * mb - 256 * mb);
    // A heap in use above its budget leaves nothing: the views keep what they have.
    assert_eq!(views_budget(Some((gb, 2 * gb)), 64 * mb), 64 * mb);
}

/// A new state, a state of another picture size and a remake of a pool pass through the rule
/// with the bytes they add; a state of the right size adds none; a smaller one adds none.
#[test]
fn a_growth_of_a_state_is_counted_by_what_it_adds() {
    assert_eq!(bytes_needed(true, 14, 7), 0);
    assert_eq!(bytes_needed(false, 14, 0), 14);
    assert_eq!(bytes_needed(false, 14, 7), 7);
    assert_eq!(bytes_needed(false, 7, 14), 0);
    // At the limit, the resize is refused although the state exists.
    let (live, budget) = (100, 107);
    assert!(admits(live, bytes_needed(false, 14, 7), budget));
    assert!(!admits(live + 1, bytes_needed(false, 14, 7), budget));
}

/// Freeing a set frees every part: the list has each part once, and the renderer matches all.
#[test]
fn a_set_has_five_parts_and_each_is_listed_once() {
    let index = |part: SetPart| match part {
        SetPart::ViewGroups => 0,
        SetPart::Statics => 1,
        SetPart::Grass => 2,
        SetPart::Glows => 3,
        SetPart::Post => 4,
    };
    let mut seen: Vec<usize> = SetPart::ALL.iter().map(|&part| index(part)).collect();
    seen.sort_unstable();
    assert_eq!(seen, vec![0, 1, 2, 3, 4]);
}

/// Real objects: the view groups of a set are made on demand, side by side, in any order;
/// a freed set has none, the fixed views and the other sets stay, and a refresh for a new light
/// remakes the groups that exist.
#[test]
#[ignore = "needs a GPU"]
fn the_groups_of_a_set_are_made_on_demand_and_freed_whole() {
    let _one_at_a_time = crate::renderer::one_gpu_test_at_a_time();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let mut light = LampBinding::new(&device);
    let mut views = ViewBinding::new(&device);
    assert!(!views.is_ready());
    // Before a refresh there is no light: no set is made.
    assert!(!views.ensure_set(&device, &light, 3));
    views.refresh(&device, &light);
    assert!(views.is_ready() && (MAIN..=GAME).all(|number| views.group(number).is_some()));
    assert!(views.group(tier(0)).is_none());
    // A set far from the first is made alone.
    assert!(views.ensure_set(&device, &light, 40));
    assert!(views.group(tier(40)).is_some() && views.group(tier_game(40)).is_some());
    assert!(views.group(tier(39)).is_none() && views.group(tier(41)).is_none());
    assert!(views.ensure_set(&device, &light, 2));
    // The values of a set go to its own buffer.
    views.write(&queue, tier(40), &bytemuck::Zeroable::zeroed());
    views.write(&queue, tier(41), &bytemuck::Zeroable::zeroed());
    // A new light remakes the groups that exist, and only those.
    light.generation += 1;
    views.refresh(&device, &light);
    assert!(views.group(tier(40)).is_some() && views.group(tier_game(2)).is_some());
    assert!(views.group(tier(3)).is_none());
    // Freed: both groups of the set go, and nothing else.
    views.release_set(40);
    assert!(views.group(tier(40)).is_none() && views.group(tier_game(40)).is_none());
    assert!(views.group(tier(2)).is_some() && views.group(MAIN).is_some() && views.group(GAME).is_some());
    // The set is made again with the same numbers.
    assert!(views.ensure_set(&device, &light, 40));
    assert!(views.group(tier(40)).is_some());
}

/// The first record of the environment and a step of the wind above a quarter are logged; a
/// small change is not; the line keeps the first and last time and the range of the wind.
#[test]
fn the_wind_and_the_time_of_the_environment_are_watched() {
    let mut watch = EnvironmentWatch::default();
    assert!(watch.note(10.0, [0.0, 0.0]));
    assert!(!watch.note(11.0, [0.1, -0.1]));
    assert!(watch.note(12.0, [0.5, 0.0]));
    assert!(!watch.note(13.0, [0.5, 0.1]));
    let line = watch.line();
    assert!(line.contains("environment records: 4"), "{line}");
    assert!(line.contains("simulation time 10.0 to 13.0 s"), "{line}");
    assert!(line.contains("x from 0.00 to 0.50, y from -0.10 to 0.10"), "{line}");
    // The lines of a session are few.
    let logged = (0..40)
        .filter(|step| watch.note(20.0 + *step as f32, [*step as f32, 0.0]))
        .count();
    assert_eq!(logged as u32 + 2, WIND_LINES);
    assert!(!watch.note(99.0, [100.0, 0.0]));
}

/// A change of the near plane of more than 1 % is logged; the same value again is not, and the
/// lines of a session are few.
#[test]
fn a_change_of_the_near_plane_is_logged_once() {
    let mut tier = TierViews::new(PLACES);
    assert!(tier.note_near(1.0));
    assert!(!tier.note_near(1.0));
    assert!(!tier.note_near(1.005));
    assert!(tier.note_near(2000.0));
    assert!(!tier.note_near(2000.0));
    for index in 0..40 {
        tier.note_near(10.0 * 2f32.powi(index));
    }
    assert!(!tier.note_near(1.0e9));
}

#[test]
fn the_lamps_of_the_view_group_start_at_binding_1() {
    let code = wgsl();
    assert!(code.contains("@group(0) @binding(1) var<uniform> lamp_values"));
    assert!(code.contains("@group(0) @binding(3) var<storage, read> lamp_grid"));
}
