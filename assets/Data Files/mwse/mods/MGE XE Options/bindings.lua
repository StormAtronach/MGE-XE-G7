--[[
	The settings of the game menu: one row for each mgeXE.toml key whose place is "setup
	program and in-game menu" or "in-game menu" (MGEXEgui's setting_facts.rs, places GuiAndGameMenu
	and GameMenu).

	A test of MGEXEgui (setting_facts.rs, game_menu_keys) reads the key and the also of each row
	of this file and checks that they are exactly the keys of that place. So a new
	key of the place cannot merge without its row here. The same test checks each range that
	has a constant in mge-config's schema (`*_RANGE`).

	A row:
	- key: the mgeXE.toml key. A key with `*` has one control for each weather (0 to 9).
	- also: a second key that the same control sets.
	- page: the page of the menu (menu.lua). common: the row is also on the page Common.
	- control: "onoff", "slider", "dropdown", or "shaders" (the shader list, built by hand).
	- label, help: the keys of the texts in i18n. A row whose label says enough has no help.
	- min, max, step, decimals: the range of the setting, and the steps of its slider.
	- sliderMin, sliderMax: a shorter range for the slider, of the values that players use. The
	  row then has an input box, which takes any value from min to max.
	- get(weather), set(value, weather): the value, through MWSE's mge API or d3d8.dll.
	- available(): false when the game cannot change the value (an older d3d8.dll).
]]--

local ffi = require("ffi")

-- The settings that the mge API does not have: d3d8.dll gives them (apiffi.cpp).
pcall(ffi.cdef, [[
	float MGE_MenuSettingGet(int id);
	void MGE_MenuSettingSet(int id, float value);
]])

local d3d8 = nil
do
	local ok, lib = pcall(ffi.load, "d3d8")
	if ok and pcall(function() return lib.MGE_MenuSettingGet, lib.MGE_MenuSettingSet end) then
		d3d8 = lib
	end
end

-- The ids of mge-config's ffi.rs, MENU_SETTING_*.
local customCamera = 0
local interiorWind = 1
local shadowCastCharacters = 2
local shadowCastObjects = 3
local shadowCastTerrain = 4
local shadowActorDistance = 5
local lightFade = 6
local lightFadeRadius = 7
local toneCurve = 8
local dynamicRipples = 9
local blurContact = 10
local volumeReflectionCells = 11
local volumeShadows = 12
local volumePointLights = 13
local volumeCaustics = 14
local grassDistance = 15
local bloomIgnoresWeather = 16
local grassClearance = 18
local grassClearanceVariation = 19

local function hasD3d8()
	return d3d8 ~= nil
end

-- An on/off switch of d3d8.dll's MGE_MenuSettingGet and MGE_MenuSettingSet.
local function menuSwitch(id)
	return {
		get = function() return d3d8.MGE_MenuSettingGet(id) ~= 0 end,
		set = function(value) d3d8.MGE_MenuSettingSet(id, value and 1 or 0) end,
	}
end

-- A number of the same pair.
local function menuNumber(id)
	return {
		get = function() return d3d8.MGE_MenuSettingGet(id) end,
		set = function(value) d3d8.MGE_MenuSettingSet(id, value) end,
	}
end

-- Some changes show only from the next frame while the world does not draw in menus. Draw one
-- more frame.
local function drawNextFrame()
	if mge.render.pauseRenderingInMenus then
		mge.render.pauseRenderingInMenus = false
		timer.delayOneFrame(function() mge.render.pauseRenderingInMenus = true end, timer.real)
	end
end

-- An on/off switch of mge.render.
local function feature(field, after)
	return {
		get = function() return mge.render[field] end,
		set = function(value)
			mge.render[field] = value
			if after then after(value) end
		end,
	}
end

-- A value of mge.distantLandRenderConfig.
local function distant(field)
	return {
		get = function() return mge.distantLandRenderConfig[field] end,
		set = function(value) mge.distantLandRenderConfig[field] = value end,
	}
end

-- An axis of the third person camera's offset.
local function cameraAxis(axis)
	return {
		get = function() return mge.camera.thirdPersonOffset[axis] end,
		set = function(value)
			local offset = mge.camera.thirdPersonOffset:copy()
			offset[axis] = value
			mge.camera.thirdPersonOffset = offset
		end,
	}
end

-- A field of a weather's table of the mge API (getDistantFog, getWind).
local function weather(getName, setName, field)
	return {
		get = function(id) return mge.weather[getName](id)[field] end,
		set = function(value, id)
			local values = mge.weather[getName](id)
			values.weather = id
			values[field] = value
			mge.weather[setName](values)
		end,
	}
end

local function reloadDistantLand()
	mge.reloadDistantLand()
end

-- The rows. Each row's table is merged with its binding (get, set) below.
local rows = {
	-- Display
	{ key = "render.fps_counter", page = "display", common = true, control = "onoff",
		label = "fpsCounter", binding = feature("fpsCounter") },
	{ key = "runtime.crosshair_autohide", page = "display", control = "onoff",
		label = "crosshairAutoHide", help = "crosshairAutoHideHelp",
		binding = feature("crosshairAutoHide", function(on)
			-- The crosshair shows again when the switch goes off.
			if not on and tes3.worldController then
				tes3.worldController.cursorOff = false
			end
		end) },
	{ key = "runtime.menu_caching", page = "display", control = "onoff",
		label = "pauseRenderingInMenus", help = "pauseRenderingInMenusHelp",
		binding = feature("pauseRenderingInMenus") },
	{ key = "render.ui_scale", page = "display", common = true, control = "slider",
		min = 0.5, max = 5.0, step = 0.05, decimals = 2,
		label = "UIScale",
		binding = {
			get = function() return mge.getUIScale() end,
			set = function(value)
				-- A change of the scale moves the menus: the Mod Config menu goes back to its place.
				local menu = tes3ui.findMenu("MWSE:ModConfigMenu")
				if not menu then
					mge.setUIScale(value)
					return
				end
				local x, y = menu.positionX, menu.positionY
				mge.setUIScale(value)
				menu.positionX, menu.positionY = x, y
				menu:updateLayout()
			end,
		} },
	{ key = "render.fov", page = "display", common = true, control = "slider",
		min = 5, max = 150, step = 0.1, decimals = 1,
		label = "FOV", help = "FOVHelp",
		binding = {
			get = function() return mge.camera.fov end,
			set = function(value)
				mge.camera.fov = value
				drawNextFrame()
			end,
		} },
	{ key = "runtime.custom_camera", page = "display", control = "onoff",
		label = "CustomCamera", available = hasD3d8,
		binding = menuSwitch(customCamera) },
	{ key = "runtime.camera_x", page = "display", control = "slider",
		min = -500, max = 500, step = 1, decimals = 0,
		label = "ThirdPersonCameraX", help = "ThirdPersonCameraHelp", binding = cameraAxis("x") },
	{ key = "runtime.camera_y", page = "display", control = "slider",
		min = -500, max = 500, step = 1, decimals = 0,
		label = "ThirdPersonCameraY", help = "ThirdPersonCameraHelp", binding = cameraAxis("y") },
	{ key = "runtime.camera_z", page = "display", control = "slider",
		min = -500, max = 500, step = 1, decimals = 0,
		label = "ThirdPersonCameraZ", help = "ThirdPersonCameraHelp", binding = cameraAxis("z") },

	-- Distant land
	{ key = "distant_land.enabled", page = "distantLand", common = true, control = "onoff",
		label = "distantLand", help = "distantLandHelp", binding = feature("distantLand") },
	{ key = "distant_land.statics", page = "distantLand", control = "onoff",
		label = "distantStatics", help = "distantStaticsHelp", binding = feature("distantStatics") },
	{ key = "distant_land.render_grass", page = "distantLand", common = true, control = "onoff",
		label = "grass", help = "grassHelp", binding = feature("grass") },
	{ key = "distant_land.grass.distance", page = "distantLand", control = "slider",
		min = 1.0, max = 4.0, step = 0.25, decimals = 2,
		label = "grassDistance", help = "grassDistanceHelp", available = hasD3d8,
		binding = menuNumber(grassDistance) },
	{ key = "distant_land.grass.clearance", page = "distantLand", control = "slider",
		min = 0, max = 512, step = 8, decimals = 0,
		label = "grassClearance", help = "grassClearanceHelp", available = hasD3d8,
		binding = menuNumber(grassClearance) },
	{ key = "distant_land.grass.clearance_variation", page = "distantLand", control = "slider",
		min = 0, max = 1, step = 0.05, decimals = 2,
		label = "grassClearanceVariation", help = "grassClearanceVariationHelp", available = hasD3d8,
		binding = menuNumber(grassClearanceVariation) },
	{ key = "distant_land.draw_distance", page = "distantLand", common = true, control = "slider",
		min = 1.0, max = 300.0, sliderMin = 3, sliderMax = 15, step = 0.1, decimals = 1,
		field = "drawDistance",
		label = "drawDistance", help = "drawDistanceHelp", binding = distant("drawDistance") },
	{ key = "distant_land.near_static_end", page = "distantLand", control = "slider",
		min = 2.0, max = 299.8, sliderMin = 2, sliderMax = 15, step = 0.1, decimals = 1,
		field = "nearStaticEnd",
		label = "nearStaticEnd", help = "staticEndHelp", binding = distant("nearStaticEnd") },
	{ key = "distant_land.far_static_end", page = "distantLand", control = "slider",
		min = 2.1, max = 299.9, sliderMin = 2.1, sliderMax = 15, step = 0.1, decimals = 1,
		field = "farStaticEnd",
		label = "farStaticEnd", help = "staticEndHelp", binding = distant("farStaticEnd") },
	{ key = "distant_land.very_far_static_end", page = "distantLand", control = "slider",
		min = 2.2, max = 300.0, sliderMin = 2.2, sliderMax = 15, step = 0.1, decimals = 1,
		field = "veryFarStaticEnd",
		label = "veryFarStaticEnd", help = "staticEndHelp", binding = distant("veryFarStaticEnd") },

	-- Sky and weather
	{ key = "distant_land.fog.above_water_start", page = "sky", control = "slider",
		min = 0.0, max = 299.9, sliderMin = 0, sliderMax = 15, step = 0.1, decimals = 1,
		field = "aboveWaterFogStart",
		label = "aboveWaterFogStart", help = "fogHelp", binding = distant("aboveWaterFogStart") },
	{ key = "distant_land.fog.above_water_end", page = "sky", control = "slider",
		min = 0.1, max = 300.0, sliderMin = 0.1, sliderMax = 15, step = 0.1, decimals = 1,
		field = "aboveWaterFogEnd",
		label = "aboveWaterFogEnd", help = "fogHelp", binding = distant("aboveWaterFogEnd") },
	{ key = "distant_land.fog.below_water_start", page = "sky", control = "slider",
		min = -99.9, max = 299.9, sliderMin = -5, sliderMax = 5, step = 0.1, decimals = 1,
		field = "belowWaterFogStart",
		label = "belowWaterFogStart", help = "fogHelp", binding = distant("belowWaterFogStart") },
	{ key = "distant_land.fog.below_water_end", page = "sky", control = "slider",
		min = 0.1, max = 300.0, sliderMin = 0.1, sliderMax = 5, step = 0.1, decimals = 1,
		field = "belowWaterFogEnd",
		label = "belowWaterFogEnd", help = "fogHelp", binding = distant("belowWaterFogEnd") },
	{ key = "distant_land.fog.interior_start", page = "sky", control = "slider",
		min = -0.9, max = 299.9, sliderMin = -0.9, sliderMax = 15, step = 0.1, decimals = 1,
		field = "interiorFogStart",
		label = "interiorFogStart", help = "fogHelp", binding = distant("interiorFogStart") },
	{ key = "distant_land.fog.interior_end", page = "sky", control = "slider",
		min = 0.1, max = 300.0, sliderMin = 0.1, sliderMax = 15, step = 0.1, decimals = 1,
		field = "interiorFogEnd",
		label = "interiorFogEnd", help = "fogHelp", binding = distant("interiorFogEnd") },
	{ key = "distant_land.fog.exponential", page = "sky", common = true, control = "onoff",
		label = "exponentialFog", help = "exponentialFogHelp",
		binding = feature("exponentialFog", reloadDistantLand) },
	{ key = "distant_land.fog.atmosphere_scattering", page = "sky", control = "onoff",
		label = "atmosphericScattering", help = "atmosphericScatteringHelp",
		binding = feature("atmosphericScattering", reloadDistantLand) },
	{ key = "distant_land.weather.*.fog_ratio", page = "sky", control = "slider",
		min = 0.001, max = 2.0, step = 0.01, decimals = 3,
		label = "WeatherFogRatio", help = "WeatherDistanceMultHelp",
		binding = weather("getDistantFog", "setDistantFog", "distance") },
	{ key = "distant_land.weather.*.fog_offset", page = "sky", control = "slider",
		min = 0, max = 200, step = 1, decimals = 0,
		label = "WeatherFogOffset", help = "WeatherOffsetHelp",
		binding = weather("getDistantFog", "setDistantFog", "offset") },
	{ key = "distant_land.weather.*.wind", page = "sky", control = "slider",
		min = 0.0, max = 1.0, step = 0.01, decimals = 2,
		label = "WeatherWind",
		binding = weather("getWind", "setWind", "speed") },
	{ key = "distant_land.grass.interior_wind", page = "sky", control = "slider",
		min = 0.0, max = 1.0, step = 0.01, decimals = 2,
		label = "InteriorWind", available = hasD3d8,
		binding = menuNumber(interiorWind) },

	-- Water
	{ key = "distant_land.water.reflect_land", page = "water", common = true, control = "onoff",
		label = "reflectiveWater", binding = feature("reflectiveWater") },
	{ key = "distant_land.water.reflect_near_statics", page = "water", control = "onoff",
		label = "reflectNearStatics", binding = feature("reflectNearStatics") },
	{ key = "distant_land.water.reflect_interiors", page = "water", control = "onoff",
		label = "reflectInterior", binding = feature("reflectInterior") },
	{ key = "distant_land.water.reflect_sky", page = "water", control = "onoff",
		label = "reflectSky", binding = feature("reflectSky") },
	{ key = "distant_land.water.blur_reflections", page = "water", control = "onoff",
		label = "blurReflections",
		binding = feature("blurReflections", reloadDistantLand) },
	{ key = "distant_land.water.blur_contact_hardening", page = "water", control = "onoff",
		label = "blurContact", help = "blurContactHelp", available = hasD3d8,
		binding = menuSwitch(blurContact) },
	{ key = "distant_land.water.dynamic_ripples", page = "water", control = "onoff",
		label = "dynamicRipples", help = "dynamicRipplesHelp", available = hasD3d8,
		binding = menuSwitch(dynamicRipples) },
	{ key = "distant_land.water.wave_height", page = "water", common = true, control = "slider",
		min = 0, max = 250, step = 1, decimals = 0,
		label = "WaveHeight", binding = distant("waterWaveHeight") },
	{ key = "distant_land.water.caustics_intensity", page = "water", control = "slider",
		min = 0, max = 100, step = 1, decimals = 0,
		label = "CausticsStrength", help = "CausticsStrengthHelp", binding = distant("waterCaustics") },

	-- The water volumes (pools and falls that a mod adds).
	{ key = "distant_land.water.volume_reflection_cells", page = "water", control = "slider",
		min = 0, max = 64, step = 1, decimals = 0,
		label = "volumeReflection", help = "volumeReflectionHelp", available = hasD3d8,
		binding = menuNumber(volumeReflectionCells) },
	{ key = "distant_land.water.volume_shadows", page = "water", control = "onoff",
		label = "volumeShadows", help = "volumeHelp", available = hasD3d8,
		binding = menuSwitch(volumeShadows) },
	{ key = "distant_land.water.volume_point_lights", page = "water", control = "onoff",
		label = "volumePointLights", help = "volumeHelp", available = hasD3d8,
		binding = menuSwitch(volumePointLights) },
	{ key = "distant_land.water.volume_caustics", page = "water", control = "onoff",
		label = "volumeCaustics", help = "volumeHelp", available = hasD3d8,
		binding = menuSwitch(volumeCaustics) },

	-- Light and shadow
	{ key = "distant_land.shadows.enabled", page = "light", common = true, control = "onoff",
		label = "shadows", binding = feature("shadows") },
	{ key = "distant_land.shadows.cast_characters", page = "light", control = "onoff",
		label = "shadowCastCharacters", available = hasD3d8,
		binding = menuSwitch(shadowCastCharacters) },
	{ key = "distant_land.shadows.cast_objects", page = "light", control = "onoff",
		label = "shadowCastObjects", available = hasD3d8,
		binding = menuSwitch(shadowCastObjects) },
	{ key = "distant_land.shadows.cast_terrain", page = "light", control = "onoff",
		label = "shadowCastTerrain", available = hasD3d8,
		binding = menuSwitch(shadowCastTerrain) },
	{ key = "distant_land.shadows.actor_distance", page = "light", control = "slider",
		min = 0, max = 8192, step = 256, decimals = 0,
		label = "shadowActorDistance", help = "shadowActorDistanceHelp", available = hasD3d8,
		binding = menuNumber(shadowActorDistance) },
	-- One control sets both keys: per-pixel lighting on or off, and where it acts.
	{ key = "distant_land.per_pixel_mode", also = "distant_land.per_pixel_lighting", page = "light",
		common = true, control = "dropdown",
		options = {
			{ label = "ppl_0", value = 0 },
			{ label = "ppl_1", value = 1 },
			{ label = "ppl_2", value = 2 },
		},
		label = "LightingPerPixelMode", help = "LightingCaveat",
		binding = {
			get = function() return mge.getLightingMode() end,
			set = function(value)
				mge.setLightingMode(value)
				drawNextFrame()
			end,
		} },

	{ key = "distant_land.per_pixel_light_fade", page = "light", control = "onoff",
		label = "lightFade", help = "lightFadeHelp", available = hasD3d8,
		binding = menuSwitch(lightFade) },
	{ key = "distant_land.per_pixel_light_fade_radius", page = "light", control = "slider",
		min = 1, max = 5, step = 0.05, decimals = 2,
		label = "lightFadeRadius", help = "lightFadeRadiusHelp", available = hasD3d8,
		binding = menuNumber(lightFadeRadius) },
	{ key = "render.tone_curve", page = "light", common = true, control = "dropdown",
		options = {
			{ label = "toneCurve0", value = 0 },
			{ label = "toneCurve1", value = 1 },
			{ label = "toneCurve2", value = 2 },
			{ label = "toneCurve3", value = 3 },
		},
		label = "toneCurve", help = "toneCurveHelp", available = hasD3d8,
		binding = menuNumber(toneCurve) },

	-- Effects
	{ key = "render.enable_shaders", page = "effects", common = true, control = "onoff",
		label = "shaders", binding = feature("shaders") },
	{ key = "render.bloom_ignores_weather", page = "effects", control = "onoff",
		label = "bloomIgnoresWeather", help = "bloomIgnoresWeatherHelp", available = hasD3d8,
		binding = menuSwitch(bloomIgnoresWeather) },
	{ key = "render.hdr_reaction_time", page = "effects", control = "slider",
		min = 0.01, max = 30.0, step = 0.1, decimals = 2,
		label = "HDRReactionSpeed", help = "HDRReactionSpeedHelp",
		binding = {
			get = function() return mge.shaders.hdrReactionSpeed end,
			set = function(value) mge.shaders.hdrReactionSpeed = value end,
		} },
	{ key = "shaders.chain", page = "effects", control = "shaders", label = "ShaderList" },
}

for _, row in ipairs(rows) do
	if row.binding then
		row.get = row.binding.get
		row.set = row.binding.set
		row.binding = nil
	end
	row.weathers = row.key:find("*", 1, true) ~= nil
	row.available = row.available or function() return true end
end

return rows
