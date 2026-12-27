-- Data Files/MWSE/mods/lua_pulse/main.lua
-- Shows the red edge of "07 Lua Pulse.wgsl" for a second when the player is hit.

local SECONDS = 1.0
local shader
local left = 0

local function onLoaded()
    -- `load` gives nil when the file is not there or its header is wrong.
    shader = mge.shaders.load({ name = "07 Lua Pulse" })
    left = 0
    if shader then
        shader.amount = 0
        shader.enabled = false
    end
end

local function onDamaged(e)
    if shader and e.mobile == tes3.mobilePlayer then
        left = SECONDS
        shader.enabled = true
    end
end

local function onSimulate(e)
    if not shader or left <= 0 then
        return
    end
    left = math.max(0, left - e.delta)
    shader.amount = left / SECONDS
    if left == 0 then
        -- A shader that is off costs nothing.
        shader.enabled = false
    end
end

event.register(tes3.event.loaded, onLoaded)
event.register(tes3.event.damaged, onDamaged)
event.register(tes3.event.simulate, onSimulate)
