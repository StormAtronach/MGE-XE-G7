//! The last start of the game, as d3d8.dll records it at each start in
//! `mgeXE-last-start.toml` of the game folder: the renderer that the session
//! chose, the reason of the plain game, the build form and the local time.

use std::path::Path;

use rust_i18n::t;

const FILE_NAME: &str = "mgeXE-last-start.toml";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LastRenderer {
    Wgpu,
    Direct3D9,
    /// The game without MGE XE's renderer.
    Plain,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LastStart {
    pub renderer: LastRenderer,
    /// Why the session was the plain game; empty for the other renderers.
    pub reason: String,
    pub time: String,
    /// The core mods of the start, as the helper records them (`core_mods = [...]`); empty
    /// without the line.
    pub core_mods: Vec<String>,
}

/// The core mod of the grass: the looks of Remiros' Groundcover.
const GRASS_CORE_MOD: &str = "XE Mod Grass.wgsl";

impl LastStart {
    /// The file in the current folder, which is the game folder. Under Mod
    /// Organizer 2 the file lies in the overwrite folder, and MO2 shows it in
    /// the game folder. `None` when the file is missing or broken.
    pub fn load() -> Option<Self> {
        Self::load_from(Path::new(FILE_NAME))
    }

    fn load_from(path: &Path) -> Option<Self> {
        // d3d8.dll writes the reason's bytes as Windows gives them: a path in the
        // ANSI code page is no UTF-8, and must not make the whole file unreadable.
        let bytes = std::fs::read(path).ok()?;
        Self::parse(&String::from_utf8_lossy(&bytes))
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let document: toml_edit::DocumentMut = text.parse().ok()?;
        let string = |key: &str| document.get(key)?.as_str().map(str::to_owned);
        let renderer = match string("renderer")?.as_str() {
            "wgpu" => LastRenderer::Wgpu,
            "direct3d9" => LastRenderer::Direct3D9,
            "plain" => LastRenderer::Plain,
            _ => return None,
        };
        // d3d8.dll writes "player". An older developer build wrote "developer".
        if !matches!(string("build")?.as_str(), "player" | "developer") {
            return None;
        }
        Some(Self {
            renderer,
            reason: string("reason").unwrap_or_default(),
            time: string("time")?,
            core_mods: document
                .get("core_mods")
                .and_then(|item| item.as_array())
                .map(|names| names.iter().filter_map(|name| name.as_str().map(str::to_owned)).collect())
                .unwrap_or_default(),
        })
    }

    /// The line of the grass on the Distant Land tab: the grass core mod of a wgpu start, or none.
    pub fn grass_line(last: Option<&Self>) -> String {
        let loaded = last.is_some_and(|last| {
            last.renderer == LastRenderer::Wgpu && last.core_mods.iter().any(|name| name == GRASS_CORE_MOD)
        });
        if loaded {
            t!("distant.grass_core_mod", file = GRASS_CORE_MOD).into_owned()
        } else {
            t!("distant.grass_core_mod_none").into_owned()
        }
    }

    /// The core mods that the last start loaded. Only the helper of a wgpu start loads them.
    pub fn loaded_core_mods(last: Option<&Self>) -> &[String] {
        match last {
            Some(last) if last.renderer == LastRenderer::Wgpu => &last.core_mods,
            _ => &[],
        }
    }

    /// The line of the core mods for the Home page.
    pub fn core_mods_line(last: Option<&Self>) -> String {
        let loaded = Self::loaded_core_mods(last);
        if last.is_none() {
            t!("home.core_mods_no_start").into_owned()
        } else if loaded.is_empty() {
            t!("home.core_mods_none").into_owned()
        } else {
            t!("home.core_mods", names = loaded.join(", ")).into_owned()
        }
    }

    /// The line of the renderer on the Home page.
    pub fn summary(last: Option<&Self>) -> String {
        let Some(last) = last else {
            return t!("graphics.renderer.last_start_none").into_owned();
        };
        let time = last.short_time();
        match last.renderer {
            LastRenderer::Wgpu => t!("graphics.renderer.last_start_wgpu", time = time).into_owned(),
            LastRenderer::Direct3D9 => t!("graphics.renderer.last_start_direct3d9", time = time).into_owned(),
            LastRenderer::Plain => t!("graphics.renderer.last_start_plain", reason = last.reason, time = time).into_owned(),
        }
    }

    /// The time without the seconds: "2026-11-28 18:00" of "2026-11-28 18:00:00".
    fn short_time(&self) -> &str {
        self.time.get(..16).unwrap_or(&self.time)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn file(renderer: &str, reason: &str, build: &str) -> String {
        format!(
            "# The last start.\r\nrenderer = \"{renderer}\"\r\nreason = \"{reason}\"\r\nbuild = \"{build}\"\r\ntime = \"2026-11-28 18:00:00\"\r\n"
        )
    }

    #[test]
    fn the_three_renderers_read() {
        let wgpu = LastStart::parse(&file("wgpu", "", "player")).unwrap();
        assert_eq!(wgpu.renderer, LastRenderer::Wgpu);
        assert_eq!(wgpu.time, "2026-11-28 18:00:00");

        let direct3d9 = LastStart::parse(&file("direct3d9", "", "developer")).unwrap();
        assert_eq!(direct3d9.renderer, LastRenderer::Direct3D9);

        let plain = LastStart::parse(&file("plain", "MGE XE is turned off (runtime.disabled)", "developer")).unwrap();
        assert_eq!(plain.renderer, LastRenderer::Plain);
        assert_eq!(plain.reason, "MGE XE is turned off (runtime.disabled)");
        assert!(LastStart::parse(&file("plain", "x", "player")).is_some());
    }

    #[test]
    fn the_grass_line_names_the_core_mod_of_a_wgpu_start() {
        let with =
            |renderer: &str, line: &str| LastStart::parse(&format!("{}{line}\r\n", file(renderer, "", "player"))).unwrap();
        let grass = with("wgpu", "core_mods = [\"XE Mod Water.wgsl\", \"XE Mod Grass.wgsl\"]");
        assert_eq!(grass.core_mods, ["XE Mod Water.wgsl", "XE Mod Grass.wgsl"]);
        assert_eq!(
            LastStart::grass_line(Some(&grass)),
            t!("distant.grass_core_mod", file = "XE Mod Grass.wgsl")
        );
        let none = t!("distant.grass_core_mod_none");
        assert_eq!(LastStart::grass_line(Some(&with("wgpu", "core_mods = []"))), none);
        // A start of the helper before W666 records no core mods.
        assert_eq!(LastStart::grass_line(Some(&with("wgpu", ""))), none);
        // A plain start has no helper: its core mods are not the session's.
        assert_eq!(
            LastStart::grass_line(Some(&with("plain", "core_mods = [\"XE Mod Grass.wgsl\"]"))),
            none
        );
        assert_eq!(LastStart::grass_line(None), none);
    }

    /// W336 piece 6: the Home page names the core mods of a wgpu start, as the grass line does.
    #[test]
    fn the_core_mods_line_names_the_core_mods_of_a_wgpu_start() {
        let with =
            |renderer: &str, line: &str| LastStart::parse(&format!("{}{line}\r\n", file(renderer, "", "player"))).unwrap();
        let two = with("wgpu", "core_mods = [\"XE Mod Water.wgsl\", \"XE Mod Grass.wgsl\"]");
        assert_eq!(
            LastStart::core_mods_line(Some(&two)),
            t!("home.core_mods", names = "XE Mod Water.wgsl, XE Mod Grass.wgsl")
        );
        let none = t!("home.core_mods_none");
        assert_eq!(LastStart::core_mods_line(Some(&with("wgpu", "core_mods = []"))), none);
        assert_eq!(
            LastStart::core_mods_line(Some(&with("plain", "core_mods = [\"XE Mod Grass.wgsl\"]"))),
            none
        );
        assert_eq!(LastStart::core_mods_line(None), t!("home.core_mods_no_start"));
    }

    #[test]
    fn the_line_shows_the_time_without_seconds() {
        assert_eq!(
            LastStart::parse(&file("wgpu", "", "player")).unwrap().short_time(),
            "2026-11-28 18:00"
        );
        let mut odd = LastStart::parse(&file("wgpu", "", "player")).unwrap();
        odd.time = "18:00".to_owned();
        assert_eq!(odd.short_time(), "18:00");
    }

    #[test]
    fn an_escaped_reason_reads() {
        let plain = LastStart::parse(&file("plain", "the plugin refused: \\\"a\\\\b\\\"", "player")).unwrap();
        assert_eq!(plain.reason, "the plugin refused: \"a\\b\"");
    }

    #[test]
    fn a_missing_or_broken_file_is_no_start() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("mge-last-start-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join(FILE_NAME);
        assert_eq!(LastStart::load_from(&path), None);

        fs::write(&path, "renderer = \"wgpu\"\r\nbuild = ").unwrap();
        assert_eq!(LastStart::load_from(&path), None);
        fs::write(&path, file("vulkan", "", "player")).unwrap();
        assert_eq!(LastStart::load_from(&path), None);
        fs::write(&path, file("wgpu", "", "tester")).unwrap();
        assert_eq!(LastStart::load_from(&path), None);

        fs::write(&path, file("wgpu", "", "player")).unwrap();
        assert_eq!(
            LastStart::load_from(&path).map(|last| last.renderer),
            Some(LastRenderer::Wgpu)
        );

        // A reason with a Windows-1252 byte (0xE9, "e" with an accent) is no UTF-8.
        let mut ansi = file("plain", "a part is missing: C:\\\\Jeux\\\\caf", "player").into_bytes();
        let at = ansi.windows(3).position(|bytes| bytes == b"caf").unwrap() + 3;
        ansi.insert(at, 0xE9);
        fs::write(&path, ansi).unwrap();
        let plain = LastStart::load_from(&path).unwrap();
        assert_eq!(plain.renderer, LastRenderer::Plain);
        assert!(plain.reason.starts_with("a part is missing: C:\\Jeux\\caf"));
        fs::remove_dir_all(root).unwrap();
    }
}
