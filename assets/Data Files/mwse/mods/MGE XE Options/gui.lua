--[[
	The game menu of Numidium: the entry "Numidium" of the Mod Config menu.

	Its pages are made of mwse.mcm parts, one control for each row of bindings.lua. A change
	acts at once. The line at the top of each page counts the changes that are not kept yet,
	with Keep (writes mgeXE.toml) and Undo (changes.lua). A close of the Mod Config menu with
	changes asks Keep or Undo after the close: mwse.mcm cannot stop a close.

	The automatic distances follow the setup program's switch and mode (autodistances.lua).
	While the switch is on, the distances that the rule sets are not shown.

	The menu shows only what a player can act on: a page or a row has a help text only when its
	name does not say enough, and a line without news is empty.
]]--

local this = {}

local bindings = require("MGE XE Options.bindings")
local changes = require("MGE XE Options.changes")
local autodistances = require("MGE XE Options.autodistances")
local shaderparams = require("MGE XE Options.shaderparams")
local hotreload = require("MGE XE Options.hotreload")
local debugviews = require("MGE XE Options.debugviews")

local i18n = mwse.loadTranslations("MGE XE Options")
local ffi = require("ffi")

-- MWSE's mge API has no function for the chain of the shaders: d3d8.dll gives it (apiffi.cpp).
pcall(ffi.cdef, [[
	int MGE_ShaderChainSet(const char* name, int wanted);
	int MGE_WeatherSettingKeep(int weather, int field, float value);
]])
local d3d8 = nil
do
	local ok, lib = pcall(ffi.load, "d3d8")
	if ok and pcall(function() return lib.MGE_WeatherSettingKeep end) then
		d3d8 = lib
	end
end

-- The pages, in their order. A page with `wgpu` shows only on the wgpu renderer.
local pages = {
	{ id = "common", label = "PageCommon", help = "PageCommonHelp" },
	{ id = "display", label = "PageDisplay" },
	{ id = "distantLand", label = "PageDistantLand" },
	{ id = "sky", label = "PageSky" },
	{ id = "water", label = "PageWater" },
	{ id = "light", label = "PageLight" },
	{ id = "effects", label = "PageEffects", help = "PageEffectsHelp" },
	{ id = "developer", label = "PageDeveloper", help = "DebugNotSaved", wgpu = true },
}

-- The state of the automatic distances, read again when a page is made.
local autoState = { on = false, mode = 0 }

-- The weather whose settings the page of the sky shows (0 to 9), set when a page is made.
local shownWeather = 0

-- The template of the menu, for a new make of its page after an Undo.
local template = nil

-- Each control of a setting, by the setting's name: its getter, its setter, and the components
-- that show it (a setting of the page Common has two).
local settings = {}

-- True while the list of the shaders that mods control is open. It is closed at the start of the
-- game: the player can change little there, and it can be long.
local modShadersShown = false

-- The shaders that the player turned on or off here since the last Keep, by name.
local chosenShaders = {}

-- The last value that the player chose for each weather setting, by the setting's name.
local chosenWeather = {}

-- The numbers of the weather fields for d3d8.dll.
local weatherFields = { wind = 0, fog_ratio = 1, fog_offset = 2 }

-- The rows of the distances, by their field of mge.distantLandRenderConfig.
local distanceRows = {}

-- The name of a setting: its key, with the weather's number in place of `*`.
local function settingName(row, weather)
	if weather == nil then
		return row.key
	end
	return (row.key:gsub("%*", tostring(weather)))
end

-- Two values are the same when they are equal, or two numbers within 0.0001.
local function same(a, b)
	if type(a) == "number" and type(b) == "number" then
		return math.abs(a - b) <= 0.0001
	end
	return a == b
end

local function currentValue(name)
	return settings[name].get()
end

-- Shows the value of each visible control of a setting again (a slider that the rule set).
local function showValue(name)
	for _, component in ipairs(settings[name].components) do
		if component.shown and component.elements.slider then
			component:updateWidgetValue()
			component:updateValueLabel()
		elseif component.shown and component.elements.button then
			component:setText(component:getText())
		end
	end
end

-- Sets a value through the setter of its setting, and notes the value from before for Undo.
local function setValue(name, value)
	local setting = settings[name]
	local old = setting.get()
	if same(old, value) then
		return false
	end
	changes.record(name, old, setting.set)
	setting.set(value)
	if name:find("^distant_land%.weather%.") then
		chosenWeather[name] = value
	end
	return true
end

-- Sets the distances that the rule derives from the player's inputs.
local function applyAutoDistances()
	local values = autodistances.derive(autoState)
	if not values then
		return
	end
	for _, field in ipairs(autodistances.fields) do
		local row = distanceRows[field]
		if row and autodistances.derives(autoState, field) and setValue(row.key, values[field]) then
			showValue(row.key)
		end
	end
end

-- Applies a value that a control gave: the setter, then the rule when the value is one of its
-- inputs. Undo does not come here, so it never runs the rule.
local function apply(name, row, value)
	if value == nil or not setValue(name, value) then
		return
	end
	if row.field and autodistances.isInput(autoState, row.field) then
		applyAutoDistances()
	end
	changes.changed()
end

-- Notes that a component is on the screen, until its page goes.
local function markShown(component)
	component.shown = true
	component.elements.outerContainer:registerAfter(tes3.uiEvent.destroy, function()
		component.shown = false
	end)
end

local function weatherLabel(weather)
	return i18n(string.format("Weather%d", weather))
end

-- Shows the current value of a dropdown. The dropdown keeps the option of its first make, and
-- the value can have changed since then (an Undo, another mod).
local function showDropdownValue(dropdown)
	dropdown.selectedOption = dropdown:getOption()
	dropdown.elements.textBox.text = dropdown.selectedOption and dropdown.selectedOption.label or ""
end

-- Puts an input box beside a slider whose range is shorter than the setting's own: the box
-- takes any value that the setting allows. A typed value acts on Enter, because a distance
-- would jump on the way to it ("1" before "12").
local function addValueBox(component, name, row)
	local updateValueLabel = component.updateValueLabel
	function component:updateValueLabel()
		local box = self.elements.valueBox
		if not box then
			updateValueLabel(self)
			return
		end
		self.elements.label.text = self.label
		box.text = self:convertToLabelValue(self.variable.value)
	end

	-- The slider stops at its end for a value past it.
	local updateWidgetValue = component.updateWidgetValue
	function component:updateWidgetValue()
		updateWidgetValue(self)
		local widget = self.elements.slider.widget
		widget.current = math.clamp(widget.current, 0, widget.max)
	end

	local postCreate = component.postCreate
	function component:postCreate()
		postCreate(self)
		self.elements.sliderBlock.childAlignY = 0.5
		local box = self.elements.sliderBlock:createTextInput{ text = "", numeric = true, createBorder = true }
		box.parent.widthProportional = nil
		box.parent.autoWidth = false
		box.parent.width = 60
		box.parent.borderLeft = 6
		box:register(tes3.uiEvent.keyEnter, function()
			local value = tonumber(box.text)
			tes3ui.acquireTextInput(nil)
			if value then
				apply(name, row, math.clamp(value, row.min, row.max))
			end
			showValue(name)
			box:getTopLevelMenu():updateLayout()
		end)
		self.elements.valueBox = box
		self:updateValueLabel()
	end
end

-- Adds the control of a setting to `parent` (a page or a category).
local function addControl(parent, row, weather, label)
	local name = settingName(row, weather)
	local setting = settings[name]
	if not setting then
		setting = {
			get = function() return row.get(weather) end,
			set = function(value) row.set(value, weather) end,
			components = {},
		}
		settings[name] = setting
	end

	-- A slider gives its value while it is dragged; the value acts when the slider is let go.
	local pending = nil
	local data = {
		label = label,
		description = row.help and i18n(row.help) or nil,
		variable = mwse.mcm.createCustom{
			getter = function()
				if pending ~= nil then
					return pending
				end
				return setting.get()
			end,
			setter = function(_, value)
				pending = value
			end,
		},
		callback = function()
			local value = pending
			pending = nil
			apply(name, row, value)
		end,
		postCreate = function(self)
			markShown(self)
			if row.field and autodistances.derives(autoState, row.field) then
				self.elements.outerContainer.visible = false
			end
		end,
	}

	local component
	if row.control == "onoff" then
		component = parent:createOnOffButton(data)
	elseif row.control == "slider" then
		data.min = row.sliderMin or row.min
		data.max = row.sliderMax or row.max
		data.step = row.step
		data.jump = row.step * 10
		data.decimalPlaces = row.decimals
		-- mwse.mcm prints the raw value when decimalPlaces is 0; a value that is not on a step
		-- (the field of view that the aspect ratio gives) then shows all its digits.
		local labelFormat = string.format("%%.%df", row.decimals)
		data.convertToLabelValue = function(_, value)
			return string.format(labelFormat, value)
		end
		if row.sliderMax then
			data.description = string.format("%s %s", data.description, i18n("TypeValue"))
		end
		component = parent:createSlider(data)
		if row.sliderMax then
			addValueBox(component, name, row)
		end
	elseif row.control == "dropdown" then
		data.options = {}
		for _, option in ipairs(row.options) do
			table.insert(data.options, { label = i18n(option.label), value = option.value })
		end
		data.postCreate = function(self)
			markShown(self)
			showDropdownValue(self)
		end
		component = parent:createDropdown(data)
	end
	table.insert(setting.components, component)
end

-- Writes the changes: mgeXE.toml with the chain of the player's shaders, and the file of the
-- shader values.
local function keep()
	for name, on in pairs(chosenShaders) do
		if d3d8 then d3d8.MGE_ShaderChainSet(name, on and 1 or 0) end
	end
	-- Mods set the weather too, so only what the player changed goes into the file, with the
	-- player's own value.
	for name, value in pairs(chosenWeather) do
		local old = changes.before(name)
		if d3d8 and old ~= nil and not same(old, value) then
			local weather, field = name:match("(%d+)%.([%w_]+)$")
			d3d8.MGE_WeatherSettingKeep(tonumber(weather), weatherFields[field], value)
		end
	end
	changes.keep()
	chosenShaders = {}
	chosenWeather = {}
	shaderparams.save()
	tes3.messageBox{ message = i18n("MsgSaved") }
end

-- The line of the changes that are not kept, with Keep and Undo. It also reads the state of
-- the automatic distances and the weather again, before the rows of its page are made.
local function addChangeLine(page)
	page:createCategory{
		postCreate = function(self)
			autoState = autodistances.state()
			local weather = tes3.getCurrentWeather()
			shownWeather = weather and weather.index or 0
			local block = self.elements.subcomponentsContainer:createBlock{}
			block.widthProportional = 1.0
			block.autoHeight = true
			-- The height stays the same without changes, so the rows below do not move.
			block.minHeight = 30
			block.childAlignY = 0.5
			local label = block:createLabel{}
			label.widthProportional = 1.0
			local keepButton = block:createButton{ text = i18n("Keep") }
			local undo = block:createButton{ text = i18n("Undo") }

			local function show()
				local count = changes.count(currentValue)
				label.text = count > 0 and i18n("ChangesNotKept", { count = count }) or ""
				keepButton.visible = count > 0
				undo.visible = count > 0
				block:getTopLevelMenu():updateLayout()
			end
			keepButton:register(tes3.uiEvent.mouseClick, keep)
			undo:register(tes3.uiEvent.mouseClick, function()
				this.undo()
			end)
			changes.listen(block, show)
			show()
		end,
	}
end

-- While the automatic distances are on, one line in place of the rows that they set.
local function addAutoDistanceLine(page)
	page:createCategory{
		postCreate = function(self)
			if not autoState.on then
				return
			end
			local label = self.elements.subcomponentsContainer:createLabel{ text = i18n("AutoDistancesOn") }
			label.wrapText = true
			label.borderBottom = 6
		end,
	}
end

-- A small button in a block of controls made by hand.
local function createThinButton(parent, text)
	local b = parent:createButton{ text = text }
	b.contentPath = "menu_thin_border.nif"
	b.borderAllSides = 0
	b.paddingAllSides = 1
	b.autoWidth = true
	b.autoHeight = true
	return b
end

local function createRow(parent)
	local row = parent:createBlock{}
	row.widthProportional = 1.0
	row.autoHeight = true
	row.childAlignY = 0.5
	return row
end

-- A row with a place for a name and the button Parameters.
local function createParametersRow(parent)
	local row = createRow(parent)
	local nameBlock = row:createBlock{}
	nameBlock.widthProportional = 1.0
	nameBlock.autoHeight = true
	local params = createThinButton(row, i18n("Parameters"))
	params.minWidth = 90
	params.borderRight = 10
	return nameBlock, params
end

-- The names of the player's own chain, `[shaders] chain` of mgeXE.toml, in lower case.
local function chainNames()
	local names = {}
	local settings = toml.loadFile("mgeXE.toml")
	for _, name in ipairs(settings and settings.shaders and settings.shaders.chain or {}) do
		names[name:lower()] = true
	end
	return names
end

-- A shader by its name, loaded when it is not. A shader starts on; one that is loaded for its
-- parameters only is off.
local function loadShader(name, on)
	local shader = mge.shaders.find{ name = name }
	if not shader then
		shader = mge.shaders.load{ name = name }
		if shader then
			shader.enabled = on
		else
			tes3.messageBox{ message = string.format("%s: %s", name, i18n("ShaderNotLoaded")) }
		end
	end
	return shader
end

local function isShaderOn(name)
	local shader = mge.shaders.find{ name = name }
	return shader ~= nil and shader.enabled
end

local function setShaderOn(name, on)
	local shader = loadShader(name, on)
	if shader then
		shader.enabled = on
		-- A shader that a mod controls does not go into the player's chain.
		if chainNames()[name:lower()] or shaderparams.isForPlayer(name) then
			chosenShaders[name] = on
		end
	end
end

-- The row of a shader: On or Off, the title, and Parameters, which opens its values. The tooltip
-- of the title has the file.
local function addShaderRow(parent, name)
	local nameBlock, params = createParametersRow(parent)
	nameBlock.childAlignY = 0.5
	local button = createThinButton(nameBlock, "")
	-- One width for On and Off, so that the titles stand in line.
	button.minWidth = 44
	button.borderRight = 10
	local text = nameBlock:createTextSelect{ text = shaderparams.title(name) }
	local function showState()
		local on = isShaderOn(name)
		button.text = on and i18n("On") or i18n("Off")
		text.widget.state = on and tes3.uiState.normal or tes3.uiState.disabled
	end
	showState()
	text:register(tes3.uiEvent.help, function()
		local tooltip = tes3ui.createTooltipMenu()
		tooltip:createLabel{ text = name .. ".wgsl" }
	end)
	local setting = "shaders.chain:" .. name
	local function toggle()
		local old = isShaderOn(name)
		changes.record(setting, old, function(value) setShaderOn(name, value) end)
		setShaderOn(name, not old)
		showState()
		parent:getTopLevelMenu():updateLayout()
		changes.changed()
	end
	button:register(tes3.uiEvent.mouseClick, toggle)
	text:register(tes3.uiEvent.mouseClick, toggle)
	settings[setting] = settings[setting] or { get = function() return isShaderOn(name) end, components = {} }
	params:register(tes3.uiEvent.mouseClick, function()
		local shader = loadShader(name, false)
		if shader then shaderparams.open{ shader = shader } end
	end)
end

local function addHelpLine(parent, text)
	local line = parent:createLabel{ text = text }
	line.wrapText = true
	line.borderBottom = 6
end

-- The rows of the shaders that mods control, behind a line with their number and a button that
-- opens and closes the list.
local function addModShaders(parent, names)
	local row = createRow(parent)
	row:createLabel{ text = i18n("ShadersOfModsCount", { count = #names }) }.widthProportional = 1.0
	local button = createThinButton(row, "")
	button.borderRight = 10

	local list = parent:createBlock{}
	list.flowDirection = tes3.flowDirection.topToBottom
	list.widthProportional = 1.0
	list.autoHeight = true
	list.borderTop = 6
	addHelpLine(list, i18n("ShadersOfModsHelp"))
	for _, name in ipairs(names) do addShaderRow(list, name) end

	local function show()
		button.text = modShadersShown and i18n("Hide") or i18n("Show")
		list.visible = modShadersShown
	end
	show()
	button:register(tes3.uiEvent.mouseClick, function()
		modShadersShown = not modShadersShown
		show()
		parent:getTopLevelMenu():updateLayout()
	end)
end

-- The names of the shaders in three lists: the player's own chain; the other installed shaders
-- that the player adjusts (their header has the line `settings`), loaded or not; and the loaded
-- shaders of mods, which their mods turn on and off.
local function shaderLists()
	local chain, seen = chainNames(), {}
	local own, more, mods = {}, {}, {}
	for _, shader in pairs(mge.shaders.list) do
		local name = shader.name
		seen[name:lower()] = true
		if chain[name:lower()] then
			table.insert(own, name)
		elseif shaderparams.isForPlayer(name) then
			table.insert(more, name)
		else
			table.insert(mods, name)
		end
	end
	for _, name in ipairs(shaderparams.installed()) do
		if not seen[name:lower()] then table.insert(more, name) end
	end
	table.sort(more, function(a, b) return shaderparams.title(a):lower() < shaderparams.title(b):lower() end)
	return own, more, mods
end

-- mwse.mcm has no list with a button for each row, so the lists are made by hand.
local function addShaderList(page)
	local own, more, mods
	local function addList(label, names, addRows)
		page:createCategory{
			label = i18n(label),
			postCreate = function(self)
				if #names() == 0 then
					self.elements.outerContainer.visible = false
					return
				end
				addRows(self.elements.subcomponentsContainer, names())
			end,
		}
	end
	local function addRows(parent, names)
		for _, name in ipairs(names) do addShaderRow(parent, name) end
	end
	addList("ShaderList", function()
		-- The first list of the page finds the shaders for all three.
		own, more, mods = shaderLists()
		return own
	end, addRows)
	addList("MoreShaders", function() return more end, function(parent, names)
		addHelpLine(parent, i18n("MoreShadersHelp"))
		addRows(parent, names)
	end)
	addList("ShadersOfMods", function() return mods end, addModShaders)
end

-- For the author of a shader: the parameters of the renderer itself, and the switch that loads
-- a shader again when its file changes. The switch is this mod's own setting, not a setting of
-- mgeXE.toml.
local function addAuthorTools(page)
	page:createCategory{
		label = i18n("RendererParameters"),
		postCreate = function(self)
			local parent = self.elements.subcomponentsContainer
			for _, group in ipairs(shaderparams.builtinGroups()) do
				local nameBlock, params = createParametersRow(parent)
				nameBlock:createLabel{ text = group }
				params:register(tes3.uiEvent.mouseClick, function() shaderparams.open{ group = group } end)
			end

			local row = createRow(parent)
			row.borderTop = 12
			row:createLabel{ text = i18n("HotReload") }.widthProportional = 1.0
			local toggle = createThinButton(row, "")
			local function showToggle()
				toggle.text = hotreload.config.hotReload and i18n("On") or i18n("Off")
			end
			showToggle()
			toggle:register(tes3.uiEvent.mouseClick, function()
				hotreload.setEnabled(not hotreload.config.hotReload)
				showToggle()
				row:getTopLevelMenu():updateLayout()
			end)
		end,
	}
end

-- The renderer's debug views and lines (debugviews.lua). Nothing on this page is saved.
local function addDebugViews(page)
	page:createCategory{
		label = i18n("DebugViewTitle"),
		postCreate = function(self)
			local parent = self.elements.subcomponentsContainer
			local row = createRow(parent)
			row:createLabel{ text = i18n("DebugView") }.widthProportional = 1.0
			local viewButton = createThinButton(row, "")
			local help = parent:createLabel{}
			help.wrapText = true
			help.borderTop = 4
			-- The row of the terms of the views of the water and of the post chain, by view: only
			-- the shown view has its row.
			local termRows = {}
			local function showView()
				for name, termRow in pairs(termRows) do
					termRow.visible = debugviews.view() == name
				end
				viewButton.text = i18n("DebugView_" .. debugviews.view())
				help.text = i18n("DebugViewHelp_" .. debugviews.view())
			end
			showView()
			viewButton:register(tes3.uiEvent.mouseClick, function()
				debugviews.nextView()
				showView()
				parent:getTopLevelMenu():updateLayout()
			end)

			for _, name in ipairs({ "water", "post" }) do
				local key = name == "water" and "DebugWaterTerm" or "DebugPostTerm"
				local termRow = createRow(parent)
				termRow.borderTop = 8
				termRow.visible = debugviews.view() == name
				termRows[name] = termRow
				termRow:createLabel{ text = i18n(key) }.widthProportional = 1.0
				local value = termRow:createLabel{}
				value.borderRight = 10
				local function showTerm()
					local term = debugviews.term(name)
					value.text = string.format("%d: %s", term, i18n(key .. term))
				end
				showTerm()
				for _, delta in ipairs({ -1, 1 }) do
					local b = createThinButton(termRow, delta < 0 and "-" or "+")
					b:register(tes3.uiEvent.mouseClick, function()
						debugviews.changeTerm(name, delta)
						showTerm()
						parent:getTopLevelMenu():updateLayout()
					end)
				end
			end
		end,
	}
	page:createCategory{
		label = i18n("DebugLinesTitle"),
		postCreate = function(self)
			local parent = self.elements.subcomponentsContainer
			for _, source in ipairs(debugviews.lineSources) do
				local row = createRow(parent)
				row:createLabel{ text = i18n("DebugLines_" .. source) }.widthProportional = 1.0
				local button = createThinButton(row, "")
				local function show()
					button.text = debugviews.lineOn(source) and i18n("On") or i18n("Off")
				end
				show()
				button:register(tes3.uiEvent.mouseClick, function()
					debugviews.switchLine(source)
					show()
				end)
			end
		end,
	}
end

-- The settings of the weathers: a choice of the weather, and the settings of that one only.
local function addWeathers(page)
	local blocks = {}
	page:createDropdown{
		label = i18n("Weather"),
		options = (function()
			local options = {}
			for weather = 0, 9 do
				table.insert(options, { label = weatherLabel(weather), value = weather })
			end
			return options
		end)(),
		variable = mwse.mcm.createCustom{
			getter = function() return shownWeather end,
			setter = function(_, weather)
				shownWeather = weather
				for blockWeather, block in pairs(blocks) do
					block.visible = blockWeather == weather
				end
				blocks[weather]:getTopLevelMenu():updateLayout()
			end,
		},
		postCreate = showDropdownValue,
	}
	for weather = 0, 9 do
		local category = page:createCategory{
			postCreate = function(self)
				blocks[weather] = self.elements.outerContainer
				blocks[weather].visible = weather == shownWeather
			end,
		}
		for _, row in ipairs(bindings) do
			if row.weathers then
				addControl(category, row, weather, i18n(row.label))
			end
		end
	end
end

-- Adds the controls of a row to a page.
local function addRow(page, row)
	if not row.available() then
		return
	end
	if row.control == "shaders" then
		addShaderList(page)
	elseif row.weathers then
		-- The first of these rows adds them all.
		if not page.hasWeathers then
			page.hasWeathers = true
			addWeathers(page)
		end
	else
		addControl(page, row, nil, i18n(row.label))
	end
end

-- Puts back the old value of each change, then makes the page again with the old values.
function this.undo()
	changes.undo()
	-- The Parameters window shows the values from before the Undo.
	local parameters = tes3ui.findMenu("MenuMGE-XE-Params")
	if parameters then
		parameters:destroy()
	end
	if template and template.currentPage and template.elements and template.elements.pageBlock then
		template:clickTab(template.currentPage)
	end
end

-- Shows the options menu again after the close question.
local function showOptionsMenu()
	local options = tes3ui.findMenu("MenuOptions")
	if options then
		options.visible = true
	end
end

-- After a close with changes: Keep or Undo. The Mod Config menu shows the options menu again
-- after this callback, and the question box lets the menus behind it show through. So the
-- question waits one frame and hides the options menu until it has an answer.
local function askAfterClose()
	local count = changes.count(currentValue)
	if count == 0 then
		return
	end
	timer.delayOneFrame(function()
		local options = tes3ui.findMenu("MenuOptions")
		if options then
			options.visible = false
		end
		tes3ui.showMessageMenu{
			message = i18n("CloseQuestion", { count = count }),
			buttons = {
				{ text = i18n("Keep"), callback = function()
					showOptionsMenu()
					keep()
				end },
				{ text = i18n("Undo"), callback = function()
					showOptionsMenu()
					changes.undo()
				end },
			},
		}
	end, timer.real)
end

-- Registers the entry "Numidium" of the Mod Config menu.
function this.register()
	if not mge.render then
		-- An MGE XE older than these options.
		local old = mwse.mcm.createTemplate{ name = "MGE XE" }
		old:createPage{}:createInfo{ text = i18n("PleaseUpgrade") }
		old:register()
		return
	end

	template = mwse.mcm.createTemplate{ name = "Numidium" }
	template.onClose = askAfterClose
	local wgpu = debugviews.available()

	for _, field in ipairs(autodistances.fields) do
		for _, row in ipairs(bindings) do
			if row.field == field then
				distanceRows[field] = row
			end
		end
	end

	for _, pageInfo in ipairs(pages) do
		if not pageInfo.wgpu or wgpu then
			local page = template:createSideBarPage{
				label = i18n(pageInfo.label),
				description = pageInfo.help and i18n(pageInfo.help),
			}
			addChangeLine(page)
			if pageInfo.id == "distantLand" or pageInfo.id == "sky" then
				addAutoDistanceLine(page)
			end
			for _, row in ipairs(bindings) do
				if row.page == pageInfo.id or (pageInfo.id == "common" and row.common) then
					addRow(page, row)
				end
			end
			if pageInfo.id == "developer" then
				addAuthorTools(page)
				addDebugViews(page)
			end
		end
	end

	template:register()
end

return this
