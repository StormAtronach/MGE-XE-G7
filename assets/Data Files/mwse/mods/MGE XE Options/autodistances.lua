--[[
	The automatic distances in the game menu.

	The setup program (MGEXEgui) owns the switch and the mode: gui.auto_distances and
	gui.auto_distance_mode in mgeXE.toml. The menu shows them and does not change them. While
	the switch is on, a change of the mode's input (the draw distance, or the above-water fog
	range) sets the other distances by the setup program's own rule. d3d8.dll gives both
	through LuaJIT's FFI, as it gives the horizon parameters:

	- MGE_AutoDistanceState: the switch and the mode, as the loaded mgeXE.toml holds them.
	- MGE_AutoDistances: the derived distances of a mode for the player's inputs. It returns
	  the values and sets nothing; the menu sets them through its own setters.

	A d3d8.dll without these exports gives the switch as off: then every distance is the
	player's.
]]--

local this = {}

local ffi = require("ffi")

-- cdef is global to the LuaJIT state; a second definition after a reload of the module fails
-- and is ignored.
pcall(ffi.cdef, [[
	typedef struct {
		float drawDistance;
		float nearStaticEnd;
		float farStaticEnd;
		float veryFarStaticEnd;
		float aboveWaterFogStart;
		float aboveWaterFogEnd;
		float belowWaterFogStart;
		float belowWaterFogEnd;
		float interiorFogStart;
		float interiorFogEnd;
	} MgeAutoDistances;
	uint32_t MGE_AutoDistanceState(uint32_t* enabled, uint32_t* mode);
	uint32_t MGE_AutoDistances(uint32_t mode, float drawDistance, float aboveWaterFogStart,
		float aboveWaterFogEnd, MgeAutoDistances* out);
]])

local d3d8 = nil
do
	local ok, lib = pcall(ffi.load, "d3d8")
	-- Both exports must be there: an older d3d8.dll fails here rather than in the menu.
	if ok and pcall(function() return lib.MGE_AutoDistanceState, lib.MGE_AutoDistances end) then
		d3d8 = lib
	end
end

-- The names of the derived values, in the order of MgeAutoDistances. Each one is also the
-- field of mge.distantLandRenderConfig that holds the value.
this.fields = {
	"drawDistance",
	"nearStaticEnd",
	"farStaticEnd",
	"veryFarStaticEnd",
	"aboveWaterFogStart",
	"aboveWaterFogEnd",
	"belowWaterFogStart",
	"belowWaterFogEnd",
	"interiorFogStart",
	"interiorFogEnd",
}

-- The player's inputs of each mode: 0 by the draw distance, 1 by the fog end, 2 by the fog end
-- with no pop-in.
local inputs = {
	[0] = { drawDistance = true },
	[1] = { aboveWaterFogStart = true, aboveWaterFogEnd = true },
	[2] = { aboveWaterFogStart = true, aboveWaterFogEnd = true },
}

-- The switch and the mode: `on` (true or false) and `mode` (0 to 2). d3d8 reads them from the
-- document that it loaded at its start or at the last mge.loadConfig(); a value that the setup
-- program saves while the game runs shows only after one of those.
function this.state()
	if not d3d8 then
		return { on = false, mode = 0 }
	end
	local enabled = ffi.new("uint32_t[1]")
	local mode = ffi.new("uint32_t[1]")
	if d3d8.MGE_AutoDistanceState(enabled, mode) ~= 0 then
		return { on = false, mode = 0 }
	end
	return { on = enabled[0] ~= 0, mode = math.min(tonumber(mode[0]), 2) }
end

-- True when `field` is set by the rule in `state`; the menu then shows it and does not let the
-- player change it.
function this.derives(state, field)
	return state.on and not inputs[state.mode][field] and table.find(this.fields, field) ~= nil
end

-- True when a change of `field` makes the rule run in `state`.
function this.isInput(state, field)
	return state.on and inputs[state.mode][field] == true
end

-- The derived values for the current inputs, by field; nil when the rule refuses them.
function this.derive(state)
	if not d3d8 then
		return nil
	end
	local config = mge.distantLandRenderConfig
	local out = ffi.new("MgeAutoDistances")
	local status = d3d8.MGE_AutoDistances(state.mode, config.drawDistance, config.aboveWaterFogStart,
		config.aboveWaterFogEnd, out)
	if status ~= 0 then
		return nil
	end
	local values = {}
	for _, field in ipairs(this.fields) do
		values[field] = tonumber(out[field])
	end
	return values
end

return this
