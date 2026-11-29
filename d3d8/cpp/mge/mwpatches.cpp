#include "mge/mwpatches.h"
#include "mge/session.h"
#include "mwse/mwsenative.h"
#include "support/log.h"
#include "tes3/nitypes.h"
#include "tes3/tes3addresses.h"
#include "tes3/tes3types.h"

#include <cstring>
#include <vector>


//-----------------------------------------------------------------------------

namespace MWPatches {

bool mayWriteEngineCode() {
    return !MwseNative::available() && !Session::plain();
}

//-----------------------------------------------------------------------------

void disableSunglare() {
    if (MwseNative::requestSunGlareOff() || !mayWriteEngineCode()) {
        return;
    }
    DWORD addr = TES3::Address::patch_sunglare;

    // Replace jz short with nop (74 xx -> 90 90)
    VirtualMemWriteAccessor vw((void*)addr, 4);
    write_byte(addr, 0x90);
    write_byte(addr+1, 0x90);
}

//-----------------------------------------------------------------------------

void disableIntroMovies() {
    if (MwseNative::requestIntroMoviesSkipped() || !mayWriteEngineCode()) {
        return;
    }
    DWORD addr = TES3::Address::patch_bethesdaLogoMovie;
    BYTE patch[] = { 0xeb, 0x16 };

    VirtualMemWriteAccessor vw0((void*)addr, 2);
    memcpy((void*)addr, patch, sizeof(patch));

    addr = TES3::Address::patch_introMovieCheck;
    VirtualMemWriteAccessor vw1((void*)addr, 2);
    memcpy((void*)addr, patch, sizeof(patch));
}

//-----------------------------------------------------------------------------

//-----------------------------------------------------------------------------

void redirectMenuBackground(void (__fastcall* func)(void* camera, void* unused, int x)) {
    DWORD addr = TES3::Address::patch_menuBackgroundCameraClick;

    // Reset to original if null is passed
    DWORD calladdr = func ? (DWORD)func : TES3::Address::NI_Camera_click;

    // Replace jump address
    VirtualMemWriteAccessor vw((void*)addr, 4);
    write_dword(addr, calladdr - (addr+4));
}

//-----------------------------------------------------------------------------

//-----------------------------------------------------------------------------

//-----------------------------------------------------------------------------

static int (__cdecl* patchFrameTimerTarget)();

void patchFrameTimer(int (__cdecl* newfunc)()) {
    if (MwseNative::claimFrameTimer(newfunc) || !mayWriteEngineCode()) {
        return;
    }
    const auto& addrs = TES3::Address::patch_frameTimer;

    patchFrameTimerTarget = newfunc;

    for (int i = 0; i != sizeof(addrs)/sizeof(addrs[0]); ++i) {
        VirtualMemWriteAccessor vw((void*)addrs[i], sizeof(&patchFrameTimerTarget));
        write_dword(addrs[i], reinterpret_cast<DWORD>(&patchFrameTimerTarget));
    }
}

//-----------------------------------------------------------------------------

static void (__cdecl* patchResolveDuringInitFunc)();

//-----------------------------------------------------------------------------

//-----------------------------------------------------------------------------

//-----------------------------------------------------------------------------

//-----------------------------------------------------------------------------

static int (__cdecl* patchLightAttachRadiusFunc)(const NI::PointLight*, int);

static void __cdecl patchLightAttachPointLightShim(
    NI::PointLight* light, TES3::Cell* cell, int radius, int lightFlags, int isTorch) {
    const auto updateDynamicLightingForPointLight = reinterpret_cast<void (__cdecl*)(NI::PointLight*, TES3::Cell*, int, int, int)>(
        TES3::Address::game_updateDynamicLightingForPointLight);
    updateDynamicLightingForPointLight(light, cell, patchLightAttachRadiusFunc(light, radius), lightFlags, isTorch);
}

static void __cdecl patchLightAttachHelperShim(
    NI::PointLight* light, TES3::Reference* reference, int radius, int lightFlags, bool highPriority) {
    const auto updateLightHelper2 = reinterpret_cast<void (__cdecl*)(NI::PointLight*, TES3::Reference*, int, int, bool)>(
        TES3::Address::game_updateLightHelper2);
    updateLightHelper2(light, reference, patchLightAttachRadiusFunc(light, radius), lightFlags, highPriority);
}

static bool isCallTo(DWORD site, DWORD target) {
    return read_byte(site) == 0xE8 && site + 5 + read_dword(site + 1) == target;
}

static void retargetCall(DWORD site, DWORD target) {
    VirtualMemWriteAccessor vw((void*)(site + 1), 4);
    write_dword(site + 1, target - site - 5);
}

void patchLightAttachRadius(int (__cdecl* newfunc)(const NI::PointLight* light, int radius)) {
    if (MwseNative::claimLightAttachRadius(reinterpret_cast<int (__cdecl*)(const void*, int)>(newfunc))) {
        LOG::logline("-- Light attach radius follows the per-pixel light fade (through MWSE)");
        return;
    }
    if (!mayWriteEngineCode()) {
        return;
    }
    struct Site { DWORD address, original, shim; };
    const DWORD pointLight = TES3::Address::game_updateDynamicLightingForPointLight;
    const DWORD helper = TES3::Address::game_updateLightHelper2;
    const DWORD pointLightShim = reinterpret_cast<DWORD>(&patchLightAttachPointLightShim);
    const DWORD helperShim = reinterpret_cast<DWORD>(&patchLightAttachHelperShim);

    std::vector<Site> sites;
    for (DWORD address : TES3::Address::patch_lightAttachPointLight) {
        sites.push_back({ address, pointLight, pointLightShim });
    }
    for (DWORD address : TES3::Address::patch_lightAttachHelper) {
        sites.push_back({ address, helper, helperShim });
    }

    patchLightAttachRadiusFunc = newfunc;

    // All or none: a partial patch would attach lights at two different radii.
    size_t applied = 0;
    for (const Site& site : sites) {
        if (isCallTo(site.address, site.shim)) {
            ++applied;
        } else if (!isCallTo(site.address, site.original)) {
            LOG::logline("!! Light attach radius patch skipped, unexpected code at 0x%lx", site.address);
            return;
        }
    }
    if (applied == sites.size()) {
        return;
    }

    for (const Site& site : sites) {
        retargetCall(site.address, site.shim);
    }
    LOG::logline("-- Light attach radius follows the per-pixel light fade");
}

} // namespace MWPatches
