//! The unit tests of `renderer::lamp_grid`, moved out of its file by W803. The move changed only the indent,
//! the layout (cargo fmt) and the paths of `include_str!`.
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
        has_mesh: true,
        glow_radius: 0.0,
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
    let (lamps, not_found) = file.with_game_values(Some(&records));
    assert_eq!(lamps.len(), 5);
    assert_eq!(lamps[0].radius, 256.0);
    assert_eq!(lamps[0].color, [180, 120, 60]);
    assert_eq!(lamps[0].flags, 8);
    assert_eq!(lamps[0].position, file.lamps[0].position);
    // The records that the game does not have keep the file's values.
    assert_eq!(lamps[1..], file.lamps[1..]);
    assert_eq!(not_found, 4);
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
    let (lamps, not_found) = file_lamps().with_game_values(Some(&records));
    assert_eq!(lamps, file_lamps().lamps[..1]);
    assert_eq!(not_found, 0);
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
    let (lamps, not_found) = file.with_game_values(Some(&records));
    let inline = build_original(gpu_lamps(&lamps, &outlander_test(), FADED), 48, false);
    // The lists of a grid sit in the order of a hash map; their lamps do not.
    assert_eq!(made.grid.lamps, inline.lamps);
    assert_eq!(made.grid.words.len(), inline.words.len());
    for lamp in &inline.lamps {
        let [x, y, _] = lamp.position;
        assert_eq!(lamps_at(&made.grid, x, y), lamps_at(&inline, x, y));
    }
    assert_eq!(made.not_found, not_found);
}

/// The points of light are of the same lamps as the light on the ground: a record that gives no
/// light takes the point away too, and another colour colours it (audit C3).
#[test]
fn the_points_follow_the_games_records_as_the_light_does() {
    let records = record_13(&[
        ("light_com_lantern", 256, [180, 120, 60, 0], 0),
        ("light_off", 128, [255, 200, 100, 0], OFF_BY_DEFAULT),
    ]);
    let made = MadeLamps::make(&file_lamps(), Some(&records), &outlander_test(), FADED);
    let (points, _) = made.points.as_chunks::<32>();
    assert_eq!(points.len(), 4, "the lamps of light_off have no point");
    assert_eq!(points[0][12..16], 256.0f32.to_le_bytes(), "the radius of the game");
    assert_eq!(points[0][16..20], [180, 120, 60, 255], "the colour of the game, with a mesh");
    assert_eq!(points[1][16..20], [255, 200, 100, 255], "the file's values with no record");
}

/// A newer change of the inputs while a rebuild runs: it waits; the rebuild of the older
/// inputs is handed over, then the newest starts, and the grid in use at the end is the
/// newest one's. A change of the block takes the same path.
#[test]
fn a_change_during_a_rebuild_is_made_after_it_with_the_newest_inputs() {
    let file = Arc::new(file_lamps());
    let lamps = |_: &Key| Arc::clone(&file);
    let record = |radius| Some(Arc::new(record_13(&[("light_com_lantern", radius, [180, 120, 60, 0], 0)])));
    let end = |radius: u32| end_of(radius as f32, outlander_test().terms(radius, false), 1.75);
    let mut rebuilds = LampRebuilds::default();

    rebuilds.inputs_changed();
    assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, record(256)));
    // The second record comes while the first rebuild runs: no second rebuild starts.
    rebuilds.inputs_changed();
    assert!(!rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, record(512)));

    let hand_over = |finished: Option<Finished>| match finished {
        Some(Finished::HandOver(hand_over)) => hand_over,
        _ => panic!("no hand-over"),
    };
    let older = hand_over(rebuilds.finished(true, Some(&EXTERIOR_KEY)));
    assert_eq!(older.grid.lamps[0].end, end(256));
    assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, record(512)));
    let newer = hand_over(rebuilds.finished(true, Some(&EXTERIOR_KEY)));
    assert_eq!(newer.grid.lamps[0].end, end(512));
    // The grid in use is the newest one's: nothing more to make.
    assert!(!rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, record(512)));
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
        rebuilds.finished(true, Some(&EXTERIOR_KEY)),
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
    assert!(matches!(rebuilds.take(Err(failed), Some(&interior)), Finished::Failed(_)));
    assert!(!rebuilds.lit(Some(&interior)));
    assert!(rebuilds.lit(Some(&EXTERIOR_KEY)));
    assert!(!rebuilds.want(outlander_test(), FADED, interior.clone(), lamps, None));

    // New inputs start it again, and then its lamps light.
    rebuilds.inputs_changed();
    assert!(rebuilds.want(outlander_test(), FADED, interior.clone(), lamps, None));
    assert!(matches!(
        rebuilds.finished(true, Some(&interior)),
        Some(Finished::HandOver(_))
    ));
    assert!(rebuilds.lit(Some(&interior)));
}

/// A change of the block while a rebuild runs: the rebuild of the old block is dropped, and from the change until the grid of the new block is in use no lamp lights.
#[test]
fn the_lamps_of_another_block_do_not_light_the_cell() {
    let file = Arc::new(file_lamps());
    let lamps = |_: &Key| Arc::clone(&file);
    let interior = key(b"mournhold, temple");
    let mut rebuilds = LampRebuilds::default();
    assert!(!rebuilds.lit(Some(&EXTERIOR_KEY)));
    assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, None));
    assert!(matches!(
        rebuilds.finished(true, Some(&EXTERIOR_KEY)),
        Some(Finished::HandOver(_))
    ));
    assert!(rebuilds.lit(Some(&EXTERIOR_KEY)));
    // An interior without distant lamps: the grid stays, and it does not light.
    assert!(!rebuilds.lit(None));

    // Another change in the exterior, then the player goes into an interior like an
    // exterior while its rebuild runs.
    rebuilds.inputs_changed();
    assert!(rebuilds.want(outlander_test(), FADED, EXTERIOR_KEY, lamps, None));
    assert!(!rebuilds.lit(Some(&interior)));
    assert!(!rebuilds.want(outlander_test(), FADED, interior.clone(), lamps, None));
    assert!(matches!(
        rebuilds.finished(true, Some(&interior)),
        Some(Finished::OtherBlock(_))
    ));
    assert!(!rebuilds.lit(Some(&interior)));
    // The rebuild of the interior's block, then its lamps light.
    assert!(rebuilds.want(outlander_test(), FADED, interior.clone(), lamps, None));
    assert!(matches!(
        rebuilds.finished(true, Some(&interior)),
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
        rebuilds.finished(true, Some(&EXTERIOR_KEY)),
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
        rebuilds.finished(true, Some(&interior)),
        Some(Finished::HandOver(_))
    ));
    assert_eq!(rebuilds.lit_block(like), Some(interior));

    // No name, or not like an exterior: no block, so no glows and no light.
    assert_eq!(lamp_block_key(true, true, &[0; 64]), None);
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
/// every lamp keeps the file's values, and none counts as not found.
#[test]
fn a_record_13_with_no_records_keeps_the_files_values() {
    let file = file_lamps();
    for records in [None, Some(record_13(&[]))] {
        let (lamps, not_found) = file.with_game_values(records.as_ref());
        assert_eq!(lamps, file.lamps);
        assert_eq!(not_found, 0);
    }
}

#[test]
fn the_end_with_the_fade_is_the_near_lights_end() {
    assert_eq!(end_of(400.0, [0.0, 0.0075, 0.0], 1.75), 700.0);
    // As shade_lights: a radius of at least 16, an end of at most 8192.
    assert_eq!(end_of(4.0, [0.0, 0.75, 0.0], 1.75), 28.0);
    assert_eq!(end_of(9000.0, [0.0, 0.0, 0.0], 1.75), 8192.0);
}

/// `fade_end` gives the same bits as the two expressions that it replaced: the near lights' in
/// `PerPixel::shade_lights` (for the point and the spot lights, behind its test of a fade and a
/// radius), and the lamps' in `end_of` with the fade.
#[test]
fn the_end_of_the_fade_is_the_same_as_before() {
    let terms = [0.0, 0.0075, 0.0];
    for fade in [0.0f32, 0.25, 1.0, 1.75, 5.0] {
        for radius in [0.0f32, 1.0, 15.5, 16.0, 300.0, 4681.25, 9000.0, 1e6] {
            let near_before = if fade > 0.0 && radius > 0.0 {
                (fade * radius.max(16.0)).min(8192.0)
            } else {
                0.0
            };
            let near_now = if fade > 0.0 && radius > 0.0 {
                fade_end(radius, fade)
            } else {
                0.0
            };
            assert_eq!(near_now.to_bits(), near_before.to_bits(), "near: fade {fade} radius {radius}");
            if fade > 0.0 {
                let lamp_before = (fade * radius.max(16.0)).min(8192.0);
                let lamp_now = end_of(radius, terms, fade);
                assert_eq!(lamp_now.to_bits(), lamp_before.to_bits(), "lamp: fade {fade} radius {radius}");
            }
        }
    }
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
    assert_eq!(grid.report.size, 512.0, "{:?}", grid.report);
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

/// The sizing pass counts the lamps of each small cell instead of listing them, so it must
/// choose the same size as a build that made every list: the largest of [`SIZES`] whose lists
/// are all within the bound, else the last. The tie (a list of exactly the bound) is within it.
#[test]
fn the_size_taken_is_the_largest_whose_lists_are_within_the_bound() {
    let settings = outlander_test();
    // The size that whole lists would give: what the build's early stop must agree with.
    let by_whole_lists = |lamps: &[GpuLamp], bound: usize| {
        *SIZES
            .iter()
            .find(|&&size| size == SIZES[SIZES.len() - 1] || lists_of(lamps, size).values().all(|list| list.len() <= bound))
            .expect("the last size is always taken")
    };
    let cases: Vec<(&str, Vec<SourceLamp>)> = vec![
        ("one lamp", vec![lamp(300.0, 300.0, 64.0)]),
        ("a spread row", (0..60).map(|i| lamp((i * 16) as f32, 300.0, 64.0)).collect()),
        ("a pile", (0..60).map(|_| lamp(300.0, 300.0, 64.0)).collect()),
        (
            "two towns a world apart",
            (0..40)
                .map(|i| lamp(300.0 + (i % 8) as f32 * 40.0, 300.0, 64.0))
                .chain((0..40).map(|i| lamp(90000.0 + (i % 8) as f32 * 40.0, 70000.0, 64.0)))
                .collect(),
        ),
        ("wide lights", (0..24).map(|i| lamp((i * 300) as f32, 300.0, 600.0)).collect()),
        ("none", Vec::new()),
    ];
    for (name, source) in cases {
        let lamps = gpu_lamps(&source, &settings, FADED);
        for bound in [1, 2, 3, 7, 48, 4096] {
            let grid = build(lamps.clone(), bound);
            if lamps.is_empty() {
                assert_eq!(grid.report.size, 0.0, "{name}, bound {bound}");
                continue;
            }
            let wanted = by_whole_lists(&lamps, bound);
            assert_eq!(grid.report.size, wanted, "{name}, bound {bound}");
            // The lists of the size taken are within the bound, unless it is the last size.
            let fullest = lists_of(&lamps, grid.report.size)
                .values()
                .map(|list| list.len())
                .max()
                .unwrap_or(0);
            assert_eq!(grid.report.fullest, fullest, "{name}, bound {bound}");
            assert!(
                fullest <= bound || grid.report.size == SIZES[SIZES.len() - 1],
                "{name}, bound {bound}: {fullest} over the bound at a size that is not the last"
            );
        }
    }
}

/// A list of exactly the bound is within it: the sizing pass refuses a size at a count *over*
/// the bound, not at one that reaches it.
#[test]
fn a_list_of_exactly_the_bound_keeps_its_size() {
    let settings = outlander_test();
    // Four lamps in one small cell of 1024 and nowhere near another.
    let piled: Vec<SourceLamp> = (0..4).map(|_| lamp(300.0, 300.0, 64.0)).collect();
    let lamps = gpu_lamps(&piled, &settings, FADED);
    assert_eq!(lists_of(&lamps, 1024.0).values().map(Vec::len).max(), Some(4));
    let tie = build(lamps.clone(), 4);
    assert_eq!(tie.report.size, 1024.0, "a list of exactly the bound keeps the coarse size");
    assert_eq!((tie.report.cells_over, tie.report.left_out), (0, 0));
    let over = build(lamps, 3);
    assert_eq!(over.report.size, 256.0, "one over the bound takes the finest size");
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
fn the_structs_of_the_lamps_have_the_fields_of_their_wgsl() {
    use crate::renderer::shared_structs::{assert_shared, rust_fields, wgsl_struct};
    assert_shared!(LAMPS_WGSL, "LampValues", LampValues: grid, counts, values, haze, haze_end, motion);
    // The shader has the two pads of a lamp as fields of their own.
    let mut fields = rust_fields!(GpuLamp: position, end, color, flags, terms, wrap, bias, phase);
    let pad = std::mem::offset_of!(GpuLamp, pad);
    fields.extend([("pad1".to_string(), pad, 4), ("pad2".to_string(), pad + 4, 4)]);
    assert_eq!(wgsl_struct(LAMPS_WGSL, "Lamp"), (fields, size_of::<GpuLamp>()));
}

#[test]
fn the_wgsl_of_the_lamps_names_its_bindings() {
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
        light_wgsl(crate::renderer::core_mods::CoreMods::built_in().hooks(crate::renderer::core_mods::ModFile::Lighting))
    );
    crate::renderer::shader_check::check("the lamps' light", &code).unwrap();
    // The bias goes along the camera of the view that draws, not of the main view (audit C7).
    assert!(code.contains("lamp.bias * u.camera_z.xyz"));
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
        assert!(route.line(&frame(0.5, plane)).is_some(), "plane {plane}");
        assert_eq!(route.line(&frame(0.5, plane)), None, "plane {plane}");
    }

    let mut route = HazeRoute::default();
    assert_eq!(
        route.line(&frame(0.5, -1.0)).as_deref(),
        Some(
            "lamps' haze: k 0.5 (the tunable), reach 4, near 4096, far 8192; the air takes the lights at or above \
                 the water plane -1"
        )
    );
    assert_eq!(
        route.line(&frame(0.5, f32::MIN)).as_deref(),
        Some("lamps' haze: k 0.5 (the tunable), reach 4, near 4096, far 8192; no water plane: the air takes every light")
    );
    assert!(route.line(&frame(0.0, f32::MIN)).is_some());
    assert_eq!(route.line(&frame(0.0, f32::MIN)), None);
    // The draw distance alone does not change the line.
    assert_eq!(
        route.line(&HazeFrame {
            draw_distance: 1.0,
            ..frame(0.0, f32::MIN)
        }),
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
        has_mesh: true,
        glow_radius: 0.0,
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
    assert!(values.take_frame(1.0, haze, motion));
    assert_eq!(values.motion, [13.25, FLICKER_DEPTH, 0.0, 0.0]);
    assert!(!values.take_frame(1.0, haze, motion));
    let later = MotionFrame { time: 13.27, ..motion };
    assert!(values.take_frame(1.0, haze, later));
    assert_eq!(values.motion[0], 13.27);
    let none = MotionFrame { depth: 0.0, ..later };
    assert!(values.take_frame(1.0, haze, none));
    assert_eq!(values.motion[1], 0.0);
}

/// The line of the lamps' flicker comes at the first frame and again only when the depth
/// changes.
#[test]
fn the_flicker_line_comes_first_and_on_each_change() {
    let mut route = FlickerRoute::default();
    assert_eq!(route.line(0.4).as_deref(), Some("lamps' flicker: depth 0.4 (the tunable)"));
    assert_eq!(route.line(0.4), None);
    assert_eq!(route.line(0.0).as_deref(), Some("lamps' flicker: depth 0 (the tunable)"));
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
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an adapter");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map(nirender_wgpu::queue::Queue::pair)
        .expect("a device");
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
