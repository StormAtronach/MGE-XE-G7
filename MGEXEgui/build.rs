fn main() {
    println!("cargo:rerun-if-changed=AppIcon.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=locales");

    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut resource = winres::WindowsResource::new();
        resource.set_icon("AppIcon.ico");
        // Task Manager and the taskbar show this name.
        resource.set("FileDescription", "Numidium");
        resource.set("ProductName", "Numidium");
        resource.set_manifest_file("app.manifest");
        resource.compile().expect("failed to compile MGEXEgui Windows resources");
    }

    // The GUI starts from the game folder, where graphics mods put their own d3d9.dll,
    // dxgi.dll or opengl32.dll. None of these is a KnownDLL, so the loader would take the
    // game folder's copy for the static imports. 0x800 (LOAD_LIBRARY_SEARCH_SYSTEM32)
    // makes the loader resolve the static imports from System32 only.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
}
