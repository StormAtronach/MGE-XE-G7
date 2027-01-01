# Pipelines and textures

Direct3D 8 lets a game change any state between two draws. wgpu wants a finished pipeline for each combination of states, and making one can take longer than a whole frame. This page explains how the renderer gets from one to the other without a hitch. It also covers how draws find their textures, and the work around the main pass, which is depth, anti-aliasing and normals.

## One shader that draws everything

The world shader (`host/src/shader.wgsl`) has a fragment function `fs` that does what the fixed pipeline of Direct3D 8 does. It loads the stage operations of a draw from the draw's record and switches on them for each pixel. The code calls it the uber-shader.

It is correct for every draw, and slow for each of them. So the renderer also makes a specialized version for each state that the game uses.

## Stage shaders

A `StageKey` holds the facts that `fs` switches on:

- the number of texture stages, with their colour and alpha operations
- the alpha test function
- the lighting, the normals and the flat shading of the draw
- the bits of the extension's shade

The key's values become override constants of one fragment module. All stage keys share this module, and each pipeline gives its own values. The compiler then removes the switches, the branches that cannot happen and the loads of the record.

`Renderer::pipeline_of` finds the pipeline of a draw in this order:

1. The pipeline of the stage key, when it exists.
2. The uber-shader, while the stage key's pipeline is not ready. The picture is the same, and only the speed differs.

A session has at most `MAX_KEYS` stage keys. Draws past that number stay on the uber-shader.

## The thread that makes pipelines

`StageShaders` sends each new key to a thread named `stage pipelines`. At the start of the next frame, `StageShaders::receive` takes what the thread finished. A new state in the game therefore costs a few frames on the uber-shader and no stop.

The helper keeps a list of its pipelines in `%LOCALAPPDATA%\MGE XE`, one file for each install. The next start sends the list to the thread, so most states are ready before the player sees them. A start without a list takes `UBER_SET`, a fixed set of common keys.

Three details matter when you change something here:

- A pipeline of the uber-shader is different from one of a stage key. When the thread does not have it yet, the frame thread makes it, and that frame is long. The report counts them.
- A pipeline of the depth pass or of the normals never stops the frame. `StageShaders::part_pipeline` leaves the draw out of that pass until the thread is done.
- A replay of a capture file makes every pipeline at once, so its pictures are the same each time.

`PipelineKey` in `data.rs` is the full key. It adds the vertex format, the blend, the depth, the stencil, the samples and the target to the stage key. Its `DrawPart` says whether the pipeline draws the picture, only the depth, or the normals.

## The text of the world shader

The extension adds its code to the world shader as text, with `Extension::draw_shader` for the draws and `Extension::sky_shader` for the sky. The core mods of a player can change that text, so it can fail to compile.

`Renderer::settle_world_shader` tests a new text between two frames. It makes the module and one or two pipelines. When one fails, it asks the extension for the next text with `Extension::shader_fallback`, until one holds.

## Texture arrays

A draw reads up to 8 textures. A new bind group for each set of textures would cost too much, so the renderer uses binding arrays when the adapter has them:

- All textures of the frame are in one array, and all samplers in another.
- The draw's record holds the slot of each stage. One bind group serves the whole pass.
- Slot 0 is a white texture. A draw that names an unknown texture is white, not broken.

The array has two parts after slot 0. The first holds the pinned textures, which belong to [the shapes that stay](retained-objects.md). The second holds what the other draws of the frame need. `FRAME_RESERVE` slots stay free for the second part.

`Renderer::pin_texture` counts the uses of a slot. A slot without uses stays for a while, because a shape often comes back. `begin_frame_arrays` keeps the arrays from frame to frame and lays them out again only when the pinned part grew or the room gets short.

When the array is full, further textures draw white and the log says so. The setting `renderer_texture_slots` in the `[runtime]` section of `mgeXE.toml` raises the size.

This is `TextureTier::A`. An adapter without binding arrays gets `TextureTier::C`, where each set of textures has a bind group of its own.

## Made mip levels

Many texture mods have files with only the full-size level. Such a texture sparkles at distance. `MadeLevels` makes the missing levels on the GPU:

1. `Renderer::texture` makes the texture with room for all levels, and shows only level 0 at first.
2. The first draw outside the interface that reads the texture starts the job.
3. At the start of each frame, `MadeLevels::run` makes some levels, within a budget of GPU time. `render.mip_budget_ms` sets the budget, and `TARGET_MS` is the default.
4. When all levels exist, the texture's view changes to one with all levels.

The levels keep the block format of the file, so they cost little memory. A bump map is the exception. Its pixels are data that the block compression would change, so its levels are plain `Rgba8Unorm`.

A thread named `made level pipelines` makes the pipelines of this work at the start.

## Depth

The depth of the world is reversed, so near is 1 and far is 0. With a float depth (`Depth32FloatStencil8`), this keeps the precision even over a long view. An adapter without that format gets `Depth24PlusStencil8` and the plain order.

All of this lives in `depth.rs`, and no other code should know the direction. A pass takes its compare function from `depth::compare` and its clear value from `depth::clear`. A projection goes through `depth::gpu_projection` on its way to the GPU. The shadow map keeps the plain order.

Before the solid shapes of the table, a depth pass draws the same shapes with no colour. The colour pass then shades each pixel once. The comment of `DepthRole` explains why any draw may be left out of the depth pass without a change of the picture.

## Anti-aliasing

`choose_samples` cuts the setting to a count that the adapter supports for the colour and the depth. With more than one sample:

- The game's passes draw into multisampled targets, and each pass resolves its colour into the back buffer at its end.
- wgpu does not resolve a depth, so `DepthCopy` draws the nearest sample of each pixel into a texture with one sample. It also makes the copies without antialiasing.
- The post shaders write the back buffer. `Multisample` then loads it into the multisampled target again, so that the interface can draw on top.

## The normals pass

Some post shaders want the normal of the model at a pixel. `Player::draw_normals` then draws the solid shapes of the table again, before the post shaders. It writes an `Rgba16Float` texture with the normal in xyz and the distance along the view in w.

The pass has no grass, no blends, no first-person arms, no distant land and no water. A reader must compare the distance in w with the picture's depth, because another object can be in front.

A frame in which no post shader asks for normals has no such pass and no texture for it.

## Where to look in the code

All of this is in the host crate of nirender-plugin:

- [`host/src/stage_shaders.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/stage_shaders.rs) has `StageKey`, `StageShaders`, `UBER_SET` and the list.
- [`host/src/data.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/data.rs) has `PipelineKey` and `DrawPart`.
- [`host/src/renderer.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/renderer.rs) has `PipelineMaker`, `pipeline_of`, `begin_frame_arrays` and `settle_world_shader`.
- [`host/src/retained.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/retained.rs) has `pin_texture` and `pin_into_frame`.
- [`host/src/request.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/request.rs) asks for the device. It has `TextureTier` and `choose_samples`.
- [`host/src/made_levels.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/made_levels.rs) has `MadeLevels` and `Limit`.
- [`host/src/depth.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/depth.rs) and [`host/src/table_order.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/table_order.rs) have the depth order and `DepthRole`.
- [`host/src/multisample.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/multisample.rs) and [`host/src/normal_pass.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/normal_pass.rs) have the two passes.

The extension's own pipelines are in its modules under [`mgeHost64/src/renderer`](../../mgeHost64/src/renderer).

## Change it safely

- Add a fact to `StageKey` when `fs` gets a new branch on it. Raise `LIST_FORMAT` when the words of a line in the list change.
- Keep the uber-shader and the stage shaders the same function. `MGE_XE_STAGE_SHADERS=0` draws with the uber-shader only, for a comparison.
- Do not make a pipeline in the first frame that needs it. Make it on a thread, or while the game loads.
- Take the depth direction from `depth.rs`. A literal `Less` or a clear to 1.0 on the world's depth is wrong when the depth is reversed.
- Test with `MGE_XE_TEXTURE_TIER=c` after a change of the texture bindings.
- Free a texture slot through `unpin_texture`, once for each `pin_texture`. A missing call fills the array in a long session.
