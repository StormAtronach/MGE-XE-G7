#pragma once

namespace MWTextureLoader {

// Extends NiDDSReader to decode BC7 (DX10 extended header) DDS textures: the reader's two
// vtable slots. For both renderers. A BC7 texture is accepted while the wgpu renderer is in
// use, or when patchLoadTexture2D is installed and the D3D9 runtime supports the format.
void patchDDSReader();

} // namespace MWTextureLoader
