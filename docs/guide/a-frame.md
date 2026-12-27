# A frame, from the game to the screen

This page follows one frame through both programs, in order. Read it to choose the right hook for a new draw, or to find the step that made a wrong picture.

Read [Two programs, one renderer](two-programs.md) first for the ring and the records.

## The short version

1. The game walks its scenes. The plugin writes records in place of draw calls.
2. The helper reads the records as they come. It keeps the content and puts the work of the frame into a list of items.
3. At `FRAME_END` the helper runs the items, encodes the passes and submits once.
4. The helper presents the picture and writes into the ring head that it did.

The important word is "list". The helper draws nothing of the frame while its records arrive. At the end it knows the whole frame, so it can prepare all uploads first and leave out what nobody reads.

```mermaid
sequenceDiagram
    participant G as Game thread
    participant R as Ring
    participant H as Frame thread of the helper
    participant X as DistantLand
    G->>R: SCENE_BEGIN, extension records
    G->>R: INSTANCE changes, places, draws
    R->>H: Player::feed (keeps content, adds items)
    H->>X: frame, at the start of the world
    G->>R: INSTANCE_SHOWN, FRAME_END
    H->>H: Player::end_frame
    H->>X: before_world
    H->>H: the table, the draws of the engine
    H->>X: after_world, blend, draw_world_end
    H->>X: draw_water_plane, post
    H->>H: one submit
    H->>X: after_frame
    H->>H: present
    H->>R: RING_DONE_AT, RING_BUSY
```

## In the game

All of this happens on the game's main thread.

**The start of the frame.** `Pacer::pace` waits until it is time to start. The game then reads the input and runs its simulation.

**Each camera.** The engine draws the world, the first-person arms, the interface and other views as separate scenes. At the start of each one:

- The plugin calls `MGE_StreamSceneBegin`, so `Deviceless::sceneBegin` can set the field of view and note the main view.
- MGE XE sends the environment of the frame at the start of the world scene. The helper then has the fog and the sun before it draws the world.
- The plugin writes `SCENE_BEGIN` with the kind of the scene.

**Each shape.** The engine culls its scene and displays what is left. For most shapes the helper already has everything, so the plugin only adds the shape to the list of the shapes that were displayed. The other shapes go as a full draw record. [Shapes that stay](retained-objects.md) explains the difference.

**The end of the frame.** `capture::frame_end` does the following:

1. It looks at the helper's process and reads the messages of the extension.
2. It writes `INSTANCE_SHOWN`, then `FRAME_END`.
3. It wakes the helper and waits in `Ring::pace` until the helper has read the frame before.

After that, `Deviceless::present` runs the part of MGE XE that follows each frame. It sends settings, shader states and picture requests when they changed.

## In the helper, while records arrive

`App::about_to_wait` in `live.rs` is the loop. It takes a record from the ring and gives it to `Player::feed`.

Before the first record of a frame, `Player::begin_frame` prepares the frame. It takes the pipelines that the thread made since the last frame and lays out the texture arrays when they changed. It frees what the last frame no longer needs, then starts the command encoder.

`Player::feed` then does one of three things with each record:

- It keeps content. A texture, a geometry or a material goes to the GPU or to a table.
- It changes state, such as the matrices or the target.
- It adds an `Item` to the list of the frame, such as a draw or the start of the world.

The extension has one call here. At the start of the world the host calls `Extension::frame`, which returns the `FrameParameters`. They say which hooks the extension wants in this frame and which textures the world shader gets.

`Plan` decides where the world begins and ends. The game does not say so with one call, because it draws the sky, the world, the sorted blends and the water in several scenes. `Plan` reads the kinds of the scenes and the marks of the plugin, and answers with a `Step`, such as `StartWorld`, `SortedBlends`, `EndWorld` or `Post`.

Two records break the "nothing is drawn yet" rule. When the game reads the pixels of a target, or writes into one, the helper must draw what came before. `Player::flush_split` then runs the items so far and submits them.

## In the helper, at the end of the frame

`Player::end_frame` runs the items in the order below. The names in the last column are hooks of the `Extension` trait. `DistantLand` implements them.

| Step | What is drawn | Hook |
| --- | --- | --- |
| 1 | the uploads of the table, the lights, the bones and the records | |
| 2 | the sky of the game | |
| 3 | the shadow map and the water's mirror, in command buffers of their own | `before_world` |
| 4 | the terrain, then the distant statics | `before_world` |
| 5 | a copy of the picture and of the depth, then a clear of the depth | |
| 6 | the depth pass of the table, then its shapes | |
| 7 | the draws that the engine still makes, at their places | |
| 8 | the grass | `after_world` |
| 9 | the near scene fades into the distant land | `blend` |
| 10 | the lamps and the smoke at distance, the caustics, the water volumes | `world_end`, `draw_world_end` |
| 11 | the water plane, in place of the game's | `draw_water_plane` |
| 12 | the sorted blends, back to front | `draw_held_in_order` |
| 13 | the first-person arms | |
| 14 | the normals, when a post shader wants them | |
| 15 | the post shaders | `post` |
| 16 | the debug lines | `debug_lines` |
| 17 | the interface | |

This is the order for a scene with water. Without water, the engine draws its sorted blends inside the world scene, so step 12 comes before step 8.

The host clears the depth in step 5 because the distant land has its own near and far planes. Its depth is not comparable with the depth of the game's world. The copy lets later shaders read it.

The game clears the depth again before the first-person arms. The host keeps a copy of the world's depth for the post shaders, and `Item::FirstPersonDepth` writes the arms into that copy.

A view other than the main one, such as a mirror or the picture of a save, has its own hooks. They are `view_before_world`, `view_after_world` and `view_post`.

## Command buffers and submits

A normal frame has one submit. `Player::end_frame` sends the buffers in this order:

1. The buffers that a hook gave to `FrameCommands::defer`. The shadow map and the mirror are there.
2. The buffer of the frame itself, with all the passes of the table above.

Use `defer` for work that the frame's own passes read. A hook that gets a render pass cannot start another pass in the same encoder, so it makes its own encoder:

```rust
let mut encoder = scene.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
    label: Some("shadow map"),
});
// ... passes into the shadow map ...
scene.commands.defer(encoder.finish());
```

`queue.write_buffer` also lands before the submit. Two writes to the same place of a buffer in one frame therefore give both passes the second value. Give each pass its own range.

The picture also goes into the window in this submit. The output pass copies it there and applies the gamma of the game.

## After the submit

`App` finishes the frame in this order:

1. It writes the picture files that somebody asked for.
2. It calls `host_readiness`, then `after_frame`. The extension finishes its loads and streams the distant statics there.
3. It sends the messages of the extension to the game.
4. It presents, then writes the time and its busy time into the ring head.

## The threads

| Program | Thread | Work |
| --- | --- | --- |
| game | main | the game, the plugin, `Deviceless` |
| helper | frame thread | the window, `Player::feed`, every pass, the submit, the present |
| helper | `stage pipelines` | the pipelines of the draws |
| helper | `made level pipelines` | the pipelines that make mip levels |
| helper | `post shader thread` | compiles the post shaders that a mod adds in play |
| helper | loaders of `DistantLand` | read the distant land from the disk |
| helper | `reader` in `statics.rs` | reads the meshes and textures of distant statics |
| helper | `log-writer`, `picture-writer` | write files |
| helper | `watchdog`, `watchdog-sampler` | look for a frame thread that hangs |

One thread encodes and submits everything. The other threads make data or pipelines, and the frame thread takes them at the start or the end of a frame.

## Where the time goes

A frame that takes 33 ms or longer gets a line in `nirender-host.log` that starts with "slow frame". `NIRENDER_SLOW_FRAME_MS` sets another limit. The line has the time of each kind of record and of the parts of the frame, and the GPU objects that the frame made.

The line splits the time of the frame into three numbers. "In the measured parts of this program" is the work of the helper, with its waits for the GPU. "Waiting for the game" is the time with no record to read. "Not measured" is the rest: work of the helper that no part measures, or time in which Windows did not run the frame thread. When "not measured" is large, look for a "step time" line nearby.

`MGE_XE_GPU_TIME=1` adds the GPU time of each pass to the report.

## Where to look in the code

In nirender-plugin:

- [`host/src/live.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/live.rs) has the loop `App::about_to_wait` and the type `SlowFrames`.
- [`host/src/player/feed.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/player/feed.rs) has `Player::feed`.
- [`host/src/player/frame.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/player/frame.rs) has `begin_frame`, `flush_split` and `end_frame`.
- [`host/src/player/items.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/player/items.rs) runs the items, in `run_items_inner`, `start_world`, `end_world`, `post_process`.
- [`host/src/engine/plan.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/engine/plan.rs) has `Plan` and `Step`.
- [`host/src/extension.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/extension.rs) has the trait `Extension`, `SceneView` and `FrameCommands`. The comment of each hook says when it runs.
- [`src/capture.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/capture.rs) has the game's side of the frame end, `frame_end` and `frame_end_records`.

In this repository:

- [`mgeHost64/src/renderer.rs`](../../mgeHost64/src/renderer.rs) has `impl Extension for DistantLand`.
- [`d3d8/cpp/mge/mged3d8device.cpp`](../../d3d8/cpp/mge/mged3d8device.cpp) has `sceneBegin`, `sendEnvironment` and `present`.

## Change it safely

- Make pipelines and large buffers before the frame that needs them, on a thread or at the start. A pipeline at its first use stops the frame.
- Do not submit in a hook. Use `FrameCommands::defer`, which keeps the order.
- Read the picture or the depth only through `SceneView`, and say so in `Extension::reads`. The host copies a target only when a hook reads it.
- Name a skipped part with `pass_report::note_skipped` and its reason. The report then says why something is missing.
- Leave the depth as you found it when your hook returns `false` from `before_world`. The host clears it only for `true`.
- Do not wait for the GPU in a hook. Map a buffer and take the result some frames later.
