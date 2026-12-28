--[[
	The changes of the menu that are not kept yet.

	A change acts at once. For each setting that the menu changed in this game session, this
	file keeps the value from before the first change. Keep writes mgeXE.toml with
	mge.saveConfig; Undo sets each old value again through the setting's own setter. Undo does
	not call mge.loadConfig: that replaces the whole live state, also what other mods set.

	mge.saveConfig writes every setting that the game holds, also a value that another mod set
	while the game runs. The weather settings and the chain of the shaders are not in it: gui.lua
	gives d3d8.dll the ones that the player changed.
]]--

local this = {}

-- The value of each changed setting from before its first change, by its name (the key of
-- bindings.lua; a weather setting has the weather's number in its name).
local before = {}
-- The setter of each changed setting, by the same name.
local setters = {}
-- The getter of each changed setting that brings its own, by the same name.
local getters = {}
-- The functions that show the count again, by the element that shows it.
local listeners = {}

-- Two values are the same when they are equal, or two numbers within 0.0001: a value goes
-- through a float of 32 bits on its way to the renderer and back.
local function same(a, b)
	if type(a) == "number" and type(b) == "number" then
		return math.abs(a - b) <= 0.0001
	end
	return a == b
end

local function notify()
	for _, listener in pairs(listeners) do
		listener()
	end
end

-- Notes the value of a setting before a change; the first note of a setting counts. `getter`
-- is for a setting that the pages do not have (a parameter of a shader).
function this.record(name, oldValue, setter, getter)
	if before[name] == nil then
		before[name] = oldValue
		setters[name] = setter
		getters[name] = getter
	end
end

-- The value of a setting from before its first change, or nil when the menu did not change it.
function this.before(name)
	return before[name]
end

-- Tells the listeners that a value changed.
function this.changed()
	notify()
end

-- The number of settings whose value now differs from the value before their first change.
-- `current` gives the value of a setting of the pages by its name.
function this.count(current)
	local count = 0
	for name, oldValue in pairs(before) do
		-- A parameter of a shader can be very small, so each difference counts.
		local differs
		if getters[name] then
			differs = getters[name]() ~= oldValue
		else
			differs = not same(current(name), oldValue)
		end
		if differs then
			count = count + 1
		end
	end
	return count
end

-- Calls `listener` after each change, Keep and Undo, until the element is destroyed.
function this.listen(element, listener)
	listeners[element] = listener
	element:registerAfter(tes3.uiEvent.destroy, function()
		listeners[element] = nil
	end)
end

-- Writes the settings to mgeXE.toml. When the write fails, mge.saveConfig raises an error and
-- the list of changes stays.
function this.keep()
	mge.saveConfig()
	before = {}
	setters = {}
	getters = {}
	notify()
end

-- Sets the old value of each changed setting again.
function this.undo()
	local old, set = before, setters
	before = {}
	setters = {}
	getters = {}
	for name, value in pairs(old) do
		set[name](value)
	end
	notify()
end

return this
