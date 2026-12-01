# PartLight

Makes the whole part a light source.

- **Inherits:** [BaseInstance](BaseInstance.md) › [Light](Light.md) › **PartLight**
- **Creatable:** `Instance.new("PartLight")`. Studio's Insert menu lists it under Lights.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md).

The part glows in the light's `Color`, scaled by `Brightness`, and lights its surroundings from its center. The light source is about as wide as the part's smallest side, so the light looks soft. The default `Range` of a new PartLight is 12 studs. Only the first enabled PartLight in a part makes it glow.

Also has everything from [Light](Light.md): the properties, methods and events of Light and the classes above it work on PartLight too. They are listed on those pages and not repeated here. PartLight adds no properties, methods or events of its own.

## Inherited defaults

These inherited properties start with a different value on PartLight than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Range | [Light](Light.md) | `12` |

## Example

```lua
local bulb = Instance.new("PartLight")
bulb.Color = Color3.fromRGB(120, 200, 255)
bulb.Brightness = 2
bulb.Parent = workspace.Crystal
```

## See also

- [Lighting › PartLight](../lighting.md#partlight)
