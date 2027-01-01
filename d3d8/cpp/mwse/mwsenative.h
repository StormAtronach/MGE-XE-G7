#pragma once

#include "support/winheader.h"

#include <vector>

namespace NI {
    struct PointLight;
}

// The native ABI of MWSE (MWSENativeApi.h, a copy of the header of MWSE): MGE XE asks MWSE for
// engine behaviour. d3d8.dll writes no engine code: each hook of the game is MWSE's. Each
// function returns false when MWSE's table is not in use or MWSE refuses. A refusal turns that
// feature off for the session.
namespace MwseNative {
    // Looks for the table in MWSE.dll (null: no MWSE). True when MWSE has the native ABI.
    // `askedVersion` gets the version asked (the switch MGE_XE_NATIVE_ABI_VERSION can raise
    // it); it may be null.
    bool init(HMODULE mwse, unsigned* askedVersion);

    // Gives MWSE back each subscription and each claim of MGE XE, and stops asking MWSE:
    // the switch to the plain game. MWSE's redirects of the game's code stay, with no
    // listener of MGE XE.
    void giveBack();

    // True when MWSE has the request of MGE XE's API: the request that changes nothing, sent at
    // the start. An MWSE without it is too old for the new renderer.
    bool hasMgeApiRequest();

    // MGE XE withdraws the API that it gave to MWSE's MGEInterface: MWSE's own API that does
    // nothing takes its place, and mge.enabled() gives false. Before giveBack.
    bool withdrawMgeApi();

    // The UI scale through MWSE.
    bool requestUIScale(float scale);

    // Calls `listener` when the engine configured its UI, after MWSE applied the UI scale.
    bool listenUIConfigured(void (*listener)());

    // Calls `listener` when the engine resolved the scripts' ids at the start of a game.
    bool listenGameIdsResolved(void (__cdecl* listener)());

    // Calls `listener` when the player changed cell through the engine's cell change (a
    // teleport, or the cell of a loaded game): the cell before and after, and whether the load
    // of a saved game made the change.
    bool listenPlayerCellChanged(void (__cdecl* listener)(const void* previousCell, const void* cell, bool gameLoad));

    // The most local lights of a node.
    bool requestLightLimit(unsigned int limit);

    // One light record of the game, as MWSE gives it (MwseNativeLightRecordV1). `id` is the
    // record's own string: read it before control goes back to the game.
    struct LightRecord {
        const char* id;
        int radius;
        // Red, green and blue, then the fourth byte as the game holds it.
        unsigned char color[4];
        unsigned int flags;
    };

    // The game's light records, with the values that the game holds now. False when MWSE's
    // table is not in use or this MWSE does not have the query; `records` is then empty.
    bool queryLightRecords(std::vector<LightRecord>& records);

    // The engine's ripples on or off.
    bool requestRipples(bool enabled);

    // The two intro movies skipped.
    bool requestIntroMoviesSkipped();

    // The engine's sun glare off.
    bool requestSunGlareOff();

    // The game's Pixelshader setting (1 or 0) in place of its registry value, from the game's
    // read of its settings on. Before that read: in DllMain. A refusal logs a line, and the
    // game keeps its registry value.
    bool requestPixelShader(bool enabled);

    // The radius out to which the engine attaches a point light (`function` gets the light and the
    // engine's radius, and returns the radius to use).
    bool claimLightAttachRadius(int (__cdecl* function)(const NI::PointLight* light, int radius));

    // The clock of the frame timer and of the music, in milliseconds.
    bool claimFrameTimer(int (__cdecl* function)());

    // Who draws a tile of the local map at a crossing of a cell border: the function returns 1 for
    // a tile that this module draws, 0 for one of the engine.
    bool claimMapTileSource(int32_t (__cdecl* function)(void* cell, int32_t gridX, int32_t gridY));

    // The draw of a loading screen and of the background of the main menu: `function` takes the
    // place of the engine's `NiCamera::Click` there, with the same arguments.
    bool claimLoadingScreenClick(void (__fastcall* function)(void* camera, void* unused, int dontFinishAccumulating));

    // The reader of DDS files, `NiDDSReader::ReadFile` and `NiDDSReader::DecodeHeader`: both or
    // none. The functions have the types MwseNativeDDSReadFile and MwseNativeDDSDecodeHeader. The
    // engine's cell worker calls them too.
    bool claimDDSReader(void* readFile, void* decodeHeader);
}
