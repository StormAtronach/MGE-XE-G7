# Errors

This page lists the messages that a player or a shader author can see, with the cause and the fix of
each one. Search the page for a few words of your message. A word in angle brackets, such as `<name>`,
stands for a part that changes.

A message shows in one of these places:

| Place | What it has |
| --- | --- |
| A message box | An error that keeps Numidium from starting or stops it. |
| `mgeXE.log` | The game side. The lines of `akulakhan.dll` start with `akulakhan.dll: `. |
| `nirender-host.log` | The renderer: shaders, core mods, distant land, the graphics card. A renderer that starts again in the same session writes `nirender-host-restart<n>.log`. |
| `mgeXE-shaders.txt` | The result of each post shader, with the errors. |
| The F10 panel | Distant land that is off, and core mods that failed on the graphics card. |

All the files are in the Morrowind folder. The
[help page for players](https://github.com/StormAtronach/nirender-plugin/blob/master/docs/TROUBLESHOOTING.md)
says how to turn Numidium off and on, and how to report a problem.

## Starting the game

### Numidium is not in use in this session

The box starts with this text, then gives the cause. The game runs with its own graphics. The log line
in `mgeXE.log` starts with `!! wgpu renderer: not in use`.

| Cause in the box | Fix |
| --- | --- |
| `A part of Numidium is missing: <part>.` | Install Numidium again. A virus scanner can remove its programs. If the part is `MWSE.dll (it is there, but it did not load)`, the file is damaged or something that it needs is missing. |
| `MWSE is turned off in Numidium's settings.` | Set `mwse_disabled = false` below `[runtime]` in `mgeXE.toml`. |
| `This MWSE.dll does not have MWSE's native interface, version <n>, which the renderer needs.` | Put back the `MWSE.dll` of the Numidium archive. Do not run `MWSE-Update.exe`, because it installs the public `MWSE.dll`. |
| `MWSE refused a function that the renderer needs: <name>.` | Read `MWSE.log`. |
| `The plugin of Numidium (akulakhan.dll) did not start.` | Install Numidium again. `Data Files\MWSE\lib\akulakhan.dll` is missing, does not load, or is from another version. |
| `The plugin of Numidium (akulakhan.dll) refused: <cause>.` | Read the cause and the lines of `akulakhan.dll` in `mgeXE.log`. If the cause says that the Lua mod of Numidium did not run, install Numidium again, then look in `MWSE.log`. |

After a load, the game can also show one of these messages:

- `MGE XE: Numidium is off for this session. The cause: <cause>.` The plugin refused. The full list of
  causes is in `MWSE.log`.
- `MGE XE: Numidium is off for this session. The cause is the Morrowind Code Patch option "<option>"
  (<state>): change it with the Code Patch, or tell us.` That option changes a function that the
  renderer replaces.
- `MGE XE: Numidium is not in use.` Numidium is turned off, or a box or `mgeXE.log` gave the cause. To
  turn it on, close the game and start `MGEXEgui.exe`. On the page **Game and help**, open **Fix a
  problem**, clear **Disable Numidium in-game**, and save.

### Numidium could not start: its plugin (akulakhan.dll) refused

The full first line is `Numidium could not start: its plugin (akulakhan.dll) refused after it had
changed the game's code. The game closes now.` The plugin found a problem too late to go back to the
normal graphics. For example, another mod changed a function that the renderer replaces. The cause is
in `mgeXE.log`, in the line that starts with `!! wgpu renderer: akulakhan.dll refused after`.

### The parts of Numidium do not match

The files come from different versions. The box names two of them, with the format that each one writes
or reads. Install `akulakhan.dll`, `numidium.exe` and `d3d8.dll` from one archive.

### Numidium cannot use this graphics device

Numidium tries Vulkan and Direct3D 12, and the box has a line for each one that says what is missing.
If the box says `Update the graphics driver.`, do that first. If it does not, the graphics card cannot
run Numidium.

### Numidium cannot start on this graphics device, or cannot open its window

If the next line says `The graphics driver gave no answer for <n> s (<backend>: <step>).`, update the
graphics driver. `Numidium cannot open its window: <error>.` names the error of the window. Start the
game again, and report the error if it comes back.

### Numidium (numidium.exe) did not start

Windows did not start the renderer. The game tries to save, and the box says if it could.

| Second line of the box | Fix |
| --- | --- |
| `Windows gave no shared memory for its stream. Other programs can use too much memory.` | Close other programs. |
| `The program is not there. Another program can take the file away, a virus scanner for example.` | Look in the quarantine of the virus scanner, then install Numidium again. |
| `Windows could not start it: <text> (error <n>).` | Fix what the text says. A virus scanner can hold the file. |

### Numidium (numidium.exe) has stopped

The renderer ended while the game ran. The second line gives the cause. For a crash, a stall or a lost
graphics device, the game first starts the renderer again, up to three times in a row, with the
message `Numidium, the renderer, <cause> and starts again.` The box shows when that does not help.

| Cause | Exit code | What to do |
| --- | --- | --- |
| `ended without a reason` | 0 | Another program or a person ended it. |
| `crashed` | another number | Report it. Add the minidump if the box names one. |
| `stalled for <n> s`, `did not answer for <n> s` | 30, 31 | Report it. |
| `is an older build than akulakhan.dll` | 32 | Install all the parts from one archive. |
| `stalled for <n> s while the disk held its writes` | 33 | Close programs that use the disk. |
| `lost its graphics device` | 34 | Update the graphics driver. |

The box also says what happened to your game. `The game was saved as "<save>".` names the save to load.
`No save was possible <why>.` means that the last normal save is the newest one.

## Post shaders

The renderer checks each shader of the list and each shader that a mod loads. A shader that fails is
left out, and the other shaders run. The result is in `mgeXE-shaders.txt` and, with the prefix `post:`,
in `nirender-host.log`. The game also shows a result after you reload a shader in the in-game options.

### The file is missing

| Text | Where |
| --- | --- |
| `!! Post shader <path> missing` | `mgeXE.log` |
| `post: no file <name>.wgsl; skipped` | `nirender-host.log` |
| `The wgpu renderer has no file <name>.wgsl.` | `mgeXE-shaders.txt` |

Put the file in `Data Files/shaders/XEshaders/`, with the name that the list has. An old `.fx` shader
does not run: see [from HLSL to WGSL](migration/hlsl-to-wgsl.md).

### The first lines are not right

`The first lines of <name>.wgsl (the lines with //!) are not right: <problem>` shows in
`mgeXE-shaders.txt`. In `nirender-host.log` the text is `post: the shader file <name>.wgsl is not used:
<problem>`. The [header keys](shader-mod-reference.md#header-keys) list what each line takes.

| Problem | Cause and fix |
| --- | --- |
| ``no line `//! interface: mge-xe-wgsl 1` at its start`` | The line must be in the first block of `//!` lines. An invisible byte order mark at the start of the file also gives this message in Numidium 0.8.5 and older: save the file as UTF-8 without it. |
| ``the interface `<text>` is not mge-xe-wgsl 1`` | The file is a water shader or a core mod, or it needs another version of Numidium. |
| ``no line `//! passes: ...` with the fragment functions`` | Add the line with the name of each pass. |
| ``the line `<line>` has no `key: value` `` | Each `//!` line needs a colon. Use `//` for a comment. |
| ``the key `<key>` is not known in this file`` | Correct the spelling of the key. |
| ``the category `<name>` is not known`` | Use a category of the reference. |
| ``the priority adjust `<text>` is not a number``, ``the flags `<text>` are not a number``, `` `<text>` is not true or false`` | Correct the value. |
| `more than 10 textures` | A shader can name at most 10 textures. |
| ``the word `<word>` of the pass <name> is not known (/N or f16)`` | Only a scale and `f16` can follow the name of a pass. |
| ``the scale `<word>` of the pass <name> is not /N with N 1 or more`` | Use a whole number, such as `/2`. |
| ``the variable `<text>` is not `name type` `` | Write the name, then the type. |
| ``the type `<type>` of the variable <name> is not f32, vec2, vec3 or vec4`` | Use one of the four types. |
| `the size of the variable <name> is not [N]` | Write the size of an array as a number in square brackets. |
| ``the value `<text>` of the variable <name> is not a number`` | Correct the default value. |
| `the variable <name> is named twice`, `the setting <name> is named twice` | Remove one of them. |
| `the variable <name> is past the 256 places of a shader: <n> come before it` | Use fewer variables or shorter arrays: each variable takes one place, and each item of an array one. |
| ``the setting <name> is not a variable of the line `variables` `` | A setting must also be in the line `variables`. |
| `the setting <name> is not a variable of type f32` | A setting is always one `f32`. |

A blank line ends the header. The renderer does not read a `//!` line after it and gives no message.

### The shader does not compile

`post: the shader <name> does not compile; skipped` shows in `nirender-host.log`, with the error of the
shader compiler. The line numbers there count the code that Numidium puts before yours. The first line
of the message says where your file starts. In `mgeXE-shaders.txt` the numbers are the lines of your
file, so read that one first.

These causes are common:

- A variable has a name that the shader language or Numidium already uses. See
  [names that are taken](shader-mod-reference.md#names-that-are-taken).
- A variable is past the 256 places of a shader. Each item of an array takes one place. Numidium
  0.8.5 and older say `Accessing index <n> is out of`, about code that you did not write.
- A name of the old shader language is still in the code, such as `lerp` or `float4`.

### The shader runs, but something is wrong

These lines do not stop the shader, and `mgeXE-shaders.txt` still says `ok`. They are in
`nirender-host.log`.

| Text | Cause and fix |
| --- | --- |
| `post: the texture <file> of the shader <name> was not read (<problem>); black` | The texture is missing or has a format that the renderer does not read. Put it in `Data Files/textures/`, or save it as a DDS or TGA file. |
| `post: <name>: a mod sets variables that the shader does not have here: <names>` | A Lua mod was made for another version of the shader. Update both. |
| ``post: the last pass of the shader <name> is not `@fragment fn <pass>(in: Quad) -> @location(0) vec4f {` of its own; its picture stays in 8 bits`` | Write the first line of the last pass in this form, on one line. The shader works, but smooth gradients can show bands. |
| `post: <problem>; the shaders get a flat wave texture` | The wave texture of Numidium is missing or damaged. Install Numidium again. |

### The reload in the game shows an error

- `the shader does not compile.` The reason follows, and the full text is in `MWSE.log`. This text also
  shows for a missing file and for a wrong header.
- `no answer from the renderer, so the result is not known.` Look in `mgeXE-shaders.txt`.
- `The shader was not reloaded. See mgeXE.log.` The game side could not read the file.

## Water shaders

When a water shader fails, the water gets the standard look and `nirender-host.log` has this line:

`water shader <name>: the standard look in its place: <reason>`

| Reason | Cause and fix |
| --- | --- |
| `no file shaders/water/<name>.wgsl` | The log prints `<name>` as it is here. The real name is at the start of the line. Put the file in `Data Files/shaders/water/`, with the name that the mesh gives. |
| ``no line `//! interface: mge-xe-water-wgsl 1` at its start`` | Add the line at the start of the file. For Numidium 0.8.5 and older, save the file without a byte order mark. |
| ``the interface `<text>` is not mge-xe-water-wgsl 1`` | The file is of another kind. |
| ``the key `<key>` is not known in this file`` | A water shader has only the key `interface`. |
| An error with a line and a piece of code | The shader does not compile. [Water shaders](shader-mod-reference.md#water-shaders) lists the function that the file must have and what it can use. |
| `the binding group <n> is at or over the limit of 4 groups` | A water shader cannot have bindings of its own. |

## Core mods

When a core mod fails, Numidium uses its own code for that part. The line in `nirender-host.log` is:

`core mod: XE Mod <name>.wgsl: <reason>; <what is used>`

[The log](core-mods.md#the-log) in the core mods page explains the lines that say what is in use.

### The file breaks a rule

| Reason | Cause and fix |
| --- | --- |
| ``no line `//! interface: mge-xe-core 2` at its start`` | Add this line as the first line. |
| ``it is of interface mge-xe-core 1, whose hooks belonged to the exponential shadow map: interface mge-xe-core 2 has the depth map and the hook `shadow_filter` `` | An old shadow mod. Its author must move it to `shadow_filter`. |
| ``the line `<line>` comes after the code: the `//!` lines come first`` | Move the line to the top of the file. |
| ``the entry point `<name>`: a core mod has none`` | Remove `@vertex`, `@fragment` and `@compute` functions. Write hooks only. |
| ``the variable `<name>` outside a function: a core mod has none (no binding)`` | Move the variable into a function, or make it a `const`. |
| ``the override `<name>`: a core mod has none`` | Use a `const`. |
| ``the hook `<name>` takes (<types>) and gives <type>; interface 2 has (<types>) -> <type>`` | Copy the first line of the hook from the [core mods page](core-mods.md). |
| ``the function `<name>`: a function of a core mod is a hook of its file, or its name starts with `mod_` `` | Correct the spelling of the hook, or start the name of your own function with `mod_`. |
| ``the struct `<name>`: the name of a struct of a core mod starts with `mod_` `` | Rename the struct. |
| ``the constant `<name>`: the name of a constant of a core mod starts with `mod_` `` | Rename the constant. |
| `` `changes_alpha: <text>`: the one hook that it can name is `material_color` `` | Write `material_color` or remove the line. |
| `the <part> fails with it: <error>` | The code does not compile in that part of the renderer. The error names the line. |

`XE Mod Shadow Data.wgsl` holds numbers, not code. A wrong value gives one of these reasons, and the fix
is in the text: ``the value `<key>` is not known (shade, shade_color, esm_c, esm_bias)``, ``the value
`<text>` has no `name = number` ``, `` `<text>` of the value <key> is not a number``, `the value <key>
has <n> numbers, not <m>`, or `the value <key> = <number> is out of its range: <range>`.

### The renderer does not read the file

| Text | Cause and fix |
| --- | --- |
| `core mod: XE Mod <name>.fx is for Direct3D 9; the wgpu renderer reads XE Mod <name>.wgsl, and there is none` | The mod is for the old MGE XE. Look for a version for Numidium. |
| `core mod: XE Mod <name>.<ext> is not read; on wgpu, the core file shaders/core/XE Mod <name>.wgsl draws this part` | No core mod can replace this part. Edit the core file, or remove the mod. |

A `.wgsl` file with a name that Numidium does not know gives no message. Compare the name with the list
in [core mods](shader-mod-reference.md#core-mods).

### The graphics card refuses the file

| Text | Cause and fix |
| --- | --- |
| `core mod: <file>: the <part> failed with it on the device (<error>); the built-in hooks are used` | The code passed the checks, but the driver refuses it. The file is off until the game restarts. |
| `core mod: <file>: a start before ended in the build of the <part> with it; it is not used until it changes` | The renderer crashed with this file in an earlier session. Change or update the file. |

### An edited core file is not used

A file in `Data Files/shaders/core/` belongs to one version of Numidium. The log says `core file <name>
<problem>: the built-in is used`.

- `is missing`: install Numidium again, if you did not remove the file on purpose.
- `(<place>) has no build line`: put back the first line of the file.
- `(<place>) is of build <id>, and this helper is <id>`: make your change again in the file of this version.
- `(<place>) is edited, and <fault>`: correct what the fault says.

## Distant land

When distant land fails, the game runs without it. The F10 panel shows `distant land is off:
<problem>`, and `nirender-host.log` has `distant land: off: <problem>`.

| Problem | Cause and fix |
| --- | --- |
| `the file distantland\version is missing or not one byte: generate distant land in MGEXEgui.exe` | There is no distant land yet, or Mod Organizer does not show it to the game. Generate it. |
| `the data is version <n>, and this Numidium reads version <m>: generate distant land again in MGEXEgui.exe` | Numidium was updated. Generate distant land again. |
| `the data is version <n>, from a newer Numidium, and this Numidium reads version <m>: update Numidium, or generate distant land again in MGEXEgui.exe` | An old `numidium.exe` reads new data. Look for a second copy of Numidium. |
| `the start check found no usable distant land (its lines are above)` | Read the line `distant land: not usable: <reason>` above it. The table below lists the reasons. |
| `<file>: <error>` | The file is missing or cannot be read. Generate distant land again. |
| `<file>: <error>: generate distant land again in MGEXEgui.exe` | The data of the distant objects is damaged. Do what the text says. |
| `the loader thread ended without an answer` | The loader crashed. Report it with the log. |

### The start check fails

`distant land: not usable: <reason>` gives one of these reasons:

| Reason | Cause and fix |
| --- | --- |
| `the startup generation failed and left no valid distant land` | The automatic update of distant land failed. The line `Distant-land generation failed` above it has the error. |
| `missing_version: <text>`, `malformed_version: <text>`, `corrupt_state: <text>` | The data is not complete, or files of two runs are mixed. Generate distant land again. |
| `incompatible_older_version: <text>` | Numidium was updated. Generate distant land again. |
| `future_output_version: <text>` | The data is from a newer Numidium. Update Numidium. |
| `lock_timeout: <text>`, `lock_io: <text>`, `version_changed_while_pinning: <text>` | Another program writes the data. Wait until the generator is done, then start the game again. |
| `version_io: <text>` | Windows did not let the renderer read the file. Look at the rights of the folder. |

The line `distant land: no startup generation, the process of it failed: <text>` means that the
check at the start broke off, most often without free memory. The game goes on with the distant
land that is there. Close other programs and start the game again.

The line `Startup distant-land generation job is invalid` means that the generator settings in
`mgeXE.toml` cannot be read. The game then uses the distant land that is there. Save the settings again
in `MGEXEgui.exe`.

If the land shows but the distant objects do not, look for the line `distant statics: not there: <file>:
<error>`. The renderer could not read a file of the distant objects. The F10 panel does not show this.
Generate distant land again.

## Where to look in the code

- The box "is not in use": `boxOf` and `reasonOf` in `d3d8/cpp/mge/session.cpp`.
- The boxes of nirender-plugin: `live_refusal_text`, `hang_refusal_text` and `window_refusal_text` in
  `host/src/request.rs`, `box_text` and `Cause` in `src/failure.rs`, and `accept_header` in
  `src/stream_format.rs`.
- The box "do not match" of `d3d8.dll`: `mismatch_text` in `mgeHost64/src/renderer.rs`.
- The header of a shader: `mge-config/src/shader_header.rs` and `mge-config/src/post_header.rs`.
- Post shaders, water shaders, core mods and core files: `post.rs`, `water/volume.rs`, `core_mods.rs`
  and `core_files.rs` in `mgeHost64/src/renderer/`.
- Distant land: `version_byte_problem` in `mgeHost64/src/renderer.rs`, `check_output` in
  `mgeHost64/src/startup_generation.rs`, and `OutputIndexError` in
  `distantland/crates/foundation/src/output_index.rs`.
