# Two programs, one renderer

Morrowind is a 32-bit program. The renderer of MGE XE is a second program, `numidium.exe`, which is 64-bit. The game decides what to draw and the renderer draws it, so most of this code is about what goes from one to the other.

Read this page first. It explains why the split exists, what crosses it, and what happens when one side stops.

## Why there are two programs

A 32-bit process has a small address space, and the game, its mods and its textures already fill much of it. A separate 64-bit process gives the renderer its own memory for the distant land, the textures and the shadow maps.

The split has two more effects:

- A crash of the renderer does not end the game. The game can save, and a new renderer can take over.
- The game's thread and the renderer's thread run at the same time, one frame apart.

It also has a cost. The renderer cannot read the game's memory, so the game must send every fact that the renderer needs.

## The parts

| Part | Process | What it does |
| --- | --- | --- |
| `d3d8.dll` (this repository, `d3d8/`) | the game, 32-bit | Reads the state of the game for the features of MGE XE: weather, settings, water, light records. Loads the plugin. |
| `akulakhan.dll` (nirender-plugin, `src/`) | the game, 32-bit | Gives the game its Direct3D 8 device. Turns the engine's shapes and draws into records. Starts the helper. |
| `numidium.exe` (this repository, `mgeHost64/`) | the helper, 64-bit | Reads the records and draws the frame with wgpu. |

`numidium.exe` is the crate `nirender_wgpu` (nirender-plugin, `host/`) with one extension, `DistantLand`. The crate draws what the game draws. The extension adds the distant land, the water, the shadows and the post shaders. This guide calls the 64-bit program the helper, as the code does.

```mermaid
flowchart LR
    subgraph game [Morrowind.exe, 32-bit]
        d3d8[d3d8.dll]
        plugin[akulakhan.dll]
    end
    subgraph helper [numidium.exe, 64-bit]
        host[nirender_wgpu]
        land[DistantLand]
    end
    d3d8 -- nirender_stream_extension --> plugin
    plugin -- ring: records --> host
    host -- extension records --> land
    land -- messages --> host
    host -- message memory --> plugin
    plugin -- MGE_StreamMessage --> d3d8
```

## The ring

The plugin writes into a ring in shared memory. It is 128 MB (`NIRENDER_RING_MB` sets another size). Its head is `RING_HEAD` bytes and holds the counters and words that both sides read:

- `RING_WRITTEN` and `RING_READ` count bytes since the start. The difference is what waits.
- `RING_WAITING` says that the helper sleeps. The plugin then sets the event `RECORDS_EVENT` to wake it.
- `RING_GAME_WAITING` says that the game waits for a read. The helper then sets `READ_EVENT`.
- `RING_ALLOWANCE` and `RING_ENDING` tell the plugin how long the helper may stay silent, and that it is about to end.
- `RING_BUSY`, `RING_DONE_AT`, `RING_DONE_TIME` and `RING_NEXT_START` serve the frame pacing.

The plugin does not wake the helper for each record. It counts bytes and wakes the helper for a full batch, at the end of a frame, and before it waits for an answer.

A record that is larger than the whole ring is dropped, with a line in the log. When the ring has no room, the game waits until the helper reads.

## Records and tags

A record is a tag, a length and its bytes:

```text
u32 tag | u32 length | length bytes
```

The tags are constants in `stream_records::tag`. Some send content once, such as `TEXTURE`, `GEOMETRY` and `MATERIAL`. Some change the [table of shapes](retained-objects.md), such as `INSTANCE` and `INSTANCE_DELETE`. Some mark the frame, such as `SCENE_BEGIN` and `FRAME_END`.

The first record of a stream is `HEADER`. It holds the size of the picture, the window, the build id of the plugin and `STREAM_FORMAT`. The helper compares the number with its own and refuses the stream when they differ.

Both crates read the layout from the same two files, `src/stream_format.rs` and `src/stream_records.rs`. The helper includes them with `#[path]`, so there is no second copy to keep in step.

The helper refuses a record that is shorter than its tag needs. It counts and skips a tag that it does not know.

## Extension records

`d3d8.dll` has its own data for the helper, and nirender does not know what it means. It sends the data through one export of the plugin:

```rust
pub unsafe extern "C" fn nirender_stream_extension(id: u32, data: *const u8, length: u32)
```

The record goes into the ring as an `EXTENSION` record. The host crate gives its id and its bytes to `Extension::data`. The ids are constants at the top of `mgeHost64/src/renderer.rs`:

| Id | Constant | What it holds | Kept |
| --- | --- | --- | --- |
| 1 | `ENVIRONMENT_ID` | fog, sun, wind, water level, flags of the frame | no |
| 2 | `SHADER_STATE_ID` | the state of one post shader | no |
| 3 | `PICTURE_ID` | a request for a picture file | no |
| 4 | `SETTINGS_ID` | the settings that can change in play | no |
| 5 | `TUNE_ID` | a command for a tunable, as text | no |
| 6 | `WATER_LOOKS_ID` | the looks of water volumes | yes |
| 7 | `WATER_MASKS_ID` | the dry spaces under water | yes |
| 8 | `VIS_GROUPS_ID` | the shown and hidden groups of distant statics | yes |
| 9 | `STATUS_ID` | the status text of MGE XE | no |
| 10 | `PREFETCH_ID` | the player's place after a load or a teleport | no |
| 11 | `HELLO_ID` | the extension format and the build id of `d3d8.dll` | yes |
| 12 | `LIGHT_SETTINGS_ID` | the light attenuation and the light limit | yes |
| 13 | `LIGHT_RECORDS_ID` | the light records of the game | yes |
| 14 | `RELOAD_ID` | a call to read the core mods again | no |
| 15 | `DEBUG_SHAPES_ID` | the debug shapes of a Lua mod | no |
| 16 | `WEATHER_ID` | the weather, with each environment record | no |
| 17 | `MAP_TILE_ID` | the cell of a map tile that the helper draws | no |
| 18 | `LAYER_ID` | the changes of the distant land by mods, for this save | yes |
| 19 | `WINDOWS_ID` | the lit windows of the distant land | yes |

A kept record is a state. The stream stores the last record of that id and writes it again at the start of a new stream and of each capture file. To ask for that, the sender sets the top bit of the id, `capture::EXTENSION_KEPT`.

The plugin drops an extension record of 1 MB or more.

## Messages back

The helper answers in three memories of their own, because the ring has one direction:

- The reply memory (`REPLY_MEMORY`) holds the pixels of a `READ_PIXELS` record. The game waits for them, for up to 5 seconds.
- The tile memory (`TILES_MEMORY`) holds pixels that the game asked for with `COPY_TILE`. The game picks them up in a later frame.
- The message memory (`MESSAGES_MEMORY`) holds messages of the extension. The plugin reads it at the end of each frame and gives each message to `MGE_StreamMessage` of `d3d8.dll`.

The extension has one message today, `MESSAGE_DISTANT_LAND`. It says `LOADED` when the distant land is on the GPU, and `ARRIVED` when the statics around a new place are there. A game load waits for `ARRIVED` in the engine's own loading bar, for at most `WaitLimitMs`.

## Start and stop

1. The game asks `d3d8.dll` for Direct3D 8. `createStreamedD3D` loads the plugin and sends the hello record, which the plugin keeps until the stream exists.
2. `createStreamedD3D` calls `nirender_direct3d_create8`, and the game gets its Direct3D 8 from the plugin.
3. The game makes its device. `start_stream` creates the ring, then starts the helper with `--live <ring name> --embed`.
4. The helper opens the ring, compares the formats, and makes its wgpu device and its window inside the game's window.
5. The game writes records from the first moment. The helper reads them when it is ready.

The helper ends when the plugin sets `RING_CLOSED`.

A refusal is an end with a reason, such as another stream format or a graphics card that lacks a feature. The helper shows its own message box, then ends with a code from 10 to 29.

## When the helper fails

Three observers look for a failure:

- The watchdog thread of the helper limits each step of the frame thread to 5 seconds, or 30 seconds while the extension loads. After the limit it writes a minidump and ends the program.
- The plugin looks at the helper's process at the end of each frame, and reads its exit code when it ended.
- The plugin ends a helper that reads nothing for longer than its allowance.

`failure::found` keeps the cause and decides. A lost device, a stall or a crash starts a new helper. A helper of an older build, or one that never started, gives a message box and closes the game.

For a restart, the Lua side of the plugin saves the game first, and then calls `failure::handled`. That starts a new helper on a new ring. The new helper knows nothing, so three things happen:

- The stream writes its header and the kept records again.
- `capture::restarted` clears the plugin's tables of what it sent. The game's textures and geometry then go again.
- `d3d8.dll` gets `MESSAGE_STREAM_RESTARTED` and sends its settings and shader states at the next frame.

At most `MOST_RESTARTS` restarts happen in a row. Five minutes of play without a failure forgive one of them.

## Frame pacing

Two limits keep the game close to the helper.

At the end of a frame, `Ring::pace` waits until the helper has read the frame before this one. The ring then never holds many frames.

At the start of a frame, `Pacer::pace` waits a little more. A frame that is ready too early only gets old in the ring, with the player's input in it. So the game starts each frame as late as it can:

```text
start = when the helper will be free - the game's own work - a margin
```

The helper writes when it showed a frame and how long it is busy with one. The plugin measures the game's work. The margin changes slowly until a frame is complete 200 microseconds before the helper is free for it.

## Where to look in the code

In nirender-plugin:

- [`src/stream_format.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/stream_format.rs) has the ring head, the shared memories, the exit codes and `STREAM_FORMAT`.
- [`src/stream_records.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/stream_records.rs) has the tags and the layouts of the records.
- [`src/capture.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/capture.rs) writes them, in `Ring::push`, `Ring::pace`, `frame_end`, `restarted`.
- [`src/own_device.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/own_device.rs) starts the helper, in `start_stream`, `check_host`, `restart`.
- [`src/failure.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/failure.rs) decides after a failure, with `Cause`, `found`, `handled`.
- [`src/pacing.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/pacing.rs) has `Pacer`.
- [`host/src/live.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/live.rs) reads the ring, in `run`, `Ring::pop`, `App`.
- [`host/src/watchdog.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/watchdog.rs) has the limits of a step and `LongStep`.

In this repository:

- [`mgeHost64/src/renderer.rs`](../../mgeHost64/src/renderer.rs) has the record ids, `RECORD_VERSIONS`, `EXTENSION_FORMAT` and `DistantLand`.
- [`d3d8/cpp/main.cpp`](../../d3d8/cpp/main.cpp) has `createStreamedD3D` and the exports that the plugin calls.
- [`d3d8/cpp/mge/mged3d8device.cpp`](../../d3d8/cpp/mge/mged3d8device.cpp) has the namespace `Deviceless`, the sender of the extension records.

## Change it safely

- Change `STREAM_FORMAT` with any change of a tag's layout or meaning, or of a word of the ring head.
- Change `EXTENSION_FORMAT` in `renderer.rs` and `MGE_EXTENSION_FORMAT` in `mgeversion.h` together, with any change of an extension record. A unit test compares the two.
- Give a new extension record the next free id, and an entry in `RECORD_VERSIONS`.
- Mark a record as kept when it is a state that the sender sends only on a change. Otherwise a capture file and a restarted helper miss it.
- Send a state again after `MESSAGE_STREAM_RESTARTED` when it is not kept. `Deviceless::restarted` is the place.
- Never make the game wait for an answer without a time limit. The helper can end at any moment.
- Put a `LongStep` around work of the frame thread that can take seconds, or the watchdog ends the program.
