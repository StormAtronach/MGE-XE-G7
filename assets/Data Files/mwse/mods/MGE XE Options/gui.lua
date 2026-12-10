--[[
	The game menu of MGE XE: the entry "MGE XE" of the Mod Config menu.

	Its pages are made of mwse.mcm parts, one control for each row of bindings.lua. A change
	acts at once. The line at the top of each page counts the changes that are not kept yet,
	with Keep (writes mgeXE.toml) and Undo (changes.lua). A close of the Mod Config menu with
	changes asks Keep or Undo after the close: mwse.mcm cannot stop a close.

	The automatic distances follow the setup program's switch and mode (autodistances.lua).
	While the switch is on, the distances that the rule sets are shown and cannot be changed.
]]--

local this = {}

local bindings = require("MGE XE Options.bindings")
local changes = require("MGE XE Options.changes")
local autodistances = require("MGE XE Options.autodistances")
local shaderparams = require("MGE XE Options.shaderparams")
local hotreload = require("MGE XE Options.hotreload")
local debugviews = require("MGE XE Options.debugviews")

local i18n = mwse.loadTranslations("MGE XE Options")

-- Terrain horizon culling of the Direct3D 9 renderer. d3d8.dll gives its values through
-- LuaJIT's FFI, because MWSE's mge API does not have them. An older d3d8.dll without the
-- exports gives no horizon rows. The wgpu renderer does not read them: there they are hidden.
local ffi = require("ffi")

-- cdef is global to the LuaJIT state; a second definition after a reload is ignored.
pcall(ffi.cdef, [[
	float MGE_HorizonGetParam(int id);
	void MGE_HorizonSetParam(int id, float value);
]])

local horizonFfi = nil
do
	local ok, lib = pcall(ffi.load, "d3d8")
	if ok and pcall(function() lib.MGE_HorizonGetParam(0) end) then
		horizonFfi = lib
	end
end

-- The horizon parameter ids, shared with apiffi.cpp and mgeHost64. See
-- docs/architecture/horizon-culling.md section 10.2.
local horizonId = {
	culling = 0,
	heightBias = 1,
	objectBias = 2,
	nearExclude = 3,
	ringStep = 4,
	maxRange = 5,
	bins = 6,
	sampleSpacing = 7,
	adaptiveGate = 8,
	hierarchicalMarch = 9,
}

-- The pages, in their order. A page with `wgpu` shows only on the wgpu renderer.
local pages = {
	{ id = "common", label = "PageCommon", help = "PageCommonHelp" },
	{ id = "display", label = "PageDisplay", help = "PageDisplayHelp" },
	{ id = "distantLand", label = "PageDistantLand", help = "PageDistantLandHelp" },
	{ id = "sky", label = "PageSky", help = "PageSkyHelp" },
	{ id = "water", label = "PageWater", help = "PageWaterHelp" },
	{ id = "light", label = "PageLight", help = "PageLightHelp" },
	{ id = "effects", label = "PageEffects", help = "PageEffectsHelp" },
	{ id = "developer", label = "PageDeveloper", help = "DebugNotSaved", wgpu = true },
}

-- The state of the automatic distances, read again when a page is made.
local autoState = { on = false, mode = 0 }

-- The template of the menu, for a new make of its page after an Undo.
local template = nil

-- Each control of a setting, by the setting's name: its getter, its setter, and the components
-- that show it (a setting of the page Common has two).
local settings = {}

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
	return true
end

-- Updates the horizon of the Direct3D 9 renderer for a new draw distance (the values that the
-- old menu set with its own automatic distances).
local function updateHorizon(drawDistance)
	if not horizonFfi or debugviews.available() then
		return
	end
	local maxRange = math.min(drawDistance * 0.75, 30.0) * 8192.0
	local ringStep = maxRange > 12.0 * 8192.0 and 8192.0 or 4096.0
	local bins = 512.0
	local queryBudget = 48000.0
	local sampleSpacing = (maxRange * bins) / queryBudget
	if horizonFfi.MGE_HorizonGetParam(horizonId.hierarchicalMarch) ~= 0 then
		sampleSpacing = math.min(1024.0, sampleSpacing)
	end
	horizonFfi.MGE_HorizonSetParam(horizonId.maxRange, maxRange)
	horizonFfi.MGE_HorizonSetParam(horizonId.ringStep, ringStep)
	horizonFfi.MGE_HorizonSetParam(horizonId.bins, bins)
	horizonFfi.MGE_HorizonSetParam(horizonId.sampleSpacing, sampleSpacing)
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
	updateHorizon(mge.distantLandRenderConfig.drawDistance)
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

-- The text of a derived row, at the end of its description.
local function derivedText()
	return i18n(autoState.mode == 0 and "DerivedFromDrawDistance" or "DerivedFromFogEnd")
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
	local derived = row.field ~= nil and function() return autodistances.derives(autoState, row.field) end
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
		postCreate = markShown,
	}
	if derived then
		data.checkDisabled = derived
		data.getMouseOverText = function(self)
			if derived() then
				return string.format("%s\n\n%s", self.description or "", derivedText())
			end
			return self.description
		end
	end

	local component
	if row.control == "onoff" then
		component = parent:createOnOffButton(data)
	elseif row.control == "slider" then
		data.min = row.min
		data.max = row.max
		data.step = row.step
		data.jump = row.step * 10
		data.decimalPlaces = row.decimals
		-- mwse.mcm prints the raw value when decimalPlaces is 0; a value that is not on a step
		-- (the field of view that the aspect ratio gives) then shows all its digits.
		local labelFormat = string.format("%%.%df", row.decimals)
		data.convertToLabelValue = function(_, value)
			return string.format(labelFormat, value)
		end
		component = parent:createSlider(data)
	elseif row.control == "dropdown" then
		data.options = {}
		for _, option in ipairs(row.options) do
			table.insert(data.options, { label = i18n(option.label), value = option.value })
		end
		-- The dropdown keeps the option of its first make; the value can have changed since then
		-- (an Undo, another mod).
		data.postCreate = function(self)
			markShown(self)
			self.selectedOption = self:getOption()
			self.elements.textBox.text = self.selectedOption and self.selectedOption.label or ""
		end
		component = parent:createDropdown(data)
	end
	table.insert(setting.components, component)
end

-- The line of the changes that are not kept, with Keep and Undo. It also reads the state of
-- the automatic distances again, before the rows of its page are made.
local function addChangeLine(page)
	page:createCategory{
		postCreate = function(self)
			autoState = autodistances.state()
			local block = self.elements.subcomponentsContainer:createBlock{}
			block.widthProportional = 1.0
			block.autoHeight = true
			block.childAlignY = 0.5
			block.borderBottom = 6
			local label = block:createLabel{}
			label.widthProportional = 1.0
			local keep = block:createButton{ text = i18n("Keep") }
			local undo = block:createButton{ text = i18n("Undo") }

			local function show()
				local count = changes.count(currentValue)
				if count == 0 then
					label.text = i18n("NoChanges")
				else
					label.text = i18n("ChangesNotKept", { count = count })
				end
				keep.visible = count > 0
				undo.visible = count > 0
				block:getTopLevelMenu():updateLayout()
			end
			keep:register(tes3.uiEvent.mouseClick, function()
				changes.keep()
				tes3.messageBox{ message = i18n("MsgSaved") }
			end)
			undo:register(tes3.uiEvent.mouseClick, function()
				this.undo()
			end)
			changes.listen(block, show)
			show()
		end,
	}
end

-- One line on the state of the automatic distances: the setup program owns it.
local function addAutoDistanceLine(page)
	page:createCategory{
		postCreate = function(self)
			local text
			if not autoState.on then
				text = i18n("AutoDistancesOff")
			else
				text = i18n("AutoDistancesOn" .. autoState.mode)
			end
			local label = self.elements.subcomponentsContainer:createLabel{ text = text }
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

-- The shader list: a click on a name turns the shader on or off; Parameters opens its values.
-- mwse.mcm has no list with a button for each row, so the list is made by hand.
local function addShaderList(page)
	page:createCategory{
		label = i18n("ShaderList"),
		postCreate = function(self)
			local parent = self.elements.subcomponentsContainer
			local function addShaderRow()
				local row = createRow(parent)
				local nameBlock = row:createBlock{}
				nameBlock.widthProportional = 1.0
				nameBlock.autoHeight = true
				local params = createThinButton(row, i18n("Parameters"))
				params.minWidth = 90
				params.borderRight = 10
				return nameBlock, params
			end
			for _, shader in pairs(mge.shaders.list) do
				local nameBlock, params = addShaderRow()
				local text = nameBlock:createTextSelect{ text = shader.name }
				local function showState()
					text.widget.state = shader.enabled and tes3.uiState.normal or tes3.uiState.disabled
				end
				showState()
				local name = "shaders.chain:" .. shader.name
				text:register(tes3.uiEvent.mouseClick, function()
					local old = shader.enabled
					changes.record(name, old, function(value) shader.enabled = value end)
					shader.enabled = not old
					showState()
					changes.changed()
				end)
				settings[name] = settings[name] or { get = function() return shader.enabled end, components = {} }
				params:register(tes3.uiEvent.mouseClick, function() shaderparams.open{ shader = shader } end)
			end
			-- The parts of the wgpu renderer itself that have parameters (its water).
			for _, group in ipairs(shaderparams.builtinGroups()) do
				local nameBlock, params = addShaderRow()
				nameBlock:createLabel{ text = group .. " " .. i18n("BuiltinSuffix") }
				params:register(tes3.uiEvent.mouseClick, function() shaderparams.open{ group = group } end)
			end

			-- A shader is loaded again when its file changes: for the author of a shader. The
			-- switch is this mod's own setting, not a setting of mgeXE.toml.
			local row = createRow(parent)
			row.borderTop = 12
			local label = row:createLabel{ text = i18n("HotReload") }
			label.widthProportional = 1.0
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

-- The horizon culling of the Direct3D 9 renderer, as the old menu had it. Its values are not
-- counted by Keep and Undo; Keep writes them with the rest.
local function addHorizon(page)
	page:createCategory{
		label = i18n("horizonCulling"),
		postCreate = function(self)
			local parent = self.elements.subcomponentsContainer
			local function addToggle(id, labelKey)
				local row = createRow(parent)
				row:createLabel{ text = i18n(labelKey) }.widthProportional = 1.0
				local b = createThinButton(row, "")
				local function show()
					b.text = horizonFfi.MGE_HorizonGetParam(id) ~= 0 and i18n("On") or i18n("Off")
				end
				show()
				b:register(tes3.uiEvent.mouseClick, function()
					local on = horizonFfi.MGE_HorizonGetParam(id) ~= 0
					horizonFfi.MGE_HorizonSetParam(id, on and 0 or 1)
					show()
				end)
			end
			local function addEdit(id, labelKey, smallDelta, largeDelta)
				local row = createRow(parent)
				row:createLabel{ text = i18n(labelKey) }.widthProportional = 1.0
				local value = row:createLabel{}
				value.minWidth = 60
				value.borderRight = 10
				local function show()
					value.text = string.format("%.0f", horizonFfi.MGE_HorizonGetParam(id))
				end
				show()
				for _, delta in ipairs({ -largeDelta, -smallDelta, smallDelta, largeDelta }) do
					local text = delta > 0 and "+" or "-"
					if math.abs(delta) == largeDelta then
						text = text .. "1"
					end
					local b = createThinButton(row, text)
					b:register(tes3.uiEvent.mouseClick, function()
						horizonFfi.MGE_HorizonSetParam(id, horizonFfi.MGE_HorizonGetParam(id) + delta)
						show()
						row:getTopLevelMenu():updateLayout()
					end)
				end
			end
			addToggle(horizonId.culling, "horizonCulling")
			addToggle(horizonId.adaptiveGate, "horizonAdaptiveGate")
			addEdit(horizonId.heightBias, "horizonHeightBias", 64, 256)
			addEdit(horizonId.objectBias, "horizonObjectBias", 32, 128)
			addEdit(horizonId.nearExclude, "horizonNearExclude", 128, 8192)
			addEdit(horizonId.ringStep, "horizonRingStep", 128, 8192)
			addEdit(horizonId.maxRange, "horizonMaxRange", 128, 8192)
			addEdit(horizonId.bins, "horizonBins", 64, 256)
			addEdit(horizonId.sampleSpacing, "horizonSampleSpacing", 64, 256)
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
			local function showView()
				viewButton.text = i18n("DebugView_" .. debugviews.view())
				help.text = i18n("DebugViewHelp_" .. debugviews.view())
			end
			showView()
			viewButton:register(tes3.uiEvent.mouseClick, function()
				debugviews.nextView()
				showView()
				parent:getTopLevelMenu():updateLayout()
			end)

			-- The terms of the views of the water and of the post chain.
			for _, name in ipairs({ "water", "post" }) do
				local key = name == "water" and "DebugWaterTerm" or "DebugPostTerm"
				local termRow = createRow(parent)
				termRow.borderTop = 8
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

-- Adds the controls of a row to a page.
local function addRow(page, row)
	if not row.available() then
		return
	end
	if row.control == "shaders" then
		addShaderList(page)
	elseif row.weathers then
		local category = page:createCategory{ label = i18n(row.label), description = i18n(row.help) }
		for weather = 0, 9 do
			addControl(category, row, weather, weatherLabel(weather))
		end
	else
		addControl(page, row, nil, i18n(row.label))
	end
end

-- Puts back the old value of each change, then makes the page again with the old values.
function this.undo()
	changes.undo()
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
					changes.keep()
					tes3.messageBox{ message = i18n("MsgSaved") }
				end },
				{ text = i18n("Undo"), callback = function()
					showOptionsMenu()
					changes.undo()
				end },
			},
		}
	end, timer.real)
end

-- Registers the entry "MGE XE" of the Mod Config menu.
function this.register()
	if not mge.render then
		-- An MGE XE older than these options.
		local old = mwse.mcm.createTemplate{ name = "MGE XE" }
		old:createPage{}:createInfo{ text = i18n("PleaseUpgrade") }
		old:register()
		return
	end

	template = mwse.mcm.createTemplate{ name = "MGE XE" }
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
				description = i18n(pageInfo.help),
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
			if pageInfo.id == "distantLand" and horizonFfi and not wgpu then
				addHorizon(page)
			end
			if pageInfo.id == "developer" then
				addDebugViews(page)
			end
		end
	end

	template:register()
end

return this
