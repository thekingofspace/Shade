A layer drawn flat on one face of a part.

Its adornee must be a [BasePart](BasePart.md): the `Adornee` property, or else the parent part. Place it under [GameUI](GameUI.md) with `Adornee` set, or directly under a BasePart in Workspace.

The GUI is drawn into a texture that is stretched over the face. Its pixel size (the layer's `AbsoluteSize`) comes from `SizingMode`:

- `FixedSize` (default): always `CanvasSize` pixels, whatever the part's size.
- `PixelsPerStud`: the face's size in studs times `PixelsPerStud`. A bigger part gets more pixels, so text stays the same size in the world.

Textures are capped at 2048 pixels on the longest side. A SurfaceGui is one-sided: it is not visible from behind the face. It does not take input through a [UISink](UISink.md).

## Properties

### Adornee

The BasePart to draw on. When nil, the parent is used if it is a BasePart.

### AlwaysOnTop

Has no effect on a SurfaceGui.

### Brightness

Multiplies the surface's colors (0 to 1000).

### ClipsDescendants

Cut children off at the canvas edges.

### Face

Which face of the part to draw on.

### LightInfluence

0 draws unlit, at full color. Any value above 0 lets scene lighting shade the surface (0 to 1).

### MaxDistance

Stored, but not used by SurfaceGui.

### CanvasSize

Canvas size in pixels when `SizingMode` is `FixedSize`.

### PixelsPerStud

Pixels per stud when `SizingMode` is `PixelsPerStud` (1 to 1000).

### SizingMode

`FixedSize` uses `CanvasSize`. `PixelsPerStud` sizes the canvas from the face size.

### ZOffset

Lifts the surface off the face by 0.001 studs per unit (-1000 to 1000). Use it to stack several SurfaceGuis on the same face.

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
