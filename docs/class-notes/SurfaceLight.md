Light from one whole face of the part, shaped like that face.

The light is a rectangle the size of the face, shining outward. Rectangle lights can't cast shadows, so when `CastShadow` is on, the light is drawn as a spot light from the face instead, with `Angle` as its cone.

## Properties

### Angle

Cone width in degrees, used only when `CastShadow` is on (0 to 180).

### Face

The face that gives off light.

## Example

```lua
local panel = Instance.new("SurfaceLight")
panel.Face = Enum.NormalId.Bottom
panel.Parent = workspace.LightPanel
```
