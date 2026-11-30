#pragma once

namespace MWTextureLoader {

// Extends NiDDSReader to decode BC7 (DX10 extended header) DDS textures: the reader's two
// vtable slots. A BC7 texture is accepted only while the wgpu renderer is in use.
void patchDDSReader();

} // namespace MWTextureLoader
