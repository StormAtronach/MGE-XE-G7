
#include "userhud.h"
#include "morrowindbsa.h"
#include "proxydx/d3d8header.h"
#include "support/log.h"

#include <cstdio>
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
    e->effect = 0;
    e->effectFilename.clear();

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

    if (e->effect) {
        e->effect->Release();
    }

    e->enabled = false;
    e->texture = 0;
    e->textureFilename.clear();
    e->effect = 0;
    e->effectFilename.clear();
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

void MGEhud::setEffect(hud_id hud, const char* effectPath) {
    if (!device || hud == MGEhud::invalid_hud_id) {
        return;
    }
    Element* e = &elements[hud];
    char path[MAX_PATH];
    ID3DXBuffer* errors;

    if (e->effect) {
        e->effect->Release();
    }

    e->effect = 0;
    e->effectFilename.clear();

    if (*effectPath) {
        std::snprintf(path, sizeof(path), "Data Files\\shaders\\%s.fx", effectPath);
        HRESULT hr = D3DXCreateEffectFromFile(device, path, 0, 0, D3DXFX_LARGEADDRESSAWARE, 0, &e->effect, &errors);

        if (hr == D3D_OK) {
            LOG::logline("-- HUD shader %s loaded", path);
            e->effectFilename = effectPath;
        } else {
            e->effect = 0;

            LOG::logline("!! HUD shader %s failed to load/compile", path);
            if (errors) {
                LOG::write("!! Shader compile errors:\n");
                LOG::write(reinterpret_cast<const char*>(errors->GetBufferPointer()));
                LOG::write("\n");
                errors->Release();
            }
            LOG::flush();
        }
    }
}

void MGEhud::setEffectInt(hud_id hud, const char* varName, int x) {
    ID3DXEffect* effect = elements[hud].effect;

    if (effect) {
        D3DXHANDLE ehVar = effect->GetParameterByName(0, varName);
        if (ehVar) {
            effect->SetInt(ehVar, x);
        }
    }
}

void MGEhud::setEffectFloat(hud_id hud, const char* varName, float x) {
    ID3DXEffect* effect = elements[hud].effect;

    if (effect) {
        D3DXHANDLE ehVar = effect->GetParameterByName(0, varName);
        if (ehVar) {
            effect->SetFloat(ehVar, x);
        }
    }
}

void MGEhud::setEffectVec4(hud_id hud, const char* varName, const float* v) {
    ID3DXEffect* effect = elements[hud].effect;

    if (effect) {
        D3DXHANDLE ehVar = effect->GetParameterByName(0, varName);
        if (ehVar) {
            effect->SetFloatArray(ehVar, v, 4);
        }
    }
}
