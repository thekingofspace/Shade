local Lanterns = {}

export type Config = {
	count: number,
	spacing: number,
	color: { number },
}

function Lanterns.place(config: Config): { BasePart }
	local placed = {}
	for index = 1, config.count do
		local lantern = Instance.new("Part")
		lantern.Name = `Lantern{index}`
		lantern.Size = Vector3.new(1, 2, 1)
		lantern.Position = Vector3.new(index * config.spacing, 1, 0)
		lantern.Anchored = true
		lantern.Color = Color3.fromRGB(config.color[1], config.color[2], config.color[3])
		local light = Instance.new("PointLight")
		light.Color = lantern.Color
		light.Parent = lantern
		lantern.Parent = workspace
		table.insert(placed, lantern)
	end
	return placed
end

return Lanterns
