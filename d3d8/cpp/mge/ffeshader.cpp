
#include "ffeshader.h"
#include "camerarelative.h"
#include "configuration.h"
#include "mwbridge.h"
#include "support/log.h"
#include "tes3/nitypes.h"

#include <algorithm>
#include <cmath>
#include <sstream>
#include <thread>
#include <chrono>
#include <atomic>

using std::string;
using std::stringstream;
using std::unordered_map;

// Record radii below this still fade over a usable distance. OpenMW applies
// the same floor.
static constexpr float kMinFadeRadius = 16.0f;

// Morrowind retests an object's lights only after it moves 64 units, and a
// light carried by an actor only after that actor does. Attaching lights this
// far beyond their fade radius covers both moving at once plus a frame of fast
// movement, so a light is never attached or detached while it reaches the object.
static constexpr int kLightAttachMargin = 160;

// One cell, the upper bound lightFadeCutoff applies. No light record comes near
// it; it is there to keep a malformed coefficient from reaching the int cast in
// lightAttachRadius or from lighting the whole cell.
static constexpr float kMaxFadeRadius = 8192.0f;

IDxvkMorrowindPplInterop1* FixedFunctionShader::m_morrowindInterop = nullptr;
bool FixedFunctionShader::m_nativePplFade = false;
bool FixedFunctionShader::lightDebug = false;

float FixedFunctionShader::lightFadeCutoff(float recoveredRadius) {
    if (!Configuration.PerPixelLightFade || recoveredRadius <= 0) {
        return 0.0f;
    }

    // A zero fade radius would divide to infinity in the shader, saturate the
    // fade to one and extinguish every point light. The schema clamps the
    // multiplier to [1, 5], but nothing between there and here rechecks it, and
    // the failure would be total rather than local. The upper bound is one cell:
    // the recovered radius is a division, so a coefficient outside what the
    // engine can produce would yield an enormous one, and past INT_MAX the cast
    // in lightAttachRadius is undefined.
    const float fadeRadius = Configuration.PerPixelLightFadeRadius * std::max(recoveredRadius, kMinFadeRadius);
    return fadeRadius > 0 ? std::min(fadeRadius, kMaxFadeRadius) : 0.0f;
}

// Whether every renderer currently drawing lit objects fades the lights.
bool FixedFunctionShader::lightFadeActive() {
    if (!Configuration.PerPixelLightFade || !(Configuration.MGEFlags & USE_FFESHADER)) {
        return false;
    }

    // Native packets to a renderer without the version 3 packet do not fade.
    if (m_morrowindInterop && !m_nativePplFade) {
        return false;
    }

    // Interiors-only per-pixel lighting leaves exteriors to fixed-function lighting.
    return !(Configuration.PerPixelLightFlags == 1 && !MWBridge::get()->IntCurCellAddr());
}

int __cdecl FixedFunctionShader::lightAttachRadius(const NI::PointLight* light, int radius) {
    if (!light || !lightFadeActive()) {
        return radius;
    }

    // The fade uses this same recovered radius, and not the one the engine
    // passed, so the two agree even where the recovery is wrong. A light the
    // fade cannot place has no cutoff and keeps the engine's own reach.
    const float cutoff = lightFadeCutoff(MWBridge::get()->pointLightRadius(
        light->constantAttenuation, light->linearAttenuation, light->quadraticAttenuation));
    if (cutoff <= 0) {
        return radius;
    }

    const int attach = std::max(radius, static_cast<int>(std::ceil(cutoff)) + kLightAttachMargin);
    return attach;
}

// ShaderKey - Captures a generatable shader configuration

FixedFunctionShader::ShaderKey::ShaderKey() {
    memset(this, 0, sizeof(ShaderKey));         // Clear padding bits for compares
}

FixedFunctionShader::ShaderKey::ShaderKey(const RenderedState* rs, const FragmentState* frs, const LightState* lightrs)
    : ShaderKey() {

    uvSets = (rs->fvf & D3DFVF_TEXCOUNT_MASK) >> D3DFVF_TEXCOUNT_SHIFT;
    usesSkinning = rs->vertexBlendState ? 1 : 0;
    indexedSkinning = usesSkinning && (rs->fvf & D3DFVF_LASTBETA_UBYTE4) ? 1 : 0;
    vertexColour = (rs->fvf & D3DFVF_DIFFUSE) ? 1 : 0;

    // Match constant material, diffuse+ambient vcol, or emissive vcol
    if (rs->useLighting) {
        heavyLighting = (lightrs->active.size() > 4) ? 1 : 0;
        vertexMaterial = 1;

        if (vertexColour) {
            if (rs->matSrcDiffuse == D3DMCS_COLOR1) {
                vertexMaterial = 2;
            } else if (rs->matSrcEmissive == D3DMCS_COLOR1) {
                vertexMaterial = 3;
            }
        }
    }

    if (rs->useFog) {
        // Match premultipled alpha or additive blending
        if (rs->blendEnable && (rs->srcBlend == D3DBLEND_ONE || rs->destBlend == D3DBLEND_ONE)) {
            fogMode = 2;
        } else {
            fogMode = 1;
        }
    }

    DWORD maxTexcoordIndex = 0;
    bool bumpStageFixup = false;

    for (int i = 0; i != 8; ++i) {
        const FragmentState::Stage& s = frs->stage[i];

        if (s.colorOp == D3DTOP_DISABLE) {
            activeStages = i;
            break;
        }

        stage[i].colorOp = s.colorOp;
        stage[i].colorArg1 = s.colorArg1;
        stage[i].colorArg2 = s.colorArg2;
        stage[i].colorArg0 = s.colorArg0;
        stage[i].alphaOpMatched = (s.alphaOp == s.colorOp);
        stage[i].alphaOpSelect1 = (s.alphaOp == D3DTOP_SELECTARG1 && s.alphaArg1 == s.colorArg1);
        stage[i].texcoordIndex = s.texcoordIndex & 3;
        stage[i].texcoordGen = s.texcoordIndex >> 16;
        maxTexcoordIndex = std::max(maxTexcoordIndex, (DWORD)stage[i].texcoordIndex);

        if (s.colorOp == D3DTOP_BUMPENVMAP || s.colorOp == D3DTOP_BUMPENVMAPLUMINANCE) {
            usesBumpmap = 1;
            bumpmapStage = i;
            stage[i].alphaOpMatched = false;
            stage[i].alphaOpSelect1 = false;
            bumpStageFixup = true;
        } else if (bumpStageFixup) {
            stage[i].alphaOpMatched = false;
            stage[i].alphaOpSelect1 = false;
            bumpStageFixup = false;
        }

        if (stage[i].texcoordGen) {
            usesTexgen = 1;
            projectiveTexgen = (s.texTransformFlags == (D3DTTFF_COUNT3 | D3DTTFF_PROJECTED)) ? 1 : 0;
            texgenStage = i;
        }
    }

    // Generate based on actual UV sets available and used
    DWORD usedUVSets = maxTexcoordIndex + 1;
    uvSets = std::min((DWORD)uvSets, usedUVSets);
}

bool FixedFunctionShader::ShaderKey::operator<(const ShaderKey& other) const {
    return memcmp(this, &other, sizeof(ShaderKey)) < 0;
}

bool FixedFunctionShader::ShaderKey::operator==(const ShaderKey& other) const {
    return memcmp(this, &other, sizeof(ShaderKey)) == 0;
}

