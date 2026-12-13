// A C entry for the tests of MGE XE's requests of MWSE's native ABI (src/lib.rs). The test
// executable exports a stub of MWSE's MWSE_GetNativeApi, so MwseNative::init finds the stub table
// in the executable itself. The stub keeps the packet of the last request and answers with the
// status that the test sets.

#include "mwse/mwsenative.h"
#include "mwse/MWSENativeApi.h"
#include "support/log.h"

#include <cstdint>
#include <cstring>

namespace {
    MwseNativeStatus answer = MWSE_NATIVE_OK;
    uint32_t seenId = 0;
    uint32_t seenSize = 0;
    uint32_t seenEnabled = 0;
    char seenModule[32] = {};

    MwseNativeStatus __cdecl stubRequest(const char* module, uint32_t requestId, const void* packet) {
        seenId = requestId;
        strncpy_s(seenModule, module, _TRUNCATE);
        if (requestId == MWSE_NATIVE_REQUEST_PIXEL_SHADER) {
            const auto pixelShader = static_cast<const MwseNativePixelShaderRequestV1*>(packet);
            seenSize = pixelShader->structSize;
            seenEnabled = pixelShader->enabled;
        }
        return answer;
    }

    const MwseNativeApiV1 stubTable = {
        sizeof(MwseNativeApiV1),
        MWSE_NATIVE_API_VERSION,
        "stub",
        nullptr,
        nullptr,
        nullptr,
        nullptr,
        stubRequest,
        nullptr,
    };
}

extern "C" __declspec(dllexport) const MwseNativeApiV1* __cdecl MWSE_GetNativeApi(uint32_t version) {
    return version == MWSE_NATIVE_API_VERSION ? &stubTable : nullptr;
}

// Opens the log at `path`. With `bind`, binds the stub table, which answers `status`. Sends one
// request of the Pixelshader setting with `enabled`, gives the table back and closes the log.
// `seen` gets the request id, the packet's size, its enabled value and 1 when the module was
// "MGE XE" (all 0 when the stub saw no request). Returns the request's result (1 or 0), or -1
// when the log or the table did not open.
extern "C" int mge_native_test_pixel_shader(const char* path, int bind, int status, int enabled, uint32_t* seen) {
    if (!LOG::open(path)) {
        return -1;
    }
    answer = static_cast<MwseNativeStatus>(status);
    seenId = seenSize = seenEnabled = 0;
    seenModule[0] = '\0';
    if (bind && !MwseNative::init(GetModuleHandleA(nullptr), nullptr)) {
        LOG::close();
        return -1;
    }
    const bool accepted = MwseNative::requestPixelShader(enabled != 0);
    MwseNative::giveBack();
    LOG::close();
    seen[0] = seenId;
    seen[1] = seenSize;
    seen[2] = seenEnabled;
    seen[3] = std::strcmp(seenModule, "MGE XE") == 0 ? 1 : 0;
    return accepted ? 1 : 0;
}
