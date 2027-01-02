--[[
	Shows in the distant land what Ashfall changes in the world: tents and structures, lit fires, the
	campfires that it replaces, and felled trees.

	`refreshPlaced` and `refreshTree` bring the distant land up to date with one reference. Only
	events call them: a reference comes or goes, a fire is lit or goes out, a placement ends, the
	player enters another cell. A reference that is disabled or enabled has no event of its own; its
	cell has one when it unloads.
]]--

local layer = require("distantLand").layer("Distant Ashfall")
local referenceController = require("mer.ashfall.referenceController")

-- The colour and the radius that Ashfall gives to a fire without an own one.
local FIRE_COLOR = { 255, 150, 40 }
local FIRE_RADIUS = 512

local BURNT = "numidium:distantAshfall:burnt"

local metadata = toml.loadMetadata("Distant Ashfall").tools

local structures = {}
for _, mesh in ipairs(metadata["mge-xe"].distantland.addable_meshes) do
	structures[mesh:lower()] = true
end

--- A table of the metadata file with a number for each mesh that has one of its own.
local function byMesh(name)
	local numbers = {}
	for mesh, number in pairs(metadata["distant-ashfall"] and metadata["distant-ashfall"][name] or {}) do
		numbers[mesh:lower()] = number
	end
	return numbers
end

-- How far the grass goes away around a mesh, and how uneven the edge is.
local grassClearance = byMesh("grass_clearance")
local grassClearanceVariation = byMesh("grass_clearance_variation")

--- The handles of the lit fires, each with the hour at which its fuel is gone, or 0 while the fire is
--- near the player or never goes out.
local function fires()
	local data = tes3.player.data
	data.distantAshfall = data.distantAshfall or { fires = {} }
	return data.distantAshfall.fires
end

local function lightOf(reference)
	local object = reference.object
	local node = reference.sceneNode and reference.sceneNode:getObjectByName("attachLight")
	return {
		position = node and node.worldTransform.translation or reference.position,
		radius = object.radius or FIRE_RADIUS,
		color = object.color or FIRE_COLOR,
	}
end

local function isStructure(reference)
	return structures[(reference.object.mesh or ""):lower()]
end

--- A tent, a structure or a fire that Ashfall put into the world.
local function isPlaced(reference)
	if reference.sourceMod then
		return false
	end
	local data = reference.data
	return data ~= nil and (isStructure(reference) or data.fuelLevel ~= nil)
end

--- What the distant land has to show for the reference, or nil. Its flame is a second entry, because
--- it goes out while the rest stays.
local function wantedFor(reference)
	if reference.disabled or reference.deleted or reference.cell.isInterior then
		return nil
	end
	local mesh = (reference.object.mesh or ""):lower()
	local structure = isStructure(reference)
	local isTorch = structure and reference.object.objectType == tes3.objectType.light
	local flame = reference.data.fuelLevel and reference.data.isLit and {
		position = reference.position,
		light = lightOf(reference),
		smoke = true,
	}
	return {
		position = reference.position,
		orientation = reference.orientation,
		scale = reference.scale,
		mesh = structure and reference.object.mesh or nil,
		light = isTorch and not flame and lightOf(reference) or nil,
		clearGrass = reference.object.boundingBox,
		grassClearance = grassClearance[mesh],
		grassClearanceVariation = grassClearanceVariation[mesh],
	}, flame or nil
end

-- What Ashfall put into the loaded cells, each with its `data.distantLand` or false. A reference that
-- is deleted has lost its data when its event comes.
local near = {}

local function removeFlame(handle)
	layer.remove(handle)
	fires()[tostring(handle)] = nil
end

--- Takes away the two entries of `data.distantLand`.
local function remove(shown)
	-- An older version had the flame in the first entry.
	removeFlame(shown.handle)
	if shown.flame then
		removeFlame(shown.flame)
	end
end

local function refreshPlaced(reference)
	local data = reference.data
	local wanted, flame = wantedFor(reference)
	local key = wanted and json.encode({
		{ wanted.position.x, wanted.position.y, wanted.position.z },
		{ wanted.orientation.x, wanted.orientation.y, wanted.orientation.z },
		wanted.scale,
		flame ~= nil,
		wanted.grassClearance or false,
		wanted.grassClearanceVariation or false,
	})
	local shown = data.distantLand
	near[reference] = shown or false
	-- The entry of a fire that burnt down while the player was away is gone.
	local flameShows = not flame or shown and shown.flame and layer.has(shown.flame)
	if shown and shown.key == key and layer.has(shown.handle) and flameShows then
		return
	end
	if shown then
		remove(shown)
		data.distantLand = nil
	end
	if wanted then
		local handle = layer.add(wanted)
		local flameHandle = handle and flame and layer.add(flame) or nil
		data.distantLand = handle and { handle = handle, key = key, flame = flameHandle } or nil
		if flameHandle then
			fires()[tostring(flameHandle)] = 0
		end
	end
	near[reference] = data.distantLand or false
end

--- A tree that Ashfall fells is disabled until it grows again.
local function refreshTree(reference)
	local data = reference.data
	if not data then
		return
	end
	local felled = reference.disabled and data.ashfallDestroyedHarvestable
	if felled then
		data.distantLandHides = layer.hide(reference) or nil
	elseif data.distantLandHides then
		layer.show(reference)
		data.distantLandHides = nil
	end
end

local function inNextFrame(reference, callback)
	local safe = tes3.makeSafeObjectHandle(reference)
	timer.delayOneFrame(function()
		if safe and safe:valid() then
			callback(safe:getObject())
		end
	end, timer.real)
end

--- The player comes near something that Ashfall put into the world.
local function arrive(reference)
	if not isPlaced(reference) then
		return
	end
	refreshPlaced(reference)
	local shown = near[reference]
	if shown and shown.flame then
		fires()[tostring(shown.flame)] = 0
	end
end

event.register(tes3.event.referenceActivated, function(e)
	if not e.reference.sourceMod then
		-- Ashfall gives it its place and its fuel after its creation.
		inNextFrame(e.reference, arrive)
	end
end)

event.register(tes3.event.load, function()
	near = {}
end)

-- A load in the cell of the player has no event for each reference.
event.register(tes3.event.loaded, function()
	for _, cell in ipairs(tes3.getActiveCells()) do
		for reference in cell:iterateReferences() do
			arrive(reference)
		end
	end
end)

--- The player leaves a lit fire: its light goes when its fuel is gone.
local function burnDown(reference)
	local data = reference.data
	local config = data.dynamicConfig
	if data.staticCampfireInitialised or config and config.campfire == "static" then
		return
	end
	local handle = tostring(data.distantLand.flame)
	fires()[handle] = tes3.getSimulationTimestamp() + data.fuelLevel
	timer.start({
		type = timer.game,
		duration = math.max(data.fuelLevel, 0.01),
		callback = BURNT,
		data = { handle = handle },
	})
end

timer.register(BURNT, function(e)
	local handle = e.timer.data.handle
	local hour = fires()[handle]
	-- Another hour: the player came back and the fire got more fuel. That has a timer of its own.
	if hour and hour > 0 and hour <= tes3.getSimulationTimestamp() + 0.01 then
		removeFlame(handle)
	end
end)

-- Ashfall replaces the campfires of the plugins, with the things on them, in its own function of
-- cellChanged, and deletes them there.
local replacing = false

event.register(tes3.event.referenceDeactivated, function(e)
	local reference = e.reference
	local shown = near[reference]
	if shown ~= nil then
		if not reference.disabled then
			refreshPlaced(reference)
			shown = near[reference]
			if shown and shown.flame then
				burnDown(reference)
			end
		elseif shown then
			remove(shown)
			reference.data.distantLand = nil
		end
		near[reference] = nil
	elseif reference.sourceMod then
		if replacing and reference.disabled then
			layer.hide(reference)
		else
			refreshTree(reference)
		end
	end
end)

event.register(tes3.event.cellChanged, function()
	replacing = true
end, { priority = 1000 })

event.register(tes3.event.cellChanged, function()
	replacing = false
	for reference in pairs(near) do
		refreshPlaced(reference)
	end
	referenceController.iterateReferences("destroyedHarvestable", refreshTree)
end, { priority = -1000 })

local function fireChanged(e)
	inNextFrame(e.fuelConsumer, function(reference)
		if isPlaced(reference) then
			refreshPlaced(reference)
		end
	end)
end
event.register("Ashfall:fuelConsumer_Alight", fireChanged)
event.register("Ashfall:fuelConsumer_Extinguish", fireChanged)

event.register("CraftingFramework:EndPlacement", function(e)
	if e.reference and isPlaced(e.reference) then
		refreshPlaced(e.reference)
	end
end)
