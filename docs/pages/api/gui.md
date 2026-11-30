# GUI

Shade draws 2D interfaces from instances, the same way as the 3D world. This page explains how GUI is laid out and drawn, then documents the base class and the layer classes.

Objects that draw something are on [GUI objects](gui-objects.md). Classes that change an object (corners, strokes, layouts, input) are on [GUI modifiers](gui-modifiers.md).

## How GUI works

### Layers

A GUI is a tree. The root is a layer (a [LayerCollector](#layercollector)):

- [ScreenGui](#screengui) draws over the whole game view.
- [BillboardGui](#billboardgui) floats in the world at a part or model and faces the camera.
- [SurfaceGui](#surfacegui) is drawn on one face of a part.

Put layers under the [GameUI](services/GameUI.md) service. A layer can also sit inside a Folder (or another non-GUI instance) under GameUI. BillboardGui and SurfaceGui can also be the direct child of a [BasePart](world.md#basepart) in Workspace.

[GuiObjects](gui-objects.md#guiobject) go directly under a layer or under another GuiObject. Only those are drawn. A Folder between a layer and its objects hides everything inside it.

```lua
local GameUI = game:GetService("GameUI")

local screen = Instance.new("ScreenGui")
screen.Parent = GameUI

local panel = Instance.new("Frame")
panel.Size = UDim2.fromOffset(300, 200)
panel.Position = UDim2.fromScale(0.5, 0.5)
panel.AnchorPoint = Vector2.new(0.5, 0.5)
panel.BackgroundColor3 = Color3.fromRGB(30, 30, 40)
panel.Parent = screen
```

Plugins put their layers under PluginGUI instead. See [Plugins](../plugins.md).

### Size and position with UDim2

`Size` and `Position` are [UDim2](datatypes.md#udim2) values. Each axis is a [UDim](datatypes.md#udim) with a `Scale` and an `Offset`:

```
pixels = Scale * parent size + Offset
```

- `UDim2.new(0.5, 0, 0, 40)` is half the parent's width and 40 pixels tall.
- `UDim2.fromScale(1, 1)` fills the parent.
- `UDim2.fromOffset(120, 30)` is a fixed 120 by 30 pixels.

The parent size is the area left inside the parent after its [UIPadding](gui-modifiers.md#uipadding). Inside a [ScrollingFrame](gui-objects.md#scrollingframe) it is the canvas.

### AnchorPoint

`AnchorPoint` is the point of the object that sits at `Position`, as a fraction of its own size. `Vector2.new(0, 0)` (the default) is the top-left corner, `Vector2.new(0.5, 0.5)` is the center and `Vector2.new(1, 1)` is the bottom-right corner. To center an object, set both `Position` and `AnchorPoint` to 0.5.

`Rotation` turns an object around its center, in degrees. Children turn with their parent.

### Draw order: ZIndex and ZIndexBehavior

Each layer's `ZIndexBehavior` decides how `ZIndex` is used:

- `Sibling` (default): siblings are sorted by `ZIndex`. A child always draws above its parent. Equal values keep child order.
- `Global`: every object in the layer is sorted by `ZIndex` at once, whatever its parent. Equal values keep tree order.

Between ScreenGuis, a higher `DisplayOrder` draws on top.

### AbsolutePosition and AbsoluteSize

Layout runs once per frame for every enabled layer that is on screen. It writes the result to the read-only properties `AbsolutePosition`, `AbsoluteSize` and `AbsoluteRotation` (see [GuiBase2d](#guibase2d)). `Changed` fires when they change. After you change `Size`, the new `AbsoluteSize` shows up on the next frame.

```lua
panel:GetPropertyChangedSignal("AbsoluteSize"):BindAction("resize", function()
	print("panel is now", panel.AbsoluteSize)
end)
```

### Clipping

When `ClipsDescendants` is true, children are cut off at the object's edges. Clipped parts are also not clickable. [ScrollingFrame](gui-objects.md#scrollingframe) and [CanvasGroup](gui-objects.md#canvasgroup) always clip.

### Input

There are no buttons or text boxes. Any GuiObject becomes interactive when you give it a [UISink](gui-modifiers.md#uisink) child. The sink fires hover, click, drag, focus, key and text events. By default it also keeps that input from reaching [UserInputService](services/UserInputService.md). See the button and text box recipes on [GUI modifiers](gui-modifiers.md#recipe-button).

[GameUI](services/GameUI.md) can list the objects under a point (`GetGuiObjectsAtPosition`) or inside an area (`GetGuiObjectsInArea`), and returns the focused sink (`GetFocusedSink`).

### Studio

In Studio you can click a GuiObject in the viewport to select it, then drag to move or resize it. See [Studio](../studio.md).

## GuiBase2d

The abstract base of every GUI class: layers and GuiObjects. Inherits from [BaseInstance](instance.md#baseinstance). It holds the layout results.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AbsolutePosition | [Vector2](datatypes.md#vector2) | computed | Read only. Top-left corner in pixels, relative to the layer. For a ScreenGui that is the top-left of the game view. For a rotated object it is the corner before rotation. |
| AbsoluteSize | [Vector2](datatypes.md#vector2) | computed | Read only. Size in pixels after scale, constraints, [UIScale](gui-modifiers.md#uiscale) and automatic size. For a layer it is the layer's own size. |
| AbsoluteRotation | number | computed | Read only. Rotation in degrees, including the rotation of all ancestors. |

These values are `(0, 0)` and `0` until the object has been laid out once. They are not saved.

## LayerCollector

The abstract base of the layer classes: [ScreenGui](#screengui), [BillboardGui](#billboardgui), [SurfaceGui](#surfacegui) and [PluginWidget](#pluginwidget). Inherits from [GuiBase2d](#guibase2d).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | boolean | `true` | When false, the layer is not laid out, not drawn and takes no input. |
| ZIndexBehavior | [Enum.ZIndexBehavior](enums.md#zindexbehavior) | `Sibling` | How `ZIndex` sorts objects in this layer. `Sibling` sorts among siblings and keeps children above parents. `Global` sorts the whole layer at once. |

## ScreenGui

A layer that covers the whole game view. Inherits from [LayerCollector](#layercollector). Put it under [GameUI](services/GameUI.md).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| DisplayOrder | number | `0` | Order between ScreenGuis. Higher draws on top. Whole numbers; only -100 to 100 make a difference. |
| IgnoreGuiInset | boolean | `false` | Has no effect. Shade has no top inset, so a ScreenGui always covers the whole view. |

A ScreenGui's `AbsoluteSize` is the size of the game view. When the window is resized, objects sized with `Scale` follow.

```lua
local hud = Instance.new("ScreenGui")
hud.DisplayOrder = 10
hud.Parent = game:GetService("GameUI")
```

## BillboardGui

A layer drawn in the world at an adornee, always facing the camera. Inherits from [LayerCollector](#layercollector).

It is drawn when it has an adornee: the `Adornee` property, or else its parent when the parent is a [BasePart](world.md#basepart). Place it under [GameUI](services/GameUI.md) with `Adornee` set, or directly under a BasePart in Workspace. `Adornee` can be a BasePart or a [Model](world.md#model) (the model's bounding box is used).

`Size` mixes world and screen units:

- The `Scale` part is in studs. The billboard has a fixed size in the world and looks smaller far away.
- The `Offset` part is in pixels. That part stays the same size on screen at any distance.

`UDim2.new(4, 0, 1, 0)` is 4 by 1 studs. `UDim2.fromOffset(200, 50)` (the default) is always 200 by 50 pixels. Children are laid out in that pixel size, so `UDim2.fromScale(1, 1)` on a child fills the billboard.

The billboard is drawn into a texture shown on a camera-facing quad, so world parts can cover it. It is hidden while its anchor is behind the camera. With `AlwaysOnTop` it is drawn as a screen overlay instead, above the world and below every ScreenGui. Layout is redone only when the wanted pixel size changes by about 25 percent; in between, the drawn result is stretched to the new size.

Only AlwaysOnTop billboards take input through a [UISink](gui-modifiers.md#uisink).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Adornee | [BaseInstance](instance.md#baseinstance) | `nil` | The BasePart or Model to show at. When nil, the parent is used if it is a BasePart. |
| AlwaysOnTop | boolean | `false` | Draw over the world as a screen overlay instead of in the world. |
| Brightness | number | `1` | Multiplies the billboard's colors (0 to 1000). Not used when `AlwaysOnTop` is on. |
| ClipsDescendants | boolean | `false` | Cut children off at the billboard's edges. |
| LightInfluence | number | `0` | 0 draws unlit, at full color. Any value above 0 lets scene lighting shade the billboard (0 to 1). |
| MaxDistance | number | `0` | Hide the billboard when the camera is farther than this many studs. 0 means no limit. |
| Size | [UDim2](datatypes.md#udim2) | `UDim2.fromOffset(200, 50)` | Size. Scale is in studs, offset is in pixels. |
| SizeOffset | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Moves the billboard right and up by a fraction of its own size. `Vector2.new(0, 0.5)` lifts it by half its height. |
| StudsOffset | [Vector3](datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Offset in studs, relative to the camera's axes (X right, Y up, Z toward the camera). |
| StudsOffsetWorldSpace | [Vector3](datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Offset in studs along the world axes. |
| ExtentsOffset | [Vector3](datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Offset relative to the camera's axes, in multiples of half the adornee's size. |
| ExtentsOffsetWorldSpace | [Vector3](datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Offset along the world axes, in multiples of half the adornee's size. `Vector3.new(0, 1, 0)` puts the billboard on top of the part. |
| DistanceLowerLimit | number | `0` | When the camera is closer than this, the studs part of `Size` stops growing. |
| DistanceUpperLimit | number | `-1` | When the camera is farther than this, the studs part of `Size` stops shrinking. 0 or less means no limit. |
| DistanceStep | number | `0` | Rounds the distance used for sizing to multiples of this, so the size changes in steps. 0 turns it off. |
| CurrentDistance | number | `0` | Read only. Not updated by the engine yet; it always reads 0. |

```lua
local head = workspace:FindFirstChild("NPC"):FindFirstChild("Head")

local tag = Instance.new("BillboardGui")
tag.Size = UDim2.new(4, 0, 1, 0)
tag.ExtentsOffsetWorldSpace = Vector3.new(0, 1, 0)
tag.StudsOffsetWorldSpace = Vector3.new(0, 0.75, 0)
tag.MaxDistance = 80
tag.Parent = head

local name = Instance.new("TextLabel")
name.Size = UDim2.fromScale(1, 1)
name.BackgroundTransparency = 1
name.Text = "Shopkeeper"
name.TextScaled = true
name.Parent = tag
```

## SurfaceGui

A layer drawn flat on one face of a part. Inherits from [LayerCollector](#layercollector).

Its adornee must be a [BasePart](world.md#basepart): the `Adornee` property, or else the parent part. Place it under [GameUI](services/GameUI.md) with `Adornee` set, or directly under a BasePart in Workspace.

The GUI is drawn into a texture that is stretched over the face. Its pixel size (the layer's `AbsoluteSize`) comes from `SizingMode`:

- `FixedSize` (default): always `CanvasSize` pixels, whatever the part's size.
- `PixelsPerStud`: the face's size in studs times `PixelsPerStud`. A bigger part gets more pixels, so text stays the same size in the world.

Textures are capped at 2048 pixels on the longest side. A SurfaceGui is one-sided: it is not visible from behind the face. It does not take input through a [UISink](gui-modifiers.md#uisink).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Adornee | [BaseInstance](instance.md#baseinstance) | `nil` | The BasePart to draw on. When nil, the parent is used if it is a BasePart. |
| AlwaysOnTop | boolean | `false` | Has no effect on a SurfaceGui. |
| Brightness | number | `1` | Multiplies the surface's colors (0 to 1000). |
| ClipsDescendants | boolean | `false` | Cut children off at the canvas edges. |
| Face | [Enum.NormalId](enums.md#normalid) | `Front` | Which face of the part to draw on. |
| LightInfluence | number | `1` | 0 draws unlit, at full color. Any value above 0 lets scene lighting shade the surface (0 to 1). |
| MaxDistance | number | `0` | Stored, but not used by SurfaceGui. |
| CanvasSize | [Vector2](datatypes.md#vector2) | `Vector2.new(800, 600)` | Canvas size in pixels when `SizingMode` is `FixedSize`. |
| PixelsPerStud | number | `50` | Pixels per stud when `SizingMode` is `PixelsPerStud` (1 to 1000). |
| SizingMode | [Enum.SurfaceGuiSizingMode](enums.md#surfaceguisizingmode) | `FixedSize` | `FixedSize` uses `CanvasSize`. `PixelsPerStud` sizes the canvas from the face size. |
| ZOffset | number | `0` | Lifts the surface off the face by 0.001 studs per unit (-1000 to 1000). Use it to stack several SurfaceGuis on the same face. |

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

## PluginWidget

A Studio window that a plugin draws GUI into. Inherits from [LayerCollector](#layercollector). Its parent must be PluginGUI.

Create one with `plugin:CreateWidget(title, options)` instead of `Instance.new`. See [Plugins](../plugins.md). The widget's GUI is drawn into a texture shown in a Studio window. Pointer and keyboard input inside the window go to [UISinks](gui-modifiers.md#uisink) in the widget. The layer's `AbsoluteSize` is the window's inner size.

A new widget starts with `Enabled` set to false. Set `Enabled` to true to open the window. Closing the window sets `Enabled` back to false.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Title | string | `""` | Window title. When empty, the widget's `Name` is shown. `CreateWidget` sets it to the title you pass. |
| FloatingSize | [Vector2](datatypes.md#vector2) | `Vector2.new(320, 420)` | Size of the window when it first opens, in pixels. |
| MinimumSize | [Vector2](datatypes.md#vector2) | `Vector2.new(160, 120)` | Smallest size the window can be resized to. |
| Resizable | boolean | `true` | Whether the window can be resized. |

```lua
local widget = plugin:CreateWidget("Palette", { Size = Vector2.new(260, 320) })

local list = Instance.new("Frame")
list.Size = UDim2.fromScale(1, 1)
list.Parent = widget

widget.Enabled = true
```
