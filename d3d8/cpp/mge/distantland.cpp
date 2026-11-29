
#include "proxydx/d3d8header.h"
#include "mgedinput.h"
#include "configuration.h"
#include "distantland.h"
#include "camerarelative.h"
#include "distantshader.h"
#include "postshaders.h"
#include "mwbridge.h"
#include "statusoverlay.h"
#include "support/log.h"

#include <algorithm>
#include <cmath>
#include <cstring>

using std::string;
using std::unordered_map;

namespace DistantLoaders {
}

namespace {
}

// setScattering - Set scattering coefficients for atmospheric scattering shader
void DistantLand::setScattering(const RGBVECTOR& out, const RGBVECTOR& in) {
    atmOutscatter = out;
    atmInscatter = in;
}

// resolveDynamicVisGroups - Resolve pointers to game objects on load/reload
void DistantLand::resolveDynamicVisGroups() {
    auto mwBridge = MWBridge::get();
    const DynamicVisGroup *lastDVG = nullptr;

    for (auto& vis : dynamicVisGroups) {
        // Clear previous pointer
        vis.gameObject = nullptr;

        // Re-use previous result if the id matches
        if (lastDVG && vis.id == lastDVG->id) {
            vis.gameObject = lastDVG->gameObject;
            continue;
        }
        else {
            lastDVG = &vis;
        }

        // Resolve IDs to pointers
        switch (vis.source) {
        case DynamicVisGroup::DataSource::Journal:
            vis.gameObject = mwBridge->getDialogue(vis.id.c_str());
            break;
        case DynamicVisGroup::DataSource::Global:
            vis.gameObject = mwBridge->getGlobalVar(vis.id.c_str());
            break;
        case DynamicVisGroup::DataSource::UniqueObject:
            // The object record, which lives until the game exits. Its reference is found
            // again at each scan (isVisGroupShown).
            vis.gameObject = mwBridge->findObjectById(vis.id.c_str());
            break;
        }
    }

    // Ensure reloading into the same cell still triggers updates
    lastDistantVisCell = nullptr;
}

// isVisGroupScanDue - A scan of the vis groups is due: the player's cell changed, or the last
// scan deferred the unique-object groups and the cell worker has stopped since.
bool DistantLand::isVisGroupScanDue(void* playerCell) {
    if (playerCell != lastDistantVisCell) {
        return true;
    }
    return visGroupsDeferred && !MWBridge::get()->isCellWorkerRunning();
}

// isVisGroupShown - Whether the game data shows a resolved vis group now
bool DistantLand::isVisGroupShown(const DynamicVisGroup& vis) {
    auto mwBridge = MWBridge::get();

    // The switch below has no default case; an unrecognised DataSource
    // would otherwise leave this undefined before the range test.
    int value = 0;

    switch (vis.source) {
    case DynamicVisGroup::DataSource::Journal:
        value = mwBridge->getJournalIndex(vis.gameObject);
        break;
    case DynamicVisGroup::DataSource::Global:
        value = int(mwBridge->getGlobalVarValue(vis.gameObject));
        break;
    case DynamicVisGroup::DataSource::UniqueObject: {
        // The reference is found again at each scan and not kept: the cell worker frees a
        // temporary reference when it unloads its cell. With no reference in the loaded
        // cells, the group keeps its state. While the cell worker runs, the lookup must stall
        // it, and each stall waits until the worker has added its current reference: the
        // group keeps its state, and the scan runs again when the worker has stopped.
        if (mwBridge->isCellWorkerRunning()) {
            visGroupsDeferred = true;
            return vis.enabled;
        }
        const void* reference = mwBridge->findFirstReferenceById(vis.id.c_str());
        if (!reference) {
            return vis.enabled;
        }
        const int disabledRecordFlag = 0x800;
        const int deletedRecordFlag = 0x20;
        value = (mwBridge->getRecordFlags(reference) & (disabledRecordFlag | deletedRecordFlag)) == 0;
        break;
    }
    }

    // Enable if value is inside any range
    for (const auto& r : vis.ranges) {
        if (r.begin <= value && value < r.end) {
            return true;
        }
    }
    return false;
}

// logWorkerStalls - The time of a scan of the vis groups (in counts of
// QueryPerformanceCounter) and the stalls of the cell worker in it. A scan stalls the
// worker only when it does not run (the unique-object groups wait for that), so a stall
// should wait 0 ms. A line when the scan or the waits take 2 ms or more; a line for each
// scan when MGE_XE_STALL_LOG=1.
void DistantLand::logWorkerStalls(size_t groups, long long scanCounts) {
    static const bool everyScan = [] {
        char value[4] = {};
        return GetEnvironmentVariableA("MGE_XE_STALL_LOG", value, sizeof(value)) == 1 && value[0] == '1';
    }();
    LARGE_INTEGER frequency;
    QueryPerformanceFrequency(&frequency);
    const double scanMs = double(scanCounts) * 1000.0 / double(frequency.QuadPart);
    const auto stalls = MWBridge::takeWorkerStalls();
    if (!everyScan && stalls.totalMs < 2.0 && scanMs < 2.0) {
        return;
    }
    LOG::logline("-- vis groups: %u groups read at a cell change in %.2f ms; %u stalls of the cell worker, %.2f ms waited, the longest %.2f ms%s",
        unsigned(groups), scanMs, stalls.count, stalls.totalMs, stalls.longestMs,
        visGroupsDeferred ? "; the unique objects deferred: the cell worker runs" : "");
}

// requestCapture - Set a function to be called with a screen capture
// Either before the UI is drawn, or after UI and before MGE messages
void DistantLand::requestCapture(std::function<void(IDirect3DSurface9*)> handler, bool captureWithUI) {
    captureScreenHandler = handler;
    captureScreenWithUI = captureWithUI;
}

// ------------------------------------
// DistantLand::RecordedState

DistantLand::RecordedState::RecordedState(const RenderedState& state)
    : RenderedState(state), skinPaletteOffset(0), skinPaletteCount(0) {
    vb->AddRef();
    ib->AddRef();
    if (texture) {
        texture->AddRef();
    }
}

DistantLand::RecordedState::~RecordedState() {
    if (vb) {
        vb->Release();
    }
    if (ib) {
        ib->Release();
    }
    if (texture) {
        texture->Release();
    }
}

DistantLand::RecordedState::RecordedState(RecordedState&& source) noexcept
    : RenderedState(source),
      skinPaletteOffset(source.skinPaletteOffset),
      skinPaletteCount(source.skinPaletteCount) {
    source.vb = nullptr;
    source.ib = nullptr;
    source.texture = nullptr;
}


// ------------------------------------
// RenderTargetSwitcher

