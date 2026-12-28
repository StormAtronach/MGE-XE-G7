--[=[
	The window "parameters" of a shader: an editor for each value of the shader that a
	person can change while the game runs. The shader list of the MGE XE options opens it.

	Two kinds of shader have parameters:

	- A post shader (an entry of the shader list). Its variables come from MGE XE
	  (shader.variables), and a change goes to the shader at once (shader.<name> = value).
	  The variables that MGE XE sets itself (the time, the fog, the matrices) are left out.
	  A file <name>.toml beside the shader can describe its parameters: see below.

	- A part of the wgpu renderer itself, for example its water. Its parameters are in
	  tunables.toml beside this file, which the renderer has built in. A change goes to
	  the renderer as a command of the nirender plugin: nirender.tune("set <name> <value>").

	The file of the parameters, for both kinds: a list of entries

		[[parameter]]
		name = "intensity"      # the name of the variable
		label = "Intensity"     # the text of its row; the name without it
		about = "..."           # what it is: a tooltip of the name
		start = 0.5             # the value of the button "Reset"; the first value without it
		step = 0.05             # the step of the buttons - and +
		least = 0.0             # the range
		most = 2.0
		switch = true           # in place of a range, for a value that is 0 or 1

	An entry of a vector is for each of its parts. Each number has an input box and the
	buttons - and +. A value stays in its range; the renderer keeps its own parameters to
	whole steps too.

	The settings of a post shader (the line `//! settings:` of its WGSL file) are saved in one
	place: `<shader>.values.toml` beside the shader, which d3d8.dll writes about 1 s after a
	change and reads at the start (shadervalues.cpp, mge-config post_values.rs, W576 part 4).
	MGEXEgui edits the same file. Reset gives a setting the value of the line `//! variables:`.

	The other values that the player changed in this window are saved by Keep of the menu, in the
	config file "Numidium shader values" of MWSE, and this.applySaved sets them again after each
	load of a game. Reset takes a value out of the file. What mods set is not saved: some set
	a variable in each frame.
]=]--

local this = {}

local lfs = require("lfs")
local changes = require("MGE XE Options.changes")
local hotreload = require("MGE XE Options.hotreload")
local nirender = include("akulakhan")

local builtinPath = "Data Files\\MWSE\\mods\\MGE XE Options\\tunables.toml"
local shaderFolder = "Data Files\\shaders\\XEshaders\\"

-- The variables that MGE XE sets in each frame: no row for them.
local driven = {
	lastshader = true, lastpass = true, depthframe = true, watertexture = true,
	eyevec = true, eyepos = true, sunvec = true, suncol = true, sunamb = true, sunpos = true,
	sunvis = true, HDR = true, mview = true, mproj = true, fogcol = true, fognearcol = true,
	fogstart = true, fogrange = true, fognearstart = true, fognearrange = true, rcpres = true,
	fov = true, time = true, waterlevel = true, isInterior = true, isUnderwater = true,
	pointlightcount = true, pointlightpos = true, pointlightcol = true, mgeflags = true,
}

-- What the `//!` lines of a shader file say: its `title` (else the file name), and in `settings`
-- the start value of each setting by its name.
local function readHeader(name)
	local header = { title = name, settings = {} }
	local file = io.open(shaderFolder .. name .. ".wgsl", "r")
	if not file then return header end
	local starts, settings = {}, ""
	for line in file:lines() do
		if line:sub(1, 3) ~= "//!" then break end
		local key, value = line:match("^//!%s*(%w+):%s*(.-)%s*$")
		if key == "title" and value ~= "" then
			header.title = value
		elseif key == "settings" then
			settings = value
		elseif key == "variables" then
			for variable in value:gmatch("[^,]+") do
				local variableName, start = variable:match("^%s*([%w_]+)%s+f32%s*=?%s*(%S*)")
				if variableName then starts[variableName] = tonumber(start) or 0 end
			end
		end
	end
	file:close()
	for setting in settings:gmatch("[%w_]+") do header.settings[setting] = starts[setting] end
	return header
end

-- The name of a shader for the player.
local titles = {}
function this.title(name)
	titles[name] = titles[name] or readHeader(name).title
	return titles[name]
end

-- True when the player adjusts a shader: its header has the line `settings`. The Lua of a mod
-- controls a shader without it.
function this.isForPlayer(name)
	return next(readHeader(name).settings) ~= nil
end

-- The names of the installed shaders that the player adjusts, loaded or not.
function this.installed()
	local names = {}
	if lfs.attributes(shaderFolder, "mode") ~= "directory" then return names end
	for file in lfs.dir(shaderFolder) do
		local name = file:match("^(.+)%.[wW][gG][sS][lL]$")
		if name and this.isForPlayer(name) then table.insert(names, name) end
	end
	return names
end

-- The values that the player changed: a table for each shader, by the key of the entry, and
-- one for the parameters of the renderer. A change is here at once and in the file after Keep.
local savedName = "Numidium shader values"
local saved = mwse.loadConfig(savedName, { shaders = {}, renderer = {} })

function this.save()
	mwse.saveConfig(savedName, saved)
end

-- True when two values are the same for a player: a number goes through a float of 32 bits.
local function same(a, b)
	if type(a) == "number" and type(b) == "number" then
		return math.abs(a - b) <= 1e-6 * math.abs(a)
	end
	return a == b
end

-- Notes the value of an entry in `saved`; its start value needs no note, and neither does a
-- setting, which d3d8.dll saves.
local function note(entry, value)
	if entry.setting then return end
	local values = saved.renderer
	if entry.shader then
		saved.shaders[entry.shader] = saved.shaders[entry.shader] or {}
		values = saved.shaders[entry.shader]
	end
	if same(value, entry.start) then value = nil end
	values[entry.key] = value
end

-- The entries of a file of parameters, in their order; none for a file that is not there.
local function readList(path)
	if not lfs.attributes(path, "mode") then return {} end
	local result, problem = toml.loadFile(path)
	local list = {}
	if result and type(result.parameter) == "table" then
		for _, p in ipairs(result.parameter) do
			if type(p.name) == "string" then table.insert(list, p) end
		end
	else
		mwse.log("[MGE XE Options] %s was not read: %s", path, tostring(problem or "no list of parameters"))
	end
	return list
end

-- The parameters of the renderer itself: the entries of tunables.toml, read one time, and
-- the values that this session set, by name.
local builtin
local builtinValues = {}

local function builtinList()
	if not builtin then
		builtin = {}
		for _, p in ipairs(readList(builtinPath)) do
			-- An entry that is not complete has no row.
			if type(p.start) == "number" and type(p.least) == "number" and type(p.most) == "number"
				and type(p.step) == "number" and p.step > 0 and p.most > p.least then
				table.insert(builtin, p)
			end
		end
	end
	return builtin
end

-- The groups of the parameters of the renderer: the part of a name before its first dot
-- ("water" of "water.blur.angle"). None when the wgpu renderer does not draw the game.
function this.builtinGroups()
	local groups = {}
	if not (nirender and nirender.tune and hotreload.wgpu()) then return groups end
	local seen = {}
	for _, p in ipairs(builtinList()) do
		local group = p.name:match("^([^.]+)%.") or p.name
		if not seen[group] then
			seen[group] = true
			table.insert(groups, group)
		end
	end
	return groups
end

-- The first values of the variables of each shader, for the button "Reset" of a row
-- without a start value in a file.
local firstValues = {}

-- A row of the window: `label`, `about`, `get()`, `set(value)`, `start`, and for a number
-- `step`, `integer`, and `least` and `most` when it has a range; `toggle` for a switch;
-- `note` for a row with a text only.
local function entriesOfGroup(group)
	local entries = {}
	for _, p in ipairs(builtinList()) do
		if (p.name:match("^([^.]+)%.") or p.name) == group then
			table.insert(entries, {
				key = p.name, label = p.label or p.name, about = p.about, start = p.start,
				least = p.least, most = p.most, step = p.step,
				get = function() return builtinValues[p.name] or p.start end,
				set = function(value)
					builtinValues[p.name] = value
					nirender.tune(string.format("set %s %.6f", p.name, value))
				end,
			})
		end
	end
	return entries
end

local parts = { "x", "y", "z", "w" }

local function entriesOfShader(shader)
	local described = readList(shaderFolder .. shader.name .. ".toml")
	local settings = readHeader(shader.name).settings
	local byName = {}
	for index, p in ipairs(described) do
		byName[p.name] = p
		p.order = index
	end
	-- The variables that the file names come first, in its order; then the others by name. The
	-- variables that are no settings come last: mods set them.
	local names = {}
	for name in pairs(shader.variables) do
		if not driven[name] then table.insert(names, name) end
	end
	table.sort(names, function(a, b)
		local sa, sb = settings[a] ~= nil, settings[b] ~= nil
		if sa ~= sb then return sa end
		local pa, pb = byName[a], byName[b]
		if pa and pb then return pa.order < pb.order end
		if pa or pb then return pa ~= nil end
		return a < b
	end)

	firstValues[shader.name] = firstValues[shader.name] or {}
	local first = firstValues[shader.name]
	local entries = {}
	local function add(key, entry, p)
		if first[key] == nil then first[key] = entry.get() end
		entry.key = key
		entry.shader = shader.name
		entry.label = entry.label or key
		entry.about = entry.about or p.about
		entry.setting = settings[key] ~= nil
		entry.start = settings[key]
		if entry.start == nil then entry.start = type(p.start) == entry.kind and p.start or first[key] end
		if entry.kind == "number" and type(p.step) == "number" and p.step > 0 then
			entry.step = p.step
		end
		if entry.kind == "number" and type(p.least) == "number" and type(p.most) == "number" and p.most > p.least then
			entry.least, entry.most = p.least, p.most
		end
		table.insert(entries, entry)
	end
	for _, name in ipairs(names) do
		local kind = shader.variables[name]
		local p = byName[name] or {}
		if kind == "f" and p.switch and settings[name] then
			settings[name] = settings[name] > 0.5
			add(name, {
				kind = "boolean", label = p.label, toggle = true,
				get = function() return shader[name] > 0.5 end,
				set = function(value) shader[name] = value and 1 or 0 end,
			}, p)
		elseif kind == "f" or kind == "i" then
			add(name, {
				kind = "number", label = p.label, integer = kind == "i",
				get = function() return shader[name] end,
				set = function(value) shader[name] = value end,
			}, p)
		elseif kind == "b" then
			add(name, {
				kind = "boolean", label = p.label, toggle = true,
				get = function() return shader[name] end,
				set = function(value) shader[name] = value end,
			}, p)
		elseif kind == "2" or kind == "3" or kind == "4" then
			local count = tonumber(kind)
			for part = 1, count do
				add(name .. "." .. parts[part], {
					kind = "number", label = (p.label or name) .. " " .. parts[part],
					about = part == 1 and p.about or "",
					get = function() return shader[name][parts[part]] end,
					set = function(value)
						local vector = shader[name]
						local values = {}
						for i = 1, count do values[i] = vector[parts[i]] end
						values[part] = value
						shader[name] = values
					end,
				}, p)
			end
		else
			table.insert(entries, { label = p.label or name, about = p.about, note = this.i18n("NotEditable") })
		end
	end
	return entries
end

-- Sets the saved values again: for each loaded shader, and for the renderer. The entries note
-- the first values of a shader, for Reset, before a saved value goes in. A mod that sets a
-- variable while the game runs still wins. A saved value of a setting is from an older version:
-- its values file has it too, so it goes out here and cannot replace a newer value of that file.
function this.applySaved()
	local function apply(entries, values)
		for _, entry in ipairs(entries) do
			local value = values[entry.key]
			if entry.setting then
				values[entry.key] = nil
			elseif value ~= nil and entry.set and type(value) == type(entry.start) then
				entry.set(value)
			end
		end
	end
	for _, shader in pairs(mge.shaders.list) do
		local values = saved.shaders[shader.name]
		if values and next(values) then apply(entriesOfShader(shader), values) end
	end
	if next(saved.renderer) then
		for _, group in ipairs(this.builtinGroups()) do apply(entriesOfGroup(group), saved.renderer) end
	end
end

-- A number as a text: seven digits, which hide the rounding of a 32-bit float (0.3 and not
-- 0.300000012), and no exponent for a large number.
local function shown(value)
	return string.format(math.abs(value) < 1e6 and "%.7g" or "%.0f", value)
end

-- The step of a row without one: a tenth of the size of the first value.
local function guessedStep(entry)
	if entry.integer then return 1 end
	local size = math.abs(entry.start or 0)
	if size < 1e-6 then return 0.01 end
	return 10 ^ math.floor(math.log10(size)) / 10
end

local function createThinButton(parent, text, width)
	local b = parent:createButton{text = text}
	b.contentPath = "menu_thin_border.nif"
	b.borderAllSides = 0
	b.paddingAllSides = 1
	b.minWidth = width
	return b
end

-- Builds the row of an entry. Returns a function that puts the entry back to its start value.
local function createRow(parent, entry, menu)
	local i18n = this.i18n
	local block = parent:createThinBorder{}
	block.flowDirection = "top_to_bottom"
	block.widthProportional = 1.0
	block.autoHeight = true
	block.paddingAllSides = 4
	block.borderBottom = 2

	local head = block:createBlock{}
	head.widthProportional = 1.0
	head.autoHeight = true
	head.childAlignY = 0.5
	local label = head:createLabel{text = entry.label}
	label.color = tes3ui.getPalette("header_color")
	label.widthProportional = 1.0
	label.wrapText = true
	if entry.about and entry.about ~= "" then
		label:register("help", function()
			local tooltip = tes3ui.createTooltipMenu()
			tooltip.maxWidth = 360
			tooltip:createLabel{text = entry.about}.wrapText = true
		end)
	end
	local right = head:createBlock{}
	right.autoWidth = true
	right.autoHeight = true
	right.childAlignY = 0.5

	if entry.note then
		right:createLabel{text = entry.note}
		return nil
	end

	-- The element that shows the value: a label for a switch, the input box for a number.
	local valueText
	local function text(value)
		if entry.toggle then return i18n(value and "On" or "Off") end
		return shown(value)
	end
	-- Sets the value and gives back what was set.
	local function set(value)
		if entry.integer then value = math.floor(value + 0.5) end
		if entry.least then
			value = math.max(entry.least, math.min(entry.most, value))
			if not entry.shader then
				value = entry.least + math.floor((value - entry.least) / entry.step + 0.5) * entry.step
			end
		end
		-- Undo of the menu calls the same function, so the note follows it.
		local function setAndNote(new)
			entry.set(new)
			note(entry, new)
		end
		local name = string.format("parameter:%s:%s", entry.shader or "", entry.key)
		changes.record(name, entry.get(), setAndNote, entry.get)
		setAndNote(value)
		changes.changed()
		return value
	end
	local function apply(value)
		valueText.text = text(set(value))
		menu:updateLayout()
	end

	if entry.toggle then
		valueText = right:createLabel{text = text(entry.get())}
		valueText.borderRight = 10
		local switch = createThinButton(right, i18n("Switch"), 60)
		switch:register("mouseClick", function(e) apply(not entry.get()) end)
	else
		local step = entry.step or guessedStep(entry)
		valueText = right:createTextInput{
			id = "MGE-XE-Params:Value:" .. entry.label,
			text = text(entry.get()),
			numeric = true,
			createBorder = true,
		}
		local box = valueText.parent
		box.widthProportional = nil
		box.autoWidth = false
		box.width = 110
		box.borderRight = 6
		-- Each valid number acts while it is typed. Enter shows the value as it was set.
		valueText:registerAfter("textUpdated", function(e)
			local value = tonumber(valueText.text)
			if value then set(value) end
		end)
		local function nudge(by)
			tes3ui.acquireTextInput(nil)
			-- Six digits: many small steps in 32-bit floats do not add up to 0.7499996.
			apply(tonumber(string.format("%.6g", entry.get() + by)))
		end
		valueText:register("keyEnter", function(e) nudge(0) end)
		local decr = createThinButton(right, "-", 25)
		local incr = createThinButton(right, "+", 25)
		decr:register("mouseClick", function(e) nudge(-step) end)
		incr:register("mouseClick", function(e) nudge(step) end)
	end
	local reset = createThinButton(right, i18n("Reset"), 60)
	reset.borderLeft = 6

	local function toStart() apply(entry.start) end
	reset:register("mouseClick", function(e) toStart() end)
	return toStart
end

-- Opens the window for a post shader (`target.shader`) or for a group of the parameters
-- of the renderer (`target.group`).
function this.open(target)
	local i18n = this.i18n

	local menu = tes3ui.findMenu("MenuMGE-XE-Params")
	if menu then menu:destroy() end

	local shader = target.shader
	local title = shader and this.title(shader.name) or (target.group .. " " .. i18n("BuiltinSuffix"))
	local entries = shader and entriesOfShader(shader) or entriesOfGroup(target.group)

	-- The place and the size are not kept from the session before: a saved state can hide
	-- the window (the game saves a menu that was made out of menu mode as not visible).
	menu = tes3ui.createMenu{id = "MenuMGE-XE-Params", dragFrame = true}
	menu.text = i18n("Parameters") .. ": " .. title
	menu.width = 540
	-- No taller than the screen, with room for the title above the window.
	local _, screenHeight = tes3ui.getViewportSize()
	menu.height = math.min(screenHeight - 60, 130 + 36 * math.max(1, #entries))
	menu.alpha = 1.0 -- the text of the menu behind the window does not show through
	menu.minWidth = 440
	menu.minHeight = 240
	-- At the left of the screen, so that the picture stays in view.
	menu.positionX = -0.5 * menu.maxWidth + 20
	menu.positionY = 0.5 * menu.height
	menu.visible = true

	-- The result of the last load of the shader, when one is known.
	local status = menu:createLabel{id = "MGE-XE-Params:Status", text = ""}
	status.wrapText = true
	status.widthProportional = 1.0
	status.borderLeft = 8
	status.borderRight = 8
	status.borderBottom = 6
	local function showStatus()
		local last = shader and hotreload.last[shader.name]
		if not last then
			status.visible = false
		elseif last.unknown then
			status.visible = true
			status.text = i18n("ShaderNoAnswer")
			status.color = tes3ui.getPalette("normal_color")
		else
			status.visible = true
			status.text = last.ok and i18n("ShaderReloaded") or (i18n("ShaderError") .. " " .. i18n("ShaderSeeMessage"))
			status.color = tes3ui.getPalette(last.ok and "positive_color" or "negative_color")
		end
	end
	showStatus()

	local pane = menu:createVerticalScrollPane{id = "MGE-XE-Params:Pane"}
	pane.widthProportional = 1.0
	pane.heightProportional = 1.0
	pane.borderLeft = 8
	pane.borderRight = 8

	local content = pane:getContentElement()
	local resets = {}
	if #entries == 0 then
		content:createLabel{text = i18n("NoParameters")}
	end
	for _, entry in ipairs(entries) do
		local toStart = createRow(content, entry, menu)
		if toStart then table.insert(resets, toStart) end
	end

	-- Bottom bar: load the shader again, all back to the start values, close.
	local bar = menu:createBlock{}
	bar.widthProportional = 1.0
	bar.autoHeight = true
	bar.childAlignY = 0.5
	bar.borderAllSides = 8

	if shader then
		local reload = bar:createButton{id = "MGE-XE-Params:Reload", text = i18n("Reload")}
		reload:register("mouseClick", function(e) hotreload.reload(shader) end)
	end
	local resetAll = bar:createButton{id = "MGE-XE-Params:ResetAll", text = i18n("ResetAll")}
	resetAll:register("mouseClick", function(e)
		for _, toStart in ipairs(resets) do toStart() end
	end)
	local right = bar:createBlock{}
	right.widthProportional = 1.0
	right.autoHeight = true
	right.childAlignX = 1.0
	local close = right:createButton{text = i18n("Close")}
	close:register("mouseClick", function(e) menu:destroy() end)

	-- A load of the shader while the window is open: its result shows, and the window is
	-- made again when the shader compiles, because its variables can be other ones.
	hotreload.onResult = function(name)
		local open = tes3ui.findMenu("MenuMGE-XE-Params")
		if not open or not shader or name ~= shader.name then return end
		local last = hotreload.last[name]
		if last and last.ok then
			this.open(target)
		else
			showStatus()
			open:updateLayout()
		end
	end
	menu:register("destroy", function() hotreload.onResult = nil end)

	-- Run layout twice to iron out use of proportional sizing on multiple branches.
	menu:updateLayout()
	menu:updateLayout()
	return menu
end

return this
