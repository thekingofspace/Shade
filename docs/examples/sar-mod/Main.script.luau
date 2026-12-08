local AssetService = game:GetService("AssetService")
local HttpService = game:GetService("HttpService")
local Lanterns = require(script.Parent.lib.Lanterns)

local mod = script.Parent
local config = HttpService:JSONDecode(AssetService:ReadAsync(mod.Assets.Config.Asset.Path))
local placed = Lanterns.place(config)

local api = game:GetService("GameModuleService"):FindFirstChild("ModApi")
if api then
	require(api).register(mod.Name, placed)
end

print(`{mod.Name} {mod.Version} placed {#placed} lantern(s)`)
