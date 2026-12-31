//! The parameters of the renderer that a person can change while the game runs, to find a
//! good value by eye. Each has a name, a range, a step and a start value.
//!
//! The list is one file, `tunables.toml` of the MGE XE options mod. This program has it
//! built in; the window "renderer parameters" of that mod reads the same file for its
//! sliders, and sends a command for each change (`nirender.tune(command)` of the plugin,
//! data of an extension). The debug overlay shows the values.
//!
//! A value that was found goes into the file as the new start value: the parameters are not
//! settings, and nothing is written to a file.
//!
//! To add one: its entry in the file, and a constant with its name here. The code that
//! needs the value reads it with `get` in each frame.

/// The file of the parameters, as the MGE XE options mod has it.
const FILE: &str = include_str!("../../../assets/Data Files/mwse/mods/MGE XE Options/tunables.toml");

/// The blur of the water reflection that is sharp at the waterline: the angle of the cone
/// that a point of the water mirrors, in radians, without wind.
pub const BLUR_ANGLE: &str = "water.blur.angle";
/// The same: how much the wind adds to the angle (times the wind factor of the water).
pub const BLUR_WIND: &str = "water.blur.wind";
/// The same: the most that the blur is taller than wide, for a flat look at the water.
pub const BLUR_STRETCH: &str = "water.blur.stretch";
/// The light of a glow under water: how much faster it loses the colours that the water has
/// less of (the power of the ratio of the colours of the fog).
pub const WATER_LIGHT_COLOUR: &str = "water.light.colour";
/// The points of light of the distant lamps: the size of a point across, in world units.
pub const POINT_SIZE: &str = "lights.point.size";
/// The same: how bright a point is in the dark.
pub const POINT_STRENGTH: &str = "lights.point.strength";
/// The same: the least size of a point on the screen, across, in pixels; a point drawn larger
/// than it is gets dimmer.
pub const POINT_PIXELS: &str = "lights.point.pixels";
/// The same: the size across, in pixels, of a lamp's glowing part from which no point shows.
/// The point comes in from there to half of it.
pub const POINT_GLASS: &str = "lights.point.glass";
/// The light of the distant lamps on the land and the distant statics: a factor on the strength
/// of the darkness gate; 0 has none.
pub const LAMP_STRENGTH: &str = "lights.lamps.strength";
/// The haze of the distant lamps in the fog (D498): its strength k; 0 has none.
pub const LAMP_HAZE: &str = "lights.lamps.haze";
/// The flicker and pulse of the distant lamps' light: its depth; 0 has none.
pub const LAMP_FLICKER: &str = "lights.lamps.flicker";
/// The smoke over the distant fires and smoke effects: the largest opacity of a puff; 0 has no
/// smoke.
pub const SMOKE_STRENGTH: &str = "lights.smoke.strength";
/// The same: the rise of a column of strength 1, in world units.
pub const SMOKE_RISE: &str = "lights.smoke.rise";
/// The same: the size across of a puff at the end of its cycle, in world units.
pub const SMOKE_SIZE: &str = "lights.smoke.size";
/// The same: the drift with the wind at its most, in world units.
pub const SMOKE_DRIFT: &str = "lights.smoke.drift";
/// The distant statics: the margin of the requested ring, in whole cells beyond the draw
/// distance.
pub const STATICS_MARGIN: &str = "statics.margin";
/// The shadow on the grass: 2 ends it as the shadow of the ground (the fade at the edge of
/// the shadow map and in the fog), 1 as the Direct3D 9 path (no fade), 0 none.
pub const GRASS_SHADOW: &str = "grass.shadow";
/// The least level of detail of the distant statics that cast in the last cascade of the
/// shadow map: 2 the coarsest, 0 the level of the distance only (W437 step 2).
pub const SHADOW_FAR_LEVEL: &str = "shadow.far_level";
/// The texel snap of the shadow map ([`super::shadow::Snap::of_tunable`]): 2 from the eye
/// rounded to [`super::shadow::ANCHOR_GRID`], 1 from the world's origin, 0 none.
pub const SHADOW_SNAP: &str = "shadow.snap";
/// The receiver bias of the shadow map toward the sun, in world units.
pub const SHADOW_BIAS: &str = "shadow.bias";
/// The normal offset of the shadow's receivers, in texels of their cascade.
pub const SHADOW_NORMAL_OFFSET: &str = "shadow.normal_offset";
/// The filter of the shadow's edge: 5 the tent of 5 x 5 texels, 3 the tent of 3 x 3 texels, 1 one
/// compare.
pub const SHADOW_KERNEL: &str = "shadow.kernel";
/// The terrain casts a shadow: 1 yes (where the setting of the terrain's shadow is on), 0 no.
pub const SHADOW_TERRAIN: &str = "shadow.terrain";
/// The receiver plane of the draws of the game: 1 on (each tap of the filter compares at the
/// depth of the receiver's surface there), 0 off.
pub const SHADOW_RECEIVER_PLANE: &str = "shadow.receiver_plane";
/// The far end of cascade 0 along the view axis, in world units.
pub const SHADOW_FIRST_END: &str = "shadow.first_end";
/// The last part of each slice of the cascades where it blends with the next one.
pub const SHADOW_BLEND: &str = "shadow.blend";
/// The length of the shadows that the culls keep, in world units: how far on the sun's side of
/// a cascade's box a caster still casts into it ([`super::shadow::cull_reach`]).
pub const SHADOW_CASTER_REACH: &str = "shadow.caster_reach";
/// The frames from one drawing of the far cascades to the next ([`super::shadow::Turns`]): 1
/// draws all cascades in each frame.
pub const SHADOW_FAR_EVERY: &str = "shadow.far_every";
/// The temporal history of the sun's shadow (`shadow_temporal.rs`): 1 on, 0 off (the picture
/// without it, and no passes).
pub const SHADOW_TEMPORAL: &str = "shadow.temporal";
/// The same: the part of each frame's own shadow in the history.
pub const SHADOW_TEMPORAL_ALPHA: &str = "shadow.temporal_alpha";
/// The same: how far the shadow of a receiver may go from its own shadow of the frame toward
/// the history.
pub const SHADOW_TEMPORAL_CLAMP: &str = "shadow.temporal_clamp";
/// The light of a particle: 1 for each pixel, 0 as the original engine lights it (at the four
/// corners of its quads). It starts from the setting `distant_land.per_pixel_particles`
/// ([`Tunables::start_at`]).
pub const PARTICLES: &str = "lights.particles";
/// The length of the fade of a particle before a solid surface, as a part of its half size
/// ([`nirender_wgpu::FrameParameters::soft_particles`]); 0: none fades. It starts at 0 with the
/// setting `render.soft_particles` off.
pub const SOFT_PARTICLES: &str = "lights.particles.soft";

/// The shadows of the game's point lights (`point_light_shadows.rs`) and the lampshades: 1 on, 0 off
/// (the light of the game, no maps and no passes).
pub const POINT_LIGHT_SHADOWS: &str = "point_lights.shadows";
/// The same: how much of a lamp's light its shadow takes.
pub const POINT_LIGHT_SHADOW_STRENGTH: &str = "point_lights.shadows.strength";
/// The same: the least softness of the edge, in texels of a map.
pub const POINT_LIGHT_SHADOW_SOFT: &str = "point_lights.shadows.soft";
/// The same: the radius of the light of a lamp, in world units: the edge gets softer away from the
/// caster. 0 keeps the least softness everywhere.
pub const POINT_LIGHT_SHADOW_LIGHT_SIZE: &str = "point_lights.shadows.light_size";
/// The same: the widest edge, in degrees from the lamp, and the reads that look for the caster.
pub const POINT_LIGHT_SHADOW_WIDEST: &str = "point_lights.shadows.widest";
pub const POINT_LIGHT_SHADOW_SEARCH: &str = "point_lights.shadows.search";
/// The same: the lamps drawn again in a frame because something moved in their light.
pub const POINT_LIGHT_SHADOW_PER_FRAME: &str = "point_lights.shadows.per_frame";
/// The same: a lamp this near to the eye is drawn again at each change, beside those of a frame.
pub const POINT_LIGHT_SHADOW_CLOSE: &str = "point_lights.shadows.close";
/// The same: the lamps with a map, and the texels across a face of it. A change makes the maps again.
pub const POINT_LIGHT_SHADOW_LIGHTS: &str = "point_lights.shadows.lights";
pub const POINT_LIGHT_SHADOW_SIZE: &str = "point_lights.shadows.size";
/// The same: the reads of a map for each pixel and lamp.
pub const POINT_LIGHT_SHADOW_READS: &str = "point_lights.shadows.reads";
/// The same: how far a pixel moves toward the lamp before the read, in world units, and in texels
/// of the map.
pub const POINT_LIGHT_SHADOW_BIAS: &str = "point_lights.shadows.bias";
pub const POINT_LIGHT_SHADOW_NORMAL_OFFSET: &str = "point_lights.shadows.normal_offset";
/// The same: the seconds in which a shadow comes and goes when its lamp gets or loses a map, and
/// how many times more another lamp must matter to take the map of one that has it.
pub const POINT_LIGHT_SHADOW_FADE: &str = "point_lights.shadows.fade";
pub const POINT_LIGHT_SHADOW_KEEP: &str = "point_lights.shadows.keep";
/// The same: what is nearer to a lamp than this casts no shadow of it.
pub const POINT_LIGHT_SHADOW_NEAR: &str = "point_lights.shadows.near";
/// How dark it is where a lamp's own object covers its light (`lamp_open` of the world shader): 0 has
/// no shades, 1 takes the lamp's light, more takes other light too. It needs no shadow map, but
/// [`POINT_LIGHT_SHADOWS`] is the one switch for all that stands in the light.
pub const LAMP_SHADES: &str = "point_lights.shadows.shades";
/// The same: 1 with the bowls and stands under the lamps, 0 with only the shades above them.
pub const LAMP_SHADES_BELOW: &str = "point_lights.shadows.shades_below";
/// The same: the softness of the edge, in degrees.
pub const LAMP_SHADE_SOFT: &str = "point_lights.shadows.shades_soft";

/// A parameter. Its label is for the sliders of the options mod: this program does not read it.
struct Tunable {
    name: String,
    value: f32,
    start: f32,
    least: f32,
    most: f32,
    step: f32,
}

pub struct Tunables {
    list: Vec<Tunable>,
}

/// Reads the file: a line `[[parameter]]` starts a parameter, and the TOML lines after it, up
/// to the next such line, are its keys. The toml crate reads each parameter alone: a
/// parameter that it cannot read is left out with a line in the log, and the others stay.
/// The lines before the first parameter are not read.
fn parse(text: &str) -> Vec<Tunable> {
    // The parameters: the line number of the header in the file, and the lines after it.
    let mut blocks: Vec<(usize, String)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim() == "[[parameter]]" {
            blocks.push((index + 1, String::new()));
        } else if let Some((_, block)) = blocks.last_mut() {
            block.push_str(line);
            block.push('\n');
        }
    }

    let read = |(header, block): &(usize, String)| match block.parse::<toml::Table>() {
        Ok(keys) => Some(Tunable::from_keys(&keys)),
        Err(error) => {
            tracing::warn!("tunables.toml: the parameter at line {header} is left out: {error}");
            None
        }
    };
    blocks.iter().filter_map(read).collect()
}

/// A number of the file, an integer or a float.
fn number(value: Option<&toml::Value>) -> Option<f64> {
    let value = value?;
    value.as_float().or(value.as_integer().map(|integer| integer as f64))
}

impl Tunable {
    /// The parameter of the keys of one entry: a key that is not there, or not of its type,
    /// gives an empty text or 0.
    fn from_keys(keys: &toml::Table) -> Tunable {
        let text = |key: &str| keys.get(key).and_then(toml::Value::as_str).unwrap_or("").to_string();
        let float = |key: &str| number(keys.get(key)).unwrap_or(0.0) as f32;
        let start = float("start");
        Tunable {
            name: text("name"),
            value: start,
            start,
            least: float("least"),
            most: float("most"),
            step: float("step"),
        }
    }
}

impl Tunables {
    pub fn new() -> Tunables {
        Tunables { list: parse(FILE) }
    }

    /// The value of a parameter; 0 for a name that the file does not have (a test checks
    /// that each name of this file is there).
    pub fn get(&self, name: &str) -> f32 {
        self.list
            .iter()
            .find(|tunable| tunable.name == name)
            .map_or(0.0, |tunable| tunable.value)
    }

    /// A parameter that starts from a setting of the user's file (`lights.particles` from
    /// `per_pixel_particles`): the value and the value that `reset` gives back. A name that
    /// the file does not have does nothing.
    pub fn start_at(&mut self, name: &str, value: f32) {
        if let Some(tunable) = self.list.iter_mut().find(|tunable| tunable.name == name) {
            tunable.start = value.clamp(tunable.least, tunable.most);
            tunable.value = tunable.start;
        }
    }

    /// The three numbers of the blur that is sharp at the waterline.
    pub fn blur(&self) -> [f32; 3] {
        [self.get(BLUR_ANGLE), self.get(BLUR_WIND), self.get(BLUR_STRETCH)]
    }

    /// One command: `set <name> <value>`, `reset <name>`, or `reset all`. Returns a line
    /// for the log when a value changed, and [`None`] for a command that is not known.
    pub fn command(&mut self, text: &str) -> Option<String> {
        let mut words = text.split_whitespace();
        match (words.next()?, words.next()?, words.next()) {
            ("reset", "all", _) => {
                for tunable in &mut self.list {
                    tunable.value = tunable.start;
                }
                Some("all parameters at their start values".to_string())
            }
            ("reset", name, _) => {
                let tunable = self.list.iter_mut().find(|tunable| tunable.name == name)?;
                tunable.value = tunable.start;
                Some(format!("{} = {}", tunable.name, shown(tunable.value)))
            }
            ("set", name, Some(value)) => {
                let value = value.parse::<f32>().ok().filter(|v| v.is_finite())?;
                let tunable = self.list.iter_mut().find(|tunable| tunable.name == name)?;
                // In its range, and on a whole number of steps from the least value.
                let steps = if tunable.step > 0.0 {
                    ((value - tunable.least) / tunable.step).round() * tunable.step
                } else {
                    value - tunable.least
                };
                tunable.value = (tunable.least + steps).clamp(tunable.least, tunable.most);
                Some(format!("{} = {}", tunable.name, shown(tunable.value)))
            }
            _ => None,
        }
    }

    /// The lines of the debug overlay: each parameter with its value, and its start value
    /// when it differs.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec!["parameters   (the window of the Numidium options changes them)".to_string()];
        for tunable in &self.list {
            let start = if tunable.value == tunable.start {
                String::new()
            } else {
                format!("  (start {})", shown(tunable.start))
            };
            lines.push(format!("  {:<20} {:<8}{start}", tunable.name, shown(tunable.value)));
        }
        lines
    }
}

/// A value as a text, without the last digits that a 32-bit float adds.
fn shown(value: f32) -> f64 {
    (value as f64 * 1e6).round() / 1e6
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_has_each_parameter_of_the_code_with_a_range() {
        let tunables = Tunables::new();
        for name in [
            BLUR_ANGLE,
            BLUR_WIND,
            BLUR_STRETCH,
            WATER_LIGHT_COLOUR,
            POINT_SIZE,
            POINT_STRENGTH,
            POINT_PIXELS,
            POINT_GLASS,
            STATICS_MARGIN,
            GRASS_SHADOW,
            SHADOW_FAR_LEVEL,
            SHADOW_SNAP,
            SHADOW_BIAS,
            SHADOW_NORMAL_OFFSET,
            SHADOW_KERNEL,
            SHADOW_TERRAIN,
            SHADOW_RECEIVER_PLANE,
            SHADOW_FIRST_END,
            SHADOW_BLEND,
            SHADOW_CASTER_REACH,
            SHADOW_FAR_EVERY,
            SHADOW_TEMPORAL,
            SHADOW_TEMPORAL_ALPHA,
            SHADOW_TEMPORAL_CLAMP,
            PARTICLES,
            SOFT_PARTICLES,
            LAMP_HAZE,
            LAMP_FLICKER,
            POINT_LIGHT_SHADOWS,
            POINT_LIGHT_SHADOW_STRENGTH,
            POINT_LIGHT_SHADOW_SOFT,
            POINT_LIGHT_SHADOW_LIGHT_SIZE,
            POINT_LIGHT_SHADOW_WIDEST,
            POINT_LIGHT_SHADOW_SEARCH,
            POINT_LIGHT_SHADOW_PER_FRAME,
            POINT_LIGHT_SHADOW_CLOSE,
            POINT_LIGHT_SHADOW_LIGHTS,
            POINT_LIGHT_SHADOW_SIZE,
            POINT_LIGHT_SHADOW_READS,
            POINT_LIGHT_SHADOW_BIAS,
            POINT_LIGHT_SHADOW_NORMAL_OFFSET,
            POINT_LIGHT_SHADOW_FADE,
            POINT_LIGHT_SHADOW_KEEP,
            POINT_LIGHT_SHADOW_NEAR,
            LAMP_SHADES,
            LAMP_SHADES_BELOW,
            LAMP_SHADE_SOFT,
        ] {
            let tunable = tunables
                .list
                .iter()
                .find(|tunable| tunable.name == name)
                .unwrap_or_else(|| panic!("no parameter {name} in the file"));
            assert!(tunable.step > 0.0 && tunable.least < tunable.most, "{name} has no range");
            assert!(
                (tunable.least..=tunable.most).contains(&tunable.start),
                "{name} starts out of its range"
            );
            assert_eq!(tunable.value, tunable.start);
        }
        // Each entry of the file is complete, and no name comes two times.
        for (index, tunable) in tunables.list.iter().enumerate() {
            assert!(
                !tunable.name.is_empty() && tunable.step > 0.0,
                "entry {index} is not complete"
            );
            assert_eq!(
                tunables.list.iter().filter(|other| other.name == tunable.name).count(),
                1,
                "{} comes two times",
                tunable.name
            );
        }
        assert_eq!(tunables.blur(), [0.004, 0.18, 2.0]);
    }

    /// The shadow's history starts on, with the part 0.15 of each frame (the handover's alpha) and
    /// the clamp 0.25 around the receiver's own shadow (the plan of 2026-12-21).
    #[test]
    fn the_shadow_history_starts_on() {
        let tunables = Tunables::new();
        let range = |name: &str| {
            let tunable = tunables.list.iter().find(|tunable| tunable.name == name).unwrap();
            (tunable.start, tunable.least, tunable.most, tunable.step)
        };
        assert_eq!(range(SHADOW_TEMPORAL), (1.0, 0.0, 1.0, 1.0));
        assert_eq!(range(SHADOW_TEMPORAL_ALPHA), (0.15, 0.05, 0.5, 0.01));
        assert_eq!(range(SHADOW_TEMPORAL_CLAMP), (0.25, 0.0, 1.0, 0.05));
    }

    /// The lamps' haze starts at the owner's k 0.5 (D533), inside 0 to 2.
    #[test]
    fn the_lamp_haze_starts_at_half() {
        let tunables = Tunables::new();
        let haze = tunables.list.iter().find(|tunable| tunable.name == LAMP_HAZE).unwrap();
        assert_eq!((haze.start, haze.least, haze.most), (0.5, 0.0, 2.0));
        assert_eq!(tunables.get(LAMP_HAZE), 0.5);
    }

    /// The lamps' flicker starts at the depth of the Worldspaces fork, 0.4, inside 0 to 1.
    #[test]
    fn the_lamp_flicker_starts_at_the_forks_depth() {
        let tunables = Tunables::new();
        let flicker = tunables.list.iter().find(|tunable| tunable.name == LAMP_FLICKER).unwrap();
        assert_eq!((flicker.start, flicker.least, flicker.most), (0.4, 0.0, 1.0));
        assert_eq!(tunables.get(LAMP_FLICKER), 0.4);
    }

    #[test]
    fn the_commands_set_and_reset() {
        let mut tunables = Tunables::new();
        assert_eq!(
            tunables.command("set water.blur.wind 0.38"),
            Some("water.blur.wind = 0.38".to_string())
        );
        assert!((tunables.get(BLUR_WIND) - 0.38).abs() < 1e-6);
        // A changed value shows its start value in the overlay.
        assert!(
            tunables
                .lines()
                .iter()
                .any(|line| line.contains("water.blur.wind") && line.contains("(start 0.18)"))
        );
        assert!(tunables.command("set water.blur.angle 0.0101").is_some());
        assert!((tunables.get(BLUR_ANGLE) - 0.01).abs() < 1e-6);
        assert!(tunables.command("reset water.blur.wind").is_some());
        assert_eq!(tunables.get(BLUR_WIND), 0.18);
        assert!((tunables.get(BLUR_ANGLE) - 0.01).abs() < 1e-6);
        assert!(tunables.command("reset all").is_some());
        assert_eq!(tunables.blur(), [0.004, 0.18, 2.0]);
        assert_eq!(tunables.lines().len(), 1 + tunables.list.len());
    }

    #[test]
    fn a_value_stays_in_its_range_and_a_bad_command_does_nothing() {
        let mut tunables = Tunables::new();
        assert!(tunables.command("set water.blur.stretch 99").is_some());
        assert_eq!(tunables.get(BLUR_STRETCH), 6.0);
        assert!(tunables.command("set water.blur.angle -3").is_some());
        assert_eq!(tunables.get(BLUR_ANGLE), 0.0);
        let before = tunables.blur();
        for bad in [
            "",
            "louder",
            "set",
            "reset",
            "set no.such.name 1",
            "reset no.such.name",
            "set water.blur.wind much",
            "set water.blur.wind NaN",
            "set water.blur.wind",
        ] {
            assert_eq!(tunables.command(bad), None, "{bad}");
        }
        assert_eq!(tunables.blur(), before);
    }

    #[test]
    fn a_setting_gives_the_start_value() {
        let mut tunables = Tunables::new();
        assert_eq!(tunables.get(PARTICLES), 0.0);
        tunables.start_at(PARTICLES, 1.0);
        assert_eq!(tunables.get(PARTICLES), 1.0);
        assert!(tunables.command("set lights.particles 0").is_some());
        assert_eq!(tunables.get(PARTICLES), 0.0);
        assert!(tunables.command("reset lights.particles").is_some());
        assert_eq!(tunables.get(PARTICLES), 1.0);
        // Out of the range: clamped. An unknown name: nothing.
        tunables.start_at(PARTICLES, -7.0);
        assert_eq!(tunables.get(PARTICLES), 0.0);
        tunables.start_at("no.such.name", 1.0);
    }

    #[test]
    fn the_file_format_is_read() {
        let list = parse(
            "# a comment = with a sign\nname = \"before the first\"\n[[parameter]]\nname = \"a.b\"\nlabel = \"A label: with = signs\"\nabout = \"ignored\"\nstart = 1.5\nleast = 0\nmost = 3\nstep = 0.5\n\n[[parameter]]\nname = \"c\"\n",
        );
        assert_eq!(list.len(), 2);
        assert_eq!(
            (
                list[0].name.as_str(),
                list[0].start,
                list[0].value,
                list[0].least,
                list[0].most,
                list[0].step
            ),
            ("a.b", 1.5, 1.5, 0.0, 3.0, 0.5)
        );
        assert_eq!(list[1].name, "c");
    }

    /// A parameter with a line that the toml crate cannot read is left out; the others stay.
    #[test]
    fn a_bad_line_leaves_out_its_parameter_only() {
        let list = parse(
            "[[parameter]]\nname = \"a\"\nstart = 1\n\n[[parameter]]\nname = \"b\"\nstart = = 2\n\n[[parameter]]\nname = \"c\"\nstart = 3\n",
        );
        let read: Vec<(&str, f32)> = list.iter().map(|tunable| (tunable.name.as_str(), tunable.start)).collect();
        assert_eq!(read, [("a", 1.0), ("c", 3.0)]);
    }

    /// The MGE XE options mod reads the file as one TOML document, and keeps an entry with a
    /// name, the four numbers, a step over 0 and a range. Each entry of the file is such an
    /// entry, with a label for its slider, and this program reads each one too.
    #[test]
    fn the_options_mod_and_this_program_read_each_entry() {
        let document: toml::Table = FILE.parse().expect("the file is one TOML document");
        let entries = document["parameter"].as_array().expect("the file has parameters");
        assert_eq!(parse(FILE).len(), entries.len(), "a parameter is left out");

        for entry in entries {
            let name = entry.get("name").and_then(toml::Value::as_str);
            let [start, least, most, step] = ["start", "least", "most", "step"].map(|key| number(entry.get(key)));
            let (Some(name), Some(_), Some(least), Some(most), Some(step)) = (name, start, least, most, step) else {
                panic!("an entry is not complete: {entry:?}");
            };
            assert!(step > 0.0 && most > least, "the options mod leaves out {name}");
            let label = entry.get("label").and_then(toml::Value::as_str);
            assert!(label.is_some_and(|label| !label.is_empty()), "{name} has no label");
        }
    }
}
