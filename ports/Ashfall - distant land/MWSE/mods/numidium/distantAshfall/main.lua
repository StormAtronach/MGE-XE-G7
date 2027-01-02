-- Ashfall is active only after its own start.
event.register(tes3.event.initialized, function()
	if include("distantLand") and tes3.isLuaModActive("mer.ashfall") then
		require("numidium.distantAshfall.changes")
	end
end)
