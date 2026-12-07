# ViewportFrame

Shows 3D parts inside a GUI.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › **ViewportFrame**
- **Creatable:** `Instance.new("ViewportFrame")`. Studio's Insert menu lists it under GUI.

Put [BaseParts](BasePart.md) (or models of parts) inside the ViewportFrame and set `CurrentCamera` to a [Camera](Camera.md). The frame renders its own descendants with that camera, with one directional light and an ambient light. Parts in Workspace are not shown. Nothing is drawn until `CurrentCamera` is set. The background shows through where no part covers it.

Only ViewportFrames under [GameUI](GameUI.md) render.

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
