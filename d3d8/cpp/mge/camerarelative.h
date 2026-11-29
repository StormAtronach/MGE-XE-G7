#pragma once

// Camera-relative rendering for the Morrowind near scene.
//
// Far from the world origin, Morrowind's world-space coordinates are large
// enough that float32 arithmetic on them rounds by a visible amount (one float
// step is 0.0625 units at 64 cells out). The rounding happens in three places
// before a vertex reaches the screen: the engine's scene-graph update rounds
// every node's world translation; the engine's view matrix and skin palette
// are composed in float at that magnitude; and MGE XE multiplied world by
// view in float. This module rebuilds all of that relative to the exact camera
// position, in double precision, at the points where the engine's float
// transforms become D3D matrices. The scene graph and every other consumer of
// world-space data are never written.
//
// Exact positions come from the scene graph's own inputs: a node's world
// translation is the sum, down its parent chain, of each local translation
// rotated and scaled by the parent's stored world rotation and scale. Local
// translations are small and exact, and rotations do not degrade with
// distance, so that sum in double is exact where the engine's stored float
// world translation is not. Results are memoized per scene, so a skeleton is
// walked once however many body parts hang from it.
//
// Space convention while the world or first-person scene is active:
//   - the real device and MGE's FFE/PPL shaders see world matrices whose
//     translation is (world - camera) and a rotation-only view;
//   - RenderedState::worldTransforms stays absolute for the passes that replay
//     Morrowind geometry against MGE's own absolute view (sky, water);
//   - DistantLand::mwView stays absolute through absoluteView().
// View space itself is unchanged: the camera is at the origin either way, so
// every consumer of view-space positions (depth, shadow receivers, lighting) is
// unaffected.

#include <d3d9.h>
#include <d3dx9.h>

#include "proxydx/d3d8header.h"

namespace CameraRelative {

// For the render link, when its client makes the camera-relative world matrices. With an
// owner, the hooks of this module on the transform functions of the game pass the call on
// and make no matrix, and a scene takes the origin that the client gave for it.
void setExternalOwner(bool owner);
// The origin of the scene that starts, or null when the client gave none.
void setExternalOrigin(const double* origin);
// True while a scene is in camera space; then `out` gets its origin.
bool activeOrigin(double out[3]);

// The same answer, and the flag stays. For the render link: its client asks at the place
// of the SetTransform call and sends the matrix later.
bool peekWorldRelative();

// Sets the flag for the next takeWorldRelative. For the render link: the proxy sends a
// world matrix of a state packet through its SetTransform handler.
void setWorldRelative(bool relative);
}  // namespace CameraRelative
