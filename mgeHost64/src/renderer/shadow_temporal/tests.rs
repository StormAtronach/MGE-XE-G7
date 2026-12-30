//! The tests of the shadow's history: the reprojection, the rules of the reset, the rows of the
//! receivers and the passes' shaders, and on the GPU the two passes on a synthetic depth and map.

use super::*;

/// The size of the picture of the tests.
const SIZE: (u32, u32) = (1920, 1080);

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / length)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The view of a camera at `eye` looking along `forward`, with the world's z up, as
/// `D3DXMatrixLookAtLH` makes it (the rows of Direct3D; z is the distance along the view axis).
fn look(eye: [f64; 3], forward: [f64; 3]) -> [f64; 16] {
    let z = unit(forward);
    let x = unit(cross([0.0, 0.0, 1.0], z));
    let y = cross(z, x);
    [
        x[0],
        y[0],
        z[0],
        0.0,
        x[1],
        y[1],
        z[1],
        0.0,
        x[2],
        y[2],
        z[2],
        0.0,
        -dot(x, eye),
        -dot(y, eye),
        -dot(z, eye),
        1.0,
    ]
}

/// A projection of Direct3D (`D3DXMatrixPerspectiveFovLH`) with the tangents of the half angles
/// `tan`, from `near` to `far`.
fn projection(tan: [f64; 2], near: f64, far: f64) -> [f64; 16] {
    let mut p = [0.0; 16];
    p[0] = 1.0 / tan[0];
    p[5] = 1.0 / tan[1];
    p[10] = far / (far - near);
    p[11] = 1.0;
    p[14] = -near * far / (far - near);
    p
}

/// The camera of the tests near Balmora: 75 degrees across at 16:9, the view range of the game.
fn camera(eye: [f64; 3], forward: [f64; 3]) -> Camera {
    let tan_x = 37.5f64.to_radians().tan();
    Camera {
        view: look(eye, forward),
        projection: projection([tan_x, tan_x * 9.0 / 16.0], 1.0, 7168.0),
        eye,
        size: SIZE,
    }
}

const EYE: [f64; 3] = [-22000.0, -12000.0, 2500.0];

/// The point of the view space that pass A makes at the place `uv` of the picture with the
/// distance `z` along the view axis (`view_point` of its text, for the middle of a pixel).
fn view_point(camera: &Camera, uv: [f64; 2], z: f64) -> [f64; 3] {
    let p = &camera.projection;
    let (width, height) = (camera.size.0 as f64, camera.size.1 as f64);
    let ndc = [2.0 * uv[0] - 1.0 - 1.0 / width, 1.0 - 2.0 * uv[1] + 1.0 / height];
    let w = z * p[11] + p[15];
    [
        (ndc[0] * w - z * p[8] - p[12]) / p[0],
        (ndc[1] * w - z * p[9] - p[13]) / p[5],
        z,
    ]
}

/// The place in the picture of a world point, as the draws of the game rasterize it: the view,
/// the projection, and the half pixel that `draw_pixel` adds.
fn drawn_place(camera: &Camera, point: [f64; 3]) -> ([f64; 2], f64) {
    let view = transform(&camera.view, [point[0], point[1], point[2], 1.0]);
    let mut clip = transform(&camera.projection, view);
    clip[0] += clip[3] / camera.size.0 as f64;
    clip[1] -= clip[3] / camera.size.1 as f64;
    history_place(clip).expect("the point is in the picture")
}

/// A still camera: a world point, through the view space of the frame and the matrix of the
/// history, lands on its own place in the picture and has its own distance; and pass A's point
/// of that place and distance is the point's place in the view space.
#[test]
fn a_still_point_maps_to_its_own_place_and_distance() {
    let camera = camera(EYE, [0.3, 1.0, -0.2]);
    let matrix = view_to_previous(&camera, &camera);
    for point in [
        [-21900.0, -11500.0, 2400.0],
        [-22300.0, -9000.0, 2000.0],
        [-21990.0, -11950.0, 2495.0],
    ] {
        let (uv, distance) = drawn_place(&camera, point);
        let view = transform(&camera.view, [point[0], point[1], point[2], 1.0]);
        let (back, back_distance) = history_place(transform(&matrix, view)).unwrap();
        assert!(
            (back[0] - uv[0]).abs() < 1e-9 && (back[1] - uv[1]).abs() < 1e-9,
            "{point:?}: {back:?} {uv:?}"
        );
        assert!((back_distance - distance).abs() < 1e-6 * distance, "{point:?}");
        assert!((distance - view[2]).abs() < 1e-6 * distance, "the distance is the view's z");
        let made = view_point(&camera, uv, distance);
        for c in 0..3 {
            assert!((made[c] - view[c]).abs() < 1e-6 * distance, "{point:?}: {made:?} {view:?}");
        }
        // The grass's matrix from a position less the eye gives the same place.
        let relative = sub(point, camera.eye);
        let grass = transform(
            &relative_to_previous(&camera, &camera),
            [relative[0], relative[1], relative[2], 1.0],
        );
        let (grass_uv, _) = history_place(grass).unwrap();
        assert!((grass_uv[0] - uv[0]).abs() < 1e-9 && (grass_uv[1] - uv[1]).abs() < 1e-9);
    }
}

/// The camera turned by 2 degrees and moved 30 units since the history's frame: a world point
/// from the view space of this frame lands on its place in the picture of the history's frame,
/// with its distance then, by the matrix of the draws and by that of the grass. The places
/// differ from those of this frame, so the test sees the reprojection.
#[test]
fn after_a_turn_and_a_move_a_point_maps_to_its_place_in_the_frame_before() {
    let previous = camera(EYE, [0.3, 1.0, -0.2]);
    let turn = 2.0f64.to_radians();
    let forward = [0.3 * turn.cos() - 1.0 * turn.sin(), 0.3 * turn.sin() + 1.0 * turn.cos(), -0.2];
    let current = camera([EYE[0] + 20.0, EYE[1] + 22.0, EYE[2] - 3.0], forward);
    let from_view = view_to_previous(&current, &previous);
    let from_relative = relative_to_previous(&current, &previous);
    for point in [
        [-21900.0, -11500.0, 2400.0],
        [-22300.0, -9000.0, 2000.0],
        [-21700.0, -10500.0, 2600.0],
    ] {
        let (wanted, wanted_distance) = drawn_place(&previous, point);
        let (now, _) = drawn_place(&current, point);
        assert!(
            (now[0] - wanted[0]).abs() > 1e-3,
            "{point:?}: the camera's move does not move the point"
        );
        let view = transform(&current.view, [point[0], point[1], point[2], 1.0]);
        let relative = sub(point, current.eye);
        for clip in [
            transform(&from_view, view),
            transform(&from_relative, [relative[0], relative[1], relative[2], 1.0]),
        ] {
            let (uv, distance) = history_place(clip).unwrap();
            // A thousandth of a pixel.
            assert!(
                (uv[0] - wanted[0]).abs() * (SIZE.0 as f64) < 1e-3 && (uv[1] - wanted[1]).abs() * (SIZE.1 as f64) < 1e-3,
                "{point:?}: {uv:?} {wanted:?}"
            );
            assert!((distance - wanted_distance).abs() < 1e-6 * wanted_distance, "{point:?}");
        }
        // The matrices in f32, as the shaders get them: within a hundredth of a pixel.
        let to_f32 = |m: [f64; 16]| m.map(|v| v as f32 as f64);
        let (uv, _) = history_place(transform(&to_f32(from_view), view)).unwrap();
        assert!(
            (uv[0] - wanted[0]).abs() * (SIZE.0 as f64) < 1e-2,
            "{point:?}: {uv:?} {wanted:?}"
        );
        let clip = transform(&to_f32(from_relative), [relative[0], relative[1], relative[2], 1.0]);
        let (uv, _) = history_place(clip).unwrap();
        assert!(
            (uv[0] - wanted[0]).abs() * (SIZE.0 as f64) < 1e-2,
            "{point:?}: {uv:?} {wanted:?}"
        );
    }
}

/// The place on the screen has the half pixel that the draws of the game add: a point on the
/// view axis is half a pixel right of and below the middle of the picture.
#[test]
fn the_screen_place_has_the_half_pixel_of_the_draws() {
    let camera = camera([0.0; 3], [0.0, 1.0, 0.0]);
    let clip = transform(&camera.screen_clip(), [0.0, 500.0, 0.0, 1.0]);
    let (uv, distance) = history_place(clip).unwrap();
    assert!((uv[0] - (0.5 + 0.5 / SIZE.0 as f64)).abs() < 1e-12, "{uv:?}");
    assert!((uv[1] - (0.5 + 0.5 / SIZE.1 as f64)).abs() < 1e-12, "{uv:?}");
    assert!((distance - 500.0).abs() < 1e-9);
    // Behind the camera, and outside the picture: no place.
    assert_eq!(history_place(transform(&camera.screen_clip(), [0.0, -500.0, 0.0, 1.0])), None);
    assert_eq!(
        history_place(transform(&camera.screen_clip(), [5000.0, 500.0, 0.0, 1.0])),
        None
    );
}

/// The rules of the reset: the first frame, a frame after a resolve (served), a frame after a
/// frame with no resolve, a change of the size, an arrival (once), a jump of the eye over 500
/// units (and a move under it, served), and the tunable off and on again.
#[test]
fn the_history_resets_by_its_rules() {
    let mut history = History::default();
    let still = camera(EYE, [0.0, 1.0, 0.0]);
    assert_eq!(history.reset_of(10, &still), Some(Reset::First));
    history.resolved(10, still);
    assert_eq!(history.previous(), Some(&still));
    assert_eq!(history.reset_of(11, &still), None);
    // Frame 11 had no resolve: frame 12 resets.
    assert_eq!(history.reset_of(12, &still), Some(Reset::NoResolve));
    history.resolved(12, still);
    let wider = Camera {
        size: (2560, 1440),
        ..still
    };
    assert_eq!(history.reset_of(13, &wider), Some(Reset::Size));
    history.resolved(13, still);
    history.note_arrival();
    assert_eq!(history.reset_of(14, &still), Some(Reset::Arrival));
    // The frame took the arrival: one reset for it.
    history.resolved(14, still);
    assert_eq!(history.reset_of(15, &still), None);
    history.resolved(15, still);
    let near = camera([EYE[0] + 300.0, EYE[1] + 399.0, EYE[2]], [0.0, 1.0, 0.0]);
    assert_eq!(history.reset_of(16, &near), None, "a move of 499 units");
    let far = camera([EYE[0] + 300.0, EYE[1] + 401.0, EYE[2]], [0.0, 1.0, 0.0]);
    assert_eq!(history.reset_of(16, &far), Some(Reset::EyeJump), "a move of 500.2 units");
    history.resolved(16, far);
    history.forget();
    assert_eq!(history.reset_of(17, &far), Some(Reset::First));
    assert_eq!(history.previous(), None);
}

/// The receivers' rows: x 1, the clamp and the tolerance in [`frame_slots::SHADOW_TEMPORAL`], the
/// matrix from the view space in the four rows from [`frame_slots::SHADOW_HISTORY`] as the
/// shader reads them (each row a column of `mat4x4f`, so the row vector times the matrix), and no
/// other row.
#[test]
fn the_receivers_write_their_rows_and_no_other() {
    let previous = camera(EYE, [0.3, 1.0, -0.2]);
    let current = camera([EYE[0] + 10.0, EYE[1], EYE[2]], [0.3, 1.0, -0.2]);
    let receivers = ReceiverValues::new(&current, &previous, 0.25);
    let mut values = [[0.0f32; 4]; 32];
    receivers.write_rows(&mut values);
    assert_eq!(values[frame_slots::SHADOW_TEMPORAL], [1.0, 0.25, DISTANCE_TOLERANCE, 0.0]);
    let matrix = view_to_previous(&current, &previous);
    for row in 0..4 {
        for c in 0..4 {
            assert_eq!(values[frame_slots::SHADOW_HISTORY + row][c], matrix[row * 4 + c] as f32);
        }
    }
    for (row, value) in values.iter().enumerate() {
        let ours = row == frame_slots::SHADOW_TEMPORAL
            || (frame_slots::SHADOW_HISTORY..frame_slots::SHADOW_HISTORY + 4).contains(&row);
        assert!(ours || *value == [0.0; 4], "row {row}");
    }
}

/// The two passes' shaders compile as the device checks them.
#[test]
fn the_shaders_of_the_history_are_valid() {
    let check = crate::renderer::shader_check::check;
    check("shadow history, raw", &raw_source()).unwrap();
    check("shadow history, resolve", &resolve_source()).unwrap();
}

/// Pass A is a home of the shadow's library: it gives each function of the interface.
#[test]
fn the_raw_pass_gives_the_shadow_library() {
    assert_eq!(
        crate::renderer::core_mods::library_differences(crate::renderer::core_mods::SHADOW_LIBRARY, &raw_source()),
        Vec::<String>::new()
    );
}

mod gpu;

#[test]
fn the_resolve_struct_has_the_fields_of_its_wgsl() {
    crate::renderer::shared_structs::assert_shared!(COMMON_SHADER, "Resolve", ResolveUniform:
        to_previous, projection, projection_more, picture, resolve, sun);
}
