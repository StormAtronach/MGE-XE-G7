#pragma once

#include "support/winheader.h"
#include "support/log.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>

class ReadOnlyMappedFile {
public:
    explicit ReadOnlyMappedFile(std::uint64_t defaultWindowBytes = 64ull * 1024ull * 1024ull)
        : defaultWindowBytes(defaultWindowBytes == 0 ? 1 : defaultWindowBytes) {
    }

    ~ReadOnlyMappedFile() {
        reset();
    }

    ReadOnlyMappedFile(const ReadOnlyMappedFile&) = delete;
    ReadOnlyMappedFile& operator=(const ReadOnlyMappedFile&) = delete;
    ReadOnlyMappedFile(ReadOnlyMappedFile&&) = delete;
    ReadOnlyMappedFile& operator=(ReadOnlyMappedFile&&) = delete;

    void reset() {
        prefixView.reset();
        slidingView.reset();

        if (mappingHandle) {
            CloseHandle(mappingHandle);
            mappingHandle = nullptr;
        }

        fileSize = 0;
        allocationGranularity = 0;
        persistentPrefixBytes = 0;
        lastErrorCode = ERROR_SUCCESS;
    }

    std::uint64_t size() const {
        return fileSize;
    }

private:
    struct View {
        const std::uint8_t* data = nullptr;
        std::uint64_t offset = 0;
        std::size_t size = 0;

        void reset() {
            if (data) {
                UnmapViewOfFile(data);
                data = nullptr;
            }

            offset = 0;
            size = 0;
        }
    };

    HANDLE mappingHandle = nullptr;
    std::uint64_t fileSize = 0;
    std::uint64_t defaultWindowBytes = 0;
    DWORD allocationGranularity = 0;
    std::uint64_t persistentPrefixBytes = 0;
    DWORD lastErrorCode = ERROR_SUCCESS;
    View prefixView;
    View slidingView;
};

namespace MappedFileUtil {
}
