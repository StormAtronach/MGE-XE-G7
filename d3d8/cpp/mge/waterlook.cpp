
#include "waterlook.h"

#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

namespace {
    const WaterLook standardLook = {
        sizeof(WaterLook),
        WATER_LOOK_REFLECTS_SCENE,
        { 0.0f, 0.0f },
        1.0f,
        1.0f,
        0.0f,
        1.0f,
        {},
        "",
        { 0.0f, 0.0f, 0.0f },
        800.0f,
    };

    // A mod sets the looks from Lua, which can run on the cell worker; the frame reads them on
    // the main thread. The mutex is a leaf: no call into the engine, Lua, the plugin or
    // sendToRenderer while it is held.
    std::mutex looksMutex;
    std::vector<WaterLook> looks;
    // A slot changed since the last send to the renderer
    bool looksChanged = false;
}

void WaterLooks::set(unsigned int slot, const WaterLook* look) {
    if (slot == 0 || slot >= maxSlots) {
        return;
    }
    WaterLook stored = standardLook;
    if (look != nullptr) {
        const auto bytes = look->size < sizeof(WaterLook) ? look->size : sizeof(WaterLook);
        std::memcpy(&stored, look, bytes);
        stored.size = sizeof(WaterLook);
        stored.shader[sizeof(stored.shader) - 1] = '\0';
    }

    std::lock_guard<std::mutex> lock(looksMutex);
    if (look == nullptr && slot >= looks.size()) {
        return;
    }
    if (slot >= looks.size()) {
        looks.resize(slot + 1, standardLook);
    }
    looks[slot] = stored;
    looksChanged = true;
}

WaterLook WaterLooks::get(unsigned int slot) {
    std::lock_guard<std::mutex> lock(looksMutex);
    if (slot == 0 || slot >= looks.size()) {
        return standardLook;
    }
    return looks[slot];
}

const WaterLook& WaterLooks::standard() {
    return standardLook;
}

// In main.cpp: sends data to the wgpu renderer in the helper.
void sendToRenderer(unsigned int id, const void* data, unsigned int length);

void WaterLooks::sendToRenderer() {
    // The record 6 of the data that MGE XE puts into the stream, with the bit that makes the
    // stream keep it (a capture file then has the looks that a mod set before it): the
    // version, the number of slots, then for each slot that is not the standard look its
    // number and its WaterLook. mgeHost64/src/renderer/water/volume.rs reads it.
    static const unsigned int WaterLooksId = 6 | 0x80000000u;
    struct Head {
        std::uint32_t version, count;
    };
    std::vector<unsigned char> record(sizeof(Head));
    std::uint32_t count = 0;
    {
        std::lock_guard<std::mutex> lock(looksMutex);
        if (!looksChanged) {
            return;
        }
        looksChanged = false;
        for (std::uint32_t slot = 1; slot < looks.size(); ++slot) {
            if (std::memcmp(&looks[slot], &standardLook, sizeof(WaterLook)) == 0) {
                continue;
            }
            const auto at = record.size();
            record.resize(at + sizeof(slot) + sizeof(WaterLook));
            std::memcpy(&record[at], &slot, sizeof(slot));
            std::memcpy(&record[at + sizeof(slot)], &looks[slot], sizeof(WaterLook));
            ++count;
        }
    }
    const Head head = { 1, count };
    std::memcpy(record.data(), &head, sizeof(head));
    ::sendToRenderer(WaterLooksId, record.data(), static_cast<unsigned int>(record.size()));
}
