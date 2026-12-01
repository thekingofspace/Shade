A cone of light from the part's center toward one of its faces.

## Properties

### Angle

Full width of the cone in degrees (0 to 180). The edge fades over the outer fifth of the cone.

### Face

The face the light points out of, in the part's own space.

## Example

```lua
local spot = Instance.new("SpotLight")
spot.Face = Enum.NormalId.Bottom
spot.Angle = 60
spot.Brightness = 3
spot.Parent = workspace.CeilingLamp
```
