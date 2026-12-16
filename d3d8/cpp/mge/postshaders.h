#pragma once

#include "proxydx/d3d9header.h"
#include "shadervalues.h"

#include <memory>
#include <string>
#include <vector>
#include <thread>
#include <atomic>

struct MGEShader {
    bool enabled;
    int priority;
    std::string name;
    // The variables of the shader in the wgpu renderer mode.
    std::unique_ptr<ShaderValues> values;
};

class PostShaders {
    static std::vector<std::unique_ptr<MGEShader>> shaders;

public:
    static bool loadNewShader(const char* name);
    static void orderShaders();
    // The wgpu renderer mode: sends the state of each shader that changed to the renderer.
    static void sendShaderStates();
    // The wgpu renderer mode: a new helper took over after a failure (W849). Each shader that
    // has values sends its state again at the next sendShaderStates. Returns their number.
    static unsigned markAllChanged();
    // The wgpu renderer mode: one object for each shader of the chain of the settings, so
    // that a mod finds them (mge.shaders.find, the old script calls). The renderer in the
    // helper runs the chain itself; a record goes to it when a mod changes a shader.
    static void initShaderChainPlaceholders();
    // The wgpu renderer mode: reads the file of a shader again (shader:reload() of MWSE).
    static bool reloadPlaceholder(MGEShader* shader);

    static MGEShader* findShader(const char* shaderName);
    static const std::vector<std::unique_ptr<MGEShader>>& listShaders();
    static bool setShaderVar(const char* shaderName, const char* varName, bool b);
    static bool setShaderVar(const char* shaderName, const char* varName, int x);
    static bool setShaderVar(const char* shaderName, const char* varName, float x);
    static bool setShaderVar(const char* shaderName, const char* varName, float* v);
    static bool setShaderEnable(const char* shaderName, bool enable);
};
