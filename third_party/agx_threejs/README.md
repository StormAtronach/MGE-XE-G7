# AgX of three.js

The tone curve `agx` of `render.tone_curve` (`tone_agx` of the part `tone` in
assets/Data Files/shaders/core/XE Mod World.wgsl) follows the function AgXToneMapping of three.js, in its order of steps.

- Source: https://github.com/mrdoob/three.js, the file
  src/renderers/shaders/ShaderChunk/tonemapping_pars_fragment.glsl.js at the commit
  7b690028d5076e55bb1fc8ecbb7c033d71368b1c (its last change on the branch dev, read 2026-12-14).
- Copyright 2010-2026 three.js authors.
- License: MIT. LICENSE.txt is the repository's LICENSE, not changed.
- Taken: the order of the steps, the matrices LINEAR_SRGB_TO_LINEAR_REC2020 and
  LINEAR_REC2020_TO_LINEAR_SRGB, and the explicit AgXOutsetMatrix.
- Changes: the GLSL is written again in WGSL. The sigmoid is that of Filament (degree 7; see
  third_party/agx_filament), not the degree 6 fit of three.js. The exposure is the tone step's.
