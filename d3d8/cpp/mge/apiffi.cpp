// Plain exported C functions for LuaJIT's FFI: water volumes, distant land and the settings menu.
//
// MWSE's `mge` Lua bindings live in a separate repository, so a new function cannot be surfaced
// there without a new MWSE release. The names are exported undecorated via cpp\exports.def, so
// that ffi.load("d3d8") can resolve them.

#include "mged3d8device.h"
#include "configuration.h"
#include "distantland.h"
#include "distantlandready.h"
#include "mwbridge.h"
#include "waterlook.h"
#include "../mge_config_ffi.h"

#include <cstdint>
#include <cstring>
#include <vector>

// In main.cpp: sends data to the wgpu renderer in the helper.
void sendToRenderer(UINT id, const void* data, UINT length);

// Sends a record of `version` with its length and a text, or without a text for a null one.
static void sendKeptText(UINT id, std::uint32_t version, const char* text, unsigned int length) {
    const std::uint32_t head[2] = { version, text != nullptr ? length : 0 };
    std::vector<unsigned char> record(sizeof(head) + head[1]);
    std::memcpy(record.data(), head, sizeof(head));
    if (head[1] != 0) {
        std::memcpy(record.data() + sizeof(head), text, head[1]);
    }
    sendToRenderer(id, record.data(), static_cast<UINT>(record.size()));
}

extern "C" {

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

    // Replaces the layer of the loaded save on the distant land: the objects that a mod hid or
    // added, its lights and smoke, and the ground without grass. `text` is the whole layer as
    // JSON, `length` its bytes; 0 for none. Called on the main thread by the Lua module
    // distantLand. mgeHost64/src/renderer/layer.rs reads it.
    void MGE_DistantLandLayerSet(const char* text, unsigned int length) {
        // The record 18, with the bit that makes the stream keep it: the version, the length,
        // then the text.
        static const unsigned int LayerId = 18 | 0x80000000u;
        sendKeptText(LayerId, 3, text, length);
    }

    // Sets the switches of the distant land: `states` has a byte for the state of each of the
    // `count` switches, from '0' on, in the order of their list at the end of usage.data.
    // Called on the main thread by the Lua module distantLand. The renderer keeps the states
    // until the next call; they are not a part of the save.
    void MGE_DistantLandSwitchesSet(const char* states, unsigned int count) {
        // The record 19, kept as the one above: the version, the count, then the characters.
        static const unsigned int SwitchesId = 19 | 0x80000000u;
        sendKeptText(SwitchesId, 1, states, count);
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

    // Puts a post shader into the player's chain (`[shaders] chain` of mgeXE.toml) or takes it
    // out. The game menu calls it for each shader that the player turned on or off, before it
    // saves the settings with mge.saveConfig. The renderer reads the chain at the start of the
    // game. Returns 1, or 0 when the chain cannot take the name; the log then has the reason.
    int MGE_ShaderChainSet(const char* name, int wanted) {
        return Configuration.SetShaderInChain(name, wanted != 0) ? 1 : 0;
    }

    // Stages a weather setting that the player changed in the game menu; the next mge.saveConfig
    // writes it. mge.saveConfig by itself leaves the weather settings of mgeXE.toml as they are,
    // because mods change the live values. `weather` is 0 (clear) to 9 (blizzard), and `field`
    // is 0 for wind, 1 for fog_ratio and 2 for fog_offset. Returns 1, or 0 for a wrong argument
    // or a value that mgeXE.toml cannot take.
    int MGE_WeatherSettingKeep(int weather, int field, float value) {
        return Configuration.KeepWeatherSetting(weather, field, value) ? 1 : 0;
    }

    // The settings of the game menu that MWSE's mge API does not have. The ids are mge-config's
    // MENU_SETTING_* (ffi.rs): 0 runtime.custom_camera (0 or 1), 1
    // distant_land.grass.interior_wind, 2 to 4 distant_land.shadows.cast_characters,
    // cast_objects and cast_terrain (0 or 1), 5 distant_land.shadows.actor_distance,
    // 6 distant_land.per_pixel_light_fade (0 or 1) and 7 its radius, 8 render.tone_curve (0 to 3),
    // 9 distant_land.water.dynamic_ripples, 10 blur_contact_hardening, 11
    // volume_reflection_cells, 12 to 14 volume_shadows, volume_point_lights and
    // volume_caustics (0 or 1), 15 distant_land.grass.distance, 16 render.bloom_ignores_weather
    // (0 or 1), 18 distant_land.grass.clearance and 19 its
    // clearance_variation. 17 is for runtime.skip_door_fade. Unknown ids: the get gives 0.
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
        case 16: return Configuration.Look.BloomIgnoresWeather ? 1.0f : 0.0f;
        case 18: return Configuration.Grass.Clearance;
        case 19: return Configuration.Grass.ClearanceVariation;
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
        case 16: Configuration.Look.BloomIgnoresWeather = allowed != 0.0f; break;
        case 18: Configuration.Grass.Clearance = allowed; break;
        case 19: Configuration.Grass.ClearanceVariation = allowed; break;
        default: return;
        }
    }

}
