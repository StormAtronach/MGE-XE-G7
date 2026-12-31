//! The rows of `frame.values` (`FrameParameters::values`, 32 rows of 4 floats; audit D10 and
//! C10): the one list of what each row holds and who writes it. The world shader reads the rows by
//! the names of [`wgsl`], `FRAME_` and the name here, which the draw part of this extension's text
//! has in front of it ([`super::draw_shader_text`]), so no row is a number in the WGSL.
//!
//! [`super::shadow::Shadow::frame_values`] writes the shadow's rows,
//! [`super::shadow_temporal::ReceiverValues::write_rows`] the rows of the shadow's history, the renderer
//! the others (`DistantLand::frame`). No row is free.

/// The rows, as constants and in [`NAMED`], from one list.
macro_rules! rows {
    ($($(#[$meta:meta])* $name:ident = $row:expr;)*) => {
        $($(#[$meta])* pub const $name: usize = $row;)*

        /// Every named row, by its name.
        pub const NAMED: &[(&str, usize)] = &[$((stringify!($name), $name),)*];
    };
}

rows! {
    /// Rows 0 to 7: the matrices from the view space of the game to cascades 0 and 1, four rows
    /// each, the rows of Direct3D (`shadow_place`).
    SHADOW_CASCADES_01 = 0;
    /// The values of the shadow's filter: x the bias of the receiver, y the normal offset, z the
    /// kernel, w the texel (`Shadow::filter_values`).
    SHADOW_FILTER = 8;
    /// The shade of `shadow_values`, the built-in one or that of a core mod: xyz the shadow colour,
    /// w the softness of the sun's light.
    SHADOW_SHADE = 9;
    /// x the visibility of the sun, y 1 when the camera is above the sea, z the switch of the
    /// receiver plane, w the band of the cascades.
    SHADOW_SUN = 10;
    /// x the tune `water.light.colour` (`water_transmission`).
    WATER_LIGHT = 11;
    /// x the time of the simulation of the game (`particle_time()` of the particle hook's library).
    PARTICLE_TIME = 12;
    /// Rows 13 to 20: the matrices of cascades 2 and 3, as [`SHADOW_CASCADES_01`].
    SHADOW_CASCADES_23 = 13;
    /// The far end of each cascade's slice.
    SHADOW_ENDS = 21;
    /// The depth range of each cascade over `DEPTH_UNIT`.
    SHADOW_RANGES = 22;
    /// The temporal history of the shadow (`shadow_temporal.rs`, `shadow_history` of the world
    /// shader): x 1 when the history of the frame before serves this frame (0 with the tunable
    /// `shadow.temporal` off, and at a reset), y the clamp around the draw's own shadow, z the
    /// tolerance of the distance.
    SHADOW_TEMPORAL = 23;
    /// The size of a texel of each cascade in world units (`shadow_texel_size`).
    SHADOW_TEXELS = 24;
    /// Rows 25 to 28: the matrix from the view space of the game in this frame to the clip place
    /// on the screen of the history's frame, the rows of Direct3D.
    SHADOW_HISTORY = 25;
    /// How a pixel reads the maps of the lamps (`point_light_shadows.rs`, `lamp_lit` of the world shader):
    /// x the softness of the edge in texels, y the reads, z the bias in world units, w the normal
    /// offset in texels.
    POINT_LIGHT_SHADOWS = 29;
    /// x how dark the shadows of the lamps are (`point_light_shadow_depth` of the world shader): 1 takes the
    /// light of the lamp, more takes other light too. y the near plane of their maps. z how dark the
    /// lamps' own shades are, as x (`lamp_open`), w the softness of their edges in degrees.
    POINT_LIGHT_SHADOW_STRENGTH = 30;
    /// The soft edge of the lamps' shadows (`lamp_edge` of the world shader): x the radius of a lamp
    /// in world units (0: each edge has the least softness), y the widest edge as a tangent from the
    /// lamp, z the reads that look for the caster. w is free.
    POINT_LIGHT_SHADOW_EDGE = 31;
}

/// The first row of each cascade's matrix: rows 8 to 12 keep the places they had before the
/// cascades.
pub const CASCADE_ROWS: [usize; 4] = [
    SHADOW_CASCADES_01,
    SHADOW_CASCADES_01 + 4,
    SHADOW_CASCADES_23,
    SHADOW_CASCADES_23 + 4,
];

/// The rows as WGSL constants, `FRAME_` and the name.
pub fn wgsl() -> String {
    let mut text = String::from("\n// The rows of `frame.values` (`frame_slots.rs` of render-link).\n");
    for (name, row) in NAMED {
        text += &format!("const FRAME_{name}: u32 = {row}u;\n");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No two names share a row, a matrix takes its four rows, every row is in the 32, and the
    /// rows keep the numbers they had before the names. The shadow's history took the free rows
    /// 23 and 25 to 28.
    #[test]
    fn the_rows_are_apart_and_keep_their_numbers() {
        let mut taken = [None; 32];
        for &(name, row) in NAMED {
            let rows = match name {
                _ if name.starts_with("SHADOW_CASCADES_") => 8,
                "SHADOW_HISTORY" => 4,
                _ => 1,
            };
            for at in row..row + rows {
                assert!(taken[at].is_none(), "{name} and {:?} share row {at}", taken[at]);
                taken[at] = Some(name);
            }
        }
        assert_eq!(CASCADE_ROWS, [0, 4, 13, 17]);
        assert_eq!(
            [
                SHADOW_FILTER,
                SHADOW_SHADE,
                SHADOW_SUN,
                WATER_LIGHT,
                PARTICLE_TIME,
                SHADOW_ENDS,
                SHADOW_RANGES,
                SHADOW_TEMPORAL,
                SHADOW_TEXELS,
                SHADOW_HISTORY,
                POINT_LIGHT_SHADOWS,
                POINT_LIGHT_SHADOW_STRENGTH,
                POINT_LIGHT_SHADOW_EDGE
            ],
            [8, 9, 10, 11, 12, 21, 22, 23, 24, 25, 29, 30, 31]
        );
        let free: Vec<usize> = (0..32).filter(|&row| taken[row].is_none()).collect();
        assert!(free.is_empty(), "{free:?}");
    }

    /// The WGSL of `shadow_place` takes the first row of each cascade from the two names: its
    /// arithmetic gives [`CASCADE_ROWS`].
    #[test]
    fn the_wgsl_rows_of_a_cascade_are_the_rusts() {
        for (cascade, &row) in CASCADE_ROWS.iter().enumerate() {
            let wgsl = if cascade >= 2 {
                SHADOW_CASCADES_23 + 4 * (cascade - 2)
            } else {
                SHADOW_CASCADES_01 + 4 * cascade
            };
            assert_eq!(wgsl, row, "cascade {cascade}");
        }
        assert!(super::super::core_files::SHADOW.part("frame_rows").contains(
            "select(FRAME_SHADOW_CASCADES_01 + 4u * cascade, FRAME_SHADOW_CASCADES_23 + 4u * (cascade - 2u), cascade >= 2u)"
        ));
    }
}
