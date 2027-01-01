#pragma once

namespace MWTextureLoader {

// Extends NiDDSReader to decode BC7 (DX10 extended header) DDS textures, through two overrides of
// MWSE. A BC7 texture is accepted only while the wgpu renderer is in use.
void claimDDSReader();

} // namespace MWTextureLoader
