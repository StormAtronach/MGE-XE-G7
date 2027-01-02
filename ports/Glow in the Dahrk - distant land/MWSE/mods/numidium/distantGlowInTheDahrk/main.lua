-- Glow in the Dahrk switches the windows near the player. This script lights the ones in the distant
-- land at the same hours.

local distantLand = nil
local glow = nil
local config = nil

-- In hours of the game.
local MINUTE = 1 / 60
-- A mod for the length of the days can change the hours of the sun at any time.
local LONGEST_WAIT = 1

--- Sets each window by the rule of Glow in the Dahrk for an exterior. With its option "use variance", a
--- window is up to some minutes early or late by its place. Answers the hours until the next look.
local function update()
	local hour = tes3.worldController.hour.value
	local sunrise, _, _, _, _, sunset = glow.getSunHours()
	local variance = config.useVariance and config.varianceInMinutes / 60 or 0
	for _, window in ipairs(distantLand.windows()) do
		local own = hour + math.sin(window.x * 1.35 + window.y) * variance
		local lit = own < sunrise or own > sunset
		if lit ~= window.lit then
			distantLand.setLit(window, lit)
		end
	end

	local wait = LONGEST_WAIT
	for _, change in ipairs({ sunrise, sunset }) do
		local untilStart = (change - variance - hour) % 24
		if untilStart > 24 - 2 * variance - MINUTE then
			-- The windows change now, one after the other.
			return MINUTE
		end
		wait = math.min(wait, untilStart + MINUTE)
	end
	return wait
end

-- One timer waits for the next change. It starts again after a load, which ends all timers.
local waiting = nil

local function look()
	if waiting then
		waiting:cancel()
	end
	waiting = timer.start({ type = timer.game, duration = update(), callback = look })
end

local function onLoaded()
	waiting = nil
	look()
end

local function onDistantLandReady(e)
	if e.reason == "loaded" and tes3.player then
		look()
	end
end

event.register(tes3.event.initialized, function()
	distantLand = include("distantLand")
	glow = include("GlowInTheDahrk.interop")
	config = include("GlowInTheDahrk.config")
	if distantLand and glow and config then
		event.register(tes3.event.loaded, onLoaded)
		event.register("distantLandReady", onDistantLandReady)
	end
end)
