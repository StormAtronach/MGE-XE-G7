#include "shadervalues.h"
#include "../mge_config_ffi.h"

bool ShaderValues::parseWgslHeader(const char* path, ShaderValues* out, std::string* error) {
    char reason[512] = {};
    MgePostHeader* header = nullptr;
    if (!mge_post_header_read(path, &header, reason, sizeof(reason))) {
        *error = reason;
        return false;
    }

    ShaderValues result;
    MgePostHeaderFacts facts = {};
    mge_post_header_facts(header, &facts);
    result.priorityAdjust = static_cast<int>(facts.priorityAdjust);
    result.requiresHDR = facts.requiresHDR != 0;
    result.disableSunglare = facts.disableSunglare != 0;
    char category[64] = {};
    mge_post_header_category(header, category, sizeof(category));
    result.category = category;

    for (std::uint32_t index = 0; index < facts.variableCount; ++index) {
        char name[256] = {};
        char letter = 0;
        std::uint32_t valueCount = 0;
        std::uint8_t setting = 0;
        if (!mge_post_header_variable(header, index, name, sizeof(name), &letter, &valueCount, &setting)) {
            continue;
        }
        ShaderVariable variable{ name, letter, std::vector<float>(valueCount, 0.0f), std::string(), false };
        mge_post_header_values(header, index, variable.values.data(), valueCount);
        variable.setting = setting != 0;
        result.variables.push_back(std::move(variable));
    }
    mge_post_header_free(header);
    *out = std::move(result);
    return true;
}

std::vector<const char*> ShaderValues::settingNames() const {
    std::vector<const char*> names;
    for (const auto& variable : variables) {
        if (variable.setting) {
            names.push_back(variable.name.c_str());
        }
    }
    return names;
}

void ShaderValues::readSettings(const char* folder, const char* shader) {
    const std::vector<const char*> names = settingNames();
    if (names.empty()) {
        return;
    }
    settingsShader = shader;
    settingsFolder = folder;

    const auto count = static_cast<std::uint32_t>(names.size());
    std::vector<float> fileValues(count, 0.0f);
    std::vector<std::uint8_t> given(count, 0);
    mge_post_values_read(folder, shader, names.data(), count, fileValues.data(), given.data());

    for (std::uint32_t index = 0; index < count; ++index) {
        ShaderVariable* variable = find(names[index]);
        if (given[index] && variable && !variable->values.empty()) {
            variable->values[0] = fileValues[index];
            variable->set = true;
            changed = true;
        }
    }
}

bool ShaderValues::anySet() const {
    for (const auto& variable : variables) {
        if (variable.set) {
            return true;
        }
    }
    return false;
}

ShaderVariable* ShaderValues::find(const char* name) {
    for (auto& variable : variables) {
        if (variable.name == name) {
            return &variable;
        }
    }
    return nullptr;
}

bool ShaderValues::set(const char* name, const float* values, size_t count) {
    ShaderVariable* variable = find(name);
    if (!variable || variable->type == 's') {
        return false;
    }
    for (size_t n = 0; n < count && n < variable->values.size(); ++n) {
        variable->values[n] = values[n];
    }
    variable->set = true;
    changed = true;
    if (variable->setting && !settingsShader.empty()) {
        // The values of all the settings, in the order of the variables; the write is on the
        // thread of the values files, about 1 s after the last change.
        const std::vector<const char*> names = settingNames();
        std::vector<float> settingValues;
        for (const char* name : names) {
            const ShaderVariable* setting = find(name);
            settingValues.push_back(setting && !setting->values.empty() ? setting->values[0] : 0.0f);
        }
        mge_post_values_queue(settingsFolder.c_str(), settingsShader.c_str(), names.data(),
                              static_cast<std::uint32_t>(names.size()), settingValues.data());
    }
    return true;
}

size_t ShaderValues::get(const char* name, float* out, size_t count) {
    ShaderVariable* variable = find(name);
    if (!variable) {
        return 0;
    }
    for (size_t n = 0; n < count && n < variable->values.size(); ++n) {
        out[n] = variable->values[n];
    }
    return variable->values.size();
}

const char* ShaderValues::getString(const char* name) {
    ShaderVariable* variable = find(name);
    return (variable && variable->type == 's') ? variable->text.c_str() : nullptr;
}

bool ShaderValues::setString(const char* name, const char* value) {
    ShaderVariable* variable = find(name);
    if (!variable || variable->type != 's' || !value) {
        return false;
    }
    variable->text = value;
    return true;
}
