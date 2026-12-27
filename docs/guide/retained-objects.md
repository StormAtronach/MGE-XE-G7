# Shapes that stay in the renderer

Most of a scene does not change from one frame to the next. A house stands where it stood, with the same textures. The renderer therefore keeps a table of shapes, and the game sends only what changed.

This page explains how a shape gets into the table, what the game still sends for it, and which shapes never get there.

## The idea

Without the table, each frame costs the game a full record for each shape, with its matrices, its material and its lights. With the table, a shape that stands still costs one number in a list.

The engine still does its own work. It walks its scene and culls it, and calls `Display` on each shape that is left. That is deliberate, because then the engine decides what is visible and in which order. The table only replaces the draw.

The table is `RetainedSet` in the host crate. The plugin's side is `instance_stream.rs`. The code calls one entry an instance.

## How a shape enters

The engine displays a shape in the world scene for the first time. The plugin then asks two questions:

- Is its class one that the table takes? `class_retained` says yes for objects, for the landscape and for actors.
- Does anything stop it? `reject_reason` looks at the nodes above the shape and at its depth test.

A shape that passes gets an `INSTANCE` record. It has the id of the instance, the handles of the geometry and the material, the world transform, the bound, and the colours. The geometry and the material went before it, as records of their own.

The plugin then marks the shape with `RETAINED_BIT` in the engine's own flags. From now on, the plugin's code in `Display` sees the mark and calls `skipped_display`. That function looks for changes and returns, with no draw.

In the helper, `RetainedSet` gives the instance one slot for each pass of its material. Slots with the same pipeline, the same stencil reference and the same buffers share a `Bucket`, which is what one indirect draw call can draw.

## What the game sends each frame

| Record | When it goes |
| --- | --- |
| `INSTANCE_SHOWN` | once in a frame, with the ids of all shapes that the engine displayed in the main view |
| `RETAINED_SCENE` | once in a frame, with the fog, the sun and the ambient light |
| `INSTANCE_MOVE` | when only the place of the shape changed |
| `INSTANCE_LIGHTS` | when another set of lights reaches the shape |
| `INSTANCE_BONES` | in each frame that shows a skinned shape |
| `INSTANCE` | again, when the material, the geometry or the colours changed |
| `INSTANCE_QUEUED`, `INSTANCE_WALK` | the place of a shape in the engine's order, see below |

The game sends the values of a light one time, with `LIGHT`. The instances name lights by key, so a flickering torch costs one record and not one for each wall around it.

## How the plugin sees a change

The engine has no event for most changes, so `skipped_display` compares. It checks the transform, the colours and the property state at each display. It checks the handles of the geometry and the material only for a reason, such as a texture that went away.

A change by Lua reaches the plugin through a note. For the changes that nobody reports, each shape gets a full check every `CHECK_FRAMES` frames. The report counts what this check finds.

A shape with a controller that changes its own data is live. A flame with a moving texture is an example. The plugin runs the controllers at each display, as the engine does, and checks the shape in each frame.

## How a shape leaves

- The engine destroys the shape. The plugin writes `INSTANCE_DELETE`, and the slots go to a free list.
- A check rejects the shape, because it got a property that the table does not take. It is deleted from the table and the engine draws it again.
- The geometry of the shape goes and no new one came. The helper takes the instance out before it reuses the memory (`Player::orphans_of_gone_geometry`).

A shape that is only out of sight stays in the table. It is not in `INSTANCE_SHOWN`, so the helper does not draw it.

## What the engine still draws

The plugin sends these with a full record of the draw in each frame:

| What | Why |
| --- | --- |
| A shape under a `NiSortAdjustNode` | The node draws its children in an order of its own. |
| A shape whose depth test depends on an earlier draw, such as "equal" or "greater" | The table can change the order of solid shapes. |
| The first-person arms, the interface, the splash screen | The helper has no table for these scenes (`Route::HandBack`). |
| The local map, the character preview, the race menu head, the engine's water reflection | The same (`Route::Engine`). |
| Rain and snow drops | A default. `NIRENDER_WEATHER=on` puts them into the table. |

Two kinds are between the two worlds. The sky and the particle systems have an instance, but they draw through an `INSTANCE_DRAW` record at their place in the frame. The record says "draw this instance here", with the values that change.

`NIRENDER_RETAINED=off` turns the table off. The engine then draws every shape, which is the first test when something looks wrong.

## Order

The order of solid shapes seldom matters, and the table uses that. `RetainedSet::collect_order` takes the shapes in the order of `INSTANCE_SHOWN`, which is the engine's order. `table_order.rs` then groups neighbours whose order cannot show, so that shapes of one bucket become one call. A shape whose order can show keeps its place.

Blended shapes are different. A window drawn before the smoke behind it hides the smoke. The engine sorts its blends from back to front and draws them at the end, and the helper must keep exactly that order:

1. The engine puts the shape into its sorted queue. The plugin writes `INSTANCE_QUEUED` when the engine takes it out.
2. The helper keeps the places until the item `SortedBlends`.
3. It draws them in that order, together with the blends that came as full records.

A sorted blend without a place is not drawn. The engine did not display it in this frame.

The water adds one rule. Blends on the far side of the water plane go before the water, and blends on the camera's side go after it.

## Views other than the main one

A mirror of a mod or the picture of a save shows the world from another place. The engine walks the scene for that view too. The plugin then writes `INSTANCE_WALK` for each shape, and the helper draws the same instances at those places with the matrices of that view.

The sun's shadow map uses the table as well. `Replay::cast_table` draws the instances into a cascade, and culls them itself, because a caster can be outside the picture.

## Skinned shapes

An actor's shape has the identity as its world matrix, because its bones place it. `INSTANCE_BONES` brings one matrix for each bone, with the translation in 64-bit floats. A slot is not drawn until its bones came.

A packed vertex holds four bones. A shape with more bones on one vertex takes the longer list in `influences.rs`. A morph, such as a face that speaks, sends its targets once and then only weights. A compute pass writes the vertices (`morph.rs`).

## Particles

The game simulates its particles. `INSTANCE_PARTICLES` brings the position, the size and the colour of each one. A compute pass in `particle_quads.rs` makes the four corners, and the result draws like any other shape.

## Large worlds and small floats

A position far from the centre of the world loses precision in a 32-bit float, and shapes tremble. The plugin sends exact 64-bit translations. The helper keeps the table relative to the exact place of the camera, and `RetainedSet::rebase` makes the positions again when the camera moves.

## Where to look in the code

In nirender-plugin:

- [`src/instance_stream.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/instance_stream.rs) decides and compares, in `class_retained`, `reject_reason`, `skipped_display`, `route_of`.
- [`src/geometry_stream.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/geometry_stream.rs), [`src/material_stream.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/material_stream.rs) and [`src/light_stream.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/light_stream.rs) send the content.
- [`src/stream_records.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/src/stream_records.rs) has the layout of each record.
- [`host/src/retained.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/retained.rs) has the table `RetainedSet` and its draws, `draw_retained_main` and `draw_retained_sorted`.
- [`host/src/retained/cast.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/retained/cast.rs) draws it into the shadow map.
- [`host/src/table_order.rs`](https://github.com/StormAtronach/nirender-plugin/blob/master/host/src/table_order.rs) has the rules of the order.

## Change it safely

- Send a delete before the content that the shape names goes. The helper frees the memory of a geometry at the next frame.
- Never skip a display without a check of its changes. A shape that the table draws wrong stays wrong until something else changes.
- Write a place only at the moment the engine draws or flushes. The order of the records is the order of the picture.
- Do not keep an engine pointer across a frame without a delete hook. The engine reuses the address of a shape for another one.
- Do the work of the table on the game's main thread. `queue_change` is the one function that another thread may call.
- Compare a picture with `NIRENDER_RETAINED=off` after a change of the order or of the material.
