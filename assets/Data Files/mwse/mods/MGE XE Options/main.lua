--[[
    Mod: MGE XE In-game Config
    Author: Hrnchamd
    Version: 1.0
]]--

local gui = require("MGE XE Options.gui")
local shaderparams = require("MGE XE Options.shaderparams")
local hotreload = require("MGE XE Options.hotreload")
require("MGE XE Options.events")
local i18n = mwse.loadTranslations("MGE XE Options")

-- MCM: the pages of the game menu (gui.lua).

event.register("modConfigReady", function ()
	gui.register()
end)

-- Video options

local function addGammaResetButton(e)
	if not e.newlyCreated then return end

	local gamma = e.element:findChild("MenuVideo_GamaSlider")
	if gamma then
		local r = gamma.parent:createButton{ id = "MGE-XE:ResetGamma", text = i18n("Reset") }
		r.absolutePosAlignX = 1
		r.absolutePosAlignY = 0.38

		r:register(tes3.uiEvent.mouseClick, function(e)
			gamma.widget.current = 50
			gamma:triggerEvent("PartScrollBar_changed")
			gamma:getTopLevelMenu():updateLayout()
		end)

		gamma:getTopLevelMenu():updateLayout()
	end
end
event.register(tes3.event.uiActivated, addGammaResetButton, { filter = "MenuVideo" })

-- Init

local function onInitialized(mod)
	shaderparams.i18n = i18n
	hotreload.i18n = i18n
	-- A shader is loaded again when its file changes, when the setting is on (it is off at
	-- the start). The game stops each timer when it loads a save: the watch starts again
	-- after each load.
	hotreload.start()
	event.register("loaded", hotreload.start)
	-- After the mods, which load their shaders and set their first values here too.
	event.register("loaded", shaderparams.applySaved, { priority = -1000 })
end
event.register("initialized", onInitialized)
