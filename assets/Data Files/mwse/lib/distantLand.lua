--[[
	Changes of the distant land while the game runs, for mods:

		local distantLand = include("distantLand")
		if distantLand then
			local layer = distantLand.layer("My Mod")

			layer.hide(reference)
			layer.show(reference)

			local handle = layer.add({
				position = reference.position,
				orientation = reference.orientation,
				scale = reference.scale,
				mesh = reference.object.mesh,
				light = { radius = 512, color = { 255, 150, 40 } },
				smoke = true,
				clearGrass = reference.object.boundingBox,
			})
			layer.remove(handle)
		end

	The layer of a mod belongs to the save: this module keeps it in tes3.player.data and sends it to the
	renderer after each change and after each load. It shows only while its mod asks for it with
	`distantLand.layer`, so a mod that the player removes leaves nothing behind in the distant land. Get the
	layer at the start of the mod, and change it only while a game is loaded.

	A mesh must be declared for the generator of the distant land, in the metadata file of the mod:

		[tools.mge-xe.distantland]
		addable_meshes = ["ashfall/tent/tent_base.nif"]

	Only the exterior has a layer.

	Some objects have a switch in the distant land: of several things that are in the files, they show the
	one of its state. The state is a number, and each one has a name. It is 0 for all of them until a mod
	sets it, and it is not a part of the save. A switch is one of these:

	- Other meshes for an object. State 0 is the mesh of its plugin. A mod names the others in the same
	  metadata file, and the names of the states are the meshes:

		[tools.mge-xe.distantland.switch_meshes]
		"x/ex_hlaalu_b_01.nif" = "bw/bw_hlaalu_b_01.nif"
		"foo/hut.nif" = ["foo/hut_burnt.nif", "foo/hut_ruin.nif"]

	- A NiSwitchNode in a mesh. A mod names the node in its metadata file, with its children in the order of
	  the states. This is the one of Glow in the Dahrk, which is mostly a window:

		[tools.mge-xe.distantland.switch_nodes]
		NightDaySwitch = ["OFF", "ON"]

	The list has the objects of all cells, also where the player has never been:

		event.register("distantLandReady", function(e)
			if e.reason == "loaded" then
				for _, switch in ipairs(distantLand.switches({ mesh = "foo\\hut.nif" })) do
					distantLand.setSwitch(switch, "foo\\hut_burnt.nif")
				end
			end
		end)

	No function raises an error for a wrong value. Each returns false then and writes one line to MWSE.log.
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

-- Names of our own, because another mod can have declared the functions of Windows in another way.
pcall(ffi.cdef, [[
	int __stdcall distantLand_toWide(unsigned int page, unsigned long flags, const char* text, int length,
		unsigned short* wide, int count) asm("MultiByteToWideChar");
	int __stdcall distantLand_toBytes(unsigned int page, unsigned long flags, const unsigned short* wide, int count,
		char* text, int length, const char* default, int* used) asm("WideCharToMultiByte");
]])

local this = {}

-- The smoke of a fire in the distant land.
local FIRE_SMOKE = 0.5

-- The form of tes3.player.data.distantLand.
local VERSION = 2

-- The renderer takes no record of this size, with its head of 8 bytes.
local LARGEST_TEXT = 2 ^ 20 - 8

--- The game has its texts in the code page of Windows, and the files of the distant land have UTF-8.
local function toUtf8(text)
	if not text:find("[\128-\255]") then
		return text
	end
	local CODE_PAGE_OF_WINDOWS, UTF8 = 0, 65001
	local wide = ffi.new("unsigned short[?]", #text)
	local count = ffi.C.distantLand_toWide(CODE_PAGE_OF_WINDOWS, 0, text, #text, wide, #text)
	local bytes = ffi.new("char[?]", 3 * count)
	return ffi.string(bytes, ffi.C.distantLand_toBytes(UTF8, 0, wide, count, bytes, 3 * count, nil, nil))
end

local OWN_SOURCE = debug.getinfo(1, "S").source
local told = {}

--- Writes why a call of a mod did nothing, once for each place in the mod. Returns false.
local function refuse(name, reason)
	local level, place = 0, nil
	repeat
		level = level + 1
		place = debug.getinfo(level, "Sl")
	until not place or place.source ~= OWN_SOURCE and place.currentline > 0
	local line = string.format("%s:%d: %s: %s", place and place.short_src or "?", place and place.currentline or 0, name, reason)
	if not told[line] then
		told[line] = true
		mwse.log("[distantLand] %s.", line)
	end
	return false
end

local function isNumber(value)
	-- NaN is not equal to itself.
	return type(value) == "number" and value == value and math.abs(value) < math.huge
end

--- The three numbers of a tes3vector3, a colour or a list, or nil.
local function numbers(vector, first, second, third)
	if type(vector) ~= "table" and type(vector) ~= "userdata" then
		return nil
	end
	local list = { vector[first] or vector[1], vector[second] or vector[2], vector[third] or vector[3] }
	return isNumber(list[1]) and isNumber(list[2]) and isNumber(list[3]) and list or nil
end

-- The plugins in load order, as the distant land names them. The list stays the same while the game runs.
local plugins = nil

--- The name of a reference that does not depend on the load order, or nil for one that no plugin has.
--- It has the plugin that made the reference (target), not the last one that changed it (source).
local function nameOf(reference)
	if not plugins then
		plugins = {}
		for number, plugin in pairs(tes3.getModList()) do
			plugins[number] = toUtf8(plugin):lower()
		end
	end
	local plugin = plugins[reference.targetModId]
	return plugin and ("%s:%d"):format(plugin, reference.targetFormId)
end

--- A mesh as the distant land names it.
local function meshName(mesh)
	local name = toUtf8(mesh):lower():gsub("/", "\\"):gsub("^meshes\\", "")
	return name
end

----------------------------------------------------------------------------------------------------
-- The switches
----------------------------------------------------------------------------------------------------

-- The files of this session can be read: the generator can write others before that.
local loaded = false

-- What the end of usage.data has, or nil before it is read: `switches` in the order of the renderer, the
-- switches of each reference in `of`, the `addable` meshes, and in `own` what this module knows of each
-- switch: its `number`, its `state`, how many `states` it has, and the state of each name.
local catalog = nil
local sentStates = nil

--- The text at the end of usage.data, or an empty table.
local function readFile()
	local file = io.open("Data Files\\distantland\\statics\\usage.data", "rb")
	if not file then
		return {}
	end
	local size = file:seek("end")
	local list = nil
	if size > 4 then
		file:seek("set", size - 4)
		local a, b, c, d = file:read(4):byte(1, 4)
		local length = a + b * 0x100 + c * 0x10000 + d * 0x1000000
		if length <= size - 4 then
			file:seek("set", size - 4 - length)
			list = json.decode(file:read(length))
		end
	end
	file:close()
	return list or {}
end

local function readCatalog()
	local list = readFile()
	for _, mesh in ipairs(list.missing or {}) do
		mwse.log("[distantLand] %s is named in switch_meshes, but it is not in the distant land or is grass: the objects of its pair have no switch. One that is not there has no file or nothing to draw.", mesh)
	end

	local new = { switches = {}, of = {}, own = {}, addable = {} }
	for _, mesh in ipairs(list.addable or {}) do
		new.addable[mesh] = true
	end
	for number, entry in ipairs(list.switches or {}) do
		-- The numbers in the file are from 0.
		local source, index, x, y, z, states, mesh = unpack(entry)
		local switch = {
			source = list.sources[source + 1],
			index = index,
			x = x,
			y = y,
			z = z,
			state = 0,
			states = {},
		}
		local own = { number = number, state = 0, count = 0, named = {} }
		local names = states
		if mesh then
			switch.name, names = unpack(list.nodes[states + 1])
		end
		for state, name in ipairs(names) do
			name = mesh and name or list.meshes[name + 1]
			switch.states[state - 1] = name
			own.named[name:lower()] = own.named[name:lower()] or state - 1
			own.count = state
		end
		switch.mesh = mesh and list.meshes[mesh + 1] or switch.states[0]

		local key = switch.source .. ":" .. index
		new.of[key] = new.of[key] or {}
		table.insert(new.of[key], switch)
		new.switches[number] = switch
		new.own[switch] = own
	end
	return new
end

local function getCatalog()
	if not catalog and loaded then
		catalog = readCatalog()
	end
	return catalog
end

--- The switches of the exterior, or only some of them:
---   filter.mesh: those of the objects with this mesh in their plugin, and of its switch node.
---   filter.name: those of the switch nodes with this name.
---   filter.reference: those of this reference.
--- Each is a table, which is there to read:
---   state: its state, a number from 0.
---   states: the name of each state, from states[0] on: the mesh, or the child of the switch node.
---   mesh: the mesh of state 0, or the mesh that has the switch node. Meshes are in lower case, without
---     "meshes\\" at the start.
---   name: the name of the NiSwitchNode, or nil for a switch of meshes.
---   source, index: the plugin of its reference, in lower case, and the number there.
---   x, y, z: the place of the reference.
--- An object can have several switches. The list is empty before the event distantLandReady with the reason
--- "loaded".
--- @param filter table?
--- @return table[]
function this.switches(filter)
	local found, all = {}, getCatalog()
	if not all then
		return found
	end
	filter = filter or {}
	local from = all.switches
	if filter.reference then
		from = all.of[nameOf(filter.reference)] or {}
	end
	local mesh = filter.mesh and meshName(filter.mesh)
	local name = filter.name and filter.name:lower()
	for _, switch in ipairs(from) do
		if (not mesh or switch.mesh == mesh) and (not name or switch.name and switch.name:lower() == name) then
			table.insert(found, switch)
		end
	end
	return found
end

local function sendSwitches()
	local states = {}
	for number, switch in ipairs(catalog and catalog.switches or {}) do
		states[number] = string.char(48 + catalog.own[switch].state)
	end
	local text = table.concat(states)
	if text ~= sentStates then
		sentStates = text
		d3d8.MGE_DistantLandSwitchesSet(text, #text)
	end
end

local switchesWait = false

--- Sets the state of a switch of `switches`, by its number or by its name. The states of a frame go to the
--- renderer together. Returns false for something that is no switch of the distant land, and for a state
--- that it does not have. An object without a switch, for example because its mesh is not in the distant
--- land, stays as it is.
--- @param switch table
--- @param state number|string
--- @return boolean
function this.setSwitch(switch, state)
	local own = switch ~= nil and catalog and catalog.own[switch]
	if not own then
		return refuse("setSwitch", "this is no switch of the distant land. Get it from distantLand.switches after the event distantLandReady")
	end
	local wanted = state
	if type(state) == "string" then
		wanted = own.named[state:lower()] or own.named[meshName(state)]
	end
	if not isNumber(wanted) or wanted % 1 ~= 0 or wanted < 0 or wanted >= own.count then
		local last = own.count - 1
		return refuse("setSwitch", string.format("the switch has the states 0 (%s) to %d (%s), not %s", switch.states[0], last, switch.states[last], tostring(state)))
	end
	switch.state = wanted
	if own.state == wanted then
		return true
	end
	own.state = wanted
	if not switchesWait then
		switchesWait = true
		event.register(tes3.event.enterFrame, function()
			switchesWait = false
			sendSwitches()
		end, { doOnce = true })
	end
	return true
end

-- The generator can have written other files, for which the states of before mean nothing.
event.register("distantLandReady", function(e)
	if e.reason == "loaded" then
		loaded, catalog = true, nil
		sendSwitches()
	end
end, { priority = 1000 })

----------------------------------------------------------------------------------------------------
-- The layers
----------------------------------------------------------------------------------------------------

-- The layers that the mods of this session asked for, by their names.
local layers = {}

--- What the save has: `mods` with the table of each layer, or nil without one.
local function saved()
	local data = tes3.player and tes3.player.data.distantLand
	return data and data.version == VERSION and data or nil
end

local function textOfLayers()
	local hidden, lamps = {}, {}
	local layer = { hide = {}, lamps = {}, add = {}, lights = {}, smoke = {}, grass = {} }
	local data = saved()
	for owner, changes in pairs(data and data.mods or {}) do
		-- A mod that is gone has no layer in this session.
		local shows = layers[owner] ~= nil
		for name, lamp in pairs(shows and changes.hidden or {}) do
			local source, index = name:match("^(.*):(%d+)$")
			hidden[source] = hidden[source] or {}
			hidden[source][tonumber(index)] = true
			lamps[name] = type(lamp) == "table" and lamp or nil
		end
		for _, entry in pairs(shows and changes.added or {}) do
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
			local clear = entry.clearGrass
			if type(clear) == "table" then
				table.insert(layer.grass, {
					at = entry.position,
					turn = entry.orientation,
					scale = entry.scale,
					min = clear.min,
					max = clear.max,
					clearance = entry.grassClearance,
					variation = entry.grassClearanceVariation,
				})
			elseif clear then
				table.insert(layer.grass, { at = { entry.position[1], entry.position[2] }, radius = clear })
			end
		end
	end
	for source, indexes in pairs(hidden) do
		table.insert(layer.hide, { source = source, indexes = table.keys(indexes) })
	end
	for _, lamp in pairs(lamps) do
		-- The bytes of the id, because the files have them as the game has.
		table.insert(layer.lamps, { at = lamp.position, id = { lamp.id:byte(1, -1) } })
	end
	return json.encode(layer)
end

local function send()
	local text = textOfLayers()
	if #text >= LARGEST_TEXT then
		mwse.log("[distantLand] The mods changed too much in this save: %d bytes, and the renderer takes less than %d. The distant land stays as it was.", #text, LARGEST_TEXT)
		return
	end
	d3d8.MGE_DistantLandLayerSet(text, #text)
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
		if tes3.player then
			send()
		end
	end, { doOnce = true })
end

--- The entry of the save for what a mod adds, or nil and what is wrong.
local function entryOf(params)
	local function isSize(value)
		return isNumber(value) and value >= 0
	end
	if type(params) ~= "table" then
		return nil, "it takes a table"
	end

	local entry = {
		position = numbers(params.position, "x", "y", "z"),
		orientation = { 0, 0, 0 },
		scale = params.scale or 1,
		clearGrass = params.clearGrass or nil,
		grassClearance = params.grassClearance,
		grassClearanceVariation = params.grassClearanceVariation,
	}
	local box = entry.clearGrass
	if type(box) == "table" or type(box) == "userdata" then
		entry.clearGrass = { min = numbers(box.min, "x", "y", "z"), max = numbers(box.max, "x", "y", "z") }
		if not entry.clearGrass.min or not entry.clearGrass.max then
			return nil, "the min and the max of clearGrass must have three numbers"
		end
	elseif box ~= nil and not isSize(box) then
		return nil, "clearGrass must be a bounding box or a radius from 0"
	end
	if entry.grassClearance ~= nil and not isSize(entry.grassClearance) then
		return nil, "grassClearance must be a number from 0"
	end
	local variation = entry.grassClearanceVariation
	if variation ~= nil and not (isSize(variation) and variation <= 1) then
		return nil, "grassClearanceVariation must be a number from 0 to 1"
	end
	if not entry.position then
		return nil, "position must have three numbers"
	elseif not isSize(entry.scale) then
		return nil, "scale must be a number from 0"
	end
	if params.orientation then
		entry.orientation = numbers(params.orientation, "x", "y", "z")
		if not entry.orientation then
			return nil, "orientation must have three numbers"
		end
	end
	if params.mesh then
		if type(params.mesh) ~= "string" then
			return nil, "mesh must be a path"
		end
		entry.mesh = meshName(params.mesh)
	end

	local light = params.light
	if light then
		if type(light) ~= "table" then
			return nil, "light must be a table"
		end
		entry.light = {
			position = numbers(light.position or params.position, "x", "y", "z"),
			radius = light.radius,
			color = numbers(light.color, "r", "g", "b"),
			flags = light.flags,
		}
		if not entry.light.position or not entry.light.color then
			return nil, "the position and the color of light must have three numbers"
		elseif not isSize(light.radius) then
			return nil, "light must have a radius, a number from 0"
		elseif light.flags ~= nil and not (isSize(light.flags) and light.flags % 1 == 0 and light.flags < 2 ^ 32) then
			return nil, "the flags of light must be those of a light record"
		end
	end
	if params.smoke then
		entry.smoke = params.smoke == true and FIRE_SMOKE or params.smoke
		if not isSize(entry.smoke) or entry.smoke > 1 then
			return nil, "smoke must be true or a number from 0 to 1"
		end
	end
	return entry
end

--- The layer of a mod: what it changes in the distant land of the loaded save. Call it at the start of the
--- mod, in each session: the changes in the save show only for the mods that do. The name must stay the
--- same, because the save has it.
---
--- Without a loaded game, the functions of a layer return false.
--- @param name string
--- @return table
function this.layer(name)
	assert(type(name) == "string" and name ~= "", "distantLand.layer: the name of the mod is needed")
	if layers[name] then
		return layers[name]
	end
	local layer = {}

	--- The changes of this mod in the save. With `make`, they are made when there are none.
	local function changes(make)
		local data = saved()
		if make and not data then
			-- A table of an older version has no layers. Its handles are not given again.
			local old = tes3.player.data.distantLand
			tes3.player.data.distantLand = { version = VERSION, mods = {}, lastHandle = old and old.lastHandle or 0 }
			data = tes3.player.data.distantLand
		end
		if make and not data.mods[name] then
			data.mods[name] = { hidden = {}, added = {} }
		end
		return data and data.mods[name]
	end

	local function noGame(call)
		return not tes3.player and not refuse(call, "no game is loaded")
	end

	--- The distant land no longer shows the reference, until `show`. For a light, its lamp and its smoke go
	--- too. While several mods hide it, each of them must show it again. Returns false for a reference that
	--- is not in the distant land: one in an interior, or one that no plugin has.
	--- @param reference tes3reference
	--- @return boolean
	function layer.hide(reference)
		if noGame("hide") then
			return false
		end
		if not reference then
			return refuse("hide", "a reference is needed")
		end
		local inInterior = reference.cell and reference.cell.isInterior
		local key = not inInterior and nameOf(reference)
		if not key then
			return false
		end
		local hidden = changes(true).hidden
		if hidden[key] == nil then
			if reference.object.objectType == tes3.objectType.light then
				hidden[key] = { position = numbers(reference.startingPosition, "x", "y", "z"), id = reference.object.id }
			else
				hidden[key] = true
			end
			changed()
		end
		return true
	end

	--- The distant land shows the reference again. Returns false if this mod did not hide it.
	--- @param reference tes3reference
	--- @return boolean
	function layer.show(reference)
		if noGame("show") then
			return false
		end
		local own, key = changes(), reference and nameOf(reference)
		if not own or not key or own.hidden[key] == nil then
			return false
		end
		own.hidden[key] = nil
		changed()
		return true
	end

	--- Adds something to the distant land. Returns its handle, a number that the mod keeps for `remove`, or
	--- false for a wrong value.
	--- @param params table
	---   position: tes3vector3 or {x, y, z}, in the exterior.
	---   orientation: as tes3reference.orientation. Default: no turn.
	---   scale: default 1.
	---   mesh: the path of a declared mesh below Meshes.
	---   light: { radius, color = {red, green, blue} from 0 to 255, position = the place of the light }.
	---   smoke: true for the smoke of a fire, or its strength from 0 to 1.
	---   clearGrass: where the grass goes away. A bounding box, as tes3object.boundingBox has it, clears the
	---     ground under the object, and around it the grass thins out. A number is the radius of a circle.
	---   grassClearance: how far around the box the grass thins out, in game units. Default: what the
	---     player's setting "Grass clearance" says, also when the player changes it later.
	---   grassClearanceVariation: how much that distance changes from place to place, from 0 for an even edge
	---     to 1. Default: the player's setting "Uneven clearance edge", in the same way.
	--- @return number|boolean
	function layer.add(params)
		if noGame("add") then
			return false
		end
		local entry, problem = entryOf(params)
		if not entry then
			return refuse("add", problem)
		end
		if entry.mesh and getCatalog() and not catalog.addable[entry.mesh] then
			refuse("add", entry.mesh .. " does not show: it is not in the distant land. Name it in addable_meshes")
		end
		local added, data = changes(true).added, saved()
		data.lastHandle = data.lastHandle + 1
		added[tostring(data.lastHandle)] = entry
		changed()
		return data.lastHandle
	end

	--- Whether the save has something that this mod added with this handle.
	--- @param handle number
	--- @return boolean
	function layer.has(handle)
		local own = changes()
		return own ~= nil and own.added[tostring(handle)] ~= nil
	end

	--- Takes away something that this mod added. Returns false for a handle that the save does not have.
	--- @param handle number
	--- @return boolean
	function layer.remove(handle)
		if noGame("remove") or not layer.has(handle) then
			return false
		end
		changes().added[tostring(handle)] = nil
		changed()
		return true
	end

	--- Takes away all changes of this mod in the save.
	--- @return boolean
	function layer.clear()
		if noGame("clear") or not changes() then
			return false
		end
		saved().mods[name] = nil
		changed()
		return true
	end

	layers[name] = layer
	-- The save can be loaded already.
	changed()
	return layer
end

-- Before the mods' own functions of the event, so that they find the layer of this save.
event.register(tes3.event.loaded, send, { priority = 1000 })

return this
