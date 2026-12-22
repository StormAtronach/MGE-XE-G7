#pragma once

#include "proxydx/d3d8interface.h"
#include "mge_render_link.h"



// The points of a frame for the mode without a device (runtime.renderer_wgpu).
namespace Deviceless {
    void present(unsigned width, unsigned height);
    // The wgpu renderer mode is on: the game showed a frame without a device of MGE XE.
    bool active();
    // Asks the renderer for a picture file of the next frame, with or without the
    // interface of the game. The format is that of the extension of the path.
    void requestPicture(const char* path, bool withUI);
    // Asks the renderer to read the core-mod files again (mge.reloadDistantLand). The next
    // frame sends the request.
    void requestReload();
    // True on the thread of the game's Present, the main thread; false before the first Present.
    bool onMainThread();
    void transform(unsigned state, D3DMATRIX* matrix, bool targetIsBackBuffer);
    // The Click of a camera starts: the plugin's scene packet (its contract,
    // mge_render_link.h). Writes the fog colour that MGE XE gives the scene into the cell's fog property.
    void sceneBegin(MgeLinkSceneV2* scene);
    // The direction that the world camera looks in, at the Click of the last world scene
    // (NiCamera kWorldDir). The camera effects of transform, a roll about the view's z axis and
    // a shake along its x axis, do not change this direction. Zeros before the first world scene.
    void lookDirection(float out[3]);
    // A message of the extension in the helper (Extension::messages of the crate).
    void message(unsigned id, const void* data, unsigned length);
    // The build of this d3d8.dll and the format of its records, for the helper's check.
    void sendHello();
    // Takes the two events of MWSE that the wgpu renderer needs: the resolve of the game's ids
    // and the player's change of cell. DllMain asks it, before the path is chosen. Returns the
    // name of the event that MWSE refused, or null when both are taken.
    const char* listenNeededEvents();
}
