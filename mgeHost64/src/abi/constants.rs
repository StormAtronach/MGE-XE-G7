/// Legacy 32-bit flag and size type used by the original MGE ABI.
pub type Dword = u32;
/// Bit in `mge_flags` that enables distant-land rendering.
pub const USE_DISTANT_LAND: Dword = 1 << 17;
/// Bit in `mge_flags` that enables the water without distant land (`distant_land.water_without_land`).
pub const USE_DISTANT_WATER: Dword = 1 << 16;
/// The other bits of `mge_flags` (`Configuration.MGEFlags` of MGE XE) that the settings
/// record carries and that the renderer follows: the post shaders (`render.enable_shaders`),
/// the light for each pixel, the HDR measure, the distant statics, the grass, the shadows.
pub const USE_HW_SHADER: Dword = 1 << 4;
pub const USE_FFESHADER: Dword = 1 << 10;
pub const USE_HDR: Dword = 1 << 12;
pub const USE_DISTANT_STATICS: Dword = 1 << 18;
pub const USE_GRASS: Dword = 1 << 30;
pub const USE_SHADOWS: Dword = 1 << 31;
/// The dynamic waves of the water (`distant_land.water.dynamic_ripples`).
pub const DYNAMIC_RIPPLES: Dword = 1 << 26;
/// The blur of the reflection in the water (`distant_land.water.blur_reflections`).
pub const BLUR_REFLECTIONS: Dword = 1 << 27;
/// The parts of the reflection in the water: the land (`distant_land.water.reflect_land`),
/// the statics (`reflect_near_statics`) and the sky (`reflect_sky`); and the reflection in an
/// interior at all (`reflect_interiors`).
pub const REFLECTIVE_WATER: Dword = 1 << 20;
pub const REFLECT_NEAR: Dword = 1 << 21;
pub const REFLECT_INTERIOR: Dword = 1 << 22;
pub const REFLECT_SKY: Dword = 1 << 25;
/// The status text of MGE XE in the window (`render.messages`), and the frame rate under it
/// (`render.fps_counter`), which shows only with the status text.
pub const DISPLAY_MESSAGES: Dword = 1 << 3;
pub const FPS_COUNTER: Dword = 1 << 2;
/// The picture of the world stays as it was at the first frame of a menu, until a click
/// (`runtime.menu_caching`; the API calls it `pauseRenderingInMenus`).
pub const USE_MENU_CACHING: Dword = 1 << 7;
#[cfg(test)]
mod tests {
    /// The C++ runtime's `mgeversion.h`, which is what `d3d8.dll` actually reads
    /// generated trees with. It is a plain header, so this is the only way to
    /// hold it to the same contract from Rust.
    const MGE_VERSION_HEADER: &str = include_str!("../../../d3d8/cpp/mge/mgeversion.h");

    fn header_define(name: &str) -> u32 {
        MGE_VERSION_HEADER
            .lines()
            .find_map(|line| {
                let rest = line.trim().strip_prefix("#define ")?.strip_prefix(name)?;
                // Guard against matching a longer name with a shared prefix.
                rest.starts_with(char::is_whitespace)
                    .then(|| rest.split_whitespace().next())?
            })
            .unwrap_or_else(|| panic!("mgeversion.h must define {name}"))
            .parse()
            .unwrap_or_else(|error| panic!("{name} must be an integer literal: {error}"))
    }

    /// Closes the last unguarded copy of the distant-land format version. The
    /// GUI and this program no longer keep one, so these two are now the whole set.
    #[test]
    fn cpp_runtime_and_generator_output_versions_match() {
        assert_eq!(header_define("MGE_DL_VERSION"), u32::from(distantland::MGE_DL_VERSION));
    }

    #[test]
    fn cpp_runtime_and_generator_shard_counts_match() {
        assert_eq!(
            header_define("MGE_STATIC_MESH_SHARD_COUNT") as usize,
            distantland::STATIC_MESH_SHARD_COUNT
        );
    }
}
