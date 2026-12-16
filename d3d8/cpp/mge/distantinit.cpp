
#include "proxydx/d3d8header.h"
#include "support/log.h"
#include "configuration.h"
#include "distantland.h"
#include "distantlandready.h"
#include "distantshader.h"
#include "dlformat.h"
#include "dlmapping.h"
#include "postshaders.h"
#include "mwbridge.h"
#include "mwpatches.h"
#include "mgeversion.h"

#include "statusoverlay.h"
#include "ipc/dlshare.h"
#include "support/timing.h"
#include <memory>
#include <optional>
#include <array>
#include <algorithm>
#include <cmath>
#include <cctype>
#include <cstdio>
#include <cstring>
#include <cstdlib>
#include <limits>



using std::string;
using std::string_view;
using std::vector;


std::vector<DistantLand::DynamicVisGroup> DistantLand::dynamicVisGroups;
void* DistantLand::lastDistantVisCell;
bool DistantLand::visGroupsDeferred = false;

RGBVECTOR DistantLand::atmOutscatter(0.07, 0.36, 0.76);
RGBVECTOR DistantLand::atmInscatter(0.25, 0.38, 0.48);
D3DXVECTOR4 DistantLand::atmSkylightScatter(0.4456, 0.6194, 1.0, 0.44);
