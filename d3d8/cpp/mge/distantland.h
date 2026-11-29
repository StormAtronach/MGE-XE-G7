#pragma once

#include "visibleset.h"
#include "ffeshader.h"
#include "mwbridge.h"
#include "specificrender.h"
#include "ipc/client.h"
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

    struct RecordedState : RenderedState {
        std::uint32_t skinPaletteOffset;
        std::uint32_t skinPaletteCount;

        RecordedState(const RenderedState&);
        ~RecordedState();
        RecordedState(const RecordedState&) = delete;
        RecordedState(RecordedState&&) noexcept;
    };

    struct ObservedPointLight {
        DWORD id;
        D3DVECTOR position;
        D3DCOLORVALUE diffuse;
        D3DVECTOR falloff;
    };

    static constexpr float kDistantZBias = 5e-6f;

    // Distant-land initialization lifecycle, replacing the old single `ready` bool.
    enum class InitState {
        Uninitialized,         // no resources created
        DeviceResourcesReady,  // owns D3D resources (shaders/RTs/decls); geometry not yet uploaded
        RenderReady,           // geometry uploaded; fully renderable (old `ready == true`)
        FailedDisabled,        // init failed; partial resources have been torn down
    };
    static InitState state;

    // True once distant land is fully initialized and the render path may run (old `ready`).
    static bool canRenderDistantLand() { return state == InitState::RenderReady; }

    // Frame-budgeted upload pump. The heavy terrain/statics/grass upload is armed at createScene and
    // ticked across idle menu/load frames from Present, instead of blocking in one synchronous call.
    enum class UploadPhase : uint8_t {
        None,             // pump idle / not armed
        HostWait,         // 64-bit host launched, waiting for its RPC loop to come up
        OutputWait,       // polling the host until distant-land generation/output resolves
        IpcSetup,         // allocate the long-lived shared vectors
        Landscape,        // single-slice terrain upload; leaves InitLandscape in flight
        Statics,          // resumable distant-statics upload (the dominant phase)
        Grass,            // single-slice grass setup, overlapping the host's statics build
        StaticsHostWait,  // collect InitDistantStatics and free its staging vectors
        ResidencyFullDrain,  // fitting/fallback session: ordered merged upload before rendering
        ResidencyBootstrap,  // capped session only: drain the nearest merged ring before rendering
        Done,             // all phases uploaded
    };

    static IDirect3DDevice9* device;
    static ID3DXEffect* effect;

    static std::vector<DynamicVisGroup> dynamicVisGroups;
    static void* lastDistantVisCell;
    // The last scan kept the state of the unique-object groups because the cell worker ran.
    static bool visGroupsDeferred;
    static bool isDistantLandLoaded;
    // The wgpu renderer mode: the helper said that the land of the session is loaded
    // (DistantLandReady::Loaded). isDistantLandLoaded stays for the objects of Direct3D 9.
    static bool helperLandLoaded;
    // The land of the session is loaded, so that USE_DISTANT_LAND may go on: on wgpu after
    // the helper's message, on Direct3D 9 after its own load.
    static bool isLoadedForSession();
    static bool staticsUploaded;

    static RGBVECTOR atmOutscatter, atmInscatter;
    static D3DXVECTOR4 atmSkylightScatter;

    static std::function<void(IDirect3DSurface9*)> captureScreenHandler;
    static bool captureScreenWithUI;

    enum class NativeDepthMode {
        Replace,
        MergeNearest
    };
    enum class NativeDepthBackend {
        None,
        IntzMainDsv,
        DxvkMsaaResolve
    };

    static bool initLandscapeClient();
    static bool loadVisGroupsClient(HANDLE h);
    static bool reloadShaders();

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
    static bool cameraInDrySpace;

    static void renderShadowDebug();

    static void requestCapture(std::function<void(IDirect3DSurface9*)> handler, bool captureWithUI);
};

