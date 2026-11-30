#pragma once

#include <windows.h>
#include <cstddef>

namespace NI {
    struct PointLight;
}




namespace MWPatches {

// True when MGE XE may write the engine's code itself for a change that MWSE refused or does
// not have: only with no table of MWSE's native ABI (the Direct3D 9 path). With the table (the
// wgpu path) a refusal turns the feature off for the session; in the plain game nothing of
// MGE XE goes into the game's code.
bool mayWriteEngineCode();

class VirtualMemWriteAccessor {
    void* address;
    size_t length;
    DWORD oldProtect;

public:
    VirtualMemWriteAccessor(void* addr, size_t len, DWORD protect = PAGE_EXECUTE_READWRITE) : address(addr), length(len) {
        VirtualProtect(address, length, protect, &oldProtect);
    }
    ~VirtualMemWriteAccessor() {
        VirtualProtect(address, length, oldProtect, &oldProtect);
    }
};

inline DWORD read_dword(const DWORD dwAddress) {
    return *reinterpret_cast<DWORD*>(dwAddress);
}

inline BYTE read_byte(const DWORD dwAddress) {
    return *reinterpret_cast<BYTE*>(dwAddress);
}

inline void write_dword(const DWORD dwAddress, DWORD dword) {
    *reinterpret_cast<DWORD*>(dwAddress) = dword;
}

inline void write_byte(const DWORD dwAddress, BYTE byte) {
    *reinterpret_cast<BYTE*>(dwAddress) = byte;
}

inline void write_ptr(const DWORD dwAddress, void* ptr) {
    *reinterpret_cast<void**>(dwAddress) = ptr;
}




// Turns off the sunglare billboard and fullscreen glare that appears when looking at the sun
void disableSunglare();

// Skips playing both intro movies
void disableIntroMovies();

// Redirects splash screen scenegraph draw call to another function
// `func` takes the camera in ECX and the engine's argument of that call on the stack, as the
// engine's `NiCamera::Click` does, and cleans that argument.
void redirectMenuBackground(void (__fastcall* func)(void* camera, void* unused, int x));

// Patches certain calls to timeGetTime to redirect to a new function.
void patchFrameTimer(int (__cdecl* newfunc)());

// Routes every light's record radius through newfunc before the engine attaches
// the light to objects within it
void patchLightAttachRadius(int (__cdecl* newfunc)(const NI::PointLight* light, int radius));

} // namespace MWPatches
