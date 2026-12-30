use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

/// The commit of the tree, as the build scripts of the helper read it.
#[allow(dead_code)]
#[path = "../../build_support/build_id.rs"]
mod build_id;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let command = args.first().map(|s| s.as_str()).unwrap_or("help");

    // --max-perf wins if both are given; it is the strictly stronger request.
    let mode = if args.iter().any(|a| a == "--max-perf") {
        BuildMode::MaxPerf
    } else if args.iter().any(|a| a == "--release") {
        BuildMode::Release
    } else {
        BuildMode::Dev
    };
    let morrowind_dir = args
        .iter()
        .position(|a| a == "--morrowind-dir")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    // An unknown argument is ignored. nirender's build_set.py still gives `--direct3d9`, for older
    // commits.

    let root = workspace_root();

    if matches!(command, "build" | "dist" | "deploy") && game_runs() {
        eprintln!("Morrowind.exe is running: a build beside it can use up the memory. Close the game first.");
        process::exit(1);
    }

    match command {
        "build" => cmd_build(&root, mode),
        // The archive is a release build, as the builds of each day: it packs fast, and it
        // has the same binaries that the tests ran. `--max-perf` is for a final release.
        "dist" => cmd_dist(
            &root,
            if matches!(mode, BuildMode::MaxPerf) {
                BuildMode::MaxPerf
            } else {
                BuildMode::Release
            },
        ),
        "deploy" => cmd_deploy(&root, mode, morrowind_dir),
        "compdb" => cmd_compdb(&root),
        _ => print_usage(),
    }
}

/// The game is open. Where `tasklist` does not run, the answer is no.
fn game_runs() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq Morrowind.exe", "/NH"])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains("Morrowind.exe"))
}

fn print_usage() {
    eprintln!(concat!(
        "Usage: cargo xtask <command> [--release | --max-perf] [--morrowind-dir <path>]\n\n",
        "Commands:\n",
        "  build     Build all artifacts and mirror assets/ into bin/MSVC-<config>/\n",
        "  dist      Build --release (or --max-perf) and pack a release archive into dist/\n",
        "  deploy    Copy binaries, PDBs, and assets into the Morrowind directory\n",
        "  compdb    Generate compile_commands.json for clangd/Serena\n\n",
        "Formatting and linting are plain cargo; the 32-bit crates carry their own\n",
        "forced-target, so no wrapper is needed:\n",
        "  cargo fmt --all\n",
        "  cargo clippy --workspace -- -D warnings\n\n",
        "Build modes:\n",
        "  (default)   dev profile\n",
        "  --release   release / release-dll profiles\n",
        "  --max-perf  max-perf / max-perf-dll profiles (codegen-units=1 + fat LTO; slow)\n",
        "`dist` builds --release into MGE-XE-G7-v<version>-test.7z; with --max-perf it\n",
        "builds a final release into MGE-XE-G7-v<version>.7z (slow)."
    ));
}

#[derive(Clone, Copy)]
enum BuildMode {
    Dev,
    Release,
    MaxPerf,
}

impl BuildMode {
    /// The feature of the 32-bit DLLs' build, only for `--max-perf`.
    fn dll_feature(self) -> Option<&'static str> {
        match self {
            BuildMode::Dev | BuildMode::Release => None,
            // Cargo's lto/codegen-units do not reach the C++; this is what turns on
            // /GL + /LTCG so `--max-perf` actually affects d3d8.dll.
            BuildMode::MaxPerf => Some("d3d8/max-perf"),
        }
    }

    /// Cargo profile for the 32-bit DLLs, which keep their PDBs.
    fn dll_profile(self) -> &'static str {
        match self {
            BuildMode::Dev => "dev",
            BuildMode::Release => "release-dll",
            BuildMode::MaxPerf => "max-perf-dll",
        }
    }

    /// Cargo profile for the x64 executables.
    fn exe_profile(self) -> &'static str {
        match self {
            BuildMode::Dev => "dev",
            BuildMode::Release => "release",
            BuildMode::MaxPerf => "max-perf",
        }
    }

    /// Name used for the `bin\MSVC-*` output directory.
    fn config_name(self) -> &'static str {
        match self {
            BuildMode::Dev => "Debug",
            BuildMode::Release => "Release",
            BuildMode::MaxPerf => "MaxPerf",
        }
    }
}

/// Cargo writes `dev`-profile output to `target/<triple>/debug`; every other
/// profile's directory matches its name.
fn target_subdir(profile: &str) -> &str {
    if profile == "dev" { "debug" } else { profile }
}

fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    manifest.parent().unwrap().to_path_buf()
}

const WIN32_TARGET: &str = "i686-pc-windows-msvc";
const WINDOWS_HOST: &str = "x86_64-pc-windows-msvc";

fn cmd_compdb(root: &Path) {
    let d3d8_cpp = root.join("d3d8/cpp");
    let dinput8_cpp = root.join("dinput8/cpp");
    let dxsdk = resolve_dxsdk();
    let analysis_out = root.join("target/compdb");
    fs::create_dir_all(&analysis_out).unwrap_or_else(|e| {
        panic!(
            "failed to create compilation-database scratch directory {}: {e}",
            analysis_out.display()
        )
    });

    let d3d8_build = d3d8_analysis_build(&d3d8_cpp, &dxsdk, &analysis_out);
    let dinput8_build = dinput8_analysis_build(&analysis_out);

    let mut sources = Vec::new();
    collect_cpp_files(&d3d8_cpp, &mut sources);
    collect_cpp_files(&dinput8_cpp, &mut sources);
    sources.sort();

    let mut entries = Vec::with_capacity(sources.len());
    for source in sources {
        let build = if source.starts_with(&d3d8_cpp) {
            &d3d8_build
        } else {
            &dinput8_build
        };
        entries.push(serde_json::json!({
            "directory": root.to_string_lossy(),
            "file": source.to_string_lossy(),
            "arguments": analysis_arguments(build, &source),
        }));
    }

    let output = root.join("compile_commands.json");
    let json = serde_json::to_string_pretty(&entries).expect("compilation-database entries should always serialize");
    fs::write(&output, format!("{json}\n")).unwrap_or_else(|e| panic!("failed to write {}: {e}", output.display()));
    println!("Generated {} compilation commands at {}", entries.len(), output.display());
}

fn analysis_build(analysis_out: &Path) -> cc::Build {
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .target(WIN32_TARGET)
        .host(WINDOWS_HOST)
        .out_dir(analysis_out)
        .opt_level(0)
        .debug(true)
        .cargo_metadata(false);
    build
}

fn d3d8_analysis_build(cpp_dir: &Path, dxsdk: &Path, analysis_out: &Path) -> cc::Build {
    let mut build = analysis_build(analysis_out);
    build
        .flag("/EHsc")
        .flag("/arch:SSE2")
        .flag("/fp:fast")
        .flag("/GR-")
        .flag("/Z7")
        .define("WIN32", None)
        .define("NOMINMAX", None)
        .define("_WINDOWS", None)
        .define("_DEBUG", None)
        .include(cpp_dir)
        .include(dxsdk.join("include"));
    build
}

fn dinput8_analysis_build(analysis_out: &Path) -> cc::Build {
    let mut build = analysis_build(analysis_out);
    build
        .flag("/EHsc")
        .flag("/GR-")
        .define("WIN32", None)
        .define("DINPUT8_EXPORTS", None)
        .define("_WINDOWS", None)
        .define("_USRDLL", None)
        .define("_DEBUG", None);
    build
}

fn analysis_arguments(build: &cc::Build, source: &Path) -> Vec<String> {
    let tool = build.get_compiler();
    let mut arguments = Vec::with_capacity(tool.args().len() + 4);
    arguments.push(tool.path().to_string_lossy().into_owned());
    arguments.extend(tool.args().iter().map(|arg| arg.to_string_lossy().into_owned()));

    // clangd does not execute this command, but it does use the explicit target
    // to model pointer widths and ABI-sensitive Win32 layouts correctly.
    arguments.push(format!("--target={WIN32_TARGET}"));
    arguments.push("/c".to_string());
    arguments.push(source.to_string_lossy().into_owned());
    arguments
}

fn collect_cpp_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|e| panic!("failed to enumerate C++ sources under {}: {e}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|e| panic!("failed to read an entry under {}: {e}", dir.display()))
            .path();
        if path.is_dir() {
            collect_cpp_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "cpp") {
            out.push(path);
        }
    }
}

fn resolve_dxsdk() -> PathBuf {
    if let Ok(dir) = env::var("DXSDK_DIR") {
        let path = PathBuf::from(dir);
        if path.join("include/d3dx9.h").exists() {
            return path;
        }
    }

    let default = PathBuf::from(r"C:\Program Files (x86)\Microsoft DirectX SDK (June 2010)");
    if default.join("include/d3dx9.h").exists() {
        return default;
    }

    panic!(
        "DirectX SDK (June 2010) not found. Set DXSDK_DIR to its root or install it at {}",
        default.display()
    );
}

fn cargo() -> Command {
    Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
}

fn run(cmd: &mut Command) {
    let status = cmd.status().expect("failed to spawn cargo");
    if !status.success() {
        process::exit(status.code().unwrap_or(1));
    }
}

/// A `--config` value for cargo that keeps the folders of this machine out of the binaries.
/// rustc writes the path of each source file into a binary, for the messages of a panic.
/// The registry of cargo and the toolchain are in the folder of the user, so each binary
/// had the Windows user name in it. The value adds two `--remap-path-prefix` flags to the
/// rustflags of `triple`: the folder of the user becomes `~`, and the workspace becomes
/// `mge-xe`. Cargo joins the list to the one of `.cargo/config.toml`; the environment
/// variable RUSTFLAGS would replace that list.
fn remap_config(root: &Path, triple: &str) -> String {
    let mut flags = Vec::new();
    if let Ok(home) = env::var("USERPROFILE") {
        flags.push(format!("'--remap-path-prefix={home}=~'"));
    }
    // After the folder of the user: rustc uses the last prefix that fits a path.
    flags.push(format!("'--remap-path-prefix={}=mge-xe'", root.display()));
    format!("target.{triple}.rustflags=[{}]", flags.join(", "))
}

fn cmd_build(root: &Path, mode: BuildMode) {
    let dll_profile = mode.dll_profile();
    let exe_profile = mode.exe_profile();

    let mut dll_cmd = cargo();
    dll_cmd
        .arg("build")
        .arg("--config")
        .arg(remap_config(root, "i686-pc-windows-msvc"))
        .arg("-p")
        .arg("d3d8")
        .arg("-p")
        .arg("dinput8")
        .arg("--target")
        .arg("i686-pc-windows-msvc")
        .arg("--profile")
        .arg(dll_profile);
    if let Some(feature) = mode.dll_feature() {
        dll_cmd.arg("--features").arg(feature);
    }
    dll_cmd.current_dir(root);
    run(&mut dll_cmd);

    let mut exe_cmd = cargo();
    exe_cmd
        .arg("build")
        .arg("--config")
        .arg(remap_config(root, "x86_64-pc-windows-msvc"))
        .arg("-p")
        .arg("MGEXEgui")
        .arg("-p")
        .arg("mgeHost64")
        .arg("--target")
        .arg("x86_64-pc-windows-msvc")
        .arg("--profile")
        .arg(exe_profile)
        .current_dir(root);
    run(&mut exe_cmd);

    let out_dir = root.join("bin").join(format!("MSVC-{}", mode.config_name()));
    fs::create_dir_all(&out_dir).unwrap();

    let dll_target_dir = root.join("target/i686-pc-windows-msvc").join(target_subdir(dll_profile));
    let exe_target_dir = root.join("target/x86_64-pc-windows-msvc").join(target_subdir(exe_profile));

    let artifacts: &[(&Path, &str)] = &[
        (&dll_target_dir, "d3d8.dll"),
        (&dll_target_dir, "d3d8.pdb"),
        (&dll_target_dir, "dinput8.dll"),
        (&dll_target_dir, "dinput8.pdb"),
        (&exe_target_dir, "numidium.exe"),
        (&exe_target_dir, "numidium.pdb"),
        (&exe_target_dir, "MGEXEgui.exe"),
    ];

    for (dir, name) in artifacts {
        let src = dir.join(name);
        if src.exists() {
            fs::copy(&src, out_dir.join(name)).unwrap();
        }
    }

    // bin\MSVC-* doubles as the shareable archive, so it carries the asset tree
    // next to the binaries. mirror_dir only rewrites files that actually changed.
    mirror_dir(&root.join("assets"), &out_dir);
    stamp_core_files(root, &out_dir, &helper_build_id());
    copy_readme(root, &out_dir);
    // The nirender plugin, when its release build is there (dist builds it).
    if collect_plugin(root, &out_dir, false) {
        println!("nirender plugin collected from {}", plugin_dir(root).display());
    }

    println!("Artifacts and assets collected into {}", out_dir.display());
}

/// The repository of the nirender plugin: the sibling folder `nirender-plugin`, or the one
/// that NIRENDER_PLUGIN_DIR names; a relative value is from the workspace root, as in
/// d3d8/build.rs, so that the two read one folder.
fn plugin_dir(root: &Path) -> PathBuf {
    env::var("NIRENDER_PLUGIN_DIR")
        .map(|value| root.join(value))
        .unwrap_or_else(|_| root.parent().unwrap().join("nirender-plugin"))
}

/// The Lua files of the nirender mod that a player's install needs: `main.lua` and the files
/// that it reaches ([`reached_lua`]). The other Lua files of the mod are its test harness.
/// `noplugin.lua` is the stand-in of a run without the plugin: main.lua loads it only when a
/// run spec asks for that, and the release check (`run_own_device.py --archive`) runs the
/// archive's own main.lua, so a reference run of an archive needs it. `mgeview.lua` is the
/// harness's view of `mge` (W486): main.lua loads it only for the after-load pictures of a run
/// spec, for the same reason.
const SHIPPED_LUA: [&str; 5] = ["main.lua", "failure.lua", "notifier.lua", "noplugin.lua", "mgeview.lua"];

/// The names of the mod's files that a Lua text loads: a `dofile` of
/// `mods\\nirender\\<name>.lua` or `mods/nirender/<name>.lua`, and a `require` or `include` of
/// `nirender.<name>`. A name built at run time (`"nirender." .. spec.scenario`, the run spec of
/// a harness run) is not a file of an install, and it is not found.
fn loaded_lua(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for mark in [r"mods\\nirender\\", r"mods\nirender\", "mods/nirender/"] {
        for (at, _) in text.match_indices(mark) {
            let rest = &text[at + mark.len()..];
            if let Some(end) = rest.find(".lua") {
                names.push(format!("{}.lua", rest[..end].replace(r"\\", "/").replace('\\', "/")));
            }
        }
    }
    for call in ["require", "include"] {
        for (at, _) in text.match_indices(call) {
            let rest = text[at + call.len()..].trim_start();
            let rest = rest.strip_prefix('(').unwrap_or(rest).trim_start();
            let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
                continue;
            };
            let Some(name) = rest[1..].strip_prefix("nirender.") else {
                continue;
            };
            let Some(end) = name.find(quote) else { continue };
            if end > 0 {
                names.push(format!("{}.lua", name[..end].replace('.', "/")));
            }
        }
    }
    names
}

/// The mod's files that `main.lua` reaches: what it loads, and what those files load. `read`
/// gives the text of a file of the mod, or nothing for a file that is not there.
fn reached_lua(read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut reached = vec![String::from("main.lua")];
    let mut next = 0;
    while next < reached.len() {
        for name in read(&reached[next]).as_deref().map(loaded_lua).unwrap_or_default() {
            if !reached.contains(&name) {
                reached.push(name);
            }
        }
        next += 1;
    }
    reached
}

/// The nirender plugin into the output, as the MWSE mod that the wgpu renderer needs: the
/// DLL under `Data Files/MWSE/lib` and the files of [`SHIPPED_LUA`] under
/// `Data Files/MWSE/mods/nirender`. A file that `main.lua` reaches and the list does not name
/// stops the build, so that an archive cannot miss it. With `build`, the release build of
/// the plugin runs first. Returns false when the plugin is not there.
fn collect_plugin(root: &Path, out_dir: &Path, build: bool) -> bool {
    let plugin = plugin_dir(root);
    if !plugin.join("Cargo.toml").exists() {
        return false;
    }
    if build {
        run(cargo().arg("build").arg("--release").current_dir(&plugin));
    }
    let dll = plugin.join("target/i686-pc-windows-msvc/release/akulakhan.dll");
    let source = plugin.join("mod/MWSE/mods/nirender");
    if !dll.exists() || !source.join("main.lua").exists() {
        return false;
    }
    for name in reached_lua(|name| fs::read_to_string(source.join(name)).ok()) {
        assert!(
            SHIPPED_LUA.contains(&name.as_str()),
            "main.lua reaches {name}, which SHIPPED_LUA of xtask does not name"
        );
    }
    let lib = out_dir.join("Data Files/MWSE/lib");
    let mods = out_dir.join("Data Files/MWSE/mods/nirender");
    fs::create_dir_all(&lib).unwrap();
    fs::create_dir_all(&mods).unwrap();
    fs::copy(&dll, lib.join("akulakhan.dll")).unwrap();
    for name in SHIPPED_LUA {
        fs::copy(source.join(name), mods.join(name)).unwrap();
    }
    true
}

/// 7-Zip: on the PATH, or at its usual place.
fn seven_zip() -> PathBuf {
    let usual = PathBuf::from(r"C:\Program Files\7-Zip\7z.exe");
    if usual.exists() { usual } else { PathBuf::from("7z") }
}

/// The release archive: the binaries of `mode` plus assets, packed flat so it
/// extracts straight into a Morrowind directory.
///
/// `mode` is `Release` or `MaxPerf`. `MaxPerf` (fat LTO, one codegen unit) takes some
/// minutes more for each archive and is for a final release.
fn cmd_dist(root: &Path, mode: BuildMode) {
    cmd_build(root, mode);

    // Stage into a directory rebuilt from scratch rather than packing bin\MSVC-*
    // directly. `mirror_dir` only ever adds, so that directory keeps files that
    // assets/ has since dropped; staging fresh is what keeps them out of a release.
    let staging = root.join("target/dist-staging");
    if staging.exists() {
        fs::remove_dir_all(&staging).unwrap_or_else(|e| panic!("failed to clear {}: {e}", staging.display()));
    }
    fs::create_dir_all(&staging).unwrap();

    // PDBs are deliberately not shipped; crash reports come back as raw addresses.
    let built = root.join("bin").join(format!("MSVC-{}", mode.config_name()));
    for name in ["d3d8.dll", "dinput8.dll", "numidium.exe", "MGEXEgui.exe"] {
        let src = built.join(name);
        if !src.exists() {
            eprintln!("error: {} was not produced by the build", src.display());
            process::exit(1);
        }
        fs::copy(&src, staging.join(name)).unwrap();
    }
    mirror_dir(&root.join("assets"), &staging);
    // The core files carry the build line of the helper of the archive, and the release
    // check proves that each is the repo's file and that numidium.exe has that build id.
    let id = helper_build_id();
    stamp_core_files(root, &staging, &id);
    if let Err(problem) =
        check_core_files(root, &staging, &id).and_then(|()| check_build_id_in(&staging.join("numidium.exe"), &id))
    {
        eprintln!("error: the core files of the release: {problem}");
        process::exit(1);
    }
    println!(
        "The core files of the release: {} with the build line of {id}, equal to the repo's; numidium.exe has the id",
        wgsl_files(&staging.join(CORE_FOLDER)).len()
    );
    copy_readme(root, &staging);
    copy_docs_folder(root, &staging);
    // The wgpu renderer needs the nirender plugin: the archive carries it.
    if !collect_plugin(root, &staging, true) {
        eprintln!(
            "error: the nirender plugin was not found at {} (set NIRENDER_PLUGIN_DIR)",
            plugin_dir(root).display()
        );
        process::exit(1);
    }
    // Every part of the archive is in the staging folder now, so this sees what 7z packs.
    let fx = fx_files(&staging);
    if !fx.is_empty() {
        eprintln!("error: the release package has .fx files, which MGE XE does not read:");
        for path in &fx {
            eprintln!("  {}", path.strip_prefix(&staging).unwrap_or(path).display());
        }
        process::exit(1);
    }
    println!("The release package has no .fx file");

    let out_dir = root.join("dist");
    fs::create_dir_all(&out_dir).unwrap();
    // The name tells a release build from a max-perf build: nothing else does, when the
    // archive is not on this machine.
    let kind = if matches!(mode, BuildMode::MaxPerf) { "" } else { "-test" };
    let archive = out_dir.join(format!("MGE-XE-G7-v{}{kind}.7z", env!("CARGO_PKG_VERSION")));
    // 7-Zip refuses to overwrite entries in an existing archive the way `a` implies,
    // so a stale file would silently merge with the new one.
    if archive.exists() {
        fs::remove_file(&archive).unwrap_or_else(|e| panic!("failed to replace {}: {e}", archive.display()));
    }

    // Every top-level entry is named explicitly, from inside the staging directory,
    // so the archive holds no wrapper folder and no "./" prefixes.
    let mut pack = Command::new(seven_zip());
    pack.arg("a").arg("-t7z").arg("-mx=9").arg(&archive);
    for entry in fs::read_dir(&staging).unwrap() {
        pack.arg(entry.unwrap().file_name());
    }
    pack.current_dir(&staging);
    let status = pack.status().unwrap_or_else(|e| {
        eprintln!("error: could not run 7z: {e}\n7-Zip must be installed and on PATH.");
        process::exit(1);
    });
    if !status.success() {
        process::exit(status.code().unwrap_or(1));
    }

    let size = fs::metadata(&archive).map(|m| m.len()).unwrap_or(0);
    println!("Packed {} ({:.1} MiB)", archive.display(), size as f64 / (1024.0 * 1024.0));
}

fn cmd_deploy(root: &Path, mode: BuildMode, morrowind_dir: Option<PathBuf>) {
    let morrowind = morrowind_dir
        .or_else(|| env::var("MGE_XE_MORROWIND_DIR").ok().map(PathBuf::from))
        .or_else(|| resolve_from_local_toml(root))
        .unwrap_or_else(|| {
            eprintln!(
                "error: Morrowind directory not configured.\n\
                 Pass --morrowind-dir <path>, set MGE_XE_MORROWIND_DIR, or create\n\
                 mge-xe-local.toml at the repo root with:\n\
                 \x20 morrowind_dir = \"C:/path/to/Morrowind\""
            );
            process::exit(1);
        });

    cmd_build(root, mode);

    let config = mode.config_name();
    let src_bin = root.join("bin").join(format!("MSVC-{config}"));

    let binaries = [
        "d3d8.dll",
        "d3d8.pdb",
        "dinput8.dll",
        "dinput8.pdb",
        "numidium.exe",
        "numidium.pdb",
        "MGEXEgui.exe",
    ];
    for name in &binaries {
        let src = src_bin.join(name);
        if src.exists() {
            fs::copy(&src, morrowind.join(name)).unwrap();
        }
    }

    mirror_dir(&root.join("assets"), &morrowind);
    stamp_core_files(root, &morrowind, &helper_build_id());
    copy_readme(root, &morrowind);
    copy_docs_folder(root, &morrowind);

    println!("Deployed to {}", morrowind.display());
}

fn resolve_from_local_toml(root: &Path) -> Option<PathBuf> {
    let path = root.join("mge-xe-local.toml");
    let content = fs::read_to_string(&path).ok()?;
    for line in content.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("morrowind_dir") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let val = rest.trim().trim_matches('"').trim_matches('\'');
                if !val.is_empty() {
                    return Some(PathBuf::from(val));
                }
            }
        }
    }
    None
}

/// The folder of the core shader files below a folder that the assets are mirrored into.
const CORE_FOLDER: &str = "Data Files/shaders/core";

/// The start of the build line, the first line of each core file of the package (D652): the
/// helper uses a core file of its own build only.
const BUILD_LINE: &str = "//! core: ";

/// The build id of the helper of this tree, as `numidium.exe` has it (`build_id()` of
/// `mgeHost64/src/renderer.rs`). The version is the workspace's, as xtask's own is.
fn helper_build_id() -> String {
    format!("numidium v{} {}", env!("CARGO_PKG_VERSION"), build_id::commit())
}

/// The `.wgsl` files of `folder`, sorted by name. Empty when the folder is not there.
fn wgsl_files(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|extension| extension == "wgsl"))
        .collect();
    files.sort();
    files
}

/// The `.fx` files below `folder`, in every subfolder and with any capital letters, sorted.
/// MGE XE reads no `.fx` file (W700), so the release package must not have one.
fn fx_files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for path in fs::read_dir(&next).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("fx")) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// `text` with LF line ends.
fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Writes each core file of the repo into the core folder of `dest`, with the build line of
/// `id` first and LF line ends. The mirror of the assets copied the files without the line.
fn stamp_core_files(root: &Path, dest: &Path, id: &str) {
    let folder = dest.join(CORE_FOLDER);
    fs::create_dir_all(&folder).unwrap();
    for source in wgsl_files(&root.join("assets").join(CORE_FOLDER)) {
        let text = fs::read_to_string(&source).unwrap_or_else(|e| panic!("failed to read {}: {e}", source.display()));
        let target = folder.join(source.file_name().unwrap());
        fs::write(&target, format!("{BUILD_LINE}{id}\n{}", lf(&text)))
            .unwrap_or_else(|e| panic!("failed to write {}: {e}", target.display()));
    }
}

/// The release check of the core files in `dest`: each core file of the repo is there, with the
/// build line of `id` first and then the text of the repo's file (LF on both sides), and the
/// folder has no other `.wgsl` file.
fn check_core_files(root: &Path, dest: &Path, id: &str) -> Result<(), String> {
    let sources = wgsl_files(&root.join("assets").join(CORE_FOLDER));
    let folder = dest.join(CORE_FOLDER);
    let first_line = format!("{BUILD_LINE}{id}\n");
    for source in &sources {
        let packaged = folder.join(source.file_name().unwrap());
        let text = fs::read_to_string(&packaged).map_err(|e| format!("{}: {e}", packaged.display()))?;
        let text = lf(&text);
        let Some(rest) = text.strip_prefix(&first_line) else {
            return Err(format!("{}: the first line is not `{BUILD_LINE}{id}`", packaged.display()));
        };
        let repo = lf(&fs::read_to_string(source).map_err(|e| format!("{}: {e}", source.display()))?);
        if rest != repo {
            return Err(format!(
                "{}: the text after the build line is not the text of {}",
                packaged.display(),
                source.display()
            ));
        }
    }
    for packaged in wgsl_files(&folder) {
        if !sources.iter().any(|source| source.file_name() == packaged.file_name()) {
            return Err(format!("{}: no core file of the repo has this name", packaged.display()));
        }
    }
    Ok(())
}

/// The release check of the build line against the helper of the package: `exe` must hold the
/// build id `id` as text, as `build_id()` puts it in the program. The program of a tree with
/// changes has the id with `-dirty`: a clean `id` does not match it.
///
/// The build script of the helper reads the commit at a commit or a checkout only: after an
/// edit in a clean tree the program keeps the clean id, and this check refuses the release.
fn check_build_id_in(exe: &Path, id: &str) -> Result<(), String> {
    let bytes = fs::read(exe).map_err(|e| format!("{}: {e}", exe.display()))?;
    let has = |text: &str| bytes.windows(text.len()).any(|window| window == text.as_bytes());
    if has(id) && (id.ends_with("-dirty") || !has(&format!("{id}-dirty"))) {
        Ok(())
    } else {
        Err(format!(
            "{} does not have the build id `{id}` of the core files: commit the changes, \
             then build again",
            exe.display()
        ))
    }
}

/// The docs that ship next to the binaries: each repo path and its shipped name. The
/// destination is a shared Morrowind directory where a bare README.md would collide with
/// other mods, so each name is unique. The player docs of the renderer ship from
/// nirender-plugin (its release.py), not from here.
const SHIPPED_DOCS: [(&str, &str); 3] = [
    ("README.md", "Numidium Readme.md"),
    ("RENDERER.md", "Numidium Renderer Reference.md"),
    ("mgeHost64/POST_SHADERS.md", "Numidium Post Shaders Readme.md"),
];

/// The repo paths of the shipped docs that `root` does not have.
fn missing_docs(root: &Path) -> Vec<&'static str> {
    SHIPPED_DOCS
        .iter()
        .map(|&(name, _)| name)
        .filter(|name| !root.join(name).is_file())
        .collect()
}

/// Copies the shipped docs into `dest`. A missing doc stops the build: an archive without
/// it would still pack, and nothing else would notice the loss. Each root copy gets its
/// relative links made to name the files of [`DOCS_FOLDER`] ([`rebase_links`]).
fn copy_readme(root: &Path, dest: &Path) {
    let missing = missing_docs(root);
    if !missing.is_empty() {
        eprintln!(
            "error: the docs that ship are missing in {}: {}",
            root.display(),
            missing.join(", ")
        );
        process::exit(1);
    }
    for (name, shipped) in SHIPPED_DOCS {
        let text = fs::read_to_string(root.join(name)).unwrap_or_else(|e| panic!("failed to read {name}: {e}"));
        fs::write(dest.join(shipped), rebase_links(&text, name)).unwrap();
    }
}

/// The folder of the archive with the docs and the shader packs (W328, the owner's D1372
/// points 1 and 7). Each file keeps its repo path below it, so that the relative links
/// between the docs work there as on GitHub. The name is unique in a shared Morrowind folder.
const DOCS_FOLDER: &str = "Numidium docs";

/// The docs of [`DOCS_FOLDER`], as repo paths. Their relative links name only each other and
/// the files of the packs: the test `the_folder_docs_link_only_inside_the_folder` checks it.
const FOLDER_DOCS: [&str; 7] = [
    "README.md",
    "RENDERER.md",
    "mgeHost64/POST_SHADERS.md",
    "docs/shader-mod-reference.md",
    "docs/core-mods.md",
    "docs/water-shaders.md",
    "ports/README.md",
];

/// The shader packs of the repo: one folder `<Mod> - wgpu shaders` for each pack, laid out as
/// `Data Files`. They go into [`DOCS_FOLDER`], never into `Data Files`: packs of two versions
/// of one mod give the same files, and a player installs the one pack of the mod that is on.
const PACKS: &str = "ports";
const PACK_SUFFIX: &str = " - wgpu shaders";
/// The licence and the credits of the packs (the owner's D1374), in the packs folder.
const PACKS_LICENSE: &str = "LICENSE-shader-packs.txt";
const PACKS_CREDITS: &str = "CREDITS.txt";
/// The file of the packs folder that is for git only.
const PACKS_GIT_FILE: &str = ".gitattributes";

/// The pack folders of `root`, sorted by name.
fn pack_folders(root: &Path) -> Vec<String> {
    let mut packs: Vec<String> = fs::read_dir(root.join(PACKS))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    packs.sort();
    packs
}

/// What is wrong with the credits of the packs: a pack with no line `<pack>: ...`, and a line
/// that names a pack that is not there.
fn credits_problems(credits: &str, packs: &[String]) -> Vec<String> {
    let credited: Vec<&str> = credits
        .lines()
        .filter_map(|line| line.split_once(": ").map(|(name, _)| name))
        .filter(|name| name.ends_with(PACK_SUFFIX))
        .collect();
    let mut problems: Vec<String> = packs
        .iter()
        .filter(|pack| !credited.contains(&pack.as_str()))
        .map(|pack| format!("{PACKS_CREDITS} has no line for the pack {pack}"))
        .collect();
    problems.extend(
        credited
            .iter()
            .filter(|name| !packs.iter().any(|pack| pack == *name))
            .map(|name| format!("{PACKS_CREDITS} names {name}, which is not a pack of {PACKS}/")),
    );
    problems
}

/// The files below `folder`, as paths with `/` relative to it, sorted. Every subfolder is
/// walked.
fn files_below(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for path in fs::read_dir(&next).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
            } else if let Ok(inside) = path.strip_prefix(folder) {
                found.push(inside.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}

/// The docs of [`FOLDER_DOCS`] and the files of the packs folder (without [`PACKS_GIT_FILE`])
/// into [`DOCS_FOLDER`] of `dest`, each with its repo path. A missing doc, a missing licence
/// of the packs, or credits that do not match the packs stop the build.
fn copy_docs_folder(root: &Path, dest: &Path) {
    let mut problems: Vec<String> = FOLDER_DOCS
        .iter()
        .filter(|name| !root.join(name).is_file())
        .map(|name| format!("the doc {name} is missing"))
        .collect();
    if !root.join(PACKS).join(PACKS_LICENSE).is_file() {
        problems.push(format!("{PACKS}/{PACKS_LICENSE} is missing"));
    }
    let packs = pack_folders(root);
    match fs::read_to_string(root.join(PACKS).join(PACKS_CREDITS)) {
        Ok(credits) => problems.extend(credits_problems(&credits, &packs)),
        Err(e) => problems.push(format!("{PACKS}/{PACKS_CREDITS}: {e}")),
    }
    if !problems.is_empty() {
        eprintln!("error: the folder {DOCS_FOLDER} of the release: {}", problems.join("; "));
        process::exit(1);
    }

    let folder = dest.join(DOCS_FOLDER);
    let pack_files: Vec<String> = files_below(&root.join(PACKS))
        .into_iter()
        .filter(|path| path != PACKS_GIT_FILE)
        .map(|path| format!("{PACKS}/{path}"))
        .collect();
    for name in FOLDER_DOCS
        .iter()
        .map(|name| name.to_string())
        .chain(pack_files.iter().cloned())
    {
        let target = folder.join(&name);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(root.join(&name), &target).unwrap_or_else(|e| panic!("failed to copy {name}: {e}"));
    }
    println!(
        "{DOCS_FOLDER}: {} docs, and {} packs in {} files of {PACKS}/",
        FOLDER_DOCS.len(),
        packs.len(),
        pack_files.len()
    );
}

/// The relative link targets of a Markdown text: the text between `](` and `)`, without a
/// URL, a bare anchor or a title. Only the link test reads the targets.
#[cfg(test)]
fn relative_links(text: &str) -> Vec<&str> {
    let mut links = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        let after = &rest[at + 2..];
        let end = after.find(')').unwrap_or(after.len());
        let target = &after[..end];
        if is_relative_link(target) {
            links.push(target);
        }
        rest = &after[end..];
    }
    links
}

fn is_relative_link(target: &str) -> bool {
    !target.is_empty()
        && !target.starts_with('#')
        && !target.contains("://")
        && !target.starts_with("mailto:")
        && !target.contains(' ')
}

/// The repo path that the relative link `target` of the doc at the repo path `doc` names,
/// without its anchor; `%20` is a space.
fn link_path(doc: &str, target: &str) -> String {
    let path = target.split('#').next().unwrap_or("").replace("%20", " ");
    let mut parts: Vec<&str> = doc
        .rsplit_once('/')
        .map(|(dir, _)| dir.split('/').collect())
        .unwrap_or_default();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

/// `text` of the doc at the repo path `doc`, for its copy at the archive's root: each relative
/// link names the file in [`DOCS_FOLDER`], since the links were written for the repo's folders.
fn rebase_links(text: &str, doc: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        let (before, after) = rest.split_at(at + 2);
        out.push_str(before);
        let end = after.find(')').unwrap_or(after.len());
        let target = &after[..end];
        if is_relative_link(target) {
            let anchor = target.find('#').map(|at| &target[at..]).unwrap_or("");
            out.push_str(&format!(
                "{}/{}{anchor}",
                DOCS_FOLDER.replace(' ', "%20"),
                link_path(doc, target).replace(' ', "%20")
            ));
        } else {
            out.push_str(target);
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// Copy files from src into dest, creating subdirectories as needed.
/// Skips files that already exist with the same or newer modification time.
fn mirror_dir(src: &Path, dest: &Path) {
    let entries = match fs::read_dir(src) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let src_path = entry.path();
        let dest_path = dest.join(entry.file_name());
        if let Some(target) = link_pointing_outside(&src_path, &dest_path) {
            eprintln!(
                "warning: not updating {} - it links to {}, which is outside the source tree",
                dest_path.display(),
                target.display()
            );
            continue;
        }
        if src_path.is_dir() {
            fs::create_dir_all(&dest_path).unwrap();
            mirror_dir(&src_path, &dest_path);
        } else if should_copy(&src_path, &dest_path) {
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::copy(&src_path, &dest_path).unwrap();
        }
    }
}

/// `Some(target)` when `dest` is a symlink or junction that does not resolve back
/// to `src`.
///
/// Copying onto such a path would follow the link and truncate whatever sits at the
/// far end, in a directory the user never named. Links that do resolve back to `src`
/// are the ordinary "edit the asset in place" convenience setup, so they stay on the
/// normal path, where the timestamp/size comparison skips them anyway.
///
/// Hard links are indistinguishable from regular files here and are still followed.
fn link_pointing_outside(src: &Path, dest: &Path) -> Option<PathBuf> {
    if !fs::symlink_metadata(dest).ok()?.file_type().is_symlink() {
        return None;
    }
    let resolves_to_src = match (fs::canonicalize(src), fs::canonicalize(dest)) {
        (Ok(src), Ok(dest)) => src == dest,
        // A link that cannot be resolved - broken, or a target we cannot open - is
        // precisely the case not to write through.
        _ => false,
    };
    if resolves_to_src {
        return None;
    }
    Some(fs::read_link(dest).unwrap_or_else(|_| dest.to_path_buf()))
}

fn should_copy(src: &Path, dest: &Path) -> bool {
    let src_meta = match fs::metadata(src) {
        Ok(m) => m,
        Err(_) => return false,
    };
    let dest_meta = match fs::metadata(dest) {
        Ok(m) => m,
        Err(_) => return true,
    };
    let src_time = src_meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
    let dest_time = dest_meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
    src_time > dest_time || src_meta.len() != dest_meta.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The repo has every shipped doc, and a folder without them names each one.
    #[test]
    fn a_missing_shipped_doc_is_named() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        assert!(missing_docs(root).is_empty(), "the repo lacks {:?}", missing_docs(root));

        let empty = env::temp_dir().join(format!("xtask-docs-{}", process::id()));
        fs::create_dir_all(&empty).unwrap();
        assert_eq!(
            missing_docs(&empty),
            ["README.md", "RENDERER.md", "mgeHost64/POST_SHADERS.md"]
        );
        fs::remove_dir_all(&empty).unwrap();
    }

    /// Each relative link of a doc of the docs folder names a doc of the folder or a file of the
    /// packs, so that no link of the folder is broken in the archive (W328).
    #[test]
    fn the_folder_docs_link_only_inside_the_folder() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut outside = Vec::new();
        for doc in FOLDER_DOCS {
            let text = fs::read_to_string(root.join(doc)).unwrap();
            for target in relative_links(&text) {
                let path = link_path(doc, target);
                let inside =
                    FOLDER_DOCS.contains(&path.as_str()) || (path.starts_with("ports/") && root.join(&path).exists());
                if !inside {
                    outside.push(format!("{doc}: {target}"));
                }
            }
        }
        assert!(outside.is_empty(), "links out of {DOCS_FOLDER}: {outside:?}");
    }

    /// The root copies name the files of the docs folder; URLs, anchors and the anchor of a link
    /// stay.
    #[test]
    fn a_root_copy_links_into_the_docs_folder() {
        let text = "[a](docs/core-mods.md) [b](https://x.org/y.md) [c](#top) [d](../RENDERER.md#the-switches)";
        assert_eq!(
            rebase_links(text, "README.md"),
            "[a](Numidium%20docs/docs/core-mods.md) [b](https://x.org/y.md) [c](#top) [d](Numidium%20docs/RENDERER.md#the-switches)"
        );
        assert_eq!(
            rebase_links("[e](../docs/core-mods.md)", "mgeHost64/POST_SHADERS.md"),
            "[e](Numidium%20docs/docs/core-mods.md)"
        );
        assert_eq!(
            link_path("ports/README.md", "../docs/shader-mod-reference.md"),
            "docs/shader-mod-reference.md"
        );
    }

    /// The credits name each pack of the repo and no other; a missing line, and a line that
    /// names no pack, are named. A second line for one pack is not found.
    #[test]
    fn the_credits_name_each_pack() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let packs = pack_folders(root);
        assert!(packs.len() > 20, "{packs:?}");
        let credits = fs::read_to_string(root.join(PACKS).join(PACKS_CREDITS)).unwrap();
        assert_eq!(credits_problems(&credits, &packs), Vec::<String>::new());
        assert!(root.join(PACKS).join(PACKS_LICENSE).is_file());

        let two = vec![String::from("A - wgpu shaders"), String::from("B - wgpu shaders")];
        let text = "The packs port the shaders: see below.\nA - wgpu shaders: A, by a.\nC - wgpu shaders: C, by c.\n";
        assert_eq!(
            credits_problems(text, &two),
            [
                "CREDITS.txt has no line for the pack B - wgpu shaders",
                "CREDITS.txt names C - wgpu shaders, which is not a pack of ports/"
            ]
        );
    }

    /// The docs folder of a stage holds the docs and every file of every pack, below
    /// `Numidium docs`, and not the git file of the packs folder.
    #[test]
    fn the_docs_folder_holds_the_docs_and_the_packs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let dest = env::temp_dir().join(format!("xtask-docs-folder-{}", process::id()));
        if dest.exists() {
            fs::remove_dir_all(&dest).unwrap();
        }
        copy_docs_folder(root, &dest);
        let staged = files_below(&dest);
        for doc in FOLDER_DOCS {
            assert!(staged.contains(&format!("{DOCS_FOLDER}/{doc}")), "{doc}");
        }
        for path in files_below(&root.join(PACKS)).iter().filter(|path| *path != PACKS_GIT_FILE) {
            assert!(staged.contains(&format!("{DOCS_FOLDER}/{PACKS}/{path}")), "{path}");
        }
        assert!(
            staged.iter().all(|path| path.starts_with(&format!("{DOCS_FOLDER}/"))),
            "{staged:?}"
        );
        assert!(!staged.iter().any(|path| path.ends_with(PACKS_GIT_FILE)));
        fs::remove_dir_all(&dest).unwrap();
    }

    /// Only `--max-perf` gives the DLLs' build a feature.
    #[test]
    fn only_max_perf_has_a_feature() {
        assert_eq!(BuildMode::Dev.dll_feature(), None);
        assert_eq!(BuildMode::Release.dll_feature(), None);
        assert_eq!(BuildMode::MaxPerf.dll_feature(), Some("d3d8/max-perf"));
    }

    /// A clean stamp of the repo's core files passes the release check; a changed byte, a
    /// build line of another build, a missing file and a file that the repo does not have
    /// stop it.
    #[test]
    fn the_release_check_finds_a_change_of_a_stamped_core_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let dest = env::temp_dir().join(format!("xtask-core-stamp-{}", process::id()));
        if dest.exists() {
            fs::remove_dir_all(&dest).unwrap();
        }
        let id = "numidium v0.0.0 0123abc";
        stamp_core_files(root, &dest, id);
        let folder = dest.join(CORE_FOLDER);
        let stamped = wgsl_files(&folder);
        assert!(
            !stamped.is_empty(),
            "no core file in {}",
            root.join("assets").join(CORE_FOLDER).display()
        );
        assert_eq!(check_core_files(root, &dest, id), Ok(()));
        // A stamp of another build.
        assert!(check_core_files(root, &dest, "numidium v0.0.0 4567def").is_err());

        let first = &stamped[0];
        let text = fs::read(first).unwrap();
        let mut changed = text.clone();
        let last = changed.len() - 2;
        changed[last] ^= 0x01;
        fs::write(first, &changed).unwrap();
        let problem = check_core_files(root, &dest, id).unwrap_err();
        assert!(problem.contains(&first.display().to_string()), "{problem}");

        fs::remove_file(first).unwrap();
        assert!(check_core_files(root, &dest, id).is_err());
        fs::write(first, &text).unwrap();
        fs::write(folder.join("XE Other.wgsl"), "fn other() {}\n").unwrap();
        assert!(check_core_files(root, &dest, id).is_err());
        fs::remove_dir_all(&dest).unwrap();
    }

    /// The build id must be in the program as it is: a program of a tree with changes does
    /// not pass for the clean id.
    #[test]
    fn the_build_id_is_found_in_the_program() {
        let exe = env::temp_dir().join(format!("xtask-build-id-{}.bin", process::id()));
        fs::write(&exe, b"\0\0numidium v0.21.0 36a3ba4\0\0").unwrap();
        assert_eq!(check_build_id_in(&exe, "numidium v0.21.0 36a3ba4"), Ok(()));
        assert!(check_build_id_in(&exe, "numidium v0.21.0 36a3ba4-dirty").is_err());
        assert!(check_build_id_in(&exe, "numidium v0.21.1 36a3ba4").is_err());
        fs::write(&exe, b"\0\0numidium v0.21.0 36a3ba4-dirty\0\0").unwrap();
        assert!(check_build_id_in(&exe, "numidium v0.21.0 36a3ba4").is_err());
        assert_eq!(check_build_id_in(&exe, "numidium v0.21.0 36a3ba4-dirty"), Ok(()));
        fs::remove_file(&exe).unwrap();
    }

    #[test]
    fn the_files_that_main_lua_loads_are_found_and_shipped() {
        let main = "dofile(\"Data Files\\\\MWSE\\\\mods\\\\nirender\\\\notifier.lua\")\n\
                    dofile(\"Data Files\\\\MWSE\\\\mods\\\\nirender\\\\failure.lua\")\n";
        assert_eq!(loaded_lua(main), vec!["notifier.lua", "failure.lua"]);
        assert!(loaded_lua("print(1)").is_empty());
    }

    #[test]
    fn every_spelling_of_a_load_is_found() {
        assert_eq!(loaded_lua(r#"dofile("Data Files/MWSE/mods/nirender/a.lua")"#), vec!["a.lua"]);
        assert_eq!(
            loaded_lua(r#"dofile([[Data Files\MWSE\mods\nirender\b.lua]])"#),
            vec!["b.lua"]
        );
        assert_eq!(loaded_lua(r#"require("nirender.c")"#), vec!["c.lua"]);
        assert_eq!(loaded_lua(r#"require 'nirender.d'"#), vec!["d.lua"]);
        assert_eq!(loaded_lua(r#"include("nirender.sub.e")"#), vec!["sub/e.lua"]);
        // The harness's run spec, and the module of the plugin itself: no file of the mod.
        assert!(loaded_lua(r#"require("nirender." .. spec.scenario)"#).is_empty());
        assert!(loaded_lua(r#"include("nirender")"#).is_empty());
        assert!(loaded_lua(r#"include("akulakhan")"#).is_empty());
    }

    #[test]
    fn a_file_is_reached_through_another_file() {
        let read = |name: &str| match name {
            "main.lua" => Some(String::from(r#"require("nirender.failure")"#)),
            "failure.lua" => Some(String::from(r#"dofile("Data Files/MWSE/mods/nirender/late.lua")"#)),
            "late.lua" => Some(String::from(r#"require("nirender.failure")"#)),
            _ => None,
        };
        assert_eq!(reached_lua(read), vec!["main.lua", "failure.lua", "late.lua"]);
        // A file that is not there is still named: the list must say it.
        assert_eq!(
            reached_lua(|name| (name == "main.lua").then(|| String::from(r#"require("nirender.gone")"#))),
            vec!["main.lua", "gone.lua"]
        );
    }

    /// The plugin's own files against the list: main.lua must be there, or the test says so.
    /// `NIRENDER_PLUGIN_DIR` names a plugin that is not the sibling folder.
    #[test]
    fn the_plugins_main_lua_reaches_only_shipped_files() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let source = plugin_dir(root).join("mod/MWSE/mods/nirender");
        assert!(
            source.join("main.lua").exists(),
            "no main.lua at {}: set NIRENDER_PLUGIN_DIR",
            source.display()
        );
        for name in reached_lua(|name| fs::read_to_string(source.join(name)).ok()) {
            assert!(SHIPPED_LUA.contains(&name.as_str()), "main.lua reaches {name}");
        }
        for name in SHIPPED_LUA {
            assert!(
                source.join(name).exists(),
                "SHIPPED_LUA names {name}, which the mod does not have"
            );
        }
    }

    /// The release check finds an `.fx` file in the top folder and in subfolders, with any
    /// capital letters; other files, and a folder whose name ends in `.fx`, are no finding.
    #[test]
    fn the_release_check_finds_every_fx_file() {
        let staging = env::temp_dir().join(format!("xtask-fx-files-{}", process::id()));
        if staging.exists() {
            fs::remove_dir_all(&staging).unwrap();
        }
        fs::create_dir_all(staging.join("Sub/Deep")).unwrap();
        fs::create_dir_all(staging.join("d.fx")).unwrap();
        assert!(fx_files(&staging).is_empty());

        // In the sorted order of fx_files.
        let fx_names = ["Sub/B.FX", "Sub/Deep/c.Fx", "a.fx"];
        let other_names = ["notes.txt", "x.fxh", "fx.txt", "d.fx/e.wgsl"];
        for name in fx_names.iter().chain(&other_names) {
            fs::write(staging.join(name), "").unwrap();
        }
        let found: Vec<PathBuf> = fx_files(&staging)
            .iter()
            .map(|path| path.strip_prefix(&staging).unwrap().to_path_buf())
            .collect();
        let expected: Vec<PathBuf> = fx_names.iter().map(PathBuf::from).collect();
        assert_eq!(found, expected);

        fs::remove_dir_all(&staging).unwrap();
    }
}
