#pragma once

#include "proxydx/d3d8header.h"

#include <unordered_map>
#include <vector>
#include <mutex>
#include <thread>
#include <string>

namespace NI {
    struct PointLight;
}



class FixedFunctionShader {
    static bool lightFadeActive();

public:

    // The radius the engine attaches a light to objects within, given its record
    // radius. MWSE calls it (MwseNative::claimLightAttachRadius).
    static int __cdecl lightAttachRadius(const NI::PointLight* light, int radius);

    // The distance at which a light's fade reaches zero, or 0 when it does not
    // fade. Only the attach radius comes from it here (lightAttachRadius).
    static float lightFadeCutoff(float recoveredRadius);

    // The debug view of the light (mge.render.lightDebug): a draw lit for each
    // pixel shows only its light, without its material, its textures and the
    // fog. A view for a run, never a setting: it is not saved.
    static bool lightDebug;
};
