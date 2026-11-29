#include "proxydx/d3d8header.h"
#include "support/log.h"
#include "configuration.h"
#include "distantland.h"
#include "dlformat.h"
#include "dlmapping.h"
#include "mgeversion.h"
#include "ipc/dlshare.h"

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <limits>
#include <vector>

using std::vector;

namespace {
    struct MeshResources {
        IDirect3DVertexBuffer9* vb;
        IDirect3DIndexBuffer9* ib;
        IDirect3DTexture9* tex;

        MeshResources(IDirect3DVertexBuffer9* _vb, IDirect3DIndexBuffer9* _ib, IDirect3DTexture9* _tex)
            : vb(_vb), ib(_ib), tex(_tex) {}
    };
}

bool DistantLand::initLandscapeClient() {
    TerrainFileView terrainFile;
    const auto parseStart = DistantLoadInstrumentation::counter_now();
    if (!readTerrainFile(terrainFile)) {
        return false;
    }

    return initLandscapeClientFromTerrainFile(terrainFile, DistantLoadInstrumentation::elapsed_ms(parseStart), 0);
}

namespace DistantLoaders {
}
