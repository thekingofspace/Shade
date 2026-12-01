Makes the whole part a light source.

The part glows in the light's `Color`, scaled by `Brightness`, and lights its surroundings from its center. The light source is about as wide as the part's smallest side, so the light looks soft. The default `Range` of a new PartLight is 12 studs. Only the first enabled PartLight in a part makes it glow.

## Example

```lua
local bulb = Instance.new("PartLight")
bulb.Color = Color3.fromRGB(120, 200, 255)
bulb.Brightness = 2
bulb.Parent = workspace.Crystal
```
