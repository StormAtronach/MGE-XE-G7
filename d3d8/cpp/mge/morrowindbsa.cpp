
#include "morrowindbsa.h"
#include "bc7format.h"

#include <cctype>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <unordered_map>
#include <memory>
#include <string>



namespace BSA {

using std::unordered_map;

struct CacheEntry {
    HANDLE file;
    DWORD position;
    DWORD size;
};

struct EntryData {
    std::unique_ptr<char[]> data;
    unsigned int size;
};

struct BC7DDSInfo {
    unsigned int width;
    unsigned int height;
    unsigned int mipLevels;
};
}
