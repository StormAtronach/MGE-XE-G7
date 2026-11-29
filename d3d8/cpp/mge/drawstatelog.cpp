#include "drawstatelog.h"
#include "proxydx/d3d8header.h"
#include "support/log.h"

#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>



static const char* name(const char* const* names, unsigned count, DWORD value) {
    return value < count && names[value] ? names[value] : "?";
}

