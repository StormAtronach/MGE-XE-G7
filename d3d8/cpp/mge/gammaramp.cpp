
#include "gammaramp.h"
#include "proxydx/d3d8header.h"
#include "support/log.h"

#include <cstring>



static D3DGAMMARAMP ramp;
static bool rampSet = false;
static bool rampIdentity = true;
static bool tableStale = true;

// The first pass after a new ramp writes its effect on the centre pixel to the log.
static bool logNext = false;

static ID3DXEffect* effect = nullptr;

// True when the ramp gives each 8-bit value back. The engine's ramp for gamma 1 truncates
// i / 255 * 65535, so a value can be i * 257 - 1.
static bool isIdentity(const D3DGAMMARAMP& r) {
    for (int i = 0; i < 256; ++i) {
        const WORD* channels[3] = { r.red, r.green, r.blue };
        for (const WORD* c : channels) {
            if ((c[i] * 255u + 32767u) / 65535u != unsigned(i)) {
                return false;
            }
        }
    }
    return true;
}

void GammaRamp::set(const D3DGAMMARAMP* r) {
    if (!r) {
        return;
    }
    ramp = *r;
    rampSet = true;
    rampIdentity = isIdentity(ramp);
    tableStale = true;
    logNext = !rampIdentity;
    if (rampIdentity) {
        LOG::logline("-- Gamma ramp: the identity; no pass");
    }
}

void GammaRamp::get(D3DGAMMARAMP* r) {
    if (!r) {
        return;
    }
    if (rampSet) {
        *r = ramp;
        return;
    }
    for (int i = 0; i < 256; ++i) {
        r->red[i] = r->green[i] = r->blue[i] = WORD(i * 257);
    }
}

