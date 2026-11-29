#include "proxydx/d3d8header.h"
#include "support/log.h"
#include "configuration.h"
#include "distantland.h"
#include "waterlook.h"
#include "dlformat.h"
#include "dlmapping.h"
#include "morrowindbsa.h"
#include "mgeversion.h"
#include "ipc/dlshare.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <condition_variable>
#include <cstdint>
#include <cstdio>
#include <deque>
#include <limits>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <unordered_map>
#include <vector>

using std::vector;

namespace {
    struct IndexCopySpan {
        std::uint32_t sourceOffset;
        std::uint32_t byteCount;
    };

    enum class StaticResourceState : std::uint8_t {
        Unloaded,
        IoQueued,
        ReadyForGpu,
        CommitPending,
        Resident,
        EvictQueued,
        RemovalInFlight,
        Unavailable,
    };

    struct StaticResource {
        IDirect3DVertexBuffer9* vb;
        IDirect3DIndexBuffer9* ib;
        IDirect3DTexture9* tex;
        std::uint32_t resourceId = 0;
        std::uint32_t shardId = 0;
        std::uint64_t vertexOffset = 0;
        std::uint64_t indexOffset = 0;
        std::uint32_t vertexBytes = 0;
        std::uint32_t indexBytes = 0;
        bool merged = false;
        bool streamed = false;   // published without buffers; admission owns its lifetime
        bool readmitRequested = false;
        StaticResourceState state = StaticResourceState::Resident;
        std::uint32_t planEpoch = 0;
        std::vector<IndexCopySpan> indexCopyPlan;
        std::vector<D3DXVECTOR4> palette;

        StaticResource(IDirect3DVertexBuffer9* _vb, IDirect3DIndexBuffer9* _ib, IDirect3DTexture9* _tex)
            : vb(_vb), ib(_ib), tex(_tex) {}
    };

    // Bounded background reader for capped admission. Owns nothing D3D: it produces already
    // reordered vertex/index bytes in heap buffers that the main thread uploads from.
    //
    // The startup loader's memory-mapped shard views are deliberately not reused here. Retaining
    // 128 geometry windows would exhaust the 32-bit address space, so this worker keeps a small
    // handle cache and issues positional ReadFile calls instead.
    class ResidencyIoWorker {
    public:
        struct Request {
            std::uint32_t resourceId = 0;
            std::uint32_t planEpoch = 0;
            std::uint32_t shardId = 0;
            std::uint64_t vertexOffset = 0;
            std::uint64_t indexOffset = 0;
            std::uint32_t vertexBytes = 0;
            std::uint32_t indexBytes = 0;
            std::vector<IndexCopySpan> indexCopyPlan;
        };

        struct Result {
            std::uint32_t resourceId = 0;
            std::uint32_t planEpoch = 0;
            bool ok = false;
            std::vector<std::uint8_t> vertexData;
            std::vector<std::uint8_t> indexData;
        };

        ~ResidencyIoWorker() { stop(); }

    private:

        struct CachedHandle {
            std::uint32_t shardId = 0;
            HANDLE handle = INVALID_HANDLE_VALUE;
        };

        std::thread thread;
        std::mutex mutex;
        std::condition_variable wake;
        std::deque<Request> pending;
        std::deque<Result> ready;
        std::vector<std::uint8_t> scratch;
        std::array<CachedHandle, 4> handleCache = {};
        std::size_t handleCursor = 0;
        std::uint64_t readyBytes = 0;
        bool stopping = false;
        bool working = false;
    };

    struct FullDrainState {
        bool active = false;
        std::size_t cursor = 0;
        std::uint32_t shardId = std::numeric_limits<std::uint32_t>::max();
        std::unique_ptr<ReadOnlyMappedFile> mapping;
        std::vector<std::uint8_t> indexScratch;

        void reset() {
            active = false;
            cursor = 0;
            shardId = std::numeric_limits<std::uint32_t>::max();
            mapping.reset();
            indexScratch.clear();
        }
    };
}

bool DistantLand::loadVisGroupsClient(HANDLE h) {
    DistantLoadInstrumentation::ScopedLoadTimer timer("dynamic_vis.read_client");

    // Load dynamic vis groups
    DWORD dynamicVisGroupCount = 0;
    if (!DistantLoadInstrumentation::ReadExact(h, &dynamicVisGroupCount, sizeof(dynamicVisGroupCount), "dynamic_vis.group_count_client")) {
        return false;
    }
    dynamicVisGroups.clear();

    if (dynamicVisGroupCount > 0) {
        const size_t visGroupRecordSize = 130;
        size_t visDataSize = visGroupRecordSize * dynamicVisGroupCount;
        auto visData = std::make_unique<char[]>(visDataSize);
        if (!DistantLoadInstrumentation::ReadExact(h, visData.get(), visDataSize, "dynamic_vis.group_records_client")) {
            return false;
        }
        membuf_reader visReader(visData.get());

        // VisGroup indexes use a 1-based index, group 0 is reserved for testing
        dynamicVisGroups.resize(dynamicVisGroupCount + 1);

        for (size_t nVisGroup = 1; nVisGroup <= dynamicVisGroupCount; ++nVisGroup) {
            DynamicVisGroup& dvg = dynamicVisGroups[nVisGroup];
            visReader.read(&dvg.source, 1);
            dvg.enabled = true;
            dvg.gameObject = nullptr;

            // The 64-byte field is only NUL-terminated when the name is shorter than
            // the field, so bound the assignment instead of reading past the buffer.
            char id[64];
            visReader.read(&id, sizeof(id));
            dvg.id.assign(id, std::find(std::begin(id), std::end(id), '\0'));

            uint8_t rangeCount;
            visReader.read(&rangeCount, sizeof(rangeCount));

            DynamicVisGroup::Range ranges[8];
            visReader.read(&ranges, sizeof(ranges));
            dvg.ranges.assign(ranges, ranges + rangeCount);
        }

        visData.reset();
    }
    LOG::logline("-- Distant load summary: dynamic_vis.client_group_count=%lu", dynamicVisGroupCount);
    return true;
}

// Arm the frame-budgeted upload pump at startup (createScene), before the menu.
namespace DistantLoaders {
}

//-----------------------------------------------------------------------------
// Merged-static residency runtime.
//
// The client is the sole byte-ledger authority: the host tracks spatial priority and committed
// resident state, but never a byte total or an admission reservation. Every D3D call below runs
// on Morrowind's main thread; the reader thread only produces bytes.

namespace {
}   // namespace

namespace DistantLoaders {
}   // namespace DistantLoaders
