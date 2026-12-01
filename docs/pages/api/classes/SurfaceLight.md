# SurfaceLight

Light from one whole face of the part, shaped like that face.

- **Inherits:** [BaseInstance](BaseInstance.md) › [Light](Light.md) › **SurfaceLight**
- **Creatable:** `Instance.new("SurfaceLight")`. Studio's Insert menu lists it under Lights.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md).

The light is a rectangle the size of the face, shining outward. Rectangle lights can't cast shadows, so when `CastShadow` is on, the light is drawn as a spot light from the face instead, with `Angle` as its cone.

Also has everything from [Light](Light.md): the properties, methods and events of Light and the classes above it work on SurfaceLight too. They are listed on those pages and not repeated here. SurfaceLight adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Angle | `number` | `90` | Cone width in degrees, used only when `CastShadow` is on (0 to 180). |
| Face | [Enum.NormalId](../enums.md#normalid) | `Enum.NormalId.Front` | The face that gives off light. |

## Inherited defaults

These inherited properties start with a different value on SurfaceLight than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Range | [Light](Light.md) | `16` |

## Example

```lua
local panel = Instance.new("SurfaceLight")
panel.Face = Enum.NormalId.Bottom
panel.Parent = workspace.LightPanel
```

## See also

- [Lighting › SurfaceLight](../lighting.md#surfacelight)
