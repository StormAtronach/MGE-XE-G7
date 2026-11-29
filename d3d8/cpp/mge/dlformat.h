#pragma once

#include "ipc/bridge.h"
#include "dlmath.h"
#include "distantshader.h"
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <string>
#include <type_traits>
#include <vector>

enum StaticType {
    STATIC_AUTO = 0,
    STATIC_NEAR = 1,
    STATIC_FAR = 2,
    STATIC_VERY_FAR = 3,
    STATIC_GRASS = 4,
    STATIC_TREE = 5,
    STATIC_BUILDING = 6
};

struct LandMesh {
    BoundingSphere sphere;
    BoundingBox box;
    DWORD verts;
    DWORD faces;
    ptr32<IDirect3DVertexBuffer9> vbuffer;
    ptr32<IDirect3DIndexBuffer9> ibuffer;
};

#pragma pack(push, 4)
struct HorizonFootprint {
    float maxZ;
    std::uint8_t vertexCount;
    std::uint8_t padding[3];
    float footprintXY[6][2];
};

struct DistantSubset {
    BoundingSphere sphere;
    D3DXVECTOR3 aabbMin, aabbMax;       // corners of the axis-aligned bounding box
    ptr32<IDirect3DTexture9> tex;
    bool hasAlpha, hasUVController;
    // Distant water: 0 = not water, 1 = reflects the sky and the scene, 2 = reflects the sky only,
    // 3 = a dry space in water, which is never drawn. From 4 on the runtime's index of a look.
    std::uint8_t water;
    ptr32<IDirect3DVertexBuffer9> vbuffer;
    ptr32<IDirect3DIndexBuffer9> ibuffer;
    int verts;
    int faces;
    HorizonFootprint horizonFootprint;
    int farFaces;
    int veryFarFaces;
    std::uint64_t geometryBytes;
    std::uint32_t resourceId;
    std::uint32_t resourceFlags;
};

struct DistantStatic {
    unsigned char type;
    BoundingSphere sphere;
    D3DXVECTOR3 aabbMin, aabbMax;       // corners of the axis-aligned bounding box
    DWORD firstSubsetIndex;
    DWORD numSubsets;
};
#pragma pack(pop)

struct UsedDistantStatic {
    DWORD staticRef;
    uint16_t visIndex;
    D3DXVECTOR3 pos;
    float scale;
    D3DXMATRIX transform;
    BoundingSphere sphere;      // post-transform
    BoundingBox box;            // post-transform
};

namespace StaticMeshesBin {
    static constexpr std::uint32_t SerializedHeaderSize = 160;
    static constexpr std::uint32_t SerializedStaticRecordSize = 52;
    static constexpr std::uint32_t SerializedSubsetRecordSize = 168;
    static constexpr std::uint32_t SerializedComponentRecordSize = 16;
    static constexpr std::uint32_t SerializedPaletteRecordSize = 16;
    static constexpr std::uint32_t VertexStride = 20;
    static constexpr std::uint32_t GrassVertexStride = 20;
    // Alpha, UV controller, distant water, distant water that reflects the sky only, a dry
    // space in water.
    static constexpr std::uint32_t KnownFlagsMask = 0x1F;

    struct Vec3 {
        float x;
        float y;
        float z;
    };

    struct BoundingSphere {
        float radius;
        Vec3 center;
    };

    struct Aabb {
        Vec3 min;
        Vec3 max;
    };

    using HorizonFootprint = ::HorizonFootprint;

    struct StaticMeshesFileHeader {
        std::uint8_t magic[8];
        std::uint32_t version;
        std::uint32_t header_size;
        std::uint32_t static_record_size;
        std::uint32_t subset_record_size;
        std::uint32_t vertex_stride;
        std::uint32_t index_element_size;
        std::uint32_t static_count;
        std::uint32_t subset_count;
        std::uint64_t static_table_offset;
        std::uint64_t static_table_size;
        std::uint64_t subset_table_offset;
        std::uint64_t subset_table_size;
        std::uint64_t texture_blob_offset;
        std::uint64_t texture_blob_size;
        std::uint64_t geometry_blob_offset;
        std::uint64_t geometry_blob_size;
        std::uint32_t grass_vertex_stride;
        std::uint32_t reserved;
        std::uint64_t component_table_offset;
        std::uint64_t component_table_size;
        std::uint32_t component_record_size;
        std::uint32_t component_count;
        std::uint64_t palette_table_offset;
        std::uint64_t palette_table_size;
        std::uint32_t palette_record_size;
        std::uint32_t palette_count;
    };

    struct StaticRecord {
        std::uint32_t static_type;
        BoundingSphere sphere;
        Aabb aabb;
        std::uint32_t first_subset_index;
        std::uint32_t subset_count;
    };

    struct SubsetRecord {
        BoundingSphere sphere;
        Aabb aabb;
        std::uint64_t texture_path_offset;
        std::uint64_t vertex_offset;
        std::uint64_t index_offset;
        std::uint32_t vertex_count;
        std::uint32_t triangle_count;
        std::uint32_t flags;
        std::uint32_t texture_path_length;
        HorizonFootprint horizonFootprint;
        std::uint32_t first_component_index;
        std::uint32_t component_count;
        std::uint32_t first_palette_index;
        std::uint32_t palette_count;
        // The look line of a water mesh, NUL terminated in the texture blob; zero for none
        std::uint64_t look_offset;
        std::uint32_t look_length;
        std::uint32_t reserved;
    };

    struct ComponentRecord {
        std::uint32_t first_triangle;
        std::uint32_t triangle_count;
        float radius;
        std::uint8_t classification;
        std::uint8_t reserved[3];
    };

    // One atlas rect in a subset's UV-bound palette, lane order [min_v, max_u, min_u, max_v].
    // Static vertices select an entry by the ordinal in position.w.
    struct PaletteRecord {
        float bound[4];
    };

    static_assert(sizeof(HorizonFootprint) == 56, "Static mesh horizon footprint ABI drifted");
    static_assert(alignof(HorizonFootprint) == 4, "Static mesh horizon footprint alignment drifted");
    static_assert(std::is_standard_layout<HorizonFootprint>::value, "Static mesh horizon footprint must stay POD");
    static_assert(offsetof(HorizonFootprint, maxZ) == 0, "Static mesh horizon footprint maxZ offset drifted");
    static_assert(offsetof(HorizonFootprint, vertexCount) == 4, "Static mesh horizon footprint vertexCount offset drifted");
    static_assert(offsetof(HorizonFootprint, padding) == 5, "Static mesh horizon footprint padding offset drifted");
    static_assert(offsetof(HorizonFootprint, footprintXY) == 8, "Static mesh horizon footprint vertices offset drifted");
    static_assert(sizeof(DistantSubset) == 144, "Distant subset ABI drifted");
    static_assert(offsetof(DistantSubset, horizonFootprint) == 64, "Distant subset horizon footprint offset drifted");
    static_assert(offsetof(DistantSubset, farFaces) == 120, "Distant subset farFaces offset drifted");
    static_assert(offsetof(DistantSubset, veryFarFaces) == 124, "Distant subset veryFarFaces offset drifted");
    static_assert(offsetof(DistantSubset, geometryBytes) == 128, "Distant subset geometryBytes offset drifted");
    static_assert(offsetof(DistantSubset, resourceId) == 136, "Distant subset resourceId offset drifted");
    static_assert(offsetof(DistantSubset, resourceFlags) == 140, "Distant subset resourceFlags offset drifted");
    static_assert(sizeof(Vec3) == 12, "Static mesh vec3 ABI drifted");
    static_assert(sizeof(BoundingSphere) == 16, "Static mesh sphere ABI drifted");
    static_assert(sizeof(Aabb) == 24, "Static mesh AABB ABI drifted");
    static_assert(sizeof(StaticMeshesFileHeader) == SerializedHeaderSize, "Static mesh header ABI drifted");
    static_assert(sizeof(StaticRecord) == SerializedStaticRecordSize, "Static mesh record ABI drifted");
    static_assert(sizeof(SubsetRecord) == SerializedSubsetRecordSize, "Static mesh subset ABI drifted");
    static_assert(sizeof(ComponentRecord) == SerializedComponentRecordSize, "Static mesh component ABI drifted");
    static_assert(sizeof(PaletteRecord) == SerializedPaletteRecordSize, "Static mesh palette ABI drifted");
    static_assert(alignof(PaletteRecord) == 4, "Static mesh palette alignment drifted");
    static_assert(std::is_standard_layout<PaletteRecord>::value, "Static mesh palette must stay POD");
    static_assert(offsetof(PaletteRecord, bound) == 0, "Static mesh palette bound offset drifted");
    static_assert(alignof(StaticMeshesFileHeader) == 8, "Static mesh header alignment drifted");
    static_assert(alignof(StaticRecord) == 4, "Static mesh record alignment drifted");
    static_assert(alignof(SubsetRecord) == 8, "Static mesh subset alignment drifted");
    static_assert(std::is_standard_layout<Vec3>::value, "Static mesh vec3 must stay POD");
    static_assert(std::is_standard_layout<BoundingSphere>::value, "Static mesh sphere must stay POD");
    static_assert(std::is_standard_layout<Aabb>::value, "Static mesh AABB must stay POD");
    static_assert(std::is_standard_layout<StaticMeshesFileHeader>::value, "Static mesh header must stay POD");
    static_assert(std::is_standard_layout<StaticRecord>::value, "Static mesh record must stay POD");
    static_assert(std::is_standard_layout<SubsetRecord>::value, "Static mesh subset must stay POD");
    static_assert(std::is_standard_layout<ComponentRecord>::value, "Static mesh component must stay POD");
    static_assert(offsetof(Vec3, x) == 0, "Static mesh vec3 x offset drifted");
    static_assert(offsetof(Vec3, y) == 4, "Static mesh vec3 y offset drifted");
    static_assert(offsetof(Vec3, z) == 8, "Static mesh vec3 z offset drifted");
    static_assert(offsetof(BoundingSphere, radius) == 0, "Static mesh sphere radius offset drifted");
    static_assert(offsetof(BoundingSphere, center) == 4, "Static mesh sphere center offset drifted");
    static_assert(offsetof(Aabb, min) == 0, "Static mesh AABB min offset drifted");
    static_assert(offsetof(Aabb, max) == 12, "Static mesh AABB max offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, version) == 8, "Static mesh header version offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, header_size) == 12, "Static mesh header size offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, static_record_size) == 16, "Static mesh static_record_size offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, subset_record_size) == 20, "Static mesh subset_record_size offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, vertex_stride) == 24, "Static mesh vertex_stride offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, index_element_size) == 28, "Static mesh index_element_size offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, static_count) == 32, "Static mesh static_count offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, subset_count) == 36, "Static mesh subset_count offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, static_table_offset) == 40, "Static mesh static_table_offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, static_table_size) == 48, "Static mesh static_table_size drifted");
    static_assert(offsetof(StaticMeshesFileHeader, subset_table_offset) == 56, "Static mesh subset_table_offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, subset_table_size) == 64, "Static mesh subset_table_size drifted");
    static_assert(offsetof(StaticMeshesFileHeader, texture_blob_offset) == 72, "Static mesh texture_blob_offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, texture_blob_size) == 80, "Static mesh texture_blob_size drifted");
    static_assert(offsetof(StaticMeshesFileHeader, geometry_blob_offset) == 88, "Static mesh geometry_blob_offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, geometry_blob_size) == 96, "Static mesh geometry_blob_size drifted");
    static_assert(offsetof(StaticMeshesFileHeader, grass_vertex_stride) == 104, "Static mesh grass_vertex_stride offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, reserved) == 108, "Static mesh reserved offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, component_table_offset) == 112, "Static mesh component_table_offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, component_table_size) == 120, "Static mesh component_table_size drifted");
    static_assert(offsetof(StaticMeshesFileHeader, component_record_size) == 128, "Static mesh component_record_size drifted");
    static_assert(offsetof(StaticMeshesFileHeader, component_count) == 132, "Static mesh component_count drifted");
    static_assert(offsetof(StaticMeshesFileHeader, palette_table_offset) == 136, "Static mesh palette_table_offset drifted");
    static_assert(offsetof(StaticMeshesFileHeader, palette_table_size) == 144, "Static mesh palette_table_size drifted");
    static_assert(offsetof(StaticMeshesFileHeader, palette_record_size) == 152, "Static mesh palette_record_size drifted");
    static_assert(offsetof(StaticMeshesFileHeader, palette_count) == 156, "Static mesh palette_count drifted");
    static_assert(offsetof(StaticRecord, static_type) == 0, "Static mesh static_type offset drifted");
    static_assert(offsetof(StaticRecord, sphere) == 4, "Static mesh sphere offset drifted");
    static_assert(offsetof(StaticRecord, aabb) == 20, "Static mesh AABB offset drifted");
    static_assert(offsetof(StaticRecord, first_subset_index) == 44, "Static mesh first_subset_index offset drifted");
    static_assert(offsetof(StaticRecord, subset_count) == 48, "Static mesh subset_count offset drifted");
    static_assert(offsetof(SubsetRecord, sphere) == 0, "Static mesh subset sphere offset drifted");
    static_assert(offsetof(SubsetRecord, aabb) == 16, "Static mesh subset AABB offset drifted");
    static_assert(offsetof(SubsetRecord, texture_path_offset) == 40, "Static mesh subset texture_path_offset drifted");
    static_assert(offsetof(SubsetRecord, vertex_offset) == 48, "Static mesh subset vertex_offset drifted");
    static_assert(offsetof(SubsetRecord, index_offset) == 56, "Static mesh subset index_offset drifted");
    static_assert(offsetof(SubsetRecord, vertex_count) == 64, "Static mesh subset vertex_count drifted");
    static_assert(offsetof(SubsetRecord, triangle_count) == 68, "Static mesh subset triangle_count drifted");
    static_assert(offsetof(SubsetRecord, flags) == 72, "Static mesh subset flags drifted");
    static_assert(offsetof(SubsetRecord, texture_path_length) == 76, "Static mesh subset texture_path_length drifted");
    static_assert(offsetof(SubsetRecord, horizonFootprint) == 80, "Static mesh subset horizonFootprint drifted");
    static_assert(offsetof(SubsetRecord, first_component_index) == 136, "Static mesh subset first_component_index drifted");
    static_assert(offsetof(SubsetRecord, component_count) == 140, "Static mesh subset component_count drifted");
    static_assert(offsetof(SubsetRecord, first_palette_index) == 144, "Static mesh subset first_palette_index drifted");
    static_assert(offsetof(SubsetRecord, palette_count) == 148, "Static mesh subset palette_count drifted");
    static_assert(offsetof(SubsetRecord, look_offset) == 152, "Static mesh subset look_offset drifted");
    static_assert(offsetof(SubsetRecord, look_length) == 160, "Static mesh subset look_length drifted");
    static_assert(offsetof(SubsetRecord, reserved) == 164, "Static mesh subset reserved drifted");
    static_assert(offsetof(ComponentRecord, first_triangle) == 0, "Static mesh component first_triangle drifted");
    static_assert(offsetof(ComponentRecord, triangle_count) == 4, "Static mesh component triangle_count drifted");
    static_assert(offsetof(ComponentRecord, radius) == 8, "Static mesh component radius drifted");
    static_assert(offsetof(ComponentRecord, classification) == 12, "Static mesh component classification drifted");
    static_assert(offsetof(ComponentRecord, reserved) == 13, "Static mesh component reserved drifted");
    static_assert(VertexStride == SIZEOFSTATICVERT, "Static mesh vertex stride must match SIZEOFSTATICVERT");
    static_assert(GrassVertexStride == SIZEOFGRASSVERT, "Static mesh grass vertex stride must match SIZEOFGRASSVERT");

    enum class HeaderValidation {
        Ok,
        InvalidMagic,
        UnsupportedVersion,
        InvalidHeaderSize,
        InvalidStaticRecordSize,
        InvalidSubsetRecordSize,
        InvalidComponentRecordSize,
        InvalidPaletteRecordSize,
        UnsupportedVertexStride,
        UnsupportedGrassVertexStride,
        InvalidReservedField,
        UnsupportedIndexElementSize,
        InvalidStaticTable,
        InvalidSubsetTable,
        InvalidComponentTable,
        InvalidPaletteTable,
        InvalidSectionLayout,
        InvalidGeometryBlob
    };
}

namespace TerrainBin {
    static constexpr std::uint32_t SerializedHeaderSize = 116;
    static constexpr std::uint32_t VertexStride = 20;
    static constexpr std::uint32_t FileIndexFormatU32 = 1;

    struct TerrainVertex {
        D3DXVECTOR3 position;
        std::uint8_t normal[4];
        DWORD color;
    };

    struct TerrainFileHeader {
        std::uint8_t magic[8];
        std::uint32_t version;
        float cellSize;
        float patchSize;
        std::int32_t originCell[2];
        std::uint32_t cellSizeXY[2];
        float worldOrigin[2];
        float worldSize[2];
        std::uint32_t atlasSize;
        std::uint32_t logicalTileSize;
        std::uint32_t gutterSize;
        std::uint32_t physicalTileSize;
        std::uint32_t tilesPerRow;
        std::uint32_t atlasMaxLod;
        std::uint32_t materialSizeXY[2];
        std::uint32_t patternCount;
        std::uint32_t patternTileSize;
        std::uint32_t patternGutterSize;
        std::uint32_t patternPhysicalSize;
        std::uint32_t patternsPerRow;
        std::uint32_t vertexStride;
        std::uint32_t fileIndexFormat;
        std::uint32_t meshCount;
    };

    struct TerrainMeshHeader {
        float sphereRadius;
        D3DXVECTOR3 sphereCenter;
        D3DXVECTOR3 boxMin;
        D3DXVECTOR3 boxMax;
        std::uint32_t vertexCount;
        std::uint32_t triangleCount;
    };

    struct TerrainMeshLayout {
        TerrainMeshHeader header;
        std::uint64_t vertexDataOffset;
        std::uint64_t vertexDataBytes;
        std::uint64_t indexDataOffset;
        std::uint64_t indexDataBytes;
    };

    static_assert(sizeof(TerrainVertex) == VertexStride, "Terrain vertex ABI drifted");
    static_assert(sizeof(TerrainFileHeader) == SerializedHeaderSize, "Terrain header ABI drifted");
    static_assert(sizeof(TerrainMeshHeader) == 48, "Terrain mesh header ABI drifted");

    class Reader {
        const std::uint8_t* begin;
        const std::uint8_t* cursor;
        const std::uint8_t* end;

    public:
        Reader(const void* data, std::size_t size)
            : begin(static_cast<const std::uint8_t*>(data)),
              cursor(begin),
              end(begin + size) {
        }

        std::size_t offset() const {
            return static_cast<std::size_t>(cursor - begin);
        }

        std::size_t remaining() const {
            return static_cast<std::size_t>(end - cursor);
        }

        bool readBytes(void* dest, std::size_t size) {
            if (remaining() < size) {
                return false;
            }

            std::memcpy(dest, cursor, size);
            cursor += size;
            return true;
        }

        bool skip(std::size_t size) {
            if (remaining() < size) {
                return false;
            }

            cursor += size;
            return true;
        }

        bool readU32(std::uint32_t& value) {
            std::uint8_t raw[4];
            if (!readBytes(raw, sizeof(raw))) {
                return false;
            }

            value = static_cast<std::uint32_t>(raw[0])
                | (static_cast<std::uint32_t>(raw[1]) << 8)
                | (static_cast<std::uint32_t>(raw[2]) << 16)
                | (static_cast<std::uint32_t>(raw[3]) << 24);
            return true;
        }

        bool readI32(std::int32_t& value) {
            std::uint32_t raw = 0;
            if (!readU32(raw)) {
                return false;
            }

            value = static_cast<std::int32_t>(raw);
            return true;
        }

        bool readF32(float& value) {
            std::uint32_t raw = 0;
            if (!readU32(raw)) {
                return false;
            }

            std::memcpy(&value, &raw, sizeof(value));
            return true;
        }

        bool readVec3(D3DXVECTOR3& value) {
            return readF32(value.x) && readF32(value.y) && readF32(value.z);
        }
    };

    enum class HeaderValidation {
        Ok,
        InvalidMagic,
        UnsupportedVersion,
        InvalidCellSize,
        InvalidPatchSize,
        InvalidRegionDimensions,
        InvalidWorldOrigin,
        InvalidWorldSize,
        InvalidAtlasLayout,
        InvalidMaterialLayout,
        InvalidPatternLayout,
        UnsupportedVertexStride,
        UnsupportedIndexFormat
    };

    inline bool ReadTerrainFileHeader(Reader& reader, TerrainFileHeader& header) {
        return reader.readBytes(header.magic, sizeof(header.magic))
            && reader.readU32(header.version)
            && reader.readF32(header.cellSize)
            && reader.readF32(header.patchSize)
            && reader.readI32(header.originCell[0])
            && reader.readI32(header.originCell[1])
            && reader.readU32(header.cellSizeXY[0])
            && reader.readU32(header.cellSizeXY[1])
            && reader.readF32(header.worldOrigin[0])
            && reader.readF32(header.worldOrigin[1])
            && reader.readF32(header.worldSize[0])
            && reader.readF32(header.worldSize[1])
            && reader.readU32(header.atlasSize)
            && reader.readU32(header.logicalTileSize)
            && reader.readU32(header.gutterSize)
            && reader.readU32(header.physicalTileSize)
            && reader.readU32(header.tilesPerRow)
            && reader.readU32(header.atlasMaxLod)
            && reader.readU32(header.materialSizeXY[0])
            && reader.readU32(header.materialSizeXY[1])
            && reader.readU32(header.patternCount)
            && reader.readU32(header.patternTileSize)
            && reader.readU32(header.patternGutterSize)
            && reader.readU32(header.patternPhysicalSize)
            && reader.readU32(header.patternsPerRow)
            && reader.readU32(header.vertexStride)
            && reader.readU32(header.fileIndexFormat)
            && reader.readU32(header.meshCount);
    }

    inline bool ReadTerrainMeshHeader(Reader& reader, TerrainMeshHeader& header) {
        return reader.readF32(header.sphereRadius)
            && reader.readVec3(header.sphereCenter)
            && reader.readVec3(header.boxMin)
            && reader.readVec3(header.boxMax)
            && reader.readU32(header.vertexCount)
            && reader.readU32(header.triangleCount);
    }

    inline bool ReadTerrainMeshLayout(Reader& reader, TerrainMeshLayout& layout) {
        if (!ReadTerrainMeshHeader(reader, layout.header)) {
            return false;
        }
        if (!TryGetVertexDataBytes(layout.header.vertexCount, layout.vertexDataBytes)
            || !TryGetIndexDataBytes(layout.header.vertexCount, layout.header.triangleCount, layout.indexDataBytes)) {
            return false;
        }

        if (layout.vertexDataBytes > static_cast<std::uint64_t>(std::numeric_limits<std::size_t>::max())
            || layout.indexDataBytes > static_cast<std::uint64_t>(std::numeric_limits<std::size_t>::max())) {
            return false;
        }

        layout.vertexDataOffset = static_cast<std::uint64_t>(reader.offset());
        if (!reader.skip(static_cast<std::size_t>(layout.vertexDataBytes))) {
            return false;
        }

        layout.indexDataOffset = static_cast<std::uint64_t>(reader.offset());
        return reader.skip(static_cast<std::size_t>(layout.indexDataBytes));
    }

    inline bool ReadTerrainFileLayouts(Reader& reader, const TerrainFileHeader& header, std::vector<TerrainMeshLayout>& layouts) {
        layouts.clear();
        if (header.meshCount > reader.remaining() / sizeof(TerrainMeshHeader)) {
            return false;
        }
        layouts.reserve(header.meshCount);
        for (std::uint32_t i = 0; i < header.meshCount; ++i) {
            TerrainMeshLayout layout = {};
            if (!ReadTerrainMeshLayout(reader, layout)) {
                return false;
            }
            layouts.push_back(layout);
        }
        return true;
    }
}
