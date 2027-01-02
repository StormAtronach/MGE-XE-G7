
#include "mged3d8device.h"
#include "environmentflags.h"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include "mgeversion.h"
#include "camerafov.h"
#include "configuration.h"
#include "distantland.h"
#include "distantlandready.h"
#include "mgedinput.h"
#include "mwbridge.h"
#include "postshaders.h"
#include "session.h"
#include "waterlook.h"
#include "statusoverlay.h"
#include "support/log.h"
#include "userhud.h"
#include "videobackground.h"
#include "mwse/mwsenative.h"
#include "tes3/tes3types.h"

static bool zoomSensSaved;
static float zoomSensX, zoomSensY;

// The game's mouse sensitivity when the value it has is not a number above 0. The game reads
// its sensitivities from the registry ("Mouse Sensitivity", "Horizontal Sensitivity") and writes
// them back at its end, so a bad value stays from one session to the next: an infinite one turns
// the first turn of the mouse into a yaw of infinity, and the player's rotation, the camera and
// the movement into NaN. 0.002 is a sensitivity players use (the one this game had before an
// infinite one); the player sets their own in the options.
constexpr float kFallbackMouseSensitivity = 0.002f;

static bool isSaneSensitivity(float value) {
    return std::isfinite(value) && value > 0.0f;
}

// Puts a sane value in place of a sensitivity of the game that is not one, and says so once a
// session for each of the two. The repaired value is what the game writes at its end.
static void repairMouseSensitivity(float* sensitivityYX) {
    static bool said[2];
    static const char* const names[2] = {"Mouse Sensitivity", "Horizontal Sensitivity"};
    for (int i = 0; i < 2; ++i) {
        if (isSaneSensitivity(sensitivityYX[i])) {
            continue;
        }
        if (!said[i]) {
            said[i] = true;
            LOG::logline("!! The game's %s is %g, not a number above 0 (from the registry, or a mod): Numidium gives it %g",
                         names[i], double(sensitivityYX[i]), double(kFallbackMouseSensitivity));
        }
        sensitivityYX[i] = kFallbackMouseSensitivity;
    }
}

// The zoom that the sensitivity is divided by: 1 when the configured zoom is not a number of 1
// or more, so that a zoom of 0 cannot make an infinite sensitivity.
static float sensitivityZoom() {
    const float zoom = Configuration.CameraEffects.zoom;
    return (std::isfinite(zoom) && zoom >= 1.0f) ? zoom : 1.0f;
}
static D3DXMATRIX camEffectsMatrix;
static float crosshairTimeout;

// The logic of a frame that is not drawing: third-person camera, crosshair, zoom, mouse
// sensitivity, screen rotation and shake. The stream of the nirender plugin runs it
// (Deviceless::present).
static void updateFrameLogic(MWBridge* mwBridge) {
    if (Configuration.Force3rdPerson && Deviceless::active()) {
        // Set 3rd person camera
        D3DXVECTOR3* camera = mwBridge->PCam3Offset();
        if (camera) {
            camera->x = Configuration.Offset3rdPerson.x;
            camera->y = Configuration.Offset3rdPerson.y;
            camera->z = Configuration.Offset3rdPerson.z;
        }
    }

    if ((Configuration.MGEFlags & CROSSHAIR_AUTOHIDE) && !mwBridge->isLoadingBar()) {
        // Update crosshair visibility
        float t = mwBridge->simulationTime();

        // Turn on if Morrowind ray cast picks up a target
        if (mwBridge->getPlayerTarget()) {
            crosshairTimeout = t + 1.5f;
        }

        // Turn on short duration if the player requires aim
        if (mwBridge->isPlayerCasting() || mwBridge->isPlayerAimingWeapon()) {
            crosshairTimeout = t + 0.5f;
        }

        // Turn off in menu mode
        if (mwBridge->IsMenu()) {
            crosshairTimeout = t;
        }

        // Allow manual toggle of crosshair to work again from 0.5 seconds after timeout
        if (t < crosshairTimeout + 0.5) {
            mwBridge->SetCrosshairEnabled(t < crosshairTimeout);
        }
    }

    if (Configuration.CameraEffects.zoomRateTarget != 0 && !mwBridge->IsMenu()) {
        // Update zoom controller
        Configuration.CameraEffects.zoomRate += 0.25f * Configuration.CameraEffects.zoomRateTarget * mwBridge->frameTime();
        if (Configuration.CameraEffects.zoomRate / Configuration.CameraEffects.zoomRateTarget > 1.0) {
            Configuration.CameraEffects.zoomRate = Configuration.CameraEffects.zoomRateTarget;
        }

        Configuration.CameraEffects.zoom += Configuration.CameraEffects.zoomRate * mwBridge->frameTime();
        Configuration.CameraEffects.zoom = std::max(1.0f, Configuration.CameraEffects.zoom);
        Configuration.CameraEffects.zoom = std::min(Configuration.CameraEffects.zoom, 8.0f);
    }

    float* mwSens = mwBridge->getMouseSensitivityYX();
    if (!zoomSensSaved) {
        // The game's own values, before any division by the zoom.
        repairMouseSensitivity(mwSens);
    }
    if ((Configuration.MGEFlags & ZOOM_ASPECT) && !mwBridge->IsMenu()) {
        // Adjust sensitivity to accommodate zoom level
        if (!zoomSensSaved) {
            zoomSensY = mwSens[0];
            zoomSensX = mwSens[1];
            zoomSensSaved = true;
        }
        const float zoom = sensitivityZoom();
        mwSens[0] = zoomSensY / zoom;
        mwSens[1] = zoomSensX / zoom;
    } else if (zoomSensSaved) {
        // Restore unzoomed sensitivity
        mwSens[0] = zoomSensY;
        mwSens[1] = zoomSensX;
        zoomSensSaved = false;
    }

    if (Configuration.CameraEffects.rotateUpdate) {
        Configuration.CameraEffects.rotation += Configuration.CameraEffects.rotationRate * mwBridge->frameTime();
        D3DXMatrixRotationZ(&camEffectsMatrix, Configuration.CameraEffects.rotation);
        if (Configuration.CameraEffects.rotationRate == 0) {
            Configuration.CameraEffects.rotateUpdate = false;
        }
    }
    if (Configuration.CameraEffects.shake) {
        // Update screen shake controller
        Configuration.CameraEffects.shakeMagnitude += Configuration.CameraEffects.shakeAccel * mwBridge->frameTime();
        Configuration.CameraEffects.shakeMagnitude = std::max(0.0f, std::min(100.0f, Configuration.CameraEffects.shakeMagnitude));
        camEffectsMatrix._41 = Configuration.CameraEffects.shakeMagnitude * sin(0.001f*GetTickCount());
    }
}

//-----------------------------------------------------------------------------
// Without a device: the wgpu renderer of the helper draws the picture, and the nirender
// plugin gives the game its Direct3D 8. No proxy device exists, so the plugin calls these
// functions at the same points of a frame.

// In main.cpp: sends data to the wgpu renderer in the helper.
void sendToRenderer(UINT id, const void* data, UINT length);

bool DistantLand::helperLandLoaded = false;

bool DistantLand::isLoadedForSession() {
    return Deviceless::active() && helperLandLoaded;
}

namespace Deviceless {
    static bool ready = false;
    // A game was loaded since the last environment record: flag 256 of the next one. The
    // helper then says when the distant land around the camera is there.
    static bool gameLoaded = false;
    // The helper said that the distant statics around the camera are there for the place of
    // the wait of a game load (message 1, Arrived, with the number of that wait): the wait
    // (waitInEngineBar) ends on it. An answer for an earlier place does not end it.
    static bool distantLandArrived = false;
    static UINT waitSerial = 0;
    // The plugin started a new helper after a failure (W849; its message StreamRestartedId).
    // The next Present sends the state of MGE XE again (restarted): the message only sets it.
    static std::atomic<bool> restartPending{ false };
    // The helper has ended, and no new helper took over yet (W869; the plugin's messages
    // StreamEndedId and StreamRestartedId): a wait for the helper's answer (waitInEngineBar)
    // ends at once, as an ended helper gives none.
    static std::atomic<bool> helperEnded{ false };
    // The frames that the game showed: a wait counts the frames of its loading bar.
    static unsigned presentCount = 0;
    // The views of the player: the scenes of a camera that follows MGE XE's field of view (CameraFov):
    // the world camera, the first-person arms and the shadow camera (the game draws the actors that
    // it shadows through the shadow camera, in colour). The plugin's scene packet names the camera
    // object (MGE_StreamSceneBegin). These views take the camera effects and the zoom.
    static bool mainView = false;
    // The world position of the world camera and the direction it looks in, from the camera
    // object at the world scene's Click.
    static float eye[3] = { 0, 0, 0 };
    static float look[3] = { 0, 1, 0 };
    // True after the first world scene wrote look: lookDirection gives zeros before it.
    static bool lookSet = false;
    // The environment of this frame went at the start of its world scene; Present sends it
    // only for a frame without one (a menu, a load).
    static bool environmentSent = false;
    // The fog colour that the scattering gives the near cells, from the last environment,
    // and true when that frame had the scattering. The game writes the fog colour of the
    // weather into its scene graph before each frame, so the colour goes in at the start of
    // the main view (sceneBegin): after that write and before each read.
    static DWORD scatterFogColour = 0;
    static bool scatterFogValid = false;

    // The state of the game that the features of MGE XE in the helper need for a frame.
    // mgeHost64/src/renderer.rs has the same layout: 4 bytes for each member.
    struct Environment {
        UINT version;
        // The bits of EnvironmentFlag (environmentflags.h).
        UINT flags;
        float nearViewRange;
        float fogStart, fogEnd;
        float fogExpStart, fogExpDivisor;
        float fogNearStart, fogNearEnd;
        float niceWeather;
        // Version 12: the two per-pixel light multipliers that were here are removed (W814).
        float windScaling;
        float eye[3];
        // Version 2. EnvironmentFlag::Scatter: the scattering of the atmosphere is on for this frame. The
        // direction to the sun, turned at the horizon when the sun is not visible, as the
        // sunPos of the shaders of the Direct3D 9 path is.
        float sunPos[3];
        float skyCol[3];
        // The fog colour of the weather, before the scattering changed it.
        float fogColFar[3];
        float outscatter[3];
        float inscatter[3];
        float skyScatterFar[4];
        // Version 3, for the grass. The wind as the grass shader takes it: the wind of the
        // game times the value of the weather, made smooth over the frames.
        float wind[2];
        // The position of the player, and 1 when it is known.
        float footPos[3];
        UINT footValid;
        // The time of the simulation of the game, in seconds. It stops in a menu.
        float time;
        // Version 4, for the water: the level of the water of the cell, the visibility of
        // the sun (0 to 1), and 1 when the cell has water.
        float waterLevel;
        float sunVis;
        UINT hasWater;
        // Version 5: the name of the interior cell as the game has it, padded with zeros
        // (the key of its world space in usage.data); all zeros in an exterior.
        char interiorName[64];
        // Version 6, for the dynamic waves: the rain of the weather (1 for rain and snow,
        // 1.5 for a thunderstorm, below 0 for none), and the height of the player.
        float precipitation;
        float playerHeight;
        // Version 7: how much of the night there is, 1 at night and 0 in the day, linear
        // through the weather's sunrise and sunset spans, the spans the game's ambient of
        // the hour goes through (MWBridge::getNightFraction). The sun's shadow and the post
        // chain follow it. The distant lamps and their points do not: they follow the brightness
        // of the frame's light (lamp_grid::Darkness), so they also show in a dark storm by day.
        float night;
        // Version 8: the height of the engine's water plane (MWBridge::WaterPlaneHeight):
        // the camera is above the sea above it. The lowest float in a cell without water.
        float waterPlane;
        // Version 9: the grid of the player's exterior cell (MWBridge::getExteriorGrid), and
        // 1 when the player is in an exterior. The game has that cell and the eight around
        // it; the far water of the distant statics is left to the game there, as
        // DistantLand::loadedCells of the Direct3D 9 path has it.
        int exteriorGrid[2];
        UINT exteriorGridValid;
        // Version 10: no new member; the flag 4 is not set (W84, environmentflags.h).
        // Version 11: the colour of the water and the weight by which the engine mixes it into
        // its light under water (Morrowind.ini [Weather] Underwater Color and Underwater Color
        // Weight, MWBridge::getUnderwaterLight), in each frame; EnvironmentFlag::EngineLightUnderwater
        // says when it does.
        float underwaterCol[3];
        float underwaterWeight;
    };
    static const UINT EnvironmentId = 1;

    static float mix(float a, float b, float t) {
        return a + (b - a) * t;
    }

    // The fog distances and the weather values of a frame, as DistantLand::adjustFog makes
    // them for the Direct3D 9 path, without its device calls. A weather with an id of 10 or
    // more (a custom weather) takes the values of clear (ConfigurationStruct::weatherTableIndex).
    static void sendEnvironment(MWBridge* mwBridge) {
        Environment e = {};
        e.version = 12;
        e.nearViewRange = mwBridge->GetViewDistance();
        std::memcpy(e.eye, eye, sizeof(eye));

        // The water volume of the camera, as DistantLand::setView selects it on Direct3D 9:
        // the level of the water and the look from under it follow it.
        mwBridge->selectWaterVolume(eye[0], eye[1], eye[2]);
        const bool underwater = mwBridge->IsUnderwater(eye[2]);
        const bool exterior = mwBridge->IntLikeExterior(true);
        const bool expFog = (Configuration.MGEFlags & USE_DISTANT_LAND) && (Configuration.MGEFlags & EXP_FOG);
        float fogStart, fogEnd;

        // The weather values of the frame follow the weather and not the place of the eye. The
        // Direct3D 9 path keeps them in members that adjustFog changes above the water only, so
        // under water they hold the values of the last frame above it; here they come from the
        // weather of this frame, in each place with weather. The two differ in a frame under
        // water in which the weather changed.
        float ff = 1.0f, fo = 0.0f;
        if (exterior) {
            const int wthr1 = ConfigurationStruct::weatherTableIndex(mwBridge->GetCurrentWeather());
            const int wthr2 = ConfigurationStruct::weatherTableIndex(mwBridge->GetNextWeather());
            float ratio = mwBridge->GetWeatherRatio(), ws = 0.0f;

            if (ratio != 0) {
                ff = mix(Configuration.DL.FogD[wthr1], Configuration.DL.FogD[wthr2], ratio);
                fo = 0.01f * mix(Configuration.DL.FgOD[wthr1], Configuration.DL.FgOD[wthr2], ratio);
                ws = mix(Configuration.DL.Wind[wthr1], Configuration.DL.Wind[wthr2], ratio);
                e.niceWeather = mix((wthr1 <= 1) ? 1.0f : 0.0f, (wthr2 <= 1) ? 1.0f : 0.0f, ratio);
                e.niceWeather *= e.niceWeather;
            } else {
                ff = Configuration.DL.FogD[wthr1];
                fo = Configuration.DL.FgOD[wthr1] / 100.0f;
                ws = Configuration.DL.Wind[wthr1];
                e.niceWeather = (wthr1 <= 1) ? 1.0f : 0.0f;
            }
            e.windScaling = ws;
        }

        if (underwater) {
            fogStart = Configuration.DL.BelowWaterFogStart;
            fogEnd = Configuration.DL.BelowWaterFogEnd;
        } else if (exterior) {
            fogEnd = std::max(0.875f, ff * Configuration.DL.AboveWaterFogEnd);
            fogStart = ff * Configuration.DL.AboveWaterFogStart - fo * fogEnd;
            if (expFog) {
                float lg = log(1.0f - 0.25f * fo);
                float expCorrection = lg / (1 + lg);
                fogStart = ff * Configuration.DL.AboveWaterFogStart + expCorrection * fogEnd;
            }
        } else {
            float density = std::max(0.01f, mwBridge->getInteriorFogDens());
            fogStart = mix(Configuration.DL.InteriorFogEnd, Configuration.DL.InteriorFogStart, density);
            fogEnd = Configuration.DL.InteriorFogEnd;
        }

        const float cellSize = 8192.0f;
        fogStart *= cellSize;
        fogEnd *= cellSize;
        e.fogStart = fogStart;
        e.fogEnd = fogEnd;
        e.fogNearStart = fogStart;
        e.fogNearEnd = fogEnd;

        const float expFogDistScale = 4.4f;
        e.fogExpStart = fogStart / expFogDistScale;
        e.fogExpDivisor = (fogEnd - e.fogExpStart) / expFogDistScale;
        if (expFog && !underwater && exterior) {
            // The linear fog of the near cells, as near to the exponential curve as it can be.
            float farIntercept = std::min(fogEnd, e.nearViewRange);
            float expFogNear = exp(-(1280.0f - e.fogExpStart) / e.fogExpDivisor);
            float expFogFar = exp(-(farIntercept - e.fogExpStart) / e.fogExpDivisor);
            if (expFogFar != expFogNear) {
                e.fogNearStart = 1280.0f + (farIntercept - 1280.0f) * (1.0f - expFogNear) / (expFogFar - expFogNear);
                e.fogNearEnd = 1280.0f + (farIntercept - 1280.0f) * -expFogNear / (expFogFar - expFogNear);
            }
        }
        e.flags = (expFog ? EnvironmentFlag::ExpFog : 0u) | (underwater ? EnvironmentFlag::Underwater : 0u);
        // The camera is in a water volume: the level of the water is the top of the volume.
        if (mwBridge->InWaterVolume()) {
            e.flags |= EnvironmentFlag::InWaterVolume;
        }
        // The camera is in a dry space (MGE_WaterDrySet): it is not under water there.
        if (mwBridge->CameraDry()) {
            e.flags |= EnvironmentFlag::CameraDry;
        }
        // The game is in a menu, and the left mouse button was let go in this frame: the
        // picture kept for a menu (runtime.menu_caching) ends after a click, as in
        // DistantLand::postProcess.
        if (mwBridge->IsMenu()) {
            e.flags |= EnvironmentFlag::Menu;
        }
        if (MGEProxyDirectInput::mouseClick) {
            e.flags |= EnvironmentFlag::MouseClick;
        }
        // A game was loaded: the helper says when the distant land is there.
        if (gameLoaded) {
            e.flags |= EnvironmentFlag::GameLoaded;
            gameLoaded = false;
        }
        // The engine's light under water: the caustics take the sun before its mix.
        if (mwBridge->EngineLightUnderwater()) {
            e.flags |= EnvironmentFlag::EngineLightUnderwater;
        }
        RGBVECTOR underwaterCol;
        mwBridge->getUnderwaterLight(underwaterCol, e.underwaterWeight);
        e.underwaterCol[0] = underwaterCol.r;
        e.underwaterCol[1] = underwaterCol.g;
        e.underwaterCol[2] = underwaterCol.b;

        // The scattering of the atmosphere. The shaders of the Direct3D 9 path scatter by the
        // weather and by the eye above the sea (fogColourScatter), also under a water volume
        // above the sea, so the flag does not stop under water: the helper tests the sea
        // itself. As in DistantLand::adjustFog, the fog colour of the near cells becomes the
        // colour that the scattering has at the view range of the game, and the game gets it
        // through its scene graph, above the water only (`nearFog`).
        const bool scatter = (Configuration.MGEFlags & USE_DISTANT_LAND) && (Configuration.MGEFlags & USE_ATM_SCATTER) && exterior;
        const bool nearFog = scatter && !underwater;
        scatterFogValid = false;
        e.sunVis = exterior ? mwBridge->GetSunVis() / 255.0f : 0.0f;
        if (exterior) {
            const RGBVECTOR fogCol = *mwBridge->getCurrentWeatherFogCol();
            const RGBVECTOR* skyCol = mwBridge->getCurrentWeatherSkyCol();
            float sun[3];
            mwBridge->GetSunDir(sun[0], sun[1], sun[2]);
            const float sunLength = sqrt(sun[0] * sun[0] + sun[1] * sun[1] + sun[2] * sun[2]);
            for (int i = 0; i < 3; ++i) {
                e.sunPos[i] = sunLength > 0 ? sun[i] / sunLength : 0.0f;
            }
            // The sun "bounces" at the horizon when it is not visible, as DistantLand::setView
            // has it: the light of the night comes from the turned direction.
            if (e.sunVis == 0) {
                e.sunPos[2] = -e.sunPos[2];
            }
            e.skyCol[0] = skyCol->r; e.skyCol[1] = skyCol->g; e.skyCol[2] = skyCol->b;
            e.fogColFar[0] = fogCol.r; e.fogColFar[1] = fogCol.g; e.fogColFar[2] = fogCol.b;
            const RGBVECTOR& out = DistantLand::atmOutscatter;
            const RGBVECTOR& in = DistantLand::atmInscatter;
            const D3DXVECTOR4& far4 = DistantLand::atmSkylightScatter;
            e.outscatter[0] = out.r; e.outscatter[1] = out.g; e.outscatter[2] = out.b;
            e.inscatter[0] = in.r; e.inscatter[1] = in.g; e.inscatter[2] = in.b;
            e.skyScatterFar[0] = far4.x; e.skyScatterFar[1] = far4.y; e.skyScatterFar[2] = far4.z; e.skyScatterFar[3] = far4.w;

            if (scatter) {
                e.flags |= EnvironmentFlag::Scatter;
            }
            if (nearFog) {
                const float newSky[3] = {
                    mix(skyCol->r, far4.x, far4.w), mix(skyCol->g, far4.y, far4.w), mix(skyCol->b, far4.z, far4.w)
                };
                const float sunaltitude = powf(1 + e.sunPos[2], 10);
                const float sunaltitude_a = 2.8f + 4.3f / sunaltitude;
                const float sunaltitude_b = std::min(1.0f, std::max(0.0f, 1.0f - exp2f(-1.9f * sunaltitude)));
                const float sunaltitude_c = std::min(1.0f, std::max(0.0f, expf(-4.0f * e.sunPos[2]))) * std::min(1.0f, std::max(0.0f, sunaltitude));

                float fogdist = (e.nearViewRange - e.fogExpStart) / e.fogExpDivisor;
                const float fog = std::min(1.0f, std::max(0.0f, expf(-fogdist)));
                fogdist = std::min(1.0f, std::max(0.0f, 0.224f * fogdist));

                const float lookLength = sqrt(look[0] * look[0] + look[1] * look[1]);
                const float dirX = lookLength > 0 ? look[0] / lookLength : 0.0f;
                const float dirY = lookLength > 0 ? look[1] / lookLength : 1.0f;
                const float suncos = dirX * e.sunPos[0] + dirY * e.sunPos[1];
                const float mie = (1.58f / (1.24f - suncos)) * sunaltitude_c;
                const float rayl = 1.0f - 0.09f * mie;
                const float atmdep = 1.33f;
                const float scatterT = 0.5f * (1 + suncos);
                float c1[3];
                for (int i = 0; i < 3; ++i) {
                    const float scatterI = mix(e.inscatter[i], e.outscatter[i], scatterT);
                    float att = atmdep * scatterI * (sunaltitude_a + 0.7f * mie);
                    att = (1 - expf(-fogdist * att)) / att;
                    const float k0 = mie * 0.125f + rayl * newSky[i];
                    const float k1 = att * (1.17f * atmdep + 0.89f) * sunaltitude_b;
                    // From the added light of the scattering to the fog model of Direct3D.
                    c1[i] = k0 * k1 / std::max(0.02f, 1.0f - fog);
                }
                RGBVECTOR nearFogCol(
                    (1.0f - e.niceWeather) * fogCol.r + e.niceWeather * c1[0],
                    (1.0f - e.niceWeather) * fogCol.g + e.niceWeather * c1[1],
                    (1.0f - e.niceWeather) * fogCol.b + e.niceWeather * c1[2]);
                scatterFogColour = (DWORD)nearFogCol;
                scatterFogValid = true;
            }
        }

        // The wind, as in DistantLand::setupCommonEffect: it is very noisy, so each frame
        // goes a small step to the wind of the game. Not in a menu.
        static float smoothWind[2];
        if (!mwBridge->IsMenu()) {
            const float f = 0.02f;
            float targetWind[2];
            if (exterior) {
                const float* wind = mwBridge->GetWindVector();
                targetWind[0] = e.windScaling * wind[0];
                targetWind[1] = e.windScaling * wind[1];
            } else {
                const float diagonal = 0.70710678f;
                targetWind[0] = Configuration.Grass.InteriorWind * diagonal;
                targetWind[1] = Configuration.Grass.InteriorWind * diagonal;
            }
            smoothWind[0] += f * (targetWind[0] - smoothWind[0]);
            smoothWind[1] += f * (targetWind[1] - smoothWind[1]);
        }
        e.wind[0] = smoothWind[0];
        e.wind[1] = smoothWind[1];
        if (auto footPos = (const float*)mwBridge->PlayerPositionPointer()) {
            std::memcpy(e.footPos, footPos, sizeof(e.footPos));
            e.footValid = 1;
        }
        e.time = mwBridge->simulationTime();
        e.waterLevel = mwBridge->WaterLevel();
        e.hasWater = mwBridge->CellHasWater() ? 1u : 0u;
        e.waterPlane = mwBridge->WaterPlaneHeight();
        if (mwBridge->getExteriorGrid(e.exteriorGrid[0], e.exteriorGrid[1])) {
            e.exteriorGridValid = 1;
        }
        if (exterior) {
            // As DistantLand::simulateDynamicWaves: rain = 4; thunderstorm = 5; snow = 8;
            // blizzard = 9. A thunderstorm has 50% more drops. A custom weather (id 10 to 254)
            // has no rain, as clear.
            const int w0 = mwBridge->GetCurrentWeather(), w1 = mwBridge->GetNextWeather();
            float p0 = (w0 == 4 || w0 == 5 || w0 == 8 || w0 == 9) ? 1.0f : -1.5f;
            float p1 = (w1 == 4 || w1 == 5 || w1 == 8 || w1 == 9) ? 1.0f : -1.5f;
            p0 += (w0 == 5) ? 0.5f : 0;
            p1 += (w1 == 5) ? 0.5f : 0;
            e.precipitation = mix(p0, p1, mwBridge->GetWeatherRatio());
        }
        e.playerHeight = mwBridge->PlayerHeight();
        e.night = exterior ? mwBridge->getNightFraction() : 1.0f;
        if (!mwBridge->IsExterior()) {
            if (const char* name = mwBridge->getInteriorName()) {
                std::strncpy(e.interiorName, name, sizeof(e.interiorName));
            }
        }
        sendToRenderer(EnvironmentId, &e, sizeof(e));
    }

    // The weather of the game, for the post shaders: record 16 (WEATHER_ID in
    // mgeHost64/src/renderer.rs), not kept. It goes with each environment record.
    struct Weather {
        UINT version;
        // No flag yet: kept for later.
        UINT flags;
        // The weather now and the weather it changes to, as the game's index (0 clear to
        // 9 blizzard). They are the same when the weather does not change.
        UINT now;
        UINT next;
        // The ratio of the change, 0 to 1.
        float ratio;
    };
    static_assert(sizeof(Weather) == 20, "record 16 has 20 bytes");
    static const UINT WeatherId = 16;

    static void sendWeather(MWBridge* mwBridge) {
        Weather w = {};
        w.version = 1;
        w.now = mwBridge->GetCurrentWeather();
        w.next = mwBridge->GetNextWeather();
        w.ratio = mwBridge->GetWeatherRatio();
        sendToRenderer(WeatherId, &w, sizeof(w));
    }

    bool active() {
        return ready;
    }

    // The pictures that a mod asked for since the last frame. A mod asks from Lua, which can
    // run on the cell worker; the frame sends them on the main thread. The mutex is a leaf: no
    // call into the engine, Lua, the plugin or sendToRenderer while it is held.
    static std::mutex pictureRequestsMutex;
    static std::vector<std::pair<std::string, bool>> pictureRequests;

    void requestPicture(const char* path, bool withUI) {
        // The renderer is another program: it gets the whole path.
        char full[MAX_PATH] = {};
        if (GetFullPathNameA(path, sizeof(full), full, nullptr) == 0) {
            return;
        }
        // The requests wait for a frame. When the plugin refused to draw, no frame comes.
        bool refused = false;
        {
            std::lock_guard<std::mutex> lock(pictureRequestsMutex);
            refused = pictureRequests.size() >= 16;
            if (!refused) {
                pictureRequests.emplace_back(full, withUI);
            }
        }
        if (refused) {
            static std::atomic<bool> told{ false };
            if (!told.exchange(true)) {
                LOG::logline("!! wgpu renderer: no frame took the last 16 picture requests; no more are taken: %s", full);
            }
        }
    }

    // The thread of the game's Present; 0 before the first Present.
    static std::atomic<DWORD> mainThreadId{ 0 };

    bool onMainThread() {
        const DWORD id = mainThreadId.load(std::memory_order_relaxed);
        return id != 0 && id == GetCurrentThreadId();
    }

    // The times (GetTickCount64) of the last picture requests sent, for the line of a restart:
    // the helper gives no answer that d3d8.dll sees, so a request to a helper that failed is
    // lost with no trace. Main thread only.
    static ULONGLONG pictureSendTimes[16] = {};
    static unsigned pictureSends = 0;

    // The picture requests sent in the last `milliseconds`, at most 16.
    static unsigned picturesSentWithin(ULONGLONG milliseconds) {
        const ULONGLONG now = GetTickCount64();
        unsigned count = 0;
        for (unsigned i = 0; i < pictureSends && i < 16; ++i) {
            count += now - pictureSendTimes[i] <= milliseconds ? 1 : 0;
        }
        return count;
    }

    static void sendPictureRequests() {
        static const UINT PictureId = 3;
        std::vector<std::pair<std::string, bool>> requests;
        {
            std::lock_guard<std::mutex> lock(pictureRequestsMutex);
            requests.swap(pictureRequests);
        }
        for (const auto& request : requests) {
            pictureSendTimes[pictureSends % 16] = GetTickCount64();
            ++pictureSends;
            std::vector<unsigned char> record(8 + request.first.size() + 1, 0);
            const UINT head[2] = { 1, request.second ? 1u : 0u };
            std::memcpy(record.data(), head, sizeof(head));
            std::memcpy(record.data() + 8, request.first.data(), request.first.size());
            sendToRenderer(PictureId, record.data(), static_cast<UINT>(record.size()));
        }
    }

    // The number of calls of mge.reloadDistantLand, and the number that the renderer has.
    // A mod calls from Lua, which can run on the cell worker; the frame sends on the main thread.
    static std::atomic<UINT> reloadsAsked{ 0 };
    static UINT reloadsSent = 0;

    void requestReload() {
        reloadsAsked.fetch_add(1, std::memory_order_relaxed);
    }

    static void sendReload() {
        static const UINT ReloadId = 14;
        const UINT asked = reloadsAsked.load(std::memory_order_relaxed);
        if (asked == reloadsSent) {
            return;
        }
        reloadsSent = asked;
        const UINT record[2] = { 1, asked };
        sendToRenderer(ReloadId, record, sizeof(record));
    }

    static void prepare() {
        if (!ready) {
            D3DXMatrixIdentity(&camEffectsMatrix);
            // The shaders of the chain, for the API of the mods.
            PostShaders::initShaderChainPlaceholders();
            ready = true;
        }
    }

    // The settings that a mod can change while the game runs: the record 4 of the data.
    // The helper starts with the values of mgeXE.toml and takes this record over them.
    // mgeHost64/src/renderer.rs has the same layout: 4 bytes for each member.
    struct Settings {
        UINT version;
        // Configuration.MGEFlags.
        UINT flags;
        // Configuration.PerPixelLightFlags: 0 for each cell, 1 for the interiors only.
        UINT perPixelMode;
        float hdrReactionSpeed;
        // In cells.
        float drawDistance;
        float nearStaticEnd, farStaticEnd, veryFarStaticEnd;
        float farStaticMinSize, veryFarStaticMinSize;
        // As the settings file has them, 0 to 100.
        float waterCaustics, waterWaveHeight;
        // In cells.
        float interiorFogEnd;
        // Version 2: the debug views of a run; 1 the view of the light
        // (FixedFunctionShader::lightDebug). Never saved.
        UINT debug;
        // Version 3: the classes that cast sun shadows (Configuration.ShadowCasters).
        // 1 the characters and the loose objects, 2 the other objects and the distant
        // statics, 4 the distant terrain.
        UINT shadowCasters;
        // Version 4: how far from the camera the characters and the loose objects cast sun
        // shadows (Configuration.ShadowCasters.ActorDistance), in game units.
        float shadowActorDistance;
        // Version 5: the look (Configuration.Look). The light fade is the multiple of a
        // light's radius where it ends, 0 for no fade.
        float lightFade;
        UINT toneCurve;
        // 1 the reflections sharp at the waterline; on the water volumes 2 the shadows, 4 the
        // lamps, 8 the caustics.
        UINT waterLook;
        // In cells.
        float volumeReflectionCells;
        // Version 6: how far the grass goes, in view ranges of the game.
        float grassDistance;
        // Version 7: how far it goes away around an object of a mod, in game units.
        float grassClearance;
        // Version 8: how much that changes from place to place, 0 to 1.
        float grassClearanceVariation;
    };
    static_assert(sizeof(Settings) == 92, "record 4 of version 8 has 23 words");
    static const UINT SettingsId = 4;
    static const UINT SettingsVersion = 8;
    static const UINT SettingsDebugLight = 1;
    static const UINT SettingsCastCharacters = 1;
    static const UINT SettingsCastObjects = 2;
    static const UINT SettingsCastTerrain = 4;
    static const UINT SettingsBlurContact = 1;
    static const UINT SettingsVolumeShadows = 2;
    static const UINT SettingsVolumeLights = 4;
    static const UINT SettingsVolumeCaustics = 8;
    static const UINT SettingsWeatherGlows = 16;
    static Settings lastSettings;
    static bool settingsSent = false;

    // The engine attaches a light out to where the per-pixel fade of the renderer ends, plus the
    // distance that an actor or a light moves before the engine retests it. Without it a mesh
    // past the radius of a light gets none of it while its neighbour fades: a light seam. The
    // hook goes in when the fade is first on, at the start or from the game menu, and stays: the
    // radius is decided per call. That covers only the attachments made from then on: the engine
    // keeps an attachment until the object moves 64 units, and a static never moves. A light
    // that fades to zero still takes one of a node's effect slots, which expanded_light_limit
    // covers.
    static void hookLightAttachRadius() {
        static bool hooked = false;
        if (!hooked && Configuration.PerPixelLightFade) {
            hooked = true;
            if (MwseNative::claimLightAttachRadius(&FixedFunctionShader::lightAttachRadius)) {
                LOG::logline("-- Light attach radius follows the per-pixel light fade (through MWSE)");
            }
        }
    }

    // The record 17: the next map tile of the stream is one of the helper. The twin is
    // `map_tile_cell` in mgeHost64/src/renderer.rs.
    struct MapTile {
        UINT version;
        // The cell of the exterior.
        int gridX;
        int gridY;
        // The height of the engine's water plane, which it sets before it draws the tiles.
        float seaLevel;
    };
    static_assert(sizeof(MapTile) == 16, "record 17 has 16 bytes");
    static const UINT MapTileId = 17;

    // MWSE asks who draws a map tile, at a crossing of a cell border and at a new place. The helper draws it from the
    // distant land when that is there: the game then does not move the geometry of its loaded cells
    // into the map. MGE_XE_MAP_TILES=0 leaves the tiles to the game, to compare the two.
    static int32_t __cdecl mapTileSource(void*, int32_t gridX, int32_t gridY) {
        static const bool off = [] {
            char value[4] = {};
            return GetEnvironmentVariableA("MGE_XE_MAP_TILES", value, sizeof(value)) == 1 && value[0] == '0';
        }();
        const auto needed = USE_DISTANT_LAND | USE_DISTANT_STATICS;
        if (off || !DistantLand::isLoadedForSession() || (Configuration.MGEFlags & needed) != needed) {
            return 0;
        }
        const MapTile tile = { 1, gridX, gridY, MWBridge::get()->WaterPlaneHeight() };
        sendToRenderer(MapTileId, &tile, sizeof(tile));
        return 1;
    }

    static void hookMapTileSource() {
        static bool hooked = false;
        if (!hooked) {
            hooked = true;
            MwseNative::claimMapTileSource(&mapTileSource);
        }
    }

    // Sends the settings when one of them changed since the last record.
    static void sendSettings() {
        Settings s = {};
        s.version = SettingsVersion;
        s.debug = FixedFunctionShader::lightDebug ? SettingsDebugLight : 0;
        s.shadowCasters = (Configuration.ShadowCasters.Characters ? SettingsCastCharacters : 0)
            | (Configuration.ShadowCasters.Objects ? SettingsCastObjects : 0)
            | (Configuration.ShadowCasters.Terrain ? SettingsCastTerrain : 0);
        s.shadowActorDistance = Configuration.ShadowCasters.ActorDistance;
        s.lightFade = Configuration.PerPixelLightFade ? Configuration.PerPixelLightFadeRadius : 0.0f;
        s.toneCurve = Configuration.Look.ToneCurve;
        s.waterLook = (Configuration.Look.BlurContact ? SettingsBlurContact : 0)
            | (Configuration.Look.VolumeShadows ? SettingsVolumeShadows : 0)
            | (Configuration.Look.VolumePointLights ? SettingsVolumeLights : 0)
            | (Configuration.Look.VolumeCaustics ? SettingsVolumeCaustics : 0)
            | (Configuration.Look.BloomIgnoresWeather ? 0 : SettingsWeatherGlows);
        s.volumeReflectionCells = Configuration.Look.VolumeReflectionCells;
        s.grassDistance = Configuration.Grass.Distance;
        s.grassClearance = Configuration.Grass.Clearance;
        s.grassClearanceVariation = Configuration.Grass.ClearanceVariation;
        s.flags = Configuration.MGEFlags;
        s.perPixelMode = Configuration.PerPixelLightFlags;
        s.hdrReactionSpeed = Configuration.HDRReactionSpeed;
        s.drawDistance = Configuration.DL.DrawDist;
        s.nearStaticEnd = Configuration.DL.NearStaticEnd;
        s.farStaticEnd = Configuration.DL.FarStaticEnd;
        s.veryFarStaticEnd = Configuration.DL.VeryFarStaticEnd;
        s.farStaticMinSize = Configuration.DL.FarStaticMinSize;
        s.veryFarStaticMinSize = Configuration.DL.VeryFarStaticMinSize;
        s.waterCaustics = Configuration.DL.WaterCaustics;
        s.waterWaveHeight = Configuration.DL.WaterWaveHeight;
        s.interiorFogEnd = Configuration.DL.InteriorFogEnd;
        // The ripples of the game go off while the dynamic waves are on, as the Direct3D 9
        // path has it at its start. The code of the game is written only when the flag
        // changes: a game without the dynamic waves is never written.
        static bool gameRipplesOff = false;
        const bool wavesOn = (Configuration.MGEFlags & DYNAMIC_RIPPLES) != 0;
        if (wavesOn != gameRipplesOff) {
            MWBridge::get()->toggleRipples(!wavesOn);
            gameRipplesOff = wavesOn;
        }
        if (settingsSent && std::memcmp(&s, &lastSettings, sizeof(s)) == 0) {
            return;
        }
        lastSettings = s;
        settingsSent = true;
        sendToRenderer(SettingsId, &s, sizeof(s));
    }

    // The vis groups of the distant statics (usage.data): a journal entry, a global variable
    // or a unique object of the game shows or hides the statics of a group. As the Direct3D 9
    // path has it (DistantLand::scanDynamicVisGroups): the groups are read and their objects
    // found when a game loads, and the game data is read again when the player goes into
    // another cell. The renderer gets the state of all groups, as a record that the stream
    // keeps: a byte for each group, with the group 0 first; 0 for a hidden group.
    // mgeHost64/src/renderer.rs has the same layout.
    static const UINT VisGroupsId = 8 | 0x80000000u;
    static bool visGroupsUnsent = false;

    static void loadVisGroups() {
        DistantLand::dynamicVisGroups.clear();
        // The renderer can make the files again at the start: the file stays free to write.
        HANDLE h = CreateFile("Data Files\\distantland\\statics\\usage.data", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0, OPEN_EXISTING, 0, 0);
        if (h == INVALID_HANDLE_VALUE) {
            return;
        }
        // The groups come after the number of statics.
        DWORD staticCount = 0, read = 0;
        if (ReadFile(h, &staticCount, sizeof(staticCount), &read, 0) && read == sizeof(staticCount)) {
            if (!DistantLand::loadVisGroupsClient(h)) {
                DistantLand::dynamicVisGroups.clear();
            }
        }
        CloseHandle(h);

        // The kinds of the groups, for the cost of a scan: a unique object is found again in
        // the loaded cells at each scan.
        unsigned kinds[4] = {};
        for (const auto& vis : DistantLand::dynamicVisGroups) {
            const auto kind = static_cast<unsigned>(vis.source);
            kinds[kind < 4 ? kind : 0]++;
        }
        LOG::logline("-- vis groups: %u read; %u journal, %u global, %u unique object, %u of no kind (group 0 is one)",
            unsigned(DistantLand::dynamicVisGroups.size()), kinds[1], kinds[2], kinds[3], kinds[0]);
    }

    // The place of a wait for the distant land: record 10 (PREFETCH_ID in
    // mgeHost64/src/renderer.rs). The helper streams for it in the frames of the loading
    // screen, which have no world.
    struct Prefetch {
        UINT version;
        // The number of the wait: the helper gives it back with its answer.
        UINT serial;
        float position[3];
        // Empty for the exterior.
        char interiorName[64];
    };
    static const UINT PrefetchId = 10;
    // The limit of the wait of a game load: MGE XE G7's kResidencyBootstrapTimeoutMs. After it,
    // the game goes on and the distant land streams in.
    static const DWORD WaitLimitMs = 5000;

    // The hello of this d3d8.dll: record 11 (HELLO_ID in mgeHost64/src/renderer.rs), kept,
    // so that the ring and each capture file start with it. The helper stops when the
    // format is not its own, or when a live session has no hello at its first world frame.
    struct Hello {
        UINT version;
        UINT format;
        // MGE_BUILD_ID, zero-ended: 64 bytes hold a longer version and a dirty mark.
        char buildId[64];
    };
    static const UINT HelloId = 11 | 0x80000000u;

    void sendHello() {
        Hello hello = {};
        hello.version = 1;
        hello.format = MGE_EXTENSION_FORMAT;
        std::strncpy(hello.buildId, MGE_BUILD_ID, sizeof(hello.buildId) - 1);
        sendToRenderer(HelloId, &hello, sizeof(hello));
    }

    // The light settings: record 12 (LIGHT_SETTINGS_ID in mgeHost64/src/renderer.rs), kept. The
    // engine's values of [LightAttenuation] (MWBridge::lightAttenuation), from which the helper
    // makes the terms of a distant lamp as the engine makes those of a near one, and the light
    // limit. Sent one time, when the game is loaded: the values do not change after the start.
    struct LightSettings {
        UINT version;
        // 1 UseConstant, 2 UseLinear, 4 UseQuadratic.
        UINT flags;
        INT linearMethod;
        INT quadraticMethod;
        float constantValue;
        float linearValue;
        float quadraticValue;
        float linearRadiusMultiplier;
        float quadraticRadiusMultiplier;
        // 1 when OutQuadInLin is set, else 0.
        UINT outQuadInLin;
        // The most lights of a node that MGE XE asked of the engine: 0 when the setting
        // ExpandedLightLimit is off.
        UINT lightLimitAsked;
        // The most lights of a node in force: the number asked when MWSE took it, else the
        // engine's 7.
        UINT lightLimit;
    };
    static const UINT LightSettingsId = 12 | 0x80000000u;

    static void sendLightSettings(MWBridge* mwBridge, unsigned lightLimitAsked, unsigned lightLimit) {
        const auto& attenuation = mwBridge->lightAttenuation();
        LightSettings s = {};
        s.version = 1;
        s.flags = attenuation.flags;
        s.linearMethod = attenuation.linearMethod;
        s.quadraticMethod = attenuation.quadraticMethod;
        s.constantValue = attenuation.constantValue;
        s.linearValue = attenuation.linearValue;
        s.quadraticValue = attenuation.quadraticValue;
        s.linearRadiusMultiplier = attenuation.linearRadiusMultiplier;
        s.quadraticRadiusMultiplier = attenuation.quadraticRadiusMultiplier;
        s.outQuadInLin = attenuation.outQuadInLin ? 1 : 0;
        s.lightLimitAsked = lightLimitAsked;
        s.lightLimit = lightLimit;
        sendToRenderer(LightSettingsId, &s, sizeof(s));
    }

    // The game's light records: record 13 (LIGHT_RECORDS_ID in mgeHost64/src/renderer.rs), kept.
    // The version (1), the number of records, then for each record its radius, its colour (4
    // bytes), its flags, the length of its id, and the id padded with zeros to 4 bytes.
    static const UINT LightRecordsId = 13 | 0x80000000u;
    // The plugin drops a record of this length or more (nirender_stream_extension).
    static const size_t StreamRecordLimit = 1u << 20;
    // The records are checked again at the next frame: set by the load of a game.
    static bool lightRecordsCheckDue = true;
    // The game's Lua can change a light record at any time, with no event for d3d8.dll. So
    // Present also checks the records when this much real time passed since the last check.
    static const ULONGLONG LightRecordsCheckInterval = 1000;
    // The time of the last check, from GetTickCount64.
    static ULONGLONG lightRecordsCheckedAt = 0;
    // The game resolved its ids at least one time (onGameIdsResolved): its plugins are read, so
    // MWSE's answer holds every light record. No check runs before that. While the game reads
    // its plugins, a check would send the records that it has at that second, a part of them,
    // and the helper would take the others as records that the game does not have.
    static bool lightRecordsWhole = false;

    // Asks MWSE for the game's light records and sends them when its answer differs from its
    // last answer, or with no compare when `always` is set. `when` names the caller in the log.
    //
    // The compare is over the answer as MWSE gives it: for each record the address of its id,
    // its radius, its colour and its flags. So a check that finds no change reads no id text
    // and builds nothing. Limit: it does not see a record that was freed while another one,
    // with the same values and another id, was made at its address. The load of a game sends
    // always, so such a record is right again after it. [I] a record keeps the address of its
    // id for its life, and nothing changes the text of an id in place.
    static void checkLightRecords(const char* when, bool always) {
        static std::vector<MwseNative::LightRecord> records;
        static std::vector<MwseNative::LightRecord> lastRecords;

        if (!lightRecordsWhole) {
            return;
        }
        lightRecordsCheckedAt = GetTickCount64();

        LARGE_INTEGER frequency, start, queried, compared, built;
        QueryPerformanceFrequency(&frequency);
        QueryPerformanceCounter(&start);
        if (!MwseNative::queryLightRecords(records)) {
            return;
        }
        QueryPerformanceCounter(&queried);

        // Before the game read its plugins it has no light record. A record 13 with no
        // record in it would tell the helper that no lamp has a record.
        if (records.empty()) {
            return;
        }

        const bool same = records.size() == lastRecords.size()
            && memcmp(records.data(), lastRecords.data(), records.size() * sizeof(MwseNative::LightRecord)) == 0;
        QueryPerformanceCounter(&compared);
        if (same && !always) {
            return;
        }
        lastRecords = records;

        size_t length = 8;
        for (const auto& record : records) {
            const size_t idLength = record.id ? strlen(record.id) : 0;
            length += 16 + ((idLength + 3) & ~size_t(3));
        }

        const UINT count = static_cast<UINT>(records.size());
        if (length >= StreamRecordLimit) {
            LOG::logline("!! wgpu renderer: %u light records make a record of %u bytes, too long for the stream: the distant lamps keep the values of the distant land file",
                count, static_cast<UINT>(length));
            return;
        }

        std::vector<BYTE> data(length);
        const UINT version = 1;
        memcpy(data.data(), &version, 4);
        memcpy(data.data() + 4, &count, 4);
        size_t at = 8;
        for (const auto& record : records) {
            const UINT idLength = record.id ? static_cast<UINT>(strlen(record.id)) : 0;
            memcpy(data.data() + at, &record.radius, 4);
            memcpy(data.data() + at + 4, record.color, 4);
            memcpy(data.data() + at + 8, &record.flags, 4);
            memcpy(data.data() + at + 12, &idLength, 4);
            if (idLength != 0) {
                memcpy(data.data() + at + 16, record.id, idLength);
            }
            at += 16 + ((idLength + 3) & ~size_t(3));
        }
        QueryPerformanceCounter(&built);
        sendToRenderer(LightRecordsId, data.data(), static_cast<UINT>(data.size()));

        const double milliseconds = 1000.0 / double(frequency.QuadPart);
        LOG::logline("-- wgpu renderer: light records sent (%s): %u records, %u bytes; the query %.3f ms, the compare %.3f ms, the build %.3f ms",
            when, count, static_cast<UINT>(data.size()),
            double(queried.QuadPart - start.QuadPart) * milliseconds,
            double(compared.QuadPart - queried.QuadPart) * milliseconds,
            double(built.QuadPart - compared.QuadPart) * milliseconds);
    }

    // The place of the player goes to the helper (record 10): it streams the distant land
    // there, and says when the distant statics around the player are there (its arrival, the
    // event distantLandReady "arrived"; Deviceless::message). The interior name is empty for
    // the exterior.
    // The last record 10, for a restart of the helper before its answer (restarted).
    static Prefetch lastPrefetch = {};
    static bool prefetchSent = false;

    static void sendPrefetch(const float position[3], const char* interiorName) {
        Prefetch prefetch = {};
        prefetch.version = 1;
        prefetch.serial = ++waitSerial;
        std::memcpy(prefetch.position, position, sizeof(prefetch.position));
        std::strncpy(prefetch.interiorName, interiorName, sizeof(prefetch.interiorName) - 1);
        distantLandArrived = false;
        lastPrefetch = prefetch;
        prefetchSent = true;
        sendToRenderer(PrefetchId, &prefetch, sizeof(prefetch));
    }

    // The name of a cell in record 10: the name of an interior, also of one that behaves as an
    // exterior; empty for the exterior.
    static const char* prefetchName(const TES3::Cell* cell) {
        return (cell && cell->getIsInterior() && cell->name) ? cell->name : "";
    }

    // A cell as text for a log line: the name of an interior, or the grid of an exterior.
    static void describeCell(const TES3::Cell* cell, char* out, size_t size) {
        if (cell == nullptr) {
            std::snprintf(out, size, "none");
        } else if (cell->getIsInterior()) {
            std::snprintf(out, size, "interior '%s'", cell->name ? cell->name : "");
        } else {
            std::snprintf(out, size, "exterior (%d, %d)", cell->variantData.exterior.gridX, cell->variantData.exterior.gridY);
        }
    }

    // The wait of a game load, in the engine's own loading bar, which is up: until the helper's
    // answer for the place of the last record 10, or WaitLimitMs. It moves the bar, shows its
    // own label there and puts the engine's label back after. It never opens or closes a
    // loading bar: in play that left the interface hidden (W648). The frames of the bar go to
    // the helper, and the plugin gives the answer of the helper at their end.
    static void waitInEngineBar(MWBridge* mwBridge, const float position[3], const char* interiorName) {
        std::string savedLabel;
        const bool labelSaved = mwBridge->getLoadingBarLabel(savedLabel);
        if (labelSaved) {
            char label[64];
            const char* loadingMessage = *(const char**)mwBridge->getGMSTPointer(602);
            int firstWordLength = 0;
            for (const char* c = loadingMessage; *c && *c != ' '; ++c) {
                ++firstWordLength;
            }
            std::snprintf(label, sizeof(label), "%.*s distant land...", firstWordLength, loadingMessage);
            mwBridge->setLoadingBarLabel(label);
        }

        const bool barBefore = mwBridge->isLoadingBar();
        const DWORD start = GetTickCount();
        const unsigned presentsBefore = presentCount;
        while (!distantLandArrived && !helperEnded.load()) {
            const DWORD waited = GetTickCount() - start;
            if (waited >= WaitLimitMs) {
                break;
            }
            mwBridge->updateLoadingScreen(100.0f * float(waited) / float(WaitLimitMs));
            Sleep(10);
        }
        const char* outcome = distantLandArrived ? "" : (helperEnded.load() ? ": the helper has ended" : ": no answer in time");
        LOG::logline("-- wgpu renderer: the load waited %u ms (%u frames of the loading bar, a bar before: %d) for the distant land at (%.0f, %.0f, %.0f) in '%s'%s",
                     unsigned(GetTickCount() - start), presentCount - presentsBefore, barBefore ? 1 : 0, position[0], position[1], position[2],
                     interiorName, outcome);
        if (labelSaved) {
            mwBridge->setLoadingBarLabel(savedLabel.c_str());
            mwBridge->renderLoadingFrame();
        }
    }

    // The place that event 3 of the last game load sent: its event 5 sends the place again
    // only when the engine put the player at another place.
    struct GameLoadPlace {
        bool sent = false;
        const TES3::Cell* cell = nullptr;
        float position[3] = {};
    };
    static GameLoadPlace gameLoadPlace;

    // Event 3 of a game load: the place goes to the helper before the engine moves the player
    // there, and with distant_land.wait_on_load the load waits in the engine's loading bar. The
    // place is the position of the player's reference and the starting cell of the load (W648
    // (b), addendum 1). With no starting cell, nothing goes here, and event 5 sends the place
    // with no wait.
    static void sendGameLoadPlace(MWBridge* mwBridge) {
        gameLoadPlace = {};
        float position[3] = {};
        const TES3::Cell* cell = nullptr;
        if (!mwBridge->tryGetGameLoadPlace(position, cell)) {
            LOG::logline("-- wgpu renderer: no starting cell or no position of the player at the resolve of the ids; the place goes at the move, with no wait");
            return;
        }
        const char* interiorName = prefetchName(cell);
        sendPrefetch(position, interiorName);
        gameLoadPlace.sent = true;
        gameLoadPlace.cell = cell;
        std::memcpy(gameLoadPlace.position, position, sizeof(position));

        char cellText[96];
        describeCell(cell, cellText, sizeof(cellText));
        LOG::logline("-- wgpu renderer: the place of the game load at the resolve of the ids: (%.0f, %.0f, %.0f), the starting cell: %s",
                     position[0], position[1], position[2], cellText);
        if (!Configuration.DistantLandWaitOnLoad) {
            return;
        }
        if (!mwBridge->isLoadingBar()) {
            LOG::logline("-- wgpu renderer: no wait: the engine's loading bar is down");
            return;
        }
        waitInEngineBar(mwBridge, position, interiorName);
    }

    // Event 5 of a game load: the engine moved the player to the loaded place. No wait. The
    // place goes again, with no wait, when it is not the place that event 3 sent: none was
    // sent, or another cell, or another position (a new game can have a stale starting cell
    // at event 3).
    static void checkGameLoadPlace(MWBridge* mwBridge, const TES3::Cell* cell) {
        const GameLoadPlace sent = gameLoadPlace;
        gameLoadPlace = {};
        float position[3] = {};
        if (!mwBridge->tryGetPlayerPosition(position)) {
            LOG::logline("-- wgpu renderer: no position of the player after the load");
            return;
        }
        const auto near = [](float a, float b) { return a - b <= 1.0f && b - a <= 1.0f; };
        const bool same = sent.sent && sent.cell == cell && near(position[0], sent.position[0])
                          && near(position[1], sent.position[1]) && near(position[2], sent.position[2]);
        char cellText[96];
        describeCell(cell, cellText, sizeof(cellText));
        if (same) {
            LOG::logline("-- wgpu renderer: the place of the game load at the move: (%.0f, %.0f, %.0f) in %s, as sent at the resolve of the ids",
                         position[0], position[1], position[2], cellText);
            return;
        }
        sendPrefetch(position, prefetchName(cell));
        LOG::logline("-- wgpu renderer: the place of the game load at the move: (%.0f, %.0f, %.0f) in %s is not the place sent at the resolve of the ids; sent again, with no wait",
                     position[0], position[1], position[2], cellText);
    }

    // A move in play (a door, a travel, Recall, coc, a script's move) to a far place: the place
    // goes to the helper, with no wait and no loading bar, as in MGE XE G7. The distant land
    // streams in (W648).
    static void sendPlaceOfMove(MWBridge* mwBridge, const TES3::Cell* cell) {
        float position[3] = {};
        if (!mwBridge->tryGetPlayerPosition(position)) {
            LOG::logline("-- wgpu renderer: no position of the player after the move");
            return;
        }
        const char* interiorName = prefetchName(cell);
        sendPrefetch(position, interiorName);
        if (Configuration.DistantLandWaitOnLoad) {
            LOG::logline("-- wgpu renderer: no wait: a move in play; the distant land at (%.0f, %.0f, %.0f) in '%s' streams in",
                         position[0], position[1], position[2], interiorName);
        }
    }

    // The game resolved the objects of a save or of a new game, in its load, with the engine's
    // loading bar up. The engine has not moved the player yet, but the place of the load is
    // known: the place goes to the helper, and the load waits here (sendGameLoadPlace).
    // MWSE's native event 3, taken in DllMain. It acts only after the game's load in the first
    // frame (MWBridge loaded), the point where it was taken before: a call before that load
    // (the game's start resolves its ids too) changes nothing.
    static void __cdecl onGameIdsResolved() {
        static unsigned count = 0;
        if (!Session::wgpu()) {
            return;
        }
        // The engine resolves its ids at the load or the start of a game, and at its own start
        // only when Morrowind.ini names a starting cell: always after it read its plugins.
        lightRecordsWhole = true;
        if (!MWBridge::get()->IsLoaded()) {
            return;
        }
        ++count;
        LOG::logline("-- wgpu renderer: the game's ids were resolved (%u): the vis groups are loaded; the engine's loading bar: %d",
                     count, MWBridge::get()->isLoadingBar() ? 1 : 0);
        checkLightRecords("the resolve of the game's ids", false);
        loadVisGroups();
        DistantLand::resolveDynamicVisGroups();
        visGroupsUnsent = true;
        gameLoaded = true;
        sendGameLoadPlace(MWBridge::get());
    }

    // A move to a place whose distant statics the helper may not have: from or to an
    // interior, or across more than one exterior cell. A move to a neighbour cell streams as a
    // walk across the border does.
    static bool isFarMove(const TES3::Cell* from, const TES3::Cell* to) {
        if (!from || !to) {
            return true;
        }
        if (from->getIsInterior() || to->getIsInterior()) {
            return from != to;
        }
        const auto& a = from->variantData.exterior;
        const auto& b = to->variantData.exterior;
        return std::abs(a.gridX - b.gridX) > 1 || std::abs(a.gridY - b.gridY) > 1;
    }

    // The player changed cell through the engine's cell change (MWSE's native event 5): a
    // teleport (a door, a travel, coc, Recall), or the move to the place of a loaded save.
    // The engine's loading bar is down here, also in the load of a game. The engine has drawn
    // no frame of the new place yet.
    static void __cdecl onPlayerCellChanged(const void* previousCell, const void* cell, bool gameLoad) {
        auto mwBridge = MWBridge::get();
        if (!Session::wgpu() || !mwBridge->IsLoaded()) {
            return;
        }
        // A mod can change the light records after the plugins are read, and at a load.
        checkLightRecords(gameLoad ? "the load of a game" : "a teleport or a door", gameLoad);
        const auto to = static_cast<const TES3::Cell*>(cell);
        if (gameLoad) {
            lightRecordsCheckDue = true;
            checkGameLoadPlace(mwBridge, to);
            return;
        }
        if (isFarMove(static_cast<const TES3::Cell*>(previousCell), to)) {
            sendPlaceOfMove(mwBridge, to);
        }
    }

    // The messages of the helper. 1: the distant land, version 1, then the reason
    // (DistantLandReady::Reason), then the number of the wait it answers (0 for none).
    // MESSAGE_DISTANT_LAND in mgeHost64/src/renderer.rs.
    const char* listenNeededEvents() {
        if (!MwseNative::listenGameIdsResolved(&onGameIdsResolved)) {
            return "the event of the resolve of the game's ids";
        }
        if (!MwseNative::listenPlayerCellChanged(&onPlayerCellChanged)) {
            return "the event of the player's change of cell";
        }
        return nullptr;
    }

    void message(unsigned id, const void* data, unsigned length) {
        static const unsigned DistantLandId = 1;
        // The plugin's own message, no bytes: a new helper took over the stream after a failure
        // (W849; nirender src/stream_format.rs, MESSAGE_STREAM_RESTARTED). The plugin's own
        // messages start at 0x100.
        static const unsigned StreamRestartedId = 0x100;
        // The plugin's own message, no bytes: the helper has ended (W869; nirender
        // src/stream_format.rs, MESSAGE_STREAM_ENDED).
        static const unsigned StreamEndedId = 0x101;
        if (id == StreamEndedId) {
            helperEnded.store(true);
            return;
        }
        if (id == StreamRestartedId) {
            helperEnded.store(false);
            restartPending.store(true);
            return;
        }
        if (id == DistantLandId && length >= 8) {
            UINT words[3] = {};
            std::memcpy(words, data, length >= 12 ? 12 : 8);
            if (words[0] == 1 && (words[1] == DistantLandReady::Loaded || words[1] == DistantLandReady::Arrived)) {
                DistantLand::helperLandLoaded |= words[1] == DistantLandReady::Loaded;
                DistantLandReady::push(static_cast<DistantLandReady::Reason>(words[1]));
                distantLandArrived |= words[1] == DistantLandReady::Arrived && words[2] != 0 && words[2] == waitSerial;
            }
        }
    }

    static void scanVisGroups(MWBridge* mwBridge) {
        void* playerCell = mwBridge->getPlayerCell();
        if (!DistantLand::isVisGroupScanDue(playerCell)) {
            return;
        }
        DistantLand::lastDistantVisCell = playerCell;
        DistantLand::visGroupsDeferred = false;

        auto& groups = DistantLand::dynamicVisGroups;
        bool changed = visGroupsUnsent;
        LARGE_INTEGER start, end;
        QueryPerformanceCounter(&start);
        for (auto& vis : groups) {
            // An object that the game does not have leaves its group shown.
            if (!vis.gameObject) {
                continue;
            }
            const bool enable = DistantLand::isVisGroupShown(vis);
            if (enable != vis.enabled) {
                vis.enabled = enable;
                changed = true;
            }
        }
        QueryPerformanceCounter(&end);
        DistantLand::logWorkerStalls(groups.size(), end.QuadPart - start.QuadPart);
        if (!changed || groups.empty()) {
            return;
        }
        visGroupsUnsent = false;

        std::vector<unsigned char> record(8 + groups.size(), 0);
        const UINT head[2] = { 1, static_cast<UINT>(groups.size()) };
        std::memcpy(record.data(), head, sizeof(head));
        for (size_t i = 0; i < groups.size(); ++i) {
            // The group 0 is not a group: its statics are always shown.
            record[8 + i] = (i == 0 || groups[i].enabled) ? 1 : 0;
        }
        sendToRenderer(VisGroupsId, record.data(), static_cast<UINT>(record.size()));
    }

    // A new helper took over after a failure (W849, verdict 1273 C1): it has the records that
    // the stream keeps, and not the ones that MGE XE sends on a change. The settings and the
    // shader states go again at this Present, the helper loads its distant land again, and the
    // place of a load whose answer did not come goes again with a new number. A picture request
    // that the helper before did not answer is lost: the line counts the ones of the last 15 s,
    // the most time that the failure path takes before a restart.
    static void restarted() {
        settingsSent = false;
        const unsigned shaders = PostShaders::markAllChanged();
        DistantLand::helperLandLoaded = false;
        const bool placeAgain = prefetchSent && !distantLandArrived;
        if (placeAgain) {
            sendPrefetch(lastPrefetch.position, lastPrefetch.interiorName);
        }
        LOG::logline("-- wgpu renderer: a new helper took over after a failure: the settings and %u shader states go again, and it loads the distant land again; the place of a load: %s (number %u); picture requests sent in the last 15 s, lost if the helper before did not answer them: %u",
                     shaders, placeAgain ? "sent again" : "none open", placeAgain ? waitSerial : 0u, picturesSentWithin(15000));
    }

    // The game showed a frame. The size is that of its back buffer.
    void present(unsigned width, unsigned height) {
        ++presentCount;
        mainThreadId.store(GetCurrentThreadId(), std::memory_order_relaxed);
        prepare();
        if (restartPending.exchange(false)) {
            restarted();
        }
        MGEhud::setScreenSize(width, height);

        auto mwBridge = MWBridge::get();
        if (!mwBridge->IsLoaded() && mwBridge->CanLoad()) {
            // The old proxy device had patches at its first Present for its drawing (distant
            // land, alpha scenes, water mark, light limit). None was for this mode.
            mwBridge->Load();
            LOG::logline("-- wgpu renderer: the game is loaded, the frame logic of Numidium runs from the stream");
            // The wgpu renderer takes all lights of a node, with no capability of the device:
            // it asks MWSE for 48 lights of a node's own (the owner: "we could match 48 in the
            // active cell with wgpu"). It has no patch of the game's code of its own: refused,
            // a node keeps the engine's 7 (D424, "fail safely").
            unsigned lightLimitAsked = 0;
            unsigned lightLimit = 7;
            if (Configuration.ExpandedLightLimit) {
                lightLimitAsked = 48;
                if (MwseNative::requestLightLimit(lightLimitAsked)) {
                    lightLimit = lightLimitAsked;
                    LOG::logline("-- wgpu renderer: light limit %u (a node's own lights), through MWSE", lightLimit);
                } else {
                    LOG::logline("!! wgpu renderer: light limit %u asked, the engine's limit stays (7 unless another module changed it): MWSE refused the request", lightLimitAsked);
                }
            } else {
                LOG::logline("-- wgpu renderer: light limit 7 (a node's own lights): the setting ExpandedLightLimit is off");
            }
            sendLightSettings(mwBridge, lightLimitAsked, lightLimit);
            hookLightAttachRadius();
            hookMapTileSource();
            // As the old proxy device did at its first scene of the loaded game.
            StatusOverlay::setStatus(NUMIDIUM_VERSION_TEXT);
            if (Configuration.UIScale != 1.0f) {
                mwBridge->setUIScale(Configuration.UIScale);
            }
        }
        if (mwBridge->IsLoaded()) {
            updateFrameLogic(mwBridge);
            hookLightAttachRadius();
            // The menu background video, as the old proxy device's Present ran it; its frames
            // go to the helper as the game's films do.
            VideoPatch::monitorStreamed(width, height);
            scanVisGroups(mwBridge);
            if (lightRecordsCheckDue) {
                lightRecordsCheckDue = false;
                checkLightRecords("the first frame after a load", false);
            } else if (GetTickCount64() - lightRecordsCheckedAt >= LightRecordsCheckInterval) {
                checkLightRecords("the check of each second", false);
            }
            if (Configuration.ScreenFOV > 0) {
                mwBridge->SetFOV(Configuration.ScreenFOV);
            }
            if (!environmentSent) {
                sendEnvironment(mwBridge);
                sendWeather(mwBridge);
            }
            PostShaders::sendShaderStates();
        }
        environmentSent = false;
        sendSettings();
        sendPictureRequests();
        sendReload();
        WaterLooks::sendToRenderer();
        StatusOverlay::sendToRenderer();
    }

    // The game sets its view or its projection. The matrix is changed in place, as the
    // old proxy device did in SetTransform: the camera effects on the view of the world,
    // and the zoom on the projection of the world.
    void transform(unsigned state, D3DMATRIX* matrix, bool targetIsBackBuffer) {
        prepare();
        if (!targetIsBackBuffer || !matrix) {
            return;
        }
        if (state == D3DTS_VIEW) {
            if (mainView) {
                D3DXMATRIX view = *matrix;
                view *= camEffectsMatrix;
                *matrix = view;
            }
        } else if (state == D3DTS_PROJECTION && mainView && (Configuration.MGEFlags & ZOOM_ASPECT)) {
            matrix->_11 *= Configuration.CameraEffects.zoom;
            matrix->_22 *= Configuration.CameraEffects.zoom;
        }
    }

    // The Click of a camera starts (the plugin, at the renderer's SetCameraData, before the
    // view of the camera goes to the device), with the plugin's scene packet. The main view
    // and the eye come from it and from the camera object it names, not from a pattern of
    // the view matrix. NiCamera: kWorldDir at +0xDC (nirender src/gen/layouts.rs).
    void sceneBegin(MgeLinkSceneV2* scene) {
        const unsigned kind = scene->kind;
        // The plugin calls this from its own hook of SetCameraData, so the frustum is written
        // here before the renderer reads it, as the hook of the Direct3D 9 path did.
        const auto niCamera = reinterpret_cast<NI::Camera*>(uintptr_t(scene->camera));
        CameraFov::atClick(niCamera);
        mainView = niCamera && CameraFov::lastClickFollows();
        auto mwBridge = MWBridge::get();
        if (kind == MGE_LINK_SCENE_WORLD && scene->camera) {
            // The packet has the camera's position for every camera (MgeLinkSceneV2).
            const auto camera = reinterpret_cast<const unsigned char*>(uintptr_t(scene->camera));
            const auto direction = reinterpret_cast<const float*>(camera + 0xDC);
            for (int i = 0; i < 3; ++i) {
                eye[i] = float(scene->cameraOrigin[i]);
                look[i] = direction[i];
            }
            lookSet = true;
            // The environment of this frame, before its world draws: from Present it reached
            // the helper one frame late.
            if (mwBridge->IsLoaded()) {
                sendEnvironment(mwBridge);
                sendWeather(mwBridge);
                environmentSent = true;
            }
        }
        // The fog colour of the scattering for the draws of the main view in the back buffer, as
        // DistantLand::adjustFog gives it to the game at the start of a scene.
        const bool backBuffer = (scene->flags & MGE_LINK_SCENE_BACK_BUFFER) != 0;
        if (mainView && backBuffer && scatterFogValid && mwBridge->IsLoaded()) {
            mwBridge->setScenegraphFogCol(scatterFogColour);
        }
    }

    void lookDirection(float out[3]) {
        for (int i = 0; i < 3; ++i) {
            out[i] = lookSet ? look[i] : 0.0f;
        }
    }
}
