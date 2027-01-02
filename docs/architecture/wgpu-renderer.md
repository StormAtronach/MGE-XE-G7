# The wgpu renderer

MGE XE makes no Direct3D device. The game's draws go as records through shared memory to
`numidium.exe --live`, which draws them with wgpu (Vulkan or Direct3D 12) together with
everything MGE XE adds. This page is the
architecture of that renderer: the processes, the frame, every pipeline with its bind groups,
and the conventions that a change must keep. The reference for developers and mod authors is
[`RENDERER.md`](../../RENDERER.md). The player's docs are in the nirender plugin:
<https://github.com/StormAtronach/nirender-plugin/blob/master/README.md>.

The page cites functions and types, not line numbers. Two repositories take part:

- this repository: `d3d8.dll` (namespace `Deviceless`) and the helper `mgeHost64`
  (`mgeHost64/src/renderer.rs` and `mgeHost64/src/renderer/`);
- `nirender-plugin`, a sibling checkout: the MWSE plugin `akulakhan.dll` (32-bit) and the crate
  `nirender_wgpu` (`host/`, 64-bit), which `mgeHost64` links by path.

## 1. Processes

```text
Morrowind.exe (32-bit)                                 numidium.exe --live (64-bit)
+------------------------------------------+          +--------------------------------------+
| game code -- Direct3D 8 calls -->        |          | nirender_wgpu (crate)                |
|   akulakhan.dll (MWSE plugin)             |  shared  |   device, surface, window            |
|     ports of the renderer functions      |  memory  |   replay of the game's draws         |
|     records of each frame  ------------------ring---->  trait Extension, SceneView        |
| d3d8.dll (MGE XE, Deviceless)            |          |   overlay (F10), capture, errors     |
|   weather, settings, mge API, vis groups |          |                                      |
|     extension records 1-16 ------------------------>  DistantLand (impl Extension)        |
| MWSE.dll + Lua mods: mge.*, nirender.*   |          |   land, statics, grass, shadows,     |
+------------------------------------------+          |   water, volumes, lights, post       |
                                                      +--------------------------------------+
```

- `d3d8.dll` loads `Data Files\MWSE\lib\akulakhan.dll` and hands the game the plugin's own
  `IDirect3D8`. The plugin replaces the engine's renderer functions, writes each frame as
  records into the ring, and starts the helper.
- `Deviceless::present` (`d3d8/cpp/mge/mged3d8device.cpp`) adds MGE XE's own state as extension
  records. `d3d8.dll` loads no distant land; the helper reads the data files itself (see
  [distantland-data.md](distantland-data.md)).
- The helper draws in absolute f32 world space. The game's draws are camera-relative through
  the f64 origin of the scene record.

### Extension records (game to helper)

| Id | Record | Kept | Sent |
| --- | --- | --- | --- |
| 1 | environment (fog, sun, weather, scattering, camera flags) | no | every Present |
| 2 | shader state (chain, enabled flags, variables) | no | on a change |
| 3 | picture request (`mge.saveScreenshot`, the screenshot macro) | no | at Present |
| 4 | settings (`MGEFlags`, distances, water, lighting mode) | no | on a change |
| 5 | tune text (`nirender.tune`) | no | from Lua |
| 6 | water looks | yes | on a change |
| 7 | water masks (dry spaces) | yes | on a change |
| 8 | vis groups | yes | on a cell change or a load |
| 9 | status text (`StatusOverlay::setStatus`): warning, ms to show, text | no | at Present after a new text |
| 10 | the place of the player after a teleport, or of a game load and its wait (`distant_land.wait_on_load`): version, serial, position, interior name | no | a game load: at MWSE's native event 3 (the engine's resolve), with the loaded place (the reference's position and `WorldController::startingCell`), and again at native event 5 only when the place differs; a teleport across more than one cell or to or from an interior: at native event 5 |
| 11 | hello: version, `MGE_EXTENSION_FORMAT`, the build id of d3d8.dll (64 bytes) | yes | once, at the plugin's load |
| 12 | light settings (`Deviceless::sendLightSettings`): version, the engine's nine `[LightAttenuation]` values, the light limit asked and in force | yes | once, when the game is loaded |
| 13 | light records (`Deviceless::checkLightRecords`): version, the count, then for each of the game's light records its radius, colour, flags and id; from MWSE's native query 2 | yes | when MWSE's answer differs from its last answer; the check runs at a teleport, a door or the load of a game (MWSE's native event 5; a walk across the border of an exterior cell gives no such event), at the first frame after a load, and one time in each second of real time, in a menu too. Always at the load of a game. No check runs before the game resolved its ids for the first time (MWSE's native event 3: the load or the start of a game), where the first check runs: while the game reads its plugins it has only a part of its light records. So no record 13 goes at the main menu of a normal start |
| 14 | reload (`Deviceless::requestReload`, `mge.reloadDistantLand`): version, the number of calls since the start. The helper reads the core-mod files again before its next frame; a replay ignores it | no | at Present after a call |
| 15 | a Lua shape of the debug views (`nirender.debug.line`, `box`, `sphere`, `clear`), from the plugin; the layout is `debug_shapes_format` of nirender's host | no | one for each call |
| 16 | the weather of the game (`Deviceless::sendWeather`), for the post shaders | no | with each environment record |
| 17 | the cell of the next map tile (`Deviceless::mapTileSource`), which the helper draws from the distant land: version, x, y, the height of the sea | no | at a crossing of a cell border and at a new place, before the plugin's record of each such tile |
| 18 | the layer of the save (`MGE_DistantLandLayerSet`): version, the JSON text with its length. It has all changes of the distant land by mods ([mwse-api.md](mwse-api.md)) | yes | after a change by a mod and after each load |
| 19 | the switches of the distant land (`MGE_DistantLandSwitchesSet`): version, the count, a digit for the state of each switch of the list in `usage.data` | yes | when a mod sets a switch |

A kept record (bit `0x80000000`) stays in the stream, so a capture file holds it. Use kept
records for state. The next free id is 20. The ids are constants at the top of `renderer.rs`
and in `Deviceless`; each side names the other.

The environment flags (record 1): 1 exponential fog, 2 under water, 4 an exterior or an
interior like one, 16 in a water volume, 32 in a dry space, 64 in a menu, 128 a mouse click
in this frame, 256 a game was loaded (in one record only; the helper latches it in `data()`,
because a loading screen has no world frame), 512 the engine mixes its sun, ambient and fog
colours with the colour of the water (version 11, which also carries that colour and its
weight from Morrowind.ini `[Weather]`, for the caustics hooks).

### Messages (helper to game)

The helper's `Extension::messages` go at the end of each live frame into the shared memory
`<ring>.messages` (a ring of number, length, bytes; 64 KB; the plugin makes it). The plugin
reads it at each frame end and calls `MGE_StreamMessage(id, data, length)` of `d3d8.dll`
(`Deviceless::message`). A replay drops the messages.

| Id | Message | Sent |
| --- | --- | --- |
| 1 | distant land: version 1, reason 1 loaded / 2 arrived, the serial of the wait it answers (0 none) | `LOADED` once; `ARRIVED` after a game load or a jump of more than 2 cells, when `Statics::settled` (`renderer/arrival.rs`; or after 10 s). The pipelines that the host still makes do not hold it: the uber-shader draws their objects with the same look |

The wait of a game load (`Deviceless::sendGameLoadPlace`, W648 (b)): at MWSE's native event
3, in the engine's load, the game sends record 10 with the loaded place. The engine has not
moved the player yet, but the save's GAME record has set `WorldController::startingCell`
(+0x32C), and the player's reference has its loaded position. The game then moves the
engine's own loading bar (`Deviceless::waitInEngineBar`) until `ARRIVED` with that serial
comes back, or 5 s (MGE XE G7's `kResidencyBootstrapTimeoutMs`). It never opens or closes a
loading bar: the engine's loading menu hides and restores the whole interface, and a bar of
ours in play crashed the engine (W648). At event 5 of the load the game sends record 10
again, with no wait, only when the place is not the one of event 3. A move in play (a door,
a travel, Recall, coc) sends record 10 and does not wait, as in MGE XE G7. The frames of the
loading bar have no world: the crate calls `Extension::after_frame(scene)` at the end of each
live frame, and there the helper finishes its loads and streams the statics near the place
(`Statics::prefetch`). A frame with no place (the main menu) finishes the start check and the
loads of the terrain and of the statics, so both are on the GPU before the first game load. A
thread makes the GPU objects of the statics (`Statics::start_making`), so the menu goes on
meanwhile. A save loaded before they are there waits for the rest of them. The statics ask for no
subset before the wait gives them their world space. The game
holds its load only with `distant_land.wait_on_load` (on for a new file since 2026-11-17, the
owner's D581). Without it the helper's wait is open in world frames:
`statics report` counts the subsets that arrive in it apart ("arrivals during a wait").

`d3d8.dll` queues the reasons (`distantlandready.h`); the
Lua of MGE XE (`MGE XE Options/events.lua`) takes them through the FFI export
`MGE_DistantLandReadyNext` and triggers the MWSE event `distantLandReady { reason }`.

## 2. Device

`Renderer::new` (`nirender_wgpu`, `host/src/lib.rs`):

- Instance flags from the environment (`with_env`: `WGPU_VALIDATION`, `WGPU_DEBUG`, ...).
  Adapter: high performance, compatible with the surface. Backend: `[runtime]
  renderer_backend` (`auto`, `vulkan`, `dx12`).
- Features: `TEXTURE_COMPRESSION_BC` and `IMMEDIATES` (64 bytes, the view of a cast) always. Only when the adapter has them:
  `POLYGON_MODE_LINE` (wireframe pipelines), `TIMESTAMP_QUERY` and
  `TIMESTAMP_QUERY_INSIDE_ENCODERS` (GPU times), `INDIRECT_FIRST_INSTANCE` and
  `MULTI_DRAW_INDIRECT_COUNT` (GPU culling of the distant statics; without them the CPU
  chooses the places).
- Limits: the wgpu defaults, except `max_texture_dimension_2d` = min(adapter, 16384),
  `max_sampled_textures_per_shader_stage` = min(adapter, 32), `max_buffer_size` = the
  adapter's. So there are 4 bind groups and 8 storage buffers per stage; the statics cull uses
  all 8 in one stage.
- Formats: one depth format everywhere but the shadow map (`scene.depth_format`; the shadow map
  takes the same depth without its stencil, `Shadow::depth_format`, D109 gain 1): `Depth32FloatStencil8` when
  the adapter has it, else `Depth24PlusStencil8` (stencil bit `0x02` counts the dry spaces).
  With the float format the depth of the world view is reversed (near 1, far 0): the nirender
  host's `depth.rs` gives each pipeline its compare and each clear its value, and the shadow
  map keeps the plain convention.
  The game draws into an off-screen back buffer (`Bgra8Unorm`, else the first non-sRGB
  format of the surface; `Rgba8Unorm` in a replay), copied to the surface at the end of the
  frame.
- Multisampling: `ExtensionSettings::samples` gives the count of `graphics.anti_aliasing` (1, 2, 4
  or 8); the helper's device request (nirender `host/src/request.rs`,
  `choose_samples`) takes the largest count up to it that the adapter has for the colour
  format (with a resolve) and the depth format; a device without
  TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES takes only 1 or 4 (8 gives 4, 2 gives 1), and the log
  says `samples: asked N, using M`. With more than 1, the pass of the game draws
  into a multisampled colour target and a multisampled depth target (`Player::ms_color`,
  `ms_depth`); the colour resolves into the back buffer at the end of each pass
  (`resolve_target`). Every pipeline that draws into that pass takes
  `SceneView::multisample` (`PipelineKey::samples` for the game's draws); a texture of the
  game or of the extension keeps one sample (`RetainedView::samples`, `ReplayView::samples`).
  The readers of the depth get a copy with one sample, the nearest sample of each pixel, as the
  depth resolve of DXVK on the Direct3D 9 path. It is a draw without antialiasing too, because a
  texture copy of this depth format is slow (`depth_copy.rs`, `Player::copy_depth`). After `Extension::post` wrote the back buffer, the renderer loads it
  into the multisampled colour (`Player::load_color`) for the draws of the interface. The
  grass and the distant statics of the frame draw with alpha to coverage when
  `graphics.transparency_antialiasing` is on, and write no alpha into the back buffer.
- Surface: the present mode from `graphics.vsync` (FIFO with vsync on, else `AutoNoVsync`;
  `MGE_XE_PRESENT` over it for a test), frame latency 2.

## 3. The frame

### 3.1 Command buffers and submits

One frame is one submit: `[deferred buffers of the extension, in defer order..., main
encoder]`. An extension never submits. For GPU work before the frame it records its own
encoder and calls `scene.commands.defer(encoder.finish())` (`FrameCommands`); the host sends
those buffers first. `queue.write_buffer` is staged until that submit, so it lands before
every buffer of the frame: a buffer that two deferred encoders read must not get two values
in one frame.

Other submits happen only on demand: a game read of pixels or a copy into a render texture
mid-frame (a flush), picture files, the growth of the statics pools and a statics report. The
encoders of the shadow map and the reflection wait for the frame's submit, with
`MGE_XE_GPU_TIME=1` too: their time is a pair of the frame's stamps (nirender's
`host/src/stamps.rs`, the kind `Before`), live and in a replay, with no wait and no submit of
their own.

### 3.2 Order

Recording order in the main encoder; the deferred buffers run before all of it.

```mermaid
flowchart TD
    subgraph deferred["Deferred command buffers (run first, same submit)"]
        R["ripples: rain and player waves (Rgba16Float ping-pong)"]
        C["distant statics, cull: compute per set (main, mirror, 4 shadow cascades)"]
        L["distant lights, cull: compute"]
        S["shadow map: for each of the cascades that the frame draws (the first, and one or more of the 3 others), land + statics + table casts into the Depth16 cast texture, then a copy into its layer of the map"]
        W["water reflection: sky replay (no depth write), then land and statics (mirror set); mip levels"]
    end
    subgraph main["Main encoder"]
        P0["game pass: sky draws (back buffer + D24S8; multisampled targets resolved into the back buffer with graphics.anti_aliasing)"]
        P1["before_world: distant land, statics set 0, glows and smoke past the far plane of the game"]
        P2["copies: picture before world, depth; game pass reopened, depth cleared"]
        P3["game world draws (game draw shader + extension frame group)"]
        P4["sorted blends of the table, where the engine flushes its queue in the world scene"]
        P5["after_world: grass; then the copy of the world depth for the post chain"]
        P6["blend pass: distant land under the game's picture"]
        P7["draw_world_end: glows and smoke in the blend, sea caustics, far water, water volumes"]
        P8["water scene: class 10 replaced by the MGE water plane (dry-space stencil)"]
        P9["sorted blends of the table, at the end of the scene that flushes the queue"]
        P10["first-person draws"]
        P11["post: HDR, depth, the shader chain, blit (own passes)"]
        P12["UI draws"]
        P13["copy to surface, overlay pass, present"]
    end
    R --> C --> L --> S --> W --> P0
    P0 --> P1 --> P2 --> P3
    P3 -- "queue flushed in the world scene" --> P4 --> P5
    P3 -- "queue open: water shown or shadows on" --> P5
    P5 --> P6 --> P7
    P7 -- "water shown" --> P8 --> P9 --> P10
    P7 -- "shadows on, no water" --> P9
    P7 -- "queue flushed in the world scene" --> P10
    P10 --> P11 --> P12 --> P13
    S -. shadow map .-> P3
    S -. shadow map .-> P5
    S -. shadow map .-> P7
    W -. reflection .-> P7
    W -. reflection .-> P8
    C -. indirect draws .-> P1
    C -. indirect draws .-> W
    C -. indirect draws .-> S
    L -. glow and smoke lists .-> P1
    L -. glow and smoke lists .-> P7
    P2 -. depth before the world .-> P7
    P2 -. depth before the world .-> P8
    P5 -. world depth .-> P7
```

The sorted blends of the table have two places (`Plan` in nirender's `host/src/engine/plan.rs`). When the
engine flushes its queue in the world scene, they come before the extension's world end, with the depth of the
world (P4). When the queue stays open (the water shown, or the shadow manager on), the extension's world end comes
first, and they wait for the scene that flushes the queue (P9): with the water shown, after the water plane. A held draw in its place
(`draw_held_in_order`) comes inside the sorted blends, at either place.

The shadow map is the extension's frame shadow map (`FrameParameters::shadow_map`) of the game's draws: a
Depth16Unorm array of 4 layers, one for each cascade, read through a comparison sampler (W874). The grass
binds it too, and so do the surfaces of the water volumes when their shadow setting is on. The land and the
distant statics do not. So the cascades end at the game's view range, where these receivers end
(`shadow::receiver_reach`; never past the draw distance). The reflection is in the frame group of the water, for the plane and for the surfaces
of the volumes. The held draws and the water plane get the depth before the world (P2) when it was kept. When
they read the depth, the held draws get the copy of the world depth made for the post chain at the world's end
(P5), or a copy of their own when there is no post chain; the water plane gets a copy of its own.

| Step | Extension hook | Pass | Condition |
| --- | --- | --- | --- |
| frame values, ripples | `frame` (first world draw) | deferred | ripples on and game time moved |
| statics cull | `before_world` -> `Statics::prepare` | deferred compute | GPU culling |
| lights cull | `before_world` -> `DistantLights::prepare` | deferred compute | night, exterior, `lights.data` loaded |
| smoke cull | `before_world` -> `DistantLights::prepare_smoke` | deferred compute | day or night, exterior or like an exterior, above the water, smoke sources in the cell's block of `lights.data` |
| shadow map | `before_world` | deferred ("shadow map") | shadows on, distant cell |
| water reflection | `before_world` | deferred ("water reflection", levels) | water in view |
| land, statics, glows and smoke past the far plane | `before_world` | game pass | distant cell |
| sorted blends (P4) | none: the host's table | game pass | the engine flushes its queue in the world scene |
| grass cull | `after_world` | deferred compute | grass on, distant cell |
| grass | `after_world` | game pass | distant cell |
| blend | `blend` | own pass, colour only | `before_world` drew |
| glows and smoke in the blend, caustics, far water, volumes | `draw_world_end` | game pass | held shapes, far water, or glows or smoke of `before_world` |
| water plane | `draw_water_plane` (class 10) | game pass | water cell |
| sorted blends (P9) | none: the host's table | game pass | the queue open: at the end of the scene that flushes it |
| volumes in place | `draw_held_in_order` | game pass | a surface with its own stencil, inside the sorted blends |
| post | `post` | own passes | chain not empty |

The host asks for a new game pass after every copy, target change or extension pass; the pass begins at its first draw, and a pass asked for that did not begin gives its clears to the next one on the same targets (nirender d057471). A pass that begins calls
`BoundGroups::forget` there, so groups 0 to 2 of the game draws are set again. The game's draws before the world and after the post chain (the sky, the interface) bind a small group 1 of their own textures, with copies of their records whose slots name it (nirender c11bbef): wgpu does work for each texture of a group at its first bind in a pass.

## 4. Pipelines and bind groups

Group 0 changes least and the last group changes most, within each pipeline. No pipeline has
an empty group or an automatic layout. Only the casts of the table use immediates (push constants),
for the matrix of a view: a change of group 0 makes wgpu check the texture arrays of group 1 again.
"Rate" is how often the bound group object changes. V = vertex, F = fragment, C = compute.

### 4.1 Host: the game's draws (`nirender_wgpu`)

**"game draw"**: one pipeline per `PipelineKey` (vertex format, topology, blend, depth,
stencil, cull, fill, colour mask), one layout "draw" for all. WGSL: `host/src/shader.wgsl`
plus the extension's `draw_shader` text (its `draw.` becomes `draws[record].` when the
shader is made). Vertex buffers: slot 0 the game's vertices (a chunk of the vertex pool:
the vertices of all meshes in buffers of 64 MB; the draw names its base vertex), slot 1 a
"vertex defaults" buffer (instance step, zeros, as long as the instance buffer) for
attributes a vertex lacks, slot 2 the instances (80 bytes: the world matrix at locations
9-12 and the index of the draw's record at 13). Indices `Uint16` in chunks of the index
pool (16 MB); the draw names its first index. Since 2026-10-16 (plan 0.5 entries TD1, TD3).

| Group | Layout | Bindings | Rate |
| --- | --- | --- | --- |
| 0 | extension frame | 0 uniform `FrameParameters` (512 B), 1 texture (the extension's texture, or white), 2 sampler, 3 uniform cluster grid, 4-5 storage cluster table and indexes, 6 storage lights of the frame, 7 storage bone palette (V), 8 storage records of the draws (`array<Draw>`, VF), 9 storage light indexes of the retained instances, 10 uniform `Scene` of a view (256 B, a dynamic offset: every set of group 0 passes one), 11 storage lights of the retained instances, 16 depth array `extension_shadow_map` (the shadow map, or a 1 x 1 map of depth 1), 17 comparison sampler `extension_shadow_sampler` (linear, clamp, LessEqual), 18 depth `far_land_depth` (the saved depth of the distant land of the frame before, or a 1 x 1 stand-in; only `fs_past_far` reads it), 20 depth array `extension_point_light_shadows` (a layer of six faces for each point light with a shadow, or a 1 x 1 map of depth 1) | frame |
| 1 | draw texture arrays, tier A (an adapter with binding arrays) | 0 `binding_array<texture_2d>` of the frame's textures (the room of `runtime.renderer_texture_slots`: 16320 at most when automatic; the pinned textures of the retained instances and the frame's own share it, 256 stay the frame's; a texture pinned after the frame's start draws from a slot of the frame for that frame, nirender 82142ba), 1 `binding_array<sampler>` (64) (F); a stage reads by the slots in its record | pass (a variant for a pass into a rendered texture of the game; a small group for the sky and the interface) |
| 1 | draw textures, tier C (an adapter without binding arrays; since nirender b364cfb; `MGE_XE_TEXTURE_TIER=a\|c` forces a tier) | 0-5 texture, 6-11 sampler of the draw's set (F), in the world shader of tier C (`request::texture_access_wgsl`) | draw: each draw, table call and replayed draw binds the group of its set (`Renderer::stage_group`); the groups are kept by set in the renderer and dropped when one of their textures changes its view or goes |

The groups are set only when they change (`BoundGroups`), as are the pipeline, the stencil
reference and the buffers of slot 0 and the index buffer; slots 1 and 2 once a pass. A draw
is `draw_indexed(first index.., base vertex, first instance..)`: its record is read by
`draws[instance.record]` in both stages. A copy of a draw (clipped at a water plane, replayed
into a reflection) takes a record and instances from the end of the room of the frame.

**retained instances** (plan 0.5 entry T4, 2026-10-16, `host/src/retained.rs`): the shapes
the plugin retains (mode gpu) have a record and an instance in a segment at the start of
the record and instance buffers that stays from frame to frame. Their record has bits in
`light_range.w`: 2 the world matrix from the instance, 4 the matrices, fog, ambient light,
pixel step, clip plane and the extension's shade values from the `Scene` uniform of the
view (binding 10), 8 the lights through the indexes (binding 9) into their own table
(binding 11), which the extension shades once a frame as the lights of one opaque draw of
the world. At the start of the world and in each replayed view the helper tests the bounds
against the planes of the view on the CPU and draws the instances in view (in the main view, only
those of the last INSTANCE_SHOWN list, the instances that the engine displayed; form D) with one
`multi_draw_indexed_indirect` for each bucket (pipeline, stencil reference, pool buffers,
and without the arrays the textures), before the draws of the game. The order, since
2026-10-16: the buckets without blending and without an alpha test go first, front to
back by their nearest draw, and their draws go front to back. The buckets with an alpha
test follow. The blended buckets keep the order they were made in, so a base pass comes
before its blend pass. The extension's shader
text reads the record through `draw_view()`, `draw_fog()`, `draw_counts_w()`,
`draw_extension(i)`, `light_at(at)` and the like (the crate rewrites `draw.view` and the
others when the shader is made), so a retained draw gets the values of its view.

The records of the retained instances come from `nirender-plugin/src/instance_stream.rs`
(the tags are in `src/capture.rs`): 23 INSTANCE, the geometry, material, class, flags,
rotation, translation and colours of a shape; 24 INSTANCE_DRAW, a draw of it in the place
of a SHAPE; 25 INSTANCE_DELETE; 26 INSTANCE_LIGHTS, the keys of its lights;
28 RETAINED_SCENE, the ambient light and the fog of the
scene; 35 INSTANCE_PARTICLES, the particles of a particle instance for one draw; 49
INSTANCE_SHOWN, the instances that the engine displayed in the main view since the last such
record (form D). An
INSTANCE_DRAW can carry the engine's effect stages of that draw (flag 16: the environment
map and the fog map of the dynamic effect state, when it has one) and the fog (flag 32). Tags 29 to 34 (bones, tile copies,
the sorted queue, the walk, the lights) are in `src/capture.rs`. The plugin sends a record
only when the shape changed; a particle instance sends its particles at each draw.

Switches for diagnostics and tests, never for a player (the A/B switches of finished
steps retired at the review of checkpoint 4, nirender 6c8586d): `MGE_XE_CLUSTERS=0/1` (overrides
`distant_land.clustered_lights`), `MGE_XE_INDIRECT=0`, `MGE_XE_ARRAY_CAP` and
`MGE_XE_RECORD_LIMIT` (test limits). In the plugin:
`NIRENDER_RETAINED=off|gpu` (default gpu), `NIRENDER_PORT_TIMING=1` (times each
live port call). MSOC is not
supported with this renderer (the nirender README.md, "Before you install":
<https://github.com/StormAtronach/nirender-plugin/blob/master/README.md#before-you-install>).

**"particle quads"** (compute, `host/src/particle_quads.rs`): the particles of a draw (20
bytes each) go into an input buffer of the frame, and the pass writes four vertices of 36
bytes for each particle, as `NiDX8Renderer::RenderPoints` writes them. Group 0: 0 storage
input (read), 1 storage vertices (read and write), 2 uniform job (256 B, a dynamic offset:
the camera's right plus up and up minus right, times the radius; the first particle, the
count, the first vertex). Workgroups of 64. Each system
gets its own ranges in the frame, also a system drawn twice. The pass goes into the frame's
commands before its draws; the draws then take the path of any shape.

**"screen draw"**: film frames and screen-space draws. Group 0: texture, sampler (F); a new
group per draw. Depth test always, no depth write.

**overlay**: made by `egui_wgpu` inside the crate.

### 4.2 Helper: the view group, distant land and statics

**The view group** (`renderer/view.rs`, `ViewBinding`) is group 0 of each helper pipeline
that draws into the world: the land, the statics, the glows, the grass, the water, the dry
spaces, the caustics and the water volumes. One layout, and one group object for each view of
the frame, each with its own uniform buffer:

| View | Number | Projection | Pipelines |
| --- | --- | --- | --- |
| main | 0 | the land's (far plane at the draw distance) | land, statics set 0, glows, smoke |
| mirror | 1 | the mirror of the water | land and statics in the reflection |
| shadow 0 to shadow 3 | 2 to 5 | the cascades of the shadow map | land shadow, statics shadow |
| game | 6 | the game's | grass, water plane, dry spaces, caustics, water volumes |

| Binding | Holds | Stage |
| --- | --- | --- |
| 0 | uniform `View` (`u`): view projection, eye, fog colour, fog (exponential start and divisor, linear start and end), flags, sun direction, sun colour, ambient, the scattering (sun position, sky, outscatter, inscatter, sun altitude) | VF |
| 1-3 | the distant lamps (`LampBinding`, `renderer/lamp_grid.rs`): uniform `LampValues` (the grid's place and layout, the strength of the frame, 1 for the original lights, the camera's z axis, the haze: its strength k, the power of the fog on it and the widths of its two ramps, and its end: the draw distance and the water plane; the motion: the game's time and the flicker depth), storage `lamps` (64 bytes a lamp), storage `lamp_grid` (the two levels of the grid and the lists) | F |

The number of a view is the number of a statics set. The groups are made again when the
lamps change (`LampBinding::generation`). `before_world` writes the main, mirror and
shadow views, and the game view at its start, in each frame with a world. The values of one
pipeline only are in its group 1: `eye.w` of the view is 0 (the view range of a handoff, the
time and the water level are values of a pipeline).

The pixel shaders of the land and the distant statics add the light of the lamps
(`lamp_grid::LAMP_LIGHT_WGSL`) with the light functions of the near lights
(`LIGHT_FUNCTIONS` of `renderer.rs`). `LampBinding::set_frame` writes the strength and the
camera's z axis in each frame with a world; the strength is 0 in an interior and by day.
The light of a lamp flickers or pulses by its light flags, as the fork's `dlAnimation` does
(`lamp_grid::LAMP_MOTION_WGSL`, W449 step 4). `lamp_motion` takes the first kind in the order
slow pulse, pulse, slow flicker, flicker; a fire flag alone gives no motion. The phase of a
lamp comes from its place (`lamp_phase`, stored in `GpuLamp.phase`). The time is the game's
simulation time (`MotionFrame`), so the light is still while the game's time is stopped. The
depth comes from the tunable `lights.lamps.flicker` (start 0.4, the fork's). The light on the
surfaces and the haze take the same motion.
The same walk gives the light of the lamps in the air, without the facing and only from
the lights at or above the water plane; the fog (the part `fog` of `core/XE Common.wgsl`) adds it
as the lamps' haze (D498), with k from the tunable `lights.lamps.haze`. With the camera at or under the water
plane (`u.eye.z <= u.flags.w`, the test of the sun's light in the air) there is no haze, in the
main view and in the mirror.

**"distant land"** (fill, lines, mirror fill, mirror lines; `make_gpu` in `renderer.rs`).
Vertices: 20 bytes (`Float32x3`, `Unorm8x4`, `Unorm8x4`), indices `Uint32`.

| Group | Layout | Bindings | Rate |
| --- | --- | --- | --- |
| 0 | view | as above | view (main or mirror) |
| 1 | distant land | 0 uniform `Land` (VF), 1-5 textures atlas, material, flags, albedo, patterns, 6 sampler (F) | fixed |

**"distant land shadow"**: the view group only (one per cascade). Depth only: no fragment
stage, the Depth16Unorm cast texture with the casters' depth bias, and the unclipped depth where
the device has `DEPTH_CLIP_CONTROL`.

**"distant statics"** (back/front cull x fill/lines; `make_gpu` in `renderer/statics.rs`).
Vertices: 20 bytes (`Float16x4` position and palette number, `Unorm8x4` normal, `Unorm8x4`
colour, `Float16x2` uv); instance 80 bytes (locations 4-8); indices `Uint16`. Draws:
`multi_draw_indexed_indirect_count` per texture, or the CPU path.

| Group | Layout | Bindings | Rate |
| --- | --- | --- | --- |
| 0 | view | as above | set (the view of the same number) |
| 1 | distant statics | 0 uniform `Set` (range, handoff) (VF), 1 storage palettes (V), 2 sampler (F) | set (main, mirror, shadow 0 to shadow 3) |
| 2 | distant statics, textures | 0 texture (F) | texture |

A subset shows as soon as it is on the GPU: the fade-in of 2026-10-15 is gone (W53, the
owner's D398). The instance data still has the subset number in `subset.w`.

**"distant statics shadow"**: the same pipeline layout, with the view of its cascade.
Depth only, as the land: its fragment stage has only the alpha test (a discard), and no colour
target. The casters of the last cascade take at least the level of detail of the
tunable `shadow.far_level` (the `limits.z` of their cull).

The GPU chooses the grass before it draws (`statics/grass_gpu.rs`): the CPU picks the tiles that can
be in the view, then three compute passes test each place, place the subsets and write the records.
Each subset is one indirect draw. The grass goes to `distant_land.grass.distance` view ranges and
gets sparser past the first.

**"grass"** (fill, lines): group 0 the game view; group 1 "grass" (uniform `Grass`, sampler,
the shadow map and its comparison sampler; frame); group 2 the statics texture layout (texture
run). The grass reads the view projection, the eye, the sun direction and the linear fog
(`u.fog.zw`) from the view. Its own uniform has the end of the grass, the fog colour of the
near cells, its sun colour and ambient light (also in a frame without a sun direction, where
the view has none), the wind, the player, the matrices from a position less the eye to the
four cascades of the shadow map, the far ends of their slices, their depth ranges, the view
axis, the values of the filter, the texel sizes of the cascades, and the looks. The map is a
1 x 1 map of depth 1 until the session has a shadow map. Instance 64
bytes (locations 4-7; 7.x is the share of the subset that is in, computed on the CPU).

**"distant statics, cull"** (compute, `renderer/statics/cull.rs`; entries `cull` and
`compact`, workgroup 256). Group 0, one per set: 0 uniform, 1-5 storage read (places,
subsets, vis groups, world list, buckets), 6 storage flags, 7 storage indirect draws, 8
storage counts (atomics). `cull` runs over the places, `compact` writes the draws of each
texture in a fixed order.

**"distant lights, cull"** (compute, `renderer/distant_lights.rs`): group 0: uniform,
sources, glow list, indirect arguments (atomics). **"distant lights, glows"**: group 0 the
main view; group 1: uniform `Glow` (range, point, screen) (VF), glow list (V);
`draw_indirect`, no vertex buffers, additive, no depth write. The vertex entry chooses the part
(`GlowPart`): `vs_past` keeps the glows at and past the far plane of the game, drawn in
`before_world` against the depth of the land; `vs_blend` keeps those before it, in the last
512 units (the blend), drawn in `draw_world_end` with the game view and the depth of the game;
`vs` keeps all, for a view of its own. A glow fades in over the blend. A glow is the point of light of
W449 step 6: it shows only where the lamp's glowing part (the glow radius of its record) is
under 2 pixels across. The glows are steady: the flags of a source give its glow no flicker
or pulse (W449 step 4; the lamps' light moves).

**"distant lights, smoke cull"** (compute, `renderer/distant_lights.rs`, W449 step 7): the
same layout as the glows' cull, over the smoke sources (16 bytes each: the place and the
strength); a kept column adds its six puffs to the instance count, with its seed (the fork's
hash of its place) and its fade in over the blend. **"distant lights, smoke"**: group 0 the
view; group 1: uniform `Smoke` (range: the view range, the simulation's time, the opacity, the
rise; wind: the wind, the drift, the half width of a puff; clip: the projection's x and y
scales, the puffs of a column; ash: the colour) (VF), column list (V); `draw_indirect`, no
vertex buffers, alpha blend, no depth write. The vertex entries and the parts are those of the
glows, by the distance of the column's source; each part draws its smoke after its glows. The
smoke has no darkness rule: it is chosen at day and at night, not under water.

### 4.3 Helper: shadows

**"shadow map"** (`renderer/shadow.rs`): a Depth16Unorm array of 4 layers (the map, read by
the receivers) and a Depth16Unorm cast texture of one layer. Each cascade's casters draw into
the cast texture, cleared to 1, and a copy puts it into the cascade's layer: the table casts bind
the frame group, which holds the map, so the map cannot be their attachment. The receivers filter
the map with a tent of 5 x 5 texels from 9 bilinear compares (`shadow_filter`, the core-mod hook).
The far cascades take turns (`Turns`, the tunable `shadow.far_every`, 4 at the start): cascade 0
draws in each frame, cascade 1 in each second frame, cascades 2 and 3 in one frame of 4 each. Between
its turns a cascade keeps its layer together with the matrix that the layer was drawn with, so the
receivers read the right place and nothing goes to the GPU for it, its statics cull too. While they
take turns, cascades 1 to 3 are 10 % larger than their slices, the room for the camera to move. A
layer is drawn again at once when the slice of the view leaves it (a fast turn), when the sun jumps,
at a game load or a far move, and when other classes cast.
**"shadow debug"**: 0 the depth array (F), read with `textureLoad`; 1 group and its pipeline,
made only while the debug view `shadow-map` is on (`Shadow::set_debug`).

### 4.4 Helper: water

**"water"** (fill, lines, cut; `renderer/water.rs`): group 0 the game view; group 1 the
shared water layout, a new group each frame (`gpu::frame_group`). The water reads the
camera, the exponential fog (`u.fog.xy`), the far fog colour and the scattering from the
view.

| Binding | Holds | Stage |
| --- | --- | --- |
| 0 | uniform `Water` (`water`): view matrix, plane, time, sun, sky colour, debug and underwater, projection, size, waves, mirror, land | VF |
| 1, 2 | reflection texture, clamp sampler | F |
| 3, 4 | waves (3D texture), wave sampler | VF |
| 5 | copy of the picture | F |
| 6 | copy of the depth (depth texture) | F |
| 7, 8 | rain and player ripples | F |
| 9 | depth of the reflection | F |
| 10 | depth before the world, or a 1x1 "no land" depth | F |
| 11-16 | the light of the frame for the water volumes: uniform `lighting`, shadow map (depth array), storage lights, uniform clusters, storage cluster table and indexes; stand-ins in the group of the plane | F |
| 17 | the comparison sampler of the shadow map | F |

The light of the frame is in the water group, not in the view group: the crate gives the
lights of the frame to an extension only in `draw_held`.

**"water reflection level"**: group 0 texture, sampler; one group per mip level.

**"water dry spaces"** (zero, count plane, count behind; `renderer/water/dry.rs`): the game
view and the water layout as groups 0 and 1; stencil writes only, no colour.

**"water volume"** and **"water volume, far"** (`renderer/water/volume.rs`): one pipeline per
key; a mod water shader adds its own module.

| Group | Layout | Bindings | Rate |
| --- | --- | --- | --- |
| 0 | view | the game view | frame |
| 1 | water | as above, with the light of the frame | call |
| 2 | water volume mesh | 0-1 textures of the mesh, 2 sampler (F) | mesh (mod shaders: one group per texture pair a frame) |
| 3 | water volume | 0 uniform `Surface`, dynamic offset (VF) | draw (offset) |

**"caustics"** (plain, cut): group 0 the game view (the camera, the sun direction, the linear
fog); group 1: uniform `Caustics` (`c`), depth, waves, sampler (F); a new group each frame.
Multiply blend.

**"ripples"** (step, player): group 0: texture, sampler, uniform with a dynamic offset; one
group per ping-pong texture.

### 4.5 Helper: blend and post

**"blend"**: group 0: uniform, picture (non-filterable), depth (F); a new group each frame.
Alpha blending, colour only.

**post chain** (`renderer/post.rs`): one pipeline per shader pass, one pipeline layout
"post shaders" for all, three groups:

| Group | Bindings | Rate |
| --- | --- | --- |
| 0 frame | 0 uniform of the variables (`u`), 1 linear depth `depthframe` (non-filterable), 2 waves `watertexture` (3D), 3-8 the six samplers, 9-10 the lights of the frame, 11 the float scene before the tone step `hdrframe`, 12 the uniform `world_around`, 13-14 the sun's shadow map and its comparison sampler, 15 the height map of the land (`renderer/land_height.rs`, made once for each distant land), 16 the normals of the game `normalframe` (the host's `normal_pass.rs`: the table's solid draws again, before the chain, only when a shader that runs calls `surface_normal`), 17 the light of its own `glowframe` (the picture before the chain times 1 less the alpha of the scene picture, made once a frame and only when a shader that runs names it) | frame (one group) |
| 1 shader | 0 uniform `modv`, 1-10 the shader's own textures `tex1` to `tex10` | shader (made at load, kept with the shader) |
| 2 pass | 0 uniform pass information, 1 `lastshader`, 2 `lastpass`, 3-10 `pass0` to `pass7` | pass |

**"post depth"** (R32Float), **"post blit"** and **"post hdr"** (one `blit_layout`), and
**"post debug"** (the debug view `post`) are full-screen passes with one group each.

## 5. Conventions for a change

- **One submit a frame.** Defer pre-frame GPU work; `submit_now` only where the result is
  read at once.
- **Bind groups from least to most changing**: group 0 the frame, the last group the draw.
  Use a dynamic offset into one pooled uniform buffer for per-draw values.
- **Uploads with `queue.write_buffer`**; no buffer made per frame. A bind group made each
  frame goes through `gpu::frame_group`, so the marks count it.
- **A label on every GPU object**, and a debug group around each part drawn into the game's
  pass, so a capture tool and a validation message name it.
- **Errors**: `gpu::watch` logs uncaptured errors (`gpu error N (kind, adapter ...)`) and
  the program goes on; the broken draw or pass does nothing. A lost device is logged, a
  message box comes up, and the host drains the stream. Post shaders of mods compile inside
  an error scope, in a live session on a thread of their own (`post/compile.rs`). After a shader or layout change, look for `gpu error` in the log.
- **Group 0 is the view group** (`view.rs`) for a helper pipeline that draws into the
  world: put a value that each pipeline of a view shares into `View`, and a value of one
  pipeline into its group 1. A uniform struct in Rust gets a test of its size against its
  WGSL struct.
- **WGSL** lives in Rust string constants, composed with `format!` (for example
  `view::wgsl()` starts each shader of the view group with `View` and the lamps).
  Mod shaders are `.wgsl` files: post shaders (see
  [`mgeHost64/POST_SHADERS.md`](../../mgeHost64/POST_SHADERS.md)) and water shaders (see
  [`water-shaders.md`](../water-shaders.md)).
  [`shader-mod-reference.md`](../shader-mod-reference.md) lists what they can use.
- **Features**: ask only for what the adapter has, and keep a fallback.
- **Switches**: an environment switch `MGE_XE_<NAME>` for an A/B and a fallback; GPU times
  with `MGE_XE_GPU_TIME=1`. The helper's stamps of the frame run live and in a replay
  (nirender's `DEVELOPERS.md`). The work in an encoder of its own before the frame has stamps
  of the kind `Before` (section 3.1).

## 6. Review of the bind group layouts (2026-10-15, closed)

The review found six points that a reader who knows the usual layout would ask about. None
was a cost: the bind groups made each frame cost 0.067-0.085 ms (18-21 groups). The owner
chose to change them for the reader (plan item D1). Each step was equal to the pixel in a
replay A/B of 32 captures against the build before (baseline, water volumes with a mod
water shader, grass by day and at night), with no GPU errors.

1. **Group 0 meant something else in each pipeline**: the baked light (land, statics), grass
   values, the glow view, water, caustics. Now group 0 is the view group (section 4.2) in each
   helper pipeline that draws into the world (MGE c80148c, 341176c, b97394f, 3b04a57,
   223cbb1). The game's draws keep the crate's own group 0 (the extension frame): the helper
   draws with the projection of the land, so the two cannot share one group object, and a
   group 0 shared with the crate would change the interface of both repos.
2. **One layout at two group numbers**: the "distant land" layout was group 1 of the land
   and group 0 of the land shadow; the statics texture layout was group 2 of the statics and
   group 1 of the grass. Now the land shadow has the view group only, and the texture layout
   is group 2 in both.
3. **Bindings that a shader did not read**: the statics shadow pipeline had the baked-light
   group in its layout; the land shadow group had the five land textures. Now both shadow
   pipelines read their view from group 0.
4. **Per-frame data in the per-draw group**: group 3 of the game draws held the lights of the
   frame and the bone palette. They are now bindings 6 and 7 of the crate's group 0, and
   group 3 is the per-draw slot only (nirender-plugin 086533b).
5. **Post: one group of 31 bindings, made for each pass**. Now three groups: frame, shader
   (kept with the compiled shader) and pass (MGE 17897f3). The names in the post shaders did
   not change.
6. **Water volumes**: the light group was set again for each surface, and a mod water shader
   got a new mesh group for each draw. The light is set once for each call (MGE dd84691) and
   is now part of the water group (223cbb1); the mesh groups of mod shaders are kept for a
   frame by texture pair (e257386).
