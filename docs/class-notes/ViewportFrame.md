Shows 3D parts inside a GUI.

Put [BaseParts](BasePart.md) (or models of parts) inside the ViewportFrame and set `CurrentCamera` to a [Camera](Camera.md). The frame renders its own descendants with that camera, with one directional light and an ambient light. Parts in Workspace are not shown. Nothing is drawn until `CurrentCamera` is set. The background shows through where no part covers it.

ViewportFrames render under [GameUI](GameUI.md), and inside a [SurfaceGui](SurfaceGui.md) or [BillboardGui](BillboardGui.md) on a part in Workspace.

**Simple lighting by design.** A ViewportFrame draws a cheap 3D scene: its only light is its own `Ambient`, `LightColor` and `LightDirection`, without shadows. Nothing from the game's lighting reaches it (no sun or moon, part lights, sky or environment lighting, fog, atmosphere, bloom, glow, Highlight or post effects).

**No physics, no hitbox, still animatable.** Parts inside a ViewportFrame are never simulated and never hit: raycasts, `Mouse.Hit`, area queries, input detectors and sound occlusion skip them. They can still move and animate (scripts setting `CFrame`, Bone rigs).

**Drawn only when needed.** A ViewportFrame renders only while it is actually visible (its ancestors are visible, its layer is enabled and it is on screen), and only when something it shows changed: its parts, its camera, its lighting or its size. Otherwise the last image is kept, so a still viewport costs almost nothing.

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
