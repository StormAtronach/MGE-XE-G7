
#include "camerarelative.h"

#include <windows.h>

#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <new>
#include <unordered_map>

#include "camerafov.h"
#include "configuration.h"
#include "mwpatches.h"
#include "support/log.h"

namespace {

//---------------------------------------------------------------------------
// Minimal NetImmerse ABI
//
// Only the layouts the hooks touch, each with size or offset assertions
// against the 32-bit Morrowind executable (cross-checked with MWSE's SharedSE
// headers), so layout drift is a build break rather than a bad read.
//---------------------------------------------------------------------------

namespace NI {

struct Point3 {
    float x, y, z;
};
static_assert(sizeof(Point3) == 0xC, "NI::Point3 failed size validation");

// Row-major. rotation * v = (m[0] . v, m[1] . v, m[2] . v).
struct Matrix33 {
    float m[3][3];
};
static_assert(sizeof(Matrix33) == 0x24, "NI::Matrix33 failed size validation");

struct Transform {
    Matrix33 rotation;   // 0x0
    Point3 translation;  // 0x24
    float scale;         // 0x30
};
static_assert(sizeof(Transform) == 0x34, "NI::Transform failed size validation");

struct AVObject {
    void* vTable;                      // 0x0
    int refCount;                      // 0x4
    const char* name;                  // 0x8
    unsigned char objectNet_0xC[0x8];  // 0xC  (extra data, controllers)
    unsigned short flags;              // 0x14
    unsigned short padding_0x16;       // 0x16
    AVObject* parentNode;              // 0x18
    Point3 worldBoundCenter;           // 0x1C
    float worldBoundRadius;            // 0x28
    Matrix33* localRotation;           // 0x2C
    Point3 localTranslate;             // 0x30
    float localScale;                  // 0x3C
    Transform worldTransform;          // 0x40
    unsigned char padding_0x74[0x1C];  // 0x74
};
static_assert(sizeof(AVObject) == 0x90, "NI::AVObject failed size validation");
static_assert(offsetof(AVObject, parentNode) == 0x18, "NI::AVObject::parentNode offset");
static_assert(offsetof(AVObject, localTranslate) == 0x30, "NI::AVObject::localTranslate offset");
static_assert(offsetof(AVObject, worldTransform) == 0x40, "NI::AVObject::worldTransform offset");

struct SkinPartition {
    struct Partition {
        void* vtbl;                        // 0x0
        unsigned short* bones;             // 0x4
        float* weights;                    // 0x8
        unsigned short* vertices;          // 0xC
        unsigned char* bonePalette;        // 0x10
        void* triangles;                   // 0x14
        unsigned short* stripLengths;      // 0x18
        unsigned short numVertices;        // 0x1C
        unsigned short numTriangles;       // 0x1E
        unsigned short numBones;           // 0x20
        unsigned short numStripLengths;    // 0x22
        unsigned short numBonesPerVertex;  // 0x24
        void* bufferData;                  // 0x28
    };
};
static_assert(sizeof(SkinPartition::Partition) == 0x2C, "NI::SkinPartition::Partition failed size validation");

struct SkinData {
    struct BoneData {
        Transform transform;         // 0x0   bone space to skin space at bind pose
        unsigned char bounds[0x10];  // 0x34
        void* weights;               // 0x44
        unsigned short weightCount;  // 0x48
        unsigned short padding_0x4A; // 0x4A
    };

    void* vTable;           // 0x0
    int refCount;           // 0x4
    void* partition;        // 0x8
    Transform transform;    // 0xC   root parent to skin
    unsigned int numBones;  // 0x40
    BoneData* boneData;     // 0x44
};
static_assert(sizeof(SkinData) == 0x48, "NI::SkinData failed size validation");
static_assert(sizeof(SkinData::BoneData) == 0x4C, "NI::SkinData::BoneData failed size validation");

struct SkinInstance {
    void* vTable;          // 0x0
    int refCount;          // 0x4
    SkinData* skinData;    // 0x8
    AVObject* rootParent;  // 0xC
    AVObject** bones;      // 0x10
    int unknown_0x14;      // 0x14
};
static_assert(sizeof(SkinInstance) == 0x18, "NI::SkinInstance failed size validation");

// The renderer fields SetModelTransform and SetSkinnedModelTransforms update
// besides the D3D world matrix: the camera axes expressed in model space.
struct DX8Renderer {
    unsigned char padding_0x0[0x2AC];
    Point3 cameraRight;       // 0x2AC
    Point3 cameraUp;          // 0x2B8
    Point3 modelCameraRight;  // 0x2C4
    Point3 modelCameraUp;     // 0x2D0
};
static_assert(offsetof(DX8Renderer, cameraRight) == 0x2AC, "NI::DX8Renderer::cameraRight offset");
static_assert(offsetof(DX8Renderer, modelCameraUp) == 0x2D0, "NI::DX8Renderer::modelCameraUp offset");

}  // namespace NI

//---------------------------------------------------------------------------
// Engine addresses (Morrowind.exe, image base 0x400000)
//---------------------------------------------------------------------------

struct CallSite {
    std::uintptr_t address;
    const char* name;
};

//---------------------------------------------------------------------------
// Patch helpers
//---------------------------------------------------------------------------

//---------------------------------------------------------------------------
// Double-precision affine transforms (NetImmerse conventions)
//---------------------------------------------------------------------------

struct DTransform {
    double r[3][3];
    double t[3];
    double s;
};

//---------------------------------------------------------------------------
// Exact world translation, memoized per scene
//---------------------------------------------------------------------------

struct CacheEntry {
    const NI::AVObject* node;
    unsigned generation;
    float stored[3];
    double exact[3];
};

//---------------------------------------------------------------------------
// First-person eye
//
// In first person the engine copies the stored (rounded) world position of the
// "Camera" node into the world, arm and shadow camera roots
// (PlayerAnimController::updateCameraTransforms). The skeleton can move again
// before the scene renders, and other code (crouch, MWSE camera mods) may move
// the camera afterwards, so the copy is paired with the exact position of the
// node at the moment it is made, together with the roots it went into. A
// camera that hangs from one of those roots then has the exact position of
// the pair plus the float offset between its location and the copy; any other
// camera uses its own parent chain. The pair is scoped to the frame it was
// captured in: every patched call site runs before that frame's scene render
// (TES3Game::renderNextFrame issues the frame's Present after it), so a pair
// that survives into the next frame is one the engine chose not to refresh
// and the camera walks its own chain instead.
//---------------------------------------------------------------------------

//---------------------------------------------------------------------------
// Camera pose
//---------------------------------------------------------------------------

struct Pose {
    bool valid = false;
    bool owned = false;  // world or first-person camera
    bool exactValid = false;
    float location[3] = {};
    double exactLocation[3] = {};
    float direction[3] = {};
    float up[3] = {};
    float right[3] = {};
};

Pose pose;

//---------------------------------------------------------------------------
// Relative-space state
//---------------------------------------------------------------------------

double origin[3] = {};

//---------------------------------------------------------------------------
// Fixed-function lights
//---------------------------------------------------------------------------

//---------------------------------------------------------------------------
// Draw hooks
//---------------------------------------------------------------------------

//---------------------------------------------------------------------------
// Installation
//---------------------------------------------------------------------------
}  // namespace

namespace CameraRelative {

void setExternalOwner(bool owner) {
    externalOwner = owner;
}

void setExternalOrigin(const double* external) {
    externalOriginValid = external != nullptr;
    if (external) {
        externalOrigin[0] = external[0];
        externalOrigin[1] = external[1];
        externalOrigin[2] = external[2];
    }
}

bool activeOrigin(double out[3]) {
    if (!isActive) {
        return false;
    }
    out[0] = origin[0];
    out[1] = origin[1];
    out[2] = origin[2];
    return true;
}

bool peekWorldRelative() {
    return worldRelativePending;
}

void setWorldRelative(bool relative) {
    worldRelativePending = relative;
}
}  // namespace CameraRelative
