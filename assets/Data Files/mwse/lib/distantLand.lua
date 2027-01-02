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

	Some objects have a switch in the distant land: of several things that are in the files, they show the
	one of its state. The state is a number. It is 0 for all of them until a mod sets it, and it is not a
	part of the save. A switch is one of these:

	- Other meshes for an object. State 0 is the mesh of its plugin. A mod names the others in the same
	  metadata file:

		[tools.mge-xe.distantland.switch_meshes]
		"x/ex_hlaalu_b_01.nif" = "bw/bw_hlaalu_b_01.nif"

	- A NiSwitchNode in a mesh. A mod names the node in its metadata file, with its children in the order of
	  the states. This is the one of Glow in the Dahrk, which is mostly a window:

		[tools.mge-xe.distantland.switch_nodes]
		NightDaySwitch = ["OFF", "ON"]

	The list has the objects of all cells, also where the player has never been:

		for _, switch in ipairs(distantLand.switches()) do
			local meshes = switch.meshes
			if meshes and meshes[1] == "bw\\bw_hlaalu_b_01.nif" then
				distantLand.setSwitch(switch, 1)
			end
		end
]]--

local ffi = require("ffi")

pcall(ffi.cdef, [[
	void MGE_DistantLandLayerSet(const char* text, unsigned int length);
	void MGE_DistantLandSwitchesSet(const char* states, unsigned int count);
]])

local d3d8 = nil
do
	local ok, lib = pcall(ffi.load, "d3d8")
	if ok and pcall(function() return lib.MGE_DistantLandSwitchesSet end) then
		d3d8 = lib
	end
end
if not d3d8 then
	-- Without the renderer, include("distantLand") gives nil.
	error("distantLand: this build of MGE XE has no MGE_DistantLandSwitchesSet")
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

-- The switches of the distant land, or nil before they are read, and the states that the renderer has.
local switches = nil
local sentStates = nil
-- Each switch of this list, and the places in mods that gave something else to `setSwitch`.
local known = {}
local refused = {}

--- The text at the end of usage.data: `switches` has the number of the plugin in `sources`, the number of
--- the reference in the plugin, its place, and the numbers of its pairs in `meshes` from state 1 on, or the
--- name and the number of states of its node.
local function readSwitches()
	local file = io.open("Data Files\\distantland\\statics\\usage.data", "rb")
	if not file then
		return {}
	end
	local size = file:seek("end")
	file:seek("set", size - 4)
	local a, b, c, d = file:read(4):byte(1, 4)
	local length = a + b * 0x100 + c * 0x10000 + d * 0x1000000
	local list = nil
	if length < size - 4 then
		file:seek("set", size - 4 - length)
		list = json.decode(file:read(length))
	end
	file:close()

	for _, mesh in ipairs(list and list.missing or {}) do
		mwse.log("[distantLand] %s is named in switch_meshes, but it is not in the distant land: no file, or nothing to draw. The objects of its pair have no switch.", mesh)
	end

	local found = {}
	for number, entry in ipairs(list and list.switches or {}) do
		local source, index, x, y, z, node, count = unpack(entry)
		local meshes = nil
		if type(node) == "table" then
			count = #node + 1
			meshes = { [0] = list.meshes[node[1]][1] }
			for state, pair in ipairs(node) do
				meshes[state] = list.meshes[pair][2]
			end
		end
		found[number] = {
			name = not meshes and node or nil,
			meshes = meshes,
			states = count,
			source = list.sources[source + 1],
			index = index,
			x = x,
			y = y,
			z = z,
			state = 0,
		}
	end
	return found
end

--- The switches of the exterior, each a table:
---   state: its state, a number from 0.
---   states: how many it has.
---   meshes: the mesh of each state from 0, for an object with other meshes. In lower case, without
---     "meshes\\" at the start.
---   name: the name of the NiSwitchNode, for a switch in a mesh. As in the metadata file.
---   source, index: the plugin of its reference, in lower case, and the number there.
---   x, y, z: the place of the reference.
--- An object can have several switches. The list is another one after the event distantLandReady with the
--- reason "loaded".
function this.switches()
	if not switches then
		switches, known = readSwitches(), {}
		for _, switch in ipairs(switches) do
			known[switch] = true
		end
	end
	return switches
end

local function sendSwitches()
	local states = {}
	for number, switch in ipairs(this.switches()) do
		states[number] = switch.state
	end
	local text = table.concat(states)
	if text ~= sentStates then
		sentStates = text
		d3d8.MGE_DistantLandSwitchesSet(text, #text)
	end
end

local switchesWait = false

--- Why a switch cannot take a state, or nil if it can.
local function refusal(switch, state)
	if type(switch) ~= "table" or not known[switch] then
		return "this is no switch of the distant land that is loaded. Get the list again after distantLandReady"
	elseif type(state) ~= "number" or state % 1 ~= 0 or state < 0 or state >= switch.states then
		return string.format("the switch has the states 0 to %d, not %s", switch.states - 1, tostring(state))
	end
end

--- Sets the state of a switch of `switches`. The states of a frame go to the renderer together. Returns
--- false, with a line in MWSE.log, for something that is no switch of the list and for a state that it does
--- not have. An object without a switch, for example because its mesh is not in the distant land, stays as
--- it is.
--- @param switch table
--- @param state number
--- @return boolean
function this.setSwitch(switch, state)
	local reason = refusal(switch, state)
	if reason then
		-- The place in the mod is the same for all objects of a loop: one line is enough.
		local place = debug.getinfo(2, "Sl")
		place = place and string.format("%s:%d", place.short_src, place.currentline) or "?"
		if not refused[place] then
			refused[place] = true
			mwse.log("[distantLand] setSwitch at %s: %s.", place, reason)
		end
		return false
	end
	switch.state = state
	if switchesWait then
		return true
	end
	switchesWait = true
	event.register(tes3.event.enterFrame, function()
		switchesWait = false
		sendSwitches()
	end, { doOnce = true })
	return true
end

-- The generator can have written other files.
event.register("distantLandReady", function(e)
	if e.reason == "loaded" then
		switches, sentStates, known = nil, nil, {}
	end
end, { priority = 1000 })

-- Before the mods' own functions of the event, so that they find the layer of this save.
event.register(tes3.event.loaded, send, { priority = 1000 })

return this
