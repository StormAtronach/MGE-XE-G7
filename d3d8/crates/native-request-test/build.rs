//! Compiles MGE XE's native ABI requests, its log and a stub table of MWSE for the tests.

use std::env;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let d3d8_cpp_dir = manifest_dir.join("../../cpp");
    let native = d3d8_cpp_dir.join("mwse/mwsenative.cpp");
    let log = d3d8_cpp_dir.join("support/log.cpp");
    let test = manifest_dir.join("cpp/native_request_test.cpp");

    for source in [&native, &log, &test] {
        println!("cargo:rerun-if-changed={}", source.display());
    }
    println!("cargo:rerun-if-changed={}", d3d8_cpp_dir.join("mwse/mwsenative.h").display());
    println!(
        "cargo:rerun-if-changed={}",
        d3d8_cpp_dir.join("mwse/MWSENativeApi.h").display()
    );

    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .flag("/EHsc")
        .define("WIN32", None)
        .define("NOMINMAX", None)
        .include(&d3d8_cpp_dir)
        .include(d3d8_cpp_dir.join("support"))
        .file(&native)
        .file(&log)
        .file(&test)
        .compile("mge_native_request_test");
}
