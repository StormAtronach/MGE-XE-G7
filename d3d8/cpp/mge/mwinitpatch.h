#pragma once

#include "support/winheader.h"

class MWInitPatch {
public:
    // The start of the wgpu path, after DllMain's tests have passed: the clock's start and the
    // BC7 reader, before the MWSE-MGE link.
    static void patchWgpuStart();
    // The engine changes of MGE XE on the wgpu path, after the MWSE-MGE link: all through
    // MWSE's native ABI, whose table DllMain found.
    static void patchWgpu();
    // The plain game, after a fall-back that loaded MWSE (`mwse`, or null): the game's
    // Pixelshader setting, and with skip_intro set, MWSE skips the intro movies. The native
    // table is bound for these requests only.
    static void patchPlainGame(HMODULE mwse);

private:
    // The intro movies and the frame timer.
    static void patchEarlyEngineChanges();
    // The game's Pixelshader setting from runtime.disabled, through MWSE's table.
    static void requestGamePixelShader();
};
