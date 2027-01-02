# Distant land data and generation

The generated data set under `Data Files\distantland`, who produces and consumes it, and
the formats involved. Companion to [`ARCHITECTURE.md`](../../ARCHITECTURE.md) §7.

## 1. File inventory

| File | Format | Producer | Consumers |
| --- | --- | --- | --- |
| `version` | 1 byte; must equal `MGE_DL_VERSION` (25). Every other value is rejected | generator | helper (`version_problem` in `renderer.rs`), MGEXEgui (`read_version`) |
| `generation_state.bin` | complete-or-absent state and required-artifact inventory | generator | helper at its start (`check_output`) and MGEXEgui (`open_output_snapshot`) |
| `checked_inputs.txt` | the hashes of the inputs of the last check that found the output current; not part of the output ([caching and startup](../../distantland/docs/architecture/caching-and-startup.md)) | generator (the check at the start) | the same check at the next start |
| `generation_report.toml` | advisory metrics, warnings, contract results, bounded stage timings, and the file names of the run's plugins | generator | users, profiling tools, and MGEXEgui (GPU memory estimate when nothing was regenerated; on Home, the plugins added or removed since the run) |
| `terrain.bin` | `XELAND02`, see [`terrain-bin.md`](terrain-bin.md) | generator | helper |
| `statics\static_meshes_000..127` | 128 fixed `XESTAT07` v7 shards | generator | helper (`read_catalog` in `renderer/statics.rs`) |
| `.writer.lock` | writer/session lock | generator, helper | generator (exclusive), helper and MGEXEgui (shared, while they check the output) |
| `terrain_atlas.dds` | DXT1 mip chain (atlas of baked terrain tiles) | generator | helper |
| `terrain_material.dds` | A8B8G8R8, point-sampled material index map | generator | helper |
| `terrain_material_flags.dds` | A8B8G8R8, point-sampled material flag map | generator | helper |
| `terrain_patch_albedo.dds` | DXT1 low-frequency albedo, mipped | generator | helper |
| `terrain_blend_patterns.dds` | A8B8G8R8 blend-pattern tile sheet | generator | helper |
| `statics\usage.data` | placements + vis groups (§4) | generator | d3d8.dll (vis groups), helper (placements), MGEXEgui (trailing stat) |
| `lights.data` | `XELIGHT1` v3, the placed lights and the smoke sources by block (§4a) | generator (`generation/lights.rs`) | wgpu helper only (`renderer/distant_lights.rs`) |

All payloads use fixed paths. `generation_state.bin` is the sole publication authority;
`lights.data` is an optional entry of its inventory (see §4a). The
fixed shard set is complete only when all 128 files are inventoried and validated. Routine startup
does not parse `generation_report.toml`, so a missing, malformed, or edited report cannot change
serveability.

The formats are declared in Rust only; the C++ copy, `dlformat.h`, had no reader and went (W840). The writers and the
readers are in the crates of `distantland/`, mostly in `distantland/crates/formats`.
`MGE_DL_VERSION` is the whole-output-tree gate; use it when a breaking change has no narrower
asset-specific interlock.

MGEXEgui checks the current version, state, all fixed shards, and the required files only; it is
not a storage parser.

In the helper (`numidium.exe --live`, see [`RENDERER.md`](../../RENDERER.md)), `DistantLand::load` reads the files itself: the `version` byte
(`version_problem`), then the tables of all 128 shards (`statics::tables_problem_in`,
with the checks of the formats crate, without the geometry), then `terrain.bin` with its DDS set, the shards and
`usage.data` (`read_catalog`), and `lights.data`. It does not validate `generation_state.bin`,
and takes no session pin on `.writer.lock`. A wrong or
missing version byte, or a shard whose tables the formats crate refuses, turns distant land off for the session
with a message in `nirender-host.log` and the F10 overlay that asks for a new generation in
the MGE XE GUI. Any other shard or `usage.data` failure turns off only the statics, grass and
far water; the terrain stays.

## 2. Terrain (`terrain.bin` + DDS set)

`terrain.bin` carries a 116-byte header (world origin/size, atlas/tile/gutter/material/
blend-pattern geometry, vertex stride, index format, mesh count), per-mesh headers
(bounding sphere/box, vertex/triangle counts), then a geometry blob of 20-byte vertices
(position, packed normal, colour) and 16- or 32-bit indices (chosen per mesh by vertex
count). The byte-level contract is [`terrain-bin.md`](terrain-bin.md).

The helper reads the file and the five DDS textures on a load thread (`DistantLand::load`).

## 3. Distant statics (`statics\static_meshes_000..127`)

[static-lod.md](static-lod.md) describes the component-provenance and cumulative
face-count mechanism end-to-end.

`XESTAT08` v8 has a 160-byte header, `static_count` 52-byte static records (type, bounds,
subset range), `subset_count` 112-byte subset records, a component table, a 16-byte-per-entry
UV-bound palette table (at most 128 entries per subset, `UV_BOUND_PALETTE_CAP`), a string
blob, then the geometry blob (16-bit indices). The static table starts at 160; the subset,
component and palette tables and the geometry blob are 8-byte aligned; the string blob follows
the palette table directly. The string blob holds the texture paths and, for water subsets
only, the water look lines: ASCII, NUL-terminated, at most 255 bytes, deduplicated against
the texture paths.
Both vertex layouts are 20 bytes and the stride is still selected per static via
`grass_vertex_stride`: for regular statics `position.w` is an ordinal into the subset's palette,
for grass (`STATIC_GRASS`) it is a constant `1.0` and no palette is stored.

Every file is an independent complete container; empty shards are valid. The producer assigns a
normalized static key with the ratified BLAKE3 recipe. Global ordinal order is shard id first,
then key bytes within a shard. `usage.data` indexes this logical concatenation.

Header fields through offset 108 keep the v4 meanings: record sizes, vertex/index
strides, counts, table offsets/sizes, texture blob, geometry blob, `grass_vertex_stride`,
and reserved bytes. v5 appends:

| Offset | Field | Meaning |
| --- | --- | --- |
| 112 | `component_table_offset: u64` | File-absolute, 8-byte aligned start of the component table. |
| 120 | `component_table_size: u64` | `component_count * component_record_size`. |
| 128 | `component_record_size: u32` | Always 16. |
| 132 | `component_count: u32` | Total component records across all subsets. |

v6 appends the palette table:

| Offset | Field | Meaning |
| --- | --- | --- |
| 136 | `palette_table_offset: u64` | File-absolute, 8-byte aligned start of the palette table. |
| 144 | `palette_table_size: u64` | `palette_count * palette_record_size`. |
| 152 | `palette_record_size: u32` | Always 16. |
| 156 | `palette_count: u32` | Total palette records across all subsets. |

v7 removed the 56-byte `HorizonFootprint` that was at offset 80 of the subset record.

v8 uses the 3 spare bytes of a component record (offset 13) for the number of the reference among
the members of its merged static. `usage.data` names the reference by the same number (§4).

`SubsetRecord` is 112 bytes, 8-byte aligned (Rust `distant_statics.rs`):

| Offset | Field | Meaning |
| --- | --- | --- |
| 0 | `f32 radius`, `f32[3] center` | Bounding sphere. |
| 16 | `f32[3] min`, `f32[3] max` | Bounding box. |
| 40 | `texture_path_offset: u64` | File-absolute, in the string blob. |
| 48 | `vertex_offset: u64` | In the geometry blob. |
| 56 | `index_offset: u64` | In the geometry blob. |
| 64 | `vertex_count: u32` | At most 65535. |
| 68 | `triangle_count: u32` | |
| 72 | `flags: u32` | See below. |
| 76 | `texture_path_length: u32` | Without the NUL. |
| 80 | `first_component_index: u32` | v5. |
| 84 | `component_count: u32` | v5. A component-less subset is valid and means all tiers draw the full subset. |
| 88 | `first_palette_index: u32` | v6. |
| 92 | `palette_count: u32` | v6. At most 128; 0 for grass. |
| 96 | `look_offset: u64` | File-absolute water look line in the string blob; 0 = none. |
| 104 | `look_length: u32` | Without the NUL; 0 = none. |
| 108 | `reserved: u32` | Zero. |

Subset flags (the mask is `0x1F`). The writer (`static_mesh_writer.rs`) composes them from five properties only:

| Bit | Meaning |
| --- | --- |
| `0x01` | Alpha (`NiAlphaProperty` blend or test). |
| `0x02` | UV controller (`NiUVController` plus the extra data tag `mge.distant.scroll`). |
| `0x04` | Water. |
| `0x08` | Water that reflects the sky only; always with `0x04`. |
| `0x10` | Dry space; never with `0x04` or `0x08`. |

The mask grew inside v6 (`0x03`, then `0x0F`, then `0x1F`), each time with a
`MGE_DL_VERSION` bump. A bit outside the mask therefore means data from a newer generator.
The reader refuses it, and also `0x08` without `0x04` and `0x10` with either water bit. The
helper reads the tables with the same crate (`tables_problem_in`), so there is one set of rules.

`ComponentRecord` is 16 bytes:

```
u32 first_triangle
u32 triangle_count
f32 radius          // source model radius * placement scale; building doubling is not baked
u8  classification  // source StaticType; STATIC_GRASS is invalid here
u8  reserved[3]     // zero
```

The generator emits component records for merged synthetic static subsets. Their triangle
ranges must tile the owning subset exactly, in serialized index order, with no overlaps or
gaps. The generator may coalesce adjacent compatible component records. The reader
validates record sizes, section order/alignment, reserved bytes, finite non-negative
radii, known non-grass classifications, and component tiling.

The helper reads the tables of all shards (`read_catalog`), and requires the sum of their static
counts to be equal to the leading `usage.data` count. A `reader` thread reads the geometry and the
textures. The tier of a model or of a component comes from its class and its radius at the load
(`tier_of`), with the `far_static_min_size` and `very_far_static_min_size` settings.

## 4. Placements (`statics\usage.data`)

Sequential layout, read as a stream:

```
u32   total used-static count            (d3d8.dll skips; the helper reads)
u32   dynamic vis group count
       └─ 130-byte records: u8 source (Journal|Global|UniqueObject),
          char[64] id, u8 rangeCount, 8 × {i32 begin, i32 end}
worldspace blocks, repeated:
   u32 usedCount        (block 0 = the exterior, empty name;
   char[64] cellName     name present only for later, interior blocks;
   usedCount × UsageRecord                a 0 count after block 0 terminates)
       └─ 36 bytes: {u32 staticIndex, u16 visIndex, u16 zero,
                     vec3 pos (at 8), vec3 rot (at 20), f32 scale (at 32)}
u32   0                                   terminator
f32   min_static_size
object table (`ObjectTable`)
   u32 sourceCount, sourceCount × {u32 length, char[length] plugin file name in lower case}
   u32 partCount,   partCount × ObjectPart
       └─ 24 bytes: {u32 source, u32 index, u32 place, u32 member, u32 look,
                     u32 nodeState}
   u32 meshCount,   meshCount × {u32 length, char[length] normalized mesh name, u32 staticIndex}
switch list                               end of file
   u32 length, char[length] JSON, u32 length again
```

- The object table lets a running game change single objects ([mwse-api.md](mwse-api.md)). A part says
  where the reference `index` of the plugin `source` is: in the exterior place `place`, and there as
  the component `member` of a merged static, or as the whole place (`0xFFFFFFFF`). The parts are
  sorted by source, index, look and node state. Grass is not in the table.
- `look` is 0 for the mesh of the plugin. A mesh that a mod named for the object in `switch_meshes` has a
  place of its own, and `look` is the number of the pair among those that the objects need, from 1. It stays hidden until a mod sets
  the switch of the object.
- The meshes are those that a mod declared with `addable_meshes` in its metadata file. They are in
  the shards also when no place uses them. A mesh with a switch node has two entries: its own static and that
  of the node in the state 0.
- `nodeState` is the state of the switch node in the mesh that shows the part, or `0xFFFFFFFF` for a part
  that is not below such a node. Each state has a place of its own, and the ones from 1 on stay hidden
  until a mod sets the switch. Only the nodes that a mod named in `switch_nodes` are in the files. Any
  look of an object can have such a node.
- The switch list is `{"sources": [...], "meshes": [...], "nodes": [[name, [state, ...]], ...],
  "switches": [[source, index, x, y, z, [mesh, ...]], ...], "addable": [mesh, ...], "missing": [mesh, ...]}`.
  A switch has the reference, its place, and the mesh of each state. A switch node has two numbers in place of
  these meshes: its entry in `nodes` and the mesh that has the node. Sources, meshes and nodes are numbers in
  their lists, from 0. `addable` has the meshes of `addable_meshes`. `missing` names the
  meshes of pairs that an object needs and that the generator could not make, or that are grass. Both sides make the same list from the object table
  (`ObjectTable::switches`), and record 19 has one byte for each entry, `0` for the state 0. Lua reads the list from the
  end of the file, which is why the length stands after the text too. Readers reject bytes after it.

- `staticIndex` indexes the shard-major concatenation of §3. `visIndex` 0 means always
  visible. `rot` is Euler angles. Empty interior blocks are left out.
- MGEXEgui parses the whole file (`load_usage_data`) and shows `min_static_size`.

- Both `char[64]` fields hold the engine's own single-byte name bytes, not UTF-8: on a
  localized install they are that install's codepage. They are NUL-padded when shorter and
  carry no terminator when a name fills all 64 bytes, so readers must bound at the field
  width and compare raw bytes — decoding them lossily merges distinct non-ASCII names. The
  generator recovers the original bytes by encoding through WINDOWS-1252, which round-trips
  because every high byte maps to a distinct codepoint; an embedded NUL or a name wider than
  64 bytes is rejected rather than truncated.
- The helper consumes the placement blocks. It expands each record to a world transform
  (legacy D3DX rotation order), computes post-transform bounds against the registered
  static metadata, and keeps them by cell for each world space (`Catalog` in `renderer/statics.rs`).
- `d3d8.dll` consumes the dynamic-vis group definitions (`loadVisGroupsClient`). It resolves each
  id against game objects (dialogue/journal index, global variable value, or object-disabled
  flag). Group index 0 is reserved; `visIndex` on each placement links instances to groups.
- `Deviceless` in `mged3d8device.cpp` reads the group definitions from `usage.data` on each
  save load, scans them on cell change with the same test (`isVisGroupShown`), and sends the
  state of all groups as the kept stream record 8 (a byte for each group, 0 = hidden). The
  statics of the helper (`renderer/statics.rs`) read `visIndex` of each placement and do
  not draw a place of a hidden group; a record for another group count is not used.

## 4a. Distant lights (`lights.data`)

Written by `distantland/src/generation/lights.rs` (`light_blocks`, `build`) with the generation
setting `distant_lights`, and read only by the wgpu helper (`read` in
`mgeHost64/src/renderer/distant_lights.rs`). The layout, its writer (`Lights::to_bytes`) and its
reader (`parse_lights`) are in one module, `distantland/crates/formats/src/lights.rs`. All values
are little-endian, and every part is a whole number of 4-byte words.

The file holds the placed lights (the lamps) and the smoke sources by block. A block is a part of
the world that has distant land: the exterior, or an interior that behaves like an exterior when
the job includes those. The blocks are sorted by their keys, with no key two times.

| Part | Type | Field |
| --- | --- | --- |
| header | `u8[8]` | magic `XELIGHT1` |
| | `u32` | version, 3 (`LIGHTS_VERSION`) |
| | `u32` | block count |
| each block | `u32`, bytes | the key: its length in bytes, then the bytes, with zeros to the next word. The exterior has the empty key; an interior has the key of its cell name |
| | `u32[3]` | the numbers of the block's records R, lamps L and smoke sources S |
| | R records | the light records that the block's lamps are, sorted by their ids. Each: the length of the id (`u32`), the id with zeros to the next word, and the radius of the glowing parts of the record's model (`f32`; 0 when not known, and the generator writes 0 now) |
| | L x 32 bytes | the lamps |
| | S x 16 bytes | the smoke sources: `f32[3]` position, `f32` strength (1 for a smoke effect, 0.5 for a fire) |

A lamp is 32 bytes, the layout that the helper's shaders read: `f32[3]` position (the place of
its light: the first object named AttachLight in its model, with no difference of case, when
that object is a node, through the reference's place, turn and scale, as the engine puts the
light there; else the reference's place), `f32` radius,
`u8[3]` colour, `u8` 255 when the record has a model (else 0), `u32` flags of the light record,
`u32` the index of its record in the block, `u32` zero. A lamp is a placed reference of a light
record that lights: a radius above 0, a colour that is not black, not negative (`0x04`) and not
off by default (`0x20`). The reference is not deleted, and no script disables it (under the job's
`exclude_script_disable_targets`, as for the statics). The radius, the colour and the flags are
the plugins' values at the time of the generation. The running game can hold other values, because
a mod's Lua can change a light record; d3d8.dll sends the game's own values to the helper as the
stream record 13.

A smoke source is a placed object whose model path has "smoke" and not "nosmoke", or a lamp of a
fire with a radius large enough for its smoke to be seen from far.

A block's key and a record's id are the engine's own bytes of the name, with A to Z lowered and
nothing else changed. They are in the code page of the install, so they are compared as bytes
and never as text. One function makes a key, `key` of the format's module: the generator uses it
on the plugin's bytes of a name, and the helper uses it on the bytes that the game gives. The
generator leaves out a cell or a lamp only when its name is one that the game cannot have, with a
warning.

The reader checks each count and length against the bytes that are left before it reads a part.
It refuses a file only for a broken structure: a cut file, another magic or version, a capital
A to Z in a key or an id, keys out of order, a lamp that names a record outside its block, or
bytes after the last block. No name makes a file refused. If the read fails, the helper logs
`distant lights: none (...)` with the reason, and the rest of distant land goes on.

`lights.data` is an optional entry of the committed state in `generation_state.bin`
(`ArtifactKind::Lights`), outside the units. It is current when the state lists it with the
length and the BLAKE3 of the bytes made now, or when the distant lights are off and the state
lists none. The generator writes it in place inside the writer's dirty session, with the rest of
a publication or alone (`lights::publish_alone`: the state not valid, the one file written, the
state valid again). A change of what the generator puts into the lights raises
`LIGHTS_RECIPE_VERSION` (foundation `units`), a number of the format text of the output's key,
so that two builds that write other lights for one world do not share an output (W643). The
pruner removes the file when the state does not list it, so with
`distant_lights = false` there is no file. An inventory without the entry stays valid. The
setting is on in a new job. The file holds no baked light, and the setting `bake_lights` is gone.

## 5. Generation pipeline

Generation lives in the `distantland/` subtree and has two entry points.

The first page of the configuration GUI (`MGEXEgui.exe`, `MGEXEgui/src/ui/generate/`)
discovers the plugin load order from `Morrowind.ini` + data directories, edits the
`distantland` `GenerationSettings`/`GenerationJob`, and runs `ensure_generated` on a
worker thread directly against `Data Files`. The generator holds the exclusive writer lock
through complete-or-absent state publication, validation, and garbage collection. The GUI saves
the strict version-3 job in the generator-owned `[generation]` table of game-root
`mgeXE.toml` and surfaces invalid existing data instead of silently overwriting it.

The helper can also generate at its start. `DistantLand::start` calls `ensure_distant_land_ready`
(`mgeHost64/src/startup_generation.rs`) in a game session only, not in a replay, and only with
`[distant_land] automatic_rebuild = true` (the default in a new file since 2026-10-18). It checks
the saved job against the install, looks at the current output, and generates again when needed.
Then the helper checks the version byte. A per-install named mutex puts two runs in order. The
lines go into `nirender-host.log`.

After a successful GUI run, MGEXEgui re-reads the outputs and auto-enables the distant-land
checkboxes. Its live-session probe is advisory and bounded; an active game session surfaces the
shared "close Morrowind first" message instead of attempting generation, and the exclusive
writer lock inside `ensure_generated` remains the authority either way.

### Mod-author inputs

- Per-plugin `-metadata.toml` files shipped next to `.esp`/`.esm` files configure
  generation (statics classification etc.). See
  [`mod-metadata-guide.md`](../mod-metadata-guide.md).
- Explicit override-source files (`.ovr`, `.txt`, or TOML using the mod-metadata schema)
  provide ordered global classification rules. New jobs enable
  `MGE3\MGE XE Default Statics Classifiers.toml` by default.

## 6. The load in the game

A load thread of the helper reads the files, and the live loop takes the results without waiting
(a replay waits). Section 1 says what happens when a file is wrong. The game goes on without
distant land, or without its statics.
