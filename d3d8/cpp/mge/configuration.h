#pragma once

#include <basetyps.h>



#define MASK(x) (1U << x)

// MGE Generic flags
#define MGE_DISABLED_BIT        0
#define MGE_DISABLED            MASK(MGE_DISABLED_BIT)
#define FOG_ENABLED_BIT         1
#define FOG_ENABLED             MASK(FOG_ENABLED_BIT)
#define FPS_COUNTER_BIT         2
#define FPS_COUNTER             MASK(FPS_COUNTER_BIT)
#define DISPLAY_MESSAGES_BIT    3
#define DISPLAY_MESSAGES        MASK(DISPLAY_MESSAGES_BIT)
#define USE_HW_SHADER_BIT       4
#define USE_HW_SHADER           MASK(USE_HW_SHADER_BIT)
#define NO_MW_SUNGLARE_BIT      5
#define NO_MW_SUNGLARE          MASK(NO_MW_SUNGLARE_BIT)
#define INPUT_LAG_FIX_BIT       6
#define INPUT_LAG_FIX           MASK(INPUT_LAG_FIX_BIT)
#define USE_MENU_CACHING_BIT    7
#define USE_MENU_CACHING        MASK(USE_MENU_CACHING_BIT)
#define ZOOM_ASPECT_BIT         8
#define ZOOM_ASPECT             MASK(ZOOM_ASPECT_BIT)
#define MWSE_DISABLED_BIT       9
#define MWSE_DISABLED           MASK(MWSE_DISABLED_BIT)
#define USE_FFESHADER_BIT       10
#define USE_FFESHADER           MASK(USE_FFESHADER_BIT)
#define TRANSPARENCY_AA_BIT     11
#define TRANSPARENCY_AA         MASK(TRANSPARENCY_AA_BIT)
#define USE_HDR_BIT             12
#define USE_HDR                 MASK(USE_HDR_BIT)
#define CROSSHAIR_AUTOHIDE_BIT  13
#define CROSSHAIR_AUTOHIDE      MASK(CROSSHAIR_AUTOHIDE_BIT)
#define SKIP_INTRO_BIT          14
#define SKIP_INTRO              MASK(SKIP_INTRO_BIT)
#define CPU_IDLE_BIT            15
#define CPU_IDLE                MASK(CPU_IDLE_BIT)
// Distant Land flags
#define USE_DISTANT_WATER_BIT   16
#define USE_DISTANT_WATER       MASK(USE_DISTANT_WATER_BIT)
#define USE_DISTANT_LAND_BIT    17
#define USE_DISTANT_LAND        MASK(USE_DISTANT_LAND_BIT)
#define USE_DISTANT_STATICS_BIT 18
#define USE_DISTANT_STATICS     MASK(USE_DISTANT_STATICS_BIT)
#define NO_INTERIOR_DL_BIT      19
#define NO_INTERIOR_DL          MASK(NO_INTERIOR_DL_BIT)
#define REFLECTIVE_WATER_BIT    20
#define REFLECTIVE_WATER        MASK(REFLECTIVE_WATER_BIT)
#define REFLECT_NEAR_BIT        21
#define REFLECT_NEAR            MASK(REFLECT_NEAR_BIT)
#define REFLECT_INTERIOR_BIT    22
#define REFLECT_INTERIOR        MASK(REFLECT_INTERIOR_BIT)
#define NOT_USING_DL_BIT        23
#define NOT_USING_DL            MASK(NOT_USING_DL_BIT)
#define NO_MW_MGE_BLEND_BIT     24
#define NO_MW_MGE_BLEND         MASK(NO_MW_MGE_BLEND_BIT)
#define REFLECT_SKY_BIT         25
#define REFLECT_SKY             MASK(REFLECT_SKY_BIT)
#define DYNAMIC_RIPPLES_BIT     26
#define DYNAMIC_RIPPLES         MASK(DYNAMIC_RIPPLES_BIT)
#define BLUR_REFLECTIONS_BIT    27
#define BLUR_REFLECTIONS        MASK(BLUR_REFLECTIONS_BIT)
#define EXP_FOG_BIT             28
#define EXP_FOG                 MASK(EXP_FOG_BIT)

#define USE_ATM_SCATTER_BIT     29
#define USE_ATM_SCATTER         MASK(USE_ATM_SCATTER_BIT)
#define USE_GRASS_BIT           30
#define USE_GRASS               MASK(USE_GRASS_BIT)
#define USE_SHADOWS_BIT         31
#define USE_SHADOWS             MASK(USE_SHADOWS_BIT)



typedef unsigned long DWORD;
typedef unsigned char BYTE;
#pragma once

struct ConfigurationStruct {
    DWORD MGEFlags;
    bool Borderless;
    bool MinimizeOnAltTab;
    float ScreenFOV;
    BYTE SSFormat;
    BYTE SSSuffix;
    char SSDir[208];
    char SSName[32];
    float HDRReactionSpeed;
    DWORD PerPixelLightFlags;
    int StatusTimeout;
    bool Force3rdPerson;
    struct {
        float x, y, z;
    } Offset3rdPerson;
    float UIScale;
    int WindowAlignX, WindowAlignY;
    bool AutomaticDistantLandRebuild;
    // The wgpu renderer: the loading screen of a game load waits for the distant statics.
    bool DistantLandWaitOnLoad;
    // Restart-required: the engine patch it authorizes cannot be undone for
    // the lifetime of the process.
    bool ExpandedLightLimit;
    // Per-pixel point lights fade to zero before this multiple of their radius.
    bool PerPixelLightFade;
    float PerPixelLightFadeRadius;

    struct {
        // The zoom multiplies the projection of the world while ZOOM_ASPECT is on, so it starts
        // at 1, not 0: a mod that turns the zoom on (mge.enableZoom) before it sets a value
        // would make the projection's scales 0 and draw no world. The constructor of the old
        // proxy device set it, and went with that device (W327 part B).
        float zoom = 1.0f, zoomRate = 0.0f, zoomRateTarget = 0.0f;
        bool rotateUpdate;
        float rotation, rotationRate;
        bool shake;
        float shakeMagnitude, shakeAccel;
    } CameraEffects;

    struct {
        float DrawDist;
        float NearStaticEnd;
        float FarStaticEnd;
        float VeryFarStaticEnd;
        float FarStaticMinSize;
        float VeryFarStaticMinSize;
        float AboveWaterFogStart;
        float AboveWaterFogEnd;
        float BelowWaterFogStart;
        float BelowWaterFogEnd;
        float InteriorFogStart;
        float InteriorFogEnd;
        BYTE WaterWaveHeight;
        BYTE WaterCaustics;
        DWORD ShadowResolution;
        float Wind[10];
        float FogD[10];
        float FgOD[10];
    } DL;

    // Grass settings with no weather to key off. Kept outside DL: DL is reinterpret_cast to the
    // MWSE-shared DistantLandRenderConfig (api.h) and must stay layout-identical to it.
    struct {
        // Constant wind vector magnitude applied to grass in interiors, which have no weather to
        // drive the per-weather wind factors. Same units as the smoothed exterior wind vector.
        float InteriorWind;
        // How far the grass goes, in view ranges of the game (distant_land.grass.distance).
        float Distance;
        // How far the grass goes away around an object of a mod, in game units.
        float Clearance;
        // How much that distance changes from place to place, 0 to 1.
        float ClearanceVariation;
    } Grass;

    // The classes that cast sun shadows (distant_land.shadows.cast_*). Kept outside DL for the
    // same layout reason as Grass. Only the wgpu helper reads them, through the settings
    // record (Deviceless::sendSettings). When all three are off, the helper makes no shadow map.
    struct {
        // The characters and the loose objects: class 0 of the table.
        bool Characters;
        // The other objects of the game and the distant statics.
        bool Objects;
        // The distant terrain. Its meshes cover the loaded cells too; the game's own land
        // shapes do not cast.
        bool Terrain;
        // How far from the camera the characters and the loose objects cast
        // (distant_land.shadows.actor_distance), in game units.
        float ActorDistance;
    } ShadowCasters;

    // The look of the wgpu renderer that only its helper draws, sent with the settings record
    // (Deviceless::sendSettings). Kept outside DL for the same layout reason as Grass.
    struct {
        // render.tone_curve, the numbers of mge-config's ToneCurve: 0 the curve of MGE XE.
        unsigned int ToneCurve;
        // distant_land.water.blur_contact_hardening.
        bool BlurContact;
        // distant_land.water.volume_*: the light on the water volumes, and how far from the
        // camera they reflect what is on the screen, in cells.
        bool VolumeShadows;
        bool VolumePointLights;
        bool VolumeCaustics;
        float VolumeReflectionCells;
        // render.bloom_ignores_weather: the rain, the snow and the storms give the bloom no light.
        bool BloomIgnoresWeather;
    } Look;

    struct {
        char Macros[4096];
        char Triggers[4096];
        char Remap[4096];
    } Input;

    char ShaderChain[512];

    bool LoadSettings();
    bool ReloadSettings();
    bool SaveSettings();
    bool EnsureSettingsFile();
    // Puts a post shader into `[shaders] chain` or takes it out; SaveSettings writes it.
    bool SetShaderInChain(const char* name, bool wanted);
    // Stages one value of `[distant_land.weather.*]` for the next SaveSettings, which does not
    // read the live weather tables. `weather` is 0 to 9, and `field` is 0 for the wind, 1 for
    // the fog ratio and 2 for the fog offset.
    bool KeepWeatherSetting(int weather, int field, float value);
    // The setup program's switch of the automatic distances and its mode, as the loaded
    // mgeXE.toml holds them. Returns an MgeConfigStatus; writes nothing on a failure.
    unsigned int ReadAutoDistanceState(unsigned int* enabled, unsigned int* mode) const;
    bool PbrMaterials() const;

    // The index of a weather in the per-weather tables: the game's id for 0 (clear) to 9
    // (blizzard), and 0 for any other id. A custom weather (id 10 to 254) takes the values of
    // clear, the weather with no rain, fog or wind effect of its own.
    static int weatherTableIndex(int weatherID);
    // For a setter of a per-weather table that got an id of 10 to 254: one line in mgeXE.log,
    // the first time only, because the tables have no entry for the id and the value is not
    // used. `logged` is the flag of the setter.
    static void logUnusedWeatherValue(const char* setter, int weatherID, bool& logged);
    // For a setter of the per-pixel light multipliers, which are removed (W814): one line in
    // mgeXE.log, the first time only. `logged` is the flag of the setter.
    static void logRemovedLightMultipliers(const char* setter, int weatherID, bool& logged);
};

extern ConfigurationStruct Configuration;
