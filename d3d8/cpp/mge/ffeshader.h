#pragma once

#include "proxydx/d3d8header.h"
#include "mgeindexedskinning.h"
#include "dxvk_morrowind_interop.h"

#include <unordered_map>
#include <vector>
#include <mutex>
#include <thread>
#include <string>

namespace NI {
    struct PointLight;
}



struct RenderedState {
    IDirect3DTexture9* texture;
    IDirect3DVertexBuffer9* vb;
    UINT vbOffset, vbStride;
    IDirect3DIndexBuffer9* ib;
    DWORD ibBase;
    DWORD fvf;
    DWORD zWrite, cullMode;
    DWORD vertexBlendState;
    D3DXMATRIX worldTransforms[4];
    D3DXMATRIX viewTransform;
    D3DXMATRIX worldViewTransforms[4];
    D3DCOLORVALUE diffuseMaterial;
    BYTE blendEnable, srcBlend, destBlend;
    BYTE alphaTest, alphaFunc, alphaRef;
    BYTE useLighting, useFog, matSrcDiffuse, matSrcEmissive;

    D3DPRIMITIVETYPE primType;
    UINT baseIndex, minIndex, vertCount, startIndex, primCount;
};

struct FragmentState {
    struct Stage {
        BYTE colorOp, colorArg1, colorArg2;
        BYTE alphaOp, alphaArg1, alphaArg2;
        BYTE colorArg0, alphaArg0, resultArg;
        DWORD texcoordIndex;
        DWORD texTransformFlags;
        float bumpEnvMat[2][2];
        float bumpLumiScale, bumpLumiBias;
        // Shadowed pipeline state, avoiding per-draw readback from the device
        IDirect3DTexture9* texture;
        D3DXMATRIX textureTransform;
    } stage[8];

    struct Material {
        D3DCOLORVALUE diffuse, ambient, emissive;
    } material;
};

struct LightState {
    struct Light {
        D3DLIGHTTYPE type;
        D3DCOLORVALUE diffuse;
        D3DVECTOR position;     // position / normalized direction
        D3DVECTOR viewspacePos;
        union {
            D3DVECTOR falloff;  // constant, linear, quadratic
            D3DVECTOR ambient;  // for directional lights
        };
        float radius;           // TES3 radius, 0 if unknown
        float inferredRadius;   // the radius recovered from the attenuation
    };

    D3DCOLORVALUE globalAmbient;
    // Shadowed D3DRS_AMBIENT == 0xffffffff, avoiding per-draw readback from the device
    bool ambientWhite;
    std::unordered_map<DWORD, Light> lights;
    std::unordered_map<DWORD, bool> lightsTransformed;
    std::vector<DWORD> active;
};

class FixedFunctionShader {
    struct ShaderKey {
        DWORD uvSets : 4;
        DWORD usesSkinning : 1;
        DWORD indexedSkinning : 1;
        DWORD vertexColour : 1;
        DWORD heavyLighting : 1;
        DWORD vertexMaterial : 2;
        DWORD fogMode : 2;
        DWORD activeStages : 3;
        DWORD usesBumpmap : 1;
        DWORD bumpmapStage : 3;
        DWORD usesTexgen : 1;
        DWORD projectiveTexgen : 1;
        DWORD texgenStage : 3;

        struct Stage {
            DWORD colorOp : 6;
            DWORD colorArg1 : 6;
            DWORD colorArg2 : 6;
            DWORD colorArg0 : 6;
            DWORD alphaOpMatched : 1;
            DWORD alphaOpSelect1 : 1;
            DWORD texcoordIndex : 2;
            DWORD texcoordGen : 4;
        } stage[8];

        ShaderKey();
        ShaderKey(const RenderedState* rs, const FragmentState* frs, const LightState* lightrs);
        bool operator<(const ShaderKey& other) const;
        bool operator==(const ShaderKey& other) const;
    };

    struct PplSceneState {
        D3DXMATRIX projection;
        float nearFogStart;
        float nearFogRange;
        RGBVECTOR fogColor;
        bool initialized;
    };

    struct ShaderLRU {
        ID3DXEffect* effect;
        FixedFunctionShader::ShaderKey last_sk;
    };

    static IDxvkMorrowindPplInterop1* m_morrowindInterop;
    // The renderer accepts version 3 packets, which carry the light fade.
    static bool m_nativePplFade;

    static bool lightFadeActive();

public:

    // The radius the engine attaches a light to objects within, given its record
    // radius. Installed by MWPatches::patchLightAttachRadius.
    static int __cdecl lightAttachRadius(const NI::PointLight* light, int radius);

    // The distance at which a light's fade reaches zero, or 0 when it does not
    // fade. The one definition the shader reciprocal, the attach radius and the
    // fixed-function D3D Range all come from.
    static float lightFadeCutoff(float recoveredRadius);

    // The debug view of the light (mge.render.lightDebug): a draw lit for each
    // pixel shows only its light, without its material, its textures and the
    // fog. A view for a run, never a setting: it is not saved.
    static bool lightDebug;
};
