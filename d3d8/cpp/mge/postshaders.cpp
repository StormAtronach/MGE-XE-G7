
#include "proxydx/d3d8header.h"
#include "support/log.h"
#include "configuration.h"
#include "mwpatches.h"
#include "postshaders.h"
#include "session.h"

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <thread>
#include <atomic>




// Must match enum EffectVariableID in postshaders.h
const char* effectVariableList[] = {
    "lastshader", "lastpass", "depthframe", "watertexture",
    "eyevec", "eyepos", "sunvec", "suncol", "sunamb", "sunpos", "sunvis", "HDR",
    "mview", "mproj", "fogcol", "fognearcol", "fogstart", "fogrange", "fognearstart", "fognearrange",
    "rcpres", "fov", "time", "waterlevel", "isInterior", "isUnderwater",
    "pointlightcount", "pointlightpos", "pointlightcol"
};

const int effectVariableCount = sizeof(effectVariableList) / sizeof(const char*);
static_assert(
    effectVariableCount <= sizeof(((MGEShader*)nullptr)->ehVars) / sizeof(D3DXHANDLE),
    "Post-shader variable handles exhausted");

IDirect3DDevice9* PostShaders::device;
std::vector<std::unique_ptr<MGEShader>> PostShaders::shaders;

// The wgpu renderer mode (see loadNewShader): a shader without an effect.
static std::unique_ptr<MGEShader> placeholderShader(const char* name);
static void placeholderFileState(MGEShader& shader);



void PostShaders::waitForShaderLoading() {
    while (isLoading.load()) {
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
}


bool PostShaders::loadNewShader(const char* name) {
    // The wgpu renderer mode. The renderer in the helper has the shader, as a WGSL file or a
    // port. A mod that loads a shader gets an object with the variables of the header of the
    // WGSL file, or of the effect file when the shader has no WGSL file; what the mod sets goes
    // to the renderer (see sendShaderStates).
    initShaderChainPlaceholders();
    auto placeholder = placeholderShader(name);
    if (!placeholder) {
        return false;
    }
    // At the sorted position of its priority.
    auto p = placeholder->priority;
    auto it = std::find_if(shaders.begin(), shaders.end(),
                           [=](const auto& s) {
                               return p < s->priority;
                           });
    shaders.insert(it, std::move(placeholder));
    return true;
}

bool PostShaders::updateShaderChain() {
    // The renderer in the helper reloads its own shaders; Direct3D 9 is gone (W327).
    return false;
}

// Determine priority from category string
enum struct ShaderPriorityValue : int {
    Scene = 1000000,
    Atmosphere = 2000000,
    Lens = 3000000,
    Sensor = 4000000,
    Tone = 5000000,
    Default = 6000000,
    Final = 9000000,
};

static ShaderPriorityValue getShaderPriority(const std::string& s) {
    if(s == "scene") { return ShaderPriorityValue::Scene; }
    if(s == "atmosphere") { return ShaderPriorityValue::Atmosphere; }
    if(s == "lens") { return ShaderPriorityValue::Lens; }
    if(s == "sensor") { return ShaderPriorityValue::Sensor; }
    if(s == "tone") { return ShaderPriorityValue::Tone; }
    if(s == "final") { return ShaderPriorityValue::Final; }
    return ShaderPriorityValue::Default;
}

// The wgpu renderer mode: the priority and the environment flags of a shader, from its
// effect file (initShader reads them from the effect).
static void placeholderFileState(MGEShader& shader) {
    shader.priority = int(getShaderPriority(shader.values->category)) + shader.values->priorityAdjust;
    float flags = 0;
    shader.disableFlags = shader.values->get("mgeflags", &flags, 1) ? int(flags) : 0;
}

// The folder of the effect files, and of the values files of the ports' settings.
static const char* const ShaderFolder = "Data Files\\shaders\\XEshaders";

// The wgpu renderer mode: the variables and the annotations of a shader. They come from the
// `//!` lines of its WGSL file, the file that the renderer runs, with the values of its
// settings from its values file. A shader without a WGSL file gives them in its effect file,
// as the renderer then runs its port. False when neither file gives the variables.
static bool placeholderValues(const char* name, ShaderValues* values) {
    char wgsl[MAX_PATH];
    std::snprintf(wgsl, sizeof(wgsl), "%s\\%s.wgsl", ShaderFolder, name);
    if (GetFileAttributesA(wgsl) != INVALID_FILE_ATTRIBUTES) {
        std::string error;
        if (!ShaderValues::parseWgslHeader(wgsl, values, &error)) {
            LOG::logline("!! Post shader %s: %s", wgsl, error.c_str());
            return false;
        }
        values->readSettings(ShaderFolder, name);
        return true;
    }
    char path[MAX_PATH];
    std::snprintf(path, sizeof(path), "%s\\%s.fx", ShaderFolder, name);
    if (GetFileAttributesA(path) == INVALID_FILE_ATTRIBUTES) {
        LOG::logline("!! Post shader %s missing, and %s too", wgsl, path);
        return false;
    }
    *values = ShaderValues::parse(path);
    return true;
}

// The wgpu renderer mode: a shader without an effect, with the variables of its effect
// file or of the header of its WGSL file. Null for a name without a file.
static std::unique_ptr<MGEShader> placeholderShader(const char* name) {
    ShaderValues values;
    if (!placeholderValues(name, &values)) {
        return nullptr;
    }
    auto shader = std::make_unique<MGEShader>();
    shader->effect = nullptr;
    // A shader that a mod loads is on, as with a device.
    shader->enabled = true;
    shader->values = std::make_unique<ShaderValues>(std::move(values));
    shader->timestamp = 0;
    shader->name = name;
    std::memset(shader->ehVars, 0, sizeof(shader->ehVars));
    placeholderFileState(*shader);
    return shader;
}

void PostShaders::initShaderChainPlaceholders() {
    static bool made = false;
    if (made || device || !Session::wgpu()) {
        return;
    }
    made = true;
    for (const char* p = Configuration.ShaderChain; *p; p += strlen(p) + 1) {
        auto shader = placeholderShader(p);
        if (!shader) {
            continue;
        }
        // The helper has the chain already: a record goes when a mod changes the shader, or
        // now when the values file of the shader set some of its settings.
        shader->values->changed = shader->values->anySet();
        // The flags of the chain, as initShader sets them from the effect: the API reads
        // them, and the settings record carries them. The helper also skips the draw of
        // the glare.
        if (shader->values->requiresHDR) {
            Configuration.MGEFlags |= USE_HDR;
        }
        if (shader->values->disableSunglare) {
            Configuration.MGEFlags |= NO_MW_SUNGLARE;
        }
        LOG::logline("-- Post shader %s known to the API, priority %d", p, shader->priority);
        shaders.push_back(std::move(shader));
    }
    orderShaders();
    LOG::logline("-- Shader chain indicates HDR %s", (Configuration.MGEFlags & USE_HDR) ? "On" : "Off");

    // The engine's glare off, as on Direct3D 9; on this path through MWSE's request.
    if (Configuration.MGEFlags & NO_MW_SUNGLARE) {
        MWPatches::disableSunglare();
        LOG::logline("-- Shader chain replaces standard Morrowind sun glare");
    }
}

bool PostShaders::reloadPlaceholder(MGEShader* shader) {
    if (!shader->values) {
        return false;
    }
    // The variables come from the header of the WGSL file (or the effect file) again, as a
    // new effect has them; the renderer reads the files of the shader again (its WGSL file,
    // its textures). A file that no longer gives them leaves no variables, as an effect file
    // that cannot be read.
    const unsigned reloads = shader->values->reloads + 1;
    ShaderValues values;
    placeholderValues(shader->name.c_str(), &values);
    *shader->values = std::move(values);
    shader->values->reloads = reloads;
    placeholderFileState(*shader);
    orderShaders();
    return true;
}

static bool shaderComparator(const std::unique_ptr<MGEShader>& a, const std::unique_ptr<MGEShader>& b) {
    return a->priority < b->priority;
}

// In main.cpp: sends data to the wgpu renderer in the helper.
void sendToRenderer(UINT id, const void* data, UINT length);

// The state of a shader that a mod loaded, for the wgpu renderer: the record 2 of the
// data that MGE XE puts into the stream. The head, then for each variable that the mod
// set: its name (64 bytes), its type letter, the number of its values, the values as floats.
void PostShaders::sendShaderStates() {
    struct Head {
        UINT version;
        // 1: the shader is on. 2: `priority` is one that a mod set. From the bit 8: the
        // number of times that a mod reloaded the shader.
        UINT flags;
        int priority;
        UINT variables;
        char name[64];
    };
    static const UINT ShaderStateId = 2;

    for (auto& s : shaders) {
        if (!s->values || !s->values->changed) {
            continue;
        }
        s->values->changed = false;

        Head head = {};
        head.version = 1;
        head.flags = (s->enabled ? 1u : 0u) | (s->values->prioritySet ? 2u : 0u) | ((s->values->reloads & 0xFFFFFFu) << 8);
        head.priority = s->priority;
        std::snprintf(head.name, sizeof(head.name), "%s", s->name.c_str());

        std::vector<unsigned char> record(sizeof(head));
        for (const auto& variable : s->values->variables) {
            if (!variable.set) {
                continue;
            }
            char name[64] = {};
            std::snprintf(name, sizeof(name), "%s", variable.name.c_str());
            const UINT type = static_cast<unsigned char>(variable.type);
            const UINT count = static_cast<UINT>(variable.values.size());
            const auto* bytes = reinterpret_cast<const unsigned char*>(variable.values.data());
            record.insert(record.end(), name, name + sizeof(name));
            record.insert(record.end(), reinterpret_cast<const unsigned char*>(&type), reinterpret_cast<const unsigned char*>(&type) + sizeof(type));
            record.insert(record.end(), reinterpret_cast<const unsigned char*>(&count), reinterpret_cast<const unsigned char*>(&count) + sizeof(count));
            record.insert(record.end(), bytes, bytes + count * sizeof(float));
            ++head.variables;
        }
        std::memcpy(record.data(), &head, sizeof(head));
        sendToRenderer(ShaderStateId, record.data(), static_cast<UINT>(record.size()));
    }
}

void PostShaders::orderShaders() {
    // Shaders without a category have default priority, but should remain in their relative position
    // Approach this by assigning them a new priority based on prev or next available categorized shader
    const int defaultPriority = int(ShaderPriorityValue::Default);

    // Find first categorized shader
    int lastPriority = defaultPriority;
    for(const auto& s : shaders) {
        if (s->priority != defaultPriority) {
            lastPriority = s->priority;
            break;
        }
    }

    // Replace default priorities with last seen priority
    for(auto& s : shaders) {
        if (s->priority == defaultPriority) {
            s->priority = lastPriority;
        }
        else {
            lastPriority = s->priority;
        }
    }

    std::stable_sort(shaders.begin(), shaders.end(), shaderComparator);
}

// Scripting interface for shaders
MGEShader* PostShaders::findShader(const char* shaderName) {
    initShaderChainPlaceholders();
    for (auto& s : shaders) {
        if (s->name == shaderName) {
            return &*s;
        }
    }
    return nullptr;
}

const std::vector<std::unique_ptr<MGEShader>>& PostShaders::listShaders() {
    initShaderChainPlaceholders();
    return shaders;
}

bool PostShaders::setShaderVar(const char* shaderName, const char* varName, bool b) {
    MGEShader* shader = findShader(shaderName);
    if (!shader) {
        return false;
    }
    if (!shader->effect) {
        // The wgpu renderer mode: the variable is in the store of the shader.
        const float value = b ? 1.0f : 0.0f;
        return shader->values && shader->values->set(varName, &value, 1);
    }

    D3DXHANDLE ehVar = shader->effect->GetParameterByName(0, varName);
    if (!ehVar) {
        return false;
    }

    shader->effect->SetBool(ehVar, b);
    return true;
}

bool PostShaders::setShaderVar(const char* shaderName, const char* varName, int x) {
    MGEShader* shader = findShader(shaderName);
    if (!shader) {
        return false;
    }
    if (!shader->effect) {
        // The wgpu renderer mode: the variable is in the store of the shader.
        const float value = static_cast<float>(x);
        return shader->values && shader->values->set(varName, &value, 1);
    }

    D3DXHANDLE ehVar = shader->effect->GetParameterByName(0, varName);
    if (!ehVar) {
        return false;
    }

    shader->effect->SetInt(ehVar, x);
    return true;
}

bool PostShaders::setShaderVar(const char* shaderName, const char* varName, float x) {
    MGEShader* shader = findShader(shaderName);
    if (!shader) {
        return false;
    }
    if (!shader->effect) {
        // The wgpu renderer mode: the variable is in the store of the shader.
        return shader->values && shader->values->set(varName, &x, 1);
    }

    D3DXHANDLE ehVar = shader->effect->GetParameterByName(0, varName);
    if (!ehVar) {
        return false;
    }

    shader->effect->SetFloat(ehVar, x);
    return true;
}

bool PostShaders::setShaderVar(const char* shaderName, const char* varName, float* v) {
    MGEShader* shader = findShader(shaderName);
    if (!shader) {
        return false;
    }
    if (!shader->effect) {
        // The wgpu renderer mode: the variable is in the store of the shader.
        return shader->values && shader->values->set(varName, v, 4);
    }

    D3DXHANDLE ehVar = shader->effect->GetParameterByName(0, varName);
    if (!ehVar) {
        return false;
    }

    shader->effect->SetFloatArray(ehVar, v, 4);
    return true;
}

bool PostShaders::setShaderEnable(const char* shaderName, bool enable) {
    MGEShader* shader = findShader(shaderName);
    if (!shader) {
        return false;
    }
    if (!shader->effect) {
        // The wgpu renderer mode: the renderer gets the state with the frame.
        if (!shader->values) {
            return false;
        }
        shader->enabled = enable;
        shader->values->changed = true;
        return true;
    }

    shader->enabled = enable;
    return true;
}



// Effect helpers, silently ignores attempts to set non-existing shader variables
void MGEShader::SetTexture(EffectVariableID id, LPDIRECT3DBASETEXTURE9 tex) {
    if (ehVars[id]) {
        effect->SetTexture(ehVars[id], tex);
    }
}

void MGEShader::SetMatrix(EffectVariableID id, const D3DXMATRIX* m) {
    if (ehVars[id]) {
        effect->SetMatrix(ehVars[id], m);
    }
}

void MGEShader::SetFloatArray(EffectVariableID id, const float* x, int n) {
    if (ehVars[id]) {
        effect->SetFloatArray(ehVars[id], x, n);
    }
}

void MGEShader::SetFloat(EffectVariableID id, float x) {
    if (ehVars[id]) {
        effect->SetFloat(ehVars[id], x);
    }
}

void MGEShader::SetInt(EffectVariableID id, int x) {
    if (ehVars[id]) {
        effect->SetInt(ehVars[id], x);
    }
}

void MGEShader::SetBool(EffectVariableID id, bool b) {
    if (ehVars[id]) {
        effect->SetBool(ehVars[id], b);
    }
}
