#pragma once

#include "bc7format.h"
#include <string>
#include <vector>

// Forward declared so the engine layout headers stay out of every translation
// unit that only needs the bridge's public interface.
namespace TES3 {
    struct Cell;
    struct MobilePlayer;
}


//-----------------------------------------------------------------------------

class MWBridge {
public:
    ~MWBridge();

    // Singleton access
    static MWBridge* get();

    // Connect to Morrowind memory
    void Load();

    // Used to determine whether we have connected to Morrowind's dynamic memory yet
    inline bool IsLoaded();
    bool CanLoad();

    DWORD GetShadowToggleAddr();
    DWORD GetShadowRealAddr();
    DWORD GetCrosshair2();
    void SetCrosshairEnabled(bool enabled);
    void ToggleCrosshair();
    bool IsExterior();
    bool IsMenu();
    bool IsCombat();
    bool IsCrosshair();

    DWORD GetNextTrack();
    DWORD GetMusicVol();
    void SkipToNextTrack();
    void DisableMusic();

    DWORD GetCurrentWeather();
    DWORD GetNextWeather();
    float GetWeatherRatio();
    const RGBVECTOR* getCurrentWeatherSkyCol();
    const RGBVECTOR* getCurrentWeatherFogCol();
    DWORD getScenegraphFogCol();
    void setScenegraphFogCol(DWORD c);
    float getScenegraphFogDensity();
    float* GetWindVector();
    DWORD GetWthrStruct(int wthr);
    int GetWthrString(int wthr, int offset, char str[]);
    void SetWthrString(int wthr, int offset, char str[]);
    bool CellHasWater();
    bool IsUnderwater(float eyeZ);
    bool EngineLightUnderwater();
    void getUnderwaterLight(RGBVECTOR& colour, float& weight);
    float simulationTime();
    float frameTime();

    float* getMouseSensitivityYX();
    float GetViewDistance();
    void SetViewDistance(float dist);
    float GetAIDistance();
    void SetAIDistance(float dist);

    void SetFOV(float screenFOV);

    void GetSunDir(float& x, float& y, float& z);
    BYTE GetSunVis();
    // The TES3 radius a point light's D3D attenuation was derived from, or 0
    // when the coefficients do not encode one.
    float pointLightRadius(float constant, float linear, float quadratic);
    // The engine's values of [LightAttenuation] in Morrowind.ini, as its parser
    // (0x4D1720) holds them.
    struct LightAttenuation {
        // 1 UseConstant, 2 UseLinear, 4 UseQuadratic.
        unsigned int flags = 0;
        int linearMethod = 0;
        int quadraticMethod = 0;
        float constantValue = 0.0f;
        float linearValue = 0.0f;
        float quadraticValue = 0.0f;
        float linearRadiusMultiplier = 1.0f;
        float quadraticRadiusMultiplier = 1.0f;
        // The engine adds the quadratic term outdoors and the linear term indoors,
        // whatever the flags say.
        bool outQuadInLin = false;
    };
    // The values, read one time and kept: the engine parses them at its start.
    const LightAttenuation& lightAttenuation();
    void setSunriseSunset(float rise_time, float rise_dur, float set_time, float set_dur);

    DWORD IntCurCellAddr();
    // The editor's "Behaves like exterior" flag, which exteriors also carry. It is what decides
    // whether the current cell has weather, sky and outdoor lighting. `whenCellUnknown` is
    // returned when no cell resolves - between cells, or before the environment exists - so
    // render paths can keep their exterior setup on such a frame while interior queries do not.
    bool IntLikeExterior(bool whenCellUnknown = false);
    bool IntIllegSleep();
    bool IntHasWater();
    float WaterLevel();
    // The level of the cell's own water, whatever water volume the eye is in: the sea, or
    // the water of an interior.
    float CellWaterLevel();
    // The height of the engine's water plane, whatever water volume the eye is in; the
    // lowest float in a cell without water.
    float WaterPlaneHeight();

    // Boxes of water that a mod reports through MGE_WaterVolumesSet, independent of the cell's
    // own water. min and max are world-space corners; the surface is at max[2].
    struct WaterVolume {
        float min[3];
        float max[3];
    };
    void setWaterVolumes(const WaterVolume* volumes, unsigned int count);
    // Picks the volume that contains the eye, if any. While one is selected, CellHasWater()
    // and WaterLevel() describe that volume instead of the cell's water.
    void selectWaterVolume(float x, float y, float z);
    bool InWaterVolume() const { return m_inWaterVolume; }
    // The camera is in a dry space, which a mod reports: it is not under water there.
    void setCameraDry(bool dry) { m_cameraDry = dry; }
    bool CameraDry() const { return m_cameraDry; }

    const char* getInteriorName();
    const BYTE* getInteriorAmb();
    const BYTE* getInteriorSun();
    const BYTE* getInteriorFog();
    float getInteriorFogDens();

    DWORD PlayerPositionPointer();
    float PlayerPositionX();
    float PlayerPositionY();
    float PlayerPositionZ();
    // Explicitly optional player position for callers that run outside a rendered frame
    // (menu / load-screen Present ticks). Validates the environment, cell and position
    // pointers, unlike PlayerPositionX/Y/Z which return a valid-looking zero on failure.
    bool tryGetPlayerPosition(float outPosition[3]);
    // The place of a game load at MWSE's event 3 (the resolve of the game's ids), before the
    // engine moves the player there: the position of the player's reference, and the world
    // controller's starting cell, which the save's GAME record names. The data handler's cell
    // is still the cell from before the load there. False when a part is missing.
    bool tryGetGameLoadPlace(float outPosition[3], const TES3::Cell*& outCell);
    float PlayerHeight();
    D3DXVECTOR3* PCam3Offset();
    DWORD getPlayerMACP();
    bool is3rdPerson();
    DWORD getPlayerTarget();
    bool isPlayerCasting();
    bool isPlayerAimingWeapon();
    void* getPlayerCell();
    // Gets the grid position of the exterior cell the player is in. False in an interior.
    bool getExteriorGrid(int& x, int& y);

    void HaggleMore(DWORD num);
    void HaggleLess(DWORD num);

    void toggleRipples(BOOL enabled);
    float markWaterNode(float k);
    void markMoonNodes(const float k[2], float previous[2]);
    bool isIntroDone();
    bool isLoadingBar();
    void showLoadingBar(const char* text, float amount);
    bool getLoadingBarLabel(std::string& out);
    void setLoadingBarLabel(const char* text);
    void updateLoadingScreen(float percent);
    void renderLoadingFrame();

    HWND getWindowHandle();
    void* getGameOptionsStruct();
    void destroyLoadingBar();
    float getUIScale();
    void setUIScale(float scale);

    void* getGMSTPointer(DWORD id);
    const char* getPlayerName();
    float getGameHour();
    // How much of the night there is: 1 at night, 0 in the day, linear through the sunrise
    // and the sunset spans of the weather controller, the spans the game's ambient of the
    // hour goes through (WeatherController::updateAmbient).
    float getNightFraction();
    int getDaysPassed();
    int getFrameBeginMillis();
    void* getGlobalVar(const char *id);
    float getGlobalVarValue(const void* globalVar);
    void* getDialogue(const char *id);
    int getJournalIndex(const void* dialogue);
    // The object record with this id, or null. Records live until the game exits.
    void* findObjectById(const char *id);
    // The first reference to the object with this id in the loaded cells, or null. The
    // result is valid only until the cell worker runs again: do not keep it. Main thread
    // only, and not inside a stall of the cell worker (the walk stalls it).
    void* findFirstReferenceById(const char *id);
    unsigned int getRecordFlags(const void* record);
    // The cell worker loads cells now. Only the main thread resumes it, so on the main thread
    // a false result stays false until the main thread runs the game's cell code again, and
    // a stall then costs no wait.
    bool isCellWorkerRunning();

    // The waits of the main thread for the cell worker in the stalls of this bridge: their
    // count, their sum and the longest, in milliseconds.
    struct WorkerStalls {
        unsigned count = 0;
        double totalMs = 0.0;
        double longestMs = 0.0;
    };
    // Adds the wait of one stall.
    static void noteWorkerStall(double ms);
    // The waits since the last call, and a new count.
    static WorkerStalls takeWorkerStalls();

    MWBridge();

protected:
    /// The interior cell the player is in, or null in exteriors and before the
    /// environment exists. Backs every interior-only query below.
    TES3::Cell* getInteriorCell();

    /// The player's mobile object. Not null-safe at each hop; see plan section 6.1.
    TES3::MobilePlayer* getPlayerMobile();

    // Latched by Load() once Morrowind's environment first becomes reachable.
    // This is a one-shot latch, not a live probe: Present() keys the one-time
    // engine patching and DistantLand::init() off `!IsLoaded() && CanLoad()`,
    // which only ever fires while the two disagree.
    bool m_loaded;

    // MWSE.dll exports MWSEGetInterface, the export of MWSE's custom weathers (MWSE PR #662).
    // Set by Load().
    bool m_mwseCustomWeathers = false;

    LightAttenuation m_lightAttenuation;
    bool m_lightAttenuationKept = false;

    std::vector<WaterVolume> m_waterVolumes;
    bool m_inWaterVolume = false;
    bool m_cameraDry = false;
    float m_waterVolumeSurface = 0.0f;
};

//-----------------------------------------------------------------------------
// Inline Functions
//-----------------------------------------------------------------------------

inline bool MWBridge::IsLoaded() {
    return m_loaded;
}

//-----------------------------------------------------------------------------
