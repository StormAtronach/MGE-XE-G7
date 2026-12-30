//! The tests of the smoothing over time: the places of the reads, the rows, the shaders, a frame without
//! a shadow, and on the GPU the resolve on made-up pictures.

use super::*;

mod gpu;

/// The camera of the tests: at `eye`, looking along the x axis of the world with z up; 2 across at
/// distance 1. Near 1, far 1000.
fn camera(eye: [f64; 3], size: (u32, u32)) -> Camera {
    let (near, far) = (1.0, 1000.0);
    let mut projection = [0.0; 16];
    projection[0] = 1.0;
    projection[5] = size.0 as f64 / size.1 as f64;
    projection[10] = far / (far - near);
    projection[11] = 1.0;
    projection[14] = -near * far / (far - near);
    // x' = -y, y' = z, z' = x.
    let view = [
        0.0, 0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, eye[1], -eye[2], -eye[0], 1.0,
    ];
    Camera {
        view,
        projection,
        eye,
        size,
    }
}

const SETTINGS: Settings = Settings {
    frames: 16.0,
    bias: -1.0,
    limit: 1.25,
    show: false,
};

const EYE: [f64; 3] = [-22000.0, -12000.0, 2500.0];

/// The frame after one of `previous`.
fn frame_after(previous: Camera, camera: Camera) -> Frame {
    let mut history = History::default();
    history.resolved(6, previous);
    Frame::new(&mut history, true, 7, camera, SETTINGS)
}

/// The reads of the frames cover the pixel: each place is in it, no two are the same, and their mean is
/// near its middle, so the mean of the frames does not move the picture.
#[test]
fn the_reads_of_the_frames_cover_the_pixel_evenly() {
    let places: Vec<[f32; 2]> = (0..TURNS).map(shift_of).collect();
    for (i, place) in places.iter().enumerate() {
        assert!(place.iter().all(|v| (-0.5..0.5).contains(v)), "{place:?}");
        assert!(!places[..i].contains(place), "{place:?} comes two times");
    }
    for axis in 0..2 {
        let mean = places.iter().map(|place| place[axis]).sum::<f32>() / TURNS as f32;
        assert!(mean.abs() < 0.07, "axis {axis}: {mean}");
    }
    assert_eq!(shift_of(3), shift_of(3 + TURNS));
}

/// The rows give a point its pixel in the picture before, as the draws of the game rasterize it: from the
/// view space, and from a position less the eye.
#[test]
fn the_rows_give_the_pixel_of_a_point_in_the_picture_before() {
    use super::super::shadow_temporal::{history_place, transform};
    let size = (1920, 1080);
    let previous = camera(EYE, size);
    let now = camera([EYE[0] + 3.0, EYE[1] - 2.0, EYE[2] + 1.0], size);
    let point = [-21900.0, -11970.0, 2480.0];
    let (uv, _) = history_place(transform(&previous.screen_clip(), [point[0], point[1], point[2], 1.0])).unwrap();
    let wanted = [uv[0] * 1920.0, uv[1] * 1080.0];
    let of_rows = |rows: &[[f32; 4]], p: [f64; 4]| -> [f64; 2] {
        let dot = |row: &[f32; 4]| (0..4).map(|i| row[i] as f64 * p[i]).sum::<f64>();
        [dot(&rows[0]) / dot(&rows[2]), dot(&rows[1]) / dot(&rows[2])]
    };
    let frame = frame_after(previous, now);
    let mut values = [[0.0; 4]; 32];
    frame.write_rows(&mut values);
    let in_view = transform(&now.view, [point[0], point[1], point[2], 1.0]);
    let relative = [point[0] - now.eye[0], point[1] - now.eye[1], point[2] - now.eye[2], 1.0];
    for (name, got) in [
        ("view", of_rows(&values[frame_slots::SMOOTH_PLACE..][..3], in_view)),
        ("relative", of_rows(&frame.view_rows(), relative)),
    ] {
        for axis in 0..2 {
            assert!((got[axis] - wanted[axis]).abs() < 0.01, "{name}: {got:?} {wanted:?}");
        }
    }
    let [x, y] = shift_of(7);
    assert_eq!(values[frame_slots::PARTICLE_TIME], [0.0, x, y, -1.0]);
    assert_eq!(values[frame_slots::WATER_LIGHT], [0.0, 1920.0, 1080.0, 0.0]);
}

/// A frame whose history does not serve leaves the draws plain: every row stays 0.
#[test]
fn a_frame_without_a_history_leaves_the_draws_plain() {
    let still = camera(EYE, (64, 64));
    let plain = |frame: &Frame| {
        let mut values = [[0.0; 4]; 32];
        frame.write_rows(&mut values);
        values == [[0.0; 4]; 32] && frame.view_rows() == [[0.0; 4]; 4]
    };
    assert!(plain(&Frame::new(&mut History::default(), true, 1, still, SETTINGS)));
    let far = camera([EYE[0] + 9000.0, EYE[1], EYE[2]], (64, 64));
    assert!(plain(&frame_after(far, still)), "a jump of the eye");
    let mut history = History::default();
    history.resolved(6, still);
    assert!(plain(&Frame::new(&mut history, false, 7, still, SETTINGS)), "no textures");
    assert!(!plain(&frame_after(still, still)), "a history that serves");
}

/// The texts of the passes are valid, and the shaders know the motion of a moving pixel by one number.
#[test]
fn the_shaders_of_the_smoothing_are_valid() {
    let check = crate::renderer::shader_check::check;
    check("smoothing", &source()).unwrap();
    check("smoothing, show", SHOW_SHADER).unwrap();
    assert!(source().contains(&format!("const SMOOTH_MOVED_MOST: f32 = {MOVED_MOST:?};")));
}
