#pragma once

struct IDirect3DDevice9;

namespace StatusOverlay {
    enum Priority {
        PriorityNormal = 1,
        PriorityWarning = 5,
        PriorityError = 10
    };

    void setStatus(const char* s, int priority = PriorityNormal);
    void showLastStatus();
    // The wgpu renderer mode: sends a new status text to the helper, which draws it.
    void sendToRenderer();
};
