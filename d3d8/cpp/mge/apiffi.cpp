// LuaJIT-FFI entry points for live terrain horizon-culling tuning.
//
// These values feed nothing: the horizon cull lived in the IPC host mode of mgeHost64, which went
// in the simplification audit (C1, 2026-12-21), and the wgpu renderer has none. The exports, the
// INI keys and Configuration.Horizon stay so that mods and settings files that name them still
// load; a value set here is kept and saved, and nothing reads it.
//
// MWSE's `mge` Lua bindings live in a separate repository, so new tunables cannot be surfaced
// there without shipping a new MWSE release. Instead the MGE XE Options menu calls these plain
// exported C functions directly through LuaJIT's FFI (see assets\Data Files\mwse\mods\MGE XE
// Options\gui.lua and docs/architecture/horizon-culling.md). Values are owned by Configuration.Horizon (so
// the existing Save button persists them). No C++ code sends them to the 64-bit host.
//
// The ranges are those of mge-config's HORIZON_*_RANGE (schema.rs). The names are exported undecorated via
// cpp\exports.def so ffi.load("d3d8") can resolve them.

#include "mged3d8device.h"
#include "configuration.h"
#include "distantland.h"
#include "distantlandready.h"
#include "mwbridge.h"
#include "waterlook.h"
#include "../mge_config_ffi.h"

#include <algorithm>
#include <cmath>
#include <cstdint>

namespace {
    // Clamp an incoming value to the valid range for its parameter id, as mge-config's
    // HORIZON_*_RANGE; this keeps Configuration.Horizon sane locally.
    float clampHorizonParam(int id, float value) {
        switch (id) {
        case 0: return value != 0.0f ? 1.0f : 0.0f;                    // enable (0/1)
        case 1: return std::clamp(value, 0.0f, 32768.0f);              // height bias
        case 2: return std::clamp(value, 0.0f, 32768.0f);              // object bias
        case 3: return std::clamp(value, 0.0f, 65536.0f);              // near exclude
        case 4: return std::clamp(value, 1.0f, 65536.0f);              // ring step
        case 5: return std::clamp(value, 1.0f, 1048576.0f);            // max range
        case 6: return std::clamp(std::round(value), 64.0f, 4096.0f);  // azimuth bins
        case 7: return std::clamp(value, 1.0f, 8192.0f);               // sample spacing
        case 8: return value != 0.0f ? 1.0f : 0.0f;                    // adaptive gate (0/1)
        default: return value;
        }
    }
}

extern "C" {

    // Returns the current value of horizon parameter `id` (see §4 table), or 0 for unknown ids.
    // Distances are returned in world units; the menu converts to cells for display.
    float MGE_HorizonGetParam(int id) {
        const auto& h = Configuration.Horizon;
        switch (id) {
        case 0: return h.Culling ? 1.0f : 0.0f;
        case 1: return h.BiasZ;
        case 2: return h.ObjectBiasZ;
        case 3: return h.NearUnits;
        case 4: return h.RingStep;
        case 5: return h.MaxRange;
        case 6: return static_cast<float>(h.Bins);
        case 7: return h.SampleSpacing;
        case 8: return h.AdaptiveGate ? 1.0f : 0.0f;
        case 9: return h.HierarchicalMarch ? 1.0f : 0.0f;
        default: return 0.0f;
        }
    }

    // Clamps and writes horizon parameter `id`. Unknown ids are ignored.
    void MGE_HorizonSetParam(int id, float value) {
        auto& h = Configuration.Horizon;
        const float clamped = clampHorizonParam(id, value);
        switch (id) {
        case 0: h.Culling = clamped != 0.0f; break;
        case 1: h.BiasZ = clamped; break;
        case 2: h.ObjectBiasZ = clamped; break;
        case 3: h.NearUnits = clamped; break;
        case 4: h.RingStep = clamped; break;
        case 5: h.MaxRange = clamped; break;
        case 6: h.Bins = static_cast<DWORD>(clamped); break;
        case 7: h.SampleSpacing = clamped; break;
        case 8: h.AdaptiveGate = clamped != 0.0f; break;
        default: return;
        }
    }

    // Replaces the set of water volumes. `volumes` is `count` boxes of six floats each:
    // min x, y, z then max x, y, z. Called on the main thread by the mod that owns the volumes.
    void MGE_WaterVolumesSet(const MWBridge::WaterVolume* volumes, unsigned int count) {
        MWBridge::get()->setWaterVolumes(volumes, count);
    }

    // Sets the look of a slot, which a surface names in the specular power of its material
    // (100000 + slot). A null look clears the slot. Called by the mod that owns the volumes, on
    // any thread. On the main thread the looks go to the wgpu renderer at once, so a picture
    // asked in the same call has the look; from another thread the next frame sends them.
    void MGE_WaterLookSet(unsigned int slot, const WaterLook* look) {
        WaterLooks::set(slot, look);
        if (Deviceless::onMainThread()) {
            WaterLooks::sendToRenderer();
        }
    }

    // Replaces the dry spaces: closed meshes inside which there is no water. `corners` is
    // three points of three floats for each of `triangles` triangles, in the world. Called on
    // the main thread by the mod that owns the volumes, when the set changes.
    void MGE_WaterMasksSet(const float* corners, unsigned int triangles) {
        DistantLand::setWaterMasks(corners, triangles);
    }

    // Says whether the camera is in a dry space. There it is not under water, however deep
    // under the surface it is. Called on the main thread when that changes.
    void MGE_WaterDrySet(int dry) {
        MWBridge::get()->setCameraDry(dry != 0);
    }

    // The next reason of the event distantLandReady (DistantLandReady::Reason), or 0. The Lua
    // of MGE XE calls it in each frame and triggers the event for each reason.
    int MGE_DistantLandReadyNext() {
        return DistantLandReady::next();
    }

    // The setup program's switch of the automatic distances (1 for on) and its mode (0 by the
    // draw distance, 1 and 2 by the fog end), from the loaded mgeXE.toml. The game menu shows
    // them and does not change them. Returns 0, or an MgeConfigStatus with nothing written.
    unsigned int MGE_AutoDistanceState(unsigned int* enabled, unsigned int* mode) {
        return Configuration.ReadAutoDistanceState(enabled, mode);
    }

    // The settings of the game menu that MWSE's mge API does not have. The ids are mge-config's
    // MENU_SETTING_* (ffi.rs): 0 runtime.custom_camera (0 or 1), 1
    // distant_land.grass.interior_wind, 2 to 4 distant_land.shadows.cast_characters,
    // cast_objects and cast_terrain (0 or 1), 5 distant_land.shadows.actor_distance,
    // 6 distant_land.per_pixel_light_fade (0 or 1) and 7 its radius, 8 render.tone_curve (0 to 3),
    // 9 distant_land.water.dynamic_ripples, 10 blur_contact_hardening, 11
    // volume_reflection_cells, 12 to 14 volume_shadows, volume_point_lights and
    // volume_caustics (0 or 1), 15 distant_land.grass.distance. Unknown ids: the get gives 0.
    float MGE_MenuSettingGet(int id) {
        switch (id) {
        case 0: return Configuration.Force3rdPerson ? 1.0f : 0.0f;
        case 1: return Configuration.Grass.InteriorWind;
        case 2: return Configuration.ShadowCasters.Characters ? 1.0f : 0.0f;
        case 3: return Configuration.ShadowCasters.Objects ? 1.0f : 0.0f;
        case 4: return Configuration.ShadowCasters.Terrain ? 1.0f : 0.0f;
        case 5: return Configuration.ShadowCasters.ActorDistance;
        case 6: return Configuration.PerPixelLightFade ? 1.0f : 0.0f;
        case 7: return Configuration.PerPixelLightFadeRadius;
        case 8: return static_cast<float>(Configuration.Look.ToneCurve);
        case 9: return (Configuration.MGEFlags & DYNAMIC_RIPPLES) ? 1.0f : 0.0f;
        case 10: return Configuration.Look.BlurContact ? 1.0f : 0.0f;
        case 11: return Configuration.Look.VolumeReflectionCells;
        case 12: return Configuration.Look.VolumeShadows ? 1.0f : 0.0f;
        case 13: return Configuration.Look.VolumePointLights ? 1.0f : 0.0f;
        case 14: return Configuration.Look.VolumeCaustics ? 1.0f : 0.0f;
        case 15: return Configuration.Grass.Distance;
        default: return 0.0f;
        }
    }

    // Sets one of these settings. The value is first made valid by mge-config's rule (the
    // schema's range); an unknown id or a value that is not a number changes nothing.
    void MGE_MenuSettingSet(int id, float value) {
        float allowed = 0.0f;
        if (id < 0 ||
            mge_config_menu_setting_value(static_cast<std::uint32_t>(id), value, &allowed) != MgeConfigStatus::Ok) {
            return;
        }
        switch (id) {
        case 0: Configuration.Force3rdPerson = allowed != 0.0f; break;
        case 1: Configuration.Grass.InteriorWind = allowed; break;
        case 2: Configuration.ShadowCasters.Characters = allowed != 0.0f; break;
        case 3: Configuration.ShadowCasters.Objects = allowed != 0.0f; break;
        case 4: Configuration.ShadowCasters.Terrain = allowed != 0.0f; break;
        case 5: Configuration.ShadowCasters.ActorDistance = allowed; break;
        case 6: Configuration.PerPixelLightFade = allowed != 0.0f; break;
        case 7: Configuration.PerPixelLightFadeRadius = allowed; break;
        case 8: Configuration.Look.ToneCurve = static_cast<UINT>(allowed); break;
        case 9:
            if (allowed != 0.0f) {
                Configuration.MGEFlags |= DYNAMIC_RIPPLES;
            } else {
                Configuration.MGEFlags &= ~DYNAMIC_RIPPLES;
            }
            break;
        case 10: Configuration.Look.BlurContact = allowed != 0.0f; break;
        case 11: Configuration.Look.VolumeReflectionCells = allowed; break;
        case 12: Configuration.Look.VolumeShadows = allowed != 0.0f; break;
        case 13: Configuration.Look.VolumePointLights = allowed != 0.0f; break;
        case 14: Configuration.Look.VolumeCaustics = allowed != 0.0f; break;
        case 15: Configuration.Grass.Distance = allowed; break;
        default: return;
        }
    }

}
