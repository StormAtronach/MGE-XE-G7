//! The parts of the renderer that a test leaves out, changed while the game runs. A tool for a
//! test, never a setting of a player: the command comes only from `nirender.tune(command)`, it is
//! not in `tunables.toml` (whose entries the MGE XE options show as sliders), and nothing is saved.
//!
//! `skip <part>,<part>,...` leaves those parts out ([`PARTS`]); `skip none` leaves none out.
//!
//! A command is held until the end of the frame in which it came ([`LiveParts::end_frame`]): the
//! next frame draws all its views with one set. Without a command, the set is that of
//! `MGE_XE_SKIP`.

/// The parts that a test can leave out, by the word of `MGE_XE_SKIP` and of the command `skip`.
pub const PARTS: [&str; 8] = ["water", "terrain", "statics", "grass", "blend", "glows", "lamps", "smoke"];

/// The name of the change of a frame that a command of this module made
/// ([`super::Extension::frame_changed`]).
pub const CHANGE: &str = "a tune of the parts left out for a test";

/// The bit of a part in a set, or [`None`] for a word that is not a part.
pub fn bit(part: &str) -> Option<u32> {
    PARTS.iter().position(|name| *name == part).map(|index| 1 << index)
}

/// The words of a command, split at commas and spaces, as a set of parts: 0 for the one word
/// "none"; `Err` with the first word that is not a part, or with nothing for no word.
fn parts_in(rest: &str) -> Result<u32, String> {
    let words: Vec<&str> = rest.split([',', ' ']).filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return Err(String::new());
    }
    if words == ["none"] {
        return Ok(0);
    }
    words
        .iter()
        .try_fold(0, |set, word| bit(word).map(|bit| set | bit).ok_or_else(|| word.to_string()))
}

/// The rest of a command that starts with the word `name`, or [`None`] for another command.
fn after_word<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(name)?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}

/// The set of `MGE_XE_SKIP`'s text: its words split at commas; a word that is not a part is left
/// out, as the switch did before.
pub fn set_of_switch(text: &str) -> u32 {
    text.split(',')
        .filter_map(|word| bit(word.trim()))
        .fold(0, |set, bit| set | bit)
}

/// The parts of a set as a text, in the order of [`PARTS`]; "none" for the empty set.
pub fn text_of(set: u32) -> String {
    let names: Vec<&str> = PARTS
        .iter()
        .enumerate()
        .filter(|(index, _)| set & (1 << index) != 0)
        .map(|(_, name)| *name)
        .collect();
    if names.is_empty() {
        "none".to_string()
    } else {
        names.join(",")
    }
}

/// The command's state. The renderer takes the set that comes in force at the end of a frame
/// ([`LiveParts::end_frame`]).
pub struct LiveParts {
    /// The set of `MGE_XE_SKIP`.
    start: u32,
    /// The set in force: the frames draw without these parts.
    now: u32,
    /// The set of a command of this frame, for the end of the frame.
    held: Option<u32>,
}

impl LiveParts {
    pub fn new(start: u32) -> LiveParts {
        LiveParts {
            start,
            now: start,
            held: None,
        }
    }

    /// One command. Returns the line for the log, or [`None`] for a command of another kind (the
    /// parameters of `tunables.toml`).
    pub fn command(&mut self, text: &str) -> Option<String> {
        let rest = after_word(text.trim(), "skip")?;
        Some(match parts_in(rest) {
            Ok(set) => {
                self.held = Some(set);
                format!("skip {}, from the next frame", text_of(set))
            }
            Err(word) if word.is_empty() => {
                format!(
                    "skip: refused, no part; the set stays {}",
                    text_of(self.held.unwrap_or(self.now))
                )
            }
            Err(word) => format!(
                "skip {rest}: refused, '{word}' is not a part ({} or none); the set stays {}",
                PARTS.join(", "),
                text_of(self.held.unwrap_or(self.now))
            ),
        })
    }

    /// The end of a frame: a held set comes in force. Returns the new set when it differs from
    /// the set before, else [`None`].
    pub fn end_frame(&mut self) -> Option<u32> {
        let set = self.held.take()?;
        let before = std::mem::replace(&mut self.now, set);
        (set != before).then_some(set)
    }

    /// The lines of the debug overlay: the set, when a command changed it from its start.
    pub fn lines(&self) -> Vec<String> {
        if self.now == self.start {
            return Vec::new();
        }
        vec![format!("skip: {}   (start {})", text_of(self.now), text_of(self.start))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn water_grass() -> u32 {
        bit("water").unwrap() | bit("grass").unwrap()
    }

    #[test]
    fn the_switch_gives_its_parts_and_drops_other_words() {
        assert_eq!(set_of_switch(""), 0);
        assert_eq!(set_of_switch("water, grass,nothing"), water_grass());
        assert_eq!(text_of(set_of_switch("lamps,water")), "water,lamps");
        assert_eq!(text_of(0), "none");
    }

    /// Without a command the set stays that of the switch: no picture changes.
    #[test]
    fn without_a_command_the_set_is_the_switchs() {
        let mut parts = LiveParts::new(water_grass());
        assert_eq!(parts.end_frame(), None);
        assert_eq!(parts.now(), water_grass());
        assert!(parts.lines().is_empty());
        let mut none = LiveParts::new(0);
        assert_eq!(none.end_frame(), None);
        assert_eq!(none.now(), 0);
    }

    /// What the hold rule needs of a set: a command, the set in force, the end of a frame.
    trait Frames {
        fn command(&mut self, text: &str);
        fn now(&self) -> u32;
        fn end_frame(&mut self);
    }

    impl Frames for LiveParts {
        fn command(&mut self, text: &str) {
            LiveParts::command(self, text);
        }
        fn now(&self) -> u32 {
            self.now
        }
        fn end_frame(&mut self) {
            LiveParts::end_frame(self);
        }
    }

    /// The rule: a command leaves the set of its frame as it was, and the set changes at the end
    /// of that frame; a frame with no command changes nothing.
    fn holds_until_the_end_of_the_frame(parts: &mut impl Frames) -> bool {
        parts.command("skip water, grass");
        let held = parts.now() == 0;
        parts.end_frame();
        let in_force = parts.now() == water_grass();
        parts.end_frame();
        let stays = parts.now() == water_grass();
        parts.command("skip none");
        let held_again = parts.now() == water_grass();
        parts.end_frame();
        held && in_force && stays && held_again && parts.now() == 0
    }

    #[test]
    fn a_set_comes_in_force_at_the_end_of_the_frame() {
        assert!(holds_until_the_end_of_the_frame(&mut LiveParts::new(0)));
    }

    /// The null of the test above: a plant that puts the set in force at the command fails it.
    #[test]
    fn a_set_in_force_at_the_command_fails_the_rule() {
        struct AtOnce(LiveParts);
        impl Frames for AtOnce {
            fn command(&mut self, text: &str) {
                self.0.command(text);
                self.0.end_frame();
            }
            fn now(&self) -> u32 {
                self.0.now
            }
            fn end_frame(&mut self) {}
        }
        assert!(!holds_until_the_end_of_the_frame(&mut AtOnce(LiveParts::new(0))));
    }

    /// The last command of a frame wins; a same set reports no change.
    #[test]
    fn the_last_command_of_a_frame_wins() {
        let mut parts = LiveParts::new(0);
        parts.command("skip water");
        parts.command("skip grass");
        assert_eq!(parts.end_frame(), bit("grass"));
        parts.command("skip grass");
        assert_eq!(parts.end_frame(), None);
    }

    /// A word that is not a part refuses the whole command, and the set stays.
    #[test]
    fn an_unknown_part_is_refused_and_the_set_stays() {
        let mut parts = LiveParts::new(water_grass());
        let line = parts.command("skip water,sky").unwrap();
        assert!(line.contains("refused") && line.contains("'sky'"), "{line}");
        assert!(parts.command("skip ").unwrap().contains("refused"));
        assert_eq!(parts.end_frame(), None);
        assert_eq!(parts.now(), water_grass());
        // The null: a parser that kept the known words would have changed the set.
        assert_ne!(set_of_switch("water,sky"), water_grass());
    }

    /// A set that differs from the start shows in the overlay, and the start's set does not.
    #[test]
    fn the_overlay_shows_a_set_that_differs_from_the_start() {
        let mut parts = LiveParts::new(bit("blend").unwrap());
        parts.command("skip none");
        parts.end_frame();
        assert_eq!(parts.lines(), ["skip: none   (start blend)"]);
        parts.command("skip blend");
        assert_eq!(parts.end_frame(), bit("blend"));
        assert!(parts.lines().is_empty());
    }

    /// Other commands go to the parameters.
    #[test]
    fn other_commands_are_not_taken() {
        let mut parts = LiveParts::new(0);
        assert_eq!(parts.command("set water.blur.angle 0.01"), None);
        assert_eq!(parts.command("reset water.blur.angle"), None);
        assert_eq!(parts.command("skipper water"), None);
        assert_eq!(parts.command("reset all"), None);
    }
}
