
#include "userhud.h"
#include "morrowindbsa.h"
#include "proxydx/d3d8header.h"

#include <unordered_map>
#include <string>
#include <vector>



static D3DVIEWPORT9 vp;

IDirect3DDevice9* MGEhud::device = 0;
MGEhud::Element MGEhud::elements[MGEhud::max_elements];

static std::vector<MGEhud::hud_id> elements_free;
static std::unordered_map<std::string, MGEhud::hud_id> element_names;



// Without a device the size comes from the stream of the nirender plugin.
void MGEhud::setScreenSize(unsigned width, unsigned height) {
    if (!device) {
        vp.Width = width;
        vp.Height = height;
    }
}

int MGEhud::getScreenWidth() {
    return vp.Width;
}

int MGEhud::getScreenHeight() {
    return vp.Height;
}

void MGEhud::reset() {
    for (auto& i : element_names) {
        MGEhud::free(i.second);
    }

    element_names.clear();
    elements_free.clear();

    for (int i = max_elements; i-- > 0; ) {
        elements_free.push_back(i);
    }
}

MGEhud::hud_id MGEhud::load(const char* name, const char* texture) {
    if (!device) {
        // No device, no HUD: the wgpu renderer mode.
        return MGEhud::invalid_hud_id;
    }
    hud_id hud = resolveName(name);

    if (hud == MGEhud::invalid_hud_id) {
        hud = elements_free.back();
        elements_free.pop_back();
        element_names[name] = hud;
    }

    Element* e = &elements[hud];
    e->enabled = false;
    e->x = e->y = 0;
    e->xscale = e->yscale = 1.0;
    e->texture = 0;

    setTexture(hud, texture);
    return hud;
}

MGEhud::hud_id MGEhud::resolveName(const char* name) {
    auto i = element_names.find(name);
    if (i != element_names.end()) {
        return i->second;
    }

    return MGEhud::invalid_hud_id;
}

void MGEhud::free(hud_id hud) {
    Element* e = &elements[hud];

    if (e->texture) {
        e->texture->Release();
    }

    e->enabled = false;
    e->texture = 0;
    e->textureFilename.clear();
}

bool MGEhud::getEnabled(hud_id hud) {
    Element* e = &elements[hud];
    return e->enabled;
}

void MGEhud::setEnabled(hud_id hud, bool enable) {
    Element* e = &elements[hud];
    e->enabled = enable;
}

void MGEhud::setPosition(hud_id hud, float x, float y) {
    Element* e = &elements[hud];
    e->x = x;
    e->y = y;
}

void MGEhud::setScale(hud_id hud, float xscale, float yscale) {
    Element* e = &elements[hud];
    e->xscale = xscale;
    e->yscale = yscale;
}

void MGEhud::setFullscreen(hud_id hud) {
    Element* e = &elements[hud];

    e->x = e->y = 0;
    e->xscale = vp.Width / e->w;
    e->yscale = vp.Height / e->h;
}

void MGEhud::setTexture(hud_id, const char*) {
    // No device: the wgpu renderer mode loads no HUD texture here, and Direct3D 9 is gone (W327).
}

// The API and the script instructions still call the functions of the HUD effects. Each does
// nothing: no HUD element has an effect (W700).
void MGEhud::setEffect(hud_id, const char*) {
}

void MGEhud::setEffectInt(hud_id, const char*, int) {
}

void MGEhud::setEffectFloat(hud_id, const char*, float) {
}

void MGEhud::setEffectVec4(hud_id, const char*, const float*) {
}
