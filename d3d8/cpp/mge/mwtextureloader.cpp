#include "mge/mwtextureloader.h"
#include "mge/mwpatches.h"
#include "mge/bc7format.h"
#include "mge/configuration.h"
#include "mge/session.h"
#include "support/log.h"
#include "tes3/nitypes.h"

#include <cstddef>
#include <cstring>


namespace MWTextureLoader {

using MWPatches::VirtualMemWriteAccessor;
using MWPatches::write_byte;
using MWPatches::write_ptr;

static bool bc7TextureSupported = false;
// True when patchLoadTexture2D is installed: it makes the Direct3D 9 texture of a BC7 texture.
static bool loadTexturePatched = false;

//-----------------------------------------------------------------------------

struct DDSHeaderDX10 {
    unsigned int dxgiFormat;
    unsigned int resourceDimension;
    unsigned int miscFlag;
    unsigned int arraySize;
    unsigned int miscFlags2;
};
static_assert(sizeof(DDSHeaderDX10) == 0x14);

using DDSReaderReadFile = NI::PixelData* (__thiscall*)(NI::DDSReader*, NI::File*, NI::PixelData*);
using DDSReaderDecodeHeader = bool (__thiscall*)(NI::DDSReader*, NI::File*, unsigned int*, unsigned int*, NI::PixelFormat*, bool*);

static const auto niDDSReaderReadFile = reinterpret_cast<DDSReaderReadFile>(0x708050);
static const auto niDDSReaderDecodeHeader = reinterpret_cast<DDSReaderDecodeHeader>(0x707C10);

static bool readExact(NI::File* file, void* data, unsigned int length) {
    return file->vtbl->read(file, data, length) == length;
}

static bool __fastcall patchDDSReaderDecodeHeader(
    NI::DDSReader* reader,
    void*,
    NI::File* file,
    unsigned int* outWidth,
    unsigned int* outHeight,
    NI::PixelFormat* outPixelFormat,
    bool* outMipmap)
{
    const unsigned int startPosition = file->position;
    if (niDDSReaderDecodeHeader(reader, file, outWidth, outHeight, outPixelFormat, outMipmap)) {
        // Compressed channel masks are unused, so reserve the first one exclusively for our tag.
        if (reader->pixelFormat.format >= 6 && reader->pixelFormat.format <= 8) {
            reader->pixelFormat.channelMasks[0] = 0;
            outPixelFormat->channelMasks[0] = 0;
        }
        return true;
    }

    // An unknown DDS FourCC is the only original failure at this exact cursor position.
    if (file->position != startPosition + 88) {
        return false;
    }

    constexpr unsigned int ddsFourCCDX10 = MAKEFOURCC('D', 'X', '1', '0');
    constexpr unsigned int dxgiFormatBC7Unorm = 98;
    constexpr unsigned int dxgiFormatBC7UnormSrgb = 99;
    constexpr unsigned int d3d10ResourceDimensionTexture2D = 3;
    constexpr unsigned int d3d11ResourceMiscTextureCube = 0x4;
    constexpr unsigned int ddsCapsComplex = 0x8;
    constexpr unsigned int ddsCapsMipmap = 0x400000;
    constexpr int seekCurrent = 1;

    unsigned int fourCC;
    file->vtbl->seek(file, -4, seekCurrent);
    if (!readExact(file, &fourCC, sizeof(fourCC)) || fourCC != ddsFourCCDX10) {
        return false;
    }

    unsigned int mipMapCount;
    file->vtbl->seek(file, -60, seekCurrent);
    if (!readExact(file, &mipMapCount, sizeof(mipMapCount))) {
        return false;
    }

    unsigned int caps;
    unsigned int caps2;
    file->vtbl->seek(file, 76, seekCurrent);
    if (!readExact(file, &caps, sizeof(caps))
        || (caps & 0x102) != 0
        || !readExact(file, &caps2, sizeof(caps2))
        || (caps2 & 0x200) != 0)
    {
        return false;
    }

    DDSHeaderDX10 dx10;
    file->vtbl->seek(file, 12, seekCurrent);
    if (!readExact(file, &dx10, sizeof(dx10))
        || (dx10.dxgiFormat != dxgiFormatBC7Unorm && dx10.dxgiFormat != dxgiFormatBC7UnormSrgb)
        || dx10.resourceDimension != d3d10ResourceDimensionTexture2D
        || dx10.arraySize != 1
        || (dx10.miscFlag & d3d11ResourceMiscTextureCube) != 0)
    {
        return false;
    }

    // The wgpu renderer takes BC7 while it is in use. On Direct3D 9 the texture-create patch
    // must be installed and the runtime must support the format: else the engine would make
    // a DXT5 texture of BC7 blocks.
    if (!Session::wgpu() && !(loadTexturePatched && bc7TextureSupported)) {
        LOG::logline("BC7 DDS texture rejected: the active D3D9 runtime does not support MGE XE's BC7 format.");
        return false;
    }

    const auto niPixelFormatCtor = reinterpret_cast<void (__thiscall*)(NI::PixelFormat*, int)>(0x6EDA40);
    niPixelFormatCtor(&reader->pixelFormat, 8);
    reader->pixelFormat.channelMasks[0] = static_cast<unsigned int>(MGE_D3DFMT_BC7);

    *outWidth = reader->height;
    *outHeight = reader->width;
    *outPixelFormat = reader->pixelFormat;

    if ((caps & ddsCapsComplex) != 0 && (caps & ddsCapsMipmap) != 0 && mipMapCount != 1) {
        *outMipmap = true;
        reader->mipMapLevels = mipMapCount;
    } else {
        *outMipmap = false;
        reader->mipMapLevels = 1;
    }
    return true;
}

static NI::PixelData* __fastcall patchDDSReaderReadFile(
    NI::DDSReader* reader,
    void*,
    NI::File* file,
    NI::PixelData* pixelData)
{
    NI::PixelData* result = niDDSReaderReadFile(reader, file, pixelData);
    if (result && reader->pixelFormat.format >= 6 && reader->pixelFormat.format <= 8) {
        // ReadFile can reuse PixelData when only this tag differs, so refresh it after every read.
        result->pixelFormat.channelMasks[0] = reader->pixelFormat.channelMasks[0];
    }
    return result;
}

void patchDDSReader() {
    // NI::DDSReader is reached only through these two adjacent .rdata vtable slots.
    constexpr DWORD readFileSlot = 0x751328;
    constexpr DWORD decodeHeaderSlot = 0x75132C;
    VirtualMemWriteAccessor vw4(reinterpret_cast<void*>(readFileSlot), 2 * sizeof(void*), PAGE_READWRITE);
    write_ptr(readFileSlot, reinterpret_cast<void*>(patchDDSReaderReadFile));
    write_ptr(decodeHeaderSlot, reinterpret_cast<void*>(patchDDSReaderDecodeHeader));
}

} // namespace MWTextureLoader
