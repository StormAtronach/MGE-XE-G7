# Build and change the renderer

Numidium is two repositories. This page gets both of them, builds the renderer, and makes a first change.

## 1. Get the tools

- Visual Studio Build Tools with C++
- the DirectX SDK of June 2010
- Rust, through [rustup](https://rustup.rs). The repository names the exact nightly version, and rustup
  installs it.

[BUILD.md](../../BUILD.md#prerequisites) says why each one is needed.

## 2. Get the two repositories

Put them beside each other. `mgeHost64` finds the crate `nirender_wgpu` by the path `../nirender-plugin/host`,
so the names of the folders must stay.

```powershell
git clone -b feature/wgpu-renderer https://github.com/StormAtronach/MGE-XE-G7.git
git clone --recurse-submodules https://github.com/StormAtronach/nirender-plugin.git
```

| Folder | What is in it |
| --- | --- |
| `nirender-plugin/src` | the plugin `akulakhan.dll`, which runs inside the game |
| `nirender-plugin/host` | the crate `nirender_wgpu`, which draws the game's own objects |
| `MGE-XE-G7/mgeHost64` | the program `numidium.exe`, with distant land, shadows, water and post shaders |
| `MGE-XE-G7/d3d8` | the game side of MGE XE |
| `MGE-XE-G7/distantland` | the generator of distant land |

## 3. Build and test the renderer

Most changes are in `numidium.exe` only:

```powershell
cd MGE-XE-G7
cargo test -p mgeHost64
cargo build --release -p mgeHost64
```

The program is `target\release\numidium.exe`. The tests need no game. They compile every shader, and they fail
with the name and the line of a shader that is wrong.

## 4. Make a change

Open `assets/Data Files/mwse/mods/MGE XE Options/tunables.toml`. It has the numbers that shape the picture, such as
those of the water and the lights, and the program has a copy of it built in. Change a `start` value and build
again. Close the game, then copy `numidium.exe` over the one in your Morrowind folder.

Both programs must come from sources that fit together. If the records between them differ, the renderer
refuses to draw and says so. [Two programs](../guide/two-programs.md) explains the check.

## 5. Build everything

Build the plugin first, because the second command collects its files:

```powershell
cd ..\nirender-plugin
cargo build --release
cd ..\MGE-XE-G7
cargo xtask build --release
```

The result is in `bin\MSVC-Release`.

## What to read next

- [A frame from start to end](../guide/a-frame.md) shows where each part draws.
- [BUILD.md](../../BUILD.md) has every target and profile.
- [DEVELOPERS.md of the plugin](https://github.com/StormAtronach/nirender-plugin/blob/master/DEVELOPERS.md) has the
  test tools.
