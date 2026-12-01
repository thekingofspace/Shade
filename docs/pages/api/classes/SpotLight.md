# SpotLight

A cone of light from the part's center toward one of its faces.

- **Inherits:** [BaseInstance](BaseInstance.md) › [Light](Light.md) › **SpotLight**
- **Creatable:** `Instance.new("SpotLight")`. Studio's Insert menu lists it under Lights.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md).

Also has everything from [Light](Light.md): the properties, methods and events of Light and the classes above it work on SpotLight too. They are listed on those pages and not repeated here. SpotLight adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Angle | `number` | `90` | Full width of the cone in degrees (0 to 180). The edge fades over the outer fifth of the cone. |
| Face | [Enum.NormalId](../enums.md#normalid) | `Enum.NormalId.Front` | The face the light points out of, in the part's own space. |

## Inherited defaults

These inherited properties start with a different value on SpotLight than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Range | [Light](Light.md) | `16` |

## Example

```lua
local spot = Instance.new("SpotLight")
spot.Face = Enum.NormalId.Bottom
spot.Angle = 60
spot.Brightness = 3
spot.Parent = workspace.CeilingLamp
```

## See also

- [Lighting › SpotLight](../lighting.md#spotlight)
