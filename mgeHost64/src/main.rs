#![windows_subsystem = "windows"]

use std::process;

mod abi;
mod config;
mod distant_land_key;
mod error;
mod land_process;
mod logging;
mod renderer;
mod startup_generation;
#[cfg(test)]
mod test_support;
mod win;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Four modes. With `--live <name>` the process is the wgpu renderer: the nirender plugin
/// launches it, and it draws the stream of the shared memory with that name in the window of the
/// game until the stream ends. With `--replay <capture file> <picture.png> [--frame N]` it draws a
/// capture file into a picture, with the distant land of the current folder: the same picture
/// each time, for a test. `--distant-land-key --config <mgeXE.toml>` prints the key of a distant
/// land and ends ([`distant_land_key`]): no window, no log. `--prepare-distant-land` checks the
/// distant land of the current folder, makes it when it is out of date, and ends ([`land_process`]).
/// Without one of the four it ends with exit code 2: the IPC host mode that `d3d8.dll` once
/// started without an option is gone.
fn main() {
    let mut arguments: Vec<String> = std::env::args().collect();
    if let Some(at) = arguments.iter().position(|argument| argument == distant_land_key::OPTION) {
        process::exit(distant_land_key::run(&arguments[at + 1..]));
    }
    if arguments.iter().any(|argument| argument == land_process::OPTION) {
        process::exit(land_process::run());
    }
    if arguments.iter().any(|argument| argument == "--live") {
        renderer::run(arguments);
        return;
    }
    if let Some(at) = arguments.iter().position(|argument| argument == "--replay") {
        arguments.remove(at);
        renderer::run(arguments);
        return;
    }
    eprintln!(
        "numidium: no mode. The nirender plugin starts it with --live <name of the shared memory>; \
         a test with --replay <capture file> <picture.png>, {} --config <mgeXE.toml>, or {}",
        distant_land_key::OPTION,
        land_process::OPTION
    );
    process::exit(2);
}
