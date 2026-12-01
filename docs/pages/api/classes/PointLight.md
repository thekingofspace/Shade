# PointLight

Light from the part's center in every direction.

- **Inherits:** [BaseInstance](BaseInstance.md) › [Light](Light.md) › **PointLight**
- **Creatable:** `Instance.new("PointLight")`. Studio's Insert menu lists it under Lights.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md).

Also has everything from [Light](Light.md): the properties, methods and events of Light and the classes above it work on PointLight too. They are listed on those pages and not repeated here. PointLight adds no properties, methods or events of its own.

## Inherited defaults

These inherited properties start with a different value on PointLight than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Range | [Light](Light.md) | `16` |

## Example

```lua
local lamp = workspace.Lamp
local light = Instance.new("PointLight")
light.Color = Color3.fromRGB(255, 200, 140)
light.Range = 24
light.Parent = lamp
```

## See also

- [Lighting › PointLight](../lighting.md#pointlight)
