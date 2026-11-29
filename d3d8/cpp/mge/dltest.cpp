#include "dlformat.h"
#include <cassert>
#include <vector>
#include <cstring>
#include <iostream>

namespace TerrainBin {
    namespace Test {
        void push_u32(std::vector<std::uint8_t>& bytes, std::uint32_t value) {
            bytes.push_back(static_cast<std::uint8_t>(value & 0xFF));
            bytes.push_back(static_cast<std::uint8_t>((value >> 8) & 0xFF));
            bytes.push_back(static_cast<std::uint8_t>((value >> 16) & 0xFF));
            bytes.push_back(static_cast<std::uint8_t>((value >> 24) & 0xFF));
        }

        void push_u16(std::vector<std::uint8_t>& bytes, std::uint16_t value) {
            bytes.push_back(static_cast<std::uint8_t>(value & 0xFF));
            bytes.push_back(static_cast<std::uint8_t>((value >> 8) & 0xFF));
        }

        void push_i32(std::vector<std::uint8_t>& bytes, std::int32_t value) {
            push_u32(bytes, static_cast<std::uint32_t>(value));
        }

        void push_f32(std::vector<std::uint8_t>& bytes, float value) {
            std::uint32_t raw;
            std::memcpy(&raw, &value, sizeof(value));
            push_u32(bytes, raw);
        }

        void push_vec3(std::vector<std::uint8_t>& bytes, float x, float y, float z) {
            push_f32(bytes, x);
            push_f32(bytes, y);
            push_f32(bytes, z);
        }
    }
}

namespace StaticMeshesBin {
    namespace Test {
        const std::uint64_t kFileSize = 756;   // geometry_blob_offset + geometry_blob_size
    }
}

// Optional: a simple entry point if we want to run this as a standalone tool
// int main() {
//     TerrainBin::Test::run_minimal_fixture_test();
//     StaticMeshesBin::Test::run_header_validation_test();
//     StaticMeshesBin::Test::run_stride_selection_test();
//     return 0;
// }
