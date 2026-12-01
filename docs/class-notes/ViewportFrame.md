Shows 3D parts inside a GUI.

Put [BaseParts](BasePart.md) (or models of parts) inside the ViewportFrame and set `CurrentCamera` to a [Camera](Camera.md). The frame renders its own descendants with that camera, with one directional light and an ambient light. Parts in Workspace are not shown. Nothing is drawn until `CurrentCamera` is set. The background shows through where no part covers it.

Only ViewportFrames under [GameUI](GameUI.md) render.

## Properties

### Ambient

Ambient light color.

### LightColor

Directional light color.

### LightDirection

Direction the light shines in.

### CurrentCamera

The camera to render with. Its `CFrame` and `FieldOfView` are used.

### ImageColor3

Tint multiplied with the rendered image.

### ImageTransparency

Transparency of the rendered image.

## Example

```lua
local view = Instance.new("ViewportFrame")
view.Size = UDim2.fromOffset(200, 200)
view.BackgroundColor3 = Color3.fromRGB(20, 20, 25)
view.Parent = screen

local model = workspace:FindFirstChild("Sword"):Clone()
model.Parent = view

local camera = Instance.new("Camera")
camera.CFrame = CFrame.lookAt(Vector3.new(0, 2, 6), Vector3.new(0, 0, 0))
camera.Parent = view
view.CurrentCamera = camera
```
