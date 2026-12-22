# Khronos PBR Neutral

The tone curve `khronos_pbr_neutral` of `render.tone_curve` (the part `tone` in
assets/Data Files/shaders/core/XE Mod World.wgsl) is a WGSL port of the function PBRNeutralToneMapping.

- Source: https://github.com/KhronosGroup/ToneMapping, the file PBR_Neutral/pbrNeutral.glsl at
  the commit 180b1a7bddec33f73fe41712a2963cc3ad8e5547.
- Copyright 2024 The Khronos Group, Inc. (the repository's .reuse/dep5).
- License: Apache-2.0. LICENSE-Apache-2.0.txt is the repository's LICENSES/Apache-2.0.txt,
  not changed.
- Changes: the GLSL function is written again in WGSL, with the same constants and steps.
