#pragma once

#include "doublesurface.h"
#include "shadervalues.h"

#include <memory>
#include <string>
#include <vector>
#include <thread>
#include <atomic>

enum EffectVariableID {
    EV_lastshader, EV_lastpass, EV_depthframe, EV_watertexture,
    EV_eyevec, EV_eyepos, EV_sunvec, EV_suncol, EV_sunamb, EV_sunpos, EV_sunvis, EV_HDR,
    EV_mview, EV_mproj, EV_fogcol, EV_fognearcol, EV_fogstart, EV_fogrange, EV_fognearstart, EV_fognearrange,
    EV_rcpres, EV_fov, EV_time, EV_waterlevel, EV_isinterior, EV_isunderwater,
    EV_pointlightcount, EV_pointlightpos, EV_pointlightcol
};

struct MGEShader {
    ID3DXEffect* effect;
    bool enabled;
    int disableFlags;
    int priority;
    DWORD timestamp;
    std::string name;
    D3DXHANDLE ehVars[32];
    // The variables of the shader in the wgpu renderer mode, where `effect` is null.
    std::unique_ptr<ShaderValues> values;

    void SetTexture(EffectVariableID id, LPDIRECT3DBASETEXTURE9 tex);
    void SetMatrix(EffectVariableID id, const D3DXMATRIX* m);
    void SetFloatArray(EffectVariableID id, const float* x, int n);
    void SetFloat(EffectVariableID id, float x);
    void SetInt(EffectVariableID id, int x);
    void SetBool(EffectVariableID id, bool b);
};

class PostShaders {
    static IDirect3DDevice9* device;
    static std::vector<std::unique_ptr<MGEShader>> shaders;

public:
    static bool initShaderChain();
    static bool loadNewShader(const char* name);
    static bool updateShaderChain();
    static void orderShaders();
    // The wgpu renderer mode: sends the state of each shader that changed to the renderer.
    static void sendShaderStates();
    // The wgpu renderer mode: one object for each shader of the chain of the settings, so
    // that a mod finds them (mge.shaders.find, the old script calls). The renderer in the
    // helper runs the chain itself; a record goes to it when a mod changes a shader.
    static void initShaderChainPlaceholders();
    // The wgpu renderer mode: reads the file of a shader again (shader:reload() of MWSE).
    static bool reloadPlaceholder(MGEShader* shader);
    static void waitForShaderLoading();

    static MGEShader* findShader(const char* shaderName);
    static const std::vector<std::unique_ptr<MGEShader>>& listShaders();
    static bool setShaderVar(const char* shaderName, const char* varName, bool b);
    static bool setShaderVar(const char* shaderName, const char* varName, int x);
    static bool setShaderVar(const char* shaderName, const char* varName, float x);
    static bool setShaderVar(const char* shaderName, const char* varName, float* v);
    static bool setShaderEnable(const char* shaderName, bool enable);

    enum HDRReadbackState {
        HDR_IDLE,
        HDR_DOWNSAMPLING,
        HDR_WAITING,
        HDR_READY_TO_READ
    };
};
