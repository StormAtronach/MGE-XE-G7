#pragma once

#include "ffeshader.h"
#include "mwbridge.h"
#include "proxydx/d3d9header.h"
#include "ipc/vecwrap.h"
#include "ipc/dlshare.h"

#include <string>
#include <vector>
#include <unordered_map>
#include <functional>
#include <memory>



struct MGEShader;

class DistantLand {
public:
    struct DynamicVisGroup {
        enum class DataSource : uint8_t {
            Journal = 1,
            Global = 2,
            UniqueObject = 3
        };
        struct Range {
            int begin, end;
        };

        DataSource source;
        bool enabled;
        const void *gameObject;
        std::string id;
        std::vector<Range> ranges;
    };

    static std::vector<DynamicVisGroup> dynamicVisGroups;
    static void* lastDistantVisCell;
    // The last scan kept the state of the unique-object groups because the cell worker ran.
    static bool visGroupsDeferred;
    // The wgpu renderer mode: the helper said that the land of the session is loaded
    // (DistantLandReady::Loaded).
    static bool helperLandLoaded;
    // The land of the session is loaded, so that USE_DISTANT_LAND may go on: on wgpu after
    // the helper's message.
    static bool isLoadedForSession();

    static RGBVECTOR atmOutscatter, atmInscatter;
    static D3DXVECTOR4 atmSkylightScatter;

    static bool loadVisGroupsClient(HANDLE h);

    static void resolveDynamicVisGroups();
    // A scan of the vis groups is due: the player's cell changed, or the last scan deferred
    // the unique-object groups and the cell worker has stopped since.
    static bool isVisGroupScanDue(void* playerCell);
    static bool isVisGroupShown(const DynamicVisGroup& vis);
    // A line in the log for the time of a scan of the vis groups and the stalls of the cell
    // worker in it.
    static void logWorkerStalls(size_t groups, long long scanCounts);

    static void setScattering(const RGBVECTOR& out, const RGBVECTOR& in);

    // The dry spaces that a mod reports: water volumes are not drawn inside them.
    static void setWaterMasks(const float* corners, unsigned int triangles);
};
