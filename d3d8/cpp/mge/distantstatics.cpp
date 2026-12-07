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

    // Placements and visibility updates carry the 1-based group index as a u16, so a larger
    // count is corrupt. Rejecting it also keeps the allocations below small.
    if (dynamicVisGroupCount > UINT16_MAX) {
        LOG::logline("!! Dynamic visibility group count %lu is out of range", dynamicVisGroupCount);
        return false;
    }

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
            if (rangeCount > std::size(ranges)) {
                LOG::logline("!! Dynamic visibility group %zu has %u ranges, the maximum is 8", nVisGroup, rangeCount);
                return false;
            }
            dvg.ranges.assign(ranges, ranges + rangeCount);
        }

        visData.reset();
    }
    LOG::logline("-- Distant load summary: dynamic_vis.client_group_count=%lu", dynamicVisGroupCount);
    return true;
}
