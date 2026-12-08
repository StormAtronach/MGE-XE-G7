
#include "mge/mwinitpatch.h"
#include "mge/configuration.h"
#include "mge/mwbridge.h"
#include "mge/mwpatches.h"
#include "mge/mwtextureloader.h"
#include "mwse/mwsenative.h"
#include "support/log.h"
#include "support/timing.h"
#include "tes3/tes3types.h"

// main.cpp: the nirender plugin's nirender_place_borderless.
bool placeBorderlessWindow(HWND window, UINT width, UINT height, int alignX, int alignY);

// Setup borderless window, if selected. The nirender plugin removes the border and puts the
// window on the monitor of the game's Adapter, with the alignment of the settings (W732); it
// logs where the window is.
static void setupBorderlessWindow() {
    auto mwBridge = MWBridge::get();
    auto hMainWnd = mwBridge->getWindowHandle();
    auto gameOptions = static_cast<TES3::Game*>(mwBridge->getGameOptionsStruct());

    if (!gameOptions->fullscreen && Configuration.Borderless) {
        if (!placeBorderlessWindow(hMainWnd, gameOptions->windowWidth, gameOptions->windowHeight, Configuration.WindowAlignX, Configuration.WindowAlignY)) {
            LOG::logline("!! Borderless window: the nirender plugin did not place it (its log says why)");
        }
    }
}

void MWInitPatch::patchWgpuStart() {
    // Before the frame timer's claim in patchWgpu: the clock reads its start here.
    HighResolutionTimer::init();
    // The reader of BC7 DDS textures (the owner's D17: listed in the hook plan for a later move
    // into an MWSE request). The game has no Direct3D device here, and the game code loads
    // the textures: no texture loader patch.
    MWTextureLoader::patchDDSReader();
}

void MWInitPatch::patchEarlyEngineChanges() {
    if (Configuration.MGEFlags & SKIP_INTRO) {
        // Disable intro movies on initialization as the logo appears before game init
        MWPatches::disableIntroMovies();
    }

    // Patches certain calls to timeGetTime to redirect to a better time.
    MWPatches::patchFrameTimer(&HighResolutionTimer::getMilliseconds);
}

void MWInitPatch::patchWgpu() {
    // MWSE applies the engine changes of MGE XE at its requests (DllMain tested its native ABI
    // before). A refusal turns that feature off for the session; MGE XE writes no engine code.
    //
    // MWSE sets the UI scale when the engine makes its UI and tells when it did, for the
    // borderless window. Each is asked on its own: a refusal of one keeps the other.
    MwseNative::listenUIConfigured(setupBorderlessWindow);
    MwseNative::requestUIScale(Configuration.UIScale);

    patchEarlyEngineChanges();
}

void MWInitPatch::patchPlainGame(HMODULE mwse) {
    if (!(Configuration.MGEFlags & SKIP_INTRO) || !mwse) {
        return;
    }
    // The plain game holds nothing of the native ABI: toPlainGame gave the table back.
    if (!MwseNative::init(mwse, nullptr)) {
        return;
    }
    MwseNative::requestIntroMoviesSkipped();
    MwseNative::giveBack();
}
