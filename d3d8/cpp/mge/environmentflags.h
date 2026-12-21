#pragma once

// The bits of the flags of the environment record (Deviceless::Environment in
// mged3d8device.cpp), the state of the game for a frame. mgeHost64/src/renderer.rs has the same
// names and values (`environment_flag`), and a test there reads this file.
namespace EnvironmentFlag {
    // The fog is exponential.
    constexpr unsigned ExpFog = 1;
    // The camera is under water.
    constexpr unsigned Underwater = 2;
    // 4 is not used since version 10: the plugin's scene record says if the cell is like an
    // exterior.
    // Version 2: the scattering of the atmosphere is on for this frame.
    constexpr unsigned Scatter = 8;
    // The camera is in a water volume: the level of the water is the top of the volume.
    constexpr unsigned InWaterVolume = 16;
    // The camera is in a dry space (MGE_WaterDrySet): it is not under water there.
    constexpr unsigned CameraDry = 32;
    // The game is in a menu.
    constexpr unsigned Menu = 64;
    // The left mouse button was let go in this frame: the picture kept for a menu
    // (runtime.menu_caching) ends after a click.
    constexpr unsigned MouseClick = 128;
    // A game was loaded: the helper starts the prefetch of the distant land and says when it is
    // there.
    constexpr unsigned GameLoaded = 256;
    // Version 11: the engine mixes its sun, ambient and fog colours with underwaterCol by
    // underwaterWeight in this frame (MWBridge::EngineLightUnderwater).
    constexpr unsigned EngineLightUnderwater = 512;
}
