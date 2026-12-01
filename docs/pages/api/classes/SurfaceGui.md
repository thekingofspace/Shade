# SurfaceGui

A layer drawn flat on one face of a part.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [LayerCollector](LayerCollector.md) › **SurfaceGui**
- **Creatable:** `Instance.new("SurfaceGui")`. Studio's Insert menu lists it under GUI.

Its adornee must be a [BasePart](BasePart.md): the `Adornee` property, or else the parent part. Place it under [GameUI](GameUI.md) with `Adornee` set, or directly under a BasePart in Workspace.

The GUI is drawn into a texture that is stretched over the face. Its pixel size (the layer's `AbsoluteSize`) comes from `SizingMode`:

- `FixedSize` (default): always `CanvasSize` pixels, whatever the part's size.
- `PixelsPerStud`: the face's size in studs times `PixelsPerStud`. A bigger part gets more pixels, so text stays the same size in the world.

Textures are capped at 2048 pixels on the longest side. A SurfaceGui is one-sided: it is not visible from behind the face. It does not take input through a [UISink](UISink.md).

Also has everything from [LayerCollector](LayerCollector.md): the properties, methods and events of LayerCollector and the classes above it work on SurfaceGui too. They are listed on those pages and not repeated here. SurfaceGui adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Adornee | [BaseInstance](BaseInstance.md)`?` | `nil` | The BasePart to draw on. When nil, the parent is used if it is a BasePart. |
| AlwaysOnTop | `boolean` | `false` | Has no effect on a SurfaceGui. |
| Brightness | `number` | `1` | Multiplies the surface's colors (0 to 1000). |
| ClipsDescendants | `boolean` | `false` | Cut children off at the canvas edges. |
| Face | [Enum.NormalId](../enums.md#normalid) | `Enum.NormalId.Front` | Which face of the part to draw on. |
| LightInfluence | `number` | `1` | 0 draws unlit, at full color. Any value above 0 lets scene lighting shade the surface (0 to 1). |
| MaxDistance | `number` | `0` | Stored, but not used by SurfaceGui. |
| CanvasSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(800, 600)` | Canvas size in pixels when `SizingMode` is `FixedSize`. |
| PixelsPerStud | `number` | `50` | Pixels per stud when `SizingMode` is `PixelsPerStud` (1 to 1000). |
| SizingMode | [Enum.SurfaceGuiSizingMode](../enums.md#surfaceguisizingmode) | `Enum.SurfaceGuiSizingMode.FixedSize` | `FixedSize` uses `CanvasSize`. `PixelsPerStud` sizes the canvas from the face size. |
| ZOffset | `number` | `0` | Lifts the surface off the face by 0.001 studs per unit (-1000 to 1000). Use it to stack several SurfaceGuis on the same face. |

## Inherited defaults

These inherited properties start with a different value on SurfaceGui than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Enabled | [LayerCollector](LayerCollector.md) | `true` |

## Example

```lua
local sign = workspace:FindFirstChild("Sign")

local surface = Instance.new("SurfaceGui")
surface.Face = Enum.NormalId.Front
surface.SizingMode = Enum.SurfaceGuiSizingMode.PixelsPerStud
surface.PixelsPerStud = 40
surface.Parent = sign

local label = Instance.new("TextLabel")
label.Size = UDim2.fromScale(1, 1)
label.Text = "Welcome"
label.TextSize = 48
label.Parent = surface
```

## See also

- [GUI › SurfaceGui](../gui.md#surfacegui)
