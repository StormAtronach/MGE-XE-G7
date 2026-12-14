use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use mge_config::{
    Anisotropy, AntiAliasing, AutoDistanceMode, AutoDistances, ConfigDocument, FogMode, PerPixelMode, ReflectionResolution,
    STATIC_MIN_SIZE_RANGE, ScreenshotFormat, ScreenshotSuffix, Settings, ToneCurve, VSync,
};
use rust_i18n::t;

use crate::{
    distant::DistantLandStatus,
    input::InputSettings,
    morrowind_profile::{IniSettings, MorrowindProfile},
};

pub const VERSION_NUMBER: &str = env!("CARGO_PKG_VERSION");
pub const VERSION_STRING: &str = concat!("MGE-XE G7 Fork v", env!("CARGO_PKG_VERSION"));
pub const CONFIG_SCHEMA_VERSION: u32 = mge_config::SCHEMA_VERSION;

/// Localization keys for the weather rows, in `WeatherSet::as_array` order.
pub const WEATHER_NAMES: [&str; 10] = [
    "weather.clear",
    "weather.cloudy",
    "weather.foggy",
    "weather.overcast",
    "weather.rain",
    "weather.thunderstorm",
    "weather.ashstorm",
    "weather.blight",
    "weather.snow",
    "weather.blizzard",
];

/// The GUI's live edit state.
///
/// `mge` is the `mgeXE.toml` schema itself, edited in place by the widgets.
/// There is no second copy of it and nothing to translate. The other two fields
/// are here because they are genuinely not that: `ini` is a different file, and
/// `input` is the dense per-key form the keyboard widgets index, folded back
/// into `mge.input` by [`AppSettings::persistable`].
#[derive(Clone, Debug, Default)]
pub struct AppSettings {
    pub mge: Settings,
    pub ini: IniSettings,
    pub input: InputSettings,
}

impl AppSettings {
    fn new(mge: &Settings) -> Self {
        Self {
            mge: mge.clone(),
            ini: IniSettings::default(),
            input: InputSettings::from_config(&mge.input),
        }
    }

    /// The only conversion left before a write: the keyboard editors work on
    /// dense per-key tables, the schema persists the sparse assignments.
    fn persistable(&self) -> Settings {
        let mut mge = self.mge.clone();
        mge.input = self.input.to_config();
        mge
    }

    /// The settings that are not the same as in `saved`: the mgeXE.toml paths, then the
    /// Morrowind.ini keys. The save bar shows them.
    pub fn changed_paths(&self, saved: &Self) -> Vec<String> {
        let current = self.persistable();
        let baseline = saved.persistable();
        let mut paths = if current == baseline {
            Vec::new()
        } else {
            // A setting that has a difference but no path still makes a change: the file name
            // stands for it, so that the bar does not show "all saved".
            match mge_config::changed_paths(&baseline, &current) {
                Ok(paths) if !paths.is_empty() => paths,
                _ => vec![mge_config::FILE_NAME.to_owned()],
            }
        };
        paths.extend(self.ini.changed_keys(&saved.ini).into_iter().map(str::to_owned));
        paths
    }
}

/// Makes the changes of a successful distant-land generation. The tick follows the generated
/// set, and a set with statics turns the statics on.
///
/// The tree's minimum static size only bounds the tier minimums from below, through
/// `normalize_distances`. It does not become the Far minimum, because that would replace a
/// higher value of the player.
pub fn apply_generation_result(settings: &mut Settings, status: &DistantLandStatus) {
    settings.distant_land.enabled = status.complete;
    if status.min_static_size.is_some() {
        settings.distant_land.statics = true;
    }
    normalize_distances(settings, status.min_static_size);
}

/// Horizontal FOV that preserves Morrowind's vertical view at a given screen
/// size. The engine's stock 75° is horizontal at 4:3, so a wider screen has to
/// widen the horizontal angle to keep the same vertical extent.
pub fn auto_fov_degrees(width: u32, height: u32) -> f32 {
    const BASE_FOV: f64 = 75.0;
    if width == 0 || height == 0 {
        return BASE_FOV as f32;
    }
    let aspect = f64::from(width) / f64::from(height);
    let half_base = 0.5 * BASE_FOV.to_radians();
    let fov = 2.0 * ((aspect / (4.0 / 3.0)) * half_base.tan()).atan();
    // The spinner and the schema both bound FOV to 5..=150; an extreme
    // resolution must not park an out-of-range value in the TOML.
    (fov.to_degrees() as f32).clamp(FOV_MIN, FOV_MAX)
}

pub const FOV_MIN: f32 = mge_config::FOV_RANGE.0;
pub const FOV_MAX: f32 = mge_config::FOV_RANGE.1;

/// Recompute the FOV from the screen size when Auto FOV is on. Call after
/// anything that changes either the tick or the resolution it derives from.
pub fn refresh_auto_fov(settings: &mut Settings, width: u32, height: u32) {
    if settings.gui.match_fov_to_aspect_ratio {
        settings.render.fov = auto_fov_degrees(width, height);
    }
}

/// Derive the distance and fog tiers the automatic modes own, then normalize.
pub fn update_auto_distances(settings: &mut Settings, min_static_size: Option<f32>) {
    if let Some(mode) = auto_distance_mode(settings) {
        AutoDistances::derive(mode, &settings.distant_land).apply_to(&mut settings.distant_land);
    }
    normalize_distances(settings, min_static_size);
}

/// The automatic mode that owns the derived distances, or `None` while the player sets them.
pub fn auto_distance_mode(settings: &Settings) -> Option<AutoDistanceMode> {
    if !settings.gui.auto_distances {
        return None;
    }
    // Validation bounds the mode to 0..=2; a higher value acts as the last mode, as the
    // mode list shows it.
    let index = u32::from(settings.gui.auto_distance_mode.min(2));
    AutoDistanceMode::from_index(index)
}

/// Immediate feedback while a spinner is being dragged. The cross-field
/// relationships live in `mge-config`, which is also what runs them on save, so
/// there is one copy. Per-field bounds are already on the spinners themselves.
///
/// `min_static_size` is the size the distant-land data was generated with; it
/// floors both tier minimums and is GUI-only (not in the schema).
pub fn normalize_distances(settings: &mut Settings, min_static_size: Option<f32>) {
    let distant = &mut settings.distant_land;
    if let Some(floor) = min_static_size {
        let floor = floor.clamp(STATIC_MIN_SIZE_RANGE.0, STATIC_MIN_SIZE_RANGE.1);
        distant.far_static_min_size = distant.far_static_min_size.max(floor);
        distant.very_far_static_min_size = distant.very_far_static_min_size.max(floor);
    }
    mge_config::normalize_distant_land(distant, &mut Vec::new());
}

pub struct SettingsStore {
    root: PathBuf,
    mge: ConfigDocument,
    morrowind: MorrowindProfile,
}

pub(crate) struct SaveResults {
    pub(crate) toml: Result<()>,
    pub(crate) morrowind_ini: Result<()>,
}

impl SettingsStore {
    pub fn load(root: impl Into<PathBuf>) -> Result<(Self, AppSettings)> {
        let root = root.into();
        let mge = ConfigDocument::open(root.join(mge_config::FILE_NAME));
        let morrowind = MorrowindProfile::open(&root)?;
        let mut settings = AppSettings::new(mge.settings());
        morrowind.load(&mut settings.ini)?;
        Ok((Self { root, mge, morrowind }, settings))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn morrowind(&self) -> &MorrowindProfile {
        &self.morrowind
    }

    pub fn diagnostic(&self) -> Option<&str> {
        self.mge.diagnostic()
    }

    pub fn warnings(&self) -> &[mge_config::Warning] {
        self.mge.warnings()
    }

    pub fn reload(&mut self) -> Result<AppSettings> {
        self.mge.reload()?;
        let mut settings = AppSettings::new(self.mge.settings());
        self.morrowind.load(&mut settings.ini)?;
        Ok(settings)
    }

    pub fn save(&mut self, settings: &AppSettings) -> SaveResults {
        let toml = self.save_mge(settings);
        let morrowind_ini = self.morrowind.save(&settings.ini);
        SaveResults { toml, morrowind_ini }
    }

    /// Saves one change to mgeXE.toml and nothing else: `change` edits the settings as the file
    /// has them. The live settings can hold other changes and values that the load derived;
    /// none of them is written.
    pub fn save_mge_change(&mut self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut file_settings = self.mge.settings().clone();
        change(&mut file_settings);
        self.save_mge_settings(file_settings)
    }

    /// Saves the mgeXE.toml settings only. Morrowind.ini and the registry stay as they are.
    pub fn save_mge(&mut self, settings: &AppSettings) -> Result<()> {
        self.save_mge_settings(settings.persistable())
    }

    /// The document takes `settings` only when the save works. So after a failed save, the
    /// document still has the file's settings, and a later `save_mge_change` writes no other
    /// change.
    fn save_mge_settings(&mut self, settings: Settings) -> Result<()> {
        let mut candidate = self.mge.clone();
        candidate.replace_settings(settings)?;
        candidate.save().context("save mgeXE.toml")?;
        self.mge = candidate;
        Ok(())
    }

    /// Atomically replaces and saves the generator-owned root table.
    pub fn save_generation_job(&mut self, document: &str) -> Result<()> {
        let mut candidate = self.mge.clone();
        candidate.replace_root_table_from_document(distantland::GENERATION_JOB_NAMESPACE, document)?;
        candidate.save().context("save distant-land settings in mgeXE.toml")?;
        self.mge = candidate;
        Ok(())
    }

    pub fn reset(&mut self, clear: bool) -> Result<AppSettings> {
        let mut candidate = self.mge.clone();
        candidate.reset_to_defaults(clear);
        let mut settings = AppSettings::new(candidate.settings());
        self.morrowind.load(&mut settings.ini)?;
        candidate.save().context("restore mgeXE.toml defaults")?;
        self.mge = candidate;
        Ok(settings)
    }

    pub fn import_mge(&mut self, source: &Path) -> Result<AppSettings> {
        let imported = ConfigDocument::open(source);
        if imported.state() != mge_config::OpenState::Valid {
            let detail = imported
                .diagnostic()
                .map(str::to_owned)
                .unwrap_or_else(|| t!("messages.file_missing_invalid").into_owned());
            bail!(
                "{}",
                t!(
                    "messages.import_source_failed",
                    path = source.display().to_string(),
                    error = detail
                )
            );
        }
        let mut candidate = self.mge.clone();
        candidate.replace_settings(imported.settings().clone())?;
        let mut settings = AppSettings::new(candidate.settings());
        self.morrowind.load(&mut settings.ini)?;
        candidate.save().context("import mgeXE.toml settings")?;
        self.mge = candidate;
        Ok(settings)
    }

    pub fn export_mge(&self, target: &Path, settings: &AppSettings) -> Result<()> {
        self.mge
            .write_copy(target, settings.persistable())
            .context("export mgeXE.toml")
    }
}

pub const AA_VALUES: [(AntiAliasing, &str); 4] = [
    (AntiAliasing::None, "graphics.choices.none"),
    (AntiAliasing::X2, "graphics.choices.2x"),
    (AntiAliasing::X4, "graphics.choices.4x"),
    (AntiAliasing::X8, "graphics.choices.8x"),
];
pub const VSYNC_VALUES: [(VSync, &str); 5] = [
    (VSync::Immediate, "common.choices.off"),
    (VSync::One, "common.choices.on"),
    (VSync::Two, "graphics.choices.x2"),
    (VSync::Three, "graphics.choices.x3"),
    (VSync::Four, "graphics.choices.x4"),
];
pub const ANISO_VALUES: [(Anisotropy, &str); 5] = [
    (Anisotropy::Off, "common.choices.off"),
    (Anisotropy::X2, "graphics.choices.2x"),
    (Anisotropy::X4, "graphics.choices.4x"),
    (Anisotropy::X8, "graphics.choices.8x"),
    (Anisotropy::X16, "graphics.choices.16x"),
];
pub const FOG_VALUES: [(FogMode, &str); 3] = [
    (FogMode::DepthPixel, "graphics.fog_mode.depth_pixel"),
    (FogMode::DepthVertex, "graphics.fog_mode.depth_vertex"),
    (FogMode::RangeVertex, "graphics.fog_mode.range_vertex"),
];
pub const SS_FORMAT_VALUES: [(ScreenshotFormat, &str); 5] = [
    (ScreenshotFormat::Bmp, "BMP"),
    (ScreenshotFormat::Jpeg, "JPEG"),
    (ScreenshotFormat::Dds, "DDS"),
    (ScreenshotFormat::Png, "PNG"),
    (ScreenshotFormat::Tga, "TGA"),
];
pub const SS_SUFFIX_VALUES: [(ScreenshotSuffix, &str); 4] = [
    (ScreenshotSuffix::Timestamp, "graphics.screenshots.suffix.timestamp"),
    (ScreenshotSuffix::Ordinal, "graphics.screenshots.suffix.ordinal"),
    (
        ScreenshotSuffix::CharacterOrdinal,
        "graphics.screenshots.suffix.character_ordinal",
    ),
    (
        ScreenshotSuffix::CharacterGameTimeOrdinal,
        "graphics.screenshots.suffix.character_time_ordinal",
    ),
];
pub const SS_SUFFIX_PREVIEWS: [&str; 4] = ["2020-07-04 12.50.11.808", "0048", "Player 0119", "Player, Day 71, 07.38 0030"];
pub const PPL_VALUES: [(PerPixelMode, &str); 2] = [
    (PerPixelMode::Always, "distant.lighting.always"),
    (PerPixelMode::InteriorsOnly, "distant.lighting.interiors_only"),
];
pub const TONE_CURVE_VALUES: [(ToneCurve, &str); 4] = [
    (ToneCurve::Mge, "distant.lighting.tone_curve_mge"),
    (ToneCurve::KhronosPbrNeutral, "distant.lighting.tone_curve_khronos"),
    (ToneCurve::None, "distant.lighting.tone_curve_none"),
    (ToneCurve::Agx, "distant.lighting.tone_curve_agx"),
];
pub const REFLECTION_RESOLUTION_VALUES: [(ReflectionResolution, &str); 2] = [
    (ReflectionResolution::Full, "distant.water.resolution_full"),
    (ReflectionResolution::Half, "distant.water.resolution_half"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        process::Command,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn store_root(name: &str) -> PathBuf {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("mge-gui-{name}-{nonce}"));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("Morrowind.ini"), "[General]\n").unwrap();
        root
    }

    fn store_with_toml(name: &str, toml: &str) -> PathBuf {
        let root = store_root(name);
        let source = format!("schema_version = {}\n{toml}", mge_config::SCHEMA_VERSION);
        fs::write(root.join(mge_config::FILE_NAME), source).unwrap();
        root
    }

    #[test]
    fn changed_paths_names_the_toml_paths_and_the_ini_keys() {
        let saved = AppSettings::default();
        let mut current = saved.clone();
        assert!(current.changed_paths(&saved).is_empty());

        current.mge.render.fov += 5.0;
        current.ini.show_fps = !saved.ini.show_fps;
        assert_eq!(
            current.changed_paths(&saved),
            ["render.fov", "Morrowind.ini [General] Show FPS"]
        );
    }

    /// The owner's rule for W336: the changes of a generation save with it, with no question.
    /// The player's other changes stay unsaved until the player saves them.
    #[test]
    fn a_generation_result_saves_alone_and_leaves_the_players_changes_unsaved() {
        let root = store_with_toml("generation-result", "[distant_land]\nenabled = false\n");
        let (mut store, loaded) = SettingsStore::load(&root).unwrap();
        assert!(!loaded.mge.distant_land.enabled);
        let mut saved = loaded.clone();
        let mut settings = loaded;
        settings.mge.render.fov = 100.0;

        let status = DistantLandStatus {
            complete: true,
            ..DistantLandStatus::default()
        };
        apply_generation_result(&mut settings.mge, &status);
        apply_generation_result(&mut saved.mge, &status);
        store.save_mge_change(|file| apply_generation_result(file, &status)).unwrap();

        // The player closes with "Don't save": nothing more is written.
        let written = ConfigDocument::open(root.join(mge_config::FILE_NAME));
        assert!(written.settings().distant_land.enabled);
        assert_ne!(written.settings().render.fov, 100.0);
        assert_eq!(settings.changed_paths(&saved), ["render.fov"]);
        fs::remove_dir_all(root).unwrap();
    }

    /// Verdict 1073 N3: after a failed save, a partial save writes its own change only, not the
    /// player's changes of the failed save.
    #[test]
    fn a_partial_save_after_a_failed_save_writes_only_its_change() {
        let root = store_with_toml("failed-save", "[render]\nfov = 75.0\n");
        let path = root.join(mge_config::FILE_NAME);
        let (mut store, loaded) = SettingsStore::load(&root).unwrap();
        let mut settings = loaded;
        settings.mge.render.fov = 100.0;

        let original = fs::metadata(&path).unwrap().permissions();
        let mut read_only = original.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&path, read_only).unwrap();
        let failed = store.save_mge(&settings);
        fs::set_permissions(&path, original).unwrap();
        assert!(failed.is_err(), "the save of a read-only file must fail");

        store.save_mge_change(|file| file.gui.save_on_exit = true).unwrap();
        let written = ConfigDocument::open(&path);
        assert!(written.settings().gui.save_on_exit);
        assert_eq!(written.settings().render.fov, 75.0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn auto_fov_matches_the_legacy_formula() {
        // 4:3 is the reference aspect and must return the stock FOV unchanged.
        assert!((auto_fov_degrees(1024, 768) - 75.0).abs() < 1e-3);
        // Expected values are the legacy WinForms expression evaluated in
        // double precision for 16:9, 16:10 and 21:9.
        assert!((auto_fov_degrees(1920, 1080) - 91.308_51).abs() < 1e-3);
        assert!((auto_fov_degrees(1920, 1200) - 85.277_27).abs() < 1e-3);
        assert!((auto_fov_degrees(2560, 1080) - 107.512377).abs() < 1e-3);
        // Degenerate input must not produce NaN.
        assert_eq!(auto_fov_degrees(1920, 0), 75.0);
        // Extremes stay inside the spinner/schema range.
        assert!((FOV_MIN..=FOV_MAX).contains(&auto_fov_degrees(15360, 1080)));
    }

    #[test]
    fn refresh_auto_fov_only_applies_when_enabled() {
        let mut settings = Settings::default();
        settings.gui.match_fov_to_aspect_ratio = false;
        settings.render.fov = 60.0;
        refresh_auto_fov(&mut settings, 1920, 1080);
        assert_eq!(settings.render.fov, 60.0);

        settings.gui.match_fov_to_aspect_ratio = true;
        refresh_auto_fov(&mut settings, 1920, 1080);
        assert_eq!(settings.render.fov, auto_fov_degrees(1920, 1080));
    }

    #[test]
    fn the_dense_input_tables_fold_back() {
        let mut settings = AppSettings::default();
        settings.input.remap[42] = 7;
        settings.input.triggers[1].keys[200] = true;

        let persisted = settings.persistable();
        assert_eq!(persisted.input.remap.get(&42), Some(&7));
        assert_eq!(persisted.input.triggers[0].index, 1);
    }

    #[test]
    fn generated_min_static_size_only_bounds_tier_minimums_from_below() {
        // The post-generation reconcile hands the tree's baked-in minimum to
        // `normalize_distances`, which must clamp the way the C# GUI's
        // `ValidateDistances` did: a higher user setting survives, a lower one
        // is raised. The generated value is never adopted outright.
        let mut settings = Settings::default();
        settings.distant_land.far_static_min_size = 600.0;
        settings.distant_land.very_far_static_min_size = 900.0;
        normalize_distances(&mut settings, Some(150.0));
        assert_eq!(settings.distant_land.far_static_min_size, 600.0);
        assert_eq!(settings.distant_land.very_far_static_min_size, 900.0);

        settings.distant_land.far_static_min_size = 100.0;
        normalize_distances(&mut settings, Some(150.0));
        assert_eq!(settings.distant_land.far_static_min_size, 150.0);
        // Very Far is still dragged up to at least Far.
        assert!(settings.distant_land.very_far_static_min_size >= settings.distant_land.far_static_min_size);
    }

    #[test]
    fn automatic_distances_write_concrete_renderer_values() {
        let mut settings = Settings::default();
        settings.distant_land.enabled = true;
        settings.distant_land.draw_distance = 10.0;
        update_auto_distances(&mut settings, None);
        assert_eq!(settings.distant_land.near_static_end, 4.0);
        assert!((settings.distant_land.far_static_end - 6.7).abs() < 0.00001);
        assert!((settings.distant_land.very_far_static_end - 9.8).abs() < 0.00001);
    }

    #[test]
    fn the_no_pop_mode_holds_every_static_tier_at_the_fog_end() {
        // Mode 2 exists so statics are culled only where fog has already hidden them.
        // The renderer clamps them to `cullDist = fogEnd`, so every tier ending at the
        // fog end means no tier boundary is ever reached while a static is still visible.
        let mut settings = Settings::default();
        settings.distant_land.enabled = true;
        settings.gui.auto_distances = true;
        settings.gui.auto_distance_mode = 2;
        settings.distant_land.fog.above_water_end = 7.0;
        update_auto_distances(&mut settings, None);

        // Fog-driven, like mode 1: the user's fog end survives and drives draw distance.
        assert_eq!(settings.distant_land.fog.above_water_end, 7.0);
        assert_eq!(settings.distant_land.draw_distance, 7.0);
        assert_eq!(settings.distant_land.near_static_end, 7.0);
        assert_eq!(settings.distant_land.far_static_end, 7.0);
        assert_eq!(settings.distant_land.very_far_static_end, 7.0);
    }

    /// "Set by hand" turns the automatic distances off. The derived values stay, and from
    /// then on the rule does not change them.
    #[test]
    fn set_by_hand_keeps_the_derived_values_as_the_players() {
        let mut settings = Settings::default();
        settings.distant_land.draw_distance = 12.0;
        update_auto_distances(&mut settings, None);
        let derived = AutoDistances::of(&settings.distant_land);
        assert!(auto_distance_mode(&settings).is_some());

        settings.gui.auto_distances = false;
        assert_eq!(auto_distance_mode(&settings), None);
        update_auto_distances(&mut settings, None);
        assert_eq!(AutoDistances::of(&settings.distant_land), derived);

        settings.distant_land.near_static_end = 2.0;
        update_auto_distances(&mut settings, None);
        assert_eq!(settings.distant_land.near_static_end, 2.0);
    }

    /// The GUI and the game menu's export give the same values for the same inputs.
    #[test]
    fn the_gui_uses_the_rule_of_the_export() {
        for mode in 0..=2u8 {
            let mut settings = Settings::default();
            settings.gui.auto_distance_mode = mode;
            settings.distant_land.draw_distance = 9.0;
            settings.distant_land.fog.above_water_start = 3.0;
            settings.distant_land.fog.above_water_end = 15.0;
            let mut exported = AutoDistances::default();
            // SAFETY: exported is a live local.
            let status = unsafe { mge_config::ffi::auto_distances(u32::from(mode), 9.0, 3.0, 15.0, &mut exported) };
            assert_eq!(status, mge_config::ffi::FfiStatus::Ok);

            update_auto_distances(&mut settings, None);
            assert_eq!(AutoDistances::of(&settings.distant_land), exported, "mode {mode}");
        }
    }

    #[test]
    fn reset_and_import_failures_leave_the_live_store_unchanged() {
        for action in ["reset", "import"] {
            let root = store_root(action);
            let live_path = root.join(mge_config::FILE_NAME);
            fs::write(&live_path, mge_config::DEFAULT_DOCUMENT).unwrap();
            let (mut store, displayed) = SettingsStore::load(&root).unwrap();
            let before = store.mge.settings().clone();

            let external = format!("{}\nexternal = true\n", mge_config::DEFAULT_DOCUMENT);
            fs::write(&live_path, &external).unwrap();
            let result = if action == "reset" {
                store.reset(true)
            } else {
                let import_path = root.join("import.toml");
                let mut imported = ConfigDocument::open(&import_path);
                imported.set_number("render.fov", 100.0).unwrap();
                imported.save().unwrap();
                store.import_mge(&import_path)
            };

            assert!(result.is_err());
            assert_eq!(store.mge.settings(), &before);
            assert_eq!(displayed.mge.render.fov, before.render.fov);
            assert_eq!(fs::read_to_string(&live_path).unwrap(), external);
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn export_writes_unsaved_gui_edits_without_touching_the_live_document() {
        let root = store_root("export");
        let live_path = root.join(mge_config::FILE_NAME);
        let target = root.join("export.toml");
        fs::write(&live_path, mge_config::DEFAULT_DOCUMENT).unwrap();
        let live_before = fs::read(&live_path).unwrap();
        let (store, mut settings) = SettingsStore::load(&root).unwrap();
        let stored_fov = store.mge.settings().render.fov;
        settings.mge.render.fov = 96.0;

        store.export_mge(&target, &settings).unwrap();

        assert_eq!(fs::read(&live_path).unwrap(), live_before);
        assert_eq!(store.mge.settings().render.fov, stored_fov);
        assert_eq!(ConfigDocument::open(&target).settings().render.fov, 96.0);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_toml_does_not_block_independent_morrowind_ini_updates() {
        let root = store_root("independent-ini-save");
        let live_path = root.join(mge_config::FILE_NAME);
        let malformed = "schema_version = 1\n[render\n";
        fs::write(&live_path, malformed).unwrap();

        let output = Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("config::tests::invalid_toml_does_not_block_independent_morrowind_ini_updates_child")
            .arg("--nocapture")
            .env("MGE_XE_TEST_INDEPENDENT_SAVE_ROOT", &root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "child failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(fs::read_to_string(&live_path).unwrap(), malformed);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn invalid_toml_does_not_block_independent_morrowind_ini_updates_child() {
        let Some(root) = std::env::var_os("MGE_XE_TEST_INDEPENDENT_SAVE_ROOT") else {
            return;
        };
        let root = PathBuf::from(root);
        std::env::set_current_dir(&root).unwrap();
        let (mut store, mut settings) = SettingsStore::load(&root).unwrap();
        settings.ini.screenshots = true;

        let results = store.save(&settings);

        assert!(results.toml.is_err());
        assert!(results.morrowind_ini.is_ok());
        let mut reloaded = AppSettings::default();
        store.morrowind.load(&mut reloaded.ini).unwrap();
        assert!(reloaded.ini.screenshots);
    }
}
