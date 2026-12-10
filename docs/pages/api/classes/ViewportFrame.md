# ViewportFrame

Shows 3D parts inside a GUI.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › **ViewportFrame**
- **Creatable:** `Instance.new("ViewportFrame")`. Studio's Insert menu lists it under GUI.

Put [BaseParts](BasePart.md) (or models of parts) inside the ViewportFrame and set `CurrentCamera` to a [Camera](Camera.md). The frame renders its own descendants with that camera, with one directional light and an ambient light. Parts in Workspace are not shown. Nothing is drawn until `CurrentCamera` is set. The background shows through where no part covers it.

ViewportFrames render under [GameUI](GameUI.md), and inside a [SurfaceGui](SurfaceGui.md) or [BillboardGui](BillboardGui.md) on a part in Workspace.

**Simple lighting by design.** A ViewportFrame draws a cheap 3D scene: its only light is its own `Ambient`, `LightColor` and `LightDirection`, without shadows. Nothing from the game's lighting reaches it (no sun or moon, part lights, sky or environment lighting, fog, atmosphere, bloom, glow, Highlight or post effects).

**No physics, no hitbox, still animatable.** Parts inside a ViewportFrame are never simulated and never hit: raycasts, `Mouse.Hit`, area queries, input detectors and sound occlusion skip them. They can still move and animate (scripts setting `CFrame`, Bone rigs).

**Drawn only when needed.** A ViewportFrame renders only while it is actually visible (its ancestors are visible, its layer is enabled and it is on screen), and only when something it shows changed: its parts, its camera, its lighting or its size. Otherwise the last image is kept, so a still viewport costs almost nothing.

Also has everything from [GuiObject](GuiObject.md): the properties, methods and events of GuiObject and the classes above it work on ViewportFrame too. They are listed on those pages and not repeated here. ViewportFrame adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Ambient | [Color3](../datatypes.md#color3) | `Color3.fromRGB(200, 200, 200)` | Ambient light color. |
| LightColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(140, 140, 140)` | Directional light color. |
| LightDirection | [Vector3](../datatypes.md#vector3) | `Vector3.new(-1, -1, -1)` | Direction the light shines in. |
| CurrentCamera | [Camera](Camera.md)`?` | `nil` | The camera to render with. Its `CFrame` and `FieldOfView` are used. |
| ImageColor3 | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Tint multiplied with the rendered image. |
| ImageTransparency | `number` | `0` | Transparency of the rendered image. |

## Inherited defaults

These inherited properties start with a different value on ViewportFrame than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Active | [GuiObject](GuiObject.md) | `false` |
| BackgroundColor3 | [GuiObject](GuiObject.md) | `Color3.fromRGB(255, 255, 255)` |
| BackgroundTransparency | [GuiObject](GuiObject.md) | `0` |
| ClipsDescendants | [GuiObject](GuiObject.md) | `false` |
| Size | [GuiObject](GuiObject.md) | `UDim2.new(0, 100, 0, 100)` |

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

## See also

- [GUI objects › ViewportFrame](../gui-objects.md#viewportframe)
