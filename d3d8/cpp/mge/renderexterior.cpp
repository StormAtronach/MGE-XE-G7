
#include "distantland.h"
#include "distantshader.h"
#include "configuration.h"
#include "dlformat.h"
#include "mwbridge.h"
#include "proxydx/d3d8header.h"

#include <algorithm>
#include <cmath>


namespace {
}



// Set by the FFI horizon setters in apiffi.cpp when the MWSE menu tweaks a value.
extern bool g_horizonDirty;

