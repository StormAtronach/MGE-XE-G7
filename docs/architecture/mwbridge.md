# Morrowind engine memory and patches

How MGE XE reaches into Morrowind's process: named engine struct layouts, fixed-address
executable patches, and the NetImmerse DDS hooks. Every address below is for `Morrowind.exe`
FileVersion 1.6.1820 at imagebase `0x400000`, and was verified against an IDA database of that
binary.

## File map

| Path | Ownership |
| --- | --- |
| `d3d8/cpp/tes3/tes3types.h` | `TES3::` engine struct layouts |
| `d3d8/cpp/tes3/nitypes.h` | `NI::` NetImmerse layouts, including the owning `NI::Pointer<T>` |
| `d3d8/cpp/tes3/tes3addresses.h` | Every absolute address, grouped by kind |
| `d3d8/cpp/mge/mwbridge.*` | Engine-state access, loading-bar calls |
| `d3d8/cpp/mwse/mwsenative.*` | The client of MWSE's native ABI: each hook of the engine is MWSE's |
| `d3d8/cpp/mge/mwtextureloader.*` | NetImmerse DDS/BC7 hooks |

## Where addresses live

Absolute addresses are `inline constexpr uintptr_t` constants in `tes3addresses.h`, in four
sections: globals, statics and virtual tables, code patch sites, and functions. Nothing outside
that header should contain an address literal.

Everything else is structure layout, expressed as real C++ structs in `tes3types.h` and
`nitypes.h` rather than pointer arithmetic. Naming authority is MWSE (`C:\Users\Admin\Projects\MWSE\`,
`MWSE/TES3*.h` and `SharedSE/NI*.h`); only the members MGE touches are named, and the rest is
explicit padding sized so the assertions stay honest.

Every struct carries `static_assert(sizeof(...))` and `static_assert(offsetof(...))`. **Those
assertions are the transcription test** — they are what catches a mis-sized padding array at
compile time, so a new member always arrives with one. They prove the header is self-consistent,
not that it matches the engine; that still takes the IDB.

`NI::Pointer<T>` is an owning intrusive-refcount handle, not a view. (The old
`morrowindskinning.cpp` needed this ownership: it released a skin partition to the engine by
assigning `nullptr`. That file is gone.) `NI::PickRecord` and `TES3::Game::worldRoot` deliberately use
raw pointers where MWSE uses `Pointer<T>`, because MGE never owns pick results or the scene, and
`funcphysics.cpp` copies a whole `PickRecord` by value into a static on every raycast.

### Checking a new address

With the IDB open and `ida-pro-mcp` running: `lookup_funcs` a code address (it returns the
containing function), `idc.get_name` via `py_eval` for a data address. To confirm an IDB is the
right binary at all, `get_bytes` at `0x6C8FF0` must read `83 FD 07 77 0A`.

## Two-phase patch install

**Phase 1, DLL attach.** DllMain first tests MWSE's native ABI and takes the two events that the
renderer needs; only then do `MWInitPatch::patchWgpuStart()` (the clock, the BC7 reader)
and `MWInitPatch::patchWgpu()` (requests of MWSE, no engine code of MGE XE) run. When a test
fails, or with `runtime.disabled`, the session is the plain game
(`mge/session.h`): nothing of MGE XE goes into the game's code.

**Phase 2, the first frame with the game's data.** `Deviceless::present`
(`mge/mged3d8device.cpp`) tests `!IsLoaded() && CanLoad()`, calls `Load()`, and then does the
work that needs the game's data. The patches that the old proxy device made here for its
drawing are gone.

`CanLoad()` is `TES3::DataHandler::get() != nullptr` — the readiness test, safe to call before
the game has loaded anything because it reads a static address. `IsLoaded()` is a separate
one-shot latch that `Load()` sets. **They must not be collapsed into the same predicate**: the
phase-2 edge above fires exactly once, on the frame where `CanLoad()` first becomes true and the
latch is still clear. Making `IsLoaded()` a live probe of the same pointer makes that edge
unreachable, and the work of phase 2 never runs.

## Notes

**No version check, and that is fine.** `CanLoad()` tests a pointer for non-null; it does not
identify the binary. Against a game that has not shipped a patch in twenty years and never will,
a version gate would guard a condition that cannot occur.

**No scenegraph tagging any more.** The Direct3D 9 path marked the water with a material `Power` of
99999 and the moons with an emissive alpha of 88888. The renderer now knows them by their nodes:
the plugin compares each shape with the roots that it reads from the engine (`link_client.rs`).
Values in the specular power still mark the surfaces of water volumes, and mods set those: 99998,
99997, and 100000 plus the slot of a look (`marked` in
`mgeHost64/src/renderer/water/volume.rs`).

**Two script opcodes dereference an unchecked target.** `mwseModelBounds` and `mwseTransformVec`
in `d3d8/cpp/mwse/funcphysics.cpp` use `vmGetTargetRef()` without a null check, where `RayTest`
in the same file guards. Unreachable from well-formed MWSE scripts, crashes on a malformed one.

`d3d8.dll` writes no engine code and changes no page protection. A hook of the engine is an event,
an override or a request of MWSE (`mwsenative.h`, `MWSENativeApi.h`).

## Frustum member names

`NI::Frustum` spells its near and far planes `nearPlane` and `farPlane`, where MWSE uses `near`
and `far`. `minwindef.h` defines both of those as empty macros for 16-bit source compatibility,
and `#undef`ing them is not an escape either: it also defines `FAR` *as* `far`, so the undef
breaks `DEFINE_GUID` throughout the DirectX headers. This is the one place the MWSE naming
authority is deliberately overridden.
