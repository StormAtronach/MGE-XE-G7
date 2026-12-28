//! Gives the crate a digest of the generator's own source (`DISTANTLAND_CODE`): the start check
//! trusts its note of the last check (`checked_inputs.rs`) only from the same code. A change of the
//! renderer alone does not change it.

use std::path::{Path, PathBuf};

fn files_below(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).expect("the source folder is readable") {
        let path = entry.expect("the source folder is readable").path();
        if path.is_dir() {
            files_below(&path, files);
        } else {
            files.push(path);
        }
    }
}

fn main() {
    // The lock file has the versions of the crates that parse the plugins, meshes and textures.
    let mut files = ["Cargo.toml", "build.rs", "../Cargo.lock"].map(PathBuf::from).to_vec();
    for folder in ["src", "crates"] {
        println!("cargo:rerun-if-changed={folder}");
        files_below(Path::new(folder), &mut files);
    }
    files.sort();
    let mut hasher = blake3::Hasher::new();
    for file in &files {
        println!("cargo:rerun-if-changed={}", file.display());
        let bytes = std::fs::read(file).expect("a source file is readable");
        hasher.update(file.to_string_lossy().as_bytes());
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    println!("cargo:rustc-env=DISTANTLAND_CODE={}", hasher.finalize().to_hex());
}
