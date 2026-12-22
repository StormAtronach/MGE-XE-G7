# AgX of Filament

The tone curve `agx` of `render.tone_curve` (`tone_agx` of the part `tone` in
assets/Data Files/shaders/core/XE Mod World.wgsl) takes the constants of the AgX tone mapper of Filament.

- Source: https://github.com/google/filament, the file filament/src/ToneMapper.cpp, lines
  691-788, at the commit 0880ea059b9f62f135bd5f5446c9b514326c435d (its last change, read
  2026-12-14).
- Copyright (C) 2021 The Android Open Source Project.
- License: Apache-2.0. LICENSE-Apache-2.0.txt is the repository's LICENSE, not changed.
- Taken: AgXInsetMatrix, the inverse of AgXOutsetMatrixInv, AgxMinEv, AgxMaxEv and
  agxDefaultContrastApprox (degree 7).
- Changes: the C++ is written again in WGSL, in the order of three.js (see
  third_party/agx_threejs). The looks (agxLook) are not taken.
