--[[
	Changes of the distant land while the game runs, for mods:

		local distantLand = include("distantLand")
		if distantLand then
			distantLand.hide(reference)
			distantLand.show(reference)

			local handle = distantLand.add({
				position = reference.position,
				orientation = reference.orientation,
				scale = reference.scale,
				mesh = reference.object.mesh,
				light = { radius = 512, color = { 255, 150, 40 } },
				smoke = true,
				clearGrass = 300,
			})
			distantLand.remove(handle)
		end

	The changes belong to the save: this module keeps them in tes3.player.data and sends them to the
	renderer after each change and after each load. A mod calls it once for each change, and only
	while a game is loaded.

	A mesh must be declared for the generator of the distant land, in the metadata file of the mod:

		[tools.mge-xe.distantland]
		addable_meshes = ["ashfall/tent/tent_base.nif"]

	Only the exterior has a layer.
]]--

local ffi = require("ffi")

pcall(ffi.cdef, [[
	void MGE_DistantLandLayerSet(const char* text, unsigned int length);
]])

local d3d8 = nil
do
	local ok, lib = pcall(ffi.load, "d3d8")
	if ok and pcall(function() return lib.MGE_DistantLandLayerSet end) then
		d3d8 = lib
	end
end
if not d3d8 then
	-- Without the renderer, include("distantLand") gives nil.
	error("distantLand: this build of MGE XE has no MGE_DistantLandLayerSet")
end

local this = {}

-- The smoke of a fire in the distant land.
local FIRE_SMOKE = 0.5

--- The changes of the loaded save. `hidden` has the plugin objects by "<plugin>:<number>", and `added`
--- the entries of `add` by their handles.
local function layerOfSave()
	local data = tes3.player and tes3.player.data
	if not data then
		error("distantLand: no game is loaded", 3)
	end
	data.distantLand = data.distantLand or { hidden = {}, added = {}, lastHandle = 0 }
	return data.distantLand
end

local function numbers(vector)
	return { vector.x or vector[1], vector.y or vector[2], vector.z or vector[3] }
end

-- The plugins in load order. The list stays the same while the game runs.
local plugins = nil

--- The name of a reference that does not depend on the load order, or nil for one that no plugin has.
--- It has the plugin that made the reference (target), not the last one that changed it (source).
local function nameOf(reference)
	plugins = plugins or tes3.getModList()
	local plugin = plugins[reference.targetModId]
	return plugin and ("%s:%d"):format(plugin:lower(), reference.targetFormId)
end

local function textOfLayer()
	local data = tes3.player.data.distantLand
	if not data then
		return ""
	end
	local layer = { hide = {}, add = {}, lights = {}, smoke = {}, grass = {} }
	for name, light in pairs(data.hidden) do
		local source, index = name:match("^(.*):(%d+)$")
		table.insert(layer.hide, {
			source = source,
			index = tonumber(index),
			light = type(light) == "table" and light or nil,
		})
	end
	for _, entry in pairs(data.added) do
		if entry.mesh then
			table.insert(layer.add, {
				mesh = entry.mesh,
				at = entry.position,
				turn = entry.orientation,
				scale = entry.scale,
			})
		end
		if entry.light then
			table.insert(layer.lights, {
				at = entry.light.position,
				radius = entry.light.radius,
				color = entry.light.color,
				flags = entry.light.flags,
			})
		end
		if entry.smoke then
			table.insert(layer.smoke, { at = entry.light and entry.light.position or entry.position, strength = entry.smoke })
		end
		if entry.clearGrass then
			table.insert(layer.grass, { at = { entry.position[1], entry.position[2] }, radius = entry.clearGrass })
		end
	end
	return json.encode(layer)
end

local function send()
	if tes3.player then
		local text = textOfLayer()
		d3d8.MGE_DistantLandLayerSet(text, #text)
	end
end

-- The changes of a frame go to the renderer together, at the start of the next one.
local waiting = false

local function changed()
	if waiting then
		return
	end
	waiting = true
	event.register(tes3.event.enterFrame, function()
		waiting = false
		send()
	end, { doOnce = true })
end

--- The distant land no longer shows the reference, until `show`. For a light, its lamp and its smoke go
--- too. Returns false for a reference that no plugin has, which is not in the distant land.
--- @param reference tes3reference
function this.hide(reference)
	local hidden, name = layerOfSave().hidden, nameOf(reference)
	if not name then
		return false
	end
	if hidden[name] == nil then
		local isLight = reference.object.objectType == tes3.objectType.light
		hidden[name] = isLight and numbers(reference.startingPosition) or true
		changed()
	end
	return true
end

--- The distant land shows the reference again.
--- @param reference tes3reference
function this.show(reference)
	local hidden, name = layerOfSave().hidden, nameOf(reference)
	if name and hidden[name] ~= nil then
		hidden[name] = nil
		changed()
	end
end

--- Adds something to the distant land. Returns its handle, a number that the mod keeps for `remove`.
--- @param params table
---   position: tes3vector3 or {x, y, z}.
---   orientation: as tes3reference.orientation. Default: no turn.
---   scale: default 1.
---   mesh: the path of a declared mesh below Meshes.
---   light: { radius, color = {red, green, blue} from 0 to 255, position = the place of the light }.
---   smoke: true for the smoke of a fire, or its strength from 0 to 1.
---   clearGrass: the radius of a circle on the ground without grass.
function this.add(params)
	assert(type(params) == "table" and params.position, "distantLand.add: a position is needed")
	local data = layerOfSave()
	local entry = {
		position = numbers(params.position),
		orientation = params.orientation and numbers(params.orientation) or { 0, 0, 0 },
		scale = params.scale or 1,
		mesh = params.mesh,
		clearGrass = params.clearGrass,
	}
	if params.light then
		local color = params.light.color
		entry.light = {
			position = numbers(params.light.position or params.position),
			radius = params.light.radius,
			color = { color.r or color[1], color.g or color[2], color.b or color[3] },
			flags = params.light.flags,
		}
	end
	if params.smoke then
		entry.smoke = params.smoke == true and FIRE_SMOKE or params.smoke
	end
	data.lastHandle = data.lastHandle + 1
	data.added[tostring(data.lastHandle)] = entry
	changed()
	return data.lastHandle
end

--- Takes something that `add` put there away. Returns false for a handle that the save does not have.
--- @param handle number
function this.remove(handle)
	local added = layerOfSave().added
	local key = tostring(handle)
	if not added[key] then
		return false
	end
	added[key] = nil
	changed()
	return true
end

-- Before the mods' own functions of the event, so that they find the layer of this save.
event.register(tes3.event.loaded, send, { priority = 1000 })

return this
