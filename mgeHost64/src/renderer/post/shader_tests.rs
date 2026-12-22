//! The shaders of the chain itself (split from post.rs by W804).
use super::*;

/// The shaders of the chain itself compile as the device checks them: the depth frame,
/// the blit of a picture, its form with the store of "mge", and the debug tint.
#[test]
fn the_shaders_of_the_chain_are_valid() {
    let check = crate::renderer::shader_check::check;
    check("post depth", &format!("{}{DEPTH_SHADER}", nirender_wgpu::depth::wgsl())).unwrap();
    check("post hdr", BLIT_SHADER).unwrap();
    check("post blit", &stored_blit_source()).unwrap();
    check("post debug", &debug_blit_source()).unwrap();
    let stored = crate::renderer::shader_check::assert_entry_returns_through_the_store;
    stored("post blit", &stored_blit_source(), "fs");
    stored("post debug", &debug_blit_source(), "fs");
}

/// The tone step at the end (W766 commit 6) compiles for the two global curves. The copy into
/// `lastshader` has the store of "mge" in "mge" and the tone step in a global mode, with the
/// curve of the mode.
#[test]
fn the_tone_step_at_the_end_is_valid_and_takes_the_curve_of_the_mode() {
    let check = crate::renderer::shader_check::check;
    for choice in [1.0, 2.0, 3.0] {
        let source = tone_blit_source(choice);
        check("tone step", &source).unwrap();
        assert_eq!(source.matches(&format!("const TONE_CHOICE: f32 = {choice:?};")).count(), 1);
        assert_eq!(source.matches("tone_step(TONE_CHOICE, c.rgb)").count(), 1);
        assert_eq!(lastshader_source(Some(choice)), source);
    }
    assert_eq!(lastshader_source(None), stored_blit_source());
}

/// Each picture is toned once (W766 commit 6). In a global mode the main view's copy into
/// `lastshader` takes the tone step and a place's copy takes the store of "mge" (the main
/// view tones a mirror when it shows it). In "mge" both take the store of "mge".
#[test]
fn the_main_view_tones_its_lastshader_and_a_place_does_not() {
    for (tone, main) in [(None, None), (Some(1.0), Some(1.0)), (Some(2.0), Some(2.0))] {
        assert_eq!(lastshader_tone(true, tone), main, "main view, {tone:?}");
        assert_eq!(lastshader_tone(false, tone), None, "place, {tone:?}");
    }
    assert_eq!(lastshader_source(lastshader_tone(false, Some(1.0))), stored_blit_source());
}
