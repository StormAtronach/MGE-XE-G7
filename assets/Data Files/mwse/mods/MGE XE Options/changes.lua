--[[
	The changes of the menu that are not kept yet.

	A change acts at once. For each setting that the menu changed in this game session, this
	file keeps the value from before the first change. Keep writes mgeXE.toml with
	mge.saveConfig; Undo sets each old value again through the setting's own setter. Undo does
	not call mge.loadConfig: that replaces the whole live state, also what other mods set.

	mge.saveConfig writes every setting that the game holds, so Keep also writes a value that
	another mod set while the game runs.
]]--

local this = {}

-- The value of each changed setting from before its first change, by its name (the key of
-- bindings.lua; a weather setting has the weather's number in its name).
local before = {}
-- The setter of each changed setting, by the same name.
local setters = {}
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

-- Notes the value of a setting before a change; the first note of a setting counts.
function this.record(name, oldValue, setter)
	if before[name] == nil then
		before[name] = oldValue
		setters[name] = setter
	end
end

-- Tells the listeners that a value changed.
function this.changed()
	notify()
end

-- The number of settings whose value now differs from the value before their first change.
-- `current` gives the value of a setting by its name.
function this.count(current)
	local count = 0
	for name, oldValue in pairs(before) do
		if not same(current(name), oldValue) then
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
	notify()
end

-- Sets the old value of each changed setting again.
function this.undo()
	local old, set = before, setters
	before = {}
	setters = {}
	for name, value in pairs(old) do
		set[name](value)
	end
	notify()
end

return this
