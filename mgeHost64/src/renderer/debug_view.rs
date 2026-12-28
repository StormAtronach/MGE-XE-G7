//! The debug view of the frame: the one shader view that is on (at most one, with its term
//! for the water and the post chain) and the set of line sources. Every input sets this one
//! value: the tunes `debug view <name> [term]`, `debug view off` and `debug lines <name>
//! on|off` (Lua `nirender.debug.view` and `nirender.debug.lines` send them), the debug word
//! of the Settings record (`mge.render.lightDebug`, bit 0: the lights view), and in a replay
//! the arguments `--debug-view <name> [term]` and `--debug-lines <name,name>`.
//!
//! A replay takes its view only from its arguments: the view is pinned there, and a tune or
//! a Settings record of the capture does not change it. So one capture serves every view.

use nirender_wgpu::debug_lines::{LineSources, UnknownSource, view_id};

/// A shader view.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum View {
    #[default]
    None,
    /// A draw lit for each pixel shows only the light it takes, without its material, its
    /// textures and the fog.
    Lights,
    /// The draw shader colours each pixel by the layer of the shadow map that serves it (red
    /// the first, green the second, blue the third, yellow the fourth, a mix of two in a blend
    /// band, black past the last, grey a draw without the shadow test), darker where the map
    /// shadows the pixel.
    ShadowLayers,
    /// The shadow map, drawn small over the frame.
    ShadowMap,
    /// One term of the water's shader (`water_color` of the built-in water only).
    Water(f32),
    /// One term of the post chain: 1 tints the result, 2 shows the linear depth.
    Post(f32),
    /// Each draw writes the part of the fog that it applied, as grey (black no fog, white all
    /// fog); the sky and the clouds are blue. The passes that would add to the grey or change
    /// it are left out while it is on ([`FOG_VIEW_OUT`]).
    Fog,
    /// Each draw writes only the light that it gives of itself: its emissive colour, its glow map,
    /// or all of it for a draw that adds to the picture. The rest is black and still covers what is
    /// behind it. It is what a bloom of the scene's own lights would start from.
    Glow,
}

/// Why a pass is left out with the view `fog`: the glows of the distant lights and the caustics
/// of the sea add to the picture, the blend mixes the near scene into the distant land's
/// colour, and the post chain changes the picture.
pub const FOG_VIEW_OUT: &str = "left out by the debug view fog";

/// Why a pass is left out with the view `glow`: as with `fog`, but the glows of the distant lights
/// stay, because they are light.
pub const GLOW_VIEW_OUT: &str = "left out by the debug view glow";

/// The overlay line of the view `glow`: the passes that it leaves out.
pub const GLOW_VIEW_LINE: &str = "debug view glow: sea caustics, blend and post chain left out";

/// The overlay line of the view `fog`: the passes that it leaves out.
pub const FOG_VIEW_LINE: &str = "debug view fog: glows, sea caustics, blend and post chain left out";

impl View {
    /// The names of the views, in the order of their ids (1 to 7).
    const NAMES: [&'static str; 7] = ["lights", "shadow-layers", "shadow-map", "water", "post", "fog", "glow"];

    /// The view of a name and its term. The water and the post chain take a term above 0;
    /// the other views take none.
    pub fn parse(name: &str, term: Option<&str>) -> Result<View, String> {
        let term = term.map(|text| {
            text.parse::<f32>()
                .ok()
                .filter(|term| term.is_finite() && *term > 0.0)
                .ok_or_else(|| format!("the term {text:?} is not a number above 0"))
        });
        let view = match (name, term) {
            ("lights", None) => View::Lights,
            ("shadow-layers", None) => View::ShadowLayers,
            ("shadow-map", None) => View::ShadowMap,
            ("water", Some(term)) => View::Water(term?),
            ("post", Some(term)) => View::Post(term?),
            ("fog", None) => View::Fog,
            ("glow", None) => View::Glow,
            ("water" | "post", None) => return Err(format!("the view {name} takes a term")),
            ("lights" | "shadow-layers" | "shadow-map" | "fog" | "glow", Some(_)) => {
                return Err(format!("the view {name} takes no term"));
            }
            _ => return Err(format!("no view is named {name:?} (the views: {})", View::NAMES.join(", "))),
        };
        Ok(view)
    }

    /// The id of the view ([`view_id`]): 0 none, then 1 to 7 in the order of [`View::NAMES`].
    pub fn id(self) -> u32 {
        match self {
            View::None => view_id::NONE,
            View::Lights => view_id::LIGHTS,
            View::ShadowLayers => view_id::SHADOW_LAYERS,
            View::ShadowMap => view_id::SHADOW_MAP,
            View::Water(_) => view_id::WATER,
            View::Post(_) => view_id::POST,
            View::Fog => view_id::FOG,
            View::Glow => view_id::GLOW,
        }
    }

    /// The view as the tune names it.
    fn describe(self) -> String {
        match self {
            View::None => "off".to_owned(),
            View::Water(term) | View::Post(term) => format!("{} {term}", View::NAMES[self.id() as usize - 1]),
            _ => View::NAMES[self.id() as usize - 1].to_owned(),
        }
    }
}

/// The debug view of the frame and its inputs.
#[derive(Clone, Debug, Default)]
pub struct DebugView {
    pub view: View,
    pub lines: LineSources,
    /// A replay: only its arguments set the view.
    pinned: bool,
    /// The lights bit of the last Settings record; `None` before the first record.
    settings_lights: Option<bool>,
}

impl DebugView {
    /// The view of a session. A replay (`pinned`) takes `--debug-view` and `--debug-lines` out
    /// of the arguments, so the crate does not see them; a live session has no such arguments.
    pub fn from_arguments(arguments: &mut Vec<String>, pinned: bool) -> Result<DebugView, String> {
        let mut debug = DebugView {
            pinned,
            ..DebugView::default()
        };
        while let Some(at) = arguments
            .iter()
            .position(|argument| argument == "--debug-view" || argument == "--debug-lines")
        {
            if !pinned {
                return Err(format!("{} is an argument of a replay", arguments[at]));
            }
            let flag = arguments.remove(at);
            let value = (at < arguments.len())
                .then(|| arguments.remove(at))
                .ok_or_else(|| format!("{flag} takes a name"))?;
            if flag == "--debug-lines" {
                debug.lines = LineSources::parse_list(&value).map_err(|problem| problem.to_string())?;
                continue;
            }
            let term = (matches!(value.as_str(), "water" | "post") && at < arguments.len()).then(|| arguments.remove(at));
            debug.view = View::parse(&value, term.as_deref())?;
        }
        Ok(debug)
    }

    pub fn shadow_layers(&self) -> bool {
        self.view == View::ShadowLayers
    }

    pub fn shadow_map(&self) -> bool {
        self.view == View::ShadowMap
    }

    /// The view `fog`: the world shader's variant, the debug lane of the view group, and the
    /// passes left out ([`FOG_VIEW_OUT`]).
    pub fn fog(&self) -> bool {
        self.view == View::Fog
    }

    pub fn glow(&self) -> bool {
        self.view == View::Glow
    }

    /// Why the frame leaves out the passes that would change the picture of the view `fog` or
    /// `glow`, or nothing with another view.
    pub fn leaves_out(&self) -> Option<&'static str> {
        match self.view {
            View::Fog => Some(FOG_VIEW_OUT),
            View::Glow => Some(GLOW_VIEW_OUT),
            _ => None,
        }
    }

    /// The overlay line of the view `fog` or `glow`.
    pub fn left_out_line(&self) -> Option<&'static str> {
        match self.view {
            View::Fog => Some(FOG_VIEW_LINE),
            View::Glow => Some(GLOW_VIEW_LINE),
            _ => None,
        }
    }

    /// The id of the frame's view for the crate (`FrameParameters::debug_view`). The view of
    /// the shadow layers shows the layers of the frame's shadow map: a frame without the map
    /// has no layers, so it has no view and draws as normal play.
    pub fn frame_id(&self, shadow_in_frame: bool) -> u32 {
        if self.shadow_layers() && !shadow_in_frame {
            return view_id::NONE;
        }
        self.view.id()
    }

    /// The term of the water's view, 0 when it is off.
    pub fn water_term(&self) -> f32 {
        if let View::Water(term) = self.view { term } else { 0.0 }
    }

    /// The term of the post chain's view, 0 when it is off.
    pub fn post_term(&self) -> f32 {
        if let View::Post(term) = self.view { term } else { 0.0 }
    }

    /// The tune `debug view ...` or `debug lines ...` (the text after `debug `). Returns the
    /// line for the log.
    pub fn tune(&mut self, text: &str) -> String {
        if self.pinned {
            return format!("tune: debug {text}: a replay takes its view from its arguments");
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        let problem = match words.as_slice() {
            ["view", "off"] => {
                self.view = View::None;
                None
            }
            ["view", name] => View::parse(name, None).map(|view| self.view = view).err(),
            ["view", name, term] => View::parse(name, Some(*term)).map(|view| self.view = view).err(),
            ["lines", name, state @ ("on" | "off")] => match LineSources::from_name(name) {
                Some(source) => {
                    self.lines.set(source, *state == "on");
                    None
                }
                None => Some(UnknownSource((*name).to_owned()).to_string()),
            },
            _ => Some("not view <name> [term], view off or lines <name> on|off".to_owned()),
        };
        match problem {
            Some(problem) => format!("tune: debug {text}: {problem}"),
            None => format!("tune: debug view {}, lines {}", self.view.describe(), self.lines_text()),
        }
    }

    /// The debug word of a Settings record (`mge.render.lightDebug`): only bit 0, the lights
    /// view, and only when it changes, so a record sent for another setting keeps a view that
    /// a tune set. The first record of a session counts as a change only when its bit is 1.
    /// The bit going off clears only the lights view.
    pub fn settings_word(&mut self, word: u32) {
        let lights = word & SETTINGS_DEBUG_LIGHT != 0;
        let before = self.settings_lights.replace(lights);
        if self.pinned || before == Some(lights) {
            return;
        }
        if lights {
            self.view = View::Lights;
        } else if before.is_some() && self.view == View::Lights {
            self.view = View::None;
        }
    }

    fn lines_text(&self) -> String {
        let names: Vec<&str> = self.lines.names().collect();
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(",")
        }
    }
}

/// `Settings::debug`: the bit of the lights view (`mge.render.lightDebug`,
/// `FixedFunctionShader::lightDebug`).
pub const SETTINGS_DEBUG_LIGHT: u32 = 1;

/// The colours of the boxes of the four cascades (the line source `shadow-boxes`): those of the
/// cascades in the view `shadow-layers`, from the near one: red, green, blue and yellow.
pub const SHADOW_BOX_COLORS: [[u8; 4]; 4] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255]];

/// The overlay line of the line source `shadow-boxes`, while it is on: what it draws in the
/// frame, or why it draws nothing.
pub fn shadow_boxes_line(lines: LineSources, shadow_in_frame: bool) -> Option<String> {
    if !lines.contains(LineSources::SHADOW_BOXES) {
        return None;
    }
    Some(if shadow_in_frame {
        "debug lines: shadow boxes: the cascades from the near one red, green, blue and yellow, on top".to_owned()
    } else {
        "debug lines: shadow boxes: none, no shadow pass in this frame".to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The overlay names the shadow boxes only while their source is on, and says why a frame
    /// has none.
    #[test]
    fn the_shadow_boxes_line_follows_the_source_and_the_shadow_pass() {
        assert_eq!(shadow_boxes_line(LineSources::NONE, true), None);
        assert_eq!(shadow_boxes_line(LineSources::LIGHTS, true), None);
        let with = shadow_boxes_line(LineSources::SHADOW_BOXES, true).unwrap();
        assert!(with.contains("near one red"), "{with}");
        let without = shadow_boxes_line(LineSources::SHADOW_BOXES, false).unwrap();
        assert!(without.contains("no shadow pass"), "{without}");
    }

    /// The boxes take the colours of the cascades in the view `shadow-layers` (the world
    /// shader's VIEW_SHADOW_LAYERS branch: red, green, blue and yellow from the near one).
    #[test]
    fn the_shadow_boxes_have_the_colours_of_the_layers_view() {
        let shader = super::super::draw_shade();
        let colors: Vec<String> = SHADOW_BOX_COLORS
            .iter()
            .map(|c| {
                let f = |v: u8| if v == 255 { "1.0" } else { "0.0" };
                format!("vec3f({}, {}, {}),", f(c[0]), f(c[1]), f(c[2]))
            })
            .collect();
        let list = format!(
            "let colors = array<vec3f, 5>(\n            {}\n            vec3f(0.0),",
            colors.join("\n            ")
        );
        assert!(shader.contains(&list), "{list}");
    }

    fn arguments(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn names_parse() {
        assert_eq!(View::parse("lights", None), Ok(View::Lights));
        assert_eq!(View::parse("shadow-layers", None), Ok(View::ShadowLayers));
        assert_eq!(View::parse("shadow-map", None), Ok(View::ShadowMap));
        assert_eq!(View::parse("water", Some("3")), Ok(View::Water(3.0)));
        assert_eq!(View::parse("post", Some("2")), Ok(View::Post(2.0)));
        assert!(View::parse("water", None).is_err());
        assert!(View::parse("water", Some("0")).is_err());
        assert!(View::parse("post", Some("x")).is_err());
        assert!(View::parse("lights", Some("1")).is_err());
        assert!(View::parse("light", None).is_err());
        assert_eq!(View::parse("fog", None), Ok(View::Fog));
        assert!(View::parse("fog", Some("1")).is_err());
        assert_eq!(View::Fog.describe(), "fog");
        assert_eq!(View::parse("glow", None), Ok(View::Glow));
        assert!(View::parse("glow", Some("1")).is_err());
        for (id, name) in View::NAMES.iter().enumerate() {
            let term = matches!(*name, "water" | "post").then_some("1");
            assert_eq!(View::parse(name, term).unwrap().id(), id as u32 + 1);
        }
    }

    #[test]
    fn replay_arguments_are_taken_out() {
        let mut list = arguments("numidium.exe a.cap b.png --debug-view water 4 --frame 3 --debug-lines lights,bounds");
        let debug = DebugView::from_arguments(&mut list, true).unwrap();
        assert_eq!(debug.view, View::Water(4.0));
        assert_eq!(debug.lines, LineSources::from_bits(1 | 4));
        assert_eq!(list, arguments("numidium.exe a.cap b.png --frame 3"));

        let mut list = arguments("x --debug-view lights");
        assert_eq!(DebugView::from_arguments(&mut list, true).unwrap().view, View::Lights);
        assert!(DebugView::from_arguments(&mut arguments("x --debug-view water"), true).is_err());
        assert!(DebugView::from_arguments(&mut arguments("x --debug-view"), true).is_err());
        assert!(DebugView::from_arguments(&mut arguments("x --debug-lines wires"), true).is_err());
        assert!(DebugView::from_arguments(&mut arguments("x --live ring --debug-view lights"), false).is_err());
        let mut list = arguments("x --live ring");
        assert_eq!(DebugView::from_arguments(&mut list, false).unwrap().view, View::None);
        assert_eq!(list, arguments("x --live ring"));
    }

    #[test]
    fn tunes_set_the_view() {
        let mut debug = DebugView::default();
        debug.tune("view shadow-layers");
        assert!(debug.shadow_layers());
        debug.tune("view post 2");
        assert_eq!(debug.post_term(), 2.0);
        assert_eq!(debug.water_term(), 0.0);
        debug.tune("lines lights on");
        debug.tune("lines shadow-boxes on");
        debug.tune("lines lights off");
        assert_eq!(debug.lines, LineSources::SHADOW_BOXES);
        assert!(debug.tune("view nothing").contains("no view"));
        assert_eq!(debug.view, View::Post(2.0));
        assert!(debug.tune("lines wires on").contains("wires"));
        debug.tune("view off");
        assert_eq!(debug.view, View::None);
    }

    #[test]
    fn a_pinned_view_ignores_the_capture() {
        let mut debug = DebugView::from_arguments(&mut arguments("x --debug-view shadow-map"), true).unwrap();
        debug.tune("view lights");
        debug.tune("lines lights on");
        debug.settings_word(SETTINGS_DEBUG_LIGHT);
        debug.settings_word(0);
        assert_eq!(debug.view, View::ShadowMap);
        assert!(debug.lines.is_empty());
    }

    #[test]
    fn the_first_settings_record() {
        // A first record with the bit 0 keeps a view that a tune set before it.
        let mut debug = DebugView::default();
        debug.tune("view water 2");
        debug.settings_word(0);
        assert_eq!(debug.view, View::Water(2.0));
        // A first record with the bit 1 sets the lights view.
        let mut debug = DebugView::default();
        debug.settings_word(SETTINGS_DEBUG_LIGHT);
        assert_eq!(debug.view, View::Lights);
    }

    #[test]
    fn the_settings_bit_acts_on_its_edges() {
        let mut debug = DebugView::default();
        debug.settings_word(0);
        debug.tune("view shadow-map");
        // A record for another setting: the same bit, no change.
        debug.settings_word(0);
        assert!(debug.shadow_map());
        // 0 to 1: the lights view.
        debug.settings_word(SETTINGS_DEBUG_LIGHT | 2);
        assert_eq!(debug.view, View::Lights);
        // The other bits are not views.
        debug.settings_word(SETTINGS_DEBUG_LIGHT);
        assert_eq!(debug.view, View::Lights);
        // 1 to 0 clears the lights view.
        debug.settings_word(0);
        assert_eq!(debug.view, View::None);
        // 1 to 0 keeps another view.
        debug.settings_word(SETTINGS_DEBUG_LIGHT);
        debug.tune("view shadow-layers");
        debug.settings_word(0);
        assert!(debug.shadow_layers());
    }

    /// The view of the shadow layers reaches the crate only in a frame with the shadow map;
    /// the other views do not depend on the map.
    #[test]
    fn the_layers_view_needs_the_shadow_map_of_the_frame() {
        let mut debug = DebugView::default();
        debug.tune("view shadow-layers");
        assert_eq!(debug.frame_id(true), view_id::SHADOW_LAYERS);
        assert_eq!(debug.frame_id(false), view_id::NONE);
        debug.tune("view lights");
        assert_eq!(debug.frame_id(false), view_id::LIGHTS);
        debug.tune("view water 1");
        assert_eq!(debug.frame_id(false), view_id::WATER);
    }

    /// The view `fog` is the world shader's variant of its id, and only it turns on the debug
    /// lane of the view group: no other view, and no view, leaves the lane at 0.
    #[test]
    fn the_fog_view_is_a_world_variant_and_the_only_lane() {
        let mut debug = DebugView::default();
        assert!(!debug.fog());
        assert_eq!(crate::renderer::view::fog_view_lane(debug.fog(), debug.glow()), [0.0; 4]);
        debug.tune("view fog");
        assert!(debug.fog());
        assert_eq!(debug.frame_id(false), view_id::FOG);
        assert_eq!(nirender_wgpu::debug_lines::world_variant(debug.frame_id(false)), view_id::FOG);
        assert_eq!(crate::renderer::view::fog_view_lane(debug.fog(), debug.glow())[0], 1.0);
        for other in ["view lights", "view shadow-map", "view water 5", "view post 2", "view off"] {
            debug.tune(other);
            assert!(!debug.fog(), "{other}");
            assert_eq!(
                crate::renderer::view::fog_view_lane(debug.fog(), debug.glow()),
                [0.0; 4],
                "{other}"
            );
        }
    }
}
